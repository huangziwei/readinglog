//! `commands`: what the window asks of the record: import, sync, set a setting, correct a
//! highlight, write a note, edit metadata, add, mark and restart a paper book and log its sittings,
//! delete a backup or everything. Each one asking first states its question as an [`Ask`], and the
//! window runs it once that is answered yes.

use std::path::{Path, PathBuf};

use readinglog_native::backup::{self, cut_serial};
use readinglog_native::lang::counted;
use readinglog_native::record::{PARTIAL_FILE, Record};
use readinglog_native::view::config;

use crate::device::mtp::transport::InUse;
use crate::device::{self, DeviceInfo};
use crate::edits::{self, HighlightId};
use crate::import::{self, Imported};
use crate::kindle_build::{self, Built, Carried};
use crate::metadata;
use crate::notes;
use crate::paper;
use crate::screen::{self, Words};
use crate::workspace::{Workspace, now};

/// `Answer`: what a command answers: its value, or why not, in words.
pub type Answer<T> = Result<T, String>;

pub fn said(err: anyhow::Error) -> String {
    format!("{err:#}")
}

/// [`DeviceInfo`] of the Kindle plugged in that `import::kindle` reads: one
/// mounted with a `sessions.tsv` or `sessions.tsv.partial` under
/// `extensions/readinglog`, or one over MTP, which shows nothing without a session.
pub fn plugged() -> Option<DeviceInfo> {
    let found = device::detect::detect()?;
    match found.mass_storage_mount() {
        Some(mount) => {
            let dir = mount.join("extensions").join("readinglog");
            (Record::file(&dir).is_file() || dir.join(PARTIAL_FILE).is_file()).then_some(found)
        }
        None => Some(found),
    }
}

/// `kindle`: the cut serial of the Kindle [`plugged`] answers.
pub fn kindle() -> Option<String> {
    plugged().map(|d| cut_serial(&d.serial))
}

/// `Ask`: a warning dialog: `asked` over `note`, answered `yes` or `no`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub asked: String,
    pub note: String,
    pub yes: String,
    pub no: String,
}

impl Ask {
    fn of(asked: &str, note: String, yes: &str, no: &str) -> Ask {
        Ask {
            asked: asked.to_string(),
            note,
            yes: yes.to_string(),
            no: no.to_string(),
        }
    }
}

/// `Brought`: what an import says: `flash`, what the record gained in the window's words, or why
/// nothing came in; where that is a Kindle the folder does not take, `kindle`, its cut serial, and
/// `act`, the button choosing a folder for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Brought {
    pub flash: String,
    pub kindle: String,
    pub act: String,
}

/// `import` imports each of `paths`, a backup or a Kindle's volume or its folder, into the folder
/// `dir`, answering what the record gained in the window's words; nothing comes in where one of
/// them names a Kindle the folder does not take.
pub fn import(dir: &Path, paths: &[PathBuf]) -> Answer<Brought> {
    let ws = Workspace::create(dir).map_err(said)?;
    let kindle = plugged();
    // `named`: the Kindle each path names, where it names one.
    let named: Vec<String> = paths
        .iter()
        .filter_map(|from| match from.is_dir() {
            true => import::named_by(from, kindle.as_ref()),
            false => backup::about(from)
                .ok()
                .map(|said| said.serial)
                .filter(|serial| !serial.is_empty()),
        })
        .collect();
    if let Some(serial) = ws.refuses(named.iter().map(String::as_str)) {
        let w = Words::of(ws.config.lang());
        return Ok(Brought {
            flash: w
                .elsewhere
                .replace("{kindle}", &crate::kindles::named(serial)),
            kindle: serial.to_string(),
            act: w.choose_its_folder.to_string(),
        });
    }
    let mut done = Vec::new();
    for from in paths {
        done.push(
            match from.is_dir() {
                true => import::folder(&ws, from, kindle.as_ref()),
                false => import::backup(&ws, from),
            }
            .map_err(said)?,
        );
    }
    Ok(Brought {
        flash: gained(&ws, &done),
        kindle: String::new(),
        act: String::new(),
    })
}

