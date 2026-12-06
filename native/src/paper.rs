//! `p`, `q` and `h` rows: a book read on paper, a sitting in it and a passage typed from it, all
//! written on the desktop and carried as `w` rows are; [`Record::lay_paper`] lays them in as books,
//! sittings and highlights, one joined to a Kindle book ([`PaperBook::copy_of`]) into that book.

use std::cmp::Reverse;
use std::fmt::Write as _;

use crate::clippings::Kind;
use crate::date;
use crate::highlights::{Highlight, State};
use crate::log::sitting::{Measure, Sitting, Stretch};
use crate::record::{Book, FINISHED_PERCENT, Record};
use crate::written::{HighlightId, after, escaped, later, unescaped};

/// `PAPER_FROM`: where paper books' extents start, past every 32-bit position a Kindle states.
pub const PAPER_FROM: i64 = 1 << 36;

/// `KEY_PREFIX`: what a paper book's key opens with.
pub const KEY_PREFIX: &str = "paper-";

/// `DAY_SECS`: a day, the longest a `q` row may state.
pub const DAY_SECS: i64 = 86_400;

/// `BOOK_ROW`, `SITTING_ROW` and `HIGHLIGHT_ROW`: the first field of a `p`, a `q` and an `h` row.
const BOOK_ROW: &str = "p";
const SITTING_ROW: &str = "q";
const HIGHLIGHT_ROW: &str = "h";

/// `PaperBook`: a `p` row: one book read on paper, named in its record by the moment it was added.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PaperBook {
    /// `added`: `YYYY-MM-DDTHH:MM:SS` on the clock that added it.
    pub added: String,
    /// `edited`: when it last changed or was deleted: of two copies, the later stands.
    pub edited: String,
    /// `deleted`: `true` keeps the row, drawn nowhere.
    pub deleted: bool,
    /// `pages`: the page its reading ends on.
    pub pages: i64,
    pub title: String,
    pub author: String,
    /// `language`: a language code, as a Kindle's library states one.
    pub language: String,
    /// `cover`: where its cover sits on the Kindle, under `covers::COVERS_DIR`; empty for none.
    pub cover: String,
    /// `finished`: the reader's mark: the reading standing read through, at whatever page.
    pub finished: bool,
    /// `restarted`: each reading set aside, ascending, as the instant its newest sitting closed.
    pub restarted: Vec<String>,
    /// `copy_of`: the `cde_key` of the Kindle book this is read in turn with; empty for none.
    pub copy_of: String,
}

impl PaperBook {
    /// `extent`: the extent this book draws at, [`extent`] of [`Self::added`], 0 where that is no
    /// instant.
    pub fn extent(&self) -> i64 {
        extent(&self.added).unwrap_or(0)
    }

    /// `key`: the key this book draws under, [`key`] of [`Self::added`].
    pub fn key(&self) -> String {
        key(&self.added)
    }

    /// `as_book`: the [`Book`] this draws as before any sitting: at 0, or unstated where it holds
    /// no page; kept, listed while nothing is read.
    pub fn as_book(&self) -> Book {
        Book {
            extent: self.extent(),
            cde_key: self.key(),
            title: self.title.clone(),
            author: self.author.clone(),
            language: self.language.clone(),
            cover: self.cover.clone(),
            percent: match self.pages > 0 {
                true => 0.0,
                false => -1.0,
            },
            read_state: -1,
            kept: true,
            ..Book::default()
        }
    }

    /// `reading_of`: the reading a sitting opening at `from` is in, the first 0: how many of
    /// [`Self::restarted`] it opens at or after.
    pub fn reading_of(&self, from: &str) -> usize {
        self.restarted
            .iter()
            .filter(|at| from >= at.as_str())
            .count()
    }

    /// `reads_through`: whether a sitting closing on `page` brings the bar it draws to
    /// [`FINISHED_PERCENT`].
    pub fn reads_through(&self, page: i64) -> bool {
        self.pages > 0
            && stored((page as f64 / self.pages as f64).clamp(0.0, 1.0) * 100.0) >= FINISHED_PERCENT
    }
}

/// `Standing`: the reading a paper book stands in: its sittings stating a time, the joined Kindle
/// book's among them, whether one on paper closes on the last page, the reader's mark, and
/// whether the joined Kindle book stands finished on its own.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    pub sittings: usize,
    pub read_through: bool,
    pub marked: bool,
    pub kindle: bool,
}

impl Standing {
    /// `finished`: read through, marked where it holds a sitting, or finished on the Kindle.
    pub fn finished(&self) -> bool {
        self.finished_on_paper() || self.kindle
    }

    /// `finished_on_paper`: read through, or marked where it holds a sitting.
    pub fn finished_on_paper(&self) -> bool {
        self.read_through || (self.marked && self.sittings > 0)
    }

    /// `can_mark`: whether [`Record::mark_paper`] can set the mark: a sitting held, short of
    /// [`Self::finished`].
    pub fn can_mark(&self) -> bool {
        self.sittings > 0 && !self.finished()
    }

    /// `can_unmark`: whether [`Record::mark_paper`] can take the mark off: finished by the mark
    /// alone, no sitting closing on the last page and the Kindle's own mark off.
    pub fn can_unmark(&self) -> bool {
        self.finished() && !self.read_through && !self.kindle
    }

    /// `can_restart`: whether [`Record::restart_paper`] can set the reading aside: finished, and
    /// not by the Kindle, whose own Restart takes its mark off.
    pub fn can_restart(&self) -> bool {
        self.finished() && !self.kindle
    }
}

/// `closes_on`: the page `s` leaves the bookmark at as [`drawn`] reckons it, never short of the
/// page it opened on.
fn closes_on(s: &PaperSitting) -> i64 {
    s.to_page.max(s.from_page)
}

/// `standing`: the [`Standing`] of `book`'s reading whose sittings on paper are `reading`, `kindle`
/// being the Kindle book it is joined to.
fn standing(book: &PaperBook, reading: &[&PaperSitting], kindle: Option<&Kindle>) -> Standing {
    let dated = || reading.iter().filter(|s| s.span().is_some());
    let from = opens_from(book, kindle);
    let on_kindle = kindle.map_or(0, |k| {
        k.spans
            .iter()
            .filter(|(o, _)| from.is_none_or(|f| *o >= f))
            .count()
    });
    Standing {
        sittings: dated().count() + on_kindle,
        read_through: dated().any(|s| book.reads_through(closes_on(s))),
        marked: book.finished,
        kindle: kindle.is_some_and(|k| k.finished),
    }
}

/// `Kindle`: what the Kindle book a paper book is joined to brings to the reading: where it sits
/// in the record, the day each of its own readings was set aside on, its own mark and percent,
/// and when each of its sittings opened and closed, in the order read.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Kindle {
    pub slot: usize,
    pub restarted_on: Vec<i64>,
    pub finished: bool,
    pub percent: f64,
    pub spans: Vec<(i64, i64)>,
}

impl Kindle {
    /// `closed`: the instant its newest sitting opening at `from` or later closed, any where
    /// `from` is `None`.
    fn closed(&self, from: Option<i64>) -> Option<i64> {
        self.spans
            .iter()
            .filter(|(opened, _)| from.is_none_or(|f| *opened >= f))
            .map(|(_, closed)| *closed)
            .max()
    }
}

/// `opens_from`: the instant `book`'s reading standing opens at: the latest of its own restarts,
/// and of the days `kindle` was restarted on, from the day's start; `None` before any.
fn opens_from(book: &PaperBook, kindle: Option<&Kindle>) -> Option<i64> {
    let paper = book.restarted.iter().filter_map(|at| instant(at)).max();
    let on_kindle = kindle.and_then(|k| k.restarted_on.iter().max().map(|day| day * DAY_SECS));
    paper.max(on_kindle)
}

/// `in_reading`: `read`, `book`'s sittings, those of the reading it stands in: after its last
/// restart, and opening on or after the last day `kindle` was restarted on.
fn in_reading<'a>(
    book: &PaperBook,
    read: &[&'a PaperSitting],
    kindle: Option<&Kindle>,
) -> Vec<&'a PaperSitting> {
    let day = kindle.and_then(|k| k.restarted_on.iter().max().map(|day| day * DAY_SECS));
    read.iter()
        .copied()
        .filter(|s| book.reading_of(&s.from) == book.restarted.len())
        .filter(|s| day.is_none_or(|day| s.span().is_some_and(|(opened, _)| opened >= day)))
        .collect()
}

/// `PaperSitting`: a `q` row: one sitting in a paper book, named by the moment it was logged.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PaperSitting {
    /// `logged`: `YYYY-MM-DDTHH:MM:SS` on the clock that logged it.
    pub logged: String,
    /// `edited`: when it last changed or was deleted: of two copies, the later stands.
    pub edited: String,
    /// `deleted`: `true` keeps the row, drawn nowhere.
    pub deleted: bool,
    /// `book`: the [`PaperBook::added`] of the book it was read in.
    pub book: String,
    /// `from` and `to`: when it opened and closed, `YYYY-MM-DDTHH:MM:SS` as every stamp stored.
    pub from: String,
    pub to: String,
    /// `from_page` and `to_page`: where the bookmark stood as it opened and as it closed.
    pub from_page: i64,
    pub to_page: i64,
}

impl PaperSitting {
    /// `span`: when it opens and closes, as [`instant`] states them; `None` where either is no
    /// instant or it closes no later than it opens.
    pub fn span(&self) -> Option<(i64, i64)> {
        let (from, to) = (instant(&self.from)?, instant(&self.to)?);
        (to > from).then_some((from, to))
    }
}

/// `PaperHighlight`: an `h` row: one passage typed from a paper book and the page it is printed
/// on, named in its record by the moment it was added.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PaperHighlight {
    /// `made`: `YYYY-MM-DDTHH:MM:SS` on the clock that added it, the moment it draws as made.
    pub made: String,
    /// `edited`: when it last changed or was deleted: of two copies, the later stands.
    pub edited: String,
    /// `deleted`: `true` keeps the row, drawn nowhere.
    pub deleted: bool,
    /// `book`: the [`PaperBook::added`] of the book it was typed from.
    pub book: String,
    /// `page`: the page as printed, `211` or `xii`; empty for none.
    pub page: String,
    /// `words`: the passage, whole.
    pub words: String,
}

impl PaperHighlight {
    /// `as_highlight`: the [`Highlight`] this draws as in `book`: made at [`Self::made`], on
    /// [`Self::page`], at no location and no position.
    pub fn as_highlight(&self, book: &PaperBook) -> Highlight {
        Highlight {
            extent: book.extent(),
            title: book.title.clone(),
            kind: Kind::Highlight,
            at: self.made.clone(),
            state: State::Live,
            start: -1,
            end: -1,
            location: -1,
            page: self.page.clone(),
            colour: String::new(),
            body: self.words.clone(),
        }
    }
}

/// `Refusal`: why a paper book or sitting was not written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// `Untitled`: a book given no title.
    Untitled,
    /// `NoPages`: a book given fewer than one page.
    NoPages,
    /// `UnderLogged`: a page count short of the furthest page a sitting reached.
    UnderLogged,
    /// `NotAnInstant`: a time that is no `YYYY-MM-DDTHH:MM:SS` instant.
    NotAnInstant,
    /// `Backwards`: a sitting closing no later than it opens.
    Backwards,
    /// `TooLong`: a sitting running past a day.
    TooLong,
    /// `Ahead`: a sitting closing after `now`.
    Ahead,
    /// `Pages`: pages outside 0 ≤ from ≤ to ≤ the book's pages.
    Pages,
    /// `Overlaps`: a sitting overlapping another paper sitting.
    Overlaps,
    /// `NoBook`: no paper book standing by the name given.
    NoBook,
    /// `NoSitting`: no paper sitting standing by the name given.
    NoSitting,
    /// `Unread`: a reading marked finished before any sitting in it.
    Unread,
    /// `Unfinished`: a reading restarted short of finished.
    Unfinished,
    /// `NoWords`: a highlight given no words.
    NoWords,
    /// `NoHighlight`: no paper highlight standing by the name given.
    NoHighlight,
    /// `KindleFinished`: a reading restarted here that the Kindle finished, its own Restart's.
    KindleFinished,
    /// `NoKindleBook`: no Kindle book with an extent by the key given.
    NoKindleBook,
    /// `Joined`: a paper book joined to a Kindle book, or a Kindle book one is joined to.
    Joined,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Untitled => "a book needs a title",
            Self::NoPages => "a book needs at least one page",
            Self::UnderLogged => "a sitting already reaches past that page",
            Self::NotAnInstant => "a time needs a date, an hour and a minute",
            Self::Backwards => "a sitting has to close after it opens",
            Self::TooLong => "a sitting has to close within a day",
            Self::Ahead => "a sitting cannot close later than now",
            Self::Pages => "pages run from 0 to the book's last, the first no later than the last",
            Self::Overlaps => "another paper sitting covers that time",
            Self::NoBook => "no such paper book",
            Self::NoSitting => "no such paper sitting",
            Self::Unread => "a reading is finished once a sitting in it is logged",
            Self::Unfinished => "a reading is restarted once it is finished",
            Self::NoWords => "a highlight needs its words",
            Self::NoHighlight => "no such paper highlight",
            Self::KindleFinished => "the Kindle finished this reading, and restarts it",
            Self::NoKindleBook => "no such Kindle book",
            Self::Joined => "a paper book is joined to that book already",
        })
    }
}

