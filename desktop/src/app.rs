//! [`page`] draws the route the window's hash names through [`screen::render`]; the other commands
//! import, set a setting, correct a highlight, write a note, add, mark and restart a paper book and
//! log its sittings, delete a backup or everything, and ask.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_opener::OpenerExt;

use readinglog_native::backup::{self, cut_serial};
use readinglog_native::covers::COVERS_DIR;
use readinglog_native::date;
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
use crate::screen::{self, Covers, Page, Route, Shown};
use crate::workspace::{CONFIG_FILE, Workspace, now};

/// `Open`: the folder the window shows, and the record as last built off it.
#[derive(Default)]
struct Open {
    dir: Mutex<Option<PathBuf>>,
    shown: Mutex<Option<(Stamp, Arc<Shown>)>>,
    /// `served`: the covers folders the asset protocol serves.
    served: Mutex<Vec<PathBuf>>,
}

/// `Stamp`: when each record and `CONFIG_FILE` were last written, with the records' sizes, and the
/// clock's day.
type Stamp = (
    PathBuf,
    Vec<(Option<SystemTime>, Option<u64>)>,
    Option<SystemTime>,
    i64,
);

/// `written`: when the file at `path` was last written, and its size.
fn written(path: &Path) -> (Option<SystemTime>, Option<u64>) {
    let held = std::fs::metadata(path).ok();
    (
        held.as_ref().and_then(|m| m.modified().ok()),
        held.as_ref().map(|m| m.len()),
    )
}

fn stamp(ws: &Workspace, today: i64) -> Stamp {
    let records = ws
        .record_dirs()
        .iter()
        .map(|dir| written(&Record::file(dir)))
        .collect();
    (
        ws.dir.clone(),
        records,
        written(&ws.dir.join(CONFIG_FILE)).0,
        today,
    )
}

/// [`DeviceInfo`] of the Kindle plugged in that `import::kindle` reads: one
/// mounted with a `sessions.tsv` or `sessions.tsv.partial` under
/// `extensions/readinglog`, or one over MTP, which shows nothing without a session.
fn plugged() -> Option<DeviceInfo> {
    let found = device::detect::detect()?;
    match found.mass_storage_mount() {
        Some(mount) => {
            let dir = mount.join("extensions").join("readinglog");
            (Record::file(&dir).is_file() || dir.join(PARTIAL_FILE).is_file()).then_some(found)
        }
        None => Some(found),
    }
}

/// `LAST`: the file under the app's config folder naming the folder last opened.
const LAST: &str = "workspace";

/// `FOLDER`: the folder a first run keeps its record in, under Documents.
const FOLDER: &str = "Reading Log";

/// `Answer`: what a command answers: its value, or why not, in words.
type Answer<T> = Result<T, String>;

fn said(err: anyhow::Error) -> String {
    format!("{err:#}")
}

/// `folder`: the folder the window shows: the one held, the one [`last`] names where none is held,
/// or `FOLDER` under Documents, made by the first import into it.
fn folder(app: &AppHandle, open: &State<'_, Open>) -> Answer<PathBuf> {
    let mut held = open
        .dir
        .lock()
        .map_err(|_| "the record's folder could not be read".to_string())?;
    if let Some(dir) = held.as_ref() {
        return Ok(dir.clone());
    }
    let dir = match last(app) {
        Some(dir) => dir,
        None => app
            .path()
            .document_dir()
            .map_err(|e| e.to_string())?
            .join(FOLDER),
    };
    *held = Some(dir.clone());
    Ok(dir)
}

/// `last`: the folder last opened, where it holds a `CONFIG_FILE`.
fn last(app: &AppHandle) -> Option<PathBuf> {
    let file = app.path().app_config_dir().ok()?.join(LAST);
    let dir = PathBuf::from(std::fs::read_to_string(file).ok()?.trim());
    dir.join(CONFIG_FILE).is_file().then_some(dir)
}

fn remember(app: &AppHandle, dir: &Path) -> Answer<()> {
    let config = app.path().app_config_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&config).map_err(|e| e.to_string())?;
    std::fs::write(config.join(LAST), dir.to_string_lossy().as_bytes()).map_err(|e| e.to_string())
}

