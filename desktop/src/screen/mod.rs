//! `screen`: the window's screens, each [`Route`] drawn as GPUI elements off the record as of the
//! clock's day, the charts through [`plot`], every figure a Kindle view's own and every day, span
//! and book a link to its own page.

mod book;
mod books;
mod chart;
mod day;
mod journal;
mod look;
mod markdown;
mod metadata;
mod paper;
pub mod plot;
mod rhythm;
mod settings;
pub mod style;
mod tile;
mod words;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Div, ElementId, Entity, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ObjectFit, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, StyledImage, TextRun, WindowTextSystem, canvas, div, img,
    linear_color_stop, linear_gradient, px, relative,
};

use readinglog_native::date;
use readinglog_native::font::Script;
use readinglog_native::lang::{Lang, Strings};
use readinglog_native::record::Record;
use readinglog_native::settings::{Settings, StatsFrom, WeekStart};
use readinglog_native::stats::Stats;
use readinglog_native::ui::paint::Palette;
use readinglog_native::view::{Shelf, Sort, Span, Way, Window as Narrowed};

pub use journal::Mode;
pub use look::Look;
pub use paper::refusal;
pub use words::Words;

use crate::edits::HighlightId;
use crate::metadata::By;
use crate::notes::Laid;
use crate::widget::field::Field;
use crate::workspace::Workspace;
use act::Key;
use style::c;

/// `Page`: one screen as the window sets it: its name, the sidebar and the page column.
pub struct Page {
    pub title: String,
    pub side: AnyElement,
    pub main: AnyElement,
    /// `lang`: `Lang::language_tag` of the language set, whose stacks the window's text takes.
    pub lang: String,
    pub look: Look,
    /// `arrows`: the routes the page's arrows and the `left` and `right` keys step back and on to.
    pub arrows: (Option<Route>, Option<Route>),
    /// `pickable`: the books of Books' grid, by their place in `Stats::books`, in the order drawn.
    pub pickable: Vec<usize>,
    /// `slim`: on a book page, the bar the window holds over it once its head scrolls away.
    pub slim: Option<AnyElement>,
}

/// `Drawn`: what a page states beside its elements, set as it draws them.
#[derive(Default)]
struct Drawn {
    arrows: (Option<Route>, Option<Route>),
    pickable: Vec<usize>,
    slim: Option<AnyElement>,
}

/// `Route`: where a page is asked for, as the window's history holds it and [`Route::link`]
/// spells it: `/`, `/day/`, `/week/`, `/month/` and `/year/` with a date (`<yyyy-mm>` and `<yyyy>`
/// the first day), `/all`, `/books`, `/book/<key>`, `/journal`, `/settings`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// `Today`: the clock's day, as the Kindle's Today states it.
    Today,
    Day(i64),
    /// `Span`: a span of Rhythm by the day it holds, the Kindle's `State::day`; `AllTime` 0.
    Span(Span, i64),
    Books {
        shelf: Shelf,
        order: Sort,
        way: Way,
        query: String,
        window: Option<Narrowed>,
        /// `by`: the values Books is narrowed to, as `metadata::narrows` holds them.
        by: Vec<By>,
        /// `editing`: whether the tags over the books stand as fields.
        editing: bool,
    },
    Book {
        key: String,
        /// `reading`: which reading the graphs draw, from the first; `None` the standing one.
        reading: Option<usize>,
        /// `way`: which end the journal opens at.
        way: Way,
        query: String,
    },
    /// `/journal`: every book's highlights and notes, laid out by `mode` and
    /// running `way`, under its search.
    Journal {
        mode: Mode,
        way: Way,
        query: String,
    },
    Settings,
}