impl std::error::Error for Refusal {}

/// `instant`: `stamp`, a `YYYY-MM-DDTHH:MM:SS` instant, in seconds from the day [`date`] counts
/// from; `None` for any other text.
pub fn instant(stamp: &str) -> Option<i64> {
    let b = stamp.as_bytes();
    let digits = [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18];
    let shaped = b.len() == 19
        && (b[4], b[7], b[10], b[13], b[16]) == (b'-', b'-', b'T', b':', b':')
        && digits.iter().all(|&at| b[at].is_ascii_digit());
    if !shaped {
        return None;
    }
    let day = date::parse_day(&stamp[..10])?;
    let n = |at: usize| stamp[at..at + 2].parse::<i64>().unwrap_or(0);
    let (h, m, s) = (n(11), n(14), n(17));
    (h < 24 && m < 60 && s < 60).then_some(day * DAY_SECS + h * 3600 + m * 60 + s)
}

/// `stamp`: [`instant`]'s seconds as the instant they state.
fn stamp(at: i64) -> String {
    date::stamp(at.div_euclid(DAY_SECS), at.rem_euclid(DAY_SECS))
}

/// `extent`: the extent the book added at `added` draws at: [`PAPER_FROM`] and `added` in seconds;
/// `None` where `added` is no instant.
pub fn extent(added: &str) -> Option<i64> {
    instant(added).map(|at| PAPER_FROM + at)
}

/// `digits`: `stamp`, a `YYYY-MM-DDTHH:MM:SS` instant, without its punctuation:
/// `20261126T154512`.
fn digits(stamp: &str) -> String {
    stamp.chars().filter(char::is_ascii_alphanumeric).collect()
}

/// `stamped`: whether `text` is what [`digits`] makes of an instant: eight digits, `T`, six digits.
fn stamped(text: &[u8]) -> bool {
    text.len() == 15
        && text.iter().enumerate().all(|(at, c)| match at {
            8 => *c == b'T',
            _ => c.is_ascii_digit(),
        })
}

/// `key`: the key the book added at `added` draws under: [`KEY_PREFIX`] and `added`'s digits,
/// `paper-20261126T154512`.
pub fn key(added: &str) -> String {
    format!("{KEY_PREFIX}{}", digits(added))
}

/// `is_paper`: whether `key` is one [`key`] makes, alone or with the `@` and number a desktop marks
/// one Kindle's keys with among several; a Kindle book a sidecar alone names takes its file's name
/// as its key, the prefix alone proving nothing.
pub fn is_paper(key: &str) -> bool {
    let Some(rest) = key.strip_prefix(KEY_PREFIX).map(str::as_bytes) else {
        return false;
    };
    let (stamp, mark) = rest.split_at(rest.len().min(15));
    let marked = match mark.split_first() {
        None => true,
        Some((b'@', n)) => !n.is_empty() && n.iter().all(u8::is_ascii_digit),
        Some(_) => false,
    };
    stamped(stamp) && marked
}

/// `COVER_PREFIX`: what a paper cover's file name opens with.
const COVER_PREFIX: &str = "paper_";

/// `cover_name`: the file a cover set at `at` on the book added at `added` takes under
/// `covers::COVERS_DIR`: `paper_20261126T154512_20261127T090000.jpg`, a name each time one is
/// set, no cache holding the picture it replaced.
pub fn cover_name(added: &str, at: &str) -> String {
    format!("{COVER_PREFIX}{}_{}.jpg", digits(added), digits(at))
}

/// `is_cover`: whether `name` is a file name [`cover_name`] makes.
pub fn is_cover(name: &str) -> bool {
    let Some(rest) = name
        .strip_prefix(COVER_PREFIX)
        .and_then(|r| r.strip_suffix(".jpg"))
        .map(str::as_bytes)
    else {
        return false;
    };
    rest.len() == 31 && rest[15] == b'_' && stamped(&rest[..15]) && stamped(&rest[16..])
}

/// `on_the_kindle`: where the cover named `name` sits on the Kindle, what a `p` row's `cover`
/// states.
pub fn on_the_kindle(name: &str) -> String {
    std::path::Path::new(crate::record::RECORD_DIR)
        .join(crate::covers::COVERS_DIR)
        .join(name)
        .to_string_lossy()
        .into_owned()
}

/// `state`: the word a row states whether it stands in.
fn state(deleted: bool) -> &'static str {
    match deleted {
        true => "deleted",
        false => "live",
    }
}

/// `write_book`: a `p` row, its `finished` and `restarted` fields only where either or `copy_of`
/// is set, and `copy_of` only where it is.
pub(crate) fn write_book(out: &mut String, b: &PaperBook) {
    let _ = write!(
        out,
        "{BOOK_ROW}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        b.added,
        b.edited,
        state(b.deleted),
        b.pages,
        escaped(&b.title),
        escaped(&b.author),
        escaped(&b.language),
        escaped(&b.cover),
    );
    if b.finished || !b.restarted.is_empty() || !b.copy_of.is_empty() {
        let _ = write!(out, "\t{}\t{}", u8::from(b.finished), b.restarted.join(";"));
    }
    if !b.copy_of.is_empty() {
        let _ = write!(out, "\t{}", escaped(&b.copy_of));
    }
    out.push('\n');
}

/// `read_book`: a `p` row's fields past the first as a [`PaperBook`], `None` where it names no
/// instant.
pub(crate) fn read_book<'a>(f: &mut impl Iterator<Item = &'a str>) -> Option<PaperBook> {
    let mut next = || f.next().unwrap_or_default();
    let added = next().trim().to_string();
    instant(&added)?;
    let edited = next().trim().to_string();
    let deleted = next().trim() == "deleted";
    let pages = next().trim().parse().unwrap_or(0);
    let title = unescaped(next());
    let author = unescaped(next());
    let language = unescaped(next());
    let cover = unescaped(next());
    let finished = next().trim() == "1";
    let mut restarted: Vec<String> = next()
        .split(';')
        .map(str::trim)
        .filter(|at| instant(at).is_some())
        .map(String::from)
        .collect();
    restarted.sort();
    restarted.dedup();
    let copy_of = unescaped(next()).trim().to_string();
    Some(PaperBook {
        edited: match edited.is_empty() {
            true => added.clone(),
            false => edited,
        },
        added,
        deleted,
        pages,
        title,
        author,
        language,
        cover,
        finished,
        restarted,
        copy_of,
    })
}

/// `write_sitting`: a `q` row.
pub(crate) fn write_sitting(out: &mut String, s: &PaperSitting) {
    let _ = writeln!(
        out,
        "{SITTING_ROW}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        s.logged,
        s.edited,
        state(s.deleted),
        s.book,
        s.from,
        s.to,
        s.from_page,
        s.to_page,
    );
}

/// `read_sitting`: a `q` row's fields past the first as a [`PaperSitting`], `None` where it names
/// no instant it was logged at or no book.
pub(crate) fn read_sitting<'a>(f: &mut impl Iterator<Item = &'a str>) -> Option<PaperSitting> {
    let mut next = || f.next().unwrap_or_default();
    let logged = next().trim().to_string();
    instant(&logged)?;
    let edited = next().trim().to_string();
    let deleted = next().trim() == "deleted";
    let book = next().trim().to_string();
    instant(&book)?;
    let from = next().trim().to_string();
    let to = next().trim().to_string();
    let from_page = next().trim().parse().unwrap_or(0);
    let to_page = next().trim().parse().unwrap_or(0);
    Some(PaperSitting {
        edited: match edited.is_empty() {
            true => logged.clone(),
            false => edited,
        },
        logged,
        deleted,
        book,
        from,
        to,
        from_page,
        to_page,
    })
}

/// `write_highlight`: an `h` row.
pub(crate) fn write_highlight(out: &mut String, h: &PaperHighlight) {
    let _ = writeln!(
        out,
        "{HIGHLIGHT_ROW}\t{}\t{}\t{}\t{}\t{}\t{}",
        h.made,
        h.edited,
        state(h.deleted),
        h.book,
        escaped(&h.page),
        escaped(&h.words),
    );
}

/// `read_highlight`: an `h` row's fields past the first as a [`PaperHighlight`], `None` where it
/// names no instant it was made at or no book.
pub(crate) fn read_highlight<'a>(f: &mut impl Iterator<Item = &'a str>) -> Option<PaperHighlight> {
    let mut next = || f.next().unwrap_or_default();
    let made = next().trim().to_string();
    instant(&made)?;
    let edited = next().trim().to_string();
    let deleted = next().trim() == "deleted";
    let book = next().trim().to_string();
    instant(&book)?;
    let page = unescaped(next());
    let words = unescaped(next());
    Some(PaperHighlight {
        edited: match edited.is_empty() {
            true => made.clone(),
            false => edited,
        },
        made,
        deleted,
        book,
        page,
        words,
    })
}

/// `owns`: whether `line` is a `p`, `q` or `h` row this build reads, which `written::splice`
/// replaces; any other it keeps as it stands.
pub(crate) fn owns(line: &str) -> bool {
    let mut f = line.split('\t');
    match f.next() {
        Some(BOOK_ROW) => read_book(&mut f).is_some(),
        Some(SITTING_ROW) => read_sitting(&mut f).is_some(),
        Some(HIGHLIGHT_ROW) => read_highlight(&mut f).is_some(),
        _ => false,
    }
}

/// `take_rows` takes `fresh` into `held` by the moment `name` answers, adding one `held` lacks and
/// standing the later `edited` of two copies, and answers whether anything moved.
fn take_rows<T: Clone>(
    held: &mut Vec<T>,
    fresh: &[T],
    name: impl Fn(&T) -> &str,
    edited: impl Fn(&T) -> &str,
) -> bool {
    let mut moved = false;
    for row in fresh {
        match held.iter_mut().find(|h| name(h) == name(row)) {
            Some(h) if edited(row) > edited(h) => {
                *h = row.clone();
                moved = true;
            }
            Some(_) => {}
            None => {
                held.push(row.clone());
                moved = true;
            }
        }
    }
    moved
}

/// `stored`: `share` to the six places a row holds a share to.
fn stored(share: f64) -> f64 {
    (share * 1e6).round() / 1e6
}

/// `left`: the seconds left as a sitting closes at `percent`, `spent` seconds having covered
/// `share` of the book, as `BookStat::time_left` projects them; `None` where nothing is covered,
/// or `percent` stands where that projects none.
fn left(spent: i64, share: f64, percent: f64) -> Option<i64> {
    if !(0.5..FINISHED_PERCENT).contains(&percent) || share <= 0.0 || spent <= 0 {
        return None;
    }
    let ahead = (100.0 - percent) / 100.0;
    Some((spent as f64 * ahead / share) as i64)
}

/// `began`: the day the reading after the boundary `at` opens on, as `Book::restarted_on` states
/// one: the day the first sitting of `opens`, ascending, opening at or after `at` opens, or the
/// day after `at`'s.
fn began(at: i64, opens: &[i64]) -> i64 {
    opens
        .iter()
        .find(|from| **from >= at)
        .map_or(at.div_euclid(DAY_SECS) + 1, |from| {
            from.div_euclid(DAY_SECS)
        })
}