/// `Synced`: what a sync says: `flash`, what the record gained in the window's words, empty where
/// it says nothing, and `card`, the Kindle card's line; where the folder does not take the Kindle,
/// `refused`, and `act`, the button choosing a folder for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Synced {
    pub flash: String,
    pub card: String,
    pub refused: bool,
    pub act: String,
}

/// `elsewhere`: what a sync of the Kindle `serial` names says where the folder does not take it:
/// why nothing came in and the button choosing a folder for it, or, `quiet`, the card's line alone.
pub fn elsewhere(serial: &str, quiet: bool, w: &Words) -> Synced {
    let (flash, act) = match quiet {
        true => (String::new(), String::new()),
        false => (
            w.elsewhere
                .replace("{kindle}", &crate::kindles::named(serial)),
            w.choose_its_folder.to_string(),
        ),
    };
    Synced {
        flash,
        card: w.elsewhere_card.to_string(),
        refused: true,
        act,
    }
}

/// `sync_kindle` syncs the Kindle `serial` names into the folder `dir`, as `import::kindle` does,
/// the Kindle build the app's `resources` carry written onto it where it runs another, `phase`
/// told the card's line as each part starts, failing with the card's line naming what stopped it;
/// `quiet` flashes nothing where nothing came in.
pub fn sync_kindle(
    dir: &Path,
    resources: Option<PathBuf>,
    serial: &str,
    quiet: bool,
    phase: impl Fn(String),
) -> Answer<Synced> {
    let ws = Workspace::create(dir).map_err(said)?;
    let w = Words::of(ws.config.lang());
    let stopped = |why: &str| w.not_synced.replace("{why}", why);
    let device = plugged()
        .filter(|d| cut_serial(&d.serial) == serial)
        .ok_or_else(|| stopped(w.unplugged))?;
    if !ws.takes(serial) {
        return Ok(elsewhere(serial, quiet, w));
    }
    phase(w.syncing_in.to_string());
    // `carried`: the Kindle build `./build.sh all` staged with this app, where it is whole.
    let carried = resources
        .and_then(|dir| Carried::of(&dir.join(kindle_build::CARRIED), env!("CARGO_PKG_VERSION")));
    let done = match import::kindle(&ws, &device, carried.as_ref(), |next| {
        let line = match next {
            import::Phase::Out => w.syncing_out,
            import::Phase::Build => w.syncing_build,
        };
        phase(line.to_string());
    }) {
        Ok(done) => done,
        Err(err) if err.downcast_ref::<import::Elsewhere>().is_some() => {
            return Ok(elsewhere(serial, quiet, w));
        }
        Err(err) => return Err(stopped(&stopped_by(&err, w))),
    };
    let (_, secs) = readinglog_native::date::now();
    let card = synced_line(
        w,
        &format!("{:02}:{:02}", secs / 3600, secs % 3600 / 60),
        &done.build,
    );
    let came = &done.imported;
    let flash = match quiet && came.sittings + came.books + came.highlights == 0 {
        true => String::new(),
        false => gained(&ws, &[done.imported]),
    };
    Ok(Synced {
        flash,
        card,
        refused: false,
        act: String::new(),
    })
}

/// `synced_line`: the card's line after a sync at `at`, with what became of the build the app
/// carries where it went onto the Kindle or could not.
pub fn synced_line(w: &Words, at: &str, build: &Built) -> String {
    let synced = w.synced.replace("{t}", at);
    match build {
        Built::Put => format!("{synced} · {}", w.build_put),
        Built::Failed(why) => format!("{synced} · {}", w.build_failed.replace("{why}", why)),
        Built::Unheld | Built::Same => synced,
    }
}

/// `stopped_by`: what stopped a sync, `err`: `w.in_use` where another app holds the Kindle.
fn stopped_by(err: &anyhow::Error, w: &Words) -> String {
    match err.chain().any(|e| e.downcast_ref::<InUse>().is_some()) {
        true => w.in_use.to_string(),
        false => format!("{err:#}"),
    }
}

