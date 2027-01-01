//! [`State`]: the day, the span and the open book the screens draw at; each screen's `draw`
//! takes the box left above the tab strip, draws into it and records a [`Hit`] box for anything
//! touchable.

pub mod alltime;
pub mod backups;
pub mod band;
pub mod book;
pub mod book_graphs;
pub mod books;
pub mod breakdown;
pub mod config;
pub mod daybooks;
pub mod home;
pub mod journal;
pub mod pager;
pub mod rhythm;
pub mod search;

use crate::date;
use crate::eink::fb::Framebuffer;
use crate::lang::{DateOrder, Lang, Strings};
use crate::metadata::By;
use crate::settings::{Scope, WeekStart};
use crate::stats::Stats;
use crate::ui::chrome::Tab;
use crate::ui::cover::Covers;
use crate::ui::paint::Rect;
use crate::ui::text::TextRenderer;
use crate::ui::theme::Theme;

/// `Hit`: Something a touch lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Tab(Tab),
    /// `Day`: a day of the Rhythm grid, as a day count.
    Day(i64),
    /// `Book`: a book, by its index in [`Stats::books`].
    Book(usize),
    /// `BookTab`: one of the open book's own three tabs.
    BookTab(BookTab),
    /// `JournalPage`: where the open book's journal opens, as an index into it.
    JournalPage(usize),
    /// `Entry`: open the journal row at this place on a page of its own.
    Entry(usize),
    /// `EntryClose` takes that page down, back onto the journal's page under it.
    EntryClose,
    /// `Highlight`: a passage the search found: its book, and its place in that book's journal.
    Highlight(usize, usize),
    /// `Open` opens a book through `open::uri`, by its index in [`Stats::books`], leaving the app.
    Open(usize),
    /// `Finished`: ask to set `Book::finished`, by book and value; [`Hit::Answer`] answers it.
    Finished(usize, bool),
    /// `Restart` asks to read a book again, by its index; [`Hit::Answer`] answers it.
    Restart(usize),
    /// `Answer` carries out the question [`State::asked`] holds; a restart leaves the app.
    Answer,
    /// `Dismiss` takes the question down, leaving the book as it stands.
    Dismiss,
    /// `Exit` leaves the app, the only way out of it.
    Exit,
    /// `Language`: a chip on the config page.
    Language(Lang),
    WeekStart(WeekStart),
    TextSize(crate::settings::TextSize),
    /// `ShowUnidentified`: whether a total counts reading on unidentified books.
    ShowUnidentified(bool),
    /// `ShowUncovered`: whether a book no cover can be drawn for is listed at all.
    ShowUncovered(bool),
    /// `ColorScheme`: the colours the charts are drawn in.
    ColorScheme(crate::settings::ColorScheme),
    /// `StatsFrom`: where a book's own stats come from.
    StatsFrom(crate::settings::StatsFrom),
    /// `SittingFloor`: the shortest sitting a total counts as reading.
    SittingFloor(crate::settings::SittingFloor),
    /// `Update` goes looking for a newer release.
    Update,
    Prev,
    Next,
    /// `Span`: one span of the Rhythm screen.
    Span(Span),
    /// `Now`: the span of the width showing that holds today.
    Now,
    /// `OpenDay`: the day picked off the grid, opened as its own page.
    OpenDay,
    /// `ListPage`: where a book list opens, as an index the drawing screen holds inside the list.
    ListPage(usize),
    /// `Shelved`: the books tab, narrowed to one shelf and one span of days.
    Shelved(Shelf, Option<Window>),
    /// `BooksPage`: where the Books list opens, as an index into it.
    BooksPage(usize),
    /// `ConfigPage`: which page of the config screen is showing, counted from zero.
    ConfigPage(usize),
    /// `Sorted`: the order the Books screen lists in.
    Sorted(Sort),
    /// `SortWay`: which way that order runs.
    SortWay(Way),
    /// `Reading`: which of the open book's readings the Graphs tab draws.
    Reading(usize),
    /// `Scoped`: which list the search names, off the chips in its head row.
    Scoped(Scope),
    /// `Search` opens the search over the Books tab, with the keyboard up.
    Search,
    /// `SearchField`: a tap on the search field, which raises the keyboard.
    SearchField,
    /// `SearchClear`: the field's cross: it takes the query off, or closes the search with none.
    SearchClear,
    /// `SearchPage`: where the results open, as an index into them.
    SearchPage(usize),
    /// `Clear`: ask what becomes of a book's reading, answered by `ClearBook` or `ForgetBook`.
    Clear(usize),
    /// `ClearBook` takes one book's reading, keeping the book.
    ClearBook(usize),
    /// `ForgetBook` takes one book's reading, and forget the book too.
    ForgetBook(usize),
    /// `Reset` asks to reset the whole record, the flag whether a backup is written first.
    Reset(bool),
    /// `ResetDone` resets it, as [`Hit::Reset`] asked.
    ResetDone(bool),
    /// `BackUp` writes a backup of the record, taking nothing away.
    BackUp,
    /// `Backups` lists the backups over the config page.
    Backups,
    /// `BackupsPage`: where that list is paged to, as an index into it.
    BackupsPage(usize),
    /// `BackupsClose` takes the list down.
    BackupsClose,
    /// `Restore` asks what to do with one backup, by its place on the list.
    Restore(usize),
    /// `Restored` restores it.
    Restored(usize),
    /// `Deleted` takes it off disk.
    Deleted(usize),
    /// `Rebuild` asks to read every log again, and read them.
    Rebuild,
    Rebuilt,
    /// `Diagnose` asks to write `dumplogs.zip` for a bug report, and write it.
    Diagnose,
    Diagnosed,
    /// `Bar`: a Breakdown card's bar by the card's place and its own, `None` its unset bar.
    Bar(usize, Option<usize>),
    /// `Whole`: open the Breakdown card at this place whole, on a page of its own.
    Whole(usize),
    /// `WholeClose`: take that page down, back onto Breakdown.
    WholeClose,
    /// `Tagged`: a tag on a book's page, by the book and the tag's place in its `Set::tags`.
    Tagged(usize, usize),
    /// `Unnarrow`: take [`State::narrowed`] off the Books list.
    Unnarrow,
}

