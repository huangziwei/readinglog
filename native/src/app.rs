//! [`App`]: the run loop, what is drawn and what a touch does to it; [`App::draw`] redraws the
//! whole screen and presents it in one [`Framebuffer::send_update`].

use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::Result;

use crate::date;
use crate::eink::buttons::PageButton;
use crate::eink::fb::{Framebuffer, MxcfbRect, WAVEFORM_MODE_GC16};
use crate::eink::input::{Input, InputEvent};
use crate::eink::screenshot;
use crate::eink::touch::{SwipeDir, TouchEvent, classify_swipe};
use crate::lang::Lang;
use crate::metadata::By;
use crate::settings::{Scope, Settings, SittingFloor};
use crate::stats::Stats;
use crate::ui::chrome::{self, Tab};
use crate::ui::cover::Covers;
use crate::ui::text::TextRenderer;
use crate::ui::theme::Theme;
use crate::update::{self, Doing, Outcome};
use crate::view::{self, Ctx, Hit, State};

/// `BANNER_REDRAW`: the shortest time between two repaints of the update banner.
const BANNER_REDRAW: Duration = Duration::from_millis(700);

/// `OUTCOME_LINGER`: how long an outcome banner stays up, a tap ending it sooner.
const OUTCOME_LINGER: Duration = Duration::from_secs(12);

pub struct App {
    theme: Theme,
    /// `lang`: the language drawn in, from [`Settings::language`].
    lang: Lang,
    settings: Settings,
    text: TextRenderer,
    covers: Covers,
    record: crate::record::Record,
    stats: Stats,
    state: State,
    today: i64,
    now: i64,
    /// `colour`: what `eink::fb::has_cfa` answered at startup.
    colour: bool,
    /// `dir`: where the record and the backups beside it live.
    dir: std::path::PathBuf,
    /// `listed`: the backups on the list, as [`App::set_backups`] read them.
    listed: Vec<view::backups::Listed>,
    /// `hits`: where every touchable thing was on the last frame.
    hits: Vec<(Hit, crate::ui::paint::Rect)>,
    /// `keyboard`: whether the on-screen keyboard stands, as [`App::reconcile_keyboard`] sets it.
    keyboard: bool,
    /// `lipc`: the service the keyboard sets IME properties on, opened with the first keyboard.
    lipc: Option<crate::lipc::Service>,
    /// `seen`: the record's file as this app last read or wrote it.
    seen: Option<crate::record::Seen>,
    /// `followed`: when [`App::follow_record`] last looked at the file.
    followed: Option<Instant>,
}

/// `FOLLOW_EVERY`: the least time between two of [`App::follow_record`]'s looks at the file.
const FOLLOW_EVERY: Duration = Duration::from_secs(1);

impl App {
    pub fn new(record: crate::record::Record, theme: Theme, text: TextRenderer) -> Self {
        let (today, now) = date::now();
        let settings = Settings::load(Lang::detect());
        let settings_scope = settings.scope;
        let stats = Stats::drawn(
            &record,
            today,
            settings.show_unidentified,
            settings.stats_from,
            settings.sitting_floor,
        );
        // `colour` gates the schemes.
        let colour = crate::eink::fb::has_cfa();
        Self {
            theme,
            lang: settings.language,
            settings,
            text,
            covers: Covers::default(),
            record,
            stats,
            colour,
            dir: std::path::PathBuf::from(crate::record::RECORD_DIR),
            listed: Vec::new(),
            state: State {
                // `settings_scope`, the list the last launch's search showed.
                scope: settings_scope,
                ..State::new(today)
            },
            today,
            now,
            hits: Vec::new(),
            keyboard: false,
            lipc: None,
            seen: None,
            followed: None,
        }
    }

    /// `set_seen` takes `seen` as the record's file when it was read.
    pub fn set_seen(&mut self, seen: Option<crate::record::Seen>) {
        self.seen = seen;
    }

    /// `follow_record` takes the notes and corrections written into the record's file since this
    /// app last read or wrote it, once each [`FOLLOW_EVERY`], and answers whether anything moved.
    fn follow_record(&mut self) -> bool {
        if self.followed.is_some_and(|at| at.elapsed() < FOLLOW_EVERY) {
            return false;
        }
        self.followed = Some(Instant::now());
        if !self.record.follow(&self.dir, &mut self.seen) {
            return false;
        }
        self.build_stats();
        true
    }

    /// `leave` writes the record again where its file moved since this app last read or wrote it,
    /// keeping what each holds.
    fn leave(&mut self) {
        if crate::record::Seen::of(&self.dir) == self.seen {
            return;
        }
        if let Err(err) = self.record.keep(&self.dir, &mut self.seen) {
            eprintln!("!! leave: the record was not written: {err:#}");
        }
    }

    /// `drawn`: what the stats hold, as the launch line's field: books drawn, then the reading on
    /// unidentified books, in seconds.
    pub fn drawn(&self) -> String {
        let mut out = format!("draw={}b", self.stats.books.len());
        if self.stats.unidentified_seconds > 0 {
            let _ = write!(
                out,
                "/{}u{}s",
                self.stats.unidentified_books(),
                self.stats.unidentified_seconds
            );
        }
        if self.stats.skipped_seconds > 0 {
            let _ = write!(out, "/{}x", self.stats.skipped_seconds);
        }
        out
    }

    /// `ui_script`: the script the window's words are set in, as `view::Ctx::ui_script` answers.
    fn ui_script(&self) -> crate::font::Script {
        crate::font::Script::of_language(self.lang.language_tag())
    }

    /// `build_stats` totals the record again as it is drawn, at the day and the settings held.
    fn build_stats(&mut self) {
        self.stats = Stats::drawn(
            &self.record,
            self.today,
            self.settings.show_unidentified,
            self.settings.stats_from,
            self.settings.sitting_floor,
        );
        self.state.whole = None;
    }

    /// `set_text_size` draws at `size`, whatever is stored.
    pub fn set_text_size(&mut self, size: crate::settings::TextSize) {
        self.settings.text_size = size;
        self.theme = Theme::sized(self.theme.screen.w as u32, self.theme.screen.h as u32, size);
    }

    /// `took_size` sizes `theme` again to `fb` and the stored `text_size`.
    fn took_size(&mut self, fb: &Framebuffer) {
        self.theme = Theme::sized(fb.var.xres, fb.var.yres, self.settings.text_size);
    }

    /// `set_language` draws in `lang`, past `Lang::detect`.
    pub fn set_language(&mut self, lang: Lang) {
        self.lang = lang;
        self.settings.language = lang;
    }

    /// `set_unidentified` counts the sittings on unidentified books in every total, or none.
    pub fn set_unidentified(&mut self, show: bool) {
        self.settings.show_unidentified = show;
        self.build_stats();
    }

    /// `set_sitting_floor` counts a sitting of at least `floor` as reading.
    pub fn set_sitting_floor(&mut self, floor: SittingFloor) {
        self.settings.sitting_floor = floor;
        self.build_stats();
    }

    /// `set_stats_from` takes the stats from `from`, and totals them again.
    pub fn set_stats_from(&mut self, from: crate::settings::StatsFrom) {
        self.settings.stats_from = from;
        self.build_stats();
    }

    /// `set_uncovered` lists the books no cover can be drawn for, or leaves them off the lists.
    pub fn set_uncovered(&mut self, show: bool) {
        self.settings.show_uncovered = show;
    }

    /// `set_week_start` opens the week on `start`, whatever is stored.
    pub fn set_week_start(&mut self, start: crate::settings::WeekStart) {
        self.settings.week_start = start;
    }

    /// `set_color_scheme` draws in `scheme`, whatever is stored.
    pub fn set_color_scheme(&mut self, scheme: crate::settings::ColorScheme) {
        self.settings.color_scheme = scheme;
    }

    /// `set_colour` draws with `colour`, whatever `eink::fb::has_cfa` answered.
    pub fn set_colour(&mut self, colour: bool) {
        self.colour = colour;
    }

    /// `set_clock` draws against a clock at `now` seconds into `today`.
    pub fn set_clock(&mut self, today: i64, now: i64) {
        self.today = today;
        self.now = now;
        self.state.day = today;
        self.build_stats();
    }

    /// `show` sets `state.tab` and `state.book`.
    pub fn show(&mut self, tab: Tab, book: Option<usize>) {
        self.state.tab = tab;
        self.state.book = book;
    }

