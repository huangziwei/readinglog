//! [`adding`] … [`refusal`]: a paper book as the window writes it: Books' form adding one, its
//! page's [`panel`] of sittings and the marks by its meter ([`standing`]), its editor's pages,
//! cover and deletion ([`editing`], [`jacket`], [`deleting`]), and why a command wrote nothing.

use std::fmt::Write as _;

use readinglog_native::date;
use readinglog_native::lang::counted;
use readinglog_native::paper::{PaperBook, PaperSitting, Refusal};

use super::words::Words;
use super::{Ctx, esc};

/// `adding`: Books' button adding a paper book and the form it opens, hidden until `app.js` shows
/// it: its cover, title, authors, pages, and the Kindle whose record it takes where the folder
/// holds several; in a folder holding none, the button says `no_kindle` and opens nothing.
pub(super) fn adding(cx: &Ctx) -> (String, String) {
    let s = cx.s;
    let w = Words::of(cx.lang);
    let held: Vec<(&str, &str)> = cx
        .serials
        .iter()
        .zip(cx.labels)
        .filter(|(serial, _)| !serial.is_empty())
        .map(|(serial, label)| (serial.as_str(), label.as_str()))
        .collect();
    if held.is_empty() {
        let button = format!(
            "<button type=\"button\" class=\"chip\" data-act=\"no-kindle\" data-said=\"{}\">{}</button>",
            esc(w.no_kindle),
            esc(w.add_paper)
        );
        return (button, String::new());
    }
    let button = format!(
        "<button type=\"button\" class=\"chip\" data-act=\"add-paper\">{}</button>",
        esc(w.add_paper)
    );
    // `well`: the cover, a picture chosen in its dialog or dropped on it, beside the fields;
    // `app.js` puts the picture's path in `cover` and shows it as the book will.
    let mut form = format!(
        "<div class=\"card paperadd\" data-paper-add hidden><h3>{}</h3><div class=\"entry\">\
         <div class=\"jacket\"><button type=\"button\" class=\"well\" data-act=\"pick-cover\" data-cover-drop>\
         <span>{}</span><img alt=\"\" hidden></button>\
         <button type=\"button\" class=\"chip\" data-act=\"unpick-cover\" hidden>{}</button>\
         <input type=\"hidden\" name=\"cover\" value=\"\"></div><div class=\"named\">\
         <label class=\"field\"><span>{}</span><input class=\"box title\" name=\"title\"></label>\
         <label class=\"field\"><span>{}</span><input class=\"box\" name=\"author\"></label>\
         <div class=\"fields\"><label class=\"field\"><span>{}</span>\
         <input class=\"box\" type=\"number\" min=\"1\" step=\"1\" name=\"pages\"></label>",
        esc(w.paper_heading),
        esc(w.drop_cover),
        esc(w.remove_cover),
        esc(w.title_field),
        esc(w.authors_field),
        esc(w.pages_field)
    );
    match held.as_slice() {
        [(serial, _)] => {
            let _ = write!(
                form,
                "<input type=\"hidden\" name=\"kindle\" value=\"{}\">",
                esc(serial)
            );
        }
        many => {
            let _ = write!(
                form,
                "<label class=\"field\"><span>{}</span><select class=\"box\" name=\"kindle\">",
                esc(w.kindle_field)
            );
            for (serial, label) in many {
                let _ = write!(
                    form,
                    "<option value=\"{}\">{}</option>",
                    esc(serial),
                    esc(label)
                );
            }
            form.push_str("</select></label>");
        }
    }
    let _ = write!(
        form,
        "</div></div></div><p class=\"acts\"><button type=\"button\" data-act=\"cancel-paper\">{}</button>\
         <button type=\"button\" class=\"save\" data-act=\"save-paper\">{}</button></p></div>",
        esc(s.cancel),
        esc(w.add)
    );
    (button, form)
}

/// `minute`: the `HH:MM` of `stamp`, a `YYYY-MM-DDTHH:MM:SS` instant.
fn minute(stamp: &str) -> &str {
    stamp.get(11..16).unwrap_or_default()
}

/// `CLOCK`: a field taking a time as `HH:MM` on a 24-hour clock, `[data-clock]` in `app.js`.
const CLOCK: &str = "class=\"box\" type=\"text\" inputmode=\"numeric\" maxlength=\"5\" placeholder=\"--:--\" data-clock";

