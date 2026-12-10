//! What comes into the record from outside the window: a backup or a Kindle's folder brought in,
//! a Kindle synced as it is plugged in and quietly after an edit, a folder chosen, a file picked.

use std::path::PathBuf;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::oneshot;
use gpui::{AppContext as _, Context};

use readinglog_native::date;

use super::{After, Again, Root, commands, remember, resources};
use crate::screen::Words;
use crate::screen::act::Card;

impl Root {
    /// `picked`: a panel picking a file of `kinds` (any where empty), or a folder where `folders`,
    /// stating `message`; its answer `None` where it is cancelled.
    pub(super) fn picked(
        &self,
        kinds: &[&str],
        message: Option<String>,
        folders: bool,
    ) -> oneshot::Receiver<Option<PathBuf>> {
        #[cfg(target_os = "macos")]
        {
            super::picker::pick(super::picker::Pick {
                folders,
                kinds,
                message,
            })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (kinds, message, folders);
            let (done, answer) = oneshot::channel();
            let _ = done.send(None);
            answer
        }
    }

    /// `choose_folder` shows the folder picked from here on, the panel stating the Kindle the cut
    /// serial `kindle` names where one is given; `again` runs in it once it is picked.
    pub(super) fn choose_folder(
        &mut self,
        kindle: Option<String>,
        again: Option<Again>,
        cx: &mut Context<Self>,
    ) {
        let message = kindle
            .filter(|serial| !serial.is_empty())
            .zip(self.ws.as_ref())
            .map(|(serial, ws)| {
                Words::of(ws.config.lang())
                    .folder_for
                    .replace("{kindle}", &crate::kindles::named(&serial))
            });
        let picked = self.picked(&[], message, true);
        cx.spawn(async move |this, cx| {
            let Ok(Some(dir)) = picked.await else {
                return;
            };
            let _ = this.update(cx, |root, cx| {
                if let Err(err) = remember(&dir) {
                    root.flash(&err, true, None, cx);
                    return;
                }
                root.dir = Some(dir);
                root.shown = None;
                root.show(cx);
                match again {
                    Some(Again::Import(paths)) => root.bring(paths, cx),
                    Some(Again::Sync(serial)) => root.sync(serial, false, cx),
                    None => {}
                }
            });
        })
        .detach();
    }