/// `gained`: what `done` added to the record, in `ws`'s language.
fn gained(ws: &Workspace, done: &[Imported]) -> String {
    let sittings: usize = done.iter().map(|d| d.sittings).sum();
    let books: usize = done.iter().map(|d| d.books).sum();
    let highlights: usize = done.iter().map(|d| d.highlights).sum();
    let lang = ws.config.lang();
    let (s, w) = (lang.strings(), Words::of(lang));
    let counts: Vec<String> = [
        (s.n_sittings, sittings),
        (s.n_books, books),
        (s.n_highlights, highlights),
    ]
    .into_iter()
    .filter(|(_, n)| *n > 0)
    .map(|(said, n)| counted(said, n as i64))
    .collect();
    match counts.is_empty() {
        true => w.nothing_new.to_string(),
        false => format!("{}: {}", w.added, counts.join(", ")),
    }
}

/// `set_setting` sets `key` in `Workspace::config` to `value`, as the Kindle's settings file
/// spells it.
pub fn set_setting(dir: &Path, key: &str, value: &str) -> Answer<()> {
    let mut ws = Workspace::create(dir).map_err(said)?;
    let field = match key {
        "language" => &mut ws.config.language,
        "week_start" => &mut ws.config.week_start,
        "color_scheme" => &mut ws.config.color_scheme,
        "figures" => &mut ws.config.figures,
        "sitting_floor" => &mut ws.config.sitting_floor,
        "show_unnamed" => &mut ws.config.show_unnamed,
        "show_uncovered" => &mut ws.config.show_uncovered,
        other => return Err(format!("{other} is no setting")),
    };
    *field = value.to_string();
    ws.save_config().map_err(said)
}

/// `opened`: the workspace at `dir`.
fn opened(dir: &Path) -> Answer<Workspace> {
    Workspace::open(dir).map_err(said)
}

/// `edit_highlight` sets the words of each highlight `changes` names in the record of the Kindle
/// whose cut serial is `kindle`, empty for the backups naming none; `None` gives the Kindle's own
/// words back.
pub fn edit_highlight(
    dir: &Path,
    kindle: &str,
    changes: &[(HighlightId, Option<String>)],
) -> Answer<()> {
    edits::correct_words(&opened(dir)?, kindle, changes).map_err(said)
}

/// `write_note` writes `text` as a new note of the Kindle whose cut serial is `kindle`, on `on`.
/// `write_note` answers the moment that names it.
pub fn write_note(dir: &Path, kindle: &str, on: &notes::On, text: &str) -> Answer<String> {
    notes::write(&opened(dir)?, kindle, on, text).map_err(said)
}

/// `reword_note` sets the words of the note `written` names in the Kindle `kindle`'s notes.
pub fn reword_note(dir: &Path, kindle: &str, written: &str, text: &str) -> Answer<()> {
    notes::reword(&opened(dir)?, kindle, written, text).map_err(said)
}

/// `edit_metadata` sets `patch` on each of `books`, in the record of each one's Kindle.
/// `edit_metadata` answers what `undo_metadata` takes back.
pub fn edit_metadata(
    dir: &Path,
    books: &[metadata::Named],
    patch: &metadata::Patch,
) -> Answer<Vec<metadata::Undo>> {
    metadata::edit(&opened(dir)?, books, patch, &now()).map_err(said)
}

/// `edit_metadata_each` sets each book's own patch, each in the record of its Kindle.
/// `edit_metadata_each` answers what `undo_metadata` takes back.
pub fn edit_metadata_each(
    dir: &Path,
    each: &[(metadata::Named, metadata::Patch)],
) -> Answer<Vec<metadata::Undo>> {
    metadata::edit_each(&opened(dir)?, each, &now()).map_err(said)
}

/// `rename_metadata` renames `by`'s value to `to` on each of `books`, answering what
/// `undo_metadata` takes back.
pub fn rename_metadata(
    dir: &Path,
    books: &[metadata::Named],
    by: &metadata::By,
    to: &str,
) -> Answer<Vec<metadata::Undo>> {
    metadata::rename(&opened(dir)?, books, by, to, &now()).map_err(said)
}

/// `rename_type` renames the type `from` to `to` on every book holding a tag of it, answering
/// what `undo_metadata` takes back.
pub fn rename_type(dir: &Path, from: &str, to: &str) -> Answer<Vec<metadata::Undo>> {
    metadata::rename_type(&opened(dir)?, from, to, &now()).map_err(said)
}