/// `Confirm`: a question standing over the config page, with the figures it states gathered when it
/// went up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirm {
    pub about: Act,
    /// `sittings`: what the question is about, counted when it went up.
    pub sittings: usize,
    pub books: usize,
    /// `bytes`: the backup to be written, or the space a reset gives back.
    pub bytes: u64,
    /// `named`: the backup's name, where the question names one.
    pub named: String,
}

/// `Act`: which long act a [`Confirm`] asks about: three on the whole record, and one over the logs
/// that leaves the record as it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// `Reset`: empty the record; the flag is whether a backup is kept.
    Reset(bool),
    /// `Restore` restores the backup at this place on the list.
    Restore(usize),
    /// `Rebuild` reads every log again.
    Rebuild,
    /// `Diagnose` writes `dumplogs.zip` through [`crate::dump::write`].
    Diagnose,
}

impl Act {
    /// `doing`: the headline and the note a banner over this act draws, the headline `reset_row`,
    /// `restore_do`, `rebuild_head` or `diagnostics_row`.
    pub fn doing(self, s: &Strings) -> (String, Vec<String>) {
        let (headline, said) = match self {
            Act::Reset(_) => (s.reset_row, s.reset_doing),
            Act::Restore(_) => (s.restore_do, s.restore_doing),
            Act::Rebuild => (s.rebuild_head, s.rebuild_doing),
            Act::Diagnose => (s.diagnostics_row, s.diagnose_doing),
        };
        (headline.into(), vec![said.into()])
    }
}

/// `Ask`: a question standing over a book's own screen, which [`Hit::Answer`] carries out and
/// [`Hit::Dismiss`] takes down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// `Restart` gives up the book's progress and its mark, and hand it back at its start.
    Restart,
    /// `Mark` sets `Book::finished` to the value carried.
    Mark(bool),
    /// `Clear` puts this book's reading back to zero, keeping the book or not.
    Clear,
}

/// `BookTab`: the three pages a book's own screen holds, as its picker states them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BookTab {
    /// `Statistics`: what the reading came to, as figures and rows.
    #[default]
    Statistics,
    /// `Graphs`: the reading drawn: the progress, the journey and the clock.
    Graphs,
    /// `Journal`: the book's journal: its highlights and notes, most recent first.
    Journal,
}

impl BookTab {
    pub const ALL: [BookTab; 3] = [BookTab::Statistics, BookTab::Graphs, BookTab::Journal];

    /// `label`: what this page is called, in the interface's own language.
    pub fn label(self, lang: Lang) -> &'static str {
        let s = lang.strings();
        match self {
            BookTab::Statistics => s.statistics,
            BookTab::Graphs => s.graphs_tab,
            BookTab::Journal => s.journal_tab,
        }
    }
}

/// `Search`: the search standing over the Books tab.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Search {
    pub query: String,
    /// `preedit`: what an IME is composing, drawn after `query` and matched on by nothing.
    pub preedit: String,
    pub from: usize,
    /// `keyboard`: whether the on-screen keyboard stands over the foot of the screen.
    pub keyboard: bool,
}

impl Search {
    /// `typed` takes `said` onto `query`, and puts `from` back to the head.
    pub fn typed(&mut self, said: char) {
        self.query.push(said);
        self.from = 0;
    }

    /// `backspace` takes the last character off `query`, answering whether there was one, and puts
    /// `from` back to the head.
    pub fn backspace(&mut self) -> bool {
        self.from = 0;
        self.query.pop().is_some()
    }

    /// `commit` takes `said` onto `query`, clearing `preedit`.
    pub fn commit(&mut self, said: &str) {
        self.preedit.clear();
        self.query.push_str(said);
        self.from = 0;
    }

    /// `delete` takes `count` characters off the end of `query`.
    pub fn delete(&mut self, count: usize) {
        for _ in 0..count {
            self.query.pop();
        }
        self.from = 0;
    }

    /// `keyboardCommit` carries the text; `keyboardSetPreeditString`
    /// `position:str`; `keyboardDelete` `before:after`; `keyboardReplace`
    /// `before:after:str`.
    pub fn set(&mut self, property: &str, value: &str) -> bool {
        match property {
            "keyboardCommit" => self.commit(value),
            "keyboardSetPreeditString" => {
                let (_, said) = value.split_once(':').unwrap_or(("", value));
                said.clone_into(&mut self.preedit);
            }
            "keyboardDelete" => {
                let (before, _) = value.split_once(':').unwrap_or((value, ""));
                self.delete(before.parse().unwrap_or(0));
            }
            "keyboardReplace" => {
                let mut parts = value.splitn(3, ':');
                let before = parts.next().unwrap_or_default().parse().unwrap_or(0);
                let said = parts.nth(1).unwrap_or_default().to_string();
                self.delete(before);
                self.commit(&said);
            }
            _ => return false,
        }
        true
    }
}

/// `Shelf`: which books the Books screen lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shelf {
    #[default]
    All,
    /// `Finished`: books the library states read through.
    Finished,
    /// `Unfinished`: books the library states short of read through.
    Unfinished,
}

impl Shelf {
    /// `label`: what this shelf is called, in the interface's own language.
    pub fn label(self, lang: Lang) -> &'static str {
        let s = lang.strings();
        match self {
            Shelf::All => s.shelf_every,
            Shelf::Finished => s.shelf_finished,
            Shelf::Unfinished => s.shelf_unfinished,
        }
    }
}

/// `Sort`: the order the Books screen lists in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    /// `Recent`: last put down first.
    #[default]
    Recent,
    /// `Time`: most time read first.
    Time,
    /// `Progress`: Furthest through first.
    Progress,
}

impl Sort {
    pub const ALL: [Sort; 3] = [Sort::Recent, Sort::Time, Sort::Progress];