/// `drawn`: `book` as a [`Book`] and `read` as its [`Sitting`]s cut at midnight, pages shared by
/// the clock, `None` for no extent: where the newest sitting left it, finished as [`Standing`]
/// says, restarted on [`began`]'s days; joined to `kindle`, as that book, over both kinds.
fn drawn(
    book: &PaperBook,
    read: &[&PaperSitting],
    kindle: Option<(&Book, &Kindle)>,
) -> Option<(Book, Vec<Sitting>)> {
    let extent = match kindle {
        Some((joined, _)) => joined.extent,
        None => extent(&book.added)?,
    };
    let key = key(&book.added);
    let pages = book.pages;
    let mut sittings = Vec::new();
    let mut percent = book.as_book().percent;
    // `spent` and `share`: the seconds of every part laid that covered a page, and the share of the
    // book they covered, which the time left is projected off.
    let (mut spent, mut share) = (0_i64, 0.0_f64);
    for s in read {
        let Some((from, to)) = s.span() else {
            continue;
        };
        let turned = (s.to_page - s.from_page).max(0);
        let at = |t: i64| turned as f64 * (t - from) as f64 / (to - from) as f64;
        let mut start = from;
        while start < to {
            let midnight = (start.div_euclid(DAY_SECS) + 1) * DAY_SECS;
            let end = to.min(midnight);
            let (opened, closed) = (at(start), at(end));
            let seconds = end - start;
            let mut part = Sitting {
                started_at: stamp(start),
                ended_at: stamp(end.min(midnight - 1)),
                end_position: extent,
                seconds,
                page_turns: closed.round() as i64 - opened.round() as i64,
                measure: Measure::Counted,
                asin: Some(key.clone()),
                paged_seconds: seconds,
                ..Sitting::default()
            };
            if pages > 0 {
                let of = |page: f64| ((s.from_page as f64 + page) / pages as f64).clamp(0.0, 1.0);
                let covered = stored(of(closed) - of(opened));
                part.progress = Some(stored(of(closed)));
                part.stretches = vec![Stretch {
                    from: of(opened),
                    to: of(closed),
                }];
                part.covered = covered;
                percent = stored(of(closed) * 100.0);
                if covered > 0.0 {
                    spent += seconds;
                    share += covered;
                }
                part.time_left = left(spent, share, percent);
            }
            sittings.push(part);
            start = end;
        }
    }
    let joined = kindle.map(|(_, k)| k);
    let reading = in_reading(book, read, joined);
    let standing = standing(book, &reading, joined);
    if !reading.iter().any(|s| s.span().is_some()) {
        percent = book.as_book().percent;
    }
    let mut opens: Vec<i64> = read
        .iter()
        .filter_map(|s| s.span())
        .map(|(o, _)| o)
        .collect();
    opens.extend(joined.iter().flat_map(|k| k.spans.iter().map(|(o, _)| *o)));
    opens.sort_unstable();
    let mut restarted_on: Vec<i64> = book
        .restarted
        .iter()
        .filter_map(|at| instant(at))
        .map(|at| began(at, &opens))
        .collect();
    let Some((own, kindle)) = kindle else {
        let book = Book {
            percent,
            finished: standing.finished(),
            restarted_on,
            ..book.as_book()
        };
        return Some((book, sittings));
    };
    // `restarted_on`: each reading either book set aside, the Kindle's Restart of a joined book
    // banking its reading on the paper book alone.
    restarted_on.extend(&kindle.restarted_on);
    restarted_on.sort_unstable();
    // `percent`: the paper's where a paper sitting of the reading closed last, the Kindle's own
    // where one of its sittings did, 0 for a reading the paper book set aside with nothing read
    // since, and the Kindle's own before any sitting.
    let on_paper_from = book.restarted.iter().filter_map(|at| instant(at)).max();
    let on_kindle_from = kindle.restarted_on.iter().max().map(|day| day * DAY_SECS);
    let on_paper = reading
        .iter()
        .filter_map(|s| s.span())
        .map(|(_, c)| c)
        .max();
    let on_kindle = kindle.closed(on_paper_from.max(on_kindle_from));
    let percent = match (on_paper, on_kindle) {
        (Some(paper), Some(at)) if at >= paper => own.percent,
        (Some(_), _) => percent,
        (None, Some(_)) => own.percent,
        (None, None) if on_paper_from > on_kindle_from => 0.0,
        (None, None) => own.percent,
    };
    let book = Book {
        percent,
        finished: standing.finished(),
        restarted_on,
        through_on_paper: standing.read_through,
        ..own.clone()
    };
    Some((book, sittings))
}

impl Record {
    /// `take_paper` takes `other`'s `p`, `q` and `h` rows as [`Record::take_written`] takes notes,
    /// answering whether anything moved.
    pub(crate) fn take_paper(&mut self, other: &Record) -> bool {
        let books = take_rows(
            &mut self.paper_books,
            &other.paper_books,
            |b| b.added.as_str(),
            |b| b.edited.as_str(),
        );
        let sittings = take_rows(
            &mut self.paper_sittings,
            &other.paper_sittings,
            |s| s.logged.as_str(),
            |s| s.edited.as_str(),
        );
        let highlights = take_rows(
            &mut self.paper_highlights,
            &other.paper_highlights,
            |h| h.made.as_str(),
            |h| h.edited.as_str(),
        );
        books || sittings || highlights
    }

    /// `sort_paper` orders the `p`, `q` and `h` rows by the moment that names each, one row each,
    /// the later `edited` of two copies standing.
    pub(crate) fn sort_paper(&mut self) {
        self.paper_books
            .sort_by(|a, b| (&a.added, Reverse(&a.edited)).cmp(&(&b.added, Reverse(&b.edited))));
        self.paper_books.dedup_by(|a, b| a.added == b.added);
        self.paper_sittings
            .sort_by(|a, b| (&a.logged, Reverse(&a.edited)).cmp(&(&b.logged, Reverse(&b.edited))));
        self.paper_sittings.dedup_by(|a, b| a.logged == b.logged);
        self.paper_highlights
            .sort_by(|a, b| (&a.made, Reverse(&a.edited)).cmp(&(&b.made, Reverse(&b.edited))));
        self.paper_highlights.dedup_by(|a, b| a.made == b.made);
    }

    /// `lay_paper` takes the `p`, `q` and `h` rows out and lays each paper book standing in as a
    /// [`Book`], its sittings as [`Sitting`]s and its passages as [`Highlight`]s, sorted as loaded;
    /// one joined to a Kindle book the record holds lays in as that book, its notes keyed to it.
    pub(crate) fn lay_paper(&mut self) {
        let none = self.paper_books.is_empty()
            && self.paper_sittings.is_empty()
            && self.paper_highlights.is_empty();
        if none {
            return;
        }
        let mut laid: Vec<(Option<usize>, Book, Vec<Sitting>)> = Vec::new();
        // `rekeyed`: each joined paper book's key, and the key and extent of its Kindle book.
        let mut rekeyed: Vec<(String, String, i64)> = Vec::new();
        for book in self.paper_books.iter().filter(|b| !b.deleted) {
            let read = self.paper_sittings_of(&book.added);
            let kindle = self.kindle_of(book);
            let joined = kindle.as_ref().map(|k| (&self.books[k.slot], k));
            let Some((drawn, sittings)) = drawn(book, &read, joined) else {
                continue;
            };
            if let Some(k) = &kindle {
                rekeyed.push((book.key(), drawn.cde_key.clone(), drawn.extent));
                laid.push((Some(k.slot), drawn, sittings));
            } else {
                laid.push((None, drawn, sittings));
            }
        }
        let passages: Vec<Highlight> = self
            .paper_highlights
            .iter()
            .filter(|h| !h.deleted)
            .filter_map(|h| {
                let book = self.paper_book(&h.book)?;
                let at = rekeyed
                    .iter()
                    .find(|(key, _, _)| *key == book.key())
                    .map(|(_, _, extent)| *extent);
                let mut passage = h.as_highlight(book);
                passage.extent = at.unwrap_or(passage.extent);
                Some(passage)
            })
            .collect();
        for note in &mut self.notes {
            if let Some((_, key, extent)) = rekeyed.iter().find(|(paper, _, _)| *paper == note.key)
            {
                note.key.clone_from(key);
                note.extent = *extent;
            }
        }
        self.paper_books.clear();
        self.paper_sittings.clear();
        self.paper_highlights.clear();
        for (slot, book, sittings) in laid {
            match slot {
                Some(slot) => self.books[slot] = book,
                None => self.books.push(book),
            }
            self.sittings.extend(sittings);
        }
        self.highlights.extend(passages);
        self.sort();
    }

    /// `kindle_of`: the Kindle book `book` is joined to, where the record holds it as a book with
    /// an extent, with what it brings to the reading.
    pub fn kindle_of(&self, book: &PaperBook) -> Option<Kindle> {
        let slot = self.joinable(&book.copy_of)?;
        let own = &self.books[slot];
        let mut spans: Vec<(i64, i64)> = self
            .sittings
            .iter()
            .filter(|s| {
                self.slot_for(self.extent_of(s.end_position), s.asin.as_deref()) == Some(slot)
            })
            .filter_map(|s| Some((instant(&s.started_at)?, instant(&s.ended_at)?)))
            .collect();
        spans.sort_unstable();
        Some(Kindle {
            slot,
            restarted_on: own.restarted_on.clone(),
            finished: own.finished,
            percent: own.percent,
            spans,
        })
    }

    /// `joinable`: where the Kindle book `key` names sits in [`Record::books`], a book with an
    /// extent that no paper row laid in.
    fn joinable(&self, key: &str) -> Option<usize> {
        if key.is_empty() {
            return None;
        }
        self.books
            .iter()
            .position(|b| b.cde_key == key && b.extent != 0 && !b.is_paper() && b.is_book())
    }

    /// `joined`: whether `book` draws as the Kindle book it is joined to, the record holding that
    /// book.
    pub fn joined(&self, book: &PaperBook) -> bool {
        self.joinable(&book.copy_of).is_some()
    }

    /// `can_copy`: whether the Kindle book `key` names can take a paper book joined to it: a book
    /// with an extent, none joined yet.
    pub fn can_copy(&self, key: &str) -> bool {
        self.joinable(key).is_some() && self.paper_copy_of(key).is_none()
    }

    /// `paper_copy_of`: the paper book standing that is joined to the Kindle book `key` names.
    pub fn paper_copy_of(&self, key: &str) -> Option<&PaperBook> {
        self.paper_books
            .iter()
            .find(|b| !b.deleted && !key.is_empty() && b.copy_of == key)
    }

    /// `paper_book`: the paper book standing that was added at `added`.
    pub fn paper_book(&self, added: &str) -> Option<&PaperBook> {
        self.paper_books
            .iter()
            .find(|b| !b.deleted && b.added == added)
    }

    /// `paper_keyed`: the paper book standing that `key` names, [`key`] of its `added`.
    pub fn paper_keyed(&self, key: &str) -> Option<&PaperBook> {
        self.paper_books
            .iter()
            .find(|b| !b.deleted && b.key() == key)
    }

    /// `paper_sittings_of`: the sittings standing in the book added at `added`, in the order read.
    pub fn paper_sittings_of(&self, added: &str) -> Vec<&PaperSitting> {
        let mut out: Vec<&PaperSitting> = self
            .paper_sittings
            .iter()
            .filter(|s| !s.deleted && s.book == added)
            .collect();
        out.sort_by(|a, b| (&a.from, &a.to, &a.logged).cmp(&(&b.from, &b.to, &b.logged)));
        out
    }

    /// `paper_reading`: the sittings of the reading the book added at `added` stands in, in the
    /// order read.
    pub fn paper_reading(&self, added: &str) -> Vec<&PaperSitting> {
        let Some(book) = self.paper_book(added) else {
            return Vec::new();
        };
        in_reading(
            book,
            &self.paper_sittings_of(added),
            self.kindle_of(book).as_ref(),
        )
    }

    /// `paper_standing`: the [`Standing`] of the reading the book added at `added` stands in.
    pub fn paper_standing(&self, added: &str) -> Option<Standing> {
        let book = self.paper_book(added)?;
        let kindle = self.kindle_of(book);
        let reading = in_reading(book, &self.paper_sittings_of(added), kindle.as_ref());
        Some(standing(book, &reading, kindle.as_ref()))
    }

    /// `bookmark`: where the book added at `added` was put down: the page the last sitting of its
    /// reading standing closed on, 0 before any; joined to a Kindle book whose own sitting of the
    /// reading closed later, that book's percent of the pages.
    pub fn bookmark(&self, added: &str) -> i64 {
        let Some(book) = self.paper_book(added) else {
            return 0;
        };
        let kindle = self.kindle_of(book);
        let reading = in_reading(book, &self.paper_sittings_of(added), kindle.as_ref());
        let on_paper = reading
            .last()
            .map(|s| (s.span().map(|(_, c)| c), s.to_page));
        let on_kindle = kindle
            .as_ref()
            .filter(|k| k.percent >= 0.0)
            .and_then(|k| Some((k.closed(opens_from(book, Some(k)))?, k.percent)));
        match (on_paper, on_kindle) {
            (Some((closed, _)), Some((at, percent))) if closed.is_none_or(|c| at > c) => {
                (percent / 100.0 * book.pages as f64).round() as i64
            }
            (None, Some((_, percent))) => (percent / 100.0 * book.pages as f64).round() as i64,
            (Some((_, page)), _) => page,
            (None, None) => 0,
        }
    }

    /// `mark_paper` sets the mark on the reading the book added at `added` stands in, or takes it
    /// off, as of `now`; [`Refusal::Unread`] for a mark on a reading holding no sitting.
    pub fn mark_paper(&mut self, added: &str, finished: bool, now: &str) -> Result<(), Refusal> {
        let standing = self.paper_standing(added).ok_or(Refusal::NoBook)?;
        if finished && standing.sittings == 0 {
            return Err(Refusal::Unread);
        }
        let book = self.live_paper_book(added)?;
        book.finished = finished;
        book.edited = after(&book.edited, now);
        Ok(())
    }