/// `retag_every` sets `to` in the place of the tag `from` on every book holding it, or takes it
/// off each where `to` is none.
pub fn retag_every(
    dir: &Path,
    from: &metadata::Tag,
    to: Option<&metadata::Tag>,
) -> Answer<Vec<metadata::Undo>> {
    metadata::retag_every(&opened(dir)?, from, to, &now()).map_err(said)
}

/// `link_names` counts `linking`'s names as one value, with every name linked to any of them, in
/// every record, answering what `undo_metadata` takes back.
pub fn link_names(dir: &Path, linking: &metadata::links::Linking) -> Answer<Vec<metadata::Undo>> {
    metadata::links::link(&opened(dir)?, linking, &now()).map_err(said)
}

/// `unlink_names` counts the names of every link holding one of `linking`'s names apart again, in
/// every record. `unlink_names` answers what `undo_metadata` takes back.
pub fn unlink_names(dir: &Path, linking: &metadata::links::Linking) -> Answer<Vec<metadata::Undo>> {
    metadata::links::separate(&opened(dir)?, linking, &now()).map_err(said)
}

/// `undo_metadata` sets back what one `edit_metadata` changed.
pub fn undo_metadata(dir: &Path, undone: &[metadata::Undo]) -> Answer<()> {
    metadata::undo(&opened(dir)?, undone, &now()).map_err(said)
}

/// `delete_note_ask`: the question [`delete_note`] waits on.
pub fn delete_note_ask(dir: &Path) -> Answer<Ask> {
    let lang = opened(dir)?.config.lang();
    let (s, w) = (lang.strings(), Words::of(lang));
    Ok(Ask::of(
        w.delete_note_ask,
        w.delete_note_said.to_string(),
        s.delete_do,
        s.cancel,
    ))
}

/// `delete_note` deletes the note `written` names in the Kindle `kindle`'s notes.
pub fn delete_note(dir: &Path, kindle: &str, written: &str) -> Answer<()> {
    notes::remove(&opened(dir)?, kindle, written).map_err(said)
}

/// `refused`: what a paper book's command says where it wrote nothing: the refusal in `ws`'s
/// language where `err` is one, else `err` as it stands.
fn refused(ws: &Workspace, err: anyhow::Error) -> String {
    let w = Words::of(ws.config.lang());
    screen::refusal(&err, w).map_or_else(|| said(err), String::from)
}

/// `paper_with`: `run` on the workspace at `dir`, a paper book's refusal said in its language.
fn paper_with<T>(dir: &Path, run: impl FnOnce(&Workspace) -> anyhow::Result<T>) -> Answer<T> {
    let ws = opened(dir)?;
    run(&ws).map_err(|err| refused(&ws, err))
}

/// `add_paper_book` adds `book`, read on paper, to the record of the Kindle `kindle` names, or of
/// the one Kindle the folder holds where `kindle` is empty. `add_paper_book` answers the key its
/// page is routed by.
pub fn add_paper_book(dir: &Path, kindle: &str, book: &paper::NewBook) -> Answer<String> {
    paper_with(dir, |ws| paper::add_book(ws, kindle, book))
}

/// `fit_cover`: the picture at `picture` fitted as a paper book's cover is, as JPEG bytes, what the
/// add form shows once one is chosen or dropped on it, refused as [`set_paper_cover`] refuses it.
pub fn fit_cover(dir: &Path, picture: &Path) -> Answer<Vec<u8>> {
    paper_with(dir, |_| paper::fitted(picture))
}

/// `set_paper_cover` takes the picture at `picture` as the cover of the paper book added at `added`
/// in the Kindle `kindle`'s record.
pub fn set_paper_cover(dir: &Path, kindle: &str, added: &str, picture: &Path) -> Answer<()> {
    paper_with(dir, |ws| paper::set_cover(ws, kindle, added, picture))
}

/// `remove_paper_cover` takes the cover off the paper book added at `added` in the Kindle
/// `kindle`'s record.
pub fn remove_paper_cover(dir: &Path, kindle: &str, added: &str) -> Answer<()> {
    paper_with(dir, |ws| paper::remove_cover(ws, kindle, added))
}

/// `set_paper_pages` sets the pages of the paper book added at `added` in the Kindle `kindle`'s
/// record.
pub fn set_paper_pages(dir: &Path, kindle: &str, added: &str, pages: i64) -> Answer<()> {
    paper_with(dir, |ws| paper::set_pages(ws, kindle, added, pages))
}