/// `shown`: the record at `ws` built for the screens as of the clock's day, built again only where
/// its [`stamp`] has moved.
fn shown(open: &State<'_, Open>, ws: &Workspace) -> Answer<Option<Arc<Shown>>> {
    let (today, _) = date::now();
    let now = stamp(ws, today);
    let mut held = open
        .shown
        .lock()
        .map_err(|_| "the record could not be read".to_string())?;
    if let Some((at, built)) = held.as_ref()
        && *at == now
    {
        return Ok(Some(built.clone()));
    }
    let built = Shown::of(ws, today).map(Arc::new);
    *held = built.clone().map(|b| (now, b));
    Ok(built)
}

/// `route` drawn `width` wide, its covers named for the asset protocol.
#[tauri::command]
async fn page(app: AppHandle, open: State<'_, Open>, route: String, width: f64) -> Answer<Page> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    let built = shown(&open, &ws)?;
    let mut served = open
        .served
        .lock()
        .map_err(|_| "the covers could not be served".to_string())?;
    if built.is_some() {
        for covers in ws.record_dirs().iter().map(|dir| dir.join(COVERS_DIR)) {
            if served.contains(&covers) {
                continue;
            }
            app.asset_protocol_scope()
                .allow_directory(&covers, false)
                .map_err(|e| e.to_string())?;
            served.push(covers);
        }
    }
    drop(served);
    let kindle = plugged().map(|d| cut_serial(&d.serial));
    Ok(screen::render(
        built.as_deref(),
        &ws,
        &Route::parse(&route),
        width as f32,
        Covers::Window,
        kindle.as_deref(),
    ))
}

/// `kindle`: the cut serial of the Kindle [`plugged`] answers.
#[tauri::command]
async fn kindle() -> Option<String> {
    plugged().map(|d| cut_serial(&d.serial))
}

/// `today`: the clock's day, the one [`page`] draws as today.
#[tauri::command]
fn today() -> i64 {
    date::now().0
}

/// `Brought`: what an import says: `flash`, what the record gained in the window's words, or why
/// nothing came in; where that is a Kindle the folder does not take, `kindle`, its cut serial, and
/// `act`, the button choosing a folder for it.
#[derive(Serialize)]
struct Brought {
    flash: String,
    kindle: String,
    act: String,
}

