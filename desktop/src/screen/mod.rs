//! `screen`: the window's screens, each [`Route`] drawn as HTML off the record as of the
//! clock's day, the charts inline SVG, every figure a Kindle view's own and every day, span and
//! book a link to its own page.

mod book;
mod books;
mod chart;
mod day;
mod journal;
mod look;
mod metadata;
mod paper;
mod rhythm;
mod settings;
mod tile;
mod words;

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::PathBuf;

use readinglog_native::date;
use readinglog_native::font::Script;
use readinglog_native::lang::{Lang, Strings};
use readinglog_native::record::Record;
use readinglog_native::settings::{Settings, StatsFrom, WeekStart};
use readinglog_native::stats::Stats;
use readinglog_native::ui::paint::Palette;
use readinglog_native::view::{Shelf, Sort, Span, Way, Window};

pub use journal::Mode;
pub use look::Look;
pub use paper::refusal;
pub use words::Words;

use crate::edits::HighlightId;
use crate::metadata::By;
use crate::notes::Laid;
use crate::workspace::Workspace;

/// `Page`: one screen as the window sets it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Page {
    pub title: String,
    pub side: String,
    pub main: String,
    /// [`Look::css`] for the colour scheme set.
    pub vars: String,
    /// `Lang::language_tag` of the language set, for the page's `<html>`.
    pub lang: String,
}