impl Route {
    pub fn parse(said: &str) -> Route {
        let said = said.trim_start_matches('#');
        let (path, query) = said.split_once('?').unwrap_or((said, ""));
        let asked = |name: &str| {
            query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(key, _)| *key == name)
                .map(|(_, value)| unescape(value))
                .unwrap_or_default()
        };
        let way = |said: String| match said.as_str() {
            "up" => Way::Up,
            _ => Way::Down,
        };
        let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
        let day = |said: &str| date::parse_day(said);
        // `at` names a whole date at length 10, and at any other a month or a
        // year that `opens` completes.
        let within = |at: &str, opens: &str| match at.len() {
            10 => day(at),
            _ => day(&format!("{at}{opens}")),
        };
        match parts.as_slice() {
            ["day", at] => day(at).map_or(Route::Today, Route::Day),
            ["week", at] => day(at).map_or(Route::Today, |d| Route::Span(Span::Week, d)),
            ["month", at] => {
                within(at, "-01").map_or(Route::Today, |d| Route::Span(Span::Month, d))
            }
            ["year", at] => {
                within(at, "-01-01").map_or(Route::Today, |d| Route::Span(Span::Year, d))
            }
            ["all"] => Route::Span(Span::AllTime, 0),
            ["books"] => Route::Books {
                shelf: match asked("shelf").as_str() {
                    "finished" => Shelf::Finished,
                    "unfinished" => Shelf::Unfinished,
                    _ => Shelf::All,
                },
                order: match asked("order").as_str() {
                    "time" => Sort::Time,
                    "progress" => Sort::Progress,
                    _ => Sort::Recent,
                },
                way: way(asked("way")),
                query: asked("q"),
                window: {
                    let span = match asked("span").as_str() {
                        "week" => Some(Span::Week),
                        "month" => Some(Span::Month),
                        "year" => Some(Span::Year),
                        _ => None,
                    };
                    span.zip(day(&asked("day")))
                        .map(|(span, day)| Narrowed { span, day })
                },
                by: filters(query),
                editing: asked("tags") == "edit",
            },
            ["book", key] => Route::Book {
                key: unescape(key),
                reading: asked("reading").parse().ok(),
                way: way(asked("way")),
                query: asked("q"),
            },
            ["journal"] => Route::Journal {
                mode: match asked("mode").as_str() {
                    "book" => Mode::Book,
                    _ => Mode::Timeline,
                },
                way: way(asked("way")),
                query: asked("q"),
            },
            ["settings"] => Route::Settings,
            _ => Route::Today,
        }
    }

    /// `link`: the hash that asks for this route.
    pub fn link(&self) -> String {
        let query = |pairs: &[(&str, String)]| {
            let said: Vec<String> = pairs
                .iter()
                .filter(|(_, value)| !value.is_empty())
                .map(|(key, value)| format!("{key}={}", escape(value)))
                .collect();
            match said.is_empty() {
                true => String::new(),
                false => format!("?{}", said.join("&")),
            }
        };
        let way = |way: &Way| match way {
            Way::Down => String::new(),
            Way::Up => "up".to_string(),
        };
        match self {
            Route::Today => "#/".into(),
            Route::Day(day) => format!("#/day/{}", day_key(*day)),
            Route::Span(Span::AllTime, _) => "#/all".into(),
            Route::Span(Span::Week, day) => format!("#/week/{}", day_key(*day)),
            Route::Span(Span::Month, day) => format!("#/month/{}", day_key(*day)),
            Route::Span(Span::Year, day) => format!("#/year/{}", day_key(*day)),
            Route::Books {
                shelf,
                order,
                way: turned,
                query: search,
                window,
                by,
                editing,
            } => {
                let shelf = match shelf {
                    Shelf::All => "",
                    Shelf::Finished => "finished",
                    Shelf::Unfinished => "unfinished",
                };
                let order = match order {
                    Sort::Recent => "",
                    Sort::Time => "time",
                    Sort::Progress => "progress",
                };
                let (span, day) = match window {
                    Some(Narrowed { span, day }) => (
                        match span {
                            Span::Week => "week",
                            Span::Month => "month",
                            Span::Year => "year",
                            Span::AllTime => "",
                        },
                        day_key(*day),
                    ),
                    None => ("", String::new()),
                };
                let mut pairs: Vec<(&str, String)> = vec![
                    ("shelf", shelf.into()),
                    ("order", order.into()),
                    ("way", way(turned)),
                    ("q", search.clone()),
                    ("span", span.into()),
                    ("day", day),
                ];
                for each in by {
                    let (by, r#type, is) = match each {
                        By::Author(is) => ("author", String::new(), is.clone()),
                        By::Publisher(is) => ("publisher", String::new(), is.clone()),
                        By::Tag(r#type, is) => ("tag", r#type.clone(), is.clone()),
                    };
                    pairs.push(("by", by.into()));
                    pairs.push(("type", r#type));
                    pairs.push(("is", is.unwrap_or_default()));
                }
                let editing = match editing {
                    true => "edit".into(),
                    false => String::new(),
                };
                pairs.push(("tags", editing));
                format!("#/books{}", query(&pairs))
            }
            Route::Book {
                key,
                reading,
                way: turned,
                query: search,
            } => format!(
                "#/book/{}{}",
                escape(key),
                query(&[
                    (
                        "reading",
                        reading.map(|r| r.to_string()).unwrap_or_default()
                    ),
                    ("way", way(turned)),
                    ("q", search.clone()),
                ])
            ),
            Route::Journal {
                mode,
                way: turned,
                query: search,
            } => {
                let mode = match mode {
                    Mode::Timeline => "",
                    Mode::Book => "book",
                };
                format!(
                    "#/journal{}",
                    query(&[
                        ("mode", mode.into()),
                        ("way", way(turned)),
                        ("q", search.clone()),
                    ])
                )
            }
            Route::Settings => "#/settings".into(),
        }
    }

    /// `shelf`: the Books route on `shelf` under `window`, in the Kindle's default order.
    pub fn shelf(shelf: Shelf, window: Option<Narrowed>) -> Route {
        Route::Books {
            shelf,
            order: Sort::Recent,
            way: Way::Down,
            query: String::new(),
            window,
            by: Vec::new(),
            editing: false,
        }
    }

    /// `book`: the route of a book, at its standing reading.
    pub fn book(key: String) -> Route {
        Route::Book {
            key,
            reading: None,
            way: Way::Down,
            query: String::new(),
        }
    }

    /// `journal`: the Journal route as a [`Mode::Timeline`], newest first.
    pub fn journal() -> Route {
        Route::Journal {
            mode: Mode::Timeline,
            way: Way::Down,
            query: String::new(),
        }
    }

    /// `query`: what the route's search holds, empty where it has none.
    pub fn query(&self) -> &str {
        match self {
            Route::Books { query, .. }
            | Route::Book { query, .. }
            | Route::Journal { query, .. } => query,
            _ => "",
        }
    }

    /// `asking`: the route with its search set to `asked`.
    pub fn asking(&self, asked: &str) -> Route {
        let mut out = self.clone();
        if let Route::Books { query, .. }
        | Route::Book { query, .. }
        | Route::Journal { query, .. } = &mut out
        {
            *query = asked.to_string();
        }
        out
    }
}

/// `day` as `YYYY-MM-DD`, which `date::parse_day` reads back.
fn day_key(day: i64) -> String {
    let (y, m, d) = date::civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

/// `in_year`: the day of `year` the Kindle's arrows step `today` to, a year a step.
fn in_year(today: i64, year: i64) -> i64 {
    Span::Year.step(today, year - date::civil_from_days(today).0)
}

/// `BUILT`: how many records [`Shown::of`] has built.
static BUILT: AtomicUsize = AtomicUsize::new(0);

/// `Shown`: the record as every screen states it: `Stats` as of `today` under the settings
/// `Workspace::config` names, each book in the metadata its Kindle's record sets, and each book's
/// cover, tone and Kindle.
pub struct Shown {
    /// `id`: `BUILT` as the record was built, from 1, no two records sharing one.
    pub id: usize,
    pub record: Record,
    pub stats: Stats,
    pub settings: Settings,
    pub lang: Lang,
    /// `today`: the clock's day, which every screen states as today.
    pub today: i64,
    pub covers: Vec<Option<PathBuf>>,
    pub tones: Vec<[u8; 3]>,
    /// `kindles`: each book's Kindle as `kindles::labels` names it, all `None` for one source.
    pub kindles: Vec<Option<String>>,
    /// `serials`: each source's Kindle by its cut serial, empty for the backups naming none.
    pub serials: Vec<String>,
    /// `labels`: what `kindles::labels` calls each source.
    pub labels: Vec<String>,
    /// `corrected`: the highlights in words a correction sets, by their Kindle's serial.
    pub corrected: HashSet<(String, HighlightId)>,
    /// `written`: the notes laid into the record, by Kindle serial and the identity each takes.
    pub written: HashMap<(String, HighlightId), Laid>,
    /// `metadata`: each book's `Set` off its Kindle's `d` rows, by its place in `stats.books`.
    pub metadata: Vec<crate::metadata::Set>,
    /// `own`: each book's title and author as its Kindle states them, by place in `stats.books`.
    pub own: Vec<(String, String)>,
    /// `linked`: the values the workspace's `l` rows and its books' metadata make.
    pub linked: crate::metadata::links::Links,
    /// `paper`: by cut serial, each Kindle's record and any holding paper books, those not laid in.
    pub paper: Vec<(String, Record)>,
}

impl Shown {
    /// `of`: the record `ws` holds as of `today`, the day `date::now` answers, each source as
    /// `Record::drawn` draws it; `None` where the record holds no sitting.
    pub fn of(ws: &Workspace, today: i64) -> Option<Shown> {
        let mut sources = ws.sources();
        let serials: Vec<String> = sources
            .iter()
            .map(|s| s.serial.clone().unwrap_or_default())
            .collect();
        let paper: Vec<(String, Record)> = sources
            .iter()
            .zip(&serials)
            .filter(|(s, _)| s.serial.is_some() || !s.record.paper_books.is_empty())
            .map(|(s, serial)| (serial.clone(), s.record.clone()))
            .collect();
        let mut corrected = HashSet::new();
        let mut written = HashMap::new();
        for (source, serial) in sources.iter_mut().zip(&serials) {
            let drawn = source.record.drawn();
            corrected.extend(drawn.corrected.into_iter().map(|id| (serial.clone(), id)));
            written.extend(
                drawn
                    .written
                    .into_iter()
                    .map(|(id, laid)| ((serial.clone(), id), laid)),
            );
            source.record = drawn.record;
        }
        let mut record = crate::kindles::together(&sources);
        if record.sittings.is_empty() {
            return None;
        }
        let dirs: Vec<PathBuf> = sources.iter().map(|s| s.dir.clone()).collect();
        record.books = record
            .books
            .iter()
            .map(|b| crate::kindles::on_this_computer(b, &dirs))
            .collect();
        let (settings, _) = ws.config.settings();
        let mut stats = Stats::build(
            &record,
            today,
            settings.show_unidentified,
            settings.stats_from,
            settings.sitting_floor,
        );
        stats.written = written
            .iter()
            .map(|((_, id), laid)| (id.clone(), laid.clone()))
            .collect();
        // `sets`: what each book's `d` rows set, laid over `stats` after `Stats::build`
        // hands out the highlights by the Kindle's own titles.
        let rows: Vec<Vec<crate::metadata::Metadata>> = sources
            .iter()
            .map(|s| crate::metadata::read(&s.dir))
            .collect();
        let sets: Vec<crate::metadata::Set> = stats
            .books
            .iter()
            .map(|b| {
                let from = match sources.len() {
                    1 => Some(0),
                    _ => crate::kindles::origin(b.extent)
                        .0
                        .or_else(|| crate::kindles::key_origin(&b.cde_key).0),
                };
                let (key, extent) = (
                    crate::kindles::key_origin(&b.cde_key).1,
                    crate::kindles::origin(b.extent).1,
                );
                from.and_then(|n| rows.get(n))
                    .map(|rows| crate::metadata::Set::of(rows, key, extent))
                    .unwrap_or_default()
            })
            .collect();
        // `thumbnail`: the copy `on_this_computer` names, where `has_cover`.
        let covers: Vec<Option<PathBuf>> = stats
            .books
            .iter()
            .map(|b| b.has_cover().then(|| PathBuf::from(&b.thumbnail)))
            .collect();
        let labels = crate::kindles::labels(&sources, Words::of(ws.config.lang()).from_backup);
        let kindles = stats
            .books
            .iter()
            .map(|b| match sources.len() > 1 {
                true => crate::kindles::origin(b.extent)
                    .0
                    .and_then(|n| labels.get(n).cloned()),
                false => None,
            })
            .collect();
        let tones = stats
            .books
            .iter()
            .zip(look::cover_tones(&covers))
            .map(|(b, tone)| tone.unwrap_or_else(|| look::title_tone(&b.title)))
            .collect();
        let own: Vec<(String, String)> = stats
            .books
            .iter()
            .map(|b| (b.title.clone(), b.author.clone()))
            .collect();
        let values: Vec<crate::metadata::Values> = sets
            .iter()
            .zip(&own)
            .map(|(set, (_, author))| crate::metadata::Values::of(author, set))
            .collect();
        let linked = crate::metadata::links::Links::new(&crate::metadata::links::of(ws), &values);
        // `tones` come off the Kindle's own titles; `lay_over` sets the words alone.
        for (book, set) in stats.books.iter_mut().zip(&sets) {
            set.lay_over(book);
        }
        Some(Shown {
            id: BUILT.fetch_add(1, Ordering::Relaxed) + 1,
            record,
            stats,
            lang: ws.config.lang(),
            settings,
            today,
            covers,
            tones,
            kindles,
            serials,
            labels,
            corrected,
            written,
            metadata: sets,
            own,
            linked,
            paper,
        })
    }

    /// `called`: what the Kindle the cut serial `serial` names is called: its source's
    /// [`Shown::labels`] entry, or `kindles::model` where `serials` lacks it.
    pub fn called(&self, serial: &str) -> String {
        self.serials
            .iter()
            .position(|held| held == serial)
            .and_then(|n| self.labels.get(n).cloned())
            .unwrap_or_else(|| crate::kindles::model(serial).to_string())
    }

    /// `years`: the [`rhythm::years`] of the record, newest first, none of an empty one.
    fn years(&self) -> Vec<i64> {
        let days = &self.stats.days;
        match days.is_empty() {
            true => Vec::new(),
            false => rhythm::years(days, self.today).rev().collect(),
        }
    }

    /// `book`: the book `key` names, by its index in `Stats::books`.
    pub fn book(&self, key: &str) -> Option<usize> {
        self.stats.books.iter().position(|b| key_of(b) == key)
    }

    /// `serial`: the cut serial of the Kindle the book at `at` is from, empty for a backup naming
    /// none.
    pub fn serial(&self, at: usize) -> &str {
        let book = &self.stats.books[at];
        let from = match self.serials.len() {
            1 => Some(0),
            _ => crate::kindles::origin(book.extent)
                .0
                .or_else(|| crate::kindles::key_origin(&book.cde_key).0),
        };
        from.and_then(|n| self.serials.get(n))
            .map_or("", String::as_str)
    }

    /// `named`: the [`Named`](crate::metadata::Named) of the book at `at`, as the commands take
    /// it.
    pub fn named(&self, at: usize) -> crate::metadata::Named {
        let book = &self.stats.books[at];
        crate::metadata::Named {
            kindle: self.serial(at).to_string(),
            key: crate::kindles::key_origin(&book.cde_key).1.to_string(),
            extent: crate::kindles::origin(book.extent).1,
        }
    }

    /// `values`: what the metadata of the book at `at` states over its own author line.
    pub fn values(&self, at: usize) -> crate::metadata::Values {
        crate::metadata::Values::of(&self.own[at].1, &self.metadata[at])
    }

    /// `rows_of`: the record of the Kindle the book at `at` is from, as its rows stand.
    pub fn rows_of(&self, at: usize) -> Option<&Record> {
        let serial = self.serial(at);
        self.paper
            .iter()
            .find(|(held, _)| held == serial)
            .map(|(_, rows)| rows)
    }

    /// `paper_of`: the paper book at `at`, or the one joined to the Kindle book at `at`, as its
    /// Kindle's `p` row states it, with that Kindle's record; `None` for a Kindle book read on the
    /// Kindle alone.
    pub fn paper_of(&self, at: usize) -> Option<(&Record, &readinglog_native::paper::PaperBook)> {
        let book = &self.stats.books[at];
        let key = crate::kindles::key_origin(&book.cde_key).1;
        let rows = self.rows_of(at)?;
        match book.is_paper() {
            true => Some((rows, rows.paper_keyed(key)?)),
            false => rows
                .paper_copy_of(key)
                .filter(|copy| rows.joined(copy))
                .map(|copy| (rows, copy)),
        }
    }
}

/// `key_of`: what a book's route names it by: its `cde_key`, or `e` and its extent where `cde_key`
/// is empty.
pub fn key_of(book: &readinglog_native::stats::BookStat) -> String {
    match book.cde_key.is_empty() {
        true => format!("e{}", book.extent),
        false => book.cde_key.clone(),
    }
}

pub use act::{Act, Held, Ui};

pub mod act;

/// `page`: `route` drawn `width` wide in a window `height` tall off `shown`, the sidebar beside
/// it. `kindle` is the cut serial of the Kindle plugged in, drawn as `kindle_card`; `ui` answers
/// each click and hover, and `held` names what the window holds open.
#[allow(clippy::too_many_arguments)]
pub fn page(
    shown: Option<&Shown>,
    ws: &Workspace,
    route: &Route,
    width: f32,
    height: f32,
    kindle: Option<&str>,
    ui: &Ui,
    held: &Held,
    app: &mut App,
) -> Page {
    let lang = shown.map_or(ws.config.lang(), |s| s.lang);
    let s = lang.strings();
    let w = Words::of(lang);
    let (settings, _) = ws.config.settings();
    let look = Look::light(&Palette::of(settings.color_scheme));
    let tag = lang.language_tag().to_string();
    let Some(shown) = shown else {
        let main = match route {
            Route::Settings => settings::page(ws, None, s, w, &look, &tag, ui, held),
            _ => settings::welcome(w, kindle, &look, &tag, ui, held, height),
        };
        return Page {
            title: "Reading Log".into(),
            side: side(None, route, s, w, kindle, &look, &tag, ui, held),
            main,
            lang: tag,
            look,
            arrows: (None, None),
            pickable: Vec::new(),
            slim: None,
        };
    };
    let cx = Ctx {
        shown,
        stats: &shown.stats,
        s,
        w,
        lang,
        tag: tag.clone(),
        week: shown.settings.week_start,
        from: shown.settings.stats_from,
        today: shown.today,
        opened: shown.stats.opened(shown.today),
        look,
        tones: &shown.tones,
        covers: &shown.covers,
        kindles: &shown.kindles,
        serials: &shown.serials,
        labels: &shown.labels,
        corrected: &shown.corrected,
        written: &shown.written,
        metadata: &shown.metadata,
        own: &shown.own,
        linked: &shown.linked,
        uncovered: shown.settings.show_uncovered,
        width: (width - 120.0).max(320.0),
        ui,
        held,
        app: RefCell::new(app),
        drawn: RefCell::new(Drawn::default()),
    };
    let route = match route {
        Route::Book { key, .. } if shown.book(key).is_none() => Route::Today,
        other => other.clone(),
    };
    let (title, main) = match &route {
        Route::Today => (s.today.to_string(), day::page(&cx, shown.today, true)),
        Route::Day(day) => (date::long_day(*day, s), day::page(&cx, *day, false)),
        Route::Span(Span::AllTime, _) => (s.all_time.to_string(), rhythm::all_time(&cx)),
        Route::Span(span, day) => (span.name(*day, cx.week, s), rhythm::span(&cx, *span, *day)),
        Route::Books {
            shelf,
            order,
            way,
            query,
            window,
            by,
            editing,
        } => (
            s.books.to_string(),
            books::page(&cx, *shelf, *order, *way, query, *window, by, *editing),
        ),
        Route::Book {
            key,
            reading,
            way,
            query,
        } => {
            let at = shown.book(key).unwrap_or(0);
            let title = shown.stats.books[at].title.clone();
            (title, book::page(&cx, at, *reading, *way, query))
        }
        Route::Journal { mode, way, query } => (
            s.journal_tab.to_string(),
            journal::page(&cx, *mode, *way, query),
        ),
        Route::Settings => (
            s.config.to_string(),
            settings::page(ws, Some(shown), s, w, &look, &tag, ui, held),
        ),
    };
    let drawn = cx.drawn.take();
    Page {
        title,
        side: side(Some(shown), &route, s, w, kindle, &look, &tag, ui, held),
        main,
        lang: tag,
        look,
        arrows: drawn.arrows,
        pickable: drawn.pickable,
        slim: drawn.slim,
    }
}

/// `Ctx`: what every page of one render reads.
struct Ctx<'a> {
    /// `shown`: the record the page draws.
    shown: &'a Shown,
    stats: &'a Stats,
    s: &'static Strings,
    w: &'static Words,
    lang: Lang,
    /// `tag`: `Lang::language_tag` of the language set.
    tag: String,
    week: WeekStart,
    from: StatsFrom,
    /// `today`: the clock's day, which every page reads as today.
    today: i64,
    /// `opened`: the record's first day with reading on it.
    opened: i64,
    look: Look,
    tones: &'a [[u8; 3]],
    covers: &'a [Option<PathBuf>],
    kindles: &'a [Option<String>],
    /// [`Shown::serials`], [`Shown::labels`], [`Shown::corrected`] and [`Shown::written`].
    serials: &'a [String],
    labels: &'a [String],
    corrected: &'a HashSet<(String, HighlightId)>,
    written: &'a HashMap<(String, HighlightId), Laid>,
    /// [`Shown::metadata`], [`Shown::own`] and [`Shown::linked`].
    metadata: &'a [crate::metadata::Set],
    own: &'a [(String, String)],
    linked: &'a crate::metadata::links::Links,
    /// `Settings::show_uncovered`, which `view::books::listed` takes.
    uncovered: bool,
    /// `width`: the width a chart inside a card takes.
    width: f32,
    ui: &'a Ui,
    held: &'a Held,
    /// `app`: where the page makes the fields it draws for the first time.
    app: RefCell<&'a mut App>,
    /// `drawn`: what the page states beside its elements.
    drawn: RefCell<Drawn>,
}

/// `RANKED`: a ranked row less its bar: its name, time and books and its three gaps.
const RANKED: f32 = 132.0 + 64.0 + 54.0 + 3.0 * 10.0;

/// `PAIRED`: the narrowest chart beside another card: [`RANKED`] and a bar as wide as its time.
const PAIRED: f32 = RANKED + 64.0;

impl Ctx<'_> {
    /// `field`: the field `key` names, made holding `init` the first time the page draws it, what
    /// it says told the window; `set` sets it as each page draws it.
    fn field(
        &self,
        key: Key,
        init: impl FnOnce() -> String,
        set: impl FnOnce(&mut Field),
    ) -> Entity<Field> {
        self.held.used.borrow_mut().push(key.clone());
        let mut app = self.app.borrow_mut();
        let field = match self.held.field(&key) {
            Some(field) => field,
            None => {
                let text = init();
                let tell = self.ui.teller(key.clone());
                self.held.was.borrow_mut().insert(key.clone(), text.clone());
                let field = app.new(|cx| {
                    let mut field = Field::new(cx);
                    field.set_text(&text);
                    field.set_tell(tell);
                    field
                });
                self.held.fields.borrow_mut().insert(key, field.clone());
                field
            }
        };
        field.update(*app, |field, _| set(field));
        field
    }

    /// `typed`: the words of the field `key` names, empty where the page holds none, noted in
    /// [`act::Blocks::read`] as the page read them.
    fn typed(&self, key: &Key) -> String {
        let words = self.held.text(key, &self.app.borrow());
        self.held.blocks.read(key, &words);
        words
    }

    /// `focused`: whether the field `key` names holds the keys.
    fn focused(&self, key: &Key) -> bool {
        self.held.focused.as_ref() == Some(key)
    }

    /// `input`: `el` holding `field`, a press anywhere on it giving the field the keys.
    fn input(&self, el: Div, field: &Entity<Field>) -> Div {
        let focus = field.clone();
        el.cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                focus.update(cx, |field, cx| field.focus(false, window, cx));
            })
            .child(field.clone())
    }

    /// `boxed`: the field `key` names, holding `init` once made and set by `set` as each
    /// page draws it, ringed by a rule, the accent's while it holds the keys.
    fn boxed(&self, key: Key, init: impl FnOnce() -> String, set: impl FnOnce(&mut Field)) -> Div {
        let look = &self.look;
        let focused = self.focused(&key);
        let field = self.field(key, init, |field| {
            field.set_colors(c(look.faint), style::selection());
            set(field);
        });
        let el = div()
            .w_full()
            .px(px(12.))
            .py(px(7.))
            .rounded(px(8.))
            .border_1()
            .border_color(c(if focused { look.accent } else { look.rule }))
            .bg(c(look.card))
            .text_color(c(look.ink))
            .text_size(px(14.))
            .when(focused, |this| {
                this.shadow(vec![style::drop(0., 0., 3., c(look.accent_soft))])
            });
        self.input(el, &field)
    }

    /// `track`: `el`, the bounds it is laid out at noted in [`Held::marks`] under `name` as it is
    /// drawn, which the window reads after.
    fn track(&self, name: &'static str, el: Div) -> Div {
        let marks = self.held.marks.clone();
        el.relative().child(
            canvas(
                move |bounds, _, _| {
                    marks.borrow_mut().insert(name, bounds);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
    }

    /// `block`: the block `key` names, `build`'s element or a spacer the height
    /// [`act::Blocks::spacer`] gives, each noted as laid out, the block taking the margins over and
    /// under it and `build`'s element setting none.
    fn block(&self, key: act::Block, build: impl FnOnce() -> AnyElement) -> Div {
        let blocks = &self.held.blocks;
        let spacer = blocks.spacer(key);
        let noted = canvas(blocks.noting(key, spacer.is_some()), |_, _, _, _| {})
            .absolute()
            .inset_0();
        let out = div().relative().child(noted);
        if let Some(height) = spacer {
            return out.h(px(height));
        }
        let drawn = self.held.used.borrow().len();
        let built = build();
        let used = self.held.used.borrow();
        let holds = (self.held.focused.as_ref()).is_some_and(|key| used[drawn..].contains(key));
        blocks.built(key, holds, used.len() > drawn);
        out.child(built)
    }

    /// `half`: the chart width of each of two cards sharing a row ([`split`]): [`Ctx::width`] and a
    /// card's 20 px padding either side, less the 24 px between the two, halved, less the padding.
    fn half(&self) -> f32 {
        (self.width + 40.0 - 24.0) / 2.0 - 40.0
    }

    /// `per_row`: how many cards a row of them holds: two while each chart is [`PAIRED`] wide at
    /// least, else one.
    fn per_row(&self) -> usize {
        match self.half() >= PAIRED {
            true => 2,
            false => 1,
        }
    }

    /// `card_width`: the width the chart of the card at `at` of `count` takes, laid
    /// [`Ctx::per_row`] to a row: [`Ctx::half`] beside another, the whole width alone, as the last
    /// of an odd count is.
    fn card_width(&self, at: usize, count: usize) -> f32 {
        let alone = self.per_row() == 1 || (at + 1 == count && count % 2 == 1);
        match alone {
            true => self.width,
            false => self.half(),
        }
    }

    /// `book_route`: the route of the book at `at` in `Stats::books`.
    fn book_route(&self, at: usize) -> Route {
        Route::book(key_of(&self.stats.books[at]))
    }

    /// `serial`: the cut serial of the Kindle the book at `at` is from, empty for the backups
    /// naming none.
    fn serial(&self, at: usize) -> &str {
        self.shown.serial(at)
    }

    /// `paper_of`: the paper book at `at`, or the one joined to the Kindle book at `at`, as its
    /// Kindle's `p` row states it, with that Kindle's record; `None` for a Kindle book read on the
    /// Kindle alone.
    fn paper_of(&self, at: usize) -> Option<(&Record, &readinglog_native::paper::PaperBook)> {
        self.shown.paper_of(at)
    }

    /// `rows_of`: the record of the Kindle the book at `at` is from, as its rows stand.
    fn rows_of(&self, at: usize) -> Option<&Record> {
        self.shown.rows_of(at)
    }

    /// `kindle`: the Kindle the book at `at` is from, where `kindles` names one.
    fn kindle(&self, at: usize) -> Option<&str> {
        self.kindles.get(at).and_then(|k| k.as_deref())
    }

    /// `laid`: the note written here that `Record::drawn` laid as `highlight`, in the book at `at`.
    fn laid(
        &self,
        at: usize,
        highlight: &readinglog_native::highlights::Highlight,
    ) -> Option<&Laid> {
        self.written
            .get(&(self.serial(at).to_string(), HighlightId::of(highlight)))
    }

    /// `cover`: the cover of the book at `at`, filling its box, or one [`made`](Self::made) where
    /// it has none; `words` false sets no words on a made one, as a thumbnail's.
    fn cover(&self, at: usize, words: bool) -> AnyElement {
        match &self.covers[at] {
            Some(path) => img(path.clone())
                .size_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => self.made(at, words),
        }
    }

    /// `made`: the cover the book at `at` draws with none of its own, its title on its tone.
    fn made(&self, at: usize, words: bool) -> AnyElement {
        let book = &self.stats.books[at];
        let [r, g, b] = self.tones[at];
        let tag = language_of(&book.language, &book.title);
        let author = language_of(&book.language, &book.author);
        let ground = linear_gradient(
            160.,
            linear_color_stop(c([r, g, b]), 0.),
            linear_color_stop(c([r / 2, g / 2, b / 2]), 1.),
        );
        style::serif(div(), or_page(&tag, &self.tag))
            .absolute()
            .inset_0()
            .px(px(12.))
            .py(px(14.))
            .flex()
            .flex_col()
            .justify_between()
            .bg(ground)
            .text_color(style::white())
            .text_size(px(15.))
            .line_height(relative(1.25))
            .overflow_hidden()
            .when(words, |this| {
                this.child(book.title.clone()).child(
                    style::sans(div(), or_page(&author, &self.tag))
                        .text_size(px(11.))
                        .opacity(0.85)
                        .child(book.author.clone()),
                )
            })
            .into_any_element()
    }

    /// `unidentified`: the note closing a list of books: how many unidentified books `days` holds
    /// and the time on them, `None` where it holds none.
    fn unidentified(&self, days: std::ops::RangeInclusive<i64>) -> Option<AnyElement> {
        let (books, seconds) = self.stats.unidentified_over(days);
        match books {
            0 => None,
            _ => Some(
                style::more(&self.look)
                    .mt(px(12.))
                    .child(format!(
                        "{books} {} · {}",
                        self.s.unidentified,
                        date::duration(seconds, self.s)
                    ))
                    .into_any_element(),
            ),
        }
    }

    /// `link`: an element `id` names that opens `to`.
    fn link(&self, id: impl Into<ElementId>, to: Route) -> Stateful<Div> {
        self.ui.on(div().id(id), Act::Go(to))
    }

    /// `chip`: a chip opening `to`, lit where it is the route standing.
    fn chip(&self, id: impl Into<ElementId>, to: Route, name: &str, on: bool) -> AnyElement {
        self.ui
            .on(style::chip(&self.look, on).id(id), Act::Go(to))
            .child(name.to_string())
            .into_any_element()
    }

    /// `wide`: how wide `said` sets on one line, `size` px of `face` in `weight`.
    fn wide(&self, said: &str, face: style::Face, weight: FontWeight, size: f32) -> f32 {
        let text = WindowTextSystem::new(self.app.borrow().text_system().clone());
        let run = TextRun {
            len: said.len(),
            font: face.font(&self.tag, weight),
            ..TextRun::default()
        };
        let line = text.layout_line(said, px(size), &[run], None);
        line.width.into()
    }

    /// `columns`: how many columns `least` wide at the least and `gap` apart `room` holds, one at
    /// the least.
    fn columns(&self, room: f32, least: f32, gap: f32) -> u16 {
        (((room + gap) / (least + gap)).floor() as u16).max(1)
    }

    /// `covers`: the cover grid of `books`, each as `tile` draws it: as many columns 132 px wide
    /// at the least as the page's width holds, 24 px apart, each row a [`Ctx::block`] `kind`
    /// names by its place, 30 px under the row before.
    fn covers(
        &self,
        kind: &'static str,
        books: &[usize],
        tile: impl Fn(usize) -> AnyElement,
    ) -> Div {
        let columns = self.columns(self.width + 40.0, 132.0, 24.0);
        let rows = books.chunks(usize::from(columns)).enumerate();
        div().children(rows.map(|(nth, row)| {
            self.block((kind, nth), || {
                div()
                    .grid()
                    .grid_cols(columns)
                    .gap_x(px(24.))
                    .children(row.iter().map(|at| tile(*at)))
                    .into_any_element()
            })
            .when(nth > 0, |this| this.mt(px(30.)))
        }))
    }

    /// `search`: the route's search, holding `query` while it lacks the keys and `hint` while
    /// empty, a clear button standing while it holds words; `small` sets it as a heading's.
    fn search(&self, query: &str, hint: &str, small: bool) -> Div {
        let look = &self.look;
        let (size, pad) = if small { SMALL_SEARCH } else { SEARCH };
        let focused = self.focused(&Key::Search);
        let field = self.field(
            Key::Search,
            || query.to_string(),
            |field| {
                if !focused {
                    field.set_text(query);
                }
                field.set_placeholder(hint.to_string());
                field.set_colors(c(look.faint), style::selection());
            },
        );
        let held = !self.typed(&Key::Search).is_empty();
        let clear = {
            let field = field.clone();
            let tell = self.ui.teller(Key::Search);
            div()
                .id("search-clear")
                .flex_none()
                .size(px(14.))
                .ml(px(4.))
                .rounded(px(7.))
                .bg(c(look.faint))
                .text_color(style::white())
                .text_size(px(10.))
                .line_height(px(14.))
                .flex()
                .justify_center()
                .cursor_default()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    field.update(cx, |field, cx| {
                        field.set_text("");
                        field.focus(false, window, cx);
                    });
                    tell(crate::widget::field::Said::Changed, window, cx);
                })
                .child("×")
        };
        let el = div()
            .flex()
            .items_center()
            .flex_none()
            .w(px(if small { 220. } else { 240. }))
            .px(px(if small { 10. } else { 12. }))
            .py(px(pad))
            .rounded(px(8.))
            .border_1()
            .border_color(c(if focused { look.accent } else { look.rule }))
            .bg(c(look.card))
            .text_color(c(look.ink))
            .text_size(px(size))
            .font_weight(gpui::FontWeight::NORMAL)
            .when(focused, |this| {
                this.shadow(vec![style::drop(0., 0., 3., c(look.accent_soft))])
            });
        self.input(el, &field).when(held, |this| this.child(clear))
    }
}