/// `delete_paper_book_ask`: the question [`delete_paper_book`] waits on, stating the sittings and
/// any Journal that go with the book.
pub fn delete_paper_book_ask(dir: &Path, kindle: &str, added: &str) -> Answer<Ask> {
    paper_with(dir, |ws| {
        let lang = ws.config.lang();
        let (s, w) = (lang.strings(), Words::of(lang));
        let sittings = paper::sittings_in(ws, kindle, added)?;
        let journal = paper::journal_in(ws, kindle, added)?;
        let said = match journal {
            0 => w.delete_paper_said,
            _ => w.delete_paper_journal_said,
        };
        let note = counted(said, sittings as i64);
        Ok(Ask::of(w.delete_paper_ask, note, s.delete_do, s.cancel))
    })
}

/// `delete_paper_book` deletes the paper book added at `added` in the Kindle `kindle`'s record, its
/// sittings and its Journal with it.
pub fn delete_paper_book(dir: &Path, kindle: &str, added: &str) -> Answer<()> {
    paper_with(dir, |ws| paper::delete_book(ws, kindle, added))
}

/// `log_sitting` logs `read` in the paper book added at `book`, in the Kindle `kindle`'s record,
/// answering the moment that names the sitting.
pub fn log_sitting(dir: &Path, kindle: &str, book: &str, read: &paper::Read) -> Answer<String> {
    paper_with(dir, |ws| paper::log(ws, kindle, book, read))
}

/// `edit_sitting` sets the paper sitting logged at `logged` in the Kindle `kindle`'s record to
/// `read`.
pub fn edit_sitting(dir: &Path, kindle: &str, logged: &str, read: &paper::Read) -> Answer<()> {
    paper_with(dir, |ws| paper::edit(ws, kindle, logged, read))
}

/// `delete_sitting_ask`: the question [`delete_sitting`] waits on.
pub fn delete_sitting_ask(dir: &Path) -> Answer<Ask> {
    let lang = opened(dir)?.config.lang();
    let (s, w) = (lang.strings(), Words::of(lang));
    Ok(Ask::of(
        w.delete_sitting_ask,
        w.delete_sitting_said.to_string(),
        s.delete_do,
        s.cancel,
    ))
}

/// `delete_sitting` deletes the paper sitting logged at `logged` in the Kindle `kindle`'s record.
pub fn delete_sitting(dir: &Path, kindle: &str, logged: &str) -> Answer<()> {
    paper_with(dir, |ws| paper::delete(ws, kindle, logged))
}

/// `mark_paper` marks the reading the paper book added at `added` stands in, in the Kindle
/// `kindle`'s record, finished at whatever page it stands on, or takes the mark off.
pub fn mark_paper(dir: &Path, kindle: &str, added: &str, finished: bool) -> Answer<()> {
    paper_with(dir, |ws| paper::mark(ws, kindle, added, finished))
}

/// `restart_paper_ask`: the question [`restart_paper`] waits on.
pub fn restart_paper_ask(dir: &Path) -> Answer<Ask> {
    let lang = opened(dir)?.config.lang();
    let (s, w) = (lang.strings(), Words::of(lang));
    Ok(Ask::of(
        s.restart_ask,
        w.restart_paper_said.to_string(),
        s.restart,
        s.cancel,
    ))
}

/// `restart_paper` sets the finished reading of the paper book added at `added`, in the Kindle
/// `kindle`'s record, aside: the next sitting logged opens a new one.
pub fn restart_paper(dir: &Path, kindle: &str, added: &str) -> Answer<()> {
    paper_with(dir, |ws| paper::restart(ws, kindle, added))
}

/// `copy_on_paper` adds a paper book of `pages` in the Kindle `kindle`'s record, joined to its
/// book `key` names, answering the moment that names it.
pub fn copy_on_paper(dir: &Path, kindle: &str, key: &str, pages: i64) -> Answer<String> {
    paper_with(dir, |ws| paper::copy(ws, kindle, key, pages))
}

