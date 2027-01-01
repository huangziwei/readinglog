//! `app`: the window. [`Root`] draws the route it stands on through [`screen::page`], keeps the
//! record as last built, polls for a Kindle plugged in and syncs it, and runs each of the
//! [`commands`] a page asks for; [`Shell`] lays the tip over it.

mod acts;
pub mod commands;
mod keys;
mod menu;
#[cfg(target_os = "macos")]
mod picker;
mod sync;

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyView, App, AppContext as _, AssetSource, Bounds, ClickEvent, Context, DragMoveEvent, Entity,
    ExternalPaths, FocusHandle, Focusable, InteractiveElement, IntoElement, MouseButton,
    MouseMoveEvent, ParentElement, Pixels, Point, PromptButton, PromptLevel, Render, ScrollEvent,
    ScrollHandle, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Task,
    TitlebarOptions, Window, WindowBounds, WindowOptions, canvas, div, point, px, relative, size,
};

use readinglog_native::date;
use readinglog_native::record::Record;

use crate::metadata::Undo;
use crate::screen::act::Key;
use crate::screen::style::{self, c};
use crate::screen::{self, Held, Look, Route, Shown, Ui};
use crate::widget::field;
use crate::workspace::{CONFIG_FILE, Workspace};
use commands::{Answer, Ask};
use keys::Follow;

/// `IDENTIFIER`: the app's bundle identifier, which names its folder of settings.
pub const IDENTIFIER: &str = "app.readinglog.desktop";

/// `LAST`: the file under the app's folder of settings naming the folder last opened.
const LAST: &str = "workspace";

/// `FOLDER`: the folder a first run keeps its record in, under Documents.
const FOLDER: &str = "Reading Log";

/// `SIDE`: the sidebar's width; the page column is the window less it.
pub const SIDE: f32 = 208.0;

/// `Stamp`: the folder, when each record and `CONFIG_FILE` were last written with the records'
/// sizes, and the clock's day: what [`Root::refresh`] builds the record again on.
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

/// `stamp`: the [`Stamp`] of `ws` as of `today`.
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

/// `home`: the user's home folder.
fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

/// `config_dir`: the app's folder of settings, `~/Library/Application Support/<IDENTIFIER>`.
fn config_dir() -> PathBuf {
    home()
        .join("Library")
        .join("Application Support")
        .join(IDENTIFIER)
}

/// `last`: the folder last opened, where it holds a `CONFIG_FILE`.
fn last() -> Option<PathBuf> {
    let file = config_dir().join(LAST);
    let dir = PathBuf::from(std::fs::read_to_string(file).ok()?.trim());
    dir.join(CONFIG_FILE).is_file().then_some(dir)
}

/// `remember` names `dir` as the folder last opened.
fn remember(dir: &Path) -> Answer<()> {
    let config = config_dir();
    std::fs::create_dir_all(&config).map_err(|e| e.to_string())?;
    std::fs::write(config.join(LAST), dir.to_string_lossy().as_bytes()).map_err(|e| e.to_string())
}

/// `forget` takes away the file naming the folder last opened, where one stands.
fn forget() -> Answer<()> {
    match std::fs::remove_file(config_dir().join(LAST)) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.to_string()),
        _ => Ok(()),
    }
}

/// `resources`: the bundle's `Contents/Resources`, beside the folder holding the binary.
fn resources() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.parent()?.join("Resources"))
}

/// `Assets`: the pictures the window draws that no file holds.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(match path {
            screen::plot::SLASHES => Some(Cow::Borrowed(screen::plot::SLASHES_SVG.as_bytes())),
            _ => None,
        })
    }

    fn list(&self, _path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(vec![screen::plot::SLASHES.into()])
    }
}