    /// `ask` puts a question up over the book it names, or takes one down.
    pub fn ask(&mut self, asked: Option<(usize, view::Ask)>) {
        self.state.asked = asked;
    }

    /// `ask_about` puts one of the config page's questions up, gathering the figures it states, or
    /// takes one down.
    pub fn ask_about(&mut self, about: Option<view::Act>) {
        match about {
            Some(about) => {
                self.ask_question(about);
            }
            None => self.state.confirm = None,
        }
    }

    /// `set_config_page` draws the settings at `page`, whatever it was left on.
    pub fn set_config_page(&mut self, page: usize) {
        self.state.config_page = page;
    }

    /// `set_backups` reads the backups and lists them over the config page, from the row at `from`,
    /// or takes the list down.
    pub fn set_backups(&mut self, from: Option<usize>) {
        self.state.backups = from;
        if from.is_some() {
            self.listed = view::config::Summary::listed(&self.dir, self.lang);
        }
    }

    /// `set_book_tab` draws the open book at `tab`, whatever it was left on, with its journal
    /// opened `from` rows down.
    pub fn set_book_tab(&mut self, tab: view::BookTab, from: usize) {
        self.state.book_tab = tab;
        self.state.journal_from = from;
    }

    /// `set_entry` draws the open book's journal with the row `row` places down open on a page of
    /// its own, at its page `page`.
    pub fn set_entry(&mut self, row: usize, page: usize) {
        self.state.journal_entry = Some(view::journal::Entry { row, page });
    }

    /// `set_journal_way` draws the open book's journal from `order`'s own end.
    pub fn set_journal_way(&mut self, order: view::Way) {
        self.state.journal_way = order;
    }

    /// `set_reading` draws the open book's Graphs tab on `reading`, counted from the first, with
    /// its list of readings opened to hold it.
    pub fn set_reading(&mut self, reading: Option<usize>) {
        self.state.reading = reading;
    }

    /// `set_alltime_page` draws All Time at `page`, whatever it was left on.
    pub fn set_alltime_page(&mut self, page: usize) {
        self.state.alltime_page = page;
    }

    /// `set_whole` draws All Time with the Breakdown card `whole` names opened whole, or none.
    pub fn set_whole(&mut self, whole: Option<view::breakdown::Whole>) {
        self.state.whole = whole;
    }

    /// `set_narrowed` draws the Books list narrowed to `by`, or to nothing.
    pub fn set_narrowed(&mut self, by: Option<By>) {
        self.state.narrowed = by;
        self.state.books_from = 0;
    }

    /// `set_span` draws Rhythm at `span`, whatever it was left on.
    pub fn set_span(&mut self, span: crate::view::Span) {
        self.state.span = span;
        self.state.picked = false;
    }

    /// `set_sort` lists the books in `order`.
    pub fn set_sort(&mut self, order: crate::view::Sort) {
        self.state.sort = order;
        self.state.books_from = 0;
    }

    /// `set_sort_way` lists the books from `way`'s end of their order.
    pub fn set_sort_way(&mut self, way: crate::view::Way) {
        self.state.sort_way = way;
        self.state.books_from = 0;
    }

    /// `set_search` puts a search up over the Books screen, or takes one down.
    pub fn set_search(&mut self, search: Option<view::Search>) {
        self.state.search = search;
    }

    /// `set_book_search` puts a search up over the open book's own screen, or takes one down.
    pub fn set_book_search(&mut self, search: Option<view::Search>) {
        self.state.book_search = search;
    }

    /// `set_scope` points the Books screen's search at the list `scope` names.
    pub fn set_scope(&mut self, scope: Scope) {
        self.state.scope = scope;
    }

    /// `typed` takes `keysyms` into the search in play, answering whether it moved.
    fn typed(&mut self, keysyms: &[u32]) -> bool {
        use crate::eink::keysym::{Typed, of_keysym};
        if keysyms.is_empty() || self.state.searching().is_none() {
            return false;
        }
        let mut moved = false;
        for keysym in keysyms {
            let Some(said) = of_keysym(*keysym) else {
                continue;
            };
            // `Typed::Escape` drops the rest of `keysyms`.
            if said == Typed::Escape {
                *self.state.searching_slot() = None;
                return true;
            }
            let Some(search) = self.state.searching_mut() else {
                return moved;
            };
            match said {
                Typed::Char(said) => {
                    search.typed(said);
                    moved = true;
                }
                Typed::Backspace => moved |= search.backspace(),
                Typed::Enter => {
                    moved |= search.keyboard;
                    search.keyboard = false;
                }
                Typed::Escape => unreachable!("answered above"),
            }
        }
        moved
    }

    /// `under_keyboard`: whether a touch at `y` lands on the on-screen keyboard.
    fn under_keyboard(&self, y: i32) -> bool {
        self.keyboard
            && y >= self.theme.screen.bottom() - crate::keyboard::height(self.theme.screen.h)
    }

    /// `reconcile_keyboard` raises or dismisses the keyboard to match the search in play, where
    /// `on_screen`.
    fn reconcile_keyboard(&mut self, on_screen: bool) {
        let want = on_screen && self.state.searching().is_some_and(|s| s.keyboard);
        if want == self.keyboard {
            return;
        }
        self.keyboard = want;
        if want && self.lipc.is_none() {
            match crate::lipc::Service::open(crate::keyboard::CLIENT) {
                Ok(service) => {
                    eprintln!("lipc: {} is open", service.name());
                    self.lipc = Some(service);
                }
                // `Err` leaves `lipc` at `None`, and every key to `App::typed`.
                Err(err) => eprintln!("?? lipc: {err:#} — Latin typing only"),
            }
        }
        let _ = match want {
            true => crate::keyboard::open(),
            false => crate::keyboard::close(),
        };
    }

    /// `committed` takes what the keyboard set on this app's lipc service into the search in play,
    /// answering whether it moved.
    fn committed(&mut self) -> bool {
        let Some(service) = self.lipc.as_mut() else {
            return false;
        };
        let sets = service.drain();
        let Some(search) = self.state.searching_mut() else {
            return false;
        };
        let mut moved = false;
        for set in sets {
            moved |= search.set(&set.property, &set.value);
        }
        moved
    }

    /// `set_shelf` lists the books on `shelf`, whatever the Books screen was left on.
    pub fn set_shelf(&mut self, shelf: crate::view::Shelf) {
        self.state.shelf = shelf;
        self.state.books_from = 0;
    }

    /// `set_window` lists the books of `window`, whatever span the screen was left on.
    pub fn set_window(&mut self, window: Option<crate::view::Window>) {
        self.state.window = window;
        self.state.books_from = 0;
    }

    /// `set_day` draws Rhythm at `day`, with no day picked off the grid.
    pub fn set_day(&mut self, day: i64) {
        self.state.day = day;
        self.state.picked = false;
    }

    /// `open_day` draws Rhythm with `day` picked off the grid.
    pub fn open_day(&mut self, day: i64) {
        self.state.day = day;
        self.state.picked = true;
    }

    /// `open_list` opens a book list at `from`, held inside the list by the screen drawing it.
    pub fn open_list(&mut self, from: usize) {
        self.state.list_from = from;
    }

    /// `open_books` opens the Books screen's own list at `from`, held the same way.
    pub fn open_books(&mut self, from: usize) {
        self.state.books_from = from;
    }

    /// `hits`: where every touchable thing was on the frame last drawn.
    pub fn hits(&self) -> &[(Hit, crate::ui::paint::Rect)] {
        &self.hits
    }

    pub fn language(&self) -> Lang {
        self.lang
    }

    /// `state`: the tab, day, span and open book the screens are drawn at.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// `stats`: everything the screens draw, for a caller placing itself against the record.
    pub fn stats(&self) -> &crate::stats::Stats {
        &self.stats
    }