    /// `label`: what this order is called, in the interface's own language.
    pub fn label(self, lang: Lang) -> &'static str {
        let s = lang.strings();
        match self {
            Sort::Recent => s.by_recent,
            Sort::Time => s.by_time,
            Sort::Progress => s.by_progress,
        }
    }

    /// `next`: the order the chip stating this one opens.
    pub fn next(self) -> Sort {
        let at = Sort::ALL.iter().position(|o| *o == self).unwrap_or(0);
        Sort::ALL[(at + 1) % Sort::ALL.len()]
    }
}

/// `Way`: which way a list runs: `Down` the order its own measure gives, `Up` that order turned
/// over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Way {
    #[default]
    Down,
    Up,
}

impl Way {
    /// `flipped`: the way a tap on the caret opens.
    pub fn flipped(self) -> Way {
        match self {
            Way::Down => Way::Up,
            Way::Up => Way::Down,
        }
    }

    /// `caret`: the mark a control carries, stating which way its list runs.
    pub fn caret(self) -> &'static str {
        match self {
            Way::Down => "▾",
            Way::Up => "▴",
        }
    }

    /// `place`: where the row standing `at` in the measure's own order falls in a list of `of` rows
    /// drawn this way; its own mirror.
    pub fn place(self, at: usize, of: usize) -> usize {
        match self {
            Way::Down => at,
            Way::Up => of.saturating_sub(1).saturating_sub(at),
        }
    }
}

/// `Span`: how wide a span of days the Rhythm screen draws around the one showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Span {
    /// `AllTime`: everything the record holds, which a board of figures states.
    AllTime,
    Year,
    Month,
    Week,
}

impl Span {
    pub const ALL: [Span; 4] = [Span::AllTime, Span::Year, Span::Month, Span::Week];

    /// `CALENDAR`: the spans drawn as a grid of days over the page.
    pub const CALENDAR: [Span; 3] = [Span::Year, Span::Month, Span::Week];

    /// `label`: what this span is called, in the interface's own language.
    pub fn label(self, lang: Lang) -> &'static str {
        let s = lang.strings();
        match self {
            Span::AllTime => s.all_time,
            Span::Week => s.week,
            Span::Month => s.month,
            Span::Year => s.year,
        }
    }

    /// `days`: the days this span covers, `day` among them.
    pub fn days(self, day: i64, week: WeekStart) -> std::ops::RangeInclusive<i64> {
        let (year, month, _) = date::civil_from_days(day);
        match self {
            // `0..=day`: every day the record can hold, the epoch opening it.
            Span::AllTime => 0..=day,
            Span::Week => {
                let first = day - week.column_of(date::weekday(day)) as i64;
                first..=first + 6
            }
            Span::Month => {
                let first = date::days_from_civil(year, month, 1);
                first..=first + date::days_in_month(year, month) - 1
            }
            Span::Year => date::days_from_civil(year, 1, 1)..=date::days_from_civil(year, 12, 31),
        }
    }

    /// `day` moved `by` spans.
    pub fn step(self, day: i64, by: i64) -> i64 {
        match self {
            // `Span::AllTime` has nothing on either side of it.
            Span::AllTime => day,
            Span::Week => day + by * 7,
            Span::Month => date::shift_months(day, by),
            Span::Year => date::shift_months(day, by * 12),
        }
    }

    /// `name`: what the span holding `day` is called.
    pub fn name(self, day: i64, week: WeekStart, s: &Strings) -> String {
        let (year, month, _) = date::civil_from_days(day);
        match self {
            Span::AllTime => s.all_time.to_string(),
            Span::Week => {
                let (first, last) = self.days(day, week).into_inner();
                let (of, no) = date::week_of_year(day, week);
                let numbered = format!("{}{no}{}", s.week_no, s.week_no_after);
                // `year_day`: a week running into another year names the year of each end.
                if date::civil_from_days(first).0 != date::civil_from_days(last).0 {
                    let (from, to) = (date::year_day(first, s), date::year_day(last, s));
                    return format!("{from} – {to} · {numbered}");
                }
                let (from, to) = (date::short_day(first, s), date::short_day(last, s));
                // `from` – `to` and `of`, the week's year, then `numbered`.
                match s.dates {
                    DateOrder::MonthDay => format!("{from} – {to}, {of} · {numbered}"),
                    DateOrder::DayMonth => format!("{from} – {to} {of} · {numbered}"),
                    DateOrder::YearMonthDay => format!("{of}年 {from} – {to} · {numbered}"),
                }
            }
            Span::Month => date::month_name(year, month, s),
            Span::Year => match s.dates {
                DateOrder::YearMonthDay => format!("{year}年"),
                DateOrder::MonthDay | DateOrder::DayMonth => year.to_string(),
            },
        }
    }
}

/// `Window`: the window a book list is narrowed to: a span, and a day inside it, holding each book
/// last put down in [`Self::days`], as `Stats::finished_over` counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub span: Span,
    pub day: i64,
}

impl Window {
    pub fn days(self, week: WeekStart) -> std::ops::RangeInclusive<i64> {
        self.span.days(self.day, week)
    }

    /// `name`: what the chip stating this window reads, which is short enough for a chip and names
    /// the year wherever the span is smaller than one.
    pub fn name(self, week: WeekStart, s: &Strings) -> String {
        let (year, month, _) = date::civil_from_days(self.day);
        let at = (month - 1).clamp(0, 11) as usize;
        match self.span {
            Span::AllTime => s.all_time.to_string(),
            Span::Year => match s.dates {
                DateOrder::YearMonthDay => format!("{year}年"),
                DateOrder::MonthDay | DateOrder::DayMonth => year.to_string(),
            },
            Span::Month => match s.dates {
                DateOrder::YearMonthDay => format!("{year}年{}", s.months_short[at]),
                DateOrder::MonthDay | DateOrder::DayMonth => {
                    format!("{} {year}", s.months_short[at])
                }
            },
            // `Span::Week` is named by `of`, its year, and `numbered`.
            Span::Week => {
                let (of, no) = date::week_of_year(self.day, week);
                let numbered = format!("{}{no}{}", s.week_no, s.week_no_after);
                match s.dates {
                    DateOrder::YearMonthDay => format!("{of}年{numbered}"),
                    DateOrder::MonthDay | DateOrder::DayMonth => format!("{of} {numbered}"),
                }
            }
        }
    }
}