    /// `restart_paper` sets the reading of the book added at `added` aside as of `now`, where its
    /// newest sitting of either kind closed, its mark off; [`Refusal::Unfinished`] short of
    /// [`Standing::finished`], [`Refusal::KindleFinished`] for a reading the Kindle finished.
    pub fn restart_paper(&mut self, added: &str, now: &str) -> Result<(), Refusal> {
        let standing = self.paper_standing(added).ok_or(Refusal::NoBook)?;
        if standing.kindle {
            return Err(Refusal::KindleFinished);
        }
        let closed = self.reading_closed(added);
        let Some(closed) = closed.filter(|_| standing.finished()) else {
            return Err(Refusal::Unfinished);
        };
        let book = self.live_paper_book(added)?;
        book.restarted.push(stamp(closed));
        book.restarted.sort();
        book.finished = false;
        book.edited = after(&book.edited, now);
        Ok(())
    }

    /// `reading_closed`: the instant the newest sitting of either kind in the reading the book
    /// added at `added` stands in closed, `None` before one.
    fn reading_closed(&self, added: &str) -> Option<i64> {
        let book = self.paper_book(added)?;
        let kindle = self.kindle_of(book);
        let reading = in_reading(book, &self.paper_sittings_of(added), kindle.as_ref());
        let on_paper = reading
            .iter()
            .filter_map(|s| s.span())
            .map(|(_, c)| c)
            .max();
        let on_kindle = kindle
            .as_ref()
            .and_then(|k| k.closed(opens_from(book, Some(k))));
        on_paper.max(on_kindle)
    }

    /// `copy_on_paper` holds a new paper book of `pages` joined to the Kindle book `key` names, its
    /// names and language that book's as its `d` rows set them, added at `at` or a second on where
    /// another holds it; `copy_on_paper` answers the moment that names it.
    pub fn copy_on_paper(&mut self, key: &str, pages: i64, at: &str) -> Result<String, Refusal> {
        if pages < 1 {
            return Err(Refusal::NoPages);
        }
        let slot = self.joinable(key).ok_or(Refusal::NoKindleBook)?;
        if self.paper_copy_of(key).is_some() {
            return Err(Refusal::Joined);
        }
        let own = &self.books[slot];
        let set = crate::metadata::Set::of(&self.metadata, key, own.extent);
        let title = set.title.unwrap_or_else(|| own.title.clone());
        let title = match title.trim().is_empty() {
            true => key.to_string(),
            false => title,
        };
        let author = set.authors.unwrap_or_else(|| own.author.clone());
        let language = crate::metadata::names::codes(&set.tags)
            .first()
            .map_or_else(|| own.language.clone(), |code| (*code).to_string());
        let added = self.add_paper_book(&title, &author, &language, pages, at)?;
        let book = self.live_paper_book(&added)?;
        book.copy_of = key.to_string();
        Ok(added)
    }

    /// `join_paper` joins the paper book added at `added` to the Kindle book `key` names, as of
    /// `now`, its sittings, passages and notes drawn as that book's; its mark comes off where the
    /// reading the two then share holds no sitting.
    pub fn join_paper(&mut self, added: &str, key: &str, now: &str) -> Result<(), Refusal> {
        let held = self.paper_book(added).ok_or(Refusal::NoBook)?;
        self.joinable(key).ok_or(Refusal::NoKindleBook)?;
        if !held.copy_of.is_empty() || self.paper_copy_of(key).is_some() {
            return Err(Refusal::Joined);
        }
        let book = self.live_paper_book(added)?;
        book.copy_of = key.to_string();
        book.edited = after(&book.edited, now);
        let standing = self.paper_standing(added).ok_or(Refusal::NoBook)?;
        if standing.marked && standing.sittings == 0 {
            self.live_paper_book(added)?.finished = false;
        }
        Ok(())
    }

    /// `separate_paper` parts the paper book added at `added` from the Kindle book it is joined to,
    /// as of `now`: it draws as a book of its own again, its sittings, passages and the notes
    /// written on it with it.
    pub fn separate_paper(&mut self, added: &str, now: &str) -> Result<(), Refusal> {
        let book = self.live_paper_book(added)?;
        if book.copy_of.is_empty() {
            return Ok(());
        }
        book.copy_of.clear();
        book.edited = after(&book.edited, now);
        Ok(())
    }

    /// `set_copy_aside`: the Kindle's Restart on the book `key` names, as of `now`: a finished
    /// reading it shares with a paper book set aside there where either kind last closed (else at
    /// `now`), both marks off, [`Record::restart`] banking no day; whether it set one aside.
    pub fn set_copy_aside(&mut self, key: &str, now: &str) -> bool {
        let Some(added) = self.paper_copy_of(key).map(|b| b.added.clone()) else {
            return false;
        };
        let Some(slot) = self.joinable(key) else {
            return false;
        };
        if !self.paper_standing(&added).is_some_and(|s| s.finished()) {
            return false;
        }
        let Some(closed) = self.reading_closed(&added).or_else(|| instant(now)) else {
            return false;
        };
        let Ok(book) = self.live_paper_book(&added) else {
            return false;
        };
        book.restarted.push(stamp(closed));
        book.restarted.sort();
        book.finished = false;
        book.edited = after(&book.edited, now);
        self.books[slot].finished = false;
        true
    }

    /// `unmark_copy`: the Kindle's Mark as Unfinished reaching the paper book joined to the Kindle
    /// book `key` names, as of `now`: its mark comes off. `unmark_copy` answers whether it was on.
    pub fn unmark_copy(&mut self, key: &str, now: &str) -> bool {
        let Some(added) = self.paper_copy_of(key).map(|b| b.added.clone()) else {
            return false;
        };
        let Ok(book) = self.live_paper_book(&added) else {
            return false;
        };
        if !book.finished {
            return false;
        }
        book.finished = false;
        book.edited = after(&book.edited, now);
        true
    }

    /// `add_paper_book` holds a new paper book, added at `at`, moved a second on while another book
    /// holds the same moment. `add_paper_book` answers the moment that names it.
    pub fn add_paper_book(
        &mut self,
        title: &str,
        author: &str,
        language: &str,
        pages: i64,
        at: &str,
    ) -> Result<String, Refusal> {
        if title.trim().is_empty() {
            return Err(Refusal::Untitled);
        }
        if pages < 1 {
            return Err(Refusal::NoPages);
        }
        instant(at).ok_or(Refusal::NotAnInstant)?;
        let mut added = at.to_string();
        while self.paper_books.iter().any(|b| b.added == added) {
            added = later(&added);
        }
        self.paper_books.push(PaperBook {
            added: added.clone(),
            edited: added.clone(),
            deleted: false,
            pages,
            title: title.trim().to_string(),
            author: author.trim().to_string(),
            language: language.trim().to_string(),
            cover: String::new(),
            finished: false,
            restarted: Vec::new(),
            copy_of: String::new(),
        });
        self.sort_paper();
        Ok(added)
    }

    /// `set_paper_pages` sets the pages of the book added at `added`, as of `now`; no fewer than
    /// the furthest page a sitting reached.
    pub fn set_paper_pages(&mut self, added: &str, pages: i64, now: &str) -> Result<(), Refusal> {
        if pages < 1 {
            return Err(Refusal::NoPages);
        }
        self.paper_book(added).ok_or(Refusal::NoBook)?;
        let furthest = self
            .paper_sittings_of(added)
            .iter()
            .map(|s| s.to_page.max(s.from_page))
            .max()
            .unwrap_or(0);
        if pages < furthest {
            return Err(Refusal::UnderLogged);
        }
        let book = self.live_paper_book(added)?;
        book.pages = pages;
        book.edited = after(&book.edited, now);
        Ok(())
    }

    /// `set_paper_cover` names a new cover on the book added at `added` as of `now`, its row
    /// stating where it sits on the Kindle ([`on_the_kindle`]) under the name [`cover_name`] makes
    /// of the moment the row takes, and answers that name, the file the picture is written to.
    pub fn set_paper_cover(&mut self, added: &str, now: &str) -> Result<String, Refusal> {
        let book = self.live_paper_book(added)?;
        let at = after(&book.edited, now);
        let name = cover_name(added, &at);
        book.cover = on_the_kindle(&name);
        book.edited = at;
        Ok(name)
    }

    /// `take_paper_cover` takes the cover off the book added at `added`, as of `now`; its file
    /// stays where it is, drawn nowhere.
    pub fn take_paper_cover(&mut self, added: &str, now: &str) -> Result<(), Refusal> {
        let book = self.live_paper_book(added)?;
        book.cover = String::new();
        book.edited = after(&book.edited, now);
        Ok(())
    }

    /// `delete_paper_book` deletes the book added at `added`, every sitting in it, every passage
    /// typed from it and every note on it, as of `now`: their rows stand, drawn nowhere.
    pub fn delete_paper_book(&mut self, added: &str, now: &str) -> Result<(), Refusal> {
        let book = self.live_paper_book(added)?;
        book.deleted = true;
        book.edited = after(&book.edited, now);
        let drawn = book.as_book();
        for s in self
            .paper_sittings
            .iter_mut()
            .filter(|s| !s.deleted && s.book == added)
        {
            s.deleted = true;
            s.edited = after(&s.edited, now);
        }
        for h in self
            .paper_highlights
            .iter_mut()
            .filter(|h| !h.deleted && h.book == added)
        {
            h.deleted = true;
            h.edited = after(&h.edited, now);
        }
        self.delete_notes(|n| n.names(&drawn), now);
        Ok(())
    }

    /// `paper_journal`: how many passages typed from the book added at `added`, and notes on it,
    /// stand.
    pub fn paper_journal(&self, added: &str) -> usize {
        let Some(book) = self.paper_book(added) else {
            return 0;
        };
        let drawn = book.as_book();
        let passages = self
            .paper_highlights
            .iter()
            .filter(|h| !h.deleted && h.book == added)
            .count();
        passages
            + self
                .notes
                .iter()
                .filter(|n| !n.deleted && n.names(&drawn))
                .count()
    }

    /// `paper_highlight`: the passage standing that was made at `made`, in a paper book standing.
    pub fn paper_highlight(&self, made: &str) -> Option<&PaperHighlight> {
        self.paper_highlights
            .iter()
            .find(|h| !h.deleted && h.made == made && self.paper_book(&h.book).is_some())
    }

    /// `paper_passage`: the passage standing that `id` names, as the [`Highlight`] it draws as, and
    /// the book it was typed from.
    pub fn paper_passage(&self, id: &HighlightId) -> Option<(Highlight, &PaperBook)> {
        let passage = self.paper_highlight(&id.at)?;
        let book = self.paper_book(&passage.book)?;
        let drawn = passage.as_highlight(book);
        id.names(&drawn).then_some((drawn, book))
    }

    /// `notes_on_paper_highlight`: how many notes standing are written on the passage made at
    /// `made`.
    pub fn notes_on_paper_highlight(&self, made: &str) -> usize {
        let Some(id) = self.paper_highlight_id(made) else {
            return 0;
        };
        self.notes
            .iter()
            .filter(|n| !n.deleted && n.on.as_ref().is_some_and(|on| on.id == id))
            .count()
    }

    /// `paper_highlight_id`: the identity the passage made at `made` draws under.
    fn paper_highlight_id(&self, made: &str) -> Option<HighlightId> {
        let passage = self.paper_highlight(made)?;
        let book = self.paper_book(&passage.book)?;
        Some(HighlightId::of(&passage.as_highlight(book)))
    }

    /// `add_paper_highlight` holds `words`, a passage of the book added at `book` printed on
    /// `page`, made at `now`, moved a second on while another passage holds the same moment.
    /// `add_paper_highlight` answers the moment that names it.
    pub fn add_paper_highlight(
        &mut self,
        book: &str,
        page: &str,
        words: &str,
        now: &str,
    ) -> Result<String, Refusal> {
        self.paper_book(book).ok_or(Refusal::NoBook)?;
        if words.trim().is_empty() {
            return Err(Refusal::NoWords);
        }
        instant(now).ok_or(Refusal::NotAnInstant)?;
        let mut made = now.to_string();
        while self.paper_highlights.iter().any(|h| h.made == made) {
            made = later(&made);
        }
        self.paper_highlights.push(PaperHighlight {
            made: made.clone(),
            edited: made.clone(),
            deleted: false,
            book: book.to_string(),
            page: page.trim().to_string(),
            words: words.trim().to_string(),
        });
        self.sort_paper();
        Ok(made)
    }

    /// `edit_paper_highlight` sets the page and words of the passage made at `made`, as of `now`.
    pub fn edit_paper_highlight(
        &mut self,
        made: &str,
        page: &str,
        words: &str,
        now: &str,
    ) -> Result<(), Refusal> {
        if words.trim().is_empty() {
            return Err(Refusal::NoWords);
        }
        let passage = self.live_paper_highlight(made)?;
        passage.page = page.trim().to_string();
        passage.words = words.trim().to_string();
        passage.edited = after(&passage.edited, now);
        Ok(())
    }

    /// `delete_paper_highlight` deletes the passage made at `made` and every note written on it,
    /// as of `now`: their rows stand, drawn nowhere.
    pub fn delete_paper_highlight(&mut self, made: &str, now: &str) -> Result<(), Refusal> {
        let id = self.paper_highlight_id(made).ok_or(Refusal::NoHighlight)?;
        let passage = self.live_paper_highlight(made)?;
        passage.deleted = true;
        passage.edited = after(&passage.edited, now);
        self.delete_notes(|n| n.on.as_ref().is_some_and(|on| on.id == id), now);
        Ok(())
    }