/// `SEARCH`: the search field's text size and the padding over its text; `SMALL_SEARCH`, a
/// heading's.
const SEARCH: (f32, f32) = (13., 6.);
const SMALL_SEARCH: (f32, f32) = (12., 4.);

/// `Card`: what draws one card of the rows [`split`] lays out.
type Card<'a> = Box<dyn FnOnce() -> AnyElement + 'a>;

/// `split`: `cards` [`Ctx::per_row`] to a row, each card an equal share of it, 24 px apart, each
/// row a [`Ctx::block`] `kind` names by its place, 30 px under what is over it.
fn split(cx: &Ctx, kind: &'static str, cards: Vec<Card<'_>>) -> Vec<AnyElement> {
    let per_row = cx.per_row();
    let mut out = Vec::new();
    let mut cards = cards.into_iter().peekable();
    while cards.peek().is_some() {
        let row: Vec<Card> = cards.by_ref().take(per_row).collect();
        let block = cx.block((kind, out.len()), || {
            let row = row
                .into_iter()
                .map(|card| div().flex_1().min_w_0().child(card()));
            div().flex().gap(px(24.)).children(row).into_any_element()
        });
        out.push(block.mt(px(30.)).into_any_element());
    }
    out
}

/// `labelled`: `label` in small soft words over `field`, 12 px over what follows.
fn labelled(look: &Look, label: impl IntoElement, field: Div) -> Div {
    div()
        .relative()
        .mb(px(12.))
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(10.))
                .mb(px(4.))
                .text_size(px(11.))
                .text_color(c(look.soft))
                .child(div().min_w_0().child(label)),
        )
        .child(field)
}