/// `State`: what the screens are drawn at: the tab, the day, the span, the open book.
#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub tab: Tab,
    /// `day`: the day Rhythm looks at, which `span` holds.
    pub day: i64,
    pub span: Span,
    /// `picked`: whether `day` is picked off the grid, which a month and the board open whole.
    pub picked: bool,
    /// `book`: the book whose own screen is open, over whichever tab opened it.
    pub book: Option<usize>,
    /// `asked`: the question over the open book's screen, and the book it names.
    pub asked: Option<(usize, Ask)>,
    /// `confirm`: the question over the config page, with the figures it states.
    pub confirm: Option<Confirm>,
    /// `backups`: the backups listed over the config page, and how far down.
    pub backups: Option<usize>,
    /// `config_page`: which page of the config screen is showing.
    pub config_page: usize,
    /// `books_from`: how far down the book list has been paged.
    pub books_from: usize,
    /// `search`: the search open over the Books tab.
    pub search: Option<Search>,
    /// `book_search`: the search open over the book on screen, held apart from `search`.
    pub book_search: Option<Search>,
    /// `shelf`: which books the Books screen lists.
    pub shelf: Shelf,
    /// `window`: the window that list is narrowed to.
    pub window: Option<Window>,
    /// `narrowed`: the value that list is narrowed to, off a Breakdown bar or a book's tag.
    pub narrowed: Option<By>,
    /// `sort`: the order it lists them in, which a tab change keeps.
    pub sort: Sort,
    /// `sort_way`: which way that order runs.
    pub sort_way: Way,
    /// `scope`: the list the search names; `Settings::scope` keeps it over launches.
    pub scope: Scope,
    /// `opened_day`: whether the day picked off the grid opens as its own page.
    pub opened_day: bool,
    /// `alltime_page`: the page of All Time showing: the board, Trends, then each Breakdown page.
    pub alltime_page: usize,
    /// `whole`: the Breakdown card open on a page of its own, and which of its pages shows.
    pub whole: Option<breakdown::Whole>,
    /// `list_from`: how far down Rhythm's own book list has been paged.
    pub list_from: usize,
    /// `book_tab`: which of the open book's pages is showing.
    pub book_tab: BookTab,
    /// `journal_from`: how far down that book's journal has been paged.
    pub journal_from: usize,
    /// `journal_entry`: that journal's row open on a page of its own, and the page showing.
    pub journal_entry: Option<journal::Entry>,
    /// `journal_way`: which end that list opens at, which opening another book keeps.
    pub journal_way: Way,
    /// `reading`: the Graphs tab's reading, counted from the first; `None`, the standing one.
    pub reading: Option<usize>,
}

impl State {
    pub fn new(today: i64) -> Self {
        Self {
            tab: Tab::Home,
            day: today,
            span: Span::AllTime,
            picked: false,
            book: None,
            asked: None,
            confirm: None,
            backups: None,
            config_page: 0,
            books_from: 0,
            search: None,
            book_search: None,
            shelf: Shelf::default(),
            window: None,
            narrowed: None,
            sort: Sort::default(),
            sort_way: Way::default(),
            scope: Scope::default(),
            opened_day: false,
            alltime_page: 0,
            whole: None,
            list_from: 0,
            book_tab: BookTab::default(),
            journal_from: 0,
            journal_entry: None,
            journal_way: Way::default(),
            reading: None,
        }
    }

    /// `open_book` opens `book`'s own screen, at the page a book always opens on, with
    /// `Search::keyboard` cleared.
    pub fn open_book(&mut self, book: usize) {
        self.book = Some(book);
        self.book_tab = BookTab::default();
        self.journal_head();
        self.reading = None;
        self.book_search = None;
        if let Some(search) = self.search.as_mut() {
            search.keyboard = false;
        }
    }

    /// `searching_slot`: where the search in play is held: the open book's own where a book is
    /// open, and the Books tab's where none is.
    pub fn searching_slot(&mut self) -> &mut Option<Search> {
        match self.book {
            Some(_) => &mut self.book_search,
            None => &mut self.search,
        }
    }

    /// `searching`: the search in play, where one stands.
    pub fn searching(&self) -> Option<&Search> {
        match self.book {
            Some(_) => self.book_search.as_ref(),
            None => self.search.as_ref(),
        }
    }

    /// `searching_mut`: the same search, to type into.
    pub fn searching_mut(&mut self) -> Option<&mut Search> {
        self.searching_slot().as_mut()
    }

    /// `open_highlight` opens `book` at the passage standing `at` of `of` in `Stats::highlights`'s
    /// order, read through `journal_way`.
    pub fn open_highlight(&mut self, book: usize, at: usize, of: usize) {
        self.open_book(book);
        self.book_tab = BookTab::Journal;
        self.journal_from = self.journal_way.place(at, of);
    }

    /// `go_in_book` shows `tab` of the open book. `go_in_book` answers whether that moved anywhere.
    pub fn go_in_book(&mut self, tab: BookTab) -> bool {
        if self.book_tab == tab {
            return false;
        }
        self.book_tab = tab;
        self.journal_head();
        true
    }

    /// `flip_journal` turns the open book's journal over, which opens it at the head again.
    pub fn flip_journal(&mut self) {
        self.journal_way = self.journal_way.flipped();
        self.journal_head();
    }

    /// `open_entry` opens the row `row` places down the open book's journal on a page of its own,
    /// at its head.
    pub fn open_entry(&mut self, row: usize) {
        self.journal_entry = Some(journal::Entry { row, page: 0 });
    }