    /// `log_paper_sitting` holds a sitting in the book added at `book`, from `from` to `to` and
    /// from page `from_page` to `to_page`, logged at `now`, moved a second on while another sitting
    /// holds the same moment. `log_paper_sitting` answers the moment that names it.
    pub fn log_paper_sitting(
        &mut self,
        book: &str,
        (from, to): (&str, &str),
        (from_page, to_page): (i64, i64),
        now: &str,
    ) -> Result<String, Refusal> {
        // `logged` is free before `admits` sets aside the sitting it names.
        let mut logged = now.to_string();
        while self.paper_sittings.iter().any(|s| s.logged == logged) {
            logged = later(&logged);
        }
        let fresh = PaperSitting {
            logged: logged.clone(),
            edited: logged.clone(),
            deleted: false,
            book: book.to_string(),
            from: from.to_string(),
            to: to.to_string(),
            from_page,
            to_page,
        };
        self.admits(&fresh, now)?;
        self.paper_sittings.push(fresh);
        self.sort_paper();
        Ok(logged)
    }

    /// `edit_paper_sitting` sets the times and pages of the sitting logged at `logged`, as of
    /// `now`.
    pub fn edit_paper_sitting(
        &mut self,
        logged: &str,
        (from, to): (&str, &str),
        (from_page, to_page): (i64, i64),
        now: &str,
    ) -> Result<(), Refusal> {
        let held = self.live_paper_sitting(logged)?.clone();
        let fresh = PaperSitting {
            edited: after(&held.edited, now),
            from: from.to_string(),
            to: to.to_string(),
            from_page,
            to_page,
            ..held
        };
        self.admits(&fresh, now)?;
        *self.live_paper_sitting(logged)? = fresh;
        Ok(())
    }

    /// `delete_paper_sitting` deletes the sitting logged at `logged`, as of `now`: its row stands,
    /// drawn nowhere.
    pub fn delete_paper_sitting(&mut self, logged: &str, now: &str) -> Result<(), Refusal> {
        let row = self.live_paper_sitting(logged)?;
        row.deleted = true;
        row.edited = after(&row.edited, now);
        Ok(())
    }

    /// `admits` answers why `fresh` may not stand as of `now`, the sitting logged at its own
    /// `logged` aside: it has to close after it opens, within a day and no later than `now`, read
    /// pages inside its book's, and overlap no other paper sitting.
    fn admits(&self, fresh: &PaperSitting, now: &str) -> Result<(), Refusal> {
        let book = self.paper_book(&fresh.book).ok_or(Refusal::NoBook)?;
        let (from, to) = (
            instant(&fresh.from).ok_or(Refusal::NotAnInstant)?,
            instant(&fresh.to).ok_or(Refusal::NotAnInstant)?,
        );
        if to <= from {
            return Err(Refusal::Backwards);
        }
        if to - from > DAY_SECS {
            return Err(Refusal::TooLong);
        }
        if instant(now).is_some_and(|now| to > now) {
            return Err(Refusal::Ahead);
        }
        let pages = 0 <= fresh.from_page && fresh.from_page <= fresh.to_page;
        if !pages || fresh.to_page > book.pages {
            return Err(Refusal::Pages);
        }
        let standing = |b: &str| self.paper_book(b).is_some();
        let overlaps = self
            .paper_sittings
            .iter()
            .filter(|s| !s.deleted && s.logged != fresh.logged && standing(&s.book))
            .filter_map(PaperSitting::span)
            .any(|(opens, closes)| from < closes && opens < to);
        match overlaps {
            true => Err(Refusal::Overlaps),
            false => Ok(()),
        }
    }

    /// `live_paper_book`: the paper book standing that was added at `added`, to change.
    fn live_paper_book(&mut self, added: &str) -> Result<&mut PaperBook, Refusal> {
        self.paper_books
            .iter_mut()
            .find(|b| !b.deleted && b.added == added)
            .ok_or(Refusal::NoBook)
    }

    /// `live_paper_highlight`: the passage standing that was made at `made`, in a paper book
    /// standing, to change.
    fn live_paper_highlight(&mut self, made: &str) -> Result<&mut PaperHighlight, Refusal> {
        self.paper_highlight(made).ok_or(Refusal::NoHighlight)?;
        self.paper_highlights
            .iter_mut()
            .find(|h| !h.deleted && h.made == made)
            .ok_or(Refusal::NoHighlight)
    }