    /// `made`: the folder shown, made where it stands nowhere yet and named as the one last
    /// opened; `None` once why not is told through `wrong`.
    fn made(&mut self, wrong: impl FnOnce(&mut Root, String)) -> Option<PathBuf> {
        let dir = self.folder();
        match std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|_| remember(&dir))
        {
            Ok(()) => Some(dir),
            Err(err) => {
                wrong(self, err);
                None
            }
        }
    }

    /// `bring` imports `paths`, flashes what the record gained, and draws the route again; one
    /// naming a Kindle this folder does not take is offered a folder of its own.
    pub(super) fn bring(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let Some(dir) = self.made(|root, err| root.flash(&err, true, None, cx)) else {
            return;
        };
        let taking = paths.clone();
        let work = cx.background_spawn(async move { commands::import(&dir, &taking) });
        cx.spawn(async move |this, cx| {
            let said = work.await;
            let _ = this.update(cx, |root, cx| match said {
                Err(err) => root.flash(&err, true, None, cx),
                Ok(said) if !said.act.is_empty() => root.flash(
                    &said.flash,
                    true,
                    Some((
                        said.act,
                        After::Elsewhere(said.kindle, Again::Import(paths)),
                    )),
                    cx,
                ),
                Ok(said) => {
                    root.flash(&said.flash, false, None, cx);
                    root.show(cx);
                }
            });
        })
        .detach();
    }

    /// `tell` sets the card of the Kindle `serial` names to `line`, `busy` or `wrong`; flashed
    /// where it is wrong and no card of it is drawn.
    fn tell(&mut self, serial: &str, line: &str, busy: bool, wrong: bool, cx: &mut Context<Self>) {
        self.held.card = Some(Card {
            serial: serial.to_string(),
            line: line.to_string(),
            busy,
            wrong,
        });
        if wrong && self.kindle.as_deref() != Some(serial) {
            self.flash(line, true, None, cx);
        }
        cx.notify();
    }

    /// `sync` syncs the Kindle `serial` names as [`commands::sync_kindle`] does, its card told each
    /// part, flashing what came in and drawing again where it says anything; `quiet` says nothing
    /// where nothing came in, and offers a Kindle this folder does not take no folder of its own.
    pub(super) fn sync(&mut self, serial: String, quiet: bool, cx: &mut Context<Self>) {
        self.synced = Some(serial.clone());
        let Some(dir) = self.made(|root, err| root.tell(&serial, &err, false, true, cx)) else {
            return;
        };
        let (told, mut lines) = futures::channel::mpsc::unbounded::<String>();
        let at = serial.clone();
        let work = cx.background_spawn(async move {
            commands::sync_kindle(&dir, resources(), &at, quiet, |line| {
                let _ = told.unbounded_send(line);
            })
        });
        cx.spawn(async move |this, cx| {
            while let Some(line) = lines.next().await {
                let _ = this.update(cx, |root, cx| root.tell(&serial, &line, true, false, cx));
            }
            let said = work.await;
            let _ = this.update(cx, |root, cx| match said {
                Err(err) => root.tell(&serial, &err, false, true, cx),
                Ok(said) => {
                    root.tell(&serial, &said.card, false, said.refused, cx);
                    if !said.act.is_empty() {
                        root.flash(
                            &said.flash,
                            true,
                            Some((
                                said.act,
                                After::Elsewhere(serial.clone(), Again::Sync(serial)),
                            )),
                            cx,
                        );
                        return;
                    }
                    if said.flash.is_empty() {
                        return;
                    }
                    root.flash(&said.flash, false, None, cx);
                    root.show(cx);
                }
            });
        })
        .detach();
    }

    /// `resync` syncs the Kindle plugged in quietly once the window rests 3 s, after a command
    /// writing rows it takes at its next sync; each later one sets the wait going again, and a
    /// field composing or an editor open puts it off.
    pub(super) fn resync(&mut self, cx: &mut Context<Self>) {
        self.resyncing = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let Ok(busy) = this.update(cx, |root, cx| root.held.busy(cx)) else {
                    return;
                };
                if !busy {
                    break;
                }
            }
            let _ = this.update(cx, |root, cx| {
                if let Some(serial) = root.kindle.clone() {
                    root.sync(serial, true, cx);
                }
            });
        }));
    }

    /// `poll` asks every 3 s which Kindle is plugged in and the clock's day, taken by [`polled`];
    /// it asks nothing while a field composes or an editor stands open.
    ///
    /// [`polled`]: Root::polled
    pub(super) fn poll(&mut self, cx: &mut Context<Self>) {
        self.polling = Some(cx.spawn(async move |this, cx| {
            loop {
                let busy = this
                    .update(cx, |root, cx| root.held.busy(cx))
                    .unwrap_or(true);
                if !busy {
                    let plugged = cx.background_spawn(async { commands::kindle() }).await;
                    let day = date::now().0;
                    let gone = this
                        .update(cx, |root, cx| root.polled(plugged, day, cx))
                        .is_err();
                    if gone {
                        return;
                    }
                }
                cx.background_executor().timer(Duration::from_secs(3)).await;
            }
        }));
    }

    /// `polled` takes what a poll found: `plugged`, the Kindle plugged in, and `day`, the clock's.
    /// The page is drawn again where either moved, and a Kindle arriving is synced.
    fn polled(&mut self, plugged: Option<String>, day: i64, cx: &mut Context<Self>) {
        let today = self.clock.unwrap_or(day);
        let moved = plugged != self.kindle || (self.polled && today != self.today);
        let first = !self.polled;
        self.polled = true;
        self.kindle = plugged.clone();
        let arriving = plugged.is_some() && plugged != self.synced;
        if plugged.is_none() {
            self.synced = None;
        }
        if arriving {
            self.synced = plugged.clone();
        }
        if arriving || plugged.is_none() {
            self.held.card = plugged.as_ref().map(|serial| Card {
                serial: serial.clone(),
                ..Default::default()
            });
        }
        if moved {
            match first {
                true => cx.notify(),
                false => self.show(cx),
            }
        }
        if let Some(serial) = plugged.filter(|_| arriving) {
            self.sync(serial, false, cx);
        }
    }
}