    /// `close_entry` takes the open entry down, back onto the journal's page under it.
    pub fn close_entry(&mut self) {
        self.journal_entry = None;
    }

    /// `journal_head` opens the book's journal at its head, no entry open.
    fn journal_head(&mut self) {
        self.journal_from = 0;
        self.journal_entry = None;
    }

    /// `go` goes to `tab`, closing any book, day, shelf or list of backups open over it; answers
    /// `false` where `tab` shows with nothing open over it.
    pub fn go(&mut self, tab: Tab) -> bool {
        if self.tab == tab
            && self.book.is_none()
            && self.asked.is_none()
            && self.confirm.is_none()
            && self.backups.is_none()
            && !self.picked
            && self.search.is_none()
            && self.shelf == Shelf::All
            && self.window.is_none()
            && self.narrowed.is_none()
            && self.whole.is_none()
        {
            return false;
        }
        self.tab = tab;
        self.book = None;
        self.asked = None;
        self.confirm = None;
        self.backups = None;
        self.picked = false;
        self.opened_day = false;
        self.search = None;
        self.book_search = None;
        self.shelf = Shelf::All;
        self.window = None;
        self.narrowed = None;
        self.alltime_page = 0;
        self.whole = None;
        self.list_from = 0;
        self.book_tab = BookTab::default();
        self.journal_head();
        self.reading = None;
        true
    }

    /// `shift` steps Rhythm on: a day where one is picked, a page of All Time's `pages` where
    /// `span` is `Span::AllTime`, else a whole span; answers whether anything moved.
    pub fn shift(&mut self, by: i64, pages: usize) -> bool {
        if self.picked {
            self.day += by;
            return true;
        }
        if self.span == Span::AllTime {
            let last = pages.max(1) as i64 - 1;
            let page = (self.alltime_page as i64 + by).clamp(0, last) as usize;
            let moved = page != self.alltime_page;
            self.alltime_page = page;
            return moved;
        }
        let was = self.day;
        self.day = self.span.step(self.day, by);
        self.day != was
    }
}

/// `read` less every book no cover can be drawn for, where `uncovered` is `false`.
pub fn covered(stats: &Stats, uncovered: bool, read: &mut Vec<(usize, i64)>) {
    if !uncovered {
        read.retain(|(book, _)| stats.books[*book].has_cover());
    }
}

/// `s.n_highlights` and `s.n_notes` counted and joined by ` · `, each dropped where its count is
/// zero; empty where both are.
pub fn highlights_said(s: &Strings, (highlights, notes): (usize, usize)) -> String {
    let said = [(highlights, s.n_highlights), (notes, s.n_notes)];
    said.iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, one)| crate::lang::counted(one, *n as i64))
        .collect::<Vec<String>>()
        .join(" · ")
}

/// `author` at the left of `area` and `highlights` at its right, both set at
/// [`Theme::small_px`]. `author` is cut to the width `highlights` leaves.
pub fn under_title(
    cx: &mut Ctx,
    area: Rect,
    baseline: i32,
    script: crate::font::Script,
    author: &str,
    highlights: &str,
) {
    let theme = cx.theme;
    cx.text.set_px(theme.small_px);
    let counts = match highlights.is_empty() {
        true => 0,
        false => cx.text.measure_width(highlights) as i32,
    };
    let room = (area.w - counts - theme.gap * 2).max(1);
    let said = cx.text.wrap_and_clamp_in(script, author, room as u32, 1);
    cx.text.draw_in(
        script,
        cx.fb,
        area.x,
        baseline,
        said.first().map(String::as_str).unwrap_or_default(),
        false,
    );
    if counts > 0 {
        cx.text
            .draw(cx.fb, area.right() - counts, baseline, highlights, false);
    }
}

/// `area` floored a gap clear of the keyboard's top edge.
pub(crate) fn over_keyboard(theme: &Theme, area: Rect) -> Rect {
    let over = theme.screen.bottom() - crate::keyboard::height(theme.screen.h);
    Rect::new(area.x, area.y, area.w, (over - theme.gap - area.y).max(0))
}

/// `last_page_at`: the index the last page of `count` rows opens at, `deep` rows to a page, the
/// last page the short one.
pub fn last_page_at(count: usize, deep: usize) -> usize {
    let deep = deep.max(1);
    count.saturating_sub(1) / deep * deep
}

/// `Ctx`: what a screen draws with.
pub struct Ctx<'a> {
    pub fb: &'a mut Framebuffer,
    pub text: &'a mut TextRenderer,
    pub covers: &'a mut Covers,
    pub theme: &'a Theme,
    pub lang: Lang,
    pub week: WeekStart,
    /// `stats_from`: where a book's own stats come from.
    pub stats_from: crate::settings::StatsFrom,
    /// `uncovered`: whether a book no cover can be drawn for is listed at all.
    pub uncovered: bool,
    /// `palette`: what the charts draw in, from `crate::ui::paint::Palette::for_panel`.
    pub palette: crate::ui::paint::Palette,
    pub stats: &'a Stats,
    /// `today`: the local day, and the second of it.
    pub today: i64,
    pub now: i64,
    /// `was_reset`: whether the record was reset, which an empty list states.
    pub was_reset: bool,
    pub hits: Vec<(Hit, Rect)>,
}