/// `Route`: where a page is asked for, as the window's hash states it: `/`, `/day/`, `/week/`,
/// `/month/` and `/year/` with a date (`<yyyy-mm>` and `<yyyy>` the first day), `/all`, `/books`,
/// `/book/<key>`, `/journal`, `/settings`.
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
        window: Option<Window>,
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
                        .map(|(span, day)| Window { span, day })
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
                    Some(Window { span, day }) => (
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
    fn shelf(shelf: Shelf, window: Option<Window>) -> Route {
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
    fn book(key: String) -> Route {
        Route::Book {
            key,
            reading: None,
            way: Way::Down,
            query: String::new(),
        }
    }

    /// `journal`: the Journal route as a [`Mode::Timeline`], newest first.
    fn journal() -> Route {
        Route::Journal {
            mode: Mode::Timeline,
            way: Way::Down,
            query: String::new(),
        }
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

/// `Covers`: how a page names a cover file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Covers {
    /// `Window`: a `data-cover` path, which `convertFileSrc` in `app.js` turns into an asset URL.
    Window,
    /// `Files`: a `file:` URL, which a page read off the disk loads.
    Files,
}

/// `Shown`: the record as every screen states it: `Stats` as of `today` under the settings
/// `Workspace::config` names, each book in the metadata its Kindle's record sets, and each book's
/// cover, tone and Kindle.
pub struct Shown {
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
            .zip(&covers)
            .map(|(b, c)| {
                c.as_deref()
                    .and_then(look::cover_tone)
                    .unwrap_or_else(|| look::title_tone(&b.title))
            })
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

    /// `years`: the years holding a sitting, newest first.
    fn years(&self) -> Vec<i64> {
        let year = |at: Option<&(i64, i64)>| at.map(|(day, _)| date::civil_from_days(*day).0);
        match (year(self.stats.days.first()), year(self.stats.days.last())) {
            (Some(first), Some(last)) => (first..=last).rev().collect(),
            _ => Vec::new(),
        }
    }

    /// `book`: the book `key` names, by its index in `Stats::books`.
    fn book(&self, key: &str) -> Option<usize> {
        self.stats.books.iter().position(|b| key_of(b) == key)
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

/// `route` drawn `width` wide off `shown`, the sidebar beside it. `kindle` is
/// the cut serial of the Kindle plugged in, drawn as [`kindle_card`].
pub fn render(
    shown: Option<&Shown>,
    ws: &Workspace,
    route: &Route,
    width: f32,
    links: Covers,
    kindle: Option<&str>,
) -> Page {
    let lang = shown.map_or(ws.config.lang(), |s| s.lang);
    let s = lang.strings();
    let w = Words::of(lang);
    let (settings, _) = ws.config.settings();
    let look = Look::light(&Palette::of(settings.color_scheme));
    let vars = look.css();
    let Some(shown) = shown else {
        let main = match route {
            Route::Settings => settings::page(ws, None, s, w),
            _ => settings::welcome(w, kindle),
        };
        return Page {
            title: "Reading Log".into(),
            side: side(None, route, s, w, kindle),
            main,
            vars,
            lang: lang.language_tag().into(),
        };
    };
    let cx = Ctx {
        stats: &shown.stats,
        s,
        lang,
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
        paper: &shown.paper,
        corrected: &shown.corrected,
        written: &shown.written,
        metadata: &shown.metadata,
        own: &shown.own,
        linked: &shown.linked,
        links,
        uncovered: shown.settings.show_uncovered,
        width: (width - 120.0).max(320.0),
    };
    let route = match route {
        Route::Book { key, .. } if shown.book(key).is_none() => Route::Today,
        other => other.clone(),
    };
    let (title, mut main) = match &route {
        Route::Today => (s.today.to_string(), day::page(&cx, shown.today, true)),
        Route::Day(day) => (date::long_day(*day, s), day::page(&cx, *day, false)),
        Route::Span(Span::AllTime, _) => (
            s.all_time.to_string(),
            rhythm::all_time(&cx, &shown.years()),
        ),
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
        Route::Settings => (s.config.to_string(), settings::page(ws, Some(shown), s, w)),
    };
    main.push_str(&editor(s, w));
    let _ = write!(
        main,
        "<div id=\"metawords\" hidden data-undo=\"{}\" data-changed=\"{}\"></div>",
        esc(w.undo),
        esc(w.changed)
    );
    Page {
        title,
        side: side(Some(shown), &route, s, w, kindle),
        main,
        vars,
        lang: lang.language_tag().into(),
    }
}

/// `editor`: the editors `app.js` opens: a highlight's, `revert` only on words set here; a desktop
/// note's, `delete-note` taken away on no note; and a paper book's passage's, its words over its
/// page, `delete-passage` taken away on a new one.
fn editor(s: &Strings, w: &Words) -> String {
    format!(
        "<template id=\"editor\"><div class=\"editor\"><p class=\"acts\">\
         <button data-act=\"revert\" data-tip=\"{}\">{}</button>\
         <button data-act=\"cancel\">{}</button>\
         <button class=\"save\" data-act=\"save\">{}</button></p></div></template>\
         <template id=\"note-editor\"><div class=\"editor\"><textarea data-part=\"note\"></textarea>\
         <p class=\"acts\"><button data-act=\"delete-note\">{}</button>\
         <button data-act=\"cancel-note\">{}</button>\
         <button class=\"save\" data-act=\"save-note\">{}</button></p></div></template>\
         <template id=\"passage-editor\"><div class=\"editor\" data-passage>\
         <textarea data-part=\"passage\" placeholder=\"{}\"></textarea>\
         <p class=\"acts\"><label class=\"onpage\"><span>{}</span>\
         <input class=\"box\" data-part=\"page\" autocomplete=\"off\" spellcheck=\"false\"></label>\
         <button data-act=\"delete-passage\">{}</button>\
         <button data-act=\"cancel\">{}</button>\
         <button class=\"save\" data-act=\"save-passage\">{}</button></p></div></template>",
        esc(w.revert_tip),
        esc(w.revert),
        esc(s.cancel),
        esc(w.save),
        esc(w.delete),
        esc(s.cancel),
        esc(w.save),
        esc(w.type_passage),
        esc(s.at_page),
        esc(w.delete),
        esc(s.cancel),
        esc(w.save)
    )
}

/// `Ctx`: what every page of one render reads.
struct Ctx<'a> {
    stats: &'a Stats,
    s: &'static Strings,
    lang: Lang,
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
    /// [`Shown::serials`], [`Shown::labels`], [`Shown::paper`], [`Shown::corrected`] and
    /// [`Shown::written`].
    serials: &'a [String],
    labels: &'a [String],
    paper: &'a [(String, Record)],
    corrected: &'a HashSet<(String, HighlightId)>,
    written: &'a HashMap<(String, HighlightId), Laid>,
    /// [`Shown::metadata`], [`Shown::own`] and [`Shown::linked`].
    metadata: &'a [crate::metadata::Set],
    own: &'a [(String, String)],
    linked: &'a crate::metadata::links::Links,
    links: Covers,
    /// `Settings::show_uncovered`, which `view::books::listed` takes.
    uncovered: bool,
    /// `width`: the width a chart inside a card takes.
    width: f32,
}

/// `RANKED`: a ranked row less its bar: `.ranked .r`'s name, time and books and its three gaps.
const RANKED: f32 = 132.0 + 64.0 + 54.0 + 3.0 * 10.0;

/// `PAIRED`: the narrowest chart beside another card: [`RANKED`] and a bar as wide as its time.
const PAIRED: f32 = RANKED + 64.0;

impl Ctx<'_> {
    /// `half`: the chart width of each of two cards sharing a row (`.split`): [`Ctx::width`] and a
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

    /// `book_link`: the route of the book at `at` in `Stats::books`.
    fn book_link(&self, at: usize) -> String {
        Route::book(key_of(&self.stats.books[at])).link()
    }

    /// `serial`: the cut serial of the Kindle the book at `at` is from, empty for the backups
    /// naming none.
    fn serial(&self, at: usize) -> &str {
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

    /// `paper_of`: the paper book at `at`, or the one joined to the Kindle book at `at`, as its
    /// Kindle's `p` row states it, with that Kindle's record; `None` for a Kindle book read on the
    /// Kindle alone.
    fn paper_of(&self, at: usize) -> Option<(&Record, &readinglog_native::paper::PaperBook)> {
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

    /// `rows_of`: the record of the Kindle the book at `at` is from, as its rows stand.
    fn rows_of(&self, at: usize) -> Option<&Record> {
        let serial = self.serial(at);
        self.paper
            .iter()
            .find(|(held, _)| held == serial)
            .map(|(_, rows)| rows)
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

    /// `cover`: the cover of the book at `at`, or one [`made`](Self::made) where it has none.
    fn cover(&self, at: usize) -> String {
        if let Some(path) = &self.covers[at] {
            let path = esc(&path.to_string_lossy());
            return match self.links {
                Covers::Window => format!("<img data-cover=\"{path}\" alt=\"\">"),
                Covers::Files => format!("<img src=\"file://{path}\" alt=\"\">"),
            };
        }
        self.made(at)
    }

    /// `made`: the cover the book at `at` draws with none of its own, its title on its tone.
    fn made(&self, at: usize) -> String {
        let book = &self.stats.books[at];
        let [r, g, b] = self.tones[at];
        format!(
            "<div class=\"made\"{} style=\"background: linear-gradient(160deg, rgb({r},{g},{b}), rgb({},{},{}))\">\
             <span>{}</span><small{}>{}</small></div>",
            lang(&book.language, &book.title),
            r / 2,
            g / 2,
            b / 2,
            esc(&book.title),
            lang(&book.language, &book.author),
            esc(&book.author)
        )
    }

    /// `unidentified`: the note closing a list of books: how many unidentified books `days` holds
    /// and the time on them, empty where it holds none.
    fn unidentified(&self, days: std::ops::RangeInclusive<i64>) -> String {
        let (books, seconds) = self.stats.unidentified_over(days);
        match books {
            0 => String::new(),
            _ => format!(
                "<p class=\"more\">{books} {} · {}</p>",
                esc(self.s.unidentified),
                esc(&date::duration(seconds, self.s))
            ),
        }
    }
}

/// `side`: the sidebar: under `shown`, the screens, the years with reading, a Kindle plugged in and
/// the way to a backup; under any record, the way to the settings.
fn side(
    shown: Option<&Shown>,
    route: &Route,
    s: &Strings,
    w: &Words,
    kindle: Option<&str>,
) -> String {
    let mut out = String::from("<p class=\"name\">Reading Log</p>");
    let item = |out: &mut String, to: &Route, name: &str, lit: bool| {
        let _ = write!(
            out,
            "<a href=\"{}\"{}>{}</a>",
            to.link(),
            if lit { " class=\"on\"" } else { "" },
            esc(name)
        );
    };
    if let Some(shown) = shown {
        out.push_str("<div class=\"nav\">");
        let today = matches!(route, Route::Today) || *route == Route::Day(shown.today);
        item(&mut out, &Route::Today, s.today, today);
        let rhythm = !today && matches!(route, Route::Span(..) | Route::Day(_));
        item(&mut out, &Route::Span(Span::AllTime, 0), s.rhythm, rhythm);
        let books = matches!(route, Route::Books { .. } | Route::Book { .. });
        item(&mut out, &Route::shelf(Shelf::All, None), s.books, books);
        let journal = matches!(route, Route::Journal { .. });
        item(&mut out, &Route::journal(), s.journal_tab, journal);
        let _ = write!(
            out,
            "</div><div class=\"nav years\"><p class=\"label\">{}</p>",
            esc(s.year)
        );
        for year in shown.years() {
            let to = Route::Span(Span::Year, in_year(shown.today, year));
            let lit = matches!(route, Route::Span(Span::Year, day) if date::civil_from_days(*day).0 == year);
            item(&mut out, &to, &year.to_string(), lit);
        }
        let all = Route::Span(Span::AllTime, 0);
        item(&mut out, &all, s.all_time, *route == all);
        out.push_str("</div>");
    }
    out.push_str("<div class=\"foot\">");
    if let (Some(shown), Some(serial)) = (shown, kindle) {
        out.push_str(&kindle_card(w, &shown.called(serial), serial, ""));
    }
    if shown.is_some() {
        let _ = write!(
            out,
            "<button type=\"button\" class=\"quiet\" data-act=\"pick\">{}</button>",
            esc(w.choose_backup)
        );
    }
    let _ = write!(
        out,
        "<a href=\"#/settings\" class=\"quiet{}\">{}</a></div>",
        if *route == Route::Settings { " on" } else { "" },
        esc(s.config)
    );
    out
}

/// `kindle_card`: the card of the Kindle plugged in under the cut serial `serial`, `name` over the
/// line `app.js` sets as a sync goes, and `try_again`, hidden until a sync stops; `class` is added
/// to `kindle`.
pub(super) fn kindle_card(w: &Words, name: &str, serial: &str, class: &str) -> String {
    format!(
        "<div class=\"kindle{class}\" data-serial=\"{serial}\"><b>{name}</b><p class=\"state\"></p>\
         <button type=\"button\" class=\"button\" data-act=\"kindle\" data-serial=\"{serial}\" hidden>{again}</button></div>",
        serial = esc(serial),
        name = esc(name),
        again = esc(w.try_again),
    )
}

/// `chip`: a link drawn as a chip, lit where it is the route standing.
fn chip(out: &mut String, href: &str, name: &str, on: bool) {
    let _ = write!(
        out,
        "<a class=\"chip{}\" href=\"{href}\">{}</a>",
        if on { " on" } else { "" },
        esc(name)
    );
}

/// `text` with `&`, `<`, `>` and `"` written as entities.
pub fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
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

/// `lang`: a `lang` attribute stating [`language_of`], or nothing where it names none.
fn lang(tag: &str, text: &str) -> String {
    let named = language_of(tag, text);
    match named.is_empty() {
        true => String::new(),
        false => format!(" lang=\"{}\"", esc(&named)),
    }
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
    use crate::tests::{book, highlight, record_of, scratch, sitting};
    use readinglog_native::view::book::DASH;

    /// `name`'s workspace of two books read over three days, one highlight on the first.
    fn read(name: &str) -> Workspace {
        let ws = Workspace::create(&scratch(name)).unwrap();
        let mut record = record_of(
            vec![
                book(100, "B1", "A Map of Small Rivers"),
                book(200, "B2", "川辺の記録"),
            ],
            vec![
                sitting("2026-09-01T09:00:00", 100, 600),
                sitting("2026-09-02T21:00:00", 200, 1200),
                sitting("2026-10-01T09:00:00", 100, 1800),
            ],
        );
        record.highlights = vec![highlight(
            100,
            "A Map of Small Rivers",
            "2026-09-01T09:05:00",
        )];
        record.save(&ws.record_dir()).unwrap();
        ws
    }

    #[test]
    fn a_book_is_drawn_in_the_metadata_set_on_it_and_keeps_its_highlights() {
        let ws = Workspace::create(&scratch("screen-metadata")).unwrap();
        let mut record = record_of(
            vec![book(100, "B1", "A Map of Small Rivers")],
            vec![sitting("2026-09-01T09:00:00", 100, 600)],
        );
        // `highlight(0, …)` states no extent: `Stats::build` hands it to its book by the title.
        record.highlights = vec![highlight(0, "A Map of Small Rivers", "2026-09-01T09:05:00")];
        record.save(&ws.record_dir()).unwrap();
        let named = crate::metadata::Named {
            kindle: String::new(),
            key: "B1".into(),
            extent: 100,
        };
        let to = |words: &str| Some(crate::metadata::Change::To(words.into()));
        let patch = crate::metadata::Patch {
            title: to("Small Rivers"),
            authors: to("Roe, Jane"),
            publisher: to("Example Press"),
            add: vec![crate::metadata::Tag {
                r#type: "Sprache".into(),
                tag: "Deutsch".into(),
            }],
            ..crate::metadata::Patch::default()
        };
        crate::metadata::edit(&ws, &[named], &patch, "2026-10-31T10:00:00").unwrap();
        let shown = Shown::of(&ws, clock()).unwrap();
        let at = shown
            .stats
            .books
            .iter()
            .position(|b| b.cde_key == "B1")
            .unwrap();
        let book = &shown.stats.books[at];
        assert_eq!(
            (
                book.title.as_str(),
                book.author.as_str(),
                book.language.as_str()
            ),
            ("Small Rivers", "Jane Roe", "de")
        );
        assert_eq!(
            shown.metadata[at].publisher.as_deref(),
            Some("Example Press")
        );
        assert_eq!(shown.stats.highlights_of(at).count(), 1);
        assert_eq!(
            shown.tones[at],
            super::look::title_tone("A Map of Small Rivers"),
            "a coverless book keeps the tone of its Kindle's title"
        );
    }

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
                window: Some(Window {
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

    /// `clock`: the day the clock stands at in these tests, a fortnight past the newest sitting
    /// [`read`] holds.
    fn clock() -> i64 {
        date::parse_day("2026-10-15").unwrap()
    }

    #[test]
    fn every_route_draws_off_the_record_as_of_the_clocks_day() {
        let ws = read("screen-routes");
        let shown = Shown::of(&ws, clock()).unwrap();
        let s = Lang::English.strings();
        let draw = |route: &str| {
            render(
                Some(&shown),
                &ws,
                &Route::parse(route),
                1072.0,
                Covers::Files,
                None,
            )
        };
        let today = draw("/");
        assert_eq!(today.title, "Today");
        assert!(
            today.main.contains(&date::long_day(clock(), s)),
            "{}",
            today.main
        );
        assert!(today.main.contains(s.nothing_read), "nothing read on it");
        assert!(
            today.side.contains("class=\"on\">Today</a>"),
            "{}",
            today.side
        );
        assert!(
            today.side.contains("href=\"#/year/2026-10-15\""),
            "a year opens at the clock's day"
        );
        assert!(
            draw("/day/2026-10-01")
                .main
                .contains("A Map of Small Rivers"),
            "the newest sitting's day states its book"
        );
        let year = draw("/year/2026-09-02");
        assert!(
            year.main.contains("href=\"#/day/2026-09-02\""),
            "a day read on opens"
        );
        assert!(
            !year.main.contains("href=\"#/day/2026-09-03\""),
            "a day with none opens nothing"
        );
        assert!(
            year.main.contains("href=\"#/month/2026-08-02\""),
            "a month name opens its month at the year's day"
        );
        assert!(
            year.main.contains("href=\"#/week/2026-09-02\""),
            "Week opens on the year's day"
        );
        let week = draw("/week/2026-09-02");
        assert!(week.main.contains("href=\"#/day/2026-09-01\""));
        assert!(week.main.contains("川辺の記録"), "what was read that week");
        let month = draw("/month/2026-09");
        assert!(month.main.contains("href=\"#/day/2026-09-02\""));
        let day = draw("/day/2026-09-01");
        assert!(day.main.contains("Some words"), "the day's highlight");
        let books = draw("/books?q=small");
        assert!(books.main.contains("A Map of Small Rivers"));
        assert!(
            !books.main.contains("川辺の記録"),
            "the search narrows the grid"
        );
        let one = draw("/book/B1");
        assert_eq!(one.title, "A Map of Small Rivers");
        assert!(one.main.contains("Some words"), "its highlight");
        assert!(draw("/all").main.contains("<svg"));
        assert!(
            draw("/journal?q=words")
                .main
                .contains("Some <mark>words</mark>")
        );
        assert!(!draw("/journal?q=nothing").main.contains("Some words"));
        assert!(draw("/settings").main.contains("data-set=\"show_unnamed\""));
        for route in [
            "/",
            "/day/2026-09-02",
            "/week/2026-09-02",
            "/month/2026-09",
            "/year/2026",
            "/all",
            "/books",
            "/book/B1",
            "/book/B2",
            "/journal",
        ] {
            let page = draw(route);
            assert!(!page.main.contains(DASH), "{route} states a dash");
            assert!(page.vars.contains("--accent"), "{route}");
        }
    }

    #[test]
    fn the_journal_folds_each_book_into_one_run_and_turns_either_mode_over() {
        use readinglog_native::highlights::Highlight;
        let ws = Workspace::create(&scratch("screen-journal-modes")).unwrap();
        let mut record = record_of(
            vec![
                book(100, "B1", "A Map of Small Rivers"),
                book(200, "B2", "川辺の記録"),
            ],
            vec![
                sitting("2026-09-01T09:00:00", 100, 600),
                sitting("2026-09-02T21:00:00", 200, 1200),
                sitting("2026-10-01T09:00:00", 100, 1800),
            ],
        );
        let said = |extent: i64, title: &str, at: &str, body: &str| Highlight {
            body: body.into(),
            ..highlight(extent, title, at)
        };
        record.highlights = vec![
            said(
                100,
                "A Map of Small Rivers",
                "2026-09-01T09:05:00",
                "Oldest",
            ),
            said(200, "川辺の記録", "2026-09-02T21:05:00", "Middle"),
            said(
                100,
                "A Map of Small Rivers",
                "2026-10-01T09:05:00",
                "Newest",
            ),
        ];
        record.save(&ws.record_dir()).unwrap();
        let shown = Shown::of(&ws, clock()).unwrap();
        let draw = |route: &str| {
            render(
                Some(&shown),
                &ws,
                &Route::parse(route),
                1072.0,
                Covers::Files,
                None,
            )
            .main
        };
        // `runs` lists each run's passages in the order the page sets them.
        let runs = |route: &str| -> Vec<Vec<&str>> {
            draw(route)
                .split("<section class=\"run\">")
                .skip(1)
                .map(|run| {
                    let mut set: Vec<(usize, &str)> = ["Oldest", "Middle", "Newest"]
                        .into_iter()
                        .filter_map(|words| run.find(&format!(">{words}<")).map(|at| (at, words)))
                        .collect();
                    set.sort();
                    set.into_iter().map(|(_, words)| words).collect()
                })
                .collect()
        };
        assert_eq!(
            runs("/journal"),
            [vec!["Newest"], vec!["Middle"], vec!["Oldest"]]
        );
        assert_eq!(
            runs("/journal?way=up"),
            [vec!["Oldest"], vec!["Middle"], vec!["Newest"]]
        );
        // `B1`'s last sitting opens 2026-10-01, after `B2`'s 2026-09-02.
        assert_eq!(
            runs("/journal?mode=book"),
            [vec!["Newest", "Oldest"], vec!["Middle"]]
        );
        assert_eq!(
            runs("/journal?mode=book&way=up"),
            [vec!["Middle"], vec!["Oldest", "Newest"]]
        );
        let searched = draw("/journal?mode=book&q=e");
        for chip in [
            "<a class=\"chip\" href=\"#/journal?q=e\">Timeline</a>",
            "<a class=\"chip on\" href=\"#/journal?mode=book&q=e\">Books</a>",
            "<a class=\"chip\" href=\"#/journal?mode=book&way=up&q=e\">▾</a>",
        ] {
            assert!(searched.contains(chip), "{chip}: {searched}");
        }
        assert!(
            draw("/journal?q=nothing")
                .contains("<div class=\"bar\"><p class=\"lede\">No highlights here.</p>"),
            "a search finding nothing keeps the chips"
        );
    }

    #[test]
    fn every_width_opens_on_now_and_offers_now_away_from_it() {
        let ws = read("screen-now");
        let shown = Shown::of(&ws, clock()).unwrap();
        let draw = |route: &str| {
            render(
                Some(&shown),
                &ws,
                &Route::parse(route),
                1072.0,
                Covers::Files,
                None,
            )
            .main
        };
        let all = draw("/all");
        for span in ["week", "month", "year"] {
            assert!(
                all.contains(&format!("class=\"chip\" href=\"#/{span}/2026-10-15\"")),
                "{span}: {all}"
            );
        }
        for (away, now) in [
            ("/day/2026-09-02", "#/day/2026-10-15"),
            ("/week/2026-09-02", "#/week/2026-10-15"),
            ("/month/2026-09-02", "#/month/2026-10-15"),
            ("/year/2025-10-15", "#/year/2026-10-15"),
        ] {
            let page = draw(away);
            assert!(
                page.contains(&format!("<a class=\"chip\" href=\"{now}\">Now</a>")),
                "{away}: {page}"
            );
            assert!(page.contains("data-key=\"next\""), "{away}");
        }
        for at in [
            "/",
            "/day/2026-10-15",
            "/week/2026-10-15",
            "/month/2026-10-15",
            "/year/2026-10-15",
        ] {
            let page = draw(at);
            assert!(!page.contains(">Now</a>"), "{at}: {page}");
            assert!(!page.contains("data-key=\"next\""), "{at}: no › past now");
        }
    }

    #[test]
    fn a_window_narrows_the_books_to_its_span() {
        let ws = read("screen-window");
        let shown = Shown::of(&ws, clock()).unwrap();
        let page = render(
            Some(&shown),
            &ws,
            &Route::parse("/books?span=month&day=2026-09-02"),
            1072.0,
            Covers::Files,
            None,
        );
        assert!(page.main.contains("川辺の記録"), "put down in September");
        assert!(
            !page.main.contains("A Map of Small Rivers"),
            "put down in October"
        );
    }

    #[test]
    fn the_tags_over_books_offer_what_the_books_shown_hold_each_click_adding_or_taking_off() {
        let ws = Workspace::create(&scratch("screen-filters")).unwrap();
        let record = record_of(
            vec![
                book(100, "B1", "A Map of Small Rivers"),
                book(200, "B2", "Field Notes"),
                book(300, "B3", "The Quiet Harbour"),
            ],
            vec![
                sitting("2026-09-01T09:00:00", 100, 600),
                sitting("2026-09-02T09:00:00", 200, 600),
                sitting("2026-09-03T09:00:00", 300, 600),
            ],
        );
        record.save(&ws.record_dir()).unwrap();
        let tag = |r#type: &str, tag: &str| crate::metadata::Tag {
            r#type: r#type.into(),
            tag: tag.into(),
        };
        for (key, extent, tags) in [
            (
                "B1",
                100,
                vec![
                    tag("Form", "Fiction"),
                    tag("Language", "English"),
                    tag("Language", "Japanese"),
                ],
            ),
            (
                "B2",
                200,
                vec![tag("Form", "Fiction"), tag("Language", "English")],
            ),
            (
                "B3",
                300,
                vec![tag("Form", "Essays"), tag("Language", "German")],
            ),
        ] {
            let named = crate::metadata::Named {
                kindle: String::new(),
                key: key.into(),
                extent,
            };
            let patch = crate::metadata::Patch {
                tags: Some(tags),
                ..crate::metadata::Patch::default()
            };
            crate::metadata::edit(&ws, &[named], &patch, "2026-10-31T10:00:00").unwrap();
        }
        let shown = Shown::of(&ws, clock()).unwrap();
        let books = |route: &str| {
            let page = render(
                Some(&shown),
                &ws,
                &Route::parse(route),
                1072.0,
                Covers::Files,
                None,
            );
            let tags = page
                .main
                .split("<div class=\"types all\">")
                .nth(1)
                .and_then(|after| after.split("class=\"edit\"").next())
                .unwrap()
                .to_string();
            (page.main, tags)
        };
        let pill = |lit: bool, words: &str, n: usize, to: &str| {
            let on = if lit { " on" } else { "" };
            format!(
                "<span class=\"tag{on}\"><a href=\"#/books{to}\">{words}<sup>{n}</sup></a></span>"
            )
        };

        let (_, all) = books("/books");
        assert!(all.contains(&pill(
            false,
            "English",
            2,
            "?by=tag&type=Language&is=English"
        )));
        assert!(all.contains(&pill(false, "German", 1, "?by=tag&type=Language&is=German")));

        let fiction = "?by=tag&type=Form&is=Fiction";
        let (main, tags) = books(&format!("/books{fiction}"));
        assert!(main.contains("Field Notes") && !main.contains("The Quiet Harbour"));
        assert!(tags.contains(&pill(true, "Fiction", 2, "")), "{tags}");
        let both = format!("{fiction}&by=tag&type=Language&is=English");
        assert!(tags.contains(&pill(false, "English", 2, &both)), "{tags}");
        assert!(
            !tags.contains(">German<") && !tags.contains(">Essays<"),
            "{tags}"
        );
        assert!(
            !tags.contains("not set"),
            "every book shown holds a form and a language"
        );

        let (main, tags) = books(&format!("/books{both}"));
        assert!(tags.contains(&pill(true, "English", 2, fiction)), "{tags}");
        assert!(main.contains("Field Notes"));

        let tongues = "?by=tag&type=Language&is=English&by=tag&type=Language&is=Japanese";
        let (main, tags) = books(&format!("/books{tongues}"));
        assert!(main.contains("A Map of Small Rivers") && !main.contains("Field Notes"));
        let japanese_off = "?by=tag&type=Language&is=English";
        assert!(
            tags.contains(&pill(true, "Japanese", 1, japanese_off)),
            "{tags}"
        );

        // `tags=edit` sets out as fields the tags the books shown hold, every tag in use where
        // nothing narrows them.
        let fields = |route: &str| {
            let page = render(
                Some(&shown),
                &ws,
                &Route::parse(route),
                1072.0,
                Covers::Files,
                None,
            );
            page.main
                .split("<div class=\"types all editing\">")
                .nth(1)
                .and_then(|after| after.split("<a class=\"edit\"").next())
                .unwrap()
                .to_string()
        };
        let every = fields("/books?tags=edit");
        for tag in ["Fiction", "Essays", "English", "Japanese", "German"] {
            assert!(every.contains(&format!("data-tag=\"{tag}\"")), "{every}");
        }
        let narrowed = fields(&format!("/books{fiction}&tags=edit"));
        for tag in ["Fiction", "English", "Japanese"] {
            assert!(
                narrowed.contains(&format!("data-tag=\"{tag}\"")),
                "{narrowed}"
            );
        }
        assert!(
            !narrowed.contains("data-tag=\"Essays\"") && !narrowed.contains("data-tag=\"German\""),
            "{narrowed}"
        );
        assert!(narrowed.contains("value=\"Form\"") && narrowed.contains("value=\"Language\""));
        let german = fields("/books?by=tag&type=Language&is=German&tags=edit");
        assert!(
            german.contains("data-tag=\"Essays\"") && !german.contains("data-tag=\"Fiction\""),
            "{german}"
        );
    }

    #[test]
    fn a_book_no_route_names_draws_today() {
        let ws = read("screen-lost");
        let shown = Shown::of(&ws, clock()).unwrap();
        let page = render(
            Some(&shown),
            &ws,
            &Route::parse("/book/gone"),
            1072.0,
            Covers::Files,
            None,
        );
        assert_eq!(page.title, "Today");
    }

    #[test]
    fn a_paper_book_draws_its_panel_and_the_board_every_book_draws_in_pages_a_minute() {
        let ws = Workspace::create(&scratch("screen-paper")).unwrap();
        record_of(
            vec![book(100, "B1", "A Map of Small Rivers")],
            vec![sitting("2026-09-01T09:00:00", 100, 600)],
        )
        .save(&ws.kindle_dir("G000K1").join(crate::workspace::RECORD))
        .unwrap();
        let new = crate::paper::NewBook {
            title: "On Paper".into(),
            author: "Someone".into(),
            pages: 200,
            cover: None,
        };
        let key = crate::paper::add_book(&ws, "", &new).unwrap();
        let shown = Shown::of(&ws, clock()).unwrap();
        let (_, rows) = &shown.paper[0];
        let added = rows.paper_books[0].added.clone();
        let read = crate::paper::Read {
            day: "2026-10-01".into(),
            from: "21:00".into(),
            to: "22:00".into(),
            from_page: 0,
            to_page: 60,
        };
        crate::paper::log(&ws, "", &added, &read).unwrap();
        let shown = Shown::of(&ws, clock()).unwrap();
        let draw = |route: &str| {
            render(
                Some(&shown),
                &ws,
                &Route::parse(route),
                1072.0,
                Covers::Files,
                None,
            )
        };
        let page = draw(&format!("/book/{key}"));
        assert_eq!(page.title, "On Paper");
        let main = &page.main;
        assert!(main.contains("data-act=\"log-sitting\""), "{main}");
        assert!(main.contains(&format!(
            "<div class=\"paper\" data-kindle=\"G000K1\" data-added=\"{added}\">"
        )));
        assert!(
            main.contains("name=\"from_page\" value=\"60\""),
            "the bookmark"
        );
        // `data-clock` takes the times on a 24-hour clock, in the log form and the editor alike.
        assert!(!main.contains("type=\"time\""), "{main}");
        assert!(main.contains("placeholder=\"--:--\" data-clock name=\"from\" value=\"\""));
        assert_eq!(main.matches(" data-clock ").count(), 4, "{main}");
        assert!(main.contains("data-from=\"21:00\" data-to=\"22:00\""));
        assert!(
            main.contains("<span class=\"pages\">pp. 0–60</span><span class=\"length\">1h</span>"),
            "{main}"
        );
        assert!(!main.contains("data-act=\"whole\""), "{main}");
        assert!(main.contains("<dd>1.0 ppm</dd>"), "{main}");
        // `paperedit` holds the pages and the cover in the editor, `delete-paper` its first button.
        let w = Words::of(Lang::English);
        assert!(!main.contains("paperbook"), "{main}");
        let part = format!(
            "<div class=\"paperedit\" data-paper-edit data-kindle=\"G000K1\" data-added=\"{added}\">"
        );
        let editor = main
            .split_once("<div class=\"metaedit\" hidden>")
            .map(|(_, rest)| rest)
            .unwrap();
        assert!(editor.contains(&part), "{main}");
        assert!(editor.contains("name=\"pages\" value=\"200\" data-was=\"200\""));
        assert!(editor.contains("<template id=\"uncovered\"><div class=\"made\""));
        assert!(
            !main.contains("choose-paper-cover"),
            "a cover is dropped, not chosen"
        );
        assert!(editor.contains(&format!(
            "<p class=\"acts\"><button type=\"button\" data-act=\"delete-paper\">{}</button>\
             <button data-act=\"cancel-meta\">",
            w.delete_paper
        )));
        // `data-cover-drop` on the hero's cover takes a picture into the editor,
        // `remove-paper-cover` under it once there is one.
        assert!(
            main.contains(
                "<div class=\"jacket\"><div class=\"cover\" data-cover-drop><div class=\"made\""
            ),
            "{main}"
        );
        assert!(main.contains(&format!(
            "<button type=\"button\" class=\"chip\" data-act=\"remove-paper-cover\" hidden>{}</button></div>",
            w.remove_cover
        )));
        assert_eq!(main.matches("data-cover-drop").count(), 1);
        let s = Lang::English.strings();
        assert!(!main.contains(&format!("<dt>{}</dt>", s.on_the_kindle)));
        assert!(!main.contains(&format!("<dt>{}</dt>", s.words)));
        // `picture` set as the cover: the editor `data-covered`, `remove-paper-cover` shown.
        let picture = scratch("screen-paper-cover").join("cover.png");
        image::RgbaImage::from_pixel(20, 30, image::Rgba([90, 30, 30, 255]))
            .save(&picture)
            .unwrap();
        crate::paper::set_cover(&ws, "", &added, &picture).unwrap();
        let shown = Shown::of(&ws, clock()).unwrap();
        let covered = render(
            Some(&shown),
            &ws,
            &Route::parse(&format!("/book/{key}")),
            1072.0,
            Covers::Files,
            None,
        )
        .main;
        assert!(covered.contains(&part.replace(">", " data-covered>")));
        assert!(covered.contains(&format!(
            "<button type=\"button\" class=\"chip\" data-act=\"remove-paper-cover\">{}</button>",
            w.remove_cover
        )));
        // `B1`, a Kindle book: no panel, nothing of a paper book's in its editor.
        let kindle = draw("/book/B1").main;
        assert!(!kindle.contains("data-act=\"log-sitting\""));
        assert!(kindle.contains(&format!("<dt>{}</dt>", s.on_the_kindle)));
        assert!(!kindle.contains("data-paper-edit") && !kindle.contains("delete-paper"));
        assert!(
            !kindle.contains("data-cover-drop"),
            "a Kindle's cover is its own"
        );
        // `books`: the button beside the search, the one Kindle named in the form, its cover a
        // well taking a picture chosen or dropped.
        let books = draw("/books").main;
        assert!(books.contains("data-act=\"add-paper\""));
        assert!(
            !books.contains("name=\"language\""),
            "a language is a tag, set on the book's page"
        );
        assert!(books.contains(&format!(
            "<button type=\"button\" class=\"well\" data-act=\"pick-cover\" data-cover-drop>\
             <span>{}</span><img alt=\"\" hidden></button>",
            w.drop_cover
        )));
        assert!(
            books.contains("data-act=\"unpick-cover\" hidden") && books.contains("name=\"cover\"")
        );
        assert!(books.contains("<input type=\"hidden\" name=\"kindle\" value=\"G000K1\">"));
        assert!(books.contains("On Paper"), "the book on the shelf");
    }

    #[test]
    fn a_fixed_layout_book_draws_pages_a_minute_its_time_left_and_the_stretches_it_sat_over() {
        use readinglog_native::log::sitting::{Measure, Sitting, Stretch};
        let mut ws = Workspace::create(&scratch("screen-fixed")).unwrap();
        // `paged`: ten minutes on `F1`'s 400 positions as the parse states a fixed-layout book's
        // pages: paged, stating no word, covering the steps its turns took from `from` to `to`.
        let paged = |started_at: &str, turns: i64, (from, to): (i64, i64)| {
            let share = |at: i64| at as f64 / 400.0;
            Sitting {
                page_turns: turns,
                words: 0,
                measure: Measure::Paged,
                progress: Some(share(to)),
                paged_seconds: 600,
                covered: share(to) - share(from),
                stretches: vec![Stretch {
                    from: share(from),
                    to: share(to),
                }],
                ..sitting(started_at, 400, 600)
            }
        };
        let fixed = readinglog_native::record::Book {
            cde_type: "PDOC".into(),
            language: "ja".into(),
            ..book(400, "F1", "毎日のお弁当帖")
        };
        record_of(
            vec![book(100, "B1", "A Map of Small Rivers"), fixed],
            vec![
                sitting("2026-09-01T09:00:00", 100, 600),
                paged("2026-10-10T21:00:00", 24, (0, 80)),
                paged("2026-10-11T21:00:00", 30, (80, 120)),
                paged("2026-10-13T21:00:00", 36, (120, 160)),
            ],
        )
        .save(&ws.kindle_dir("G000K1").join(crate::workspace::RECORD))
        .unwrap();
        let s = Lang::English.strings();
        for (figures, from) in [("app", StatsFrom::App), ("device", StatsFrom::Kindle)] {
            ws.config.figures = figures.into();
            let shown = Shown::of(&ws, clock()).unwrap();
            assert_eq!(shown.settings.stats_from, from);
            let draw = |route: &str| {
                render(
                    Some(&shown),
                    &ws,
                    &Route::parse(route),
                    1072.0,
                    Covers::Files,
                    None,
                )
                .main
            };
            let main = draw("/book/F1");
            // 90 pages over half an hour; 1800 seconds over the 0.4 covered, times the 0.6 ahead.
            assert!(main.contains("<dd>3.0 ppm</dd>"), "{from:?}: {main}");
            assert!(
                main.contains(&format!("<dt>{}</dt><dd>45m</dd>", s.left)),
                "{from:?}: {main}"
            );
            for unit in [s.words, s.characters] {
                assert!(!main.contains(&format!("<dt>{unit}</dt>")), "{main}");
            }
            assert!(main.contains(&format!("<dt>{}</dt>", s.on_the_kindle)));
            // Where You Sat: each stretch a bar 140 px to the whole book, none a mark.
            for (day, opened, closed, tall) in [
                ("Oct 10", 0, 20, "28.0"),
                ("Oct 11", 20, 30, "14.0"),
                ("Oct 13", 30, 40, "14.0"),
            ] {
                let title = format!("<title>{day} · {opened}% – {closed}%</title>");
                let (before, _) = main
                    .split_once(&title)
                    .unwrap_or_else(|| panic!("{title}: {main}"));
                let rect = &before[before.rfind("<rect").unwrap()..];
                assert!(rect.contains(&format!("height=\"{tall}\"")), "{rect}");
            }
            let kindle = draw("/book/B1");
            assert!(
                kindle.contains(&format!("<dt>{}</dt>", s.words)),
                "{kindle}"
            );
        }
    }

    #[test]
    fn a_paper_books_sittings_stand_by_month_the_newest_five_shown_and_the_rest_behind_show_all() {
        let ws = Workspace::create(&scratch("screen-paper-ledger")).unwrap();
        record_of(
            vec![book(100, "B1", "A Kindle Book")],
            vec![sitting("2026-09-01T09:00:00", 100, 600)],
        )
        .save(&ws.kindle_dir("G000K1").join(crate::workspace::RECORD))
        .unwrap();
        let new = crate::paper::NewBook {
            title: "Long".into(),
            author: String::new(),
            pages: 400,
            cover: None,
        };
        let key = crate::paper::add_book(&ws, "", &new).unwrap();
        let added = Shown::of(&ws, clock()).unwrap().paper[0].1.paper_books[0]
            .added
            .clone();
        let sat = [
            ("2026-09-28", "08:00", "08:30", 0, 10),
            ("2026-09-30", "08:00", "08:30", 10, 20),
            ("2026-10-01", "08:00", "08:30", 20, 30),
            ("2026-10-02", "08:00", "08:30", 30, 40),
            ("2026-10-02", "21:00", "21:30", 40, 50),
            ("2026-10-03", "08:00", "08:30", 50, 60),
            ("2026-10-04", "08:00", "08:30", 60, 70),
        ];
        for (day, from, to, from_page, to_page) in sat {
            let read = crate::paper::Read {
                day: day.into(),
                from: from.into(),
                to: to.into(),
                from_page,
                to_page,
            };
            crate::paper::log(&ws, "", &added, &read).unwrap();
        }
        let shown = Shown::of(&ws, clock()).unwrap();
        let main = render(
            Some(&shown),
            &ws,
            &Route::parse(&format!("/book/{key}")),
            1072.0,
            Covers::Files,
            None,
        )
        .main;
        assert!(
            main.contains("Sittings<span class=\"count\">7</span>"),
            "{main}"
        );
        assert!(main.contains("data-chart=\"sittings "), "{main}");
        assert_eq!(main.matches("<div class=\"sitting\" ").count(), 5, "{main}");
        assert_eq!(
            main.matches("<div class=\"sitting past\" hidden ").count(),
            2
        );
        assert!(main.contains(
            "<div class=\"month\"><b>October 2026</b><span class=\"said\">5 sittings · 50 pages · 2h 30m</span></div>"
        ));
        assert!(main.contains(
            "<div class=\"month past\" hidden><b>September 2026</b><span class=\"said\">2 sittings · 20 pages · 1h</span></div>"
        ));
        // `Oct 2` stands on the day's newest sitting alone.
        assert!(
            main.contains(
                "<span class=\"day\">Oct 2</span><span class=\"time\">21:00–21:30</span>"
            )
        );
        assert!(main.contains(
            "<span class=\"day\"></span><span class=\"time\">08:00–08:30</span><span class=\"pages\">pp. 30–40</span>"
        ));
        assert!(main.contains(
            "data-act=\"whole\" data-all=\"Show all 7\" data-top=\"Show latest 5\">Show all 7</button>"
        ));
        // `delete-sitting` stands in `sitting-form` alone.
        assert_eq!(main.matches("data-act=\"delete-sitting\"").count(), 1);
        let (_, form) = main.split_once("<template id=\"sitting-form\">").unwrap();
        assert!(form.contains("data-act=\"delete-sitting\""), "{main}");
    }

    #[test]
    fn a_paper_books_meter_offers_the_mark_and_restart_its_reading_stands_for() {
        let ws = Workspace::create(&scratch("screen-paper-marks")).unwrap();
        record_of(
            vec![book(100, "B1", "A Kindle Book")],
            vec![sitting("2026-09-01T09:00:00", 100, 600)],
        )
        .save(&ws.kindle_dir("G000K1").join(crate::workspace::RECORD))
        .unwrap();
        let new = crate::paper::NewBook {
            title: "Notes at the Back".into(),
            author: String::new(),
            pages: 400,
            cover: None,
        };
        let key = crate::paper::add_book(&ws, "", &new).unwrap();
        let added = Shown::of(&ws, clock()).unwrap().paper[0].1.paper_books[0]
            .added
            .clone();
        let page = |route: &str| {
            let shown = Shown::of(&ws, clock()).unwrap();
            render(
                Some(&shown),
                &ws,
                &Route::parse(route),
                1072.0,
                Covers::Files,
                None,
            )
            .main
        };
        let paper = format!("/book/{key}");
        let marks = |main: &str| -> String {
            let (_, rest) = main.split_once("<span class=\"marks\">").unwrap();
            rest.split_once("</span>").unwrap().0.to_string()
        };
        let log = |day: &str, from: &str, to: &str, pages: (i64, i64)| {
            let read = crate::paper::Read {
                day: day.into(),
                from: from.into(),
                to: to.into(),
                from_page: pages.0,
                to_page: pages.1,
            };
            crate::paper::log(&ws, "", &added, &read).unwrap();
        };
        // `marks`: empty beside the meter of a book holding no sitting.
        let main = page(&paper);
        assert!(main.contains(&format!(
            "<div class=\"standing\" data-kindle=\"G000K1\" data-added=\"{added}\"><div class=\"meter\">"
        )));
        assert_eq!(marks(&main), "");
        log("2026-09-02", "21:10", "22:40", (0, 352));
        let main = page(&paper);
        assert_eq!(
            marks(&main),
            "<button type=\"button\" class=\"chip\" data-act=\"mark-paper\" data-finished>Mark Finished</button>"
        );
        assert!(main.contains("<b>88%</b>"), "{main}");
        assert!(!main.contains("class=\"ended\""));
        crate::paper::mark(&ws, "", &added, true).unwrap();
        let main = page(&paper);
        assert!(main.contains("width: 100%") && main.contains("<b>Finished</b>"));
        assert_eq!(
            marks(&main),
            "<button type=\"button\" class=\"chip\" data-act=\"mark-paper\">Mark Unfinished</button>\
             <button type=\"button\" class=\"chip\" data-act=\"restart-paper\">Restart</button>"
        );
        assert!(
            main.contains("<span class=\"pages\"><b class=\"ended\">Finished</b>pp. 0–352</span>")
        );
        crate::paper::restart(&ws, "", &added).unwrap();
        let main = page(&paper);
        assert!(main.contains("<b>0%</b>"), "{main}");
        assert_eq!(marks(&main), "", "a reading of no sitting offers nothing");
        assert!(
            main.contains("name=\"from_page\" value=\"0\""),
            "the log form opens on page 0"
        );
        assert_eq!(
            main.matches("class=\"ended\"").count(),
            1,
            "the reading set aside"
        );
        // `(0, 400)`: a second reading to the end, Restart alone and each reading's close named.
        log("2026-09-05", "20:00", "23:00", (0, 400));
        let main = page(&paper);
        assert_eq!(
            marks(&main),
            "<button type=\"button\" class=\"chip\" data-act=\"restart-paper\">Restart</button>"
        );
        assert_eq!(main.matches("class=\"ended\"").count(), 2);
        assert!(
            main.contains("READ THROUGH<span class=\"said\">2</span>"),
            "{main}"
        );
        // `kindle`: a Kindle book's page, its meter beside Read on Paper… alone.
        let kindle = page("/book/B1");
        assert_eq!(
            marks(&kindle),
            "<button type=\"button\" class=\"chip\" data-act=\"read-on-paper\">Read on Paper…</button>"
        );
    }

    #[test]
    fn a_kindle_book_read_on_paper_too_draws_the_paper_part_and_its_editor_separates_it() {
        let ws = Workspace::create(&scratch("screen-paper-copy")).unwrap();
        record_of(
            vec![book(100, "B1", "A Kindle Book")],
            vec![sitting("2026-09-01T09:00:00", 100, 600)],
        )
        .save(&ws.kindle_dir("G000K1").join(crate::workspace::RECORD))
        .unwrap();
        for (title, pages) in [("Another", 90), ("A Kindle Book", 120)] {
            let new = crate::paper::NewBook {
                title: title.into(),
                author: String::new(),
                pages,
                cover: None,
            };
            crate::paper::add_book(&ws, "", &new).unwrap();
        }
        let shown = || Shown::of(&ws, clock()).unwrap();
        let page = |route: &str| {
            render(
                Some(&shown()),
                &ws,
                &Route::parse(route),
                1072.0,
                Covers::Files,
                None,
            )
            .main
        };
        let added = |title: &str| {
            shown().paper[0]
                .1
                .paper_books
                .iter()
                .find(|b| b.title == title)
                .unwrap()
                .added
                .clone()
        };
        let (same, another) = (added("A Kindle Book"), added("Another"));

        // `papercopy`: the card Read on Paper… opens, the paper book titled as this one first.
        let main = page("/book/B1");
        let card = main.split_once("data-paper-copy").unwrap().1;
        assert!(card.starts_with(" data-kindle=\"G000K1\" data-key=\"B1\" hidden>"));
        let (first, second) = (
            card.find(&format!("data-join=\"{same}\"")).unwrap(),
            card.find(&format!("data-join=\"{another}\"")).unwrap(),
        );
        assert!(first < second, "{card}");
        assert_eq!(shown().stats.books.len(), 3);

        crate::paper::join(&ws, "", &same, "B1").unwrap();
        let read = crate::paper::Read {
            day: "2026-10-01".into(),
            from: "21:00".into(),
            to: "22:00".into(),
            from_page: 0,
            to_page: 30,
        };
        crate::paper::log(&ws, "", &same, &read).unwrap();
        let typed = crate::paper::Passage {
            page: "12".into(),
            words: "Words read on paper.".into(),
        };
        let made = crate::paper::highlight(&ws, "", &same, &typed).unwrap();
        assert_eq!(shown().stats.books.len(), 2, "one book read on both");
        let main = page("/book/B1");
        assert!(!main.contains("data-act=\"read-on-paper\""), "{main}");
        assert!(main.contains(&format!(
            "<div class=\"paper\" data-kindle=\"G000K1\" data-added=\"{same}\">"
        )));
        assert!(main.contains("<h2><span>Sittings on Paper<span class=\"count\">1</span>"));
        assert!(
            main.contains("<b>25%</b>"),
            "where the newest sitting, on paper, left it"
        );
        assert!(main.contains(&format!("data-made=\"{made}\" data-page=\"12\">")));
        assert!(main.contains("data-act=\"add-highlight\""));
        // `paper::editing` and `paper::deleting`: the pages, and Separate in Delete's place.
        assert!(main.contains(&format!(
            "<div class=\"paperedit\" data-paper-edit data-kindle=\"G000K1\" data-added=\"{same}\">"
        )));
        assert!(main.contains("data-act=\"separate-paper\">Separate the Paper Book…</button>"));
        assert!(!main.contains("data-act=\"delete-paper\""));
        assert!(!main.contains("remove-paper-cover") && !main.contains("id=\"uncovered\""));
        // `marks`: Mark Finished for the reading the two share.
        assert!(main.contains("data-act=\"mark-paper\" data-finished"));

        crate::paper::separate(&ws, "", &same).unwrap();
        let main = page("/book/B1");
        assert!(main.contains("data-act=\"read-on-paper\"") && !main.contains("class=\"paper\""));
        assert_eq!(shown().stats.books.len(), 3);
    }

    #[test]
    fn a_paper_books_journal_adds_a_highlight_and_a_typed_passage_states_its_page() {
        let ws = Workspace::create(&scratch("screen-paper-passages")).unwrap();
        record_of(
            vec![book(100, "B1", "A Kindle Book")],
            vec![sitting("2026-09-01T09:00:00", 100, 600)],
        )
        .save(&ws.kindle_dir("G000K1").join(crate::workspace::RECORD))
        .unwrap();
        let new = crate::paper::NewBook {
            title: "Notes at the Back".into(),
            author: String::new(),
            pages: 400,
            cover: None,
        };
        let key = crate::paper::add_book(&ws, "", &new).unwrap();
        let added = Shown::of(&ws, clock()).unwrap().paper[0].1.paper_books[0]
            .added
            .clone();
        let page = |route: &str| {
            let shown = Shown::of(&ws, clock()).unwrap();
            render(
                Some(&shown),
                &ws,
                &Route::parse(route),
                1072.0,
                Covers::Files,
                None,
            )
            .main
        };
        let paper = format!("/book/{key}");
        let chip = format!(
            "<span class=\"said\"><button type=\"button\" class=\"chip\" data-act=\"add-highlight\" \
             data-kindle=\"G000K1\" data-added=\"{added}\">Add highlight</button></span>"
        );
        let main = page(&paper);
        assert!(main.contains(&chip), "an empty Journal offers it alone");
        assert!(
            main.contains("<template id=\"passage-editor\"><div class=\"editor\" data-passage>")
        );
        let typed = crate::paper::Passage {
            page: "xii".into(),
            words: "Every map is a list of what its maker feared.".into(),
        };
        let made = crate::paper::highlight(&ws, "", &added, &typed).unwrap();
        let main = page(&paper);
        assert!(
            main.contains("data-act=\"add-highlight\"") && main.contains("data-search=\"book\""),
            "beside the search once the Journal holds a row"
        );
        let row = format!(
            "data-location=\"-1\" data-start=\"-1\" data-made=\"{made}\" data-page=\"xii\">"
        );
        assert!(main.contains(&row), "{main}");
        assert!(main.contains("data-act=\"edit\" data-part=\"paper\""));
        assert!(main.contains("<span>page xii</span>"));
        // `journal`: the Journal of every book draws the same row.
        let journal = page("/journal");
        assert!(journal.contains(&row) && journal.contains("<span>page xii</span>"));
        let kindle = page("/book/B1");
        assert!(!kindle.contains("add-highlight"));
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
    fn a_wide_book_page_sets_its_journal_beside_the_kindles_part_and_a_narrow_one_under_it() {
        let ws = read("screen-beside");
        let shown = Shown::of(&ws, clock()).unwrap();
        let at = |width: f32| {
            render(
                Some(&shown),
                &ws,
                &Route::parse("/book/B2"),
                width,
                Covers::Files,
                None,
            )
            .main
        };
        // `1072.0` stacks the two parts, the bar jumping between them.
        let narrow = at(1072.0);
        assert!(narrow.contains("<div class=\"parts\"><div class=\"part\" id=\"kindles\">"));
        assert!(narrow.contains("data-act=\"jump\" data-to=\"journal\""));
        // `1400.0` leaves the Kindle's charts 600 px beside the journal's column.
        let wide = at(1400.0);
        assert!(
            wide.contains(
                "<div class=\"parts beside\" style=\"--journal: 640px; --beside: 40px\">"
            ),
            "{wide}"
        );
        assert!(!wide.contains("data-act=\"jump\""));
        assert!(
            wide.contains("x=\"281.0\" y=\"0.0\" width=\"38.0\""),
            "{wide}"
        );
    }

    #[test]
    fn a_book_read_on_one_day_draws_one_bar_a_row_wide_stating_its_time() {
        let ws = read("screen-one-day");
        let shown = Shown::of(&ws, clock()).unwrap();
        let page = render(
            Some(&shown),
            &ws,
            &Route::parse("/book/B2"),
            1072.0,
            Covers::Files,
            None,
        );
        // `1072.0` leaves a 952 px chart, and `x` 457 sets the one 38 px bar in its middle.
        assert!(
            page.main
                .contains("x=\"457.0\" y=\"0.0\" width=\"38.0\" height=\"150.0\""),
            "{}",
            page.main
        );
        assert!(
            page.main
                .contains("<text x=\"476.0\" y=\"12.9\" font-size=\"11.0\""),
            "its time, inside the bar's head"
        );
        assert!(page.main.contains(">20m</text>"));
        assert!(page.main.contains("<h1 lang=\"ja\">川辺の記録</h1>"));
        assert_eq!(page.lang, "en");
    }

    #[test]
    fn the_months_by_language_stand_inside_their_card_up_to_the_clocks_month() {
        let ws = read("screen-language-months");
        for (key, extent, language) in [("B1", 100, "English"), ("B2", 200, "Japanese")] {
            let named = crate::metadata::Named {
                kindle: String::new(),
                key: key.into(),
                extent,
            };
            let patch = crate::metadata::Patch {
                add: vec![crate::metadata::Tag {
                    r#type: "Language".into(),
                    tag: language.into(),
                }],
                ..crate::metadata::Patch::default()
            };
            crate::metadata::edit(&ws, &[named], &patch, "2026-10-31T10:00:00").unwrap();
        }
        let shown = Shown::of(&ws, clock()).unwrap();
        // `1032.0` is the page of the window's default width, the Authors and Language cards
        // side by side, and `652.0` that of its narrowest, each card a row of its own.
        for (page, chart, paired) in [(1032.0, 424.0, true), (652.0, 532.0, false)] {
            let main = render(
                Some(&shown),
                &ws,
                &Route::parse("/year/2026-10-15"),
                page,
                Covers::Files,
                None,
            )
            .main;
            let months = main
                .split("<div class=\"months\">")
                .nth(1)
                .and_then(|after| after.split("</svg>").next())
                .unwrap();
            assert!(
                months.contains(&format!(" width=\"{chart}\" ")),
                "{page}: {months}"
            );
            let number = |said: &str, key: &str| -> f32 {
                let at = said.split(key).nth(1).unwrap();
                at[..at.find('"').unwrap()].parse().unwrap()
            };
            for rect in months.split("<rect ").skip(1) {
                let end = number(rect, "x=\"") + number(rect, "width=\"");
                assert!(end <= chart, "{page}: a part ends at {end}");
            }
            assert_eq!(months.matches(">30m</text>").count(), 2, "{months}");
            assert!(months.contains(">Oct</text>"), "{months}");
            assert!(
                !months.contains(">Nov</text>") && !months.contains(">Dec</text>"),
                "{months}"
            );
            let row = main
                .split("<section class=\"split\">")
                .find(|section| section.contains("data-chart=\"authors\""))
                .unwrap();
            assert_eq!(row.contains("<div class=\"months\">"), paired, "{page}");
        }
    }

    #[test]
    fn a_stretch_draws_a_rectangle_and_a_moment_a_line() {
        let look = Look::light(&Palette::GREY);
        let s = Lang::English.strings();
        // `stretches` holds 30 s at 01:00 and an hour from 02:00, drawn across 960 px.
        let stretches = [(3600, 3630), (7200, 10_800)];
        let day = chart::timeline(&stretches, &look, 960.0, s);
        let book = chart::spans(&stretches, &look, [0x40, 0x60, 0x80], 960.0);
        for drawn in [&day, &book] {
            assert!(!drawn.contains("rx="), "{drawn}");
        }
        assert!(
            day.contains("<rect x=\"40.0\" y=\"3\" width=\"2.0\""),
            "{day}"
        );
        assert!(day.contains("<rect x=\"80.0\" y=\"3\" width=\"40.0\""));
        assert!(
            book.contains("<rect x=\"40.0\" y=\"0\" width=\"2.0\""),
            "{book}"
        );
        assert!(book.contains("<rect x=\"80.0\" y=\"0\" width=\"40.0\""));
    }

    #[test]
    fn a_highlight_stands_behind_a_rule_in_its_colour_with_what_a_search_found_washed() {
        let ws = read("screen-highlight");
        let shown = Shown::of(&ws, clock()).unwrap();
        let page = render(
            Some(&shown),
            &ws,
            &Route::parse("/journal?q=WORDS"),
            1072.0,
            Covers::Files,
            None,
        );
        // `read` holds a highlight stating no `colour`, drawn `#f3ce2b`.
        assert!(
            page.main.contains(
                "<blockquote style=\"border-color: #f3ce2b\" lang=\"en\">Some <mark>words</mark>\
                 <button class=\"edit\" data-act=\"edit\" data-part=\"passage\">Edit</button></blockquote>"
            ),
            "{}",
            page.main
        );
        assert!(page.main.contains(
            "<span class=\"when\"><button class=\"edit\" data-act=\"add-note\">Add note</button>Sep 1, 2026</span></p>"
        ));
    }

    #[test]
    fn a_book_stands_as_one_tile_wherever_books_stand_as_covers() {
        let ws = read("screen-tiles");
        let shown = Shown::of(&ws, clock()).unwrap();
        let draw = |route: &str| {
            render(
                Some(&shown),
                &ws,
                &Route::parse(route),
                1072.0,
                Covers::Files,
                None,
            )
            .main
        };
        // `opening`: a tile's tag, the same on every page, its selection data and all.
        let opening = |main: &str| {
            let at = main.find("<a class=\"tile\" href=\"#/book/B1\"")?;
            main[at..]
                .split_once("<div class=\"cover\">")
                .map(|(tag, _)| tag.to_string())
        };
        let opens = opening(&draw("/books")).unwrap();
        assert!(opens.contains(" data-book="), "{opens}");
        let named = "<p class=\"title\" lang=\"en\">A Map of Small Rivers</p>\
                     <p class=\"author\" lang=\"en\">Someone</p>";
        // `/books` and `/journal` state the whole record, `/week/` and `/day/` their own days.
        for (route, stands) in [
            ("/books", "40m · 40%"),
            ("/journal", "40m · 40%"),
            ("/week/2026-09-01", "10m"),
            ("/day/2026-09-01", "10m"),
        ] {
            let main = draw(route);
            assert_eq!(opening(&main).as_deref(), Some(opens.as_str()), "{route}");
            assert!(main.contains(named), "{route}");
            assert!(
                main.contains(&format!(
                    "<p class=\"meta\">{stands}</p><p class=\"meta\">1 highlight</p></a>"
                )),
                "{route}: {main}"
            );
        }
        let journal = draw("/journal");
        assert!(journal.contains("<section class=\"run\"><aside><a class=\"tile\""));
        assert!(journal.contains("<p class=\"meta\">Last read Oct 1, 2026</p></aside>"));
    }

    #[test]
    fn text_is_tagged_with_the_convention_its_book_and_characters_name() {
        assert_eq!(language_of("", "川辺の記録"), "ja", "kana");
        assert_eq!(language_of("", "盛世"), "zh-Hans", "bare Han");
        assert_eq!(language_of("zh-TW", "盛世"), "zh-Hant");
        assert_eq!(language_of("ja", "盛世"), "ja", "the tag before the text");
        assert_eq!(language_of("en", "The Iliad"), "en");
        assert_eq!(lang("", "The Iliad"), "", "nothing names a language");
    }

    #[test]
    fn a_record_with_no_sitting_opens_on_the_welcome() {
        let ws = Workspace::open(&scratch("screen-empty")).unwrap();
        assert!(Shown::of(&ws, clock()).is_none());
        let page = render(
            None,
            &ws,
            &Route::Today,
            1072.0,
            Covers::Window,
            Some("G0001234"),
        );
        let w = Words::of(Lang::English);
        assert!(page.main.contains(w.drop_hint), "{}", page.main);
        assert!(
            page.main.contains("data-serial=\"G0001234\""),
            "the Kindle plugged in"
        );
        assert!(!page.side.contains("class=\"nav\""), "no screen to go to");
        assert!(
            !page.side.contains("data-act"),
            "the welcome holds the Kindle and the picker"
        );
    }

    #[test]
    fn a_book_whose_cover_is_held_here_stands_where_books_without_one_are_hidden() {
        let mut ws = read("screen-uncovered");
        // `record` names each cover by the Kindle's own path; `B1` alone has a
        // copy on this computer.
        let mut record = Record::load(&ws.record_dir());
        for book in &mut record.books {
            book.cover = format!("/mnt/us/extensions/readinglog/covers/{}.jpg", book.cde_key);
        }
        record.save(&ws.record_dir()).unwrap();
        let cover = ws.record_dir().join("covers").join("B1.jpg");
        std::fs::create_dir_all(cover.parent().unwrap()).unwrap();
        std::fs::write(&cover, b"\xff\xd8\xff\xe0 a cover").unwrap();
        ws.config.show_uncovered = "no".into();
        let shown = Shown::of(&ws, clock()).unwrap();
        let draw = |route: &str| {
            render(
                Some(&shown),
                &ws,
                &Route::parse(route),
                1072.0,
                Covers::Files,
                None,
            )
            .main
        };
        for route in ["/books", "/week/2026-09-01"] {
            let main = draw(route);
            assert!(main.contains("A Map of Small Rivers"), "{route}: {main}");
            assert!(main.contains("src=\"file://"), "{route}: its cover drawn");
        }
        assert!(!draw("/books").contains("川辺の記録"), "no cover anywhere");
    }

    #[test]
    fn a_backup_states_what_it_holds_against_its_own_kindle_and_carries_its_delete() {
        use readinglog_native::update::archive::{self, Source};
        let ws = read("screen-backups");
        let text = Record::load(&ws.record_dir()).text();
        // `about` states `written` and `serial` alone.
        let about = "written\t261015:200600\nserial\tG003H2-0001\n";
        let zip = scratch("screen-backups-zip").join("readinglog-261015-200600-kindle.zip");
        archive::write(
            &zip,
            &[
                ("sessions.tsv".to_string(), Source::Bytes(text.as_bytes())),
                ("about.tsv".to_string(), Source::Bytes(about.as_bytes())),
            ],
        )
        .unwrap();
        crate::import::backup(&ws, &zip).unwrap();
        let shown = Shown::of(&ws, clock()).unwrap();
        let page = render(
            Some(&shown),
            &ws,
            &Route::Settings,
            1072.0,
            Covers::Files,
            None,
        )
        .main;
        assert!(
            page.contains("3 sittings · 2026-09-01 to 2026-10-01 · all of it in the record"),
            "{page}"
        );
        let kept = ws
            .kindle_dir("G003H2-0001")
            .join("backups")
            .join("readinglog-261015-200600-kindle.zip");
        let delete = format!(
            "data-act=\"delete\" data-path=\"{}\"",
            esc(&kept.to_string_lossy())
        );
        assert!(page.contains(&delete), "{page}");
        assert!(page.contains("data-act=\"delete-all\""));
        assert!(page.contains("data-act=\"reset\""));
    }

    #[test]
    fn a_corrected_note_is_drawn_once_across_imports_of_its_kindles_own_words() {
        use readinglog_native::clippings::Kind;
        use readinglog_native::highlights::Highlight;
        use readinglog_native::update::archive::{self, Source};
        let ws = Workspace::create(&scratch("screen-corrected")).unwrap();
        let title = "A Map of Small Rivers";
        let passage = Highlight {
            start: 10,
            end: 40,
            body: "a passage about rivers".into(),
            ..highlight(100, title, "2026-09-01T09:05:00")
        };
        let note = |words: &str| Highlight {
            kind: Kind::Note,
            start: 38,
            end: 40,
            body: words.into(),
            ..highlight(100, title, "2026-09-01T09:05:10")
        };
        // `import`: one backup of the Kindle `G003H2-0001`, written at `stamp`.
        let import = |stamp: &str, highlights: Vec<Highlight>| {
            let mut record = record_of(
                vec![book(100, "B1", title)],
                vec![sitting("2026-09-01T09:00:00", 100, 600)],
            );
            record.highlights = highlights;
            let text = record.text();
            let about = format!("written\t{stamp}\nserial\tG003H2-0001\n");
            let zip = scratch("screen-corrected-zip").join(format!("readinglog-{stamp}.zip"));
            archive::write(
                &zip,
                &[
                    ("sessions.tsv".to_string(), Source::Bytes(text.as_bytes())),
                    ("about.tsv".to_string(), Source::Bytes(about.as_bytes())),
                ],
            )
            .unwrap();
            crate::import::backup(&ws, &zip).unwrap();
        };
        let page = || {
            let shown = Shown::of(&ws, clock()).unwrap();
            render(
                Some(&shown),
                &ws,
                &Route::parse("/book/B1"),
                1072.0,
                Covers::Files,
                None,
            )
            .main
        };
        let (typo, fixed) = ("letting everyone done?", "letting everyone down?");
        import("261015-200600", vec![passage.clone(), note(typo)]);
        crate::edits::correct_words(
            &ws,
            "G003H2-0001",
            &[(HighlightId::of(&note(typo)), Some(fixed.into()))],
        )
        .unwrap();
        let drawn = page();
        assert_eq!(drawn.matches(fixed).count(), 1, "{drawn}");
        assert!(!drawn.contains(typo));
        assert_eq!(drawn.matches("<div class=\"highlight\"").count(), 1);
        assert!(drawn.contains("data-kindle=\"G003H2-0001\""));
        // `data-edited` on the note's holder alone, the passage standing as the Kindle set it.
        assert!(drawn.contains("<div class=\"knote\" data-at=\"2026-09-01T09:05:10\""));
        assert!(
            drawn.contains("data-start=\"-1\" data-edited><p class=\"note\">"),
            "{drawn}"
        );
        assert!(drawn.contains("data-start=\"-1\"><blockquote"), "{drawn}");

        // `import` again: the record states the words the correction stands
        // over, beside `since`, a highlight made after it.
        let since = Highlight {
            start: 900,
            end: 960,
            body: "a highlight made since".into(),
            ..highlight(100, title, "2026-09-03T21:00:00")
        };
        import(
            "261016-200600",
            vec![passage.clone(), note(typo), since.clone()],
        );
        let drawn = page();
        assert_eq!(drawn.matches(fixed).count(), 1, "{drawn}");
        assert!(!drawn.contains(typo));
        assert_eq!(drawn.matches("<div class=\"highlight\"").count(), 2);

        // `import` with the note reworded on the Kindle: its words stand over the correction.
        import("261017-200600", vec![passage, note("down, at last"), since]);
        let drawn = page();
        assert!(drawn.contains("down, at last"), "{drawn}");
        assert!(!drawn.contains(fixed));
        assert!(!drawn.contains(" data-edited"));
    }

    #[test]
    fn a_cover_is_named_for_the_window_or_for_the_disk() {
        let ws = read("screen-covers");
        let cover = ws.record_dir().join("covers").join("B1.jpg");
        std::fs::create_dir_all(cover.parent().unwrap()).unwrap();
        std::fs::write(&cover, b"\xff\xd8\xff\xe0 a cover").unwrap();
        let shown = Shown::of(&ws, clock()).unwrap();
        let route = Route::parse("/book/B1");
        let window = render(Some(&shown), &ws, &route, 1072.0, Covers::Window, None);
        let path = esc(&cover.to_string_lossy());
        assert!(
            window.main.contains(&format!("data-cover=\"{path}\"")),
            "{}",
            window.main
        );
        let files = render(Some(&shown), &ws, &route, 1072.0, Covers::Files, None);
        assert!(files.main.contains(&format!("src=\"file://{path}\"")));
    }

    #[test]
    fn a_kindle_plugged_in_is_carded_by_its_model_with_try_again_hidden() {
        let ws = read("screen-card");
        let shown = Shown::of(&ws, clock()).unwrap();
        let serial = Some("G003H2-7890");
        let page = render(
            Some(&shown),
            &ws,
            &Route::Today,
            1072.0,
            Covers::Window,
            serial,
        );
        let w = Words::of(Lang::English);
        assert!(
            page.side
                .contains("<b>Kindle Colorsoft</b><p class=\"state\"></p>"),
            "{}",
            page.side
        );
        let again = format!(
            "data-serial=\"G003H2-7890\" hidden>{}</button>",
            w.try_again
        );
        assert!(page.side.contains(&again), "{}", page.side);
    }

    /// [`read`] with the Kindle's own note on its one passage.
    fn noted(name: &str) -> Workspace {
        let ws = read(name);
        let mut record = Record::load(&ws.record_dir());
        let mut note = highlight(100, "A Map of Small Rivers", "2026-09-01T09:06:00");
        note.kind = readinglog_native::clippings::Kind::Note;
        note.body = "The Kindle's own".into();
        record.highlights.push(note);
        record.save(&ws.record_dir()).unwrap();
        ws
    }

    #[test]
    fn a_german_day_strip_names_every_day_between_its_cuts() {
        let mut ws = Workspace::create(&scratch("screen-german-days")).unwrap();
        ws.config.language = "de".into();
        let days = [
            "06-03", "06-27", "07-09", "07-30", "08-02", "08-04", "08-07", "08-11", "08-15",
            "08-21",
        ];
        let sittings = days
            .iter()
            .map(|day| sitting(&format!("2026-{day}T09:00:00"), 100, 1800))
            .collect();
        record_of(vec![book(100, "B1", "A Map of Small Rivers")], sittings)
            .save(&ws.record_dir())
            .unwrap();
        let shown = Shown::of(&ws, clock()).unwrap();
        let route = Route::parse("/book/B1");
        let (window, sidebar) = (1240.0, 208.0);
        let page = render(
            Some(&shown),
            &ws,
            &route,
            window - sidebar,
            Covers::Files,
            None,
        )
        .main;
        let named = [
            "3. Jun", "27. Jun", "9. Jul", "30. Jul", "2. Aug", "4. Aug", "7. Aug", "11. Aug",
            "15. Aug", "21. Aug",
        ];
        for name in named {
            assert!(page.contains(&format!(">{name}</text>")), "{name}");
        }
    }

    fn drawn(ws: &Workspace, route: &str) -> String {
        let shown = Shown::of(ws, clock()).unwrap();
        render(
            Some(&shown),
            ws,
            &Route::parse(route),
            1072.0,
            Covers::Files,
            None,
        )
        .main
    }

    #[test]
    fn a_note_written_here_stands_under_its_passage_or_alone_with_its_day() {
        use readinglog_native::written::{Note, Passage};
        let ws = noted("screen-notes");
        let passage = highlight(100, "A Map of Small Rivers", "2026-09-01T09:05:00");
        let note = |written: &str, text: &str, on: bool| Note {
            written: written.into(),
            key: "B1".into(),
            extent: 100,
            text: text.into(),
            on: on.then(|| Passage {
                id: HighlightId::of(&passage),
                from: 0,
                to: 0,
                words: "Some words".into(),
            }),
            ..Note::default()
        };
        // `page`, with no note written here: the Kindle's note states no day, its
        // Edit ending its words, as the passage's Edit ends the passage's.
        let page = drawn(&ws, "/book/B1");
        assert!(
            page.contains(
                "<p class=\"note\">The Kindle's own<button class=\"edit\" data-act=\"edit\" \
                 data-part=\"note\">Edit</button></p></div><p class=\"where\">"
            ),
            "{page}"
        );
        assert!(page.contains(
            "<button class=\"edit\" data-act=\"edit\" data-part=\"passage\">Edit</button></blockquote>"
        ));
        let mut record = Record::load(&ws.record_dir());
        record.add_note(note("2026-10-01T10:00:00", "On the passage", true));
        record.add_note(note("2026-10-02T08:00:00", "On the book alone", false));
        record.save(&ws.record_dir()).unwrap();
        let page = drawn(&ws, "/book/B1");
        assert!(
            page.contains(
                "The Kindle's own</p><p class=\"stamp\">Sep 1, 2026<button class=\"edit\" \
                 data-act=\"edit\" data-part=\"note\">Edit</button></p></div>\
                 <div class=\"dnote\" data-written=\"2026-10-01T10:00:00\">"
            ),
            "{page}"
        );
        assert!(
            page.contains("<p>On the passage</p>\n</div><p class=\"stamp\">Oct 1, 2026<button")
        );
        assert!(page.contains(
            "<div class=\"highlight alone\" data-kindle=\"\" data-written=\"2026-10-02T08:00:00\">"
        ));
        assert!(!page.contains("class=\"edited\""), "no row is marked");
        // `day`, 2026-10-01, lists a passage made before it, a note on it written that day.
        let day = drawn(&ws, "/day/2026-10-01");
        assert!(day.contains("On the passage"), "{day}");
        assert!(day.contains("<span>Journal<span class=\"count\">1</span></span>"));
    }

    #[test]
    fn a_note_written_here_is_drawn_as_its_markdown_and_names_no_place() {
        use readinglog_native::written::Note;
        let ws = noted("screen-markdown");
        let mut record = Record::load(&ws.record_dir());
        record.add_note(Note {
            written: "2026-10-16T20:00:00".into(),
            key: "B1".into(),
            extent: 100,
            text: "# I don’t like this book\n\nvery incoherent, a bundle of *scripts*.\n\n\
                   > Some words\\\n> — Location 120\n\n<b>bold</b>"
                .into(),
            ..Note::default()
        });
        record.save(&ws.record_dir()).unwrap();
        let page = drawn(&ws, "/book/B1");
        assert!(
            page.contains(
                "<h1>I don’t like this book</h1>\n<p>very incoherent, a bundle of <em>scripts</em>.</p>"
            ),
            "{page}"
        );
        assert!(page.contains("data-text=\"# I don’t like this book\n\nvery incoherent"));
        assert!(page.contains("<span class=\"place\">— Location 120</span>"));
        assert!(
            page.contains("&lt;b&gt;bold&lt;/b&gt;"),
            "HTML in a note is its text"
        );
        assert!(
            page.contains("<p class=\"where\"><span></span>"),
            "no place on the book alone"
        );
        assert!(
            !page.contains("id=\"posts\"") && !page.contains("#/post"),
            "{page}"
        );
        // `q` washes the words and leaves every tag as it stands.
        let found = drawn(&ws, "/book/B1?q=incoherent");
        assert!(found.contains("very <mark>incoherent</mark>, a"), "{found}");
        let p = drawn(&ws, "/book/B1?q=p");
        assert!(p.contains("<p>") && !p.contains("<<mark>"), "{p}");
    }
}