/// `run` opens the window.
pub fn run() {
    gpui_platform::application()
        .with_assets(Assets)
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            field::bind(cx);
            menu::set(cx);
            let bounds = Bounds::centered(None, size(px(1240.), px(820.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(860.), px(560.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Reading Log".into()),
                    ..Default::default()
                }),
                app_id: Some(IDENTIFIER.to_string()),
                ..Default::default()
            };
            let opened = cx.open_window(options, |window, cx| {
                cx.new(|cx| Shell::new(Opening::app(), window, cx))
            });
            cx.spawn(async move |cx| {
                if let Err(err) = opened.await {
                    eprintln!("!! the window could not open: {err:#}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
            cx.activate(true);
        });
}

/// `Opening`: how a window opens: on the folder last opened and the clock, polling for a Kindle,
/// or, drawn off the screen, on a folder, route, clock and Kindle given.
pub struct Opening {
    pub dir: Option<PathBuf>,
    pub route: Route,
    pub clock: Option<i64>,
    pub kindle: Option<String>,
    pub polls: bool,
}

impl Opening {
    fn app() -> Self {
        Self {
            dir: None,
            route: Route::Today,
            clock: None,
            kindle: None,
            polls: true,
        }
    }
}

/// `Tip`: the tip standing beside the pointer, 12 px words in the paper's colour on ink.
pub struct Tip {
    said: Option<(SharedString, Point<Pixels>)>,
    look: Look,
}

impl Render for Tip {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let Some((said, at)) = self.said.clone() else {
            return div().into_any_element();
        };
        let look = self.look;
        let viewport = window.viewport_size();
        let run = gpui::TextRun {
            len: said.len(),
            font: screen::style::Face::Sans.font("", gpui::FontWeight::NORMAL),
            color: c(look.paper),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window
            .text_system()
            .shape_line(said.clone(), px(12.), &[run], None);
        let (w, h) = (f32::from(line.width()) + 16.0, 12.0 * 1.45 + 8.0);
        let x = (f32::from(at.x) + 14.0).min(f32::from(viewport.width) - w - 8.0);
        let y = match f32::from(at.y) + 18.0 + h > f32::from(viewport.height) {
            true => f32::from(at.y) - h - 10.0,
            false => f32::from(at.y) + 18.0,
        };
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(6.))
            .bg(c(look.ink))
            .text_color(c(look.paper))
            .text_size(px(12.))
            .line_height(relative(1.45))
            .whitespace_nowrap()
            .child(said)
            .into_any_element()
    }
}

/// `Shell`: the window's root: [`Root`] drawn as it last was until it changes, the tip over it.
pub struct Shell {
    root: Entity<Root>,
    tip: Entity<Tip>,
}

impl Shell {
    pub fn new(opening: Opening, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let tip = cx.new(|_| Tip {
            said: None,
            look: Look::light(&readinglog_native::ui::paint::Palette::of(
                Default::default(),
            )),
        });
        let root = {
            let tip = tip.clone();
            cx.new(|cx| Root::new(opening, tip, window, cx))
        };
        Self { root, tip }
    }

    /// `root`: the page the window draws.
    pub fn root(&self) -> &Entity<Root> {
        &self.root
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let (width, height) = (f32::from(viewport.width) - SIDE, f32::from(viewport.height));
        self.root.update(cx, |root, cx| {
            if root.width != width || root.height != height {
                root.width = width;
                root.height = height;
                cx.notify();
            }
        });
        div()
            .size_full()
            .relative()
            .child(AnyView::from(self.root.clone()).cached(StyleRefinement::default().size_full()))
            .child(self.tip.clone())
    }
}

/// `Flash`: what the foot of the window says for a while: `wrong` marks a failure, and `act` a
/// button after it.
struct Flash {
    said: String,
    wrong: bool,
    act: Option<(String, After)>,
}

/// `After`: what a flash's button runs.
#[derive(Clone)]
enum After {
    /// `Elsewhere`: a folder chosen for the Kindle the cut serial names, then `Again` run there.
    Elsewhere(String, Again),
    /// `Undo`: the metadata rows given back, the route's filters following where `Follow` says,
    /// then the page drawn again.
    Undo(Vec<Undo>, Option<Follow>),
}

/// `Again`: what runs again in a folder chosen for a Kindle the last one did not take.
#[derive(Clone)]
enum Again {
    Import(Vec<PathBuf>),
    Sync(String),
}

/// `Root`: the page the window draws and everything it holds.
pub struct Root {
    dir: Option<PathBuf>,
    ws: Option<Workspace>,
    shown: Option<(Stamp, Arc<Shown>)>,
    route: Route,
    /// `drawn`: the route last drawn, which a route of another scrolls to the top from.
    drawn: Option<Route>,
    /// `kindle`: the cut serial of the Kindle plugged in, as the last poll found it; `polled`,
    /// whether a poll has answered.
    kindle: Option<String>,
    polled: bool,
    /// `synced`: the Kindle a sync last ran for, while it stays plugged in.
    synced: Option<String>,
    clock: Option<i64>,
    today: i64,
    held: Held,
    flash: Option<Flash>,
    flashing: Option<Task<()>>,
    resyncing: Option<Task<()>>,
    polling: Option<Task<()>>,
    searching: Option<Task<()>>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    ui: Ui,
    tip: Entity<Tip>,
    /// `width` and `height`: the page column's width, the window less the sidebar, and the
    /// window's height.
    pub width: f32,
    pub height: f32,
    /// `arrows`: the routes the page's arrows step to, which `ArrowLeft` and `ArrowRight` take.
    arrows: (Option<Route>, Option<Route>),
    /// `pickable`: Books' tiles in the order drawn, by their place in `Stats::books`.
    pickable: Vec<usize>,
    /// `was`: the field holding the keys as the page was last drawn.
    was: Option<Key>,
    /// `refocus`: the field the keys go to once the page is drawn again, all its words selected
    /// where the flag says so; `Key::Rename` naming no name names the first rename field drawn.
    refocus: Option<(Key, bool)>,
    /// `part`: the part of a book page the slim bar's chip lights, empty for none.
    part: &'static str,
    /// `dragging`: whether files are dragged over the window.
    dragging: bool,
    /// `nearest`: the tracked part scrolled into view the nearest way once the page is drawn.
    nearest: Option<&'static str>,
}

impl Focusable for Root {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Root {
    fn new(
        opening: Opening,
        tip: Entity<Tip>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let asked = cx.weak_entity();
        let told = cx.weak_entity();
        let tipping = tip.downgrade();
        let ui = Ui::new(
            move |act, window, cx| {
                let _ = asked.update(cx, |root, cx| root.act(act, window, cx));
            },
            move |said, at, _, cx| {
                let _ = tipping.update(cx, |tip, cx| {
                    let now = said.map(|said| (said, at));
                    if tip.said != now {
                        tip.said = now;
                        cx.notify();
                    }
                });
            },
            move |key, said, window, cx| {
                let _ = told.update(cx, |root, cx| root.said(key, said, window, cx));
            },
        );
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let viewport = window.viewport_size();
        let today = opening.clock.unwrap_or_else(|| date::now().0);
        let mut root = Self {
            dir: opening.dir,
            ws: None,
            shown: None,
            route: opening.route,
            drawn: None,
            kindle: opening.kindle,
            polled: false,
            synced: None,
            clock: opening.clock,
            today,
            held: Held::default(),
            flash: None,
            flashing: None,
            resyncing: None,
            polling: None,
            searching: None,
            scroll: ScrollHandle::new(),
            focus,
            ui,
            tip,
            width: f32::from(viewport.width) - SIDE,
            height: f32::from(viewport.height),
            arrows: (None, None),
            pickable: Vec::new(),
            was: None,
            refocus: None,
            part: "",
            dragging: false,
            nearest: None,
        };
        root.held.blocks.scroll = root.scroll.clone();
        root.held.blocks.window = Some(cx.entity_id());
        root.refresh(cx);
        if opening.polls {
            root.poll(cx);
        }
        root
    }

    /// `folder`: the folder the window shows: the one held, the one [`last`] names where none is
    /// held, or `FOLDER` under Documents, made by the first import into it.
    fn folder(&mut self) -> PathBuf {
        if let Some(dir) = &self.dir {
            return dir.clone();
        }
        let dir = last().unwrap_or_else(|| home().join("Documents").join(FOLDER));
        self.dir = Some(dir.clone());
        dir
    }

    /// `refresh` opens the folder again and builds the record for the screens as of the clock's
    /// day, again only where its [`stamp`] has moved.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let dir = self.folder();
        let ws = match Workspace::open(&dir) {
            Ok(ws) => ws,
            Err(err) => {
                self.flash(&commands::said(err), true, None, cx);
                return;
            }
        };
        self.held.blocks.stale();
        let today = self.clock.unwrap_or_else(|| date::now().0);
        self.today = today;
        let now = stamp(&ws, today);
        if !matches!(&self.shown, Some((at, _)) if *at == now) {
            self.shown = Shown::of(&ws, today).map(|built| (now, Arc::new(built)));
        }
        self.ws = Some(ws);
    }

    /// `show` draws the route again off the record as it stands, as a page drawn afresh: no editor
    /// open, no book picked, no cover chosen, no tip stated, every field but the search made again.
    fn show(&mut self, cx: &mut Context<Self>) {
        self.tip.update(cx, |tip, cx| {
            tip.said = None;
            cx.notify();
        });
        self.held.close();
        self.held.picked.clear();
        self.held.picked_last = None;
        self.held.cover = None;
        self.held.kindle = None;
        self.held.shut = None;
        self.held.drop(|key| *key != Key::Search);
        self.was = None;
        self.part = "";
        self.refresh(cx);
        cx.notify();
    }

    /// `pickable`: Books' tiles as last drawn, by their place in `Stats::books`.
    pub fn pickable(&self) -> &[usize] {
        &self.pickable
    }

    /// `scroll`: the page column's scroll handle.
    pub fn scroll(&self) -> &ScrollHandle {
        &self.scroll
    }

    /// `press` runs `act` as a click on an element taking it does.
    pub fn press(&mut self, act: screen::Act, window: &mut Window, cx: &mut Context<Self>) {
        self.act(act, window, cx);
    }

    /// `go` draws `to`, unless it is the route standing.
    fn go(&mut self, to: Route, cx: &mut Context<Self>) {
        if to.link() == self.route.link() {
            return;
        }
        self.route = to;
        self.show(cx);
    }

    /// `shown`: the record the page draws, where it holds a sitting.
    fn shown(&self) -> Option<Arc<Shown>> {
        self.shown.as_ref().map(|(_, built)| built.clone())
    }

    /// `at`: the book a book page stands for, by its place in `Stats::books`.
    fn at(&self) -> Option<usize> {
        match &self.route {
            Route::Book { key, .. } => self.shown.as_ref()?.1.book(key),
            _ => None,
        }
    }

    /// `run`: what `command` answers on the folder shown, `None` once its failure is flashed;
    /// `writes`, for a command writing rows a Kindle plugged in takes at its next sync, sets a
    /// quiet one going.
    fn run<T>(
        &mut self,
        writes: bool,
        cx: &mut Context<Self>,
        command: impl FnOnce(&Path) -> Answer<T>,
    ) -> Option<T> {
        let dir = self.folder();
        let answer = command(&dir);
        self.held.blocks.forget();
        match answer {
            Ok(answer) => {
                if writes {
                    self.resync(cx);
                }
                Some(answer)
            }
            Err(err) => {
                self.flash(&err, true, None, cx);
                None
            }
        }
    }

    /// `ask` asks `ask` in a warning dialog, running `then` once it is answered yes.
    fn ask(
        &mut self,
        ask: Ask,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Root, &mut Window, &mut Context<Root>) + 'static,
    ) {
        let answers = [
            PromptButton::Ok(ask.yes.into()),
            PromptButton::Cancel(ask.no.into()),
        ];
        let answer = window.prompt(
            PromptLevel::Warning,
            &ask.asked,
            Some(&ask.note),
            &answers,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update_in(cx, |root, window, cx| then(root, window, cx));
            }
        })
        .detach();
    }

    /// `flash` says `said` at the foot of the window: 4 s, or 9 s where `wrong` or `act` stands.
    fn flash(
        &mut self,
        said: &str,
        wrong: bool,
        act: Option<(String, After)>,
        cx: &mut Context<Self>,
    ) {
        let long = wrong || act.is_some();
        self.flash = Some(Flash {
            said: said.to_string(),
            wrong,
            act,
        });
        let wait = Duration::from_millis(if long { 9000 } else { 4000 });
        self.flashing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |root, cx| {
                root.flash = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// `after` runs a flash's button.
    fn after(&mut self, after: After, cx: &mut Context<Self>) {
        self.flash = None;
        cx.notify();
        match after {
            After::Elsewhere(kindle, again) => self.choose_folder(Some(kindle), Some(again), cx),
            After::Undo(undone, back) => {
                if self
                    .run(true, cx, |dir| commands::undo_metadata(dir, &undone))
                    .is_none()
                {
                    return;
                }
                if let Some(back) = back {
                    self.route = back.of(&self.route);
                }
                self.show(cx);
            }
        }
    }

    /// `pressed`: the mouse down where nothing takes it, the field holding the keys letting go of
    /// them.
    fn pressed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    /// `cover_at`: the cover a drop at `at` lands on: `Some(false)` the add form's well,
    /// `Some(true)` a paper book's on its page.
    fn cover_at(&self, at: Point<Pixels>) -> Option<bool> {
        let marks = self.held.marks.borrow();
        let on = |name: &str| marks.get(name).is_some_and(|bounds| bounds.contains(&at));
        match (on("well"), on("cover")) {
            (true, _) => Some(false),
            (_, true) => Some(true),
            _ => None,
        }
    }

    /// `dragged`: files dragged to `at`, the cover under it lit.
    fn dragged(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let lit = self.cover_at(at);
        if !self.dragging || lit != self.held.lit {
            self.dragging = true;
            self.held.lit = lit;
            cx.notify();
        }
    }

    /// `dropped`: `paths` dropped where the pointer stands: the first the cover it lands on, or
    /// every one brought in.
    fn dropped(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let on = self.cover_at(window.mouse_position());
        self.dragging = false;
        self.held.lit = None;
        cx.notify();
        match on {
            Some(hero) => {
                if let Some(picture) = paths.into_iter().next() {
                    self.drop_cover(hero, picture, window, cx);
                }
            }
            None => self.bring(paths, cx),
        }
    }

    /// `nearest_scroll` scrolls the part `name` tracks into view the nearest way.
    fn nearest_scroll(&self, name: &'static str) {
        let Some(part) = self.held.marks.borrow().get(name).copied() else {
            return;
        };
        let view = self.scroll.bounds();
        let by = match (part.top() < view.top(), part.bottom() > view.bottom()) {
            (true, _) => part.top() - view.top(),
            (false, true) => (part.bottom() - view.bottom()).min(part.top() - view.top()),
            _ => return,
        };
        self.scroll_by(by);
    }

    /// `jump` scrolls the part `name` tracks to the top of the view.
    fn jump(&self, name: &'static str) {
        let Some(part) = self.held.marks.borrow().get(name).copied() else {
            return;
        };
        self.scroll_by(part.top() - self.scroll.bounds().top());
    }

    /// `scroll_by` scrolls the page `by` down, held inside it.
    fn scroll_by(&self, by: Pixels) {
        let offset = self.scroll.offset();
        let most = self.scroll.max_offset().y;
        let y = (offset.y - by).max(-most).min(px(0.));
        self.scroll.set_offset(point(offset.x, y));
    }
}

/// `slim_of`: what the slim bar of a book page stands as, the page's parts tracked at `marks` in
/// `view`: `None` while the hero shows; else the part a band 30 % to 40 % down `view` crosses,
/// `part` where none does.
fn slim_of(
    marks: &HashMap<&'static str, Bounds<Pixels>>,
    view: Bounds<Pixels>,
    part: &'static str,
) -> Option<&'static str> {
    let hero = marks.get("hero")?;
    if hero.bottom() > view.top() && hero.top() < view.bottom() {
        return None;
    }
    let (top, bottom) = (
        view.top() + view.size.height * 0.3,
        view.top() + view.size.height * 0.4,
    );
    let lit = ["kindles", "journal"].into_iter().rfind(|name| {
        marks
            .get(name)
            .is_some_and(|at| at.top() < bottom && at.bottom() > top)
    });
    Some(lit.unwrap_or(part))
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = self
            .held
            .fields
            .borrow()
            .iter()
            .find(|(_, field)| field.read(cx).is_focused(window))
            .map(|(key, _)| key.clone());
        self.held.focused = now.clone();
        if now != self.was {
            let was = std::mem::replace(&mut self.was, now.clone());
            cx.defer_in(window, move |root, _, cx| root.moved(was, now, cx));
        }
        if !cx.has_active_drag() {
            self.dragging = false;
            self.held.lit = None;
        }
        self.held.marks.borrow_mut().clear();
        self.held.used.borrow_mut().clear();
        let Some(ws) = self.ws.as_ref() else {
            return div().size_full().into_any_element();
        };
        let left = self.drawn.as_ref().map(Route::link) != Some(self.route.link());
        let top = left && self.held.focused != Some(Key::Search);
        if top {
            self.scroll.set_offset(point(px(0.), px(0.)));
        }
        if left {
            self.held.strip.take();
            self.drawn = Some(self.route.clone());
        }
        let shown = self.shown();
        let page = self.held.page(
            self.route.link(),
            [self.width, self.height],
            window.scale_factor(),
            shown.as_ref().map_or(0, |shown| shown.id),
            self.kindle.clone(),
        );
        let drawn = self
            .held
            .blocks
            .drawn(&page, top, |key| self.held.text(key, cx));
        self.held.blocks.frame(page, drawn, left);
        let page = screen::page(
            shown.as_deref(),
            ws,
            &self.route,
            self.width,
            self.height,
            self.kindle.as_deref(),
            &self.ui,
            &self.held,
            cx,
        );
        if self.held.blocks.whole {
            let used = self.held.used.borrow();
            let kept = |key: &Key| used.contains(key) || matches!(key, Key::Paper(_) | Key::Copy);
            self.held.fields.borrow_mut().retain(|key, _| kept(key));
            self.held.was.borrow_mut().retain(|key, _| kept(key));
        }
        if let Some((key, all)) = self.refocus.take() {
            let key = match &key {
                Key::Rename(name) if name.is_empty() => self
                    .held
                    .used
                    .borrow()
                    .iter()
                    .find(|key| matches!(key, Key::Rename(_)))
                    .cloned(),
                _ => Some(key),
            };
            let field = key.and_then(|key| {
                self.held
                    .fields
                    .borrow()
                    .iter()
                    .find(|(held, _)| held.same(&key))
                    .map(|(_, field)| field.clone())
            });
            if let Some(field) = field {
                cx.defer_in(window, move |_, window, cx| {
                    field.update(cx, |field, cx| field.focus(all, window, cx))
                });
            }
        }
        if let Some(name) = self.nearest.take() {
            cx.defer_in(window, move |root, _, cx| {
                root.nearest_scroll(name);
                cx.notify();
            });
        }
        {
            let focus = self.focus.clone();
            cx.defer_in(window, move |_, window, cx| {
                if window.focused(cx).is_none() {
                    window.focus(&focus, cx);
                }
            });
        }
        self.arrows = page.arrows.clone();
        self.pickable = page.pickable.clone();
        window.set_window_title(&page.title);
        let look = page.look;
        self.tip.update(cx, |tip, _| tip.look = look);
        let viewport = window.viewport_size();
        let flash = self.flash.as_ref().map(|flash| {
            let act = flash.act.clone();
            div()
                .absolute()
                .bottom(px(35.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("flash")
                        .max_w(px(f32::from(viewport.width) * 0.5))
                        .px(px(16.))
                        .py(px(9.))
                        .rounded(px(9.))
                        .bg(c(if flash.wrong { look.mark } else { look.ink }))
                        .text_color(c(look.paper))
                        .text_size(px(13.))
                        .line_height(relative(1.45))
                        .shadow(vec![style::drop(6., 20., 0., gpui::hsla(0., 0., 0., 0.2))])
                        .occlude()
                        .flex()
                        .items_center()
                        .child(div().min_w_0().child(flash.said.clone()))
                        .when_some(act, |this, (label, after)| {
                            this.child(
                                div()
                                    .id("flash-act")
                                    .flex_none()
                                    .ml(px(4.))
                                    .px(px(7.))
                                    .py(px(1.))
                                    .rounded(px(5.))
                                    .border_1()
                                    .border_color(style::ca(look.paper, 0.5))
                                    .cursor_pointer()
                                    .child(label)
                                    .on_click(cx.listener(move |root, _: &ClickEvent, _, cx| {
                                        root.after(after.clone(), cx)
                                    })),
                            )
                        }),
                )
        });
        let slim = page.slim.filter(|_| self.held.slim.is_some()).map(|bar| {
            div()
                .absolute()
                .top_0()
                .left(px(SIDE))
                .right_0()
                .occlude()
                .child(bar)
        });
        let veil = (self.dragging && self.held.lit.is_none()).then(|| {
            div()
                .absolute()
                .top(px(10.))
                .left(px(10.))
                .right(px(10.))
                .bottom(px(10.))
                .rounded(px(16.))
                .border(px(3.))
                .border_dashed()
                .border_color(c(look.accent))
                .bg(style::ca(look.paper, 0.7))
        });
        let watch = {
            let root = cx.weak_entity();
            let marks = self.held.marks.clone();
            let scroll = self.scroll.clone();
            let (slim, part) = (self.held.slim, self.part);
            canvas(
                move |_, _, cx| {
                    let now = slim_of(&marks.borrow(), scroll.bounds(), part);
                    if now != slim {
                        cx.defer(move |cx| {
                            let _ = root.update(cx, |root, cx| {
                                root.held.slim = now;
                                if let Some(lit) = now.filter(|lit| !lit.is_empty()) {
                                    root.part = lit;
                                }
                                cx.notify();
                            });
                        });
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_0()
        };
        // `sheet`: what `main` scrolls, keeping from it a swipe straight across: GPUI takes one for
        // a scroll down on a column with no way across.
        let sheet = div()
            .pt(px(30.))
            .px(px(40.))
            .pb(px(60.))
            .on_scroll(|event: &ScrollEvent, window, cx| {
                if event.delta.pixel_delta(window.line_height()).y == px(0.) {
                    cx.stop_propagation();
                }
            })
            .child(page.main);
        let main = div()
            .id("main")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .on_scroll(cx.listener(|root, event: &ScrollEvent, window, cx| {
                root.ui.tell_tip(None, event.position, window, cx)
            }))
            .child(sheet);
        style::body(&look, &page.lang)
            .id("root")
            .size_full()
            .relative()
            .flex()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|root, _, window, cx| root.pressed(window, cx)),
            )
            .on_mouse_move(cx.listener(|root, event: &MouseMoveEvent, window, cx| {
                root.ui.tell_tip(None, event.position, window, cx)
            }))
            .on_hover(cx.listener(|root, hovered: &bool, window, cx| {
                if !hovered {
                    root.ui.tell_tip(None, point(px(0.), px(0.)), window, cx)
                }
            }))
            .on_drag_move::<ExternalPaths>(cx.listener(
                |root, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                    root.dragged(event.event.position, cx)
                },
            ))
            .on_drop(cx.listener(|root, paths: &ExternalPaths, window, cx| {
                root.dropped(paths.paths().to_vec(), window, cx)
            }))
            .child(page.side)
            .child(main)
            .children(slim)
            .children(veil)
            .children(flash)
            .child(watch)
            .into_any_element()
    }
}