/// `underlined`: `said` as a lede's link: a link onto `to` over a rule, the rule in ink under the
/// pointer.
fn underlined(cx: &Ctx, id: impl Into<ElementId>, to: Route, said: Div) -> AnyElement {
    let look = &cx.look;
    cx.link(id, to)
        .border_b_1()
        .border_color(c(look.rule))
        .hover(|this| this.border_color(c(look.ink)))
        .child(said)
        .into_any_element()
}

/// `or_page`: `tag`, or the page's own `page` where `tag` names none.
fn or_page<'a>(tag: &'a str, page: &'a str) -> &'a str {
    match tag.is_empty() {
        true => page,
        false => tag,
    }
}

/// `side`: the sidebar: under `shown`, the screens, the record's years, a Kindle plugged in and
/// the way to a backup; under any record, the way to the settings.
#[allow(clippy::too_many_arguments)]
fn side(
    shown: Option<&Shown>,
    route: &Route,
    s: &Strings,
    w: &Words,
    kindle: Option<&str>,
    look: &Look,
    tag: &str,
    ui: &Ui,
    held: &Held,
) -> AnyElement {
    let item = |id: SharedString, to: Route, name: &str, lit: bool, year: bool| {
        let d = div()
            .id(id)
            .px(px(10.))
            .py(px(if year { 4. } else { 7. }))
            .mb(px(2.))
            .rounded(px(7.))
            .text_size(px(if year { 13. } else { 14. }))
            .text_color(c(look.soft))
            .when(lit, |this| {
                this.bg(c(look.card))
                    .text_color(c(look.ink))
                    .font_weight(style::SEMIBOLD)
                    .shadow(vec![style::drop(1., 2., 0., style::shade())])
            })
            .child(name.to_string());
        ui.on(d, Act::Go(to))
    };
    let mut out = div()
        .id("side")
        .flex_none()
        .w(px(208.))
        .h_full()
        .overflow_y_scroll()
        .bg(c(look.side))
        .border_r_1()
        .border_color(c(look.rule))
        .px(px(12.))
        .py(px(22.))
        .flex()
        .flex_col()
        .child(
            style::serif(div(), tag)
                .text_size(px(19.))
                .font_weight(style::SEMIBOLD)
                .mx(px(10.))
                .mb(px(22.))
                .child("Reading Log"),
        );
    if let Some(shown) = shown {
        let today = matches!(route, Route::Today) || *route == Route::Day(shown.today);
        let rhythm = !today && matches!(route, Route::Span(..) | Route::Day(_));
        let books = matches!(route, Route::Books { .. } | Route::Book { .. });
        let journal = matches!(route, Route::Journal { .. });
        out = out.child(
            div()
                .flex()
                .flex_col()
                .child(item("today".into(), Route::Today, s.today, today, false))
                .child(item(
                    "rhythm".into(),
                    Route::Span(Span::AllTime, 0),
                    s.rhythm,
                    rhythm,
                    false,
                ))
                .child(item(
                    "books".into(),
                    Route::shelf(Shelf::All, None),
                    s.books,
                    books,
                    false,
                ))
                .child(item(
                    "journal".into(),
                    Route::journal(),
                    s.journal_tab,
                    journal,
                    false,
                )),
        );
        let mut years = div().mt(px(18.)).flex().flex_col().child(
            div()
                .text_size(px(11.))
                .text_color(c(look.faint))
                .mx(px(10.))
                .mb(px(6.))
                .child(style::upper(s.year)),
        );
        for year in shown.years() {
            let to = Route::Span(Span::Year, in_year(shown.today, year));
            let lit = matches!(route, Route::Span(Span::Year, day) if date::civil_from_days(*day).0 == year);
            years = years.child(item(
                format!("year-{year}").into(),
                to,
                &year.to_string(),
                lit,
                true,
            ));
        }
        let all = Route::Span(Span::AllTime, 0);
        let lit = *route == all;
        years = years.child(item("all-time".into(), all, s.all_time, lit, true));
        out = out.child(years);
    }
    let mut foot = div().mt_auto().flex().flex_col().gap(px(2.)).pt(px(18.));
    if let (Some(shown), Some(serial)) = (shown, kindle) {
        foot = foot.child(kindle_card(
            w,
            &shown.called(serial),
            serial,
            look,
            ui,
            held,
            true,
        ));
    }
    if shown.is_some() {
        foot = foot.child(
            ui.on(style::quiet(look).id("pick"), Act::PickBackup)
                .hover(|this| this.text_color(c(look.ink)))
                .child(w.choose_backup),
        );
    }
    let on = *route == Route::Settings;
    foot = foot.child(
        ui.on(
            style::quiet(look)
                .id("settings")
                .when(on, |this| {
                    this.bg(c(look.card))
                        .text_color(c(look.ink))
                        .font_weight(style::SEMIBOLD)
                        .shadow(vec![style::drop(1., 2., 0., style::shade())])
                })
                .hover(|this| this.text_color(c(look.ink))),
            Act::Go(Route::Settings),
        )
        .child(s.config),
    );
    out.child(foot).into_any_element()
}