/// `import` imports each of `paths`, a backup or a Kindle's volume or its folder, answering what
/// the record gained in the window's words; nothing comes in where one of them names a Kindle the
/// folder does not take.
#[tauri::command]
async fn import(app: AppHandle, open: State<'_, Open>, paths: Vec<String>) -> Answer<Brought> {
    let dir = folder(&app, &open)?;
    let ws = Workspace::create(&dir).map_err(said)?;
    remember(&app, &dir)?;
    let kindle = plugged();
    // `named`: the Kindle each path names, where it names one.
    let named: Vec<String> = paths
        .iter()
        .map(Path::new)
        .filter_map(|from| match from.is_dir() {
            true => import::named_by(from, kindle.as_ref()),
            false => backup::about(from)
                .ok()
                .map(|said| said.serial)
                .filter(|serial| !serial.is_empty()),
        })
        .collect();
    if let Some(serial) = ws.refuses(named.iter().map(String::as_str)) {
        let w = screen::Words::of(ws.config.lang());
        return Ok(Brought {
            flash: w
                .elsewhere
                .replace("{kindle}", &crate::kindles::named(serial)),
            kindle: serial.to_string(),
            act: w.choose_its_folder.to_string(),
        });
    }
    let mut done = Vec::new();
    for path in &paths {
        let from = Path::new(path);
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
#[derive(Debug, PartialEq, Eq, Serialize)]
struct Synced {
    flash: String,
    card: String,
    refused: bool,
    act: String,
}

/// `elsewhere`: what a sync of the Kindle `serial` names says where the folder does not take it:
/// why nothing came in and the button choosing a folder for it, or, `quiet`, the card's line alone.
fn elsewhere(serial: &str, quiet: bool, w: &screen::Words) -> Synced {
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

/// `sync_kindle` syncs the Kindle `serial` names off the window's thread, as `import::kindle` does,
/// the Kindle build the app's resources carry written onto it where it runs another, `phase` told
/// the card's line as each part starts, failing with the card's line naming what stopped it;
/// `quiet` flashes nothing where nothing came in.
#[tauri::command]
async fn sync_kindle(
    app: AppHandle,
    open: State<'_, Open>,
    serial: String,
    quiet: bool,
    phase: Channel<String>,
) -> Answer<Synced> {
    let dir = folder(&app, &open)?;
    let ws = Workspace::create(&dir).map_err(said)?;
    remember(&app, &dir)?;
    let w = screen::Words::of(ws.config.lang());
    let stopped = |why: &str| w.not_synced.replace("{why}", why);
    let device = plugged()
        .filter(|d| cut_serial(&d.serial) == serial)
        .ok_or_else(|| stopped(w.unplugged))?;
    if !ws.takes(&serial) {
        return Ok(elsewhere(&serial, quiet, w));
    }
    let _ = phase.send(w.syncing_in.to_string());
    let at = ws.clone();
    let resources = app.path().resource_dir().ok();
    let done = match tauri::async_runtime::spawn_blocking(move || {
        // `carried`: the Kindle build `./build.sh all` staged with this app, where it is whole.
        let carried = resources.and_then(|dir| {
            Carried::of(&dir.join(kindle_build::CARRIED), env!("CARGO_PKG_VERSION"))
        });
        import::kindle(&at, &device, carried.as_ref(), |next| {
            let line = match next {
                import::Phase::Out => w.syncing_out,
                import::Phase::Build => w.syncing_build,
            };
            let _ = phase.send(line.to_string());
        })
    })
    .await
    .map_err(|e| stopped(&e.to_string()))?
    {
        Ok(done) => done,
        Err(err) if err.downcast_ref::<import::Elsewhere>().is_some() => {
            return Ok(elsewhere(&serial, quiet, w));
        }
        Err(err) => return Err(stopped(&stopped_by(&err, w))),
    };
    let (_, secs) = date::now();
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
fn synced_line(w: &screen::Words, at: &str, build: &Built) -> String {
    let synced = w.synced.replace("{t}", at);
    match build {
        Built::Put => format!("{synced} · {}", w.build_put),
        Built::Failed(why) => format!("{synced} · {}", w.build_failed.replace("{why}", why)),
        Built::Unheld | Built::Same => synced,
    }
}

/// `stopped_by`: what stopped a sync, `err`: `w.in_use` where another app holds the Kindle.
fn stopped_by(err: &anyhow::Error, w: &screen::Words) -> String {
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
    let (s, w) = (lang.strings(), screen::Words::of(lang));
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
#[tauri::command]
fn set_setting(app: AppHandle, open: State<'_, Open>, key: String, value: String) -> Answer<()> {
    let mut ws = Workspace::create(&folder(&app, &open)?).map_err(said)?;
    let field = match key.as_str() {
        "language" => &mut ws.config.language,
        "week_start" => &mut ws.config.week_start,
        "color_scheme" => &mut ws.config.color_scheme,
        "figures" => &mut ws.config.figures,
        "sitting_floor" => &mut ws.config.sitting_floor,
        "show_unnamed" => &mut ws.config.show_unnamed,
        "show_uncovered" => &mut ws.config.show_uncovered,
        other => return Err(format!("{other} is no setting")),
    };
    *field = value;
    ws.save_config().map_err(said)
}

/// `choose_folder` shows the folder picked in a dialog from here on, the dialog titled for the
/// Kindle the cut serial `kindle` names where one is given. `choose_folder` answers whether one was
/// picked.
#[tauri::command]
async fn choose_folder(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: Option<String>,
) -> Answer<bool> {
    let mut dialog = app.dialog().file();
    if let Some(serial) = kindle.filter(|serial| !serial.is_empty()) {
        let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
        let w = screen::Words::of(ws.config.lang());
        dialog = dialog.set_title(
            w.folder_for
                .replace("{kindle}", &crate::kindles::named(&serial)),
        );
    }
    let Some(picked) = dialog.blocking_pick_folder() else {
        return Ok(false);
    };
    let dir = picked.into_path().map_err(|e| e.to_string())?;
    remember(&app, &dir)?;
    *open
        .dir
        .lock()
        .map_err(|_| "the record's folder could not be held".to_string())? = Some(dir);
    Ok(true)
}

/// `pick_backup`: a backup picked in a dialog, `None` where the dialog is cancelled.
#[tauri::command]
async fn pick_backup(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .add_filter("Reading Log", &["zip"])
        .blocking_pick_file()
        .map(|p| p.to_string())
}

/// `Correction`: one highlight's words as the window sets them; `text` `None` gives the Kindle's
/// own back.
#[derive(Debug, serde::Deserialize)]
struct Correction {
    id: HighlightId,
    text: Option<String>,
}

/// `edit_highlight` sets the words of each highlight `changes` names in the record of the Kindle
/// whose cut serial is `kindle`, empty for the backups naming none.
#[tauri::command]
fn edit_highlight(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    changes: Vec<Correction>,
) -> Answer<()> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    let changes: Vec<(HighlightId, Option<String>)> =
        changes.into_iter().map(|c| (c.id, c.text)).collect();
    edits::correct_words(&ws, &kindle, &changes).map_err(said)
}

/// `write_note` writes `text` as a new note of the Kindle whose cut serial is `kindle`, on `on`.
/// `write_note` answers the moment that names it.
#[tauri::command]
fn write_note(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    on: notes::On,
    text: String,
) -> Answer<String> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    notes::write(&ws, &kindle, &on, &text).map_err(said)
}

/// `reword_note` sets the words of the note `written` names in the Kindle `kindle`'s notes.
#[tauri::command]
fn reword_note(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    written: String,
    text: String,
) -> Answer<()> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    notes::reword(&ws, &kindle, &written, &text).map_err(said)
}

/// `edit_metadata` sets `patch` on each of `books`, in the record of each one's Kindle.
/// `edit_metadata` answers what `undo_metadata` takes back.
#[tauri::command]
fn edit_metadata(
    app: AppHandle,
    open: State<'_, Open>,
    books: Vec<metadata::Named>,
    patch: metadata::Patch,
) -> Answer<Vec<metadata::Undo>> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    metadata::edit(&ws, &books, &patch, &now()).map_err(said)
}

/// `edit_metadata_each` sets each book's own patch, each in the record of its Kindle.
/// `edit_metadata_each` answers what `undo_metadata` takes back.
#[tauri::command]
fn edit_metadata_each(
    app: AppHandle,
    open: State<'_, Open>,
    each: Vec<metadata::One>,
) -> Answer<Vec<metadata::Undo>> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    let each: Vec<(metadata::Named, metadata::Patch)> =
        each.into_iter().map(|one| (one.book, one.patch)).collect();
    metadata::edit_each(&ws, &each, &now()).map_err(said)
}