/// `fields`: a sitting's five fields, each holding what `read` states, `day` its day where it
/// states none, the two times [`CLOCK`] fields, and `max` the book's pages; the form `app.js` reads
/// `log_sitting`'s and `edit_sitting`'s `read` off.
fn fields(w: &Words, read: Option<&PaperSitting>, day: &str, from_page: i64, max: i64) -> String {
    let (day, from, to, opened, closed) = match read {
        Some(r) => (
            date::day_of(&r.from).to_string(),
            minute(&r.from).to_string(),
            minute(&r.to).to_string(),
            r.from_page.to_string(),
            r.to_page.to_string(),
        ),
        None => (
            day.to_string(),
            String::new(),
            String::new(),
            from_page.to_string(),
            String::new(),
        ),
    };
    format!(
        "<div class=\"fields\">\
         <label class=\"field\"><span>{}</span><input class=\"box\" type=\"date\" name=\"day\" value=\"{}\"></label>\
         <label class=\"field\"><span>{}</span><input {CLOCK} name=\"from\" value=\"{}\"></label>\
         <label class=\"field\"><span>{}</span><input {CLOCK} name=\"to\" value=\"{}\"></label>\
         <label class=\"field\"><span>{}</span><input class=\"box\" type=\"number\" min=\"0\" max=\"{max}\" step=\"1\" name=\"from_page\" value=\"{}\"></label>\
         <label class=\"field\"><span>{}</span><input class=\"box\" type=\"number\" min=\"0\" max=\"{max}\" step=\"1\" name=\"to_page\" value=\"{}\"></label></div>",
        esc(w.day_field),
        esc(&day),
        esc(w.from_field),
        esc(&from),
        esc(w.to_field),
        esc(&to),
        esc(w.from_page_field),
        esc(&opened),
        esc(w.to_page_field),
        esc(&closed)
    )
}

/// `LATEST`: the sittings a paper book's panel shows until Show all opens the rest.
const LATEST: usize = 5;

/// `panel`: the paper book at `at`'s own part, its sittings counted on the heading: the form
/// logging one, its from page at the bookmark, over the [`ledger`]; empty for a Kindle book, its
/// pages, cover and deletion standing in [`editing`], [`jacket`] and [`deleting`].
pub(super) fn panel(cx: &Ctx, at: usize) -> String {
    let Some((rows, book)) = cx.paper_of(at) else {
        return String::new();
    };
    let s = cx.s;
    let w = Words::of(cx.lang);
    let today = date::stamp(cx.today, 0);
    let today = date::day_of(&today);
    let read: Vec<&PaperSitting> = rows.paper_sittings_of(&book.added);
    let finished = rows
        .paper_standing(&book.added)
        .is_some_and(|held| held.finished());
    let mut out = format!(
        "<div class=\"paper\" data-kindle=\"{}\" data-added=\"{}\"><section>{}\
         <div class=\"card ledger\" data-chart=\"sittings {}\"><div class=\"entry\" data-log>{}\
         <button type=\"button\" class=\"save\" data-act=\"log-sitting\">{}</button></div>",
        esc(cx.serial(at)),
        esc(&book.added),
        super::book::heading(s.sittings, read.len(), ""),
        esc(&book.added),
        fields(w, None, today, rows.bookmark(&book.added), book.pages),
        esc(w.log_do)
    );
    out.push_str(&ledger(cx, &read, &closing(book, &read, finished)));
    let _ = write!(
        out,
        "</div></section><template id=\"sitting-form\"><div class=\"editor\" data-sitting>{}<p class=\"acts\">\
         <button type=\"button\" data-act=\"delete-sitting\">{}</button>\
         <button type=\"button\" data-act=\"cancel-sitting\">{}</button>\
         <button type=\"button\" class=\"save\" data-act=\"save-sitting\">{}</button></p></div></template></div>",
        fields(w, None, today, 0, book.pages),
        esc(w.delete),
        esc(s.cancel),
        esc(w.save)
    );
    out
}

/// `closing`: the sittings of `read` closing each reading of `book` read through, by the moment
/// each was logged: the newest of each reading set aside, and of the reading standing where
/// `finished`.
fn closing<'a>(book: &PaperBook, read: &[&'a PaperSitting], finished: bool) -> Vec<&'a str> {
    let mut out = Vec::new();
    for reading in 0..=book.restarted.len() {
        let newest = read
            .iter()
            .rfind(|s| s.span().is_some() && book.reading_of(&s.from) == reading);
        if let Some(s) = newest.filter(|_| reading < book.restarted.len() || finished) {
            out.push(s.logged.as_str());
        }
    }
    out
}