    /// `draw` draws the whole screen and presents it.
    pub fn draw(&mut self, fb: &mut Framebuffer) -> Result<()> {
        self.reconcile_keyboard(fb.on_screen());
        let settings = self.settings.clone();
        let colour = self.colour;
        let state = self.state.clone();
        // `summary`: gathered on the frames that draw the config page, empty on the rest.
        let summary = match state.tab == Tab::Config && state.book.is_none() {
            true => view::config::Summary::of(
                &self.record,
                &self.stats,
                &self.dir,
                !self.record.reset_at.is_empty(),
            ),
            false => view::config::Summary::default(),
        };
        // `listed`: the backups `set_backups` last read, while the list is up.
        let listed = match state.backups.is_some() {
            true => self.listed.clone(),
            false => Vec::new(),
        };
        self.frame(fb, &mut |cx, area| match state.book {
            Some(index) => {
                view::book::draw(cx, area, index, &state);
                if let Some((at, ask)) = state.asked
                    && at == index
                {
                    view::book::asking(cx, area, ask, index);
                }
            }
            None => match state.tab {
                Tab::Config => {
                    view::config::draw(cx, area, &settings, colour, &summary, state.config_page);
                    if let Some(from) = state.backups {
                        view::backups::draw(cx, area, &listed, from);
                    }
                    if let Some(confirm) = &state.confirm {
                        view::config::asking(cx, area, confirm);
                    }
                }
                Tab::Home => view::home::draw(cx, area, state.list_from),
                Tab::Rhythm => view::rhythm::draw(cx, area, &state),
                Tab::Books => match &state.search {
                    Some(search) => view::search::draw(cx, area, search, state.scope),
                    None => view::books::draw(cx, area, &state),
                },
            },
        })
    }

    /// `frame` draws `body` in the content box and `chrome::tabs` in the strip under it, and
    /// presents both in one update.
    pub fn frame(
        &mut self,
        fb: &mut Framebuffer,
        body: &mut dyn FnMut(&mut Ctx, crate::ui::paint::Rect),
    ) -> Result<()> {
        chrome::clear(fb, &self.theme);
        let area = chrome::content_box(&self.theme);

        let mut cx = Ctx {
            fb,
            text: &mut self.text,
            covers: &mut self.covers,
            theme: &self.theme,
            lang: self.lang,
            week: self.settings.week_start,
            stats_from: self.settings.stats_from,
            uncovered: self.settings.show_uncovered,
            palette: crate::ui::paint::Palette::for_panel(self.settings.color_scheme, self.colour),
            stats: &self.stats,
            today: self.today,
            now: self.now,
            was_reset: !self.record.reset_at.is_empty(),
            hits: Vec::new(),
        };
        body(&mut cx, area);
        self.hits = std::mem::take(&mut cx.hits);
        let (exit, tabs) = chrome::tabs(fb, &mut self.text, &self.theme, self.lang, self.state.tab);
        self.hits.push((Hit::Exit, exit));
        for (tab, area) in tabs {
            self.hits.push((Hit::Tab(tab), area));
        }
        fb.send_update(
            MxcfbRect {
                top: 0,
                left: 0,
                width: self.theme.screen.w as u32,
                height: self.theme.screen.h as u32,
            },
            WAVEFORM_MODE_GC16,
        )?;
        Ok(())
    }

    /// `update` goes looking for a newer release, over the whole screen: `worker` downloads, and
    /// `update` drains `input`, repaints the banner as steps arrive, and sets the `cancel` that
    /// `worker` reads between chunks.
    fn update(&mut self, fb: &mut Framebuffer, input: &mut Input) -> Result<()> {
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<Doing>();
        let flag = Arc::clone(&cancel);
        let worker = std::thread::spawn(move || {
            update::run(&flag, &|doing| {
                let _ = tx.send(doing);
            })
        });

        let mut doing = Doing::Asking;
        self.doing(fb, doing, true)?;
        let mut painted = Instant::now();
        let mut stale = false;
        // `stopping`: whether `cancel` is set, a step after it leaving `stale` false.
        let mut stopping = false;

        loop {
            while let Ok(step) = rx.try_recv() {
                doing = step;
                stale = !stopping;
            }
            if stale && painted.elapsed() >= BANNER_REDRAW {
                self.doing(fb, doing, false)?;
                painted = Instant::now();
                stale = false;
            }
            // `worker.is_finished()` is read once every step sent is drained above.
            if worker.is_finished() {
                break;
            }
            // `due`: when a `stale` banner may be repainted, or one `BANNER_REDRAW` from here.
            let due = match stale {
                true => painted + BANNER_REDRAW,
                false => Instant::now() + BANNER_REDRAW,
            };
            // `TouchEvent::Up` anywhere on the screen stops a `doing` that is `stoppable`.
            if let InputEvent::Touch(TouchEvent::Up { .. }) = input.next_deadline(Some(due))?
                && doing.stoppable()
                && !cancel.swap(true, Ordering::Relaxed)
            {
                let headline = self.lang.strings().update_row;
                let said = vec![self.lang.strings().update_stopped.to_string()];
                self.banner(fb, headline, &said, "", true)?;
                (painted, stale, stopping) = (Instant::now(), false, true);
            }
        }

        // `Failure::NotPlaced`: the outcome of a `worker` that panicked.
        let outcome = worker
            .join()
            .unwrap_or(Outcome::Failed(update::Failure::NotPlaced));
        let (headline, note) = outcome.banner(self.lang.strings());
        match outcome {
            Outcome::Failed(_) => eprintln!("!! update: {outcome:?}"),
            _ => eprintln!("update: {outcome:?}"),
        }
        self.banner(fb, &headline, &note, "", true)?;
        self.hold(input, OUTCOME_LINGER)
    }

    /// `banner` draws one frame of a banner over the whole screen: `headline`, `note` under it, and
    /// `step`, a count or the way out, under both. `first` is `true` on the frame that raises it.
    pub fn banner(
        &mut self,
        fb: &mut Framebuffer,
        headline: &str,
        note: &[String],
        step: &str,
        first: bool,
    ) -> Result<()> {
        let said = crate::ui::splash::Words {
            script: crate::font::Script::of_language(self.lang.language_tag()),
            headline,
            note,
            step,
        };
        crate::ui::splash::show(fb, &mut self.text, &self.theme, &said, first)
    }

    /// `doing` draws [`App::banner`] at one step of a running update, with the way out where
    /// [`Doing::stoppable`].
    fn doing(&mut self, fb: &mut Framebuffer, doing: Doing, first: bool) -> Result<()> {
        let (headline, note) = doing.banner(self.lang.strings());
        let step = match doing.stoppable() {
            true => self.lang.strings().update_tap_to_stop,
            false => "",
        };
        self.banner(fb, &headline, &note, step, first)
    }

    /// `hold` leaves what is on screen up for `linger`, or until it is tapped.
    fn hold(&self, input: &mut Input, linger: Duration) -> Result<()> {
        let until = Instant::now() + linger;
        while Instant::now() < until {
            if let InputEvent::Touch(TouchEvent::Up { .. }) = input.next_deadline(Some(until))? {
                return Ok(());
            }
        }
        Ok(())
    }