/// `join_paper_ask`: the question [`join_paper`] waits on, naming the paper book and its sittings.
pub fn join_paper_ask(dir: &Path, kindle: &str, added: &str) -> Answer<Ask> {
    paper_with(dir, |ws| {
        let lang = ws.config.lang();
        let (s, w) = (lang.strings(), Words::of(lang));
        let (title, sittings) = paper::joining(ws, kindle, added)?;
        let note = counted(w.join_said, sittings as i64).replace("{t}", &title);
        Ok(Ask::of(w.join_ask, note, w.join_do, s.cancel))
    })
}

/// `join_paper` joins the paper book added at `added`, in the Kindle `kindle`'s record, to its book
/// `key` names.
pub fn join_paper(dir: &Path, kindle: &str, added: &str, key: &str) -> Answer<()> {
    paper_with(dir, |ws| paper::join(ws, kindle, added, key))
}

/// `separate_paper_ask`: the question [`separate_paper`] waits on, stating its sittings.
pub fn separate_paper_ask(dir: &Path, kindle: &str, added: &str) -> Answer<Ask> {
    paper_with(dir, |ws| {
        let lang = ws.config.lang();
        let (s, w) = (lang.strings(), Words::of(lang));
        let sittings = paper::sittings_in(ws, kindle, added)?;
        let note = counted(w.separate_paper_said, sittings as i64);
        Ok(Ask::of(w.separate_paper_ask, note, w.separate_do, s.cancel))
    })
}

/// `separate_paper` parts the paper book added at `added` in the Kindle `kindle`'s record from
/// the Kindle book it is joined to.
pub fn separate_paper(dir: &Path, kindle: &str, added: &str) -> Answer<()> {
    paper_with(dir, |ws| paper::separate(ws, kindle, added))
}

/// `add_paper_highlight` holds `passage` as a highlight of the paper book added at `book`, in the
/// Kindle `kindle`'s record, answering the moment that names it.
pub fn add_paper_highlight(
    dir: &Path,
    kindle: &str,
    book: &str,
    passage: &paper::Passage,
) -> Answer<String> {
    paper_with(dir, |ws| paper::highlight(ws, kindle, book, passage))
}

/// `edit_paper_highlight` sets the highlight of a paper book made at `made` in the Kindle
/// `kindle`'s record, to `passage`.
pub fn edit_paper_highlight(
    dir: &Path,
    kindle: &str,
    made: &str,
    passage: &paper::Passage,
) -> Answer<()> {
    paper_with(dir, |ws| paper::reword_highlight(ws, kindle, made, passage))
}

/// `delete_paper_highlight_ask`: the question [`delete_paper_highlight`] waits on, stating the
/// notes written on the highlight.
pub fn delete_paper_highlight_ask(dir: &Path, kindle: &str, made: &str) -> Answer<Ask> {
    paper_with(dir, |ws| {
        let lang = ws.config.lang();
        let (s, w) = (lang.strings(), Words::of(lang));
        let notes = paper::notes_on(ws, kindle, made)?;
        let note = match notes {
            0 => w.delete_note_said.to_string(),
            n => counted(w.delete_highlight_said, n as i64),
        };
        Ok(Ask::of(w.delete_highlight_ask, note, s.delete_do, s.cancel))
    })
}

/// `delete_paper_highlight` deletes the highlight of a paper book made at `made` in the
/// Kindle `kindle`'s record, and the notes written on it.
pub fn delete_paper_highlight(dir: &Path, kindle: &str, made: &str) -> Answer<()> {
    paper_with(dir, |ws| paper::delete_highlight(ws, kindle, made))
}

/// `delete_backup_ask`: the question [`delete_backup`] waits on, stating the backup at `path`, one
/// of `Workspace::every_backup`.
pub fn delete_backup_ask(dir: &Path, path: &Path) -> Answer<Ask> {
    let ws = opened(dir)?;
    let Some((_, held)) = ws
        .every_backup()
        .into_iter()
        .find(|(_, held)| held.path == path)
    else {
        return Err(format!(
            "{} is no backup in {}",
            path.display(),
            ws.dir.display()
        ));
    };
    let lang = ws.config.lang();
    let (s, w) = (lang.strings(), Words::of(lang));
    let named = held.path.file_name().unwrap_or_default().to_string_lossy();
    let note = w
        .delete_note
        .replace("{file}", &named)
        .replace("{size}", &config::bytes(held.bytes));
    Ok(Ask::of(s.delete_ask, note, s.delete_do, s.cancel))
}

