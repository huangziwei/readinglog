//! The acts a page asks for, each run as the page's buttons, fields and links ask: the editors
//! opened, kept and closed, the metadata edited with Undo flashed after, the paper books and
//! their sittings, the backups and the settings.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, Window};

use readinglog_native::lang::{Lang, counted};

use super::keys::{Follow, clock_of, page_number, refilter};
use super::{After, Root, commands, forget};
use crate::metadata::links::Name;
use crate::metadata::{By, Change, Named, Patch, Retag, Tag, Undo};
use crate::notes::On;
use crate::paper::{NewBook, Passage, Read};
use crate::screen::act::{Act, Cover, Editing, Key, Sheet, SheetTag};
use crate::screen::{Route, Shown, Words};
use commands::Answer;

/// `Asked`: what a field of the tag table asks for: its type renamed on every book, a tag added
/// to the book, or its tag renamed on every book.
pub(super) enum Asked {
    Rename(String, String),
    Add(Named, Tag),
    Retag(Tag, Tag),
}

/// `reached`: how many books the rows `undone` sets back are of.
fn reached(undone: &[Undo]) -> usize {
    let mut books = HashSet::new();
    for each in undone {
        for row in &each.rows {
            let extent = row.key.is_empty().then_some(row.extent);
            books.insert((each.kindle.as_str(), row.key.as_str(), extent));
        }
    }
    books.len()
}

/// `PICTURES`: the kinds of file a cover is picked from.
const PICTURES: [&str; 6] = ["jpg", "jpeg", "png", "webp", "gif", "bmp"];