/// `rename_metadata` renames `by`'s value to `to` on each of `books`, answering what
/// `undo_metadata` takes back.
#[tauri::command]
fn rename_metadata(
    app: AppHandle,
    open: State<'_, Open>,
    books: Vec<metadata::Named>,
    by: metadata::By,
    to: String,
) -> Answer<Vec<metadata::Undo>> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    metadata::rename(&ws, &books, &by, &to, &now()).map_err(said)
}

/// `rename_type` renames the type `from` to `to` on every book holding a tag of it, answering
/// what `undo_metadata` takes back.
#[tauri::command]
fn rename_type(
    app: AppHandle,
    open: State<'_, Open>,
    from: String,
    to: String,
) -> Answer<Vec<metadata::Undo>> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    metadata::rename_type(&ws, &from, &to, &now()).map_err(said)
}

/// `retag_every` sets `to` in the place of the tag `from` on every book holding it, or takes it
/// off each where `to` is none.
#[tauri::command]
fn retag_every(
    app: AppHandle,
    open: State<'_, Open>,
    from: metadata::Tag,
    to: Option<metadata::Tag>,
) -> Answer<Vec<metadata::Undo>> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    metadata::retag_every(&ws, &from, to.as_ref(), &now()).map_err(said)
}

/// `link_names` counts `linking`'s names as one value, with every name linked to any of them, in
/// every record, answering what `undo_metadata` takes back.
#[tauri::command]
fn link_names(
    app: AppHandle,
    open: State<'_, Open>,
    linking: metadata::links::Linking,
) -> Answer<Vec<metadata::Undo>> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    metadata::links::link(&ws, &linking, &now()).map_err(said)
}

/// `unlink_names` counts the names of every link holding one of `linking`'s names apart again, in
/// every record. `unlink_names` answers what `undo_metadata` takes back.
#[tauri::command]
fn unlink_names(
    app: AppHandle,
    open: State<'_, Open>,
    linking: metadata::links::Linking,
) -> Answer<Vec<metadata::Undo>> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    metadata::links::separate(&ws, &linking, &now()).map_err(said)
}

/// `undo_metadata` sets back what one `edit_metadata` changed.
#[tauri::command]
fn undo_metadata(app: AppHandle, open: State<'_, Open>, undone: Vec<metadata::Undo>) -> Answer<()> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    metadata::undo(&ws, &undone, &now()).map_err(said)
}