/// `delete_backup` deletes the backup at `path`.
pub fn delete_backup(path: &Path) -> Answer<()> {
    backup::remove(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// `delete_backups_ask`: the question [`delete_backups`] waits on, stating every one of
/// `Workspace::every_backup`; `None` where there is none.
pub fn delete_backups_ask(dir: &Path) -> Answer<Option<Ask>> {
    let ws = opened(dir)?;
    let every = ws.every_backup();
    if every.is_empty() {
        return Ok(None);
    }
    let lang = ws.config.lang();
    let (s, w) = (lang.strings(), Words::of(lang));
    let weight = every.iter().map(|(_, held)| held.bytes).sum();
    let note = w
        .delete_all_note
        .replace("{n}", &every.len().to_string())
        .replace("{size}", &config::bytes(weight));
    Ok(Some(Ask::of(
        w.delete_all_ask,
        note,
        w.delete_all_do,
        s.cancel,
    )))
}

/// `delete_backups` deletes every one of `Workspace::every_backup`.
pub fn delete_backups(dir: &Path) -> Answer<()> {
    for (_, held) in &opened(dir)?.every_backup() {
        backup::remove(&held.path).map_err(|e| format!("{}: {e}", held.path.display()))?;
    }
    Ok(())
}

/// `reset_ask`: the question [`reset`] waits on, stating the `sittings` and `books` the record
/// holds and what the folder keeps; `None` where it keeps nothing.
pub fn reset_ask(dir: &Path, sittings: usize, books: usize) -> Answer<Option<Ask>> {
    let ws = opened(dir)?;
    if ws.kept().is_empty() {
        return Ok(None);
    }
    let lang = ws.config.lang();
    let (s, w) = (lang.strings(), Words::of(lang));
    let what = format!(
        "{} · {}",
        counted(s.n_sittings, sittings as i64),
        counted(s.n_books, books as i64)
    );
    let note = w
        .reset_note
        .replace("{what}", &what)
        .replace("{folder}", &dir.to_string_lossy())
        .replace("{size}", &config::bytes(ws.kept_bytes()));
    Ok(Some(Ask::of(w.reset_ask, note, w.reset_do, s.cancel)))
}

/// `reset` removes everything the app keeps in `dir`, [`Workspace::reset`], answering what the
/// window says after.
pub fn reset(dir: &Path) -> Answer<String> {
    let ws = opened(dir)?;
    ws.reset().map_err(said)?;
    Ok(Words::of(ws.config.lang()).reset_done.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kindle_the_folder_does_not_take_is_named_with_the_way_to_a_folder_of_its_own() {
        let w = Words::of(readinglog_native::lang::Lang::English);
        let said = elsewhere("G003H2-7890", false, w);
        assert!(said.refused);
        assert!(
            said.flash
                .starts_with("Kindle Colorsoft 7890 is not this folder's Kindle"),
            "{}",
            said.flash
        );
        assert_eq!(said.act, w.choose_its_folder);
        assert_eq!(said.card, w.elsewhere_card);
        // `quiet`, a sync after an edit: the card's line alone.
        let quiet = elsewhere("G003H2-7890", true, w);
        assert_eq!(
            quiet,
            Synced {
                flash: String::new(),
                card: w.elsewhere_card.to_string(),
                refused: true,
                act: String::new(),
            }
        );
    }

    #[test]
    fn a_synced_line_says_the_build_went_on_the_kindle_or_why_not_and_nothing_where_it_stood() {
        for lang in readinglog_native::lang::Lang::ALL {
            let w = Words::of(lang);
            let synced = w.synced.replace("{t}", "21:05");
            assert_eq!(synced_line(w, "21:05", &Built::Unheld), synced);
            assert_eq!(synced_line(w, "21:05", &Built::Same), synced);
            assert_eq!(
                synced_line(w, "21:05", &Built::Put),
                format!("{synced} · {}", w.build_put)
            );
            let cut = synced_line(w, "21:05", &Built::Failed("the cable came out".into()));
            assert!(
                cut.starts_with(&synced) && cut.ends_with("the cable came out"),
                "{lang:?}: {cut}"
            );
            assert!(!w.syncing_build.is_empty() && !w.build_put.is_empty());
        }
    }
}