impl Root {
    /// `words`: the window's words, in the language the record or the folder's settings name.
    pub(super) fn words(&self) -> &'static Words {
        let lang = match (&self.shown, &self.ws) {
            (Some((_, shown)), _) => shown.lang,
            (None, Some(ws)) => ws.config.lang(),
            (None, None) => Lang::English,
        };
        Words::of(lang)
    }

    /// `typed`: the words the field `key` names holds, trimmed.
    fn typed(&self, key: &Key, cx: &App) -> String {
        self.held.text(key, cx).trim().to_string()
    }

    /// `later` runs `command` on the folder shown off the window's thread, then `then` with its
    /// answer, flashing its failure instead; `writes` as [`Root::run`] takes it.
    fn later<T: Send + 'static>(
        &mut self,
        writes: bool,
        cx: &mut Context<Self>,
        command: impl FnOnce(&Path) -> Answer<T> + Send + 'static,
        then: impl FnOnce(&mut Root, T, &mut Context<Root>) + 'static,
    ) {
        let dir = self.folder();
        let work = cx.background_spawn(async move { command(&dir) });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |root, cx| {
                root.held.blocks.forget();
                match answer {
                    Ok(answer) => {
                        if writes {
                            root.resync(cx);
                        }
                        then(root, answer, cx)
                    }
                    Err(err) => root.flash(&err, true, None, cx),
                }
            });
        })
        .detach();
    }

    /// `asked` asks the question `ask` answers, where it answers one, running `then` once it is
    /// answered yes.
    fn asked(
        &mut self,
        ask: impl FnOnce(&Path) -> Answer<Option<commands::Ask>>,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Root, &mut Window, &mut Context<Root>) + 'static,
    ) {
        if let Some(Some(ask)) = self.run(false, cx, ask) {
            self.ask(ask, window, cx, then);
        }
    }

    /// `act` runs `act`.
    pub(super) fn act(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        self.held.blocks.stale();
        match act {
            Act::Go(to) => self.go(to, cx),
            Act::Now => {
                self.held.strip.take();
                cx.notify();
            }
            Act::PickBackup => {
                let picked = self.picked(&["zip"], None, false);
                cx.spawn(async move |this, cx| {
                    if let Ok(Some(path)) = picked.await {
                        let _ = this.update(cx, |root, cx| root.bring(vec![path], cx));
                    }
                })
                .detach();
            }
            Act::Sync(serial) => self.sync(serial, false, cx),
            Act::ChooseFolder => self.choose_folder(None, None, cx),
            Act::Reveal(path) => {
                let shown = std::process::Command::new("open")
                    .arg("-R")
                    .arg(&path)
                    .spawn();
                if let Err(err) = shown {
                    self.flash(&format!("{}: {err}", path.display()), true, None, cx);
                }
            }
            Act::DeleteBackup(path) => {
                let at = path.clone();
                self.asked(
                    |dir| commands::delete_backup_ask(dir, &at).map(Some),
                    window,
                    cx,
                    move |root, _, cx| {
                        if root
                            .run(false, cx, |_| commands::delete_backup(&path))
                            .is_some()
                        {
                            root.show(cx);
                        }
                    },
                );
            }
            Act::DeleteBackups => {
                self.asked(commands::delete_backups_ask, window, cx, |root, _, cx| {
                    if root.run(false, cx, commands::delete_backups).is_some() {
                        root.show(cx);
                    }
                })
            }
            Act::Reset => {
                let (sittings, books) = self.shown().map_or((0, 0), |shown| {
                    (shown.record.sittings.len(), shown.stats.book_count())
                });
                self.asked(
                    |dir| commands::reset_ask(dir, sittings, books),
                    window,
                    cx,
                    |root, _, cx| {
                        let Some(said) = root.run(false, cx, commands::reset) else {
                            return;
                        };
                        if let Err(err) = forget() {
                            root.flash(&err, true, None, cx);
                            return;
                        }
                        root.flash(&said, false, None, cx);
                        root.route = Route::Today;
                        root.show(cx);
                    },
                );
            }
            Act::Set(key, token) => {
                if self
                    .run(false, cx, |dir| commands::set_setting(dir, key, &token))
                    .is_some()
                {
                    self.show(cx);
                }
            }
            Act::Whole(key) => {
                if !self.held.whole.remove(&key) {
                    self.held.whole.insert(key);
                }
                cx.notify();
            }
            Act::Jump(name) => {
                self.jump(name);
                cx.notify();
            }
            Act::Edit {
                kindle,
                id,
                note,
                edited,
                words,
            } => self.open_editor(
                Editing::Words {
                    kindle,
                    id,
                    note,
                    edited,
                    was: words,
                },
                window,
                cx,
            ),
            Act::EditWritten { kindle, written } => {
                self.open_editor(Editing::Written { kindle, written }, window, cx)
            }
            Act::AddNote { kindle, id } => {
                self.open_editor(Editing::Adding { kindle, id }, window, cx)
            }
            Act::EditPassage {
                kindle,
                made,
                words,
                page,
            } => self.open_editor(
                Editing::Passage {
                    kindle,
                    made,
                    was: (words, page),
                },
                window,
                cx,
            ),
            Act::AddPassage { kindle, added } => {
                self.open_editor(Editing::Draft { kindle, added }, window, cx)
            }
            Act::SavePassage => self.keep_passage(window, cx),
            Act::DeletePassage => {
                if let Some(Editing::Passage { kindle, made, .. }) = self.held.editing.clone() {
                    self.delete_passage(kindle, made, window, cx);
                }
            }
            Act::Save => self.keep(false, window, cx),
            Act::Revert => self.keep(true, window, cx),
            Act::Cancel => self.close_any(window, cx),
            Act::SaveNote => self.keep_note(window, cx),
            Act::CancelNote => {
                let composer = self
                    .held
                    .field(&Key::Composer)
                    .filter(|field| field.read(cx).is_focused(window));
                if let Some(composer) = composer {
                    composer.update(cx, |field, cx| {
                        field.set_text("");
                        cx.notify();
                    });
                    if matches!(self.held.editing, Some(Editing::Composer)) {
                        self.held.editing = None;
                    }
                    cx.notify();
                } else if matches!(self.held.editing, Some(Editing::Adding { .. })) {
                    self.held.editing = None;
                    cx.notify();
                } else {
                    self.close_any(window, cx);
                }
            }
            Act::DeleteNote => {
                if let Some(Editing::Written { kindle, written }) = self.held.editing.clone() {
                    self.delete_note(kindle, written, window, cx);
                }
            }
            Act::WriteNote {
                kindle,
                key,
                extent,
            } => self.write_note_on(kindle, key, extent, cx),
            Act::EditMeta => self.open_meta(window, cx),
            Act::CloseMeta => self.close_meta(cx),
            Act::SaveMeta => self.save_meta(cx),
            Act::RevertField(named, field) => {
                let mut patch = Patch::default();
                match field {
                    "title" => patch.title = Some(Change::Back),
                    "authors" => patch.authors = Some(Change::Back),
                    "publisher" => patch.publisher = Some(Change::Back),
                    _ => return,
                }
                self.patched(vec![named], patch, false, cx);
            }
            Act::Untag(named, tag) => {
                let patch = Patch {
                    remove: vec![tag],
                    ..Default::default()
                };
                self.patched(vec![named], patch, false, cx);
            }
            Act::UntagEvery(tag) => {
                let Some(undone) = self.run(true, cx, |dir| commands::retag_every(dir, &tag, None))
                else {
                    return;
                };
                let follow = Follow {
                    from: (tag.r#type.clone(), Some(tag.tag.clone())),
                    to: None,
                };
                self.route = follow.of(&self.route);
                self.show(cx);
                if !undone.is_empty() {
                    self.offer_undo(undone, None, cx);
                }
            }
            Act::SameAs(same) => {
                self.close_any(window, cx);
                self.held.drop(|key| *key == Key::Link);
                self.held.editing = Some(Editing::Linking(same));
                self.refocus = Some((Key::Link, false));
                cx.notify();
            }
            Act::SaveLink => self.link(cx),
            Act::Separate(linking, said) => {
                let Some(undone) = self.run(true, cx, |dir| commands::unlink_names(dir, &linking))
                else {
                    return;
                };
                self.show(cx);
                if !undone.is_empty() {
                    self.offer_said(&said, undone, cx);
                }
            }
            Act::Rename => {
                self.close_any(window, cx);
                self.held.drop(|key| matches!(key, Key::Rename(_)));
                self.held.editing = Some(Editing::Renaming);
                self.refocus = Some((Key::Rename(String::new()), true));
                cx.notify();
            }
            Act::SaveRename => self.rename(None, cx),
            Act::Unpick => {
                self.held.picked.clear();
                cx.notify();
            }
            Act::Bulk => self.open_sheet(cx),
            Act::BulkBack(field) => {
                let Some(Editing::Sheet(sheet)) = &mut self.held.editing else {
                    return;
                };
                let on = !sheet.back.remove(field);
                if on {
                    sheet.back.insert(field);
                    self.held.drop(|key| *key == Key::Sheet(field));
                }
                cx.notify();
            }
            Act::DropTag(at) => {
                let Some(Editing::Sheet(sheet)) = &mut self.held.editing else {
                    return;
                };
                match sheet.tags.get(at).map(|tag| tag.new) {
                    Some(true) => {
                        sheet.tags.remove(at);
                    }
                    Some(false) => sheet.tags[at].gone = !sheet.tags[at].gone,
                    None => {}
                }
                cx.notify();
            }
            Act::SaveTag => self.add_tag(cx),
            Act::ApplyBulk => self.apply_bulk(cx),
            Act::Suggest(each) => {
                let Some(undone) =
                    self.run(true, cx, |dir| commands::edit_metadata_each(dir, &each))
                else {
                    return;
                };
                self.show(cx);
                if !undone.is_empty() {
                    self.offer_undo(undone, None, cx);
                }
            }
            Act::Option(key, name) => {
                if let Some(field) = self.held.field(&key) {
                    field.update(cx, |field, cx| {
                        field.set_text(&name);
                        cx.notify();
                    });
                }
                self.held.shut = Some(key.clone());
                if key.types() {
                    let again = self.again_of(&key, cx);
                    self.keep_type(key, Some(again), cx);
                } else if key == Key::Link {
                    self.link(cx);
                } else if key == Key::AddType {
                    self.refocus = Some((Key::AddTag, false));
                }
                cx.notify();
            }
            Act::Tile { at, range } => {
                let tiles = &self.pickable;
                let from = self
                    .held
                    .picked_last
                    .and_then(|last| tiles.iter().position(|tile| *tile == last));
                let to = tiles.iter().position(|tile| *tile == at);
                match (range, from, to) {
                    (true, Some(a), Some(b)) => {
                        for each in &tiles[a.min(b)..=a.max(b)] {
                            if !self.held.picked.contains(each) {
                                self.held.picked.push(*each);
                            }
                        }
                    }
                    _ => match self.held.picked.iter().position(|held| *held == at) {
                        Some(held) => {
                            self.held.picked.remove(held);
                        }
                        None => self.held.picked.push(at),
                    },
                }
                self.held.picked_last = Some(at);
                cx.notify();
            }
            Act::NoKindle(said) => self.flash(&said, true, None, cx),
            Act::AddPaper => {
                let open = matches!(self.held.editing, Some(Editing::PaperAdd));
                self.close_any(window, cx);
                if !open {
                    self.held.editing = Some(Editing::PaperAdd);
                    self.refocus = Some((Key::Paper("title"), false));
                }
                cx.notify();
            }
            Act::PaperKindle(serial) => {
                self.held.kindle = Some(serial);
                cx.notify();
            }
            Act::SavePaper => self.add_paper(cx),
            Act::PickCover => {
                let picked = self.picked(&PICTURES, None, false);
                cx.spawn(async move |this, cx| {
                    if let Ok(Some(picture)) = picked.await {
                        let _ = this.update(cx, |root, cx| root.choose_cover(picture, cx));
                    }
                })
                .detach();
            }
            Act::UnpickCover => {
                self.held.cover = None;
                cx.notify();
            }
            Act::RemovePaperCover => {
                let covered = self.at().is_some_and(|at| self.covered(at));
                self.held.staged = None;
                self.held.off = covered;
                cx.notify();
            }
            Act::LogSitting { kindle, added } => self.log_on(kindle, added, cx),
            Act::EditSitting(sitting) => {
                self.close_any(window, cx);
                self.held.drop(|key| matches!(key, Key::Sitting(_)));
                self.held.editing = Some(Editing::Sitting(sitting));
                self.refocus = Some((Key::Sitting("day"), false));
                cx.notify();
            }
            Act::SaveSitting => self.save_sitting(cx),
            Act::DeleteSitting { kindle, logged } => self.asked(
                |dir| commands::delete_sitting_ask(dir).map(Some),
                window,
                cx,
                move |root, _, cx| {
                    let gone = root.run(true, cx, |dir| {
                        commands::delete_sitting(dir, &kindle, &logged)
                    });
                    if gone.is_some() {
                        root.show(cx);
                    }
                },
            ),
            Act::MarkPaper {
                kindle,
                added,
                finished,
            } => {
                if self
                    .run(true, cx, |dir| {
                        commands::mark_paper(dir, &kindle, &added, finished)
                    })
                    .is_some()
                {
                    self.show(cx);
                }
            }
            Act::RestartPaper { kindle, added } => self.asked(
                |dir| commands::restart_paper_ask(dir).map(Some),
                window,
                cx,
                move |root, _, cx| {
                    let done = root.run(true, cx, |dir| {
                        commands::restart_paper(dir, &kindle, &added)
                    });
                    if done.is_some() {
                        root.show(cx);
                    }
                },
            ),
            Act::ReadOnPaper => {
                let open = matches!(self.held.editing, Some(Editing::PaperCopy));
                self.close_any(window, cx);
                if !open {
                    self.held.editing = Some(Editing::PaperCopy);
                    self.refocus = Some((Key::Copy, false));
                }
                cx.notify();
            }
            Act::SaveCopy { kindle, key } => self.copy_on(kindle, key, cx),
            Act::JoinPaper { kindle, added, key } => {
                let (asking, adding) = (kindle.clone(), added.clone());
                self.asked(
                    move |dir| commands::join_paper_ask(dir, &asking, &adding).map(Some),
                    window,
                    cx,
                    move |root, _, cx| {
                        let joined = root.run(true, cx, |dir| {
                            commands::join_paper(dir, &kindle, &added, &key)
                        });
                        if joined.is_some() {
                            root.held.editing = None;
                            root.show(cx);
                        }
                    },
                )
            }
            Act::SeparatePaper { kindle, added } => {
                let (asking, adding) = (kindle.clone(), added.clone());
                self.asked(
                    move |dir| commands::separate_paper_ask(dir, &asking, &adding).map(Some),
                    window,
                    cx,
                    move |root, _, cx| {
                        let apart = root.run(true, cx, |dir| {
                            commands::separate_paper(dir, &kindle, &added)
                        });
                        if apart.is_some() {
                            root.close_meta(cx);
                            root.show(cx);
                        }
                    },
                )
            }
            Act::DeletePaper { kindle, added } => {
                let (asking, adding) = (kindle.clone(), added.clone());
                self.asked(
                    move |dir| commands::delete_paper_book_ask(dir, &asking, &adding).map(Some),
                    window,
                    cx,
                    move |root, _, cx| {
                        let gone = root.run(true, cx, |dir| {
                            commands::delete_paper_book(dir, &kindle, &added)
                        });
                        if gone.is_some() {
                            root.route = Route::parse("/books");
                            root.show(cx);
                        }
                    },
                )
            }
        }
    }

    /// `open_editor` opens `editing`, an editor of a passage or a note, on words of its own, its
    /// words holding the keys.
    fn open_editor(&mut self, editing: Editing, window: &mut Window, cx: &mut Context<Self>) {
        self.close_any(window, cx);
        self.held.drop(|key| matches!(key, Key::Editor | Key::Page));
        self.held.editing = Some(editing);
        self.refocus = Some((Key::Editor, false));
        cx.notify();
    }

    /// `close_any` closes whatever stands open: a metadata editor as [`Root::close_meta`] closes
    /// it, the note field emptied and let go of, any other editor or form put away.
    pub(super) fn close_any(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = self.held.editing.clone() else {
            return;
        };
        match editing {
            Editing::Meta | Editing::Sheet(_) | Editing::Renaming | Editing::Linking(_) => {
                return self.close_meta(cx);
            }
            Editing::Types if self.at().is_some() => return self.close_meta(cx),
            Editing::Composer => {
                if let Some(field) = self.held.field(&Key::Composer) {
                    let focused = field.read(cx).is_focused(window);
                    field.update(cx, |field, cx| {
                        field.set_text("");
                        cx.notify();
                    });
                    if focused {
                        window.focus(&self.focus, cx);
                    }
                }
            }
            _ => {}
        }
        self.held.editing = None;
        cx.notify();
    }

    /// `close_meta` closes the metadata editor, the bulk editor, Rename… or *Same as…*: every
    /// field of theirs made again as the page draws them and the hero's cover its own.
    pub(super) fn close_meta(&mut self, cx: &mut Context<Self>) {
        self.held.staged = None;
        self.held.off = false;
        self.held.drop(|key| {
            matches!(
                key,
                Key::Meta(_)
                    | Key::Rename(_)
                    | Key::Link
                    | Key::Sheet(_)
                    | Key::SheetType(_)
                    | Key::SheetTag(..)
                    | Key::AddType
                    | Key::AddTag
            )
        });
        self.held.editing = None;
        cx.notify();
    }

    /// `keep` keeps the words the passage editor holds, or the Kindle's where `revert`, and
    /// draws again; words as they opened close it.
    pub(super) fn keep(&mut self, revert: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Editing::Words {
            kindle, id, was, ..
        }) = self.held.editing.clone()
        else {
            return self.close_any(window, cx);
        };
        let text = self.held.text(&Key::Editor, cx);
        if !revert && text == was {
            return self.close_any(window, cx);
        }
        let changes = [(id, (!revert).then_some(text))];
        if self
            .run(true, cx, |dir| {
                commands::edit_highlight(dir, &kindle, &changes)
            })
            .is_none()
        {
            return;
        }
        self.close_any(window, cx);
        self.show(cx);
    }

    /// `keep_note` keeps what the note editor holds: a new note on its passage, or new words for
    /// the note it opened on, blank words asking to delete it.
    pub(super) fn keep_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.held.text(&Key::Editor, cx);
        match self.held.editing.clone() {
            Some(Editing::Adding { kindle, id }) => {
                if text.trim().is_empty() {
                    self.held.editing = None;
                    return cx.notify();
                }
                let on = On::Passage(id);
                if self
                    .run(true, cx, |dir| {
                        commands::write_note(dir, &kindle, &on, &text)
                    })
                    .is_none()
                {
                    return;
                }
            }
            Some(Editing::Written { kindle, written }) => {
                if text.trim().is_empty() {
                    return self.delete_note(kindle, written, window, cx);
                }
                if self
                    .run(true, cx, |dir| {
                        commands::reword_note(dir, &kindle, &written, &text)
                    })
                    .is_none()
                {
                    return;
                }
            }
            _ => return,
        }
        self.held.editing = None;
        self.show(cx);
    }

    /// `delete_note` deletes the note written here that `written` names, once asked.
    fn delete_note(
        &mut self,
        kindle: String,
        written: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.asked(
            |dir| commands::delete_note_ask(dir).map(Some),
            window,
            cx,
            move |root, _, cx| {
                let gone = root.run(true, cx, |dir| {
                    commands::delete_note(dir, &kindle, &written)
                });
                if gone.is_some() {
                    root.held.editing = None;
                    root.show(cx);
                }
            },
        );
    }

    /// `keep_composed` writes what the note field of the book at `at` holds as a note on the book
    /// alone.
    pub(super) fn keep_composed(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(shown) = self.shown() else {
            return;
        };
        let named = shown.named(at);
        self.write_note_on(named.kindle, named.key, named.extent, cx);
    }

    /// `write_note_on` writes what the note field holds as a note of the Kindle `kindle` on the
    /// book `key` and `extent` name, and empties it; nothing where it holds no words.
    fn write_note_on(&mut self, kindle: String, key: String, extent: i64, cx: &mut Context<Self>) {
        let text = self.held.text(&Key::Composer, cx);
        if text.trim().is_empty() {
            return;
        }
        let on = On::Book { key, extent };
        if self
            .run(true, cx, |dir| {
                commands::write_note(dir, &kindle, &on, &text)
            })
            .is_none()
        {
            return;
        }
        if let Some(field) = self.held.field(&Key::Composer) {
            field.update(cx, |field, cx| {
                field.set_text("");
                cx.notify();
            });
        }
        self.held.editing = None;
        self.show(cx);
    }

    /// `keep_passage` keeps what the passage editor of a paper book holds: a new passage where it
    /// drafts one, else the words and page of the one it opened on, blank words asking to delete
    /// it and words as they opened closing it.
    pub(super) fn keep_passage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let passage = Passage {
            page: self.held.text(&Key::Page, cx),
            words: self.held.text(&Key::Editor, cx),
        };
        match self.held.editing.clone() {
            Some(Editing::Draft { kindle, added }) => {
                if passage.words.trim().is_empty() {
                    return self.close_any(window, cx);
                }
                if self
                    .run(true, cx, |dir| {
                        commands::add_paper_highlight(dir, &kindle, &added, &passage)
                    })
                    .is_none()
                {
                    return;
                }
            }
            Some(Editing::Passage { kindle, made, was }) => {
                if passage.words.trim().is_empty() {
                    return self.delete_passage(kindle, made, window, cx);
                }
                if passage.words == was.0 && passage.page == was.1 {
                    return self.close_any(window, cx);
                }
                if self
                    .run(true, cx, |dir| {
                        commands::edit_paper_highlight(dir, &kindle, &made, &passage)
                    })
                    .is_none()
                {
                    return;
                }
            }
            _ => return,
        }
        self.held.editing = None;
        self.show(cx);
    }

    /// `delete_passage` deletes the paper book's passage made at `made`, once asked.
    fn delete_passage(
        &mut self,
        kindle: String,
        made: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (asking, at) = (kindle.clone(), made.clone());
        self.asked(
            move |dir| commands::delete_paper_highlight_ask(dir, &asking, &at).map(Some),
            window,
            cx,
            move |root, _, cx| {
                let gone = root.run(true, cx, |dir| {
                    commands::delete_paper_highlight(dir, &kindle, &made)
                });
                if gone.is_some() {
                    root.held.editing = None;
                    root.show(cx);
                }
            },
        );
    }

    /// `open_meta` opens the head's editor in the hero's place, its title holding the keys.
    fn open_meta(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_any(window, cx);
        self.held.drop(|key| matches!(key, Key::Meta(_)));
        self.held.editing = Some(Editing::Meta);
        self.refocus = Some((Key::Meta("title"), false));
        cx.notify();
    }

    /// `save_meta` saves the head's editor: a paper book's pages and cover first, then each field
    /// changed, an emptied one giving the book's own back.
    pub(super) fn save_meta(&mut self, cx: &mut Context<Self>) {
        let (Some(at), Some(shown)) = (self.at(), self.shown()) else {
            return;
        };
        let change = |root: &Root, field: &'static str, cx: &App| {
            let key = Key::Meta(field);
            let value = root.typed(&key, cx);
            match value == root.held.was(&key) {
                true => None,
                false if value.is_empty() => Some(Change::Back),
                false => Some(Change::To(value)),
            }
        };
        let patch = Patch {
            title: change(self, "title", cx),
            authors: change(self, "authors", cx),
            publisher: change(self, "publisher", cx),
            ..Default::default()
        };
        let Some(wrote) = self.save_paper(at, &shown, cx) else {
            return;
        };
        if patch.title.is_some() || patch.authors.is_some() || patch.publisher.is_some() {
            self.patched(vec![shown.named(at)], patch, false, cx);
        } else {
            self.close_meta(cx);
            if wrote {
                self.show(cx);
            }
        }
    }

    /// `save_paper` writes what the head's editor changes on the paper book of the book at `at`,
    /// its pages and then its cover; whether it wrote any, `None` once one failed.
    fn save_paper(&mut self, at: usize, shown: &Shown, cx: &mut Context<Self>) -> Option<bool> {
        let Some((_, paper)) = shown.paper_of(at) else {
            return Some(false);
        };
        let (kindle, added) = (shown.serial(at).to_string(), paper.added.clone());
        let key = Key::Meta("pages");
        let pages = self.held.text(&key, cx);
        let mut wrote = false;
        if pages != self.held.was(&key) {
            self.run(true, cx, |dir| {
                commands::set_paper_pages(dir, &kindle, &added, page_number(&pages))
            })?;
            self.held.was.borrow_mut().insert(key, pages);
            wrote = true;
        }
        if let Some(staged) = self.held.staged.clone() {
            self.run(true, cx, |dir| {
                commands::set_paper_cover(dir, &kindle, &added, &staged.picture)
            })?;
        } else if self.held.off {
            self.run(true, cx, |dir| {
                commands::remove_paper_cover(dir, &kindle, &added)
            })?;
        } else {
            return Some(wrote);
        }
        self.held.staged = None;
        self.held.off = false;
        Some(true)
    }

    /// `patched` sets what `patch` changes on `books` and draws again, flashing Undo where
    /// `offer` asks for it or the edit reached past `books`.
    fn patched(&mut self, books: Vec<Named>, patch: Patch, offer: bool, cx: &mut Context<Self>) {
        let Some(undone) = self.run(true, cx, |dir| commands::edit_metadata(dir, &books, &patch))
        else {
            return;
        };
        self.close_meta(cx);
        self.show(cx);
        if !undone.is_empty() && (offer || reached(&undone) > books.len()) {
            self.offer_undo(undone, None, cx);
        }
    }

    /// `offer_undo` flashes how many books `undone` reaches, with Undo taking it back and the
    /// route's filters following `back`.
    fn offer_undo(&mut self, undone: Vec<Undo>, back: Option<Follow>, cx: &mut Context<Self>) {
        let w = self.words();
        let said = counted(w.changed, reached(&undone) as i64);
        let undo = (w.undo.to_string(), After::Undo(undone, back));
        self.flash(&said, false, Some(undo), cx);
    }

    /// `offer_said` flashes `said` with Undo taking `undone` back.
    fn offer_said(&mut self, said: &str, undone: Vec<Undo>, cx: &mut Context<Self>) {
        let undo = (self.words().undo.to_string(), After::Undo(undone, None));
        self.flash(said, false, Some(undo), cx);
    }

    /// `link` counts the value *Same as…* sets out as one with the name its field holds, and
    /// draws again, Undo flashed.
    pub(super) fn link(&mut self, cx: &mut Context<Self>) {
        let Some(Editing::Linking(same)) = self.held.editing.clone() else {
            return;
        };
        let word = self.typed(&Key::Link, cx);
        if word.is_empty() {
            return;
        }
        let mut asked = same.linking.clone();
        asked.names.push(word);
        let Some(undone) = self.run(true, cx, |dir| commands::link_names(dir, &asked)) else {
            return;
        };
        self.close_meta(cx);
        self.show(cx);
        if !undone.is_empty() {
            let said = self.words().counted_one;
            self.offer_said(said, undone, cx);
        }
    }

    /// `rename` renames the name the field `only` holds, every field changed where it is none, on
    /// every book Books shows holding it, then follows the name Books is narrowed to where it was
    /// one renamed.
    pub(super) fn rename(&mut self, only: Option<Key>, cx: &mut Context<Self>) {
        let Some(shown) = self.shown() else {
            return;
        };
        let Route::Books { by, .. } = &self.route else {
            return;
        };
        let Some(named) = by.iter().find(|by| !matches!(by, By::Tag(..))).cloned() else {
            return;
        };
        let linked = match &named {
            By::Author(Some(name)) => shown.linked.linked(Name::Author(name)),
            By::Publisher(Some(name)) => shown.linked.linked(Name::Publisher(name)),
            _ => return,
        };
        let boxes: Vec<Key> = match only {
            Some(key) => vec![key],
            None => self
                .held
                .used
                .borrow()
                .iter()
                .filter(|key| matches!(key, Key::Rename(_)))
                .filter(|key| !linked || self.typed(key, cx) != self.held.was(key))
                .cloned()
                .collect(),
        };
        let books: Vec<Named> = self.pickable.iter().map(|at| shown.named(*at)).collect();
        let mut undone = Vec::new();
        let mut renamed: Vec<(By, String)> = Vec::new();
        for key in &boxes {
            let Key::Rename(name) = key else {
                continue;
            };
            let to = self.typed(key, cx);
            if to.is_empty() || (linked && to == self.held.was(key)) {
                continue;
            }
            let by = match (linked, &named) {
                (false, _) => named.clone(),
                (true, By::Author(_)) => By::Author(Some(name.clone())),
                (true, By::Publisher(_)) => By::Publisher(Some(name.clone())),
                (true, By::Tag(r#type, _)) => By::Tag(r#type.clone(), Some(name.clone())),
            };
            let Some(more) = self.run(true, cx, |dir| {
                commands::rename_metadata(dir, &books, &by, &to)
            }) else {
                return;
            };
            undone.extend(more);
            renamed.push((by, to));
        }
        if undone.is_empty() && boxes.iter().all(|key| self.typed(key, cx).is_empty()) {
            return;
        }
        self.close_meta(cx);
        let fold = |words: &Option<String>| words.as_deref().unwrap_or_default().to_lowercase();
        self.route = refilter(&self.route, |each| {
            let one = renamed.iter().find(|(by, _)| match (by, each) {
                (By::Author(was), By::Author(is)) | (By::Publisher(was), By::Publisher(is)) => {
                    fold(is) == fold(was)
                }
                (By::Tag(r#type, was), By::Tag(held, is)) => {
                    fold(is) == fold(was) && held.to_lowercase() == r#type.to_lowercase()
                }
                _ => false,
            });
            Some(match (one, each) {
                (Some((_, to)), By::Author(_)) => By::Author(Some(to.clone())),
                (Some((_, to)), By::Publisher(_)) => By::Publisher(Some(to.clone())),
                (Some((_, to)), By::Tag(r#type, _)) => By::Tag(r#type.clone(), Some(to.clone())),
                (None, each) => each.clone(),
            })
        });
        self.show(cx);
        if !undone.is_empty() {
            self.offer_undo(undone, None, cx);
        }
    }

    /// `open_sheet` opens the bulk editor on the books picked, their tags counted.
    fn open_sheet(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = self.shown() else {
            return;
        };
        let books: Vec<usize> = self
            .pickable
            .iter()
            .filter(|at| self.held.picked.contains(at))
            .copied()
            .collect();
        if books.is_empty() {
            return;
        }
        self.close_meta(cx);
        let mut tags: Vec<SheetTag> = Vec::new();
        for at in &books {
            for tag in shown.values(*at).tags {
                match tags
                    .iter_mut()
                    .find(|held| held.r#type == tag.r#type && held.tag == tag.tag)
                {
                    Some(held) => held.held += 1,
                    None => tags.push(SheetTag {
                        r#type: tag.r#type,
                        tag: tag.tag,
                        held: 1,
                        new: false,
                        gone: false,
                    }),
                }
            }
        }
        self.held.editing = Some(Editing::Sheet(Box::new(Sheet {
            books,
            back: HashSet::new(),
            tags,
        })));
        self.nearest = Some("sheet");
        cx.notify();
    }

    /// `add_tag` adds the tag the bulk editor's adding fields hold to its list, waiting there,
    /// the fields emptied and its type holding the keys.
    pub(super) fn add_tag(&mut self, cx: &mut Context<Self>) {
        let (r#type, tag) = (self.typed(&Key::AddType, cx), self.typed(&Key::AddTag, cx));
        if r#type.is_empty() || tag.is_empty() {
            return;
        }
        let Some(Editing::Sheet(sheet)) = &mut self.held.editing else {
            return;
        };
        sheet.tags.push(SheetTag {
            r#type,
            tag,
            held: 0,
            new: true,
            gone: false,
        });
        for key in [Key::AddType, Key::AddTag] {
            if let Some(field) = self.held.field(&key) {
                field.update(cx, |field, cx| {
                    field.set_text("");
                    cx.notify();
                });
            }
        }
        self.refocus = Some((Key::AddType, false));
        cx.notify();
    }

    /// `apply_bulk` applies the bulk editor to the books picked, Undo offered: each field given
    /// words or each book's own back, each tag whose group's type or own words changed retagged,
    /// each struck through taken off and each new one added.
    fn apply_bulk(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = self.shown() else {
            return;
        };
        let Some(Editing::Sheet(sheet)) = self.held.editing.clone() else {
            return;
        };
        let mut patch = Patch::default();
        for field in ["authors", "publisher"] {
            let value = self.typed(&Key::Sheet(field), cx);
            let change = match sheet.back.contains(field) {
                true => Some(Change::Back),
                false => (!value.is_empty()).then_some(Change::To(value)),
            };
            match field {
                "authors" => patch.authors = change,
                _ => patch.publisher = change,
            }
        }
        let mut groups: Vec<&str> = Vec::new();
        for tag in &sheet.tags {
            if !groups.contains(&tag.r#type.as_str()) {
                groups.push(&tag.r#type);
            }
        }
        for group in groups {
            let under: Vec<&SheetTag> = sheet.tags.iter().filter(|t| t.r#type == group).collect();
            let r#type = match under.iter().all(|t| t.new) {
                true => group.to_string(),
                false => Some(self.typed(&Key::SheetType(group.to_string()), cx))
                    .filter(|typed| !typed.is_empty())
                    .unwrap_or_else(|| group.to_string()),
            };
            for t in under {
                if t.new {
                    patch.add.push(Tag {
                        r#type: r#type.clone(),
                        tag: t.tag.clone(),
                    });
                    continue;
                }
                let from = Tag {
                    r#type: group.to_string(),
                    tag: t.tag.clone(),
                };
                let tag = Some(self.typed(&Key::SheetTag(group.to_string(), t.tag.clone()), cx))
                    .filter(|typed| !typed.is_empty())
                    .unwrap_or_else(|| t.tag.clone());
                if t.gone {
                    patch.remove.push(from);
                } else if r#type != from.r#type || tag != from.tag {
                    patch.retag.push(Retag {
                        from,
                        to: Tag {
                            r#type: r#type.clone(),
                            tag,
                        },
                    });
                }
            }
        }
        let books: Vec<Named> = self
            .pickable
            .iter()
            .filter(|at| self.held.picked.contains(at))
            .map(|at| shown.named(*at))
            .collect();
        let empty = patch.authors.is_none()
            && patch.publisher.is_none()
            && patch.retag.is_empty()
            && patch.remove.is_empty()
            && patch.add.is_empty();
        if empty {
            return self.close_meta(cx);
        }
        self.patched(books, patch, true, cx);
    }

    /// `ask_of`: what the tag table's field `key` names asks for; `None` where it asks nothing, a
    /// blank field standing as it was.
    pub(super) fn ask_of(&self, key: &Key, cx: &App) -> Option<Asked> {
        let words = self.typed(key, cx);
        match key {
            Key::Type(_) => {
                let was = self.held.was(key);
                (!words.is_empty() && words != was).then_some(Asked::Rename(was, words))
            }
            Key::More(_) | Key::FreshTag => {
                let r#type = match key {
                    Key::More(r#type) => r#type.clone(),
                    _ => self.typed(&Key::FreshType, cx),
                };
                let book = self
                    .shown()
                    .zip(self.at())
                    .map(|(shown, at)| shown.named(at))?;
                (!words.is_empty() && !r#type.is_empty())
                    .then_some(Asked::Add(book, Tag { r#type, tag: words }))
            }
            Key::Tag(r#type, _) => {
                let was = self.held.was(key);
                (!words.is_empty() && words != was).then(|| {
                    let tag = |tag: String| Tag {
                        r#type: r#type.clone(),
                        tag,
                    };
                    Asked::Retag(tag(was), tag(words))
                })
            }
            _ => None,
        }
    }

    /// `again_of`: the field adding a tag that a tag added from `key` leaves the keys in, for
    /// another of its type.
    pub(super) fn again_of(&self, key: &Key, cx: &App) -> Key {
        match key {
            Key::FreshType | Key::FreshTag => Key::More(self.typed(&Key::FreshType, cx)),
            key => key.clone(),
        }
    }

    /// `put_back` sets the tag table's field `key` names back as it was.
    pub(super) fn put_back(&mut self, key: &Key, cx: &mut Context<Self>) {
        let was = self.held.was(key);
        if let Some(field) = self.held.field(key) {
            field.update(cx, |field, cx| {
                if field.text() != was {
                    field.set_text(&was);
                }
                cx.notify();
            });
        }
        cx.notify();
    }

    /// `keep_type` keeps what the tag table's field `key` names asks for, and draws again, `then`
    /// naming the field holding the keys after, flashing Undo for a type or a tag renamed on every
    /// book or an edit reaching other books, the route's filters following a rename and its Undo.
    pub(super) fn keep_type(&mut self, key: Key, then: Option<Key>, cx: &mut Context<Self>) {
        let Some(asked) = self.ask_of(&key, cx) else {
            return self.put_back(&key, cx);
        };
        self.refocus = then.map(|key| (key, false));
        let (answer, follow, edit) = match &asked {
            Asked::Rename(from, to) => (
                self.run(true, cx, |dir| commands::rename_type(dir, from, to)),
                Some(Follow {
                    from: (from.clone(), None),
                    to: Some((to.clone(), None)),
                }),
                false,
            ),
            Asked::Add(book, tag) => {
                let patch = Patch {
                    add: vec![tag.clone()],
                    ..Default::default()
                };
                let books = std::slice::from_ref(book);
                (
                    self.run(true, cx, |dir| commands::edit_metadata(dir, books, &patch)),
                    None,
                    true,
                )
            }
            Asked::Retag(from, to) => (
                self.run(true, cx, |dir| commands::retag_every(dir, from, Some(to))),
                Some(Follow {
                    from: (from.r#type.clone(), Some(from.tag.clone())),
                    to: Some((to.r#type.clone(), Some(to.tag.clone()))),
                }),
                false,
            ),
        };
        let Some(undone) = answer else {
            self.refocus = None;
            return;
        };
        if let Some(follow) = &follow {
            self.route = follow.of(&self.route);
        }
        self.close_meta(cx);
        self.show(cx);
        if !undone.is_empty() && (!edit || reached(&undone) > 1) {
            self.offer_undo(undone, follow.and_then(|follow| follow.back()), cx);
        }
    }

    /// `add_paper` adds the paper book the add form states, to the Kindle chosen or the only one,
    /// and opens its page.
    pub(super) fn add_paper(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = self.shown() else {
            return;
        };
        let held: Vec<&String> = shown.serials.iter().filter(|s| !s.is_empty()).collect();
        let Some(first) = held.first() else {
            return;
        };
        let kindle = self
            .held
            .kindle
            .clone()
            .filter(|_| held.len() > 1)
            .unwrap_or_else(|| first.to_string());
        let book = NewBook {
            title: self.held.text(&Key::Paper("title"), cx),
            author: self.held.text(&Key::Paper("author"), cx),
            pages: page_number(&self.held.text(&Key::Paper("pages"), cx)),
            cover: self
                .held
                .cover
                .as_ref()
                .map(|cover| cover.picture.to_string_lossy().into_owned()),
        };
        self.later(
            true,
            cx,
            move |dir| commands::add_paper_book(dir, &kindle, &book),
            |root, key, cx| {
                root.held.editing = None;
                root.held.cover = None;
                root.route = Route::book(key);
                root.show(cx);
            },
        );
    }

    /// `choose_cover` sets the add form's cover to `picture`, its well showing it as
    /// `fit_cover` fits it.
    pub(super) fn choose_cover(&mut self, picture: PathBuf, cx: &mut Context<Self>) {
        let fitting = picture.clone();
        self.later(
            false,
            cx,
            move |dir| commands::fit_cover(dir, &fitting),
            move |root, bytes, cx| {
                root.held.cover = Some(Cover {
                    picture,
                    shown: Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Jpeg, bytes)),
                });
                cx.notify();
            },
        );
    }

    /// `stage_cover` shows `picture` as the hero's cover, as `fit_cover` fits it, for the head's
    /// editor to set on Save.
    fn stage_cover(&mut self, picture: PathBuf, cx: &mut Context<Self>) {
        let fitting = picture.clone();
        self.later(
            false,
            cx,
            move |dir| commands::fit_cover(dir, &fitting),
            move |root, bytes, cx| {
                root.held.staged = Some(Cover {
                    picture,
                    shown: Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Jpeg, bytes)),
                });
                root.held.off = false;
                cx.notify();
            },
        );
    }

    /// `drop_cover` takes `picture` as a cover: the add form's, or, the `hero`, into its editor,
    /// that of the paper book whose page it is.
    pub(super) fn drop_cover(
        &mut self,
        hero: bool,
        picture: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !hero {
            return self.choose_cover(picture, cx);
        }
        if !matches!(self.held.editing, Some(Editing::Meta)) {
            self.open_meta(window, cx);
        }
        self.stage_cover(picture, cx);
    }

    /// `covered`: whether the paper book of the book at `at` holds a cover of its own.
    fn covered(&self, at: usize) -> bool {
        self.shown().is_some_and(|shown| {
            shown
                .paper_of(at)
                .is_some_and(|(_, paper)| !paper.cover.is_empty())
        })
    }

    /// `read_of`: the sitting the fields `key` names state, a time as [`clock_of`] reads it, or as
    /// typed for the record to refuse.
    fn read_of(&self, key: fn(&'static str) -> Key, cx: &App) -> Read {
        let text = |name| self.held.text(&key(name), cx);
        let time = |name| {
            let said = text(name);
            clock_of(&said).unwrap_or(said)
        };
        Read {
            day: text("day"),
            from: time("from"),
            to: time("to"),
            from_page: page_number(&text("from_page")),
            to_page: page_number(&text("to_page")),
        }
    }

    /// `log_sitting` logs the sitting the logging fields of the book at `at` state.
    pub(super) fn log_sitting(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(shown) = self.shown() else {
            return;
        };
        let Some((_, paper)) = shown.paper_of(at) else {
            return;
        };
        let (kindle, added) = (shown.serial(at).to_string(), paper.added.clone());
        self.log_on(kindle, added, cx);
    }

    /// `log_on` logs the sitting the logging fields state on the paper book `added` of the
    /// Kindle `kindle`.
    fn log_on(&mut self, kindle: String, added: String, cx: &mut Context<Self>) {
        let read = self.read_of(Key::Log, cx);
        if self
            .run(true, cx, |dir| {
                commands::log_sitting(dir, &kindle, &added, &read)
            })
            .is_some()
        {
            self.show(cx);
        }
    }

    /// `save_sitting` sets the logged sitting the sitting editor stands open on to what it states.
    pub(super) fn save_sitting(&mut self, cx: &mut Context<Self>) {
        let Some(Editing::Sitting(sitting)) = self.held.editing.clone() else {
            return;
        };
        let read = self.read_of(Key::Sitting, cx);
        if self
            .run(true, cx, |dir| {
                commands::edit_sitting(dir, &sitting.kindle, &sitting.logged, &read)
            })
            .is_none()
        {
            return;
        }
        self.held.editing = None;
        self.show(cx);
    }

    /// `save_copy` adds the paper copy of the book at `at`, of the pages its card states.
    pub(super) fn save_copy(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(shown) = self.shown() else {
            return;
        };
        let named = shown.named(at);
        self.copy_on(named.kindle, named.key, cx);
    }

    /// `copy_on` adds a paper copy of the Kindle `kindle`'s book `key`, of the pages the card
    /// states.
    fn copy_on(&mut self, kindle: String, key: String, cx: &mut Context<Self>) {
        let pages = page_number(&self.held.text(&Key::Copy, cx));
        if self
            .run(true, cx, |dir| {
                commands::copy_on_paper(dir, &kindle, &key, pages)
            })
            .is_none()
        {
            return;
        }
        self.held.editing = None;
        self.show(cx);
    }
}