    /// `run` runs until `Action::Quit`.
    pub fn run(&mut self, fb: &mut Framebuffer, input: &mut Input) -> Result<()> {
        fb.pump_events();
        self.took_size(fb);
        self.draw(fb)?;
        let mut down: Option<(u32, u32)> = None;
        loop {
            // `set_keyboard` lets go of the touchscreen while the on-screen keyboard stands.
            input.set_keyboard(self.keyboard);
            // `fb.raw_fd()` carries each key pressed, `s.raw_fd()` each text the keyboard commits.
            input.watch([fb.raw_fd(), self.lipc.as_ref().map(|s| s.raw_fd())]);
            match input.event()? {
                // `follow_orientation_now` maps the `Up` this stroke ends on. `down` is `None`
                // behind a change, leaving a tap at its `Up`.
                InputEvent::Touch(TouchEvent::Down { x, y }) => {
                    down = match input.follow_orientation_now() || self.under_keyboard(y as i32) {
                        true => None,
                        false => Some((x, y)),
                    };
                }
                InputEvent::Touch(TouchEvent::Up { x, y }) => {
                    if self.under_keyboard(y as i32) {
                        down = None;
                        continue;
                    }
                    let from = down.take();
                    let swipe = from.and_then(|(x0, y0)| {
                        classify_swipe(x0, y0, x, y, self.theme.screen.w as u32)
                    });
                    let acted = match swipe {
                        Some(dir) => self.swiped(dir),
                        None => self.tapped(x as i32, y as i32),
                    };
                    match acted {
                        Action::Redraw => self.draw(fb)?,
                        Action::Quit => {
                            self.leave();
                            return Ok(());
                        }
                        // `App::update` blocks, its banner the screen until it ends.
                        Action::Update => {
                            self.update(fb, input)?;
                            self.draw(fb)?;
                        }
                        Action::Acting(act) => {
                            self.acting(fb, input, act)?;
                            self.draw(fb)?;
                        }
                        Action::BackingUp => {
                            self.backing_up(fb, input)?;
                            self.draw(fb)?;
                        }
                        Action::Nothing => {}
                    }
                }
                // `TouchEvent::Screenshot`: two fingers in opposite corners.
                InputEvent::Touch(TouchEvent::Screenshot) => {
                    down = None;
                    match screenshot::capture(fb) {
                        Ok(path) => eprintln!("screenshot: {}", path.display()),
                        Err(err) => eprintln!("!! screenshot: {err:#}"),
                    }
                }
                // `page` carries the orientation standing before this read, dropped on a change.
                InputEvent::Page(page) => {
                    if !input.follow_orientation_now()
                        && let Action::Redraw = self.pressed(page)
                    {
                        self.draw(fb)?;
                    }
                }
                InputEvent::Tick => {
                    let pump = fb.pump_events();
                    if let Some(covered) = pump.covered {
                        down = None;
                        input.set_covered(covered);
                    }
                    input.retake();
                    let typed = self.typed(&pump.typed) | self.committed();
                    let followed = self.follow_record();
                    if input.follow_orientation() {
                        down = None;
                    }
                    // `Pump::resized` sizes `theme` again and draws the whole screen.
                    if pump.resized.is_some() {
                        self.took_size(fb);
                        self.draw(fb)?;
                        continue;
                    }
                    match pump.covered {
                        // `Some(true)`: covered, drawing nothing.
                        Some(true) => {}
                        // `Some(false)`: uncovered, drawn whatever `pump.repaint` holds.
                        Some(false) => self.draw(fb)?,
                        None if pump.repaint || typed || followed => self.draw(fb)?,
                        None => {}
                    }
                }
            }
        }
    }

    /// `open` writes down a request for a book `BookStat::can_open` takes, through `open::ask`, and
    /// answers `Action::Quit`: the book opens once this process is gone.
    fn open(&mut self, index: usize, at: crate::open::At) -> Action {
        let Some(book) = self.stats.books.get(index).filter(|b| b.can_open()) else {
            return Action::Nothing;
        };
        match crate::open::ask(
            std::path::Path::new(crate::record::RECORD_DIR),
            &book.location,
            at,
        ) {
            Ok(()) => Action::Quit,
            Err(err) => {
                eprintln!("!! open: {} would not be asked for: {err:#}", book.location);
                Action::Nothing
            }
        }
    }

    /// `set_finished` sets `Book::finished` on the book at `index`, its paper book's mark off with
    /// its own, totals the record again and writes it out. `Record::keep` failing leaves the mark
    /// in `stats` and off the disk.
    fn set_finished(&mut self, index: usize, on: bool) -> Action {
        let Some(book) = self.stats.books.get(index) else {
            return Action::Nothing;
        };
        let (extent, key, cde_type) = (book.extent, book.cde_key.clone(), book.cde_type.clone());
        let unmarked = !on && self.record.unmark_copy(&key, &now());
        if !self.record.set_finished(extent, &key, on) && !unmarked {
            return Action::Nothing;
        }
        self.hand_over_mark(extent, &key, &cde_type, on);
        self.build_stats();
        if let Err(err) = self.record.keep(&self.dir, &mut self.seen) {
            eprintln!("!! finished: the mark did not reach the record: {err:#}");
        }
        Action::Redraw
    }

    /// `hand_over_mark` hands `read` to `mark::set`, and notes what `read_state_for` answers for it
    /// on the record where the call is taken.
    fn hand_over_mark(&mut self, extent: i64, key: &str, cde_type: &str, read: bool) {
        if crate::mark::set(key, cde_type, read) {
            self.record
                .note_mark(extent, key, crate::library::read_state_for(read));
        }
    }

    /// `put` puts `ask` up over the book at `index`, answering `Action::Nothing` where it stands
    /// there.
    fn put(&mut self, index: usize, ask: view::Ask) -> Action {
        if self.state.asked == Some((index, ask)) {
            return Action::Nothing;
        }
        self.state.asked = Some((index, ask));
        Action::Redraw
    }

    /// `answer` carries out the question `State::asked` holds, taking it down.
    fn answer(&mut self) -> Action {
        let Some((index, ask)) = self.state.asked.take() else {
            return Action::Nothing;
        };
        match ask {
            view::Ask::Restart => self.restart(index),
            view::Ask::Mark(on) => self.set_finished(index, on),
            // `Ask::Clear` is answered by `Hit::ClearBook` and `Hit::ForgetBook`.
            view::Ask::Clear => Action::Redraw,
        }
    }

    /// `restart`: the book at `index` gives up its progress and its mark, a paper book joined to it
    /// setting its reading aside with it, then opens at `open::At::Beginning`.
    fn restart(&mut self, index: usize) -> Action {
        if let Some(book) = self.stats.books.get(index) {
            let (extent, key, cde_type) =
                (book.extent, book.cde_key.clone(), book.cde_type.clone());
            // `set_copy_aside` first: it reads the mark `restart` takes off.
            let aside = self.record.set_copy_aside(&key, &now());
            if self.record.restart(extent, &key, self.today) | aside {
                self.hand_over_mark(extent, &key, &cde_type, false);
                self.build_stats();
                if let Err(err) = self.record.keep(&self.dir, &mut self.seen) {
                    eprintln!("!! restart: the record was not written: {err:#}");
                }
            }
        }
        match self.open(index, crate::open::At::Beginning) {
            Action::Quit => Action::Quit,
            _ => Action::Redraw,
        }
    }