/// `kindle_card`: the card of the Kindle plugged in under the cut serial `serial`, `name` over the
/// line the window sets as a sync goes, and Try again once a sync stops; `side` sets it as the
/// sidebar's.
pub(super) fn kindle_card(
    w: &Words,
    name: &str,
    serial: &str,
    look: &Look,
    ui: &Ui,
    held: &Held,
    side: bool,
) -> AnyElement {
    let card = held.card.as_ref().filter(|card| card.serial == serial);
    let line = card.map(|card| card.line.clone()).unwrap_or_default();
    let busy = card.is_some_and(|card| card.busy);
    let wrong = card.is_some_and(|card| card.wrong);
    let named = div()
        .text_color(c(look.ink))
        .font_weight(style::BOLD)
        .when(side, |this| this.text_size(px(13.)).mb(px(2.)))
        .child(name.to_string());
    let size = if side { 12. } else { 14. };
    let state = div()
        .min_w_0()
        .flex()
        .items_start()
        .when(side, |this| this.mt(px(2.)))
        .when(wrong, |this| this.text_color(c(look.mark)))
        .when(busy, |this| {
            this.child(
                div()
                    .flex_none()
                    .w(px(7.))
                    .h(px(7.))
                    .mt(px(style::Face::Sans.baseline(size) - 8.))
                    .mr(px(6.))
                    .rounded(px(3.5))
                    .bg(c(look.accent)),
            )
        })
        .child(div().min_w_0().child(line));
    let again = wrong.then(|| {
        ui.on(
            style::button(look)
                .id(SharedString::from(format!("again-{serial}")))
                .when(side, |this| {
                    this.mt(px(8.)).w_full().flex().justify_center()
                }),
            Act::Sync(serial.to_string()),
        )
        .child(w.try_again)
    });
    let out = match side {
        true => div()
            .mx(px(4.))
            .mb(px(10.))
            .p(px(10.))
            .rounded(px(9.))
            .bg(c(look.card))
            .shadow(vec![style::drop(1., 2., 0., style::shade())])
            .text_size(px(12.))
            .text_color(c(look.soft))
            .flex()
            .flex_col(),
        false => div()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .mb(px(18.)),
    };
    out.child(named)
        .child(state)
        .children(again)
        .into_any_element()
}