/// `delete_note` deletes the note `written` names in the Kindle `kindle`'s notes, once a dialog is
/// answered yes. `delete_note` answers whether it went.
#[tauri::command]
async fn delete_note(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    written: String,
) -> Answer<bool> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    let lang = ws.config.lang();
    let (s, w) = (lang.strings(), screen::Words::of(lang));
    if !ask(
        &app,
        w.delete_note_ask,
        w.delete_note_said.to_string(),
        s.delete_do,
        s.cancel,
    ) {
        return Ok(false);
    }
    notes::remove(&ws, &kindle, &written).map_err(said)?;
    Ok(true)
}

/// `refused`: what a paper book's command says where it wrote nothing: the refusal in `ws`'s
/// language where `err` is one, else `err` as it stands.
fn refused(ws: &Workspace, err: anyhow::Error) -> String {
    let w = screen::Words::of(ws.config.lang());
    screen::refusal(&err, w).map_or_else(|| said(err), String::from)
}

/// `add_paper_book` adds `book`, read on paper, to the record of the Kindle `kindle` names, or of
/// the one Kindle the folder holds where `kindle` is empty. `add_paper_book` answers the key its
/// page is routed by.
#[tauri::command]
async fn add_paper_book(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    book: paper::NewBook,
) -> Answer<String> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    paper::add_book(&ws, &kindle, &book).map_err(|err| refused(&ws, err))
}

/// `pick_picture`: a picture picked in a dialog, a JPEG, PNG, WebP, GIF or BMP; `None` where the
/// dialog is cancelled.
#[tauri::command]
async fn pick_picture(app: AppHandle, open: State<'_, Open>) -> Answer<Option<String>> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    let w = screen::Words::of(ws.config.lang());
    Ok(app
        .dialog()
        .file()
        .add_filter(w.pictures, &["jpg", "jpeg", "png", "webp", "gif", "bmp"])
        .blocking_pick_file()
        .map(|p| p.to_string()))
}

/// `fit_cover`: the picture at `picture` fitted as a paper book's cover is, as JPEG bytes, what the
/// add form shows once one is chosen or dropped on it, refused as [`set_paper_cover`] refuses it;
/// `async`, as every command fitting a picture is, a camera's picture never holding the window.
#[tauri::command]
async fn fit_cover(
    app: AppHandle,
    open: State<'_, Open>,
    picture: String,
) -> Answer<tauri::ipc::Response> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    paper::fitted(Path::new(&picture))
        .map(tauri::ipc::Response::new)
        .map_err(|err| refused(&ws, err))
}

/// `set_paper_cover` takes the picture at `picture` as the cover of the paper book added at `added`
/// in the Kindle `kindle`'s record.
#[tauri::command]
async fn set_paper_cover(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    added: String,
    picture: String,
) -> Answer<()> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    paper::set_cover(&ws, &kindle, &added, Path::new(&picture)).map_err(|err| refused(&ws, err))
}

/// `remove_paper_cover` takes the cover off the paper book added at `added` in the Kindle
/// `kindle`'s record.
#[tauri::command]
fn remove_paper_cover(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    added: String,
) -> Answer<()> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    paper::remove_cover(&ws, &kindle, &added).map_err(|err| refused(&ws, err))
}

/// `set_paper_pages` sets the pages of the paper book added at `added` in the Kindle `kindle`'s
/// record.
#[tauri::command]
fn set_paper_pages(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    added: String,
    pages: i64,
) -> Answer<()> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    paper::set_pages(&ws, &kindle, &added, pages).map_err(|err| refused(&ws, err))
}

/// `delete_paper_book` deletes the paper book added at `added` in the Kindle `kindle`'s record, its
/// sittings and its Journal with it, once a dialog stating them is answered yes.
/// `delete_paper_book` answers whether it went.
#[tauri::command]
async fn delete_paper_book(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    added: String,
) -> Answer<bool> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    let lang = ws.config.lang();
    let (s, w) = (lang.strings(), screen::Words::of(lang));
    let sittings = paper::sittings_in(&ws, &kindle, &added).map_err(|err| refused(&ws, err))?;
    let journal = paper::journal_in(&ws, &kindle, &added).map_err(|err| refused(&ws, err))?;
    let said = match journal {
        0 => w.delete_paper_said,
        _ => w.delete_paper_journal_said,
    };
    let note = counted(said, sittings as i64);
    if !ask(&app, w.delete_paper_ask, note, s.delete_do, s.cancel) {
        return Ok(false);
    }
    paper::delete_book(&ws, &kindle, &added).map_err(|err| refused(&ws, err))?;
    Ok(true)
}