/// `ledger`: `read`, oldest first, laid out newest first under a line a month stating its sittings,
/// pages and time, each of `ended` saying Finished; a row past the newest [`LATEST`], and a month
/// holding only those, `past` and hidden, Show all opening them as a ranked chart's.
fn ledger(cx: &Ctx, read: &[&PaperSitting], ended: &[&str]) -> String {
    let s = cx.s;
    let w = Words::of(cx.lang);
    let newest: Vec<&PaperSitting> = read.iter().rev().copied().collect();
    let month_of = |sitting: &PaperSitting| sitting.from.get(..7).unwrap_or_default().to_string();
    let mut out = String::new();
    let mut laid = 0;
    let mut said_day = None;
    for month in newest.chunk_by(|a, b| month_of(a) == month_of(b)) {
        let (year, number) = month_of(month[0]).split_once('-').map_or((0, 0), |(y, m)| {
            (y.parse().unwrap_or(0), m.parse().unwrap_or(0))
        });
        let pages: i64 = month.iter().map(|r| r.to_page - r.from_page).sum();
        let secs: i64 = month
            .iter()
            .filter_map(|r| r.span())
            .map(|(f, t)| t - f)
            .sum();
        let said = [
            counted(s.n_sittings, month.len() as i64),
            counted(w.n_pages, pages),
            date::duration(secs, s),
        ]
        .join(" · ");
        let (class, hidden) = hiding(laid >= LATEST);
        let _ = write!(
            out,
            "<div class=\"month{class}\"{hidden}><b>{}</b><span class=\"said\">{}</span></div>",
            esc(&date::month_name(year, number, s)),
            esc(&said)
        );
        for sitting in month {
            let day = date::parse_day(date::day_of(&sitting.from));
            let stated = (said_day != day).then_some(day).flatten();
            said_day = day;
            let closes = ended.contains(&sitting.logged.as_str());
            out.push_str(&logged(cx, sitting, stated, laid >= LATEST, closes));
            laid += 1;
        }
    }
    if read.len() > LATEST {
        let all = w.show_all.replace("{d}", &read.len().to_string());
        let _ = write!(
            out,
            "<button type=\"button\" class=\"whole\" data-act=\"whole\" data-all=\"{}\" data-top=\"{}\">{}</button>",
            esc(&all),
            esc(&w.show_latest.replace("{d}", &LATEST.to_string())),
            esc(&all)
        );
    }
    out
}

/// `hiding`: the class and the attribute of a row of the ledger, hidden until Show all where it
/// stands `past` the newest [`LATEST`].
fn hiding(past: bool) -> (&'static str, &'static str) {
    match past {
        true => (" past", " hidden"),
        false => ("", ""),
    }
}

/// `editing`: the paper book at `at`'s part of its editor, written with the rest on Save: its
/// pages, and the cover the hero shows while it is open (`jacket`), `uncovered` being the hero's
/// cover with none and `data-covered` saying the book has one; empty for a Kindle book.
pub(super) fn editing(cx: &Ctx, at: usize) -> String {
    let Some((_, book)) = cx.paper_of(at) else {
        return String::new();
    };
    let w = Words::of(cx.lang);
    let covered = match book.cover.is_empty() {
        true => "",
        false => " data-covered",
    };
    format!(
        "<div class=\"paperedit\" data-paper-edit data-kindle=\"{}\" data-added=\"{}\"{covered}>\
         <label class=\"field\"><span>{}</span><input class=\"box\" type=\"number\" min=\"1\" step=\"1\" \
         name=\"pages\" value=\"{}\" data-was=\"{}\"></label><template id=\"uncovered\">{}</template></div>",
        esc(cx.serial(at)),
        esc(&book.added),
        esc(w.pages_field),
        book.pages,
        book.pages,
        cx.made(at)
    )
}

/// `jacket`: the paper book at `at`'s cover on its page, which takes a picture dropped on it into
/// its editor, with Remove the Cover under it while the editor is open and a cover shows; `None`
/// for a Kindle book, whose cover is its own.
pub(super) fn jacket(cx: &Ctx, at: usize) -> Option<String> {
    let (_, book) = cx.paper_of(at)?;
    let remove = match book.cover.is_empty() {
        true => " hidden",
        false => "",
    };
    Some(format!(
        "<div class=\"jacket\"><div class=\"cover\" data-cover-drop>{}</div>\
         <button type=\"button\" class=\"chip\" data-act=\"remove-paper-cover\"{remove}>{}</button></div>",
        cx.cover(at),
        esc(Words::of(cx.lang).remove_cover)
    ))
}