/// `language_of`: the language `text` of a book tagged `tag` is set in: the Han convention
/// `Script::resolve` reads off the two, as the Kindle picks a face, or `tag` where it reads
/// `Script::Unknown`.
fn language_of(tag: &str, text: &str) -> String {
    let named = match Script::resolve(Script::of_language(tag), text) {
        Script::Japanese => "ja",
        Script::SimplifiedChinese => "zh-Hans",
        Script::TraditionalChinese => "zh-Hant",
        Script::Korean => "ko",
        Script::Unknown => tag.trim(),
    };
    named.to_string()
}

/// `text` as a URL part: every byte outside `A-Z a-z 0-9 - . _ ~` as `%XX`.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

/// `filters`: the values a Books `query` narrows to, in its order; each `by` opens
/// one, the `type` and `is` that follow it up to the next `by` its own.
fn filters(query: &str) -> Vec<By> {
    let mut out: Vec<By> = Vec::new();
    let mut open = false;
    for (key, value) in query.split('&').filter_map(|pair| pair.split_once('=')) {
        let value = unescape(value);
        match key {
            "by" => {
                let one = match value.as_str() {
                    "author" => Some(By::Author(None)),
                    "publisher" => Some(By::Publisher(None)),
                    "tag" => Some(By::Tag(String::new(), None)),
                    _ => None,
                };
                open = one.is_some();
                out.extend(one);
            }
            "type" if open => {
                if let Some(By::Tag(r#type, _)) = out.last_mut() {
                    *r#type = value;
                }
            }
            "is" if open && !value.is_empty() => {
                if let Some(By::Author(is) | By::Publisher(is) | By::Tag(_, is)) = out.last_mut() {
                    *is = Some(value);
                }
            }
            _ => {}
        }
    }
    out
}

/// [`escape`] read back, and `+` as a space; a `%` with no two hex digits
/// after it stands as itself.
fn unescape(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match bytes[at] {
            b'%' if at + 2 < bytes.len() => match (hex(bytes[at + 1]), hex(bytes[at + 2])) {
                (Some(high), Some(low)) => {
                    out.push((high * 16 + low) as u8);
                    at += 3;
                    continue;
                }
                _ => out.push(b'%'),
            },
            b'+' => out.push(b' '),
            other => out.push(other),
        }
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_route_reads_back_the_link_it_makes() {
        let day = date::parse_day("2026-09-02").unwrap();
        let routes = [
            Route::Today,
            Route::Day(day),
            Route::Span(Span::Week, day),
            Route::Span(Span::Month, day),
            Route::Span(Span::Year, day),
            Route::Span(Span::AllTime, 0),
            Route::Books {
                shelf: Shelf::Finished,
                order: Sort::Time,
                way: Way::Up,
                query: "川辺 & co".into(),
                window: Some(Narrowed {
                    span: Span::Month,
                    day,
                }),
                by: vec![
                    By::Author(Some("Doe, John".into())),
                    By::Tag("ジャンル".into(), Some("SF & ミステリ".into())),
                    By::Tag("Form".into(), None),
                    By::Tag("Language".into(), Some("a=b".into())),
                    By::Publisher(None),
                ],
                editing: true,
            },
            metadata::narrowed(By::Tag("language".into(), None), None),
            metadata::narrowed(By::Author(Some("Doe, John".into())), None),
            Route::shelf(Shelf::All, None),
            Route::Book {
                key: "*AB/CD?".into(),
                reading: Some(1),
                way: Way::Up,
                query: "a b".into(),
            },
            Route::book("B1".into()),
            Route::Journal {
                mode: Mode::Book,
                way: Way::Up,
                query: "a b".into(),
            },
            Route::journal(),
            Route::Settings,
        ];
        for route in routes {
            let link = route.link();
            assert_eq!(Route::parse(link.trim_start_matches('#')), route, "{link}");
        }
        assert_eq!(Route::parse("/nowhere"), Route::Today);
        assert_eq!(Route::parse("/year/soon"), Route::Today);
        let first = |said: &str| date::parse_day(said).unwrap();
        assert_eq!(
            Route::parse("/month/2026-09"),
            Route::Span(Span::Month, first("2026-09-01"))
        );
        assert_eq!(
            Route::parse("/year/2026"),
            Route::Span(Span::Year, first("2026-01-01"))
        );
    }

    #[test]
    fn a_broken_escape_stands_as_itself() {
        assert_eq!(unescape("100%"), "100%");
        assert_eq!(unescape("%zz%2"), "%zz%2");
        assert_eq!(unescape("a+b%20c"), "a b c");
    }

    #[test]
    fn every_refusal_is_said_in_every_language() {
        use readinglog_native::paper::Refusal;
        let all = [
            Refusal::Untitled,
            Refusal::NoPages,
            Refusal::UnderLogged,
            Refusal::NotAnInstant,
            Refusal::Backwards,
            Refusal::TooLong,
            Refusal::Ahead,
            Refusal::Pages,
            Refusal::Overlaps,
            Refusal::NoBook,
            Refusal::NoSitting,
            Refusal::Unread,
            Refusal::Unfinished,
            Refusal::NoWords,
            Refusal::NoHighlight,
        ];
        for lang in Lang::ALL {
            let w = Words::of(lang);
            for one in all {
                let said = refusal(&anyhow::Error::from(one), w);
                assert!(
                    said.is_some_and(|said| !said.is_empty()),
                    "{lang:?} {one:?}"
                );
            }
            let nowhere = anyhow::Error::from(crate::paper::NoKindle);
            assert_eq!(refusal(&nowhere, w), Some(w.no_kindle));
            let blank = anyhow::Error::from(crate::paper::NotAPicture);
            assert_eq!(refusal(&blank, w), Some(w.not_a_picture));
            assert_eq!(refusal(&anyhow::anyhow!("a disk error"), w), None);
        }
    }

    #[test]
    fn text_is_tagged_with_the_convention_its_book_and_characters_name() {
        assert_eq!(language_of("", "川辺の記録"), "ja", "kana");
        assert_eq!(language_of("", "盛世"), "zh-Hans", "bare Han");
        assert_eq!(language_of("zh-TW", "盛世"), "zh-Hant");
        assert_eq!(language_of("ja", "盛世"), "ja", "the tag before the text");
        assert_eq!(language_of("en", "The Iliad"), "en");
    }
}