    /// `tapped`: what a tap at `(x, y)` does.
    fn tapped(&mut self, x: i32, y: i32) -> Action {
        // `hits` in reverse: the last box drawn wins.
        let Some(hit) = self
            .hits
            .iter()
            .rev()
            .find(|(_, r)| r.contains(x, y))
            .map(|(h, _)| *h)
        else {
            return Action::Nothing;
        };
        match hit {
            Hit::Tab(tab) => {
                if !self.state.go(tab) {
                    return Action::Nothing;
                }
            }
            Hit::Exit => return Action::Quit,
            Hit::Open(index) => return self.open(index, crate::open::At::Left),
            Hit::Finished(index, on) => return self.put(index, view::Ask::Mark(on)),
            Hit::Restart(index) => return self.put(index, view::Ask::Restart),
            Hit::Answer => return self.answer(),
            Hit::Dismiss => {
                // `asked`: the book's question. `confirmed`: the config page's.
                let asked = self.state.asked.take().is_some();
                let confirmed = self.state.confirm.take().is_some();
                if !asked && !confirmed {
                    return Action::Nothing;
                }
            }
            Hit::Language(pick) => {
                if self.settings.language == pick {
                    return Action::Nothing;
                }
                self.settings.language = pick;
                self.lang = pick;
                self.settings.save();
            }
            Hit::WeekStart(pick) => {
                if self.settings.week_start == pick {
                    return Action::Nothing;
                }
                self.settings.week_start = pick;
                self.settings.save();
            }
            Hit::TextSize(pick) => {
                if self.settings.text_size == pick {
                    return Action::Nothing;
                }
                self.settings.text_size = pick;
                // `theme` sizes everything on screen.
                self.theme =
                    Theme::sized(self.theme.screen.w as u32, self.theme.screen.h as u32, pick);
                self.settings.save();
            }
            Hit::ColorScheme(pick) => {
                if self.settings.color_scheme == pick {
                    return Action::Nothing;
                }
                self.settings.color_scheme = pick;
                self.settings.save();
            }
            Hit::StatsFrom(pick) => {
                if self.settings.stats_from == pick {
                    return Action::Nothing;
                }
                self.settings.stats_from = pick;
                // `build_stats` totals every screen again.
                self.build_stats();
                self.settings.save();
            }
            Hit::SittingFloor(pick) => {
                if self.settings.sitting_floor == pick {
                    return Action::Nothing;
                }
                self.settings.sitting_floor = pick;
                // `build_stats` totals every screen again.
                self.build_stats();
                self.state.books_from = 0;
                self.state.list_from = 0;
                self.settings.save();
            }
            Hit::ShowUnidentified(pick) => {
                if self.settings.show_unidentified == pick {
                    return Action::Nothing;
                }
                self.settings.show_unidentified = pick;
                // `build_stats` totals every screen again.
                self.build_stats();
                self.state.books_from = 0;
                self.state.list_from = 0;
                self.settings.save();
            }
            Hit::ShowUncovered(pick) => {
                if self.settings.show_uncovered == pick {
                    return Action::Nothing;
                }
                self.settings.show_uncovered = pick;
                // `books_from` and `list_from`: a list `pick` lengthens or cuts opens at its head.
                self.state.books_from = 0;
                self.state.list_from = 0;
                self.settings.save();
            }
            Hit::Book(index) => self.state.open_book(index),
            // `go_in_book` answers `false` on the tab showing, `flip_journal`
            // turning the Journal over.
            Hit::BookTab(tab) => {
                if !self.state.go_in_book(tab) {
                    match tab {
                        view::BookTab::Journal if self.state.journal_entry.is_some() => {
                            self.state.close_entry()
                        }
                        view::BookTab::Journal => self.state.flip_journal(),
                        _ => return Action::Nothing,
                    }
                }
            }
            Hit::JournalPage(from) => {
                if self.state.journal_from == from {
                    return Action::Nothing;
                }
                self.state.journal_from = from;
            }
            Hit::Entry(row) => self.state.open_entry(row),
            Hit::EntryClose => self.state.close_entry(),
            // `open_highlight` opens the found passage's book at it.
            Hit::Highlight(book, at) => {
                self.state
                    .open_highlight(book, at, self.stats.highlights_held(book))
            }
            // `Hit::Day` on the day picked drops it.
            Hit::Day(day) => {
                self.state.picked = !(self.state.picked && self.state.day == day);
                self.state.day = day;
                self.state.opened_day = false;
                self.state.list_from = 0;
            }
            Hit::OpenDay => {
                if self.state.opened_day {
                    return Action::Nothing;
                }
                self.state.opened_day = true;
                self.state.list_from = 0;
            }
            Hit::Reading(at) => {
                if self.state.reading == Some(at) {
                    return Action::Nothing;
                }
                self.state.reading = Some(at);
            }
            Hit::Sorted(order) => {
                if self.state.sort == order {
                    return Action::Nothing;
                }
                self.state.sort = order;
                self.state.books_from = 0;
            }
            Hit::SortWay(way) => {
                if self.state.sort_way == way {
                    return Action::Nothing;
                }
                self.state.sort_way = way;
                self.state.books_from = 0;
            }
            Hit::Scoped(pick) => {
                if self.state.scope == pick {
                    return Action::Nothing;
                }
                self.state.scope = pick;
                // `settings.scope` opens the next launch's search on `pick`.
                self.settings.scope = pick;
                self.settings.save();
                // `search.from` goes back to the head of `pick`'s own list.
                if let Some(search) = self.state.search.as_mut() {
                    search.from = 0;
                }
            }
            // `Hit::Shelved` lands on the Books tab, keeping `narrowed` there alone.
            Hit::Shelved(shelf, window) => {
                let on = self.state.shelf == shelf && self.state.window == window;
                if self.state.tab == Tab::Books && on {
                    return Action::Nothing;
                }
                if self.state.tab != Tab::Books {
                    self.state.narrowed = None;
                }
                self.state.tab = Tab::Books;
                self.state.shelf = shelf;
                self.state.window = window;
                self.state.book = None;
                self.state.books_from = 0;
            }
            Hit::ListPage(at) => {
                if at == self.state.list_from {
                    return Action::Nothing;
                }
                self.state.list_from = at;
            }
            Hit::Span(span) => {
                if self.state.span == span && !self.state.picked {
                    return Action::Nothing;
                }
                self.state.span = span;
                self.state.picked = false;
                self.state.opened_day = false;
                self.state.list_from = 0;
                self.state.alltime_page = 0;
                self.state.whole = None;
            }
            Hit::Now => {
                if self.state.day == self.today && !self.state.picked {
                    return Action::Nothing;
                }
                self.state.day = self.today;
                self.state.picked = false;
                self.state.opened_day = false;
                self.state.list_from = 0;
            }
            Hit::BooksPage(at) => {
                if at == self.state.books_from {
                    return Action::Nothing;
                }
                self.state.books_from = at;
            }
            // `State::searching_slot` names the field standing: the open book's search or the
            // Books tab's.
            Hit::Search => {
                self.state.close_entry();
                *self.state.searching_slot() = Some(view::Search {
                    keyboard: true,
                    ..view::Search::default()
                });
            }
            Hit::SearchField => {
                let Some(search) = self.state.searching_mut() else {
                    return Action::Nothing;
                };
                if search.keyboard {
                    return Action::Nothing;
                }
                search.keyboard = true;
            }
            Hit::SearchClear => {
                let slot = self.state.searching_slot();
                let Some(search) = slot.as_mut() else {
                    return Action::Nothing;
                };
                if search.query.is_empty() {
                    // `slot` gives up a search with nothing typed into it.
                    *slot = None;
                } else {
                    search.query.clear();
                    search.from = 0;
                }
            }
            Hit::SearchPage(at) => {
                let Some(search) = self.state.searching_mut() else {
                    return Action::Nothing;
                };
                if at == search.from {
                    return Action::Nothing;
                }
                search.from = at;
            }
            Hit::ConfigPage(at) => {
                if at == self.state.config_page {
                    return Action::Nothing;
                }
                self.state.config_page = at;
            }
            Hit::Update => return Action::Update,
            Hit::Prev => return self.paged(-1),
            Hit::Next => return self.paged(1),
            Hit::Clear(index) => return self.put(index, view::Ask::Clear),
            Hit::ClearBook(index) => return self.clear_book(index, false),
            Hit::ForgetBook(index) => return self.clear_book(index, true),
            Hit::Reset(keep) => {
                return self.ask_question(view::Act::Reset(keep));
            }
            Hit::BackUp => return Action::BackingUp,
            Hit::Backups => self.set_backups(Some(0)),
            Hit::BackupsPage(at) => self.state.backups = Some(at),
            Hit::BackupsClose => self.state.backups = None,
            Hit::Restore(at) => {
                return self.ask_question(view::Act::Restore(at));
            }
            Hit::Deleted(at) => {
                self.state.confirm = None;
                self.delete_backup(at);
            }
            Hit::Rebuild => return self.ask_question(view::Act::Rebuild),
            Hit::Diagnose => return self.ask_question(view::Act::Diagnose),
            Hit::Bar(card, bar) => {
                let Some(by) = self.breakdown().by(card, bar) else {
                    return Action::Nothing;
                };
                self.narrow(by);
            }
            Hit::Whole(card) => {
                self.state.whole = Some(view::breakdown::Whole { card, page: 0 });
            }
            Hit::WholeClose => {
                if self.state.whole.take().is_none() {
                    return Action::Nothing;
                }
            }
            Hit::Tagged(book, at) => {
                let Some(tag) = self.stats.sets.get(book).and_then(|set| set.tags.get(at)) else {
                    return Action::Nothing;
                };
                let by = By::Tag(tag.r#type.clone(), Some(tag.tag.clone()));
                self.narrow(by);
            }
            Hit::Unnarrow => {
                if self.state.narrowed.take().is_none() {
                    return Action::Nothing;
                }
                self.state.books_from = 0;
            }
            // `Action::Acting`: `App::acting` carries each of these out, holding `fb`.
            Hit::ResetDone(keep) => return Action::Acting(view::Act::Reset(keep)),
            Hit::Restored(at) => return Action::Acting(view::Act::Restore(at)),
            Hit::Rebuilt => return Action::Acting(view::Act::Rebuild),
            Hit::Diagnosed => return Action::Acting(view::Act::Diagnose),
        }
        Action::Redraw
    }

    /// `dir`: where the record lives.
    fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    /// `breakdown`: All Time's Breakdown as `view::alltime::draw` lays it.
    fn breakdown(&mut self) -> view::breakdown::Breakdown {
        let page = view::rhythm::page_box(&self.theme, chrome::content_box(&self.theme));
        view::alltime::breakdown_in(
            &mut self.text,
            &self.theme,
            self.lang,
            &self.stats,
            self.settings.stats_from,
            self.today,
            page,
        )
    }

    /// `narrow` opens the Books list narrowed to `by` alone, over the whole record.
    fn narrow(&mut self, by: By) {
        self.state.go(Tab::Books);
        self.state.narrowed = Some(by);
    }

    /// `through_whole` steps the Breakdown card `open` names through its pages;
    /// `Action::Nothing` past either end.
    fn through_whole(&mut self, open: view::breakdown::Whole, by: i64) -> Action {
        let held = self.breakdown();
        let page = view::rhythm::page_box(&self.theme, chrome::content_box(&self.theme));
        let pages = held.whole_pages(&mut self.text, &self.theme, self.lang, open.card, page);
        let to = open.page.min(pages.saturating_sub(1)) as i64 + by;
        if to < 0 || to >= pages as i64 {
            return Action::Nothing;
        }
        self.state.whole = Some(view::breakdown::Whole {
            page: to as usize,
            ..open
        });
        Action::Redraw
    }

    /// `set_dir` draws and acts against a record outside [`crate::record::RECORD_DIR`].
    pub fn set_dir(&mut self, dir: std::path::PathBuf) {
        self.dir = dir;
    }

    /// `save_record` writes the record, printing `what` and the error on a failed write.
    fn save_record(&mut self, what: &str) {
        if let Err(err) = self.record.keep(&self.dir, &mut self.seen) {
            eprintln!("!! {what}: the record was not written: {err:#}");
        }
    }

    /// `ask_question` puts one of the config page's questions up, with the figures it states
    /// gathered here.
    fn ask_question(&mut self, about: view::Act) -> Action {
        let (covers, backups) = crate::backup::sizes(self.dir());
        // `Record::sittings` is what `Act::Reset` acts on.
        let held = self.record.sittings.len();
        let confirm = match about {
            view::Act::Reset(keep) => view::Confirm {
                about,
                sittings: held,
                books: self.stats.book_count(),
                // `bytes`: what the backup is going to weigh, or what the covers give back.
                bytes: match keep {
                    true => covers + record_bytes(self.dir()),
                    false => covers,
                },
                named: crate::backup::name(
                    crate::backup::Kind::Record,
                    &crate::backup::stamped_now(),
                    "",
                ),
            },
            view::Act::Restore(at) => {
                let Some(backup) = self.backup_at(at) else {
                    return Action::Nothing;
                };
                // `inside`: the backup's own record, totalled whole for the figures stated.
                let inside = crate::backup::peek(&backup.path).unwrap_or_default();
                let held = crate::stats::Stats::drawn(
                    &inside,
                    self.today,
                    true,
                    self.settings.stats_from,
                    SittingFloor::All,
                );
                view::Confirm {
                    about,
                    sittings: held.sittings.len(),
                    books: held.book_count(),
                    bytes: backup.bytes,
                    named: backup
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                }
            }
            view::Act::Rebuild => view::Confirm {
                about,
                sittings: 0,
                books: 0,
                bytes: backups,
                named: String::new(),
            },
            view::Act::Diagnose => view::Confirm {
                about,
                sittings: 0,
                books: 0,
                bytes: 0,
                named: String::new(),
            },
        };
        if self.state.confirm.as_ref() == Some(&confirm) {
            return Action::Nothing;
        }
        self.state.confirm = Some(confirm);
        Action::Redraw
    }

    /// `acting` carries `act` out under a banner over the whole screen, drawn from `Act::doing`.
    /// `restore`, `rebuild` and `diagnose` count their files onto it.
    fn acting(&mut self, fb: &mut Framebuffer, input: &mut Input, act: view::Act) -> Result<()> {
        self.state.confirm = None;
        let (headline, note) = act.doing(self.lang.strings());
        self.banner(fb, &headline, &note, "", true)?;
        match act {
            view::Act::Reset(keep) => self.reset(keep),
            view::Act::Restore(at) => self.restore(fb, &headline, &note, at),
            view::Act::Rebuild => self.rebuild(fb, &headline, &note),
            // `diagnose` leaves the record as it stands, and nothing to learn again.
            view::Act::Diagnose => return self.diagnose(fb, input, &headline, &note),
        }
        self.relearn();
        // `discard` drops what was tapped while `act` ran.
        input.discard()
    }

    /// `relearn` puts `library::read` through `Record::remember`, then every source that identifies
    /// a book the library cannot, then runs `Record::keep_covers` and `build_stats`. `relearn`
    /// answers the end positions the sources past the library identified.
    fn relearn(&mut self) -> usize {
        let books = crate::library::read();
        let dir = self.dir.clone();
        let stated = self.record.remember(&books);
        let clips = std::path::Path::new(crate::clippings::CLIPPINGS_FILE);
        let documents = std::path::Path::new(crate::sidecar::DOCUMENTS_DIR);
        // `sources` and `gate` are dropped, and set again from what this pass reads.
        self.record.sources = None;
        self.record.gate = None;
        let survey = crate::sidecar::survey(documents);
        let held = crate::identify::gate(
            &self.record,
            std::path::Path::new(crate::vocab::VOCAB_DB),
            clips,
            &survey,
        );
        let sidecars = crate::identify::walk(documents, true, Some(&dir));
        // `clippings`: one read of the file, for both passes.
        let clippings = crate::clippings::read(clips);
        // `observe` measures before either pass places an instant on a clock.
        self.record
            .clock
            .observe(crate::highlights::clocks_seen(&clippings, &sidecars));
        let identified = crate::identify::from_sources(&mut self.record, &clippings, &sidecars);
        self.record.sources = Some(held);
        let merge =
            crate::highlights::fold(&mut self.record, clips, &clippings, &sidecars, &survey);
        let refreshed = stated + identified.found() + self.record.keep_covers(&dir).kept;
        eprintln!(
            "reset: {} library rows, {refreshed} books refreshed, {} held",
            books.len(),
            self.record.books.len(),
        );
        if refreshed > 0 || merge.read {
            self.save_record("reset");
        }
        self.covers.forget();
        self.build_stats();
        identified.found()
    }

    /// `backing_up` writes a backup of the record under a banner, and states what it came to on an
    /// outcome banner `App::hold` keeps up.
    fn backing_up(&mut self, fb: &mut Framebuffer, input: &mut Input) -> Result<()> {
        let s = self.lang.strings();
        let headline = s.back_up.to_string();
        let doing = vec![s.back_up_doing.to_string()];
        self.banner(fb, &headline, &doing, "", true)?;
        let said = match crate::backup::back_up(&self.dir.clone(), &self.record) {
            Ok(at) => {
                eprintln!("backup: the record is at {}", at.display());
                let named = at
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let bytes = std::fs::metadata(&at).map(|m| m.len()).unwrap_or_default();
                s.back_up_done
                    .replace("{file}", &named)
                    .replace("{size}", &view::config::bytes(bytes))
            }
            Err(err) => {
                eprintln!("!! backup: nothing was written — {err}");
                s.back_up_failed.to_string()
            }
        };
        // `discard` drops what was tapped while the backup was written.
        input.discard()?;
        self.banner(fb, &headline, &[said], "", true)?;
        self.hold(input, OUTCOME_LINGER)
    }

    /// `backup_at`: the backup `at` places down the list that is up, or down `backup::list` where
    /// none is.
    fn backup_at(&self, at: usize) -> Option<crate::backup::Backup> {
        match self.state.backups.is_some() {
            true => self.listed.get(at).map(|one| one.backup.clone()),
            false => crate::backup::list(self.dir()).into_iter().nth(at),
        }
    }

    /// `delete_backup` takes the backup `at` places down the list off disk, and its row with it.
    fn delete_backup(&mut self, at: usize) {
        let Some(backup) = self.backup_at(at) else {
            return;
        };
        match crate::backup::remove(&backup.path) {
            Ok(()) => eprintln!("backup: {} is gone", backup.path.display()),
            Err(err) => eprintln!("!! backup: {} stands — {err}", backup.path.display()),
        }
        // `listed` keeps a row as long as its file, `state.backups` the list as long as a row.
        if !backup.path.exists() {
            self.listed.retain(|one| one.backup.path != backup.path);
        }
        if self.listed.is_empty() {
            self.state.backups = None;
        }
    }

    /// `reset` empties the record, keeping a backup of it first under `keep`.
    fn reset(&mut self, keep: bool) {
        let keeping = match keep {
            true => crate::backup::Keep::Backup,
            false => crate::backup::Keep::Nothing,
        };
        let dir = self.dir.clone();
        match crate::backup::reset(&dir, &mut self.record, keeping) {
            Ok(Some(at)) => eprintln!("reset: the record is kept at {}", at.display()),
            Ok(None) => {}
            // `reset` writes the backup first and leaves `record` on a failure.
            Err(err) => {
                eprintln!("!! reset: nothing was reset — {err}");
            }
        }
    }

    /// `restore` folds the backup at `at` in the list back into the record, counting the files
    /// coming out of it onto the banner.
    fn restore(&mut self, fb: &mut Framebuffer, headline: &str, note: &[String], at: usize) {
        let Some(crate::backup::Backup { path, .. }) = self.backup_at(at) else {
            return;
        };
        let dir = self.dir.clone();
        let counting = self.lang.strings().step_files;
        // `record` is out of `self` while `backup::restore` runs: `App::banner` borrows `self`.
        let mut record = std::mem::take(&mut self.record);
        let mut painted = usize::MAX;
        let restored = crate::backup::restore(&dir, &path, &mut record, &mut |done, total| {
            if done == painted {
                return;
            }
            painted = done;
            let step = crate::ui::splash::step(counting, done, total);
            let _ = self.banner(fb, headline, note, &step, false);
        });
        self.record = record;
        match restored {
            Ok(merged) => {
                eprintln!("restore: {} sittings from {}", merged.added, path.display());
                self.save_record("restore");
                // `merged.whole`: `record` holds every row the backup carried.
                eprintln!("restore: {} whole {}", path.display(), merged.whole);
            }
            Err(err) => eprintln!("!! restore: {} would not open — {err}", path.display()),
        }
    }

    /// `over_the_logs`: one `pass` over the logs, counting the files it opens onto the banner, with
    /// `self.record` taken out of `self` for the length of it.
    fn over_the_logs(
        &mut self,
        fb: &mut Framebuffer,
        headline: &str,
        note: &[String],
        pass: impl FnOnce(&mut crate::record::Record, &mut dyn FnMut(usize, usize)) -> usize,
    ) -> usize {
        let counting = self.lang.strings().step_logs;
        let mut record = std::mem::take(&mut self.record);
        let mut painted = usize::MAX;
        let out = pass(&mut record, &mut |done, total| {
            if done == painted {
                return;
            }
            painted = done;
            let step = crate::ui::splash::step(counting, done, total);
            let _ = self.banner(fb, headline, note, &step, false);
        });
        self.record = record;
        out
    }

    /// `diagnose` writes `dumplogs.zip` through `dump::write`, counting the logs it reads onto the
    /// banner, and leaves its last word up: the zip and its size, or that nothing was written.
    fn diagnose(
        &mut self,
        fb: &mut Framebuffer,
        input: &mut Input,
        headline: &str,
        note: &[String],
    ) -> Result<()> {
        let s = self.lang.strings();
        let script = self.dir.join(crate::dump::SCRIPT);
        let out = std::path::Path::new(crate::dump::OUT);
        let mut painted = usize::MAX;
        let written = crate::dump::write(&script, out, &mut |done, total| {
            if done == painted {
                return;
            }
            painted = done;
            let step = crate::ui::splash::step(s.step_logs, done, total);
            let _ = self.banner(fb, headline, note, &step, false);
        });
        // `discard` drops what was tapped while the script ran.
        input.discard()?;
        let said = match written {
            Ok(bytes) => {
                eprintln!("diagnostics: {} holds {bytes} bytes", out.display());
                let named = out
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                s.diagnose_done
                    .replace("{file}", &named)
                    .replace("{size}", &view::config::bytes(bytes))
            }
            Err(err) => {
                eprintln!("!! diagnostics: nothing was written — {err}");
                s.diagnose_failed.to_string()
            }
        };
        self.banner(fb, headline, &[said], "", true)?;
        self.hold(input, OUTCOME_LINGER)
    }

    /// `Record::rebuild`, counting the log files it opens onto the banner.
    fn rebuild(&mut self, fb: &mut Framebuffer, headline: &str, note: &[String]) {
        let added = self.over_the_logs(fb, headline, note, |record, on| record.rebuild(on));
        eprintln!("rebuild: {added} sittings the record did not hold");
        self.save_record("rebuild");
    }

    /// `clear_book` puts one book's reading back to zero, taking the book with it under `forget`,
    /// once `backup::keep_book` has written it, and clears nothing where that write fails.
    fn clear_book(&mut self, index: usize, forget: bool) -> Action {
        self.state.asked = None;
        let Some(book) = self.stats.books.get(index) else {
            return Action::Redraw;
        };
        let (extent, key) = (book.extent, book.cde_key.clone());
        let one = self.record.one_book(extent, &key);
        if let Err(err) = crate::backup::keep_book(self.dir(), &one, &crate::backup::stamped_now())
        {
            eprintln!("!! clear: nothing was cleared — {err}");
            return Action::Redraw;
        }
        let went = match forget {
            true => self.record.forget_book(extent, &key),
            false => self.record.clear_book(extent, &key),
        };
        eprintln!("clear: {went} sittings, forget {forget}");
        self.save_record("clear");
        // `state.book` closes: `build_stats` drops a book with no sittings.
        self.state.book = None;
        self.covers.forget();
        self.build_stats();
        Action::Redraw
    }

    /// `dir` through [`App::paged`].
    fn swiped(&mut self, dir: SwipeDir) -> Action {
        self.paged(dir.step())
    }

    /// `pressed`: one step from the bezel, [`App::swiped`]'s counterpart.
    fn pressed(&mut self, page: PageButton) -> Action {
        self.paged(page.step())
    }

    /// `through_book`: one step across the open book: `BookTab::Statistics`, `BookTab::Graphs`,
    /// then each page of `view::journal::pages` in turn; `Action::Nothing` past either end.
    fn through_book(&mut self, book: usize, by: i64) -> Action {
        let area = chrome::content_box(&self.theme);
        let (_, rest) = area.split_top(view::book::picker_height(&self.theme));
        // `book_search` pages what it found, and an open entry its own pages.
        if let Some(open) = self.state.book_search.clone() {
            return self.through_found(book, rest, &open, by);
        }
        if self.state.book_tab == view::BookTab::Journal
            && let Some(entry) = self.state.journal_entry
        {
            return self.through_entry(book, rest, entry, by);
        }
        let ui = self.ui_script();
        let opens = view::journal::pages(
            &mut self.text,
            &self.theme,
            &self.stats,
            book,
            rest,
            self.state.journal_way,
            None,
            ui,
        );
        let forward = by > 0;
        match self.state.book_tab {
            view::BookTab::Statistics if forward => {
                self.state.go_in_book(view::BookTab::Graphs);
                Action::Redraw
            }
            view::BookTab::Statistics => Action::Nothing,
            view::BookTab::Graphs => {
                self.state.go_in_book(match forward {
                    true => view::BookTab::Journal,
                    false => view::BookTab::Statistics,
                });
                Action::Redraw
            }
            view::BookTab::Journal => {
                let page = opens
                    .iter()
                    .rposition(|o| *o <= self.state.journal_from)
                    .unwrap_or(0);
                let next = match forward {
                    true => page + 1,
                    false => match page {
                        // `0` steps back onto `BookTab::Graphs`.
                        0 => {
                            self.state.go_in_book(view::BookTab::Graphs);
                            return Action::Redraw;
                        }
                        _ => page - 1,
                    },
                };
                match opens.get(next) {
                    Some(opens) => {
                        self.state.journal_from = *opens;
                        Action::Redraw
                    }
                    None => Action::Nothing,
                }
            }
        }
    }

    /// `through_entry`: one step through the pages `entry` runs over, drawn into `rest`;
    /// `Action::Nothing` past either end.
    fn through_entry(
        &mut self,
        book: usize,
        rest: crate::ui::paint::Rect,
        entry: view::journal::Entry,
        by: i64,
    ) -> Action {
        let ui = self.ui_script();
        let pages = view::journal::entry_pages(
            &mut self.text,
            &self.theme,
            &self.stats,
            book,
            rest,
            self.state.journal_way,
            entry.row,
            ui,
        );
        let page = entry.page as i64 + by;
        if page < 0 || page >= pages as i64 {
            return Action::Nothing;
        }
        self.state.journal_entry = Some(view::journal::Entry {
            page: page as usize,
            ..entry
        });
        Action::Redraw
    }

    /// `through_found`: one step through the passages a search found in `book`, drawn into `rest`;
    /// `Action::Nothing` past either end.
    fn through_found(
        &mut self,
        book: usize,
        rest: crate::ui::paint::Rect,
        open: &view::Search,
        by: i64,
    ) -> Action {
        let ui = self.ui_script();
        let opens = view::journal::pages(
            &mut self.text,
            &self.theme,
            &self.stats,
            book,
            rest,
            self.state.journal_way,
            Some(open),
            ui,
        );
        let page = opens.iter().rposition(|o| *o <= open.from).unwrap_or(0) as i64;
        let last = opens.len().saturating_sub(1) as i64;
        let from = opens
            .get((page + by).clamp(0, last) as usize)
            .copied()
            .unwrap_or(0);
        if from == open.from {
            return Action::Nothing;
        }
        if let Some(search) = self.state.book_search.as_mut() {
            search.from = from;
        }
        Action::Redraw
    }

    fn paged(&mut self, by: i64) -> Action {
        if let Some(at) = self.state.book {
            return self.through_book(at, by);
        }
        match self.state.tab {
            // `config_page` is clamped to the pages there are by `config::draw`.
            Tab::Config => {
                let at = self.state.config_page as i64;
                self.state.config_page = (at + by).max(0) as usize;
                Action::Redraw
            }
            // `Tab::Home` has nothing to page through.
            Tab::Home => Action::Nothing,
            Tab::Rhythm => {
                let all = self.state.span == view::Span::AllTime && !self.state.picked;
                if all && let Some(open) = self.state.whole {
                    return self.through_whole(open, by);
                }
                let pages = match all {
                    true => view::alltime::PAGES + self.breakdown().pages(),
                    false => view::alltime::PAGES,
                };
                if !self.state.shift(by, pages) {
                    return Action::Nothing;
                }
                self.state.list_from = 0;
                Action::Redraw
            }
            Tab::Books if self.state.search.is_some() => {
                let Some(search) = self.state.search.clone() else {
                    return Action::Nothing;
                };
                let area = chrome::content_box(&self.theme);
                let capped = match self.state.scope {
                    Scope::Books => {
                        let count = view::search::listed(
                            &self.stats,
                            &search.query,
                            self.settings.show_uncovered,
                        )
                        .len();
                        let step =
                            view::search::rows_per_page(&self.theme, area, search.keyboard) as i64;
                        let last =
                            view::search::last_page_at(&self.theme, area, search.keyboard, count);
                        let from = search.from as i64 + by * step;
                        from.clamp(0, last as i64) as usize
                    }
                    // `opens` steps a page at a time, each row as tall as its own words.
                    Scope::Journal => {
                        let ui = self.ui_script();
                        let opens = view::search::highlight_pages(
                            &mut self.text,
                            &self.theme,
                            &self.stats,
                            area,
                            &search,
                            self.settings.show_uncovered,
                            ui,
                        );
                        let page =
                            opens.iter().rposition(|o| *o <= search.from).unwrap_or(0) as i64;
                        let last = opens.len().saturating_sub(1) as i64;
                        let next = (page + by).clamp(0, last) as usize;
                        opens.get(next).copied().unwrap_or(0)
                    }
                };
                if capped == search.from {
                    return Action::Nothing;
                }
                if let Some(search) = self.state.search.as_mut() {
                    search.from = capped;
                }
                Action::Redraw
            }
            Tab::Books => {
                let chips = !self.stats.books.is_empty();
                let area =
                    view::books::list_box(&self.theme, chrome::content_box(&self.theme), chips);
                let over = self
                    .state
                    .window
                    .map(|window| window.days(self.settings.week_start));
                let count = view::books::listed(
                    &self.stats,
                    self.state.shelf,
                    self.state.sort,
                    self.state.sort_way,
                    over,
                    self.settings.show_uncovered,
                    self.state.narrowed.as_ref(),
                )
                .len();
                let step = view::books::rows_per_page(&self.theme, area) as i64;
                let last = view::books::last_page_at(&self.theme, area, count);
                let from = self.state.books_from as i64 + by * step;
                let capped = from.clamp(0, last as i64) as usize;
                if capped == self.state.books_from {
                    return Action::Nothing;
                }
                self.state.books_from = capped;
                Action::Redraw
            }
        }
    }
}

/// `Action`: what the loop does with an event.
enum Action {
    Redraw,
    Nothing,
    Quit,
    /// `Update` goes looking for a newer release, over the whole screen.
    Update,
    /// `Acting` carries out one of the config page's acts on the record, over the whole screen.
    Acting(view::Act),
    /// `BackingUp` writes a backup of the record, over the whole screen.
    BackingUp,
}

impl Drop for App {
    /// `drop` closes a keyboard left standing.
    fn drop(&mut self) {
        if self.keyboard {
            crate::keyboard::close();
        }
    }
}

/// `now`: the local clock as the instant a written row is stamped with.
fn now() -> String {
    let (day, secs) = date::now();
    date::stamp(day, secs)
}

/// `record_bytes`: what the record's file takes on disk, zero where there is none to read.
fn record_bytes(dir: &std::path::Path) -> u64 {
    std::fs::metadata(crate::record::Record::file(dir))
        .map(|m| m.len())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::{self, tests as kept};

    /// `listing`: an app over a record with two backups beside it, their list up over the config
    /// page, or `None` where no face is found to draw with.
    fn listing(name: &str) -> Option<App> {
        let text = TextRenderer::load(24.0).ok()?;
        let dir = kept::scratch(name);
        let record = kept::read_one(&dir);
        for stamp in ["260810:120000", "260811:120000"] {
            backup::keep_record(&dir, &record, stamp, false).expect("a backup");
        }
        let mut app = App::new(record, Theme::for_screen(1264, 1680), text);
        app.set_dir(dir);
        app.show(Tab::Config, None);
        app.set_backups(Some(0));
        Some(app)
    }

    /// `draw` takes its rows off `listed`, and a backup written beside them joins the list on the
    /// next `set_backups`.
    #[test]
    fn a_frame_reads_no_backup() {
        let Some(mut app) = listing("app-frame") else {
            return;
        };
        let mut fb = Framebuffer::offscreen(1264, 1680);
        let mut rows = |app: &mut App| {
            app.draw(&mut fb).expect("a frame");
            let row = |(hit, _): &&(Hit, _)| matches!(hit, Hit::Restore(_));
            app.hits().iter().filter(row).count()
        };
        assert_eq!(rows(&mut app), 2);
        backup::keep_record(&app.dir, &app.record, "260812:120000", false).expect("a backup");
        assert_eq!(rows(&mut app), 2, "the frame read the backups again");
        app.set_backups(Some(0));
        assert_eq!(rows(&mut app), 3);
    }

    /// `delete_backup` takes the backup the row was drawn from, whatever is written beside it.
    #[test]
    fn a_row_answers_for_the_backup_it_was_drawn_from() {
        let Some(mut app) = listing("app-row") else {
            return;
        };
        backup::keep_record(&app.dir, &app.record, "260812:120000", false).expect("a backup");
        app.delete_backup(1);
        let held: Vec<String> = backup::list(&app.dir)
            .into_iter()
            .map(|b| b.stamp)
            .collect();
        assert_eq!(held, ["260812-120000", "260811-120000"]);
        assert_eq!(app.listed.len(), 1);
        assert_eq!(app.state.backups, Some(0), "the list went with a row left");

        app.delete_backup(0);
        assert_eq!(app.state.backups, None, "the list stands with no row left");
    }

    /// `tapped` on `Hit::Backups` puts the list up, with a row for each backup.
    #[test]
    fn a_tap_on_restore_puts_the_list_up() {
        let Some(mut app) = listing("app-tap") else {
            return;
        };
        app.set_backups(None);
        let mut fb = Framebuffer::offscreen(1264, 1680);
        app.draw(&mut fb).expect("a frame");
        let (_, chip) = (app.hits().iter())
            .find(|(hit, _)| *hit == Hit::Backups)
            .expect("the chip");
        let (x, y) = (chip.x + chip.w / 2, chip.y + chip.h / 2);
        assert!(matches!(app.tapped(x, y), Action::Redraw));
        app.draw(&mut fb).expect("a frame");
        let row = |(hit, _): &&(Hit, _)| matches!(hit, Hit::Restore(_));
        assert_eq!(app.hits().iter().filter(row).count(), 2);
    }
}