/// `standing`: the paper book at `at`'s meter, `meter` beside the acts its reading's
/// `paper::Standing` offers: Mark Finished, or Mark Unfinished where the mark alone finished it,
/// and Restart once finished; `None` for a Kindle book.
pub(super) fn standing(cx: &Ctx, at: usize, meter: &str) -> Option<String> {
    let (rows, book) = cx.paper_of(at)?;
    let s = cx.s;
    let held = rows.paper_standing(&book.added).unwrap_or_default();
    let act = |act: &str, finished: &str, label: &str| {
        format!(
            "<button type=\"button\" class=\"chip\" data-act=\"{act}\"{finished}>{}</button>",
            esc(label)
        )
    };
    let mut acts = String::new();
    if held.can_mark() {
        acts.push_str(&act("mark-paper", " data-finished", s.mark_finished));
    }
    if held.can_unmark() {
        acts.push_str(&act("mark-paper", "", s.mark_unfinished));
    }
    if held.finished() {
        acts.push_str(&act("restart-paper", "", s.restart));
    }
    Some(format!(
        "<div class=\"standing\" data-kindle=\"{}\" data-added=\"{}\">{meter}<span class=\"marks\">{acts}</span></div>",
        esc(cx.serial(at)),
        esc(&book.added)
    ))
}

/// `deleting`: Delete This Book…, the paper book at `at`'s, first of its editor's buttons; empty
/// for a Kindle book.
pub(super) fn deleting(cx: &Ctx, at: usize) -> String {
    match cx.paper_of(at) {
        Some(_) => format!(
            "<button type=\"button\" data-act=\"delete-paper\">{}</button>",
            esc(Words::of(cx.lang).delete_paper)
        ),
        None => String::new(),
    }
}

/// `logged`: one sitting as its [`ledger`] row: `day` on that day's newest, its minutes, its pages
/// after Finished where it `closes` a reading read through, how long it ran and Edit, its fields in
/// its data for `app.js`'s editor; hidden until Show all where `past`.
fn logged(cx: &Ctx, sitting: &PaperSitting, day: Option<i64>, past: bool, closes: bool) -> String {
    let s = cx.s;
    let w = Words::of(cx.lang);
    let secs = sitting.span().map_or(0, |(from, to)| to - from);
    let pages = w
        .pages_span
        .replace("{a}", &sitting.from_page.to_string())
        .replace("{b}", &sitting.to_page.to_string());
    let ended = match closes {
        true => format!("<b class=\"ended\">{}</b>", esc(s.shelf_finished)),
        false => String::new(),
    };
    let (class, hidden) = hiding(past);
    format!(
        "<div class=\"sitting{class}\"{hidden} data-logged=\"{}\" data-day=\"{}\" data-from=\"{}\" \
         data-to=\"{}\" data-from-page=\"{}\" data-to-page=\"{}\"><span class=\"day\">{}</span>\
         <span class=\"time\">{}–{}</span><span class=\"pages\">{ended}{}</span><span class=\"length\">{}</span>\
         <button type=\"button\" class=\"edit\" data-act=\"edit-sitting\">{}</button></div>",
        esc(&sitting.logged),
        esc(date::day_of(&sitting.from)),
        esc(minute(&sitting.from)),
        esc(minute(&sitting.to)),
        sitting.from_page,
        sitting.to_page,
        esc(&day.map(|day| date::short_day(day, s)).unwrap_or_default()),
        esc(minute(&sitting.from)),
        esc(minute(&sitting.to)),
        esc(&pages),
        esc(&date::duration(secs, s)),
        esc(w.edit)
    )
}

/// `refusal`: why a paper book, its cover, a sitting or a highlight was not written, in the
/// window's words, where `err` is a `Refusal`, `paper::NoKindle` or `paper::NotAPicture`; `None`
/// for any other failure.
pub fn refusal(err: &anyhow::Error, w: &Words) -> Option<&'static str> {
    if err.downcast_ref::<crate::paper::NoKindle>().is_some() {
        return Some(w.no_kindle);
    }
    if err.downcast_ref::<crate::paper::NotAPicture>().is_some() {
        return Some(w.not_a_picture);
    }
    Some(match err.downcast_ref::<Refusal>()? {
        Refusal::Untitled => w.refused_untitled,
        Refusal::NoPages => w.refused_no_pages,
        Refusal::UnderLogged => w.refused_under_logged,
        Refusal::NotAnInstant => w.refused_not_an_instant,
        Refusal::Backwards => w.refused_backwards,
        Refusal::TooLong => w.refused_too_long,
        Refusal::Ahead => w.refused_ahead,
        Refusal::Pages => w.refused_pages,
        Refusal::Overlaps => w.refused_overlaps,
        Refusal::Unread => w.refused_unread,
        Refusal::Unfinished => w.refused_unfinished,
        Refusal::NoWords => w.refused_no_words,
        Refusal::NoBook | Refusal::NoSitting | Refusal::NoHighlight => w.refused_gone,
    })
}