impl Ctx<'_> {
    pub fn hit(&mut self, what: Hit, area: Rect) {
        self.hits.push((what, area));
    }

    /// `s`: the words this screen is written in.
    pub fn s(&self) -> &'static Strings {
        self.lang.strings()
    }

    /// `ui_script`: the script this screen's own labels are set in, off `self.lang`.
    pub fn ui_script(&self) -> crate::font::Script {
        crate::font::Script::of_language(self.lang.language_tag())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `third`: a day the assertions below are written against: Thursday 3 September 2026, in a
    /// month of thirty days.
    fn third() -> i64 {
        date::days_from_civil(2026, 9, 3)
    }

    #[test]
    fn a_span_covers_the_days_around_the_one_showing() {
        let day = third();
        let week = Span::Week.days(day, WeekStart::Monday);
        assert_eq!(date::civil_from_days(*week.start()), (2026, 8, 31));
        assert_eq!(date::civil_from_days(*week.end()), (2026, 9, 6));
        // `sunday`, the Sunday-first week, holds the same day a column over.
        let sunday = Span::Week.days(day, WeekStart::Sunday);
        assert_eq!(date::civil_from_days(*sunday.start()), (2026, 8, 30));
        assert!(sunday.contains(&day));

        let month = Span::Month.days(day, WeekStart::Monday);
        assert_eq!(date::civil_from_days(*month.start()), (2026, 9, 1));
        assert_eq!(date::civil_from_days(*month.end()), (2026, 9, 30));

        let year = Span::Year.days(day, WeekStart::Monday);
        assert_eq!(date::civil_from_days(*year.start()), (2026, 1, 1));
        assert_eq!(date::civil_from_days(*year.end()), (2026, 12, 31));
        assert_eq!(year.count(), 365);
    }

    #[test]
    fn a_tab_tapped_takes_the_list_of_backups_down() {
        for to in [Tab::Config, Tab::Books] {
            let mut state = State::new(third());
            state.go(Tab::Config);
            state.backups = Some(8);
            assert!(state.go(to), "{to:?} left the list up");
            assert_eq!(state.backups, None);
            assert!(!state.go(to), "{to:?} has nothing left to close");
        }
    }

    #[test]
    fn a_step_moves_by_the_span_showing_and_comes_back() {
        for (span, count) in [(Span::Week, 7), (Span::Month, 12), (Span::Year, 3)] {
            let mut day = third();
            for _ in 0..count {
                day = span.step(day, 1);
            }
            for _ in 0..count {
                day = span.step(day, -1);
            }
            assert_eq!(day, third(), "{span:?} lost its place");
        }
        assert_eq!(
            Span::Week.step(third(), -1),
            date::days_from_civil(2026, 8, 27)
        );
        assert_eq!(
            Span::Month.step(third(), 4),
            date::days_from_civil(2027, 1, 3)
        );
        assert_eq!(
            Span::Year.step(third(), -2),
            date::days_from_civil(2024, 9, 3)
        );
    }

    #[test]
    fn a_step_leaves_the_day_inside_the_span_it_names() {
        // `span.step` lands on a day the span holds, month ends included: 31
        // March steps back to 28 February.
        for span in Span::ALL {
            let mut day = date::days_from_civil(2026, 3, 31);
            for _ in 0..30 {
                day = span.step(day, -1);
                assert!(span.days(day, WeekStart::Monday).contains(&day), "{span:?}");
            }
        }
        assert_eq!(
            Span::Month.step(date::days_from_civil(2026, 3, 31), -1),
            date::days_from_civil(2026, 2, 28)
        );
    }

    #[test]
    fn a_tab_tap_lands_on_that_tab() {
        let mut s = State::new(third());
        assert!(s.go(Tab::Books));
        assert_eq!(s.tab, Tab::Books);
        assert!(s.go(Tab::Rhythm));
        assert_eq!(s.tab, Tab::Rhythm);
    }

    #[test]
    fn a_book_opens_on_its_statistics_and_steps_onto_its_journal() {
        // `open_book` opens on the statistics, `go_in_book` steps onto the
        // journal and back, each step opening the journal at its head.
        let mut s = State::new(third());
        s.open_book(3);
        assert_eq!(s.book_tab, BookTab::Statistics);
        assert_eq!(s.journal_from, 0);

        assert!(s.go_in_book(BookTab::Journal));
        assert!(!s.go_in_book(BookTab::Journal), "already there");
        s.journal_from = 5;
        // `go_in_book` back to the statistics opens the journal at its head again.
        assert!(s.go_in_book(BookTab::Statistics));
        assert_eq!(s.journal_from, 0);

        // `open_book` opens another book on its statistics, whatever the last showed.
        s.go_in_book(BookTab::Journal);
        s.journal_from = 5;
        s.open_book(4);
        assert_eq!(s.book_tab, BookTab::Statistics);
        assert_eq!(s.journal_from, 0);
    }

    #[test]
    fn a_tab_change_keeps_the_order_and_the_scope_and_takes_the_search_off() {
        let mut s = State::new(third());
        s.sort = Sort::Time;
        s.scope = Scope::Journal;
        s.search = Some(Search::default());
        assert!(s.go(Tab::Rhythm));
        assert!(s.search.is_none(), "the search is over the Books tab");
        assert_eq!(s.sort, Sort::Time, "the order is the reader's own answer");
        assert_eq!(s.scope, Scope::Journal, "and so is the scope");
    }

    #[test]
    fn a_passage_the_search_found_opens_its_book_at_that_passage() {
        let mut s = State::new(third());
        s.search = Some(Search {
            query: "port".into(),
            keyboard: true,
            ..Search::default()
        });
        s.open_highlight(4, 7, 12);
        assert_eq!(s.book, Some(4));
        assert_eq!(s.book_tab, BookTab::Journal);
        assert_eq!(s.journal_from, 7, "the book opens on the passage tapped");
        // `open_highlight` takes the keyboard down, as `open_book` does.
        assert_eq!(s.search.as_ref().map(|search| search.keyboard), Some(false));
        // `s.journal_way`: the same passage, counted from the other end, where the book's own list
        // is turned over.
        s.journal_way = Way::Up;
        s.open_highlight(4, 7, 12);
        assert_eq!(s.journal_from, 4, "the passage is the fifth from the front");
    }

    #[test]
    fn turning_the_journal_over_opens_the_list_at_its_head() {
        let mut s = State::new(third());
        s.open_book(3);
        s.go_in_book(BookTab::Journal);
        s.journal_from = 6;
        s.open_entry(6);
        assert_eq!(s.journal_way, Way::Down, "newest first to start");
        s.flip_journal();
        assert_eq!(s.journal_way, Way::Up);
        assert_eq!(s.journal_from, 0, "a turned list opens at its own head");
        assert_eq!(s.journal_entry, None, "no entry open");
        // `flip_journal` turns it back: the caret's only two ways.
        s.flip_journal();
        assert_eq!(s.journal_way, Way::Down);
        // `journal_way` stands over `open_book`.
        s.flip_journal();
        s.open_book(5);
        assert_eq!(s.journal_way, Way::Up);
    }

    #[test]
    fn an_entry_opens_over_the_journal_and_closes_back_onto_its_page() {
        let mut s = State::new(third());
        s.open_book(3);
        s.go_in_book(BookTab::Journal);
        s.journal_from = 4;
        s.open_entry(6);
        assert_eq!(s.journal_entry, Some(journal::Entry { row: 6, page: 0 }));
        s.close_entry();
        assert_eq!(s.journal_entry, None);
        assert_eq!(s.journal_from, 4, "the list's page under it stands");
        // `go_in_book` takes it down.
        s.open_entry(5);
        s.go_in_book(BookTab::Graphs);
        assert_eq!(s.journal_entry, None);
    }

    #[test]
    fn a_place_in_one_order_reads_back_in_the_other() {
        for of in 1..12usize {
            for at in 0..of {
                assert_eq!(Way::Down.place(at, of), at);
                let drawn = Way::Up.place(at, of);
                assert!(drawn < of, "{at} of {of}: {drawn} is off the list");
                assert_eq!(Way::Up.place(drawn, of), at, "{at} of {of}");
            }
        }
        // `place(0, 0)`, a book with no highlights, is 0 either way.
        assert_eq!(Way::Up.place(0, 0), 0);
    }

    #[test]
    fn a_tab_tap_closes_the_book_open_over_it() {
        // `go` closes the book open over its own tab and stays on that tab.
        let mut s = State::new(third());
        s.go(Tab::Books);
        s.book = Some(3);
        assert!(s.go(Tab::Books), "the tab under a book still navigates");
        assert_eq!(s.tab, Tab::Books);
        assert!(s.book.is_none());

        // `go` closes a book open over another tab too, landing on `tab`.
        s.book = Some(3);
        assert!(s.go(Tab::Rhythm));
        assert_eq!(s.tab, Tab::Rhythm);
        assert!(s.book.is_none());
    }

    #[test]
    fn the_tab_already_showing_is_not_a_navigation() {
        let mut s = State::new(third());
        assert_eq!(s.tab, Tab::Home);
        assert!(
            !s.go(Tab::Home),
            "a redraw is owed only where something moved"
        );
        assert_eq!(s.tab, Tab::Home);
    }

    #[test]
    fn a_state_opens_on_the_day_the_kindle_is_in() {
        let s = State::new(third());
        assert_eq!(s.day, third());
        assert_eq!(s.span, Span::AllTime);
        assert_eq!(s.tab, Tab::Home);
        assert!(!s.picked);
        assert!(s.book.is_none());
    }

    #[test]
    fn a_tab_tap_closes_the_day_open_over_the_calendar() {
        let mut s = State::new(third());
        s.go(Tab::Rhythm);
        s.picked = true;
        assert!(s.go(Tab::Rhythm), "the tab under a day still navigates");
        assert!(!s.picked);
        assert!(!s.go(Tab::Rhythm), "and the calendar itself stays put");
    }

    #[test]
    fn all_time_steps_through_its_pages_and_stops_at_either_end() {
        let mut s = State::new(third());
        assert_eq!(s.span, Span::AllTime);
        assert_eq!(s.alltime_page, 0);
        assert!(
            !s.shift(-1, alltime::PAGES),
            "the first page has nothing before it"
        );
        assert_eq!(s.alltime_page, 0);

        for page in 1..alltime::PAGES {
            assert!(s.shift(1, alltime::PAGES), "page {page} is a step");
            assert_eq!(s.alltime_page, page);
            assert_eq!(s.day, third(), "paging never moves the day");
        }
        assert!(
            !s.shift(1, alltime::PAGES),
            "the last page has nothing after it"
        );
        assert_eq!(s.alltime_page, alltime::PAGES - 1);

        assert!(s.shift(-1, alltime::PAGES));
        assert_eq!(s.alltime_page, alltime::PAGES - 2);
    }

    #[test]
    fn leaving_all_time_comes_back_to_its_first_page() {
        let mut s = State::new(third());
        s.shift(1, alltime::PAGES);
        assert_ne!(s.alltime_page, 0);
        s.go(Tab::Books);
        s.go(Tab::Rhythm);
        assert_eq!(s.alltime_page, 0, "a tab tap opens the board again");
    }

    #[test]
    fn all_time_steps_onto_each_breakdown_page_and_a_tab_tap_closes_what_it_opened() {
        let mut s = State::new(third());
        let pages = alltime::PAGES + 2;
        for page in 1..pages {
            assert!(s.shift(1, pages), "page {page} is a step");
            assert_eq!(s.alltime_page, page);
        }
        assert!(
            !s.shift(1, pages),
            "the last Breakdown page has nothing after it"
        );
        s.whole = Some(breakdown::Whole { card: 1, page: 2 });
        assert!(
            s.go(Tab::Rhythm),
            "a card opened whole is something to close"
        );
        assert_eq!((s.alltime_page, s.whole), (0, None));
        s.go(Tab::Books);
        s.narrowed = Some(By::Author(None));
        assert!(s.go(Tab::Books), "a narrowed list is something to close");
        assert_eq!(s.narrowed, None);
        assert!(!s.go(Tab::Books));
    }

    #[test]
    fn a_calendar_span_steps_a_span_and_leaves_the_page_alone() {
        let mut s = State::new(third());
        s.span = Span::Month;
        assert!(s.shift(1, alltime::PAGES));
        assert_eq!(s.day, date::days_from_civil(2026, 10, 3));
        assert_eq!(s.alltime_page, 0);
    }

    #[test]
    fn a_picked_day_steps_a_day_at_a_time() {
        let mut s = State::new(third());
        s.shift(1, alltime::PAGES);
        assert_eq!(s.day, third(), "paging All Time moves no day");
        s.span = Span::Month;
        s.shift(1, alltime::PAGES);
        assert_eq!(
            s.day,
            date::days_from_civil(2026, 10, 3),
            "a month at a time"
        );
        s.day = third();
        s.picked = true;
        s.shift(1, alltime::PAGES);
        assert_eq!(s.day, third() + 1);
        s.shift(-3, alltime::PAGES);
        assert_eq!(s.day, third() - 2);
    }

    #[test]
    fn a_window_names_its_span_and_the_year_it_falls_in() {
        let day = third();
        let (en, ja) = (Lang::English.strings(), Lang::Japanese.strings());
        let week = WeekStart::Monday;
        let named = |span, s| Window { span, day }.name(week, s);
        assert_eq!(named(Span::Year, en), "2026");
        assert_eq!(named(Span::Month, en), "Sep 2026");
        assert_eq!(named(Span::Week, en), "2026 W36");
        assert_eq!(named(Span::Year, ja), "2026年");
        assert_eq!(named(Span::Month, ja), "2026年9月");
        assert_eq!(named(Span::Week, ja), "2026年第36週");
        // `turn` numbers its week off the year holding most of it: 30 December
        // 2025 falls in 2026's first week.
        let turn = Window {
            span: Span::Week,
            day: date::days_from_civil(2025, 12, 30),
        };
        assert_eq!(turn.name(week, en), "2026 W1");
        // `Window::days` covers the span's own days.
        for span in Span::CALENDAR {
            let window = Window { span, day };
            assert_eq!(window.days(week), span.days(day, week));
            assert!(window.days(week).contains(&day));
        }
    }

    #[test]
    fn a_german_week_names_its_days_day_first() {
        let (en, de) = (Lang::English.strings(), Lang::German.strings());
        let week = Span::Week.name(third(), WeekStart::Monday, de);
        assert_eq!(week, "31. Aug – 6. Sep 2026 · KW 36");
        assert_eq!(rhythm::day_name(third(), de), "Do 3.");
        assert_eq!(rhythm::day_name(third(), en), "Thu 3");
    }

    #[test]
    fn a_week_running_into_a_new_year_names_the_year_of_each_end() {
        let new_year = date::days_from_civil(2027, 1, 1);
        let named = |lang: Lang| Span::Week.name(new_year, WeekStart::Sunday, lang.strings());
        assert_eq!(named(Lang::English), "Dec 27, 2026 – Jan 2, 2027 · W52");
        assert_eq!(named(Lang::German), "27. Dez 2026 – 2. Jan 2027 · KW 52");
        assert_eq!(
            named(Lang::Japanese),
            "2026年12月27日 – 2027年1月2日 · 第52週"
        );
        let after = Span::Week.name(new_year + 2, WeekStart::Sunday, Lang::English.strings());
        assert_eq!(after, "Jan 3 – Jan 9, 2027 · W1");
    }

    #[test]
    fn a_tab_tap_takes_down_the_question_standing_over_the_page() {
        let mut s = State::new(third());
        s.go(Tab::Config);
        s.confirm = Some(Confirm {
            about: Act::Reset(true),
            sittings: 12,
            books: 3,
            bytes: 0,
            named: "readinglog-260906-010231.zip".into(),
        });
        assert!(
            s.go(Tab::Config),
            "the tab under a question still navigates"
        );
        assert!(s.confirm.is_none());
        assert!(!s.go(Tab::Config), "and the bare page stays put");
    }

    #[test]
    fn a_tab_tap_drops_the_window_the_list_was_under() {
        let mut s = State::new(third());
        s.go(Tab::Books);
        s.shelf = Shelf::Finished;
        s.window = Some(Window {
            span: Span::Year,
            day: third(),
        });
        assert!(s.go(Tab::Books), "the tab under a window still navigates");
        assert_eq!(s.shelf, Shelf::All);
        assert!(s.window.is_none());
        assert!(!s.go(Tab::Books), "and the whole shelf stays put");
    }

    #[test]
    fn a_commit_takes_the_preedit_off_and_the_text_on() {
        let mut search = Search::default();
        assert!(search.set("keyboardSetPreeditString", "8:youzheng"));
        assert_eq!(search.preedit, "youzheng");
        assert!(search.set("keyboardCommit", "夢遊"));
        assert_eq!(search.query, "夢遊");
        assert!(search.preedit.is_empty());
    }

    #[test]
    fn a_preedit_carries_its_cursor_before_the_first_colon() {
        let mut search = Search::default();
        search.set("keyboardSetPreeditString", "2:a:b");
        assert_eq!(search.preedit, "a:b");
        search.set("keyboardSetPreeditString", "0:");
        assert!(search.preedit.is_empty());
        search.set("keyboardSetPreeditString", "");
        assert!(search.preedit.is_empty());
    }

    /// `keyboardDelete` counts characters, never bytes.
    #[test]
    fn a_delete_counts_characters() {
        let mut search = Search::default();
        search.set("keyboardCommit", "夢遊症");
        assert!(search.set("keyboardDelete", "2:0"));
        assert_eq!(search.query, "夢");
    }

    /// `keyboardReplace` deletes and inserts in one, its text holding colons.
    #[test]
    fn a_replace_deletes_then_inserts() {
        let mut search = Search::default();
        search.set("keyboardCommit", "abc");
        assert!(search.set("keyboardReplace", "2:0:XY:Z"));
        assert_eq!(search.query, "aXY:Z");
    }

    /// `Search::set` opens the results at their head, and moves nothing on a
    /// property it does not answer.
    #[test]
    fn a_property_this_screen_does_not_answer_moves_nothing() {
        let mut search = Search {
            from: 8,
            ..Search::default()
        };
        assert!(!search.set("keyboardGetSurround", ""));
        assert_eq!(search.from, 8);
        assert!(search.set("keyboardCommit", "a"));
        assert_eq!(search.from, 0);
    }
}