    /// `live_paper_sitting`: the sitting standing that was logged at `logged`, in a paper book
    /// standing, to change.
    fn live_paper_sitting(&mut self, logged: &str) -> Result<&mut PaperSitting, Refusal> {
        let book = self
            .paper_sittings
            .iter()
            .find(|s| !s.deleted && s.logged == logged)
            .map(|s| s.book.clone())
            .ok_or(Refusal::NoSitting)?;
        self.paper_book(&book).ok_or(Refusal::NoBook)?;
        self.paper_sittings
            .iter_mut()
            .find(|s| !s.deleted && s.logged == logged)
            .ok_or(Refusal::NoSitting)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{SittingFloor, StatsFrom};
    use crate::stats::Stats;

    /// `ADDED`: when [`record`]'s book was added.
    const ADDED: &str = "2026-11-01T10:00:00";

    /// `NOW`: the clock every row in [`record`] was written by.
    const NOW: &str = "2026-11-05T08:00:00";

    /// `record`: one paper book of 200 pages, read 0 to 50 over an hour on the 2nd, then 50 to 80
    /// over the hour around midnight from the 3rd into the 4th.
    fn record() -> Record {
        let mut out = Record::default();
        let added = out
            .add_paper_book("A Paper\tBook", "An Author", "en", 200, ADDED)
            .unwrap();
        assert_eq!(added, ADDED);
        out.log_paper_sitting(
            ADDED,
            ("2026-11-02T20:00:00", "2026-11-02T21:00:00"),
            (0, 50),
            NOW,
        )
        .unwrap();
        out.log_paper_sitting(
            ADDED,
            ("2026-11-03T23:30:00", "2026-11-04T00:30:00"),
            (50, 80),
            NOW,
        )
        .unwrap();
        out
    }

    fn day(stamp: &str) -> i64 {
        date::parse_day(stamp).unwrap()
    }

    #[test]
    fn the_rows_round_trip_through_the_file_words_and_all() {
        let held = record();
        assert_eq!(held.paper_sittings.len(), 2);
        assert_eq!(
            held.paper_sittings[1].logged, "2026-11-05T08:00:01",
            "two logged in one second stay two"
        );
        let text = held.text();
        let read = Record::from_text(&text);
        assert_eq!(read.paper_books, held.paper_books);
        assert_eq!(read.paper_sittings, held.paper_sittings);
        assert_eq!(read.paper_books[0].title, "A Paper\tBook");
        assert_eq!(read.text(), text);
        assert!(
            text.lines()
                .any(|l| l.starts_with("p\t2026-11-01T10:00:00\t"))
        );
        assert!(
            text.lines().all(|l| !l.is_empty()),
            "no row spans two lines"
        );
        assert_eq!(held.paper_books[0].key(), "paper-20261101T100000");
        assert_eq!(
            held.paper_books[0].extent(),
            PAPER_FROM + day("2026-11-01") * DAY_SECS + 10 * 3600
        );
        assert!(is_paper(&held.paper_books[0].key()));
    }

    #[test]
    fn of_two_copies_the_later_edit_stands_and_a_deletion_outlasts_an_older_copy() {
        let mut desk = record();
        let mut kindle = Record::default();
        assert!(kindle.take_written(&desk));
        assert_eq!(kindle.paper_books, desk.paper_books);
        assert_eq!(kindle.paper_sittings, desk.paper_sittings);
        let older = kindle.clone();
        desk.set_paper_pages(ADDED, 240, "2026-11-06T09:00:00")
            .unwrap();
        let logged = desk.paper_sittings[0].logged.clone();
        desk.delete_paper_sitting(&logged, "2026-11-06T09:00:00")
            .unwrap();
        assert!(kindle.take_written(&desk));
        assert_eq!(kindle.paper_books[0].pages, 240);
        assert!(!kindle.take_written(&older), "an older copy moves nothing");
        let mut again = older.clone();
        assert!(again.take_written(&kindle));
        assert!(again.paper_sittings[0].deleted);
        assert_eq!(again.paper_sittings_of(ADDED).len(), 1);
        assert!(
            !again.take_written(&Record::default()),
            "a copy holding none takes none away"
        );
    }

    #[test]
    fn a_splice_owns_the_rows_it_reads_and_keeps_one_it_cannot() {
        let held = record();
        let stray = "p\tsoon\tlater\tlive\t10\tA title\tAn author\ten";
        let text = format!("{}{stray}\n", Record::default().text());
        let spliced = crate::written::splice(&text, &held);
        assert!(spliced.lines().any(|line| line == stray), "{spliced}");
        let read = Record::from_text(&spliced);
        assert_eq!(read.paper_books, held.paper_books);
        assert_eq!(read.paper_sittings, held.paper_sittings);
        assert!(crate::record::closed(&spliced));
        assert_eq!(crate::written::splice(&held.text(), &held), held.text());
    }

    #[test]
    fn a_pass_a_reset_and_a_restore_each_leave_the_rows_standing() {
        let mut held = record();
        held.watermark = "261104:010000".into();
        held.absorb(&[], "261101:000000");
        assert_eq!(held.paper_books.len(), 1);
        assert_eq!(held.paper_sittings.len(), 2);
        assert!(held.reset());
        assert_eq!(held.paper_books.len(), 1);
        assert_eq!(held.paper_sittings.len(), 2);
        let mut restored = Record::default();
        restored.fold_in(&held);
        assert_eq!(restored.paper_books, held.paper_books);
        assert_eq!(restored.paper_sittings, held.paper_sittings);
    }

    #[test]
    fn a_book_and_its_sittings_draw_as_the_figures_a_kindle_states() {
        let drawn = record().drawn().record;
        assert!(drawn.paper_books.is_empty() && drawn.paper_sittings.is_empty());
        assert_eq!(drawn.books.len(), 1);
        let book = &drawn.books[0];
        assert_eq!(book.cde_key, "paper-20261101T100000");
        assert_eq!(book.extent, extent(ADDED).unwrap());
        assert_eq!(
            (
                book.title.as_str(),
                book.author.as_str(),
                book.language.as_str()
            ),
            ("A Paper\tBook", "An Author", "en")
        );
        assert_eq!(book.percent, 40.0);
        assert!(!book.finished && book.kept && !book.on_kindle);
        assert!(book.is_paper() && book.is_book());

        let rows: Vec<(&str, &str, i64, i64)> = drawn
            .sittings
            .iter()
            .map(|s| {
                (
                    s.started_at.as_str(),
                    s.ended_at.as_str(),
                    s.seconds,
                    s.page_turns,
                )
            })
            .collect();
        assert_eq!(
            rows,
            vec![
                ("2026-11-02T20:00:00", "2026-11-02T21:00:00", 3600, 50),
                ("2026-11-03T23:30:00", "2026-11-03T23:59:59", 1800, 15),
                ("2026-11-04T00:00:00", "2026-11-04T00:30:00", 1800, 15),
            ]
        );
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        for (s, (progress, from, to)) in
            drawn
                .sittings
                .iter()
                .zip([(0.25, 0.0, 0.25), (0.325, 0.25, 0.325), (0.4, 0.325, 0.4)])
        {
            assert_eq!(s.end_position, book.extent);
            assert_eq!(s.asin.as_deref(), Some(book.cde_key.as_str()));
            assert_eq!(s.measure, Measure::Counted);
            assert_eq!(s.paged_seconds, s.seconds);
            assert!(close(s.progress.unwrap(), progress));
            assert_eq!(s.stretches.len(), 1);
            assert!(close(s.stretches[0].from, from) && close(s.stretches[0].to, to));
            assert!(close(s.covered, to - from));
            assert!(s.hours.is_empty() && s.words == 0 && s.stated_wpm.is_none());
        }
        // `time_left`: the hour that covered a quarter projects three quarters at three hours.
        assert_eq!(drawn.sittings[0].time_left, Some(10_800));
        let last = drawn.sittings[2].time_left.unwrap();
        assert!((10_799..=10_800).contains(&last), "{last}");
    }

    #[test]
    fn a_sitting_cut_at_midnight_shares_its_pages_and_rounds_them_once() {
        let mut held = Record::default();
        held.add_paper_book("Odd", "", "", 100, ADDED).unwrap();
        held.log_paper_sitting(
            ADDED,
            ("2026-11-03T23:30:00", "2026-11-04T00:30:00"),
            (50, 81),
            NOW,
        )
        .unwrap();
        let drawn = held.drawn().record;
        let turns: Vec<i64> = drawn.sittings.iter().map(|s| s.page_turns).collect();
        assert_eq!(turns, vec![16, 15], "15.5 pages round once, the rest after");
        assert_eq!(
            drawn.sittings[0].stretches[0].to, drawn.sittings[1].stretches[0].from,
            "the stretches meet"
        );
    }

    #[test]
    fn both_figure_settings_state_one_time_one_speed_and_one_projection() {
        let mut held = record();
        held.add_paper_book("Not yet begun", "", "", 120, "2026-11-01T10:05:00")
            .unwrap();
        let today = day("2026-11-05");
        let under = |from| Stats::drawn(&held, today, true, from, SittingFloor::OneMinute);
        let (app, kindle) = (under(StatsFrom::App), under(StatsFrom::Kindle));
        let read = |stats: &Stats, title: &str, from| {
            let b = stats.books.iter().find(|b| b.title == title).unwrap();
            (
                b.read_seconds(from),
                b.page_turns,
                b.sittings,
                b.percent_shown(),
                b.time_left(from),
                b.ppm(from).map(|p| (p * 10.0).round() as i64),
            )
        };
        let book = read(&app, "A Paper\tBook", StatsFrom::App);
        assert_eq!(book, read(&kindle, "A Paper\tBook", StatsFrom::Kindle));
        assert_eq!(book.0, 7200);
        assert_eq!(book.1, 80);
        assert_eq!(book.2, 3);
        assert_eq!(book.3, 40);
        assert_eq!(book.5, Some(7), "80 pages over two hours is 0.7 a minute");
        // `Not yet begun`: listed at zero, its progress at 0.
        let begun = app
            .books
            .iter()
            .find(|b| b.title == "Not yet begun")
            .unwrap();
        assert_eq!(
            (begun.sittings, begun.seconds, begun.percent_shown()),
            (0, 0, 0)
        );
        assert!(begun.is_paper() && !begun.can_mark() && !begun.can_open());
        assert_eq!(app.total_seconds, 7200);
        assert_eq!(
            app.days.len(),
            3,
            "the sitting past midnight counts on both days"
        );
    }

    #[test]
    fn a_book_read_to_its_last_page_stays_finished() {
        let mut held = record();
        held.log_paper_sitting(
            ADDED,
            ("2026-11-04T20:00:00", "2026-11-04T23:00:00"),
            (80, 200),
            NOW,
        )
        .unwrap();
        held.log_paper_sitting(
            ADDED,
            ("2026-11-05T07:00:00", "2026-11-05T07:30:00"),
            (10, 20),
            NOW,
        )
        .unwrap();
        let drawn = held.drawn().record;
        assert!(drawn.books[0].finished);
        assert_eq!(drawn.books[0].percent, 10.0, "the newest sitting stands");
        let stats = Stats::drawn(
            &held,
            day("2026-11-05"),
            true,
            StatsFrom::App,
            SittingFloor::All,
        );
        assert_eq!(stats.books[0].time_left(StatsFrom::App), Some(0));
        assert_eq!(stats.books[0].time_left(StatsFrom::Kindle), Some(0));
        // `standing`: the last page reached holds the mark, which no Mark Unfinished takes off.
        let standing = held.paper_standing(ADDED).unwrap();
        assert!(standing.read_through && !standing.can_unmark() && !standing.can_mark());
        held.mark_paper(ADDED, false, "2026-11-06T08:00:00")
            .unwrap();
        assert!(held.drawn().record.books[0].finished);
    }

    #[test]
    fn a_reading_marked_finished_short_of_its_end_stands_finished_and_its_row_says_so() {
        let mut held = record();
        let unmarked = held.text();
        let row = |text: &str| -> String {
            text.lines()
                .find(|l| l.starts_with("p\t"))
                .unwrap()
                .to_string()
        };
        assert_eq!(
            row(&unmarked).split('\t').count(),
            9,
            "a row carrying no mark writes no field for one"
        );
        let standing = held.paper_standing(ADDED).unwrap();
        assert_eq!(
            standing,
            Standing {
                sittings: 2,
                read_through: false,
                marked: false,
                kindle: false,
            }
        );
        assert!(standing.can_mark() && !standing.can_unmark());
        held.mark_paper(ADDED, true, "2026-11-06T08:00:00").unwrap();
        assert_eq!(held.paper_books[0].edited, "2026-11-06T08:00:00");
        let text = held.text();
        assert!(row(&text).ends_with("\t1\t"), "{}", row(&text));
        let read = Record::from_text(&text);
        assert_eq!(read.paper_books, held.paper_books);
        let drawn = held.drawn().record;
        assert!(drawn.books[0].finished);
        assert_eq!(drawn.books[0].percent, 40.0, "the bar's figure stands");
        let stats = Stats::drawn(
            &held,
            day("2026-11-06"),
            true,
            StatsFrom::App,
            SittingFloor::All,
        );
        let book = &stats.books[0];
        assert!(book.is_finished() && book.times_finished() == 1);
        assert_eq!(book.time_left(StatsFrom::App), Some(0));
        assert!(held.paper_standing(ADDED).unwrap().can_unmark());
        held.mark_paper(ADDED, false, "2026-11-06T09:00:00")
            .unwrap();
        assert!(!held.drawn().record.books[0].finished);
        // `Thin`: no sitting, no day to be finished on.
        let thin = held
            .add_paper_book("Thin", "", "", 10, "2026-11-01T11:00:00")
            .unwrap();
        assert_eq!(held.mark_paper(&thin, true, NOW), Err(Refusal::Unread));
        assert_eq!(
            held.mark_paper("2026-11-01T12:00:00", true, NOW),
            Err(Refusal::NoBook)
        );
    }

    #[test]
    fn a_restart_sets_the_finished_reading_aside_and_the_next_sitting_opens_another() {
        let mut held = record();
        assert_eq!(
            held.restart_paper(ADDED, NOW),
            Err(Refusal::Unfinished),
            "a reading short of finished is not set aside"
        );
        held.mark_paper(ADDED, true, NOW).unwrap();
        held.restart_paper(ADDED, "2026-11-05T09:00:00").unwrap();
        let book = held.paper_book(ADDED).unwrap();
        assert_eq!(
            book.restarted,
            vec!["2026-11-04T00:30:00"],
            "set aside where its newest sitting closed"
        );
        assert!(!book.finished);
        assert_eq!(held.paper_standing(ADDED), Some(Standing::default()));
        assert_eq!(held.bookmark(ADDED), 0, "the log form opens on page 0");
        let drawn = held.drawn().record;
        assert_eq!(drawn.books[0].percent, 0.0);
        assert!(!drawn.books[0].finished);
        assert_eq!(drawn.books[0].restarted_on, vec![day("2026-11-05")]);
        let stats = |held: &Record| {
            Stats::drawn(
                held,
                day("2026-11-07"),
                true,
                StatsFrom::App,
                SittingFloor::All,
            )
        };
        assert_eq!(stats(&held).books[0].times_finished(), 1);
        assert_eq!(stats(&held).book_readings(0).len(), 1);

        // `later`: the second reading's first sitting, typed in the day after, then one of the
        // first reading's typed in late, each landing in the reading its time falls in.
        let later = "2026-11-07T08:00:00";
        held.log_paper_sitting(
            ADDED,
            ("2026-11-06T20:00:00", "2026-11-06T21:00:00"),
            (0, 30),
            later,
        )
        .unwrap();
        held.log_paper_sitting(
            ADDED,
            ("2026-11-03T08:00:00", "2026-11-03T08:30:00"),
            (50, 60),
            later,
        )
        .unwrap();
        let reading: Vec<(i64, i64)> = held
            .paper_reading(ADDED)
            .iter()
            .map(|s| (s.from_page, s.to_page))
            .collect();
        assert_eq!(reading, vec![(0, 30)]);
        assert_eq!(held.bookmark(ADDED), 30);
        let drawn = held.drawn().record;
        assert_eq!(drawn.books[0].percent, 15.0);
        assert_eq!(drawn.books[0].restarted_on, vec![day("2026-11-06")]);
        let stats_now = stats(&held);
        assert_eq!(
            stats_now.book_readings(0),
            vec![
                (day("2026-11-02"), day("2026-11-04")),
                (day("2026-11-06"), day("2026-11-06"))
            ]
        );
        assert_eq!(stats_now.books[0].times_finished(), 1);

        // `mark_paper` and `restart_paper` over the second reading: two readings read through, the
        // boundaries riding the row to another copy.
        held.mark_paper(ADDED, true, later).unwrap();
        assert_eq!(stats(&held).books[0].times_finished(), 2);
        held.restart_paper(ADDED, later).unwrap();
        let text = held.text();
        let row = text.lines().find(|l| l.starts_with("p\t")).unwrap();
        assert!(
            row.ends_with("\t0\t2026-11-04T00:30:00;2026-11-06T21:00:00"),
            "{row}"
        );
        let mut kindle = Record::default();
        assert!(kindle.take_written(&Record::from_text(&text)));
        assert_eq!(kindle.paper_books, held.paper_books);
        assert_eq!(stats(&held).books[0].times_finished(), 2);
    }

    #[test]
    fn a_note_on_a_paper_book_is_laid_in_under_it() {
        let mut held = record();
        let book = held.paper_book(ADDED).unwrap().clone();
        held.add_note(crate::written::Note {
            written: "2026-11-04T09:00:00".into(),
            edited: "2026-11-04T09:00:00".into(),
            key: book.key(),
            extent: book.extent(),
            on: None,
            text: "Read on the train".into(),
            deleted: false,
        });
        let stats = Stats::drawn(
            &held,
            day("2026-11-05"),
            true,
            StatsFrom::App,
            SittingFloor::All,
        );
        assert_eq!(stats.highlights.len(), 1);
        assert_eq!(stats.books[0].highlights, vec![0]);
        assert_eq!(stats.written.len(), 1);
    }

    /// `note_on`: a note written at `written` on `passage`, as `Record::drawn` laid it in `book`.
    fn note_on(
        book: &PaperBook,
        passage: Option<&Highlight>,
        written: &str,
    ) -> crate::written::Note {
        crate::written::Note {
            written: written.into(),
            edited: written.into(),
            key: book.key(),
            extent: book.extent(),
            on: passage.map(|h| crate::written::Passage {
                id: HighlightId::of(h),
                from: h.start,
                to: h.end,
                words: h.body.clone(),
            }),
            text: "On fear".into(),
            deleted: false,
        }
    }

    #[test]
    fn a_passage_typed_with_its_page_draws_as_a_highlight_and_keeps_its_notes_through_an_edit() {
        let mut held = record();
        let made = held
            .add_paper_highlight(ADDED, " xii ", "Every map\tis a list\nof fears. ", NOW)
            .unwrap();
        assert_eq!(made, NOW);
        let again = held.add_paper_highlight(ADDED, "", "second", NOW).unwrap();
        assert_eq!(
            again, "2026-11-05T08:00:01",
            "two made in one second stay two"
        );
        assert_eq!(
            held.add_paper_highlight(ADDED, "3", " \n ", NOW),
            Err(Refusal::NoWords)
        );
        assert_eq!(
            held.add_paper_highlight("2026-01-01T00:00:00", "3", "words", NOW),
            Err(Refusal::NoBook)
        );

        let text = held.text();
        let row = "h\t2026-11-05T08:00:00\t2026-11-05T08:00:00\tlive\t2026-11-01T10:00:00\txii\t\
                   Every map\\tis a list\\nof fears.";
        assert!(text.lines().any(|l| l == row), "{text}");
        let read = Record::from_text(&text);
        assert_eq!(read.paper_highlights, held.paper_highlights);
        assert_eq!(read.text(), text);
        assert_eq!(crate::written::splice(&text, &held), text);

        let drawn = held.drawn().record;
        assert!(drawn.paper_highlights.is_empty());
        let laid = drawn.highlights.iter().find(|h| h.at == made).unwrap();
        assert_eq!(
            (laid.kind, laid.page.as_str(), laid.location, laid.start),
            (Kind::Highlight, "xii", -1, -1)
        );
        assert_eq!(laid.extent, held.paper_books[0].extent());
        let s = crate::lang::Lang::English.strings();
        assert_eq!(
            crate::view::journal::label(laid, laid.extent, s),
            "page xii"
        );

        // `paper_passage` answers what a note is written on; an edit of the page and words keeps
        // the note under it.
        let (passage, book) = held.paper_passage(&HighlightId::of(laid)).unwrap();
        let book = book.clone();
        held.add_note(note_on(&book, Some(&passage), "2026-11-05T09:00:00"));
        held.edit_paper_highlight(
            &made,
            "xiii",
            "Every map is a list of fears.",
            "2026-11-06T08:00:00",
        )
        .unwrap();
        let stats = Stats::drawn(
            &held,
            day("2026-11-06"),
            true,
            StatsFrom::App,
            SittingFloor::All,
        );
        let rows = stats.book_highlights(0);
        assert_eq!(rows.len(), 2);
        let row = rows.iter().find(|r| r.highlight.at == made).unwrap();
        assert_eq!(row.highlight.page, "xiii");
        assert_eq!(row.highlight.body, "Every map is a list of fears.");
        assert_eq!(row.notes.len(), 1, "the note stays under its passage");
        assert_eq!(held.notes_on_paper_highlight(&made), 1);

        // `delete_paper_highlight` takes the note on it along.
        held.delete_paper_highlight(&made, "2026-11-07T08:00:00")
            .unwrap();
        assert!(held.notes[0].deleted);
        assert_eq!(held.drawn().record.highlights.len(), 1);
        assert_eq!(
            held.edit_paper_highlight(&made, "1", "words", NOW),
            Err(Refusal::NoHighlight)
        );
        assert_eq!(
            held.edit_paper_highlight(&again, "1", "  ", NOW),
            Err(Refusal::NoWords)
        );
    }

    #[test]
    fn a_passage_merges_by_its_moment_outlasts_a_reset_and_goes_with_its_book() {
        let mut desk = record();
        let made = desk.add_paper_highlight(ADDED, "12", "words", NOW).unwrap();
        let mut kindle = Record::default();
        assert!(kindle.take_written(&desk));
        let older = kindle.clone();
        desk.edit_paper_highlight(&made, "13", "other words", "2026-11-06T08:00:00")
            .unwrap();
        assert!(kindle.take_written(&desk));
        assert_eq!(kindle.paper_highlights[0].page, "13");
        assert!(!kindle.take_written(&older), "an older copy moves nothing");

        let mut reset = desk.clone();
        reset.watermark = "261104:010000".into();
        assert!(reset.reset());
        assert_eq!(reset.paper_highlights, desk.paper_highlights);
        let mut restored = Record::default();
        restored.fold_in(&desk);
        assert_eq!(restored.paper_highlights, desk.paper_highlights);

        let book = desk.paper_book(ADDED).unwrap().clone();
        desk.add_note(note_on(&book, None, "2026-11-06T09:00:00"));
        assert_eq!(desk.paper_journal(ADDED), 2);
        desk.delete_paper_book(ADDED, "2026-11-07T08:00:00")
            .unwrap();
        assert!(desk.paper_highlights[0].deleted && desk.notes[0].deleted);
        assert_eq!(desk.paper_journal(ADDED), 0);
        assert!(desk.drawn().record.highlights.is_empty());
    }

    #[test]
    fn a_sitting_or_a_book_deleted_draws_nowhere() {
        let mut held = record();
        let logged = held.paper_sittings[1].logged.clone();
        held.delete_paper_sitting(&logged, NOW).unwrap();
        assert_eq!(held.drawn().record.sittings.len(), 1);
        assert_eq!(held.bookmark(ADDED), 50);
        held.delete_paper_book(ADDED, NOW).unwrap();
        assert!(held.paper_sittings.iter().all(|s| s.deleted));
        let drawn = held.drawn().record;
        assert!(drawn.books.is_empty() && drawn.sittings.is_empty());
        assert_eq!(held.paper_books.len(), 1, "the row stands");
    }

    #[test]
    fn a_sitting_has_to_close_after_it_opens_within_a_day_and_by_now() {
        let mut held = record();
        let mut log = |from: &str, to: &str, pages: (i64, i64)| {
            held.log_paper_sitting(ADDED, (from, to), pages, NOW)
        };
        let at = |h: &str| format!("2026-11-04T{h}:00");
        assert_eq!(
            log(&at("10:00"), &at("10:00"), (80, 90)),
            Err(Refusal::Backwards)
        );
        assert_eq!(
            log(&at("10:00"), "2026-11-05T10:01:00", (80, 90)),
            Err(Refusal::TooLong)
        );
        assert_eq!(
            log("2026-11-05T07:00:00", "2026-11-05T09:00:00", (80, 90)),
            Err(Refusal::Ahead)
        );
        assert_eq!(
            log(&at("10:00"), &at("11:00"), (90, 80)),
            Err(Refusal::Pages)
        );
        assert_eq!(
            log(&at("10:00"), &at("11:00"), (80, 201)),
            Err(Refusal::Pages)
        );
        assert_eq!(
            log(&at("10:00"), &at("11:00"), (-1, 10)),
            Err(Refusal::Pages)
        );
        assert_eq!(
            log("2026-11-04T00:10", &at("11:00"), (80, 90)),
            Err(Refusal::NotAnInstant)
        );
        // `00:00` to `00:40` on the 4th runs into the sitting that closed at `00:30`.
        assert_eq!(
            log(&at("00:00"), &at("00:40"), (80, 90)),
            Err(Refusal::Overlaps)
        );
        // `20:30` on the 2nd runs into the first sitting, logged at `NOW` as this one is.
        assert_eq!(
            log("2026-11-02T20:30:00", "2026-11-02T20:45:00", (10, 20)),
            Err(Refusal::Overlaps)
        );
        // `00:30` on, it opens where that one closed.
        assert!(log(&at("00:30"), &at("00:40"), (80, 90)).is_ok());
        // `ADDED` aside, no paper book by that name.
        assert_eq!(
            held.log_paper_sitting(
                "2026-11-01T10:00:01",
                (&at("12:00"), &at("13:00")),
                (0, 1),
                NOW
            ),
            Err(Refusal::NoBook)
        );
    }

    #[test]
    fn an_edit_moves_its_own_sitting_and_the_pages_never_fall_under_one_logged() {
        let mut held = record();
        let logged = held.paper_sittings[0].logged.clone();
        // `logged` moves onto its own hour, a minute later: no overlap with itself.
        held.edit_paper_sitting(
            &logged,
            ("2026-11-02T20:01:00", "2026-11-02T21:01:00"),
            (0, 60),
            "2026-11-06T08:00:00",
        )
        .unwrap();
        assert_eq!(held.paper_sittings[0].to_page, 60);
        assert_eq!(held.paper_sittings[0].edited, "2026-11-06T08:00:00");
        assert_eq!(
            held.set_paper_pages(ADDED, 79, NOW),
            Err(Refusal::UnderLogged)
        );
        assert_eq!(held.set_paper_pages(ADDED, 0, NOW), Err(Refusal::NoPages));
        held.set_paper_pages(ADDED, 80, NOW).unwrap();
        assert_eq!(held.paper_books[0].pages, 80);
        assert_eq!(
            held.add_paper_book(" ", "", "", 10, NOW),
            Err(Refusal::Untitled)
        );
        assert_eq!(
            held.add_paper_book("Thin", "", "", 0, NOW),
            Err(Refusal::NoPages)
        );
        let second = held
            .add_paper_book("Same second", "", "", 10, ADDED)
            .unwrap();
        assert_eq!(
            second, "2026-11-01T10:00:01",
            "two added in one second stay two"
        );
    }

    #[test]
    fn an_instant_is_a_whole_stamp_and_nothing_else() {
        assert_eq!(instant("1970-01-02T00:00:01"), Some(DAY_SECS + 1));
        for not in [
            "2026-11-04T10:00",
            "2026-11-04 10:00:00",
            "2026-02-30T10:00:00",
            "2026-11-04T24:00:00",
            "2026-11-04T+1:00:00",
            "",
        ] {
            assert_eq!(instant(not), None, "{not}");
        }
    }

    #[test]
    fn a_paper_key_is_its_whole_shape_and_a_sideload_named_like_one_is_not() {
        assert!(is_paper("paper-20261126T154512"));
        assert!(is_paper("paper-20261126T154512@1"), "one Kindle of several");
        for not in [
            "paper-towns",
            "paper-20261126T15451",
            "paper-20261126T154512x",
            "paper-20261126T154512@",
            "paper-20261126t154512",
            "Paper-20261126T154512",
            "paper-２0261126T154512",
        ] {
            assert!(!is_paper(not), "{not}");
        }
        // `towns`: a sideload its sidecar alone names keeps its Kindle's controls.
        let towns = crate::stats::BookStat {
            cde_key: "paper-towns".into(),
            ..crate::stats::BookStat::default()
        };
        assert!(!towns.is_paper() && towns.can_mark());
    }

    /// `picture`: a small PNG at `path`, the kind of file `covers::drawable` takes.
    fn picture(path: &std::path::Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        image::RgbImage::from_pixel(4, 6, image::Rgb([40, 90, 160]))
            .save(path)
            .unwrap();
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("readinglog-paper-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_cover_rides_the_row_and_draws_as_any_books_cover() {
        let mut held = record();
        // `set_paper_cover` names the file by the moment the row takes: past its last edit.
        let name = held.set_paper_cover(ADDED, "2026-11-06T08:00:00").unwrap();
        assert_eq!(name, "paper_20261101T100000_20261106T080000.jpg");
        assert!(is_cover(&name));
        assert!(!is_cover("paper_20261101T100000.jpg") && !is_cover("B00KEY.jpg"));
        assert_eq!(held.paper_books[0].edited, "2026-11-06T08:00:00");
        assert_eq!(
            held.paper_books[0].cover,
            format!("/mnt/us/extensions/readinglog/covers/{name}")
        );
        let again = held.set_paper_cover(ADDED, "2026-11-06T08:00:00").unwrap();
        assert_ne!(
            again, name,
            "a second cover in one second takes a name of its own"
        );
        let read = Record::from_text(&held.text());
        assert_eq!(
            read.paper_books[0].cover,
            on_the_kindle(&again),
            "the row carries it"
        );
        // `at`: a picture where a test can write one, standing for the Kindle's own path.
        let at = scratch("cover").join("covers").join(&name);
        picture(&at);
        let path = at.to_string_lossy().into_owned();
        held.paper_books[0].cover.clone_from(&path);
        let today = day("2026-11-06");
        let stats = Stats::drawn(&held, today, true, StatsFrom::App, SittingFloor::All);
        assert_eq!(stats.books[0].thumbnail, path);
        assert!(stats.books[0].has_cover());
        // `take_paper_cover`: no cover drawn, whatever file stands.
        held.take_paper_cover(ADDED, "2026-11-07T08:00:00").unwrap();
        assert!(held.paper_books[0].cover.is_empty() && at.exists());
        let stats = Stats::drawn(&held, today, true, StatsFrom::App, SittingFloor::All);
        assert!(!stats.books[0].has_cover());
        held.delete_paper_book(ADDED, NOW).unwrap();
        assert_eq!(held.set_paper_cover(ADDED, NOW), Err(Refusal::NoBook));
    }

    #[test]
    fn the_kindles_sweep_leaves_every_paper_cover_where_the_desktop_put_it() {
        let dir = scratch("sweep");
        let kept = cover_name(ADDED, NOW);
        for name in [
            kept.as_str(),
            "B00KEY.jpg",
            "B00GONE.jpg",
            "paper_towns.jpg",
        ] {
            picture(&dir.join(crate::covers::COVERS_DIR).join(name));
        }
        assert_eq!(crate::covers::sweep(&dir, &["B00KEY"]), 2);
        let left = |name: &str| dir.join(crate::covers::COVERS_DIR).join(name).exists();
        assert!(left(&kept) && left("B00KEY.jpg"));
        assert!(!left("B00GONE.jpg") && !left("paper_towns.jpg"));
    }

    /// `KINDLE`: the key of the Kindle book [`joined`] joins [`record`]'s paper book to.
    const KINDLE: &str = "B0KINDLE01";

    /// `KINDLE_AT`: that Kindle book's extent.
    const KINDLE_AT: i64 = 1_599_908;

    /// `kindle_book`: the Kindle book [`KINDLE`] names, 10 % read.
    fn kindle_book() -> Book {
        Book {
            extent: KINDLE_AT,
            cde_key: KINDLE.into(),
            cde_type: "EBOK".into(),
            title: "The Kindle Book".into(),
            author: "An Author".into(),
            language: "en".into(),
            percent: 10.0,
            on_kindle: true,
            ..Book::default()
        }
    }

    /// `kindle_hour`: an hour read on the Kindle in [`kindle_book`] from `started`, `words` read.
    fn kindle_hour(started: &str, words: i64) -> Sitting {
        let from = instant(started).unwrap();
        Sitting {
            started_at: started.into(),
            ended_at: stamp(from + 3600),
            end_position: KINDLE_AT,
            seconds: 3600,
            page_turns: 20,
            words,
            measure: Measure::Counted,
            asin: Some(KINDLE.into()),
            ..Sitting::default()
        }
    }

    /// `joined`: [`record`]'s paper book joined to [`kindle_book`], read on the Kindle for an hour
    /// on the 1st, before either sitting on paper.
    fn joined() -> Record {
        let mut out = record();
        out.books.push(kindle_book());
        out.sittings.push(kindle_hour("2026-11-01T20:00:00", 9_000));
        out.join_paper(ADDED, KINDLE, NOW).unwrap();
        out
    }

    /// `stats_on`: `held` drawn as every screen draws it, on `today`.
    fn stats_on(held: &Record, today: &str) -> Stats {
        Stats::drawn(held, day(today), true, StatsFrom::App, SittingFloor::All)
    }

    #[test]
    fn a_joined_paper_book_draws_into_its_kindle_book_and_its_row_names_that_book() {
        let held = joined();
        let text = held.text();
        let row = text.lines().find(|l| l.starts_with("p\t")).unwrap();
        assert!(row.ends_with(&format!("\t0\t\t{KINDLE}")), "{row}");
        let read = Record::from_text(&text);
        assert_eq!(read.paper_books, held.paper_books);
        assert_eq!(read.text(), text);

        let drawn = held.drawn().record;
        assert_eq!(drawn.books.len(), 1, "no book of its own");
        let book = &drawn.books[0];
        assert_eq!(
            (book.cde_key.as_str(), book.extent, book.title.as_str()),
            (KINDLE, KINDLE_AT, "The Kindle Book")
        );
        assert_eq!(
            book.percent, 40.0,
            "where the newest sitting, on paper, left it"
        );
        let key = held.paper_books[0].key();
        let laid: Vec<&Sitting> = drawn
            .sittings
            .iter()
            .filter(|s| s.asin.as_deref() == Some(key.as_str()))
            .collect();
        assert_eq!(laid.len(), 3, "each sitting on paper, known as one");
        assert!(laid.iter().all(|s| s.end_position == KINDLE_AT));

        let stats = stats_on(&held, "2026-11-05");
        assert_eq!(stats.books.len(), 1);
        let one = &stats.books[0];
        assert_eq!(
            (one.sittings, one.seconds, one.paper_seconds, one.page_turns),
            (4, 3 * 3600, 2 * 3600, 20 + 50 + 15 + 15)
        );
        for from in [StatsFrom::App, StatsFrom::Kindle] {
            assert_eq!(
                one.wpm(from),
                Some(150),
                "the Kindle's words over the Kindle's own hour"
            );
        }
        assert!(!one.is_paper() && !one.is_finished() && one.can_mark());
    }

    #[test]
    fn progress_and_the_log_forms_page_follow_the_newest_sitting_of_either_kind() {
        let mut held = joined();
        assert_eq!(held.bookmark(ADDED), 80, "the newest sitting was on paper");
        held.sittings
            .push(kindle_hour("2026-11-05T20:00:00", 9_000));
        held.books[0].percent = 55.0;
        assert_eq!(held.drawn().record.books[0].percent, 55.0);
        assert_eq!(held.bookmark(ADDED), 110, "55 % of 200 pages");
        held.log_paper_sitting(
            ADDED,
            ("2026-11-06T20:00:00", "2026-11-06T21:00:00"),
            (110, 130),
            "2026-11-07T08:00:00",
        )
        .unwrap();
        assert_eq!(held.drawn().record.books[0].percent, 65.0);
        assert_eq!(held.bookmark(ADDED), 130);
    }

    #[test]
    fn a_reading_through_on_paper_finishes_the_book_and_the_kindles_restart_banks_it_once() {
        let mut held = joined();
        let later = "2026-11-07T08:00:00";
        held.log_paper_sitting(
            ADDED,
            ("2026-11-05T20:00:00", "2026-11-05T23:00:00"),
            (80, 200),
            later,
        )
        .unwrap();
        let standing = held.paper_standing(ADDED).unwrap();
        assert!(standing.finished() && standing.read_through && !standing.kindle);
        assert_eq!(standing.sittings, 4, "three on paper and the Kindle's hour");
        assert!(!standing.can_unmark() && standing.can_restart());
        let book = &stats_on(&held, "2026-11-08").books[0];
        assert!(book.is_finished() && book.read_through() && !book.can_mark());

        // `kindle_hour`: back on the Kindle short of the end, the book stays finished, read
        // through on paper, and offers no Mark as Unfinished.
        held.sittings
            .push(kindle_hour("2026-11-06T20:00:00", 9_000));
        held.books[0].percent = 30.0;
        let book = &stats_on(&held, "2026-11-08").books[0];
        assert_eq!(book.percent, 30.0);
        assert!(book.is_finished() && !book.read_through() && !book.can_mark());

        assert!(held.set_copy_aside(KINDLE, later));
        assert!(held.restart(KINDLE_AT, KINDLE, day("2026-11-07")));
        assert_eq!(
            held.paper_book(ADDED).unwrap().restarted,
            vec!["2026-11-06T21:00:00"],
            "set aside where the newest sitting, on the Kindle, closed"
        );
        assert!(
            held.books[0].restarted_on.is_empty(),
            "banked on the paper book alone"
        );
        let book = &stats_on(&held, "2026-11-08").books[0];
        assert!(!book.is_finished());
        assert_eq!((book.percent, book.times_finished()), (0.0, 1));
        assert_eq!(held.paper_standing(ADDED).unwrap().sittings, 0);
        assert_eq!(held.bookmark(ADDED), 0);
        assert!(
            !held.set_copy_aside(KINDLE, later),
            "nothing finished to set aside"
        );
    }

    #[test]
    fn a_reading_the_kindle_finished_is_the_kindles_to_restart_and_its_unmark_reaches_paper() {
        let mut held = joined();
        assert!(held.set_finished(KINDLE_AT, KINDLE, true));
        let standing = held.paper_standing(ADDED).unwrap();
        assert!(standing.finished() && standing.kindle);
        assert!(!standing.can_mark() && !standing.can_unmark() && !standing.can_restart());
        assert_eq!(held.restart_paper(ADDED, NOW), Err(Refusal::KindleFinished));
        assert!(held.drawn().record.books[0].finished);

        held.mark_paper(ADDED, true, NOW).unwrap();
        assert!(held.unmark_copy(KINDLE, "2026-11-05T09:00:00"));
        assert!(held.set_finished(KINDLE_AT, KINDLE, false));
        assert!(!held.paper_books[0].finished);
        assert!(!held.drawn().record.books[0].finished);
        assert!(!held.unmark_copy(KINDLE, NOW), "no mark left to take off");

        assert!(held.set_finished(KINDLE_AT, KINDLE, true));
        assert!(held.set_copy_aside(KINDLE, "2026-11-05T09:00:00"));
        assert!(
            !held.books[0].finished,
            "the Kindle's own mark comes off with it"
        );
        held.restart(KINDLE_AT, KINDLE, day("2026-11-05"));
        assert!(held.books[0].restarted_on.is_empty());
        assert_eq!(
            held.paper_book(ADDED).unwrap().restarted,
            vec!["2026-11-04T00:30:00"]
        );
        let book = &stats_on(&held, "2026-11-06").books[0];
        assert!(!book.is_finished());
        assert_eq!(book.times_finished(), 1);
    }

    #[test]
    fn the_desktops_restart_sets_the_reading_aside_where_either_kind_last_closed() {
        let mut held = joined();
        held.sittings
            .push(kindle_hour("2026-11-04T20:00:00", 9_000));
        held.books[0].percent = 45.0;
        held.mark_paper(ADDED, true, NOW).unwrap();
        let book = &stats_on(&held, "2026-11-05").books[0];
        assert!(
            book.is_finished() && book.can_mark(),
            "a mark the Kindle takes off"
        );
        held.restart_paper(ADDED, NOW).unwrap();
        assert_eq!(
            held.paper_book(ADDED).unwrap().restarted,
            vec!["2026-11-04T21:00:00"]
        );
        let drawn = held.drawn().record;
        assert_eq!(drawn.books[0].percent, 0.0, "nothing read since");
        assert_eq!(drawn.books[0].restarted_on, vec![day("2026-11-05")]);
        assert_eq!(held.bookmark(ADDED), 0);
    }

    #[test]
    fn a_restart_the_kindle_banked_bounds_the_reading_on_paper_from_its_day() {
        let mut held = joined();
        held.books[0].restarted_on = vec![day("2026-11-03")];
        let reading: Vec<(i64, i64)> = held
            .paper_reading(ADDED)
            .iter()
            .map(|s| (s.from_page, s.to_page))
            .collect();
        assert_eq!(reading, vec![(50, 80)]);
        assert_eq!(
            held.paper_standing(ADDED).unwrap().sittings,
            1,
            "the Kindle's hour on the 1st is the reading before"
        );
        let book = &held.drawn().record.books[0];
        assert_eq!(book.restarted_on, vec![day("2026-11-03")]);
        assert_eq!(book.percent, 40.0);
    }

    #[test]
    fn a_copy_takes_the_kindle_books_names_and_one_paper_book_joins_one_kindle_book() {
        let mut held = Record::default();
        held.books.push(kindle_book());
        assert_eq!(held.copy_on_paper(KINDLE, 0, NOW), Err(Refusal::NoPages));
        assert_eq!(
            held.copy_on_paper("B0ELSEWHERE", 300, NOW),
            Err(Refusal::NoKindleBook)
        );
        let added = held.copy_on_paper(KINDLE, 300, ADDED).unwrap();
        let copy = held.paper_book(&added).unwrap();
        assert_eq!(
            (
                copy.title.as_str(),
                copy.author.as_str(),
                copy.language.as_str(),
                copy.pages,
                copy.copy_of.as_str()
            ),
            ("The Kindle Book", "An Author", "en", 300, KINDLE)
        );
        assert_eq!(
            held.paper_copy_of(KINDLE).map(|b| b.added.as_str()),
            Some(ADDED)
        );
        assert_eq!(held.copy_on_paper(KINDLE, 300, NOW), Err(Refusal::Joined));
        let other = held.add_paper_book("Another", "", "", 100, NOW).unwrap();
        assert_eq!(held.join_paper(&other, KINDLE, NOW), Err(Refusal::Joined));
        assert_eq!(
            held.join_paper(&other, "B0ELSEWHERE", NOW),
            Err(Refusal::NoKindleBook)
        );
        assert_eq!(
            held.drawn().record.books.len(),
            2,
            "the Kindle book and the other"
        );

        // `copy_on_paper` takes the names the owner set on the Kindle book, its language tag too.
        let mut held = Record::default();
        held.books.push(kindle_book());
        let set = |field, value: &str| crate::metadata::Metadata {
            edited: NOW.into(),
            key: KINDLE.into(),
            extent: KINDLE_AT,
            field,
            value: Some(value.into()),
            was: None,
        };
        held.metadata = vec![
            set(crate::metadata::Field::Title, "The Book, Retitled"),
            set(crate::metadata::Field::Authors, "Author, An"),
            set(crate::metadata::Field::Tags, "language\tJapanese"),
        ];
        let added = held.copy_on_paper(KINDLE, 300, ADDED).unwrap();
        let copy = held.paper_book(&added).unwrap();
        assert_eq!(
            (
                copy.title.as_str(),
                copy.author.as_str(),
                copy.language.as_str()
            ),
            ("The Book, Retitled", "Author, An", "ja")
        );

        // `join_paper` takes off a mark on a reading the join leaves with no sitting.
        let mut held = record();
        held.mark_paper(ADDED, true, NOW).unwrap();
        let mut book = kindle_book();
        book.restarted_on = vec![day("2026-11-05")];
        held.books.push(book);
        held.join_paper(ADDED, KINDLE, "2026-11-06T08:00:00")
            .unwrap();
        assert!(!held.paper_books[0].finished);
        assert_eq!(held.paper_books[0].edited, "2026-11-06T08:00:00");
    }

    #[test]
    fn separated_or_its_kindle_book_gone_a_paper_book_stands_alone_with_its_passages_and_notes() {
        let mut held = joined();
        let made = held
            .add_paper_highlight(ADDED, "12", "Words on paper", NOW)
            .unwrap();
        let drawn = held.drawn().record;
        let laid = drawn.highlights.iter().find(|h| h.at == made).unwrap();
        assert_eq!(laid.extent, KINDLE_AT);
        let (passage, book) = held.paper_passage(&HighlightId::of(laid)).unwrap();
        let book = book.clone();
        held.add_note(note_on(&book, Some(&passage), "2026-11-05T09:00:00"));
        held.add_note(note_on(&book, None, "2026-11-05T09:30:00"));
        let stats = stats_on(&held, "2026-11-06");
        assert_eq!(stats.books.len(), 1);
        let rows = stats.book_highlights(0);
        let row = rows.iter().find(|r| r.highlight.at == made).unwrap();
        assert_eq!(row.notes.len(), 1, "the note stays under its passage");
        assert_eq!(stats.written.len(), 2);
        assert_eq!(stats.books[0].highlights.len(), 3);

        held.separate_paper(ADDED, "2026-11-06T08:00:00").unwrap();
        assert!(held.paper_books[0].copy_of.is_empty());
        let stats = stats_on(&held, "2026-11-06");
        assert_eq!(stats.books.len(), 2);
        let paper = stats.books.iter().position(|b| b.is_paper()).unwrap();
        assert_eq!(
            (
                stats.books[paper].sittings,
                stats.books[paper].highlights.len()
            ),
            (3, 3)
        );
        assert_eq!(stats.books[1 - paper].sittings, 1);
        assert_eq!(stats.books[1 - paper].paper_seconds, 0);

        let mut gone = joined();
        gone.forget_book(KINDLE_AT, KINDLE);
        let drawn = gone.drawn().record;
        assert_eq!(drawn.books.len(), 1);
        assert!(
            drawn.books[0].is_paper(),
            "drawn on its own, the row still naming the book"
        );
        assert_eq!(gone.paper_books[0].copy_of, KINDLE);
    }
}