/// `log_sitting` logs `read` in the paper book added at `book`, in the Kindle `kindle`'s record,
/// answering the moment that names the sitting.
#[tauri::command]
fn log_sitting(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    book: String,
    read: paper::Read,
) -> Answer<String> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    paper::log(&ws, &kindle, &book, &read).map_err(|err| refused(&ws, err))
}

/// `edit_sitting` sets the paper sitting logged at `logged` in the Kindle `kindle`'s record to
/// `read`.
#[tauri::command]
fn edit_sitting(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    logged: String,
    read: paper::Read,
) -> Answer<()> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    paper::edit(&ws, &kindle, &logged, &read).map_err(|err| refused(&ws, err))
}

/// `delete_sitting` deletes the paper sitting logged at `logged` in the Kindle `kindle`'s record,
/// once a dialog is answered yes. `delete_sitting` answers whether it went.
#[tauri::command]
async fn delete_sitting(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    logged: String,
) -> Answer<bool> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    let lang = ws.config.lang();
    let (s, w) = (lang.strings(), screen::Words::of(lang));
    if !ask(
        &app,
        w.delete_sitting_ask,
        w.delete_sitting_said.to_string(),
        s.delete_do,
        s.cancel,
    ) {
        return Ok(false);
    }
    paper::delete(&ws, &kindle, &logged).map_err(|err| refused(&ws, err))?;
    Ok(true)
}

/// `mark_paper` marks the reading the paper book added at `added` stands in, in the Kindle
/// `kindle`'s record, finished at whatever page it stands on, or takes the mark off.
#[tauri::command]
fn mark_paper(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    added: String,
    finished: bool,
) -> Answer<()> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    paper::mark(&ws, &kindle, &added, finished).map_err(|err| refused(&ws, err))
}

/// `restart_paper` sets the finished reading of the paper book added at `added`, in the Kindle
/// `kindle`'s record, aside, once a dialog is answered yes: the next sitting logged opens a new
/// one. `restart_paper` answers whether it went.
#[tauri::command]
async fn restart_paper(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    added: String,
) -> Answer<bool> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    let lang = ws.config.lang();
    let (s, w) = (lang.strings(), screen::Words::of(lang));
    if !ask(
        &app,
        s.restart_ask,
        w.restart_paper_said.to_string(),
        s.restart,
        s.cancel,
    ) {
        return Ok(false);
    }
    paper::restart(&ws, &kindle, &added).map_err(|err| refused(&ws, err))?;
    Ok(true)
}

/// `copy_on_paper` adds a paper book of `pages` in the Kindle `kindle`'s record, joined to its
/// book `key` names, answering the moment that names it.
#[tauri::command]
fn copy_on_paper(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    key: String,
    pages: i64,
) -> Answer<String> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    paper::copy(&ws, &kindle, &key, pages).map_err(|err| refused(&ws, err))
}

/// `join_paper` joins the paper book added at `added`, in the Kindle `kindle`'s record, to its book
/// `key` names, once a dialog naming it and its sittings is answered yes. `join_paper` answers
/// whether it joined.
#[tauri::command]
async fn join_paper(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    added: String,
    key: String,
) -> Answer<bool> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    let lang = ws.config.lang();
    let (s, w) = (lang.strings(), screen::Words::of(lang));
    let (title, sittings) =
        paper::joining(&ws, &kindle, &added).map_err(|err| refused(&ws, err))?;
    let note = counted(w.join_said, sittings as i64).replace("{t}", &title);
    if !ask(&app, w.join_ask, note, w.join_do, s.cancel) {
        return Ok(false);
    }
    paper::join(&ws, &kindle, &added, &key).map_err(|err| refused(&ws, err))?;
    Ok(true)
}

/// `separate_paper` parts the paper book added at `added` in the Kindle `kindle`'s record from
/// the Kindle book it is joined to, once a dialog stating its sittings is answered yes.
/// `separate_paper` answers whether it was parted.
#[tauri::command]
async fn separate_paper(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    added: String,
) -> Answer<bool> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    let lang = ws.config.lang();
    let (s, w) = (lang.strings(), screen::Words::of(lang));
    let sittings = paper::sittings_in(&ws, &kindle, &added).map_err(|err| refused(&ws, err))?;
    let note = counted(w.separate_paper_said, sittings as i64);
    if !ask(&app, w.separate_paper_ask, note, w.separate_do, s.cancel) {
        return Ok(false);
    }
    paper::separate(&ws, &kindle, &added).map_err(|err| refused(&ws, err))?;
    Ok(true)
}

/// `add_paper_highlight` holds `passage` as a highlight of the paper book added at `book`, in the
/// Kindle `kindle`'s record, answering the moment that names it.
#[tauri::command]
fn add_paper_highlight(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    book: String,
    passage: paper::Passage,
) -> Answer<String> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    paper::highlight(&ws, &kindle, &book, &passage).map_err(|err| refused(&ws, err))
}

/// `edit_paper_highlight` sets the highlight of a paper book made at `made` in the Kindle
/// `kindle`'s record, to `passage`.
#[tauri::command]
fn edit_paper_highlight(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    made: String,
    passage: paper::Passage,
) -> Answer<()> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    paper::reword_highlight(&ws, &kindle, &made, &passage).map_err(|err| refused(&ws, err))
}

/// `delete_paper_highlight` deletes the highlight of a paper book made at `made` in the
/// Kindle `kindle`'s record, and the notes written on it, once a dialog is answered yes.
/// `delete_paper_highlight` answers whether it went.
#[tauri::command]
async fn delete_paper_highlight(
    app: AppHandle,
    open: State<'_, Open>,
    kindle: String,
    made: String,
) -> Answer<bool> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    let lang = ws.config.lang();
    let (s, w) = (lang.strings(), screen::Words::of(lang));
    let notes = paper::notes_on(&ws, &kindle, &made).map_err(|err| refused(&ws, err))?;
    let note = match notes {
        0 => w.delete_note_said.to_string(),
        n => counted(w.delete_highlight_said, n as i64),
    };
    if !ask(&app, w.delete_highlight_ask, note, s.delete_do, s.cancel) {
        return Ok(false);
    }
    paper::delete_highlight(&ws, &kindle, &made).map_err(|err| refused(&ws, err))?;
    Ok(true)
}

/// `reveal` shows `path` in its folder.
#[tauri::command]
fn reveal(app: AppHandle, path: String) -> Answer<()> {
    app.opener()
        .reveal_item_in_dir(path)
        .map_err(|e| e.to_string())
}

/// `ask`: whether `asked` is answered `yes` in a warning dialog stating `note`.
fn ask(app: &AppHandle, asked: &str, note: String, yes: &str, no: &str) -> bool {
    app.dialog()
        .message(note)
        .title(asked)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(yes.into(), no.into()))
        .blocking_show()
}

/// `delete_backup` deletes the backup at `path`, one of `Workspace::every_backup`, once a dialog
/// stating what goes is answered yes. `delete_backup` answers whether it went.
#[tauri::command]
async fn delete_backup(app: AppHandle, open: State<'_, Open>, path: String) -> Answer<bool> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    let Some((_, held)) = ws
        .every_backup()
        .into_iter()
        .find(|(_, held)| held.path == Path::new(&path))
    else {
        return Err(format!("{path} is no backup in {}", ws.dir.display()));
    };
    let lang = ws.config.lang();
    let (s, w) = (lang.strings(), screen::Words::of(lang));
    let named = held.path.file_name().unwrap_or_default().to_string_lossy();
    let note = w
        .delete_note
        .replace("{file}", &named)
        .replace("{size}", &config::bytes(held.bytes));
    if !ask(&app, s.delete_ask, note, s.delete_do, s.cancel) {
        return Ok(false);
    }
    backup::remove(&held.path).map_err(|e| format!("{}: {e}", held.path.display()))?;
    Ok(true)
}

/// `delete_backups` deletes every one of `Workspace::every_backup`, once a dialog stating what goes
/// is answered yes. `delete_backups` answers whether they went.
#[tauri::command]
async fn delete_backups(app: AppHandle, open: State<'_, Open>) -> Answer<bool> {
    let ws = Workspace::open(&folder(&app, &open)?).map_err(said)?;
    let every = ws.every_backup();
    if every.is_empty() {
        return Ok(false);
    }
    let lang = ws.config.lang();
    let (s, w) = (lang.strings(), screen::Words::of(lang));
    let weight = every.iter().map(|(_, held)| held.bytes).sum();
    let note = w
        .delete_all_note
        .replace("{n}", &every.len().to_string())
        .replace("{size}", &config::bytes(weight));
    if !ask(&app, w.delete_all_ask, note, w.delete_all_do, s.cancel) {
        return Ok(false);
    }
    for (_, held) in &every {
        backup::remove(&held.path).map_err(|e| format!("{}: {e}", held.path.display()))?;
    }
    Ok(true)
}

/// `reset` removes everything the app keeps, once a dialog stating what goes is answered yes:
/// [`Workspace::reset`], then the file naming the folder last opened. `reset` answers what the
/// window says after, empty where nothing went.
#[tauri::command]
async fn reset(app: AppHandle, open: State<'_, Open>) -> Answer<String> {
    let dir = folder(&app, &open)?;
    let ws = Workspace::open(&dir).map_err(said)?;
    if ws.kept().is_empty() {
        return Ok(String::new());
    }
    let lang = ws.config.lang();
    let (s, w) = (lang.strings(), screen::Words::of(lang));
    let (sittings, books) = shown(&open, &ws)?.map_or((0, 0), |held| {
        (held.record.sittings.len(), held.stats.book_count())
    });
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
    if !ask(&app, w.reset_ask, note, w.reset_do, s.cancel) {
        return Ok(String::new());
    }
    ws.reset().map_err(said)?;
    forget(&app)?;
    Ok(w.reset_done.to_string())
}

/// `forget` takes away the file naming the folder last opened, where one stands.
fn forget(app: &AppHandle) -> Answer<()> {
    let config = app.path().app_config_dir().map_err(|e| e.to_string())?;
    match std::fs::remove_file(config.join(LAST)) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.to_string()),
        _ => Ok(()),
    }
}

/// `run` opens the window.
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(Open::default())
        .invoke_handler(tauri::generate_handler![
            page,
            kindle,
            today,
            import,
            sync_kindle,
            set_setting,
            edit_highlight,
            write_note,
            reword_note,
            delete_note,
            add_paper_book,
            pick_picture,
            fit_cover,
            set_paper_cover,
            remove_paper_cover,
            set_paper_pages,
            delete_paper_book,
            log_sitting,
            edit_sitting,
            delete_sitting,
            mark_paper,
            restart_paper,
            copy_on_paper,
            join_paper,
            separate_paper,
            add_paper_highlight,
            edit_paper_highlight,
            delete_paper_highlight,
            edit_metadata,
            edit_metadata_each,
            rename_metadata,
            rename_type,
            retag_every,
            link_names,
            unlink_names,
            undo_metadata,
            choose_folder,
            pick_backup,
            reveal,
            delete_backup,
            delete_backups,
            reset,
        ])
        .run(tauri::tauri_build_context!())
        .expect("the window could not open");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kindle_the_folder_does_not_take_is_named_with_the_way_to_a_folder_of_its_own() {
        let w = screen::Words::of(readinglog_native::lang::Lang::English);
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
            let w = screen::Words::of(lang);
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

    #[test]
    fn a_correction_reads_as_the_window_sends_it() {
        // `saved`: what `app.js` sends for a note saved and for a row's words given back.
        let saved: Vec<Correction> = serde_json::from_str(
            r#"[{"id":{"at":"2026-10-07T09:46:44","kind":"note","title":"A Therapeutic Journey","location":42,"start":-1},"text":"letting everyone down?"}]"#,
        )
        .unwrap();
        assert_eq!(saved[0].id.at, "2026-10-07T09:46:44");
        assert_eq!((saved[0].id.location, saved[0].id.start), (42, -1));
        assert_eq!(saved[0].text.as_deref(), Some("letting everyone down?"));
        let note: notes::On =
            serde_json::from_str(r#"{"book":{"key":"B00KEY","extent":7}}"#).unwrap();
        assert_eq!(
            note,
            notes::On::Book {
                key: "B00KEY".into(),
                extent: 7
            }
        );
        let given_back: Vec<Correction> = serde_json::from_str(
            r#"[{"id":{"at":"2026-10-07T09:46:51","kind":"highlight","title":"A Therapeutic Journey","location":42,"start":-1},"text":null}]"#,
        )
        .unwrap();
        assert_eq!(given_back[0].text, None);
    }
}
