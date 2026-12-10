//! [`adding`] … [`refusal`]: a paper book as the window writes it: Books' form adding one, its
//! [`panel`], [`standing`], [`editing`], [`jacket`] and [`deleting`], on a Kindle book's page where
//! joined to it ([`copying`] offering that), and why a command wrote nothing.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, InteractiveElement, IntoElement, ObjectFit, ParentElement, SharedString,
    Styled, StyledImage, div, img, px, relative,
};

use readinglog_native::date;
use readinglog_native::identify::normalise;
use readinglog_native::lang::counted;
use readinglog_native::paper::{self, Kindle, PaperBook, PaperSitting, Refusal};

use super::act::{Act, Editing, Key, Sitting};
use super::look::Look;
use super::style::{self, SEMIBOLD, c, drop, white};
use super::words::Words;
use super::{Ctx, labelled, language_of, or_page};

/// `adding`: Books' button adding a paper book, and the form it opens while [`Editing::PaperAdd`]
/// holds: its cover, title, authors, pages, and the Kindle whose record it takes where the folder
/// holds several; in a folder holding none, the button says `no_kindle` and opens nothing.
pub(super) fn adding(cx: &Ctx) -> (AnyElement, Option<AnyElement>) {
    let look = &cx.look;
    let w = cx.w;
    let held: Vec<(&str, &str)> = cx
        .serials
        .iter()
        .zip(cx.labels)
        .filter(|(serial, _)| !serial.is_empty())
        .map(|(serial, label)| (serial.as_str(), label.as_str()))
        .collect();
    let act = match held.is_empty() {
        true => Act::NoKindle(w.no_kindle.to_string()),
        false => Act::AddPaper,
    };
    let button = cx
        .ui
        .on(style::chip(look, false).id("add-paper"), act)
        .child(w.add_paper)
        .into_any_element();
    if held.is_empty() || !matches!(cx.held.editing, Some(Editing::PaperAdd)) {
        return (button, None);
    }
    let cover = cx.held.cover.as_ref();
    let shown = match cover {
        Some(cover) => img(cover.shown.clone())
            .size_full()
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => div().min_w_0().child(w.drop_cover).into_any_element(),
    };
    let well = cx
        .ui
        .on(
            div()
                .id("pick-cover")
                .w_full()
                .aspect_ratio(2. / 3.)
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .rounded(px(5.))
                .text_size(px(12.))
                .line_height(relative(1.35))
                .text_center()
                .map(|this| match cover {
                    Some(_) => this.shadow(vec![
                        drop(2., 4., 0., gpui::hsla(0., 0., 0., 0.14)),
                        drop(8., 20., 0., gpui::hsla(0., 0., 0., 0.14)),
                    ]),
                    None => this
                        .p(px(10.))
                        .border_2()
                        .border_dashed()
                        .border_color(c(look.rule))
                        .bg(c(look.card))
                        .text_color(c(look.soft))
                        .hover(|this| this.border_color(c(look.accent)).text_color(c(look.ink))),
                }),
            Act::PickCover,
        )
        .child(shown);
    let well = cx.track(
        "well",
        div()
            .w_full()
            .child(well)
            .when(cx.held.lit == Some(false), |this| {
                this.child(over(look, 5.))
            }),
    );
    let unpick = cover.map(|_| {
        cx.ui
            .on(
                style::chip(look, false).id("unpick-cover"),
                Act::UnpickCover,
            )
            .child(w.remove_cover)
    });
    let jacket = div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(8.))
        .child(well)
        .children(unpick);
    let field = |label: &str, name: &'static str, title: bool| {
        let boxed = cx.boxed(Key::Paper(name), String::new, |_| {});
        let boxed = match title {
            true => style::serif(boxed, &cx.tag)
                .text_size(px(22.))
                .font_weight(SEMIBOLD),
            false => boxed,
        };
        labelled(look, label.to_string(), boxed)
    };
    let width = (cx.width + 40.0).min(640.0);
    let named_width = width - 40.0 - 120.0 - 22.0;
    let kindle = (held.len() > 1).then(|| {
        let chosen = cx.held.kindle.as_deref().unwrap_or(held[0].0);
        let chips = held.iter().enumerate().map(|(nth, (serial, label))| {
            cx.ui
                .on(
                    style::chip(look, *serial == chosen).id(("paper-kindle", nth)),
                    Act::PaperKindle(serial.to_string()),
                )
                .child(label.to_string())
        });
        labelled(look, w.kindle_field, style::chips().children(chips))
    });
    let fields = div()
        .grid()
        .grid_cols(cx.columns(named_width, 180.0, 12.0))
        .gap_x(px(12.))
        .child(field(w.pages_field, "pages", false))
        .children(kindle);
    let named = div()
        .flex_1()
        .min_w_0()
        .child(field(w.title_field, "title", true))
        .child(field(w.authors_field, "author", false))
        .child(fields);
    let acts = div()
        .flex()
        .justify_end()
        .gap(px(6.))
        .child(
            cx.ui
                .on(style::act(look).id("cancel-paper"), Act::Cancel)
                .child(cx.s.cancel),
        )
        .child(
            cx.ui
                .on(style::button(look).id("save-paper"), Act::SavePaper)
                .child(w.add),
        );
    let form = style::card(look)
        .mt(px(16.))
        .max_w(px(640.))
        .child(heading(look, w.paper_heading))
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(22.))
                .mb(px(4.))
                .child(div().flex_none().w(px(120.)).child(jacket))
                .child(named),
        )
        .child(acts)
        .into_any_element();
    (button, Some(form))
}

/// `heading`: a card's name in small soft capitals.
fn heading(look: &Look, name: &str) -> Div {
    div()
        .mb(px(14.))
        .text_size(px(12.))
        .font_weight(SEMIBOLD)
        .text_color(c(look.soft))
        .child(style::upper(name))
}

/// `over`: the dashed ring round the cover a picture dragged over the window lands on,
/// 4 px out from its box, its corners `round`.
fn over(look: &Look, round: f32) -> Div {
    div()
        .absolute()
        .top(px(-7.))
        .left(px(-7.))
        .right(px(-7.))
        .bottom(px(-7.))
        .rounded(px(round + 7.))
        .border(px(3.))
        .border_dashed()
        .border_color(c(look.accent))
}

/// `minute`: the `HH:MM` of `stamp`, a `YYYY-MM-DDTHH:MM:SS` instant.
fn minute(stamp: &str) -> &str {
    stamp.get(11..16).unwrap_or_default()
}

/// `FIELDS`: a sitting's five fields, by the name each takes.
const FIELDS: [&str; 5] = ["day", "from", "to", "from_page", "to_page"];

/// `fields`: a sitting's five fields `room` wide, each the field `key` names holding `values` once
/// made: its day, stepped by its arrows, the two times on a 24-hour clock, stepped too, and its
/// pages; laid as many to a row as fit 110 px wide.
fn fields(cx: &Ctx, key: fn(&'static str) -> Key, values: [String; 5], room: f32) -> Div {
    let look = &cx.look;
    let w = cx.w;
    let labels = [
        w.day_field,
        w.from_field,
        w.to_field,
        w.from_page_field,
        w.to_page_field,
    ];
    let columns = cx.columns(room, 110.0, 12.0).min(5);
    let boxes = values.into_iter().enumerate().map(|(n, value)| {
        let boxed = cx.boxed(
            key(FIELDS[n]),
            || value,
            |field| {
                field.set_steps(n < 3);
                if n == 1 || n == 2 {
                    field.set_placeholder("--:--");
                }
            },
        );
        labelled(look, labels[n], boxed)
    });
    div()
        .grid()
        .grid_cols(columns)
        .gap_x(px(12.))
        .children(boxes)
}

/// `LATEST`: the sittings a paper book's panel shows until Show all opens the rest.
const LATEST: usize = 5;

/// `joined`: whether the book at `at`, holding a paper book, is the Kindle book it is joined to.
fn joined(cx: &Ctx, at: usize) -> bool {
    !cx.stats.books[at].is_paper()
}

/// `panel`: the paper book at `at`'s sittings, counted on the heading (Sittings on Paper on a
/// Kindle book it is joined to): the fields logging one from the bookmark over the [`ledger`],
/// `width` inside its card; `None` for a Kindle book read on the Kindle alone.
pub(super) fn panel(cx: &Ctx, at: usize, width: f32) -> Option<AnyElement> {
    let (rows, book) = cx.paper_of(at)?;
    let look = &cx.look;
    let s = cx.s;
    let w = cx.w;
    let (name, kindle) = match joined(cx, at) {
        true => (w.paper_sittings, rows.kindle_of(book)),
        false => (s.sittings, None),
    };
    let today = date::stamp(cx.today, 0);
    let today = date::day_of(&today).to_string();
    let read: Vec<&PaperSitting> = rows.paper_sittings_of(&book.added);
    let finished = rows
        .paper_standing(&book.added)
        .is_some_and(|held| held.finished());
    let serial = cx.serial(at).to_string();
    let save = 36.0 + super::plot::wide(w.log_do, 13.0);
    let entry = div()
        .flex()
        .items_end()
        .gap(px(12.))
        .child(div().flex_1().min_w_0().child(fields(
            cx,
            Key::Log,
            [
                today,
                String::new(),
                String::new(),
                rows.bookmark(&book.added).to_string(),
                String::new(),
            ],
            width - save - 12.0,
        )))
        .child(
            cx.ui
                .on(
                    div()
                        .id("log-sitting")
                        .flex_none()
                        .h(px(36.))
                        .mb(px(12.))
                        .px(px(18.))
                        .rounded(px(8.))
                        .bg(c(look.accent))
                        .text_color(white())
                        .text_size(px(13.))
                        .font_weight(SEMIBOLD)
                        .flex()
                        .items_center(),
                    Act::LogSitting {
                        kindle: serial.clone(),
                        added: book.added.clone(),
                    },
                )
                .child(w.log_do),
        );
    let ended = closing(book, &read, finished, kindle.as_ref());
    let ledger = style::card(look)
        .pt(px(16.))
        .px(px(20.))
        .pb(px(6.))
        .child(entry)
        .children(ledger(cx, &serial, book, &read, &ended, width));
    Some(
        style::section()
            .mt(px(26.))
            .child(super::book::heading(cx, name, read.len(), Vec::new()))
            .child(ledger)
            .into_any_element(),
    )
}

/// `closing`: the sittings of `read` closing each reading of `book` read through, by the moment
/// logged: the newest of each reading set aside, and of the standing one where `finished`; none
/// where a later sitting on `kindle`, the Kindle book `book` is joined to, closed the reading.
fn closing<'a>(
    book: &PaperBook,
    read: &[&'a PaperSitting],
    finished: bool,
    kindle: Option<&Kindle>,
) -> Vec<&'a str> {
    let mut out = Vec::new();
    for reading in 0..=book.restarted.len() {
        let newest = read
            .iter()
            .rfind(|s| s.span().is_some() && book.reading_of(&s.from) == reading);
        let Some(s) = newest.filter(|_| reading < book.restarted.len() || finished) else {
            continue;
        };
        let closed = s.span().map_or(0, |(_, to)| to);
        let until = book
            .restarted
            .get(reading)
            .and_then(|at| paper::instant(at));
        let later = kindle.is_some_and(|k| {
            k.spans
                .iter()
                .any(|(opened, shut)| *shut > closed && until.is_none_or(|u| *opened < u))
        });
        if !later {
            out.push(s.logged.as_str());
        }
    }
    out
}

/// `ledger`: `read`, oldest first, laid out newest first under a line a month stating its
/// sittings, pages and time, each of `ended` saying Finished; a row past the newest [`LATEST`],
/// and a month holding only those, held back until Show all opens them as a ranked chart's.
fn ledger(
    cx: &Ctx,
    serial: &str,
    book: &PaperBook,
    read: &[&PaperSitting],
    ended: &[&str],
    width: f32,
) -> Vec<AnyElement> {
    let look = &cx.look;
    let s = cx.s;
    let w = cx.w;
    let chart = format!("sittings {}", book.added);
    let whole = cx.held.whole.contains(&chart);
    let newest: Vec<&PaperSitting> = read.iter().rev().copied().collect();
    let month_of = |sitting: &PaperSitting| sitting.from.get(..7).unwrap_or_default().to_string();
    let mut out: Vec<AnyElement> = Vec::new();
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
        if laid < LATEST || whole {
            out.push(
                div()
                    .flex()
                    .items_start()
                    .gap(px(12.))
                    .pt(px(14.))
                    .pb(px(6.))
                    .border_t_1()
                    .border_color(c(look.rule))
                    .text_size(px(11.))
                    .text_color(c(look.soft))
                    .child(
                        div()
                            .font_weight(SEMIBOLD)
                            .mt(style::sink(11., 12.))
                            .child(style::upper(&date::month_name(year, number, s))),
                    )
                    .child(
                        div()
                            .ml_auto()
                            .text_size(px(12.))
                            .text_color(c(look.faint))
                            .child(said),
                    )
                    .into_any_element(),
            );
        }
        for (nth, sitting) in month.iter().enumerate() {
            let day = date::parse_day(date::day_of(&sitting.from));
            let stated = (said_day != day).then_some(day).flatten();
            said_day = day;
            let closes = ended.contains(&sitting.logged.as_str());
            if laid < LATEST || whole {
                out.push(logged(cx, serial, sitting, stated, closes, nth == 0, width));
            }
            laid += 1;
        }
    }
    if read.len() > LATEST {
        let said = match whole {
            true => w.show_latest.replace("{d}", &LATEST.to_string()),
            false => w.show_all.replace("{d}", &read.len().to_string()),
        };
        out.push(
            super::metadata::whole_button(cx, &chart)
                .w_full()
                .mt_0()
                .pt(px(10.))
                .pb(px(8.))
                .border_t_1()
                .border_color(c(look.rule))
                .child(said)
                .into_any_element(),
        );
    }
    out
}

/// `editing`: the paper book at `at`'s part of its editor, saved with the rest: its pages, the
/// cover standing on the hero ([`jacket`]); `None` for a Kindle book read on the Kindle alone.
pub(super) fn editing(cx: &Ctx, at: usize) -> Option<AnyElement> {
    let (_, book) = cx.paper_of(at)?;
    let pages = book.pages.to_string();
    Some(
        div()
            .w(px(140.))
            .child(labelled(
                &cx.look,
                cx.w.pages_field,
                cx.boxed(Key::Meta("pages"), || pages, |_| {}),
            ))
            .into_any_element(),
    )
}

/// `jacket`: the paper book at `at`'s cover on its page, which takes a picture dropped on it into
/// its editor: the picture the editor stages in its place, or none where it takes the cover off;
/// Remove the Cover under it while the editor stands open and a cover shows. `None` for a Kindle
/// book, whose cover is its own, a paper book joined to it or not.
pub(super) fn jacket(cx: &Ctx, at: usize) -> Option<AnyElement> {
    let (_, book) = cx.paper_of(at).filter(|_| !joined(cx, at))?;
    let look = &cx.look;
    let editing = matches!(cx.held.editing, Some(Editing::Meta));
    let staged = cx.held.staged.as_ref();
    let shown = match (staged, cx.held.off) {
        (Some(staged), _) => img(staged.shown.clone())
            .size_full()
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        (None, true) => cx.made(at, true),
        (None, false) => cx.cover(at, true),
    };
    let cover = super::book::cover_box(look)
        .w(px(168.))
        .rounded(px(5.))
        .shadow(vec![
            drop(2., 4., 0., gpui::hsla(0., 0., 0., 0.14)),
            drop(12., 28., 0., gpui::hsla(0., 0., 0., 0.16)),
        ])
        .child(shown);
    let cover = cx.track(
        "cover",
        div()
            .child(cover)
            .when(cx.held.lit == Some(true), |this| this.child(over(look, 5.))),
    );
    let covered = staged.is_some() || (!book.cover.is_empty() && !cx.held.off);
    let remove = (editing && covered).then(|| {
        cx.ui
            .on(
                style::chip(look, false).id("remove-paper-cover"),
                Act::RemovePaperCover,
            )
            .child(cx.w.remove_cover)
    });
    Some(
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .child(cover)
            .children(remove)
            .into_any_element(),
    )
}

/// `standing`: the paper book at `at`'s meter, `meter` beside the acts `paper::Standing` offers:
/// Mark Finished, Mark Unfinished where the mark alone finished it, Restart once finished, none
/// where the Kindle finished a shared reading; [`copying`]'s for a Kindle book read alone.
pub(super) fn standing(cx: &Ctx, at: usize, meter: Div) -> AnyElement {
    let Some((rows, book)) = cx.paper_of(at) else {
        return copying(cx, at, meter);
    };
    let look = &cx.look;
    let s = cx.s;
    let held = rows.paper_standing(&book.added).unwrap_or_default();
    let serial = cx.serial(at).to_string();
    let chip = |id: &'static str, act: Act, label: &str| {
        cx.ui
            .on(style::chip(look, false).id(id), act)
            .child(label.to_string())
    };
    let mut marks = div().flex().gap(px(6.));
    if held.can_mark() {
        marks = marks.child(chip(
            "mark-paper",
            Act::MarkPaper {
                kindle: serial.clone(),
                added: book.added.clone(),
                finished: true,
            },
            s.mark_finished,
        ));
    }
    if held.can_unmark() {
        marks = marks.child(chip(
            "unmark-paper",
            Act::MarkPaper {
                kindle: serial.clone(),
                added: book.added.clone(),
                finished: false,
            },
            s.mark_unfinished,
        ));
    }
    if held.can_restart() {
        marks = marks.child(chip(
            "restart-paper",
            Act::RestartPaper {
                kindle: serial.clone(),
                added: book.added.clone(),
            },
            s.restart,
        ));
    }
    stood(meter, marks).into_any_element()
}

/// `stood`: `meter` and `marks` side by side, wrapping once the meter would stand
/// narrower than 320 px.
fn stood(meter: Div, marks: Div) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(14.))
        .gap_y(px(8.))
        .child(meter.flex_grow(1.).flex_shrink_1().flex_basis(px(320.)))
        .child(marks)
}

/// `copying`: the Kindle book at `at`'s meter, `meter` beside Read on Paper…, and while
/// [`Editing::PaperCopy`] holds, its card: the pages of a paper book to add as its copy, or the
/// paper books standing alone in its Kindle's record to join, any titled as the book first;
/// `meter` alone where no paper book can join it.
fn copying(cx: &Ctx, at: usize, meter: Div) -> AnyElement {
    let book = &cx.stats.books[at];
    let serial = cx.serial(at);
    let key = crate::kindles::key_origin(&book.cde_key).1;
    let Some(rows) = cx
        .rows_of(at)
        .filter(|rows| !book.is_paper() && !serial.is_empty() && rows.can_copy(key))
    else {
        return meter.into_any_element();
    };
    let look = &cx.look;
    let w = cx.w;
    let marks = div().flex().gap(px(6.)).child(
        cx.ui
            .on(
                style::chip(look, false).id("read-on-paper"),
                Act::ReadOnPaper,
            )
            .child(w.read_on_paper),
    );
    let standing = stood(meter, marks);
    if !matches!(cx.held.editing, Some(Editing::PaperCopy)) {
        return standing.into_any_element();
    }
    let title = normalise(&book.title);
    let mut alone: Vec<&PaperBook> = rows
        .paper_books
        .iter()
        .filter(|b| !b.deleted && b.copy_of.is_empty())
        .collect();
    alone.sort_by_key(|b| normalise(&b.title) != title);
    let joins = (!alone.is_empty()).then(|| {
        let chips = alone.iter().enumerate().map(|(nth, paper)| {
            let tag = language_of(&paper.language, &paper.title);
            cx.ui
                .on(
                    style::tagged(style::chip(look, false), or_page(&tag, ""))
                        .id(SharedString::from(format!("join-{nth}"))),
                    Act::JoinPaper {
                        kindle: serial.to_string(),
                        added: paper.added.clone(),
                        key: key.to_string(),
                    },
                )
                .child(paper.title.clone())
        });
        div()
            .mt(px(14.))
            .pt(px(14.))
            .border_t_1()
            .border_color(c(look.rule))
            .child(style::lede(look).mb(px(10.)).child(w.join_lede))
            .child(style::chips().children(chips))
    });
    let card = style::card(look)
        .mt(px(16.))
        .max_w(px(520.))
        .child(heading(look, w.copy_heading))
        .child(style::lede(look).mb(px(12.)).child(w.copy_lede))
        .child(div().max_w(px(180.)).child(labelled(
            look,
            w.pages_field,
            cx.boxed(Key::Copy, String::new, |_| {}),
        )))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(6.))
                .child(
                    cx.ui
                        .on(style::act(look).id("cancel-copy"), Act::Cancel)
                        .child(cx.s.cancel),
                )
                .child(
                    cx.ui
                        .on(
                            style::button(look).id("save-copy"),
                            Act::SaveCopy {
                                kindle: serial.to_string(),
                                key: key.to_string(),
                            },
                        )
                        .child(w.add),
                ),
        )
        .children(joins);
    div().child(standing).child(card).into_any_element()
}

/// `deleting`: Delete This Book…, the paper book at `at`'s, first of its editor's buttons, and
/// Separate the Paper Book… on a Kindle book a paper book is joined to; `None` for a Kindle book
/// read on the Kindle alone.
pub(super) fn deleting(cx: &Ctx, at: usize) -> Option<AnyElement> {
    let (_, book) = cx.paper_of(at)?;
    let w = cx.w;
    let kindle = cx.serial(at).to_string();
    let added = book.added.clone();
    let (id, act, said) = match joined(cx, at) {
        true => (
            "separate-paper",
            Act::SeparatePaper { kindle, added },
            w.separate_paper,
        ),
        false => (
            "delete-paper",
            Act::DeletePaper { kindle, added },
            w.delete_paper,
        ),
    };
    Some(
        cx.ui
            .on(style::act(&cx.look).id(id).mr_auto(), act)
            .child(said)
            .into_any_element(),
    )
}

/// `logged`: one sitting as its [`ledger`] row on the Kindle `serial`: `day` on that day's newest,
/// its minutes, its pages after Finished where it `closes` a reading read through, how long it ran
/// and Edit; while [`Editing::Sitting`] holds it, its editor in the row's place, `width` wide.
/// `first` of its month, no rule over it.
fn logged(
    cx: &Ctx,
    serial: &str,
    sitting: &PaperSitting,
    day: Option<i64>,
    closes: bool,
    first: bool,
    width: f32,
) -> AnyElement {
    let look = &cx.look;
    let s = cx.s;
    let w = cx.w;
    let row = div()
        .when(!first, |this| this.border_t_1().border_color(c(look.rule)))
        .text_size(px(13.));
    let open =
        matches!(&cx.held.editing, Some(Editing::Sitting(open)) if open.logged == sitting.logged);
    if open {
        let editor = div()
            .child(fields(
                cx,
                Key::Sitting,
                [
                    date::day_of(&sitting.from).to_string(),
                    minute(&sitting.from).to_string(),
                    minute(&sitting.to).to_string(),
                    sitting.from_page.to_string(),
                    sitting.to_page.to_string(),
                ],
                width,
            ))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.))
                    .child(
                        cx.ui
                            .on(
                                style::act(look).id("delete-sitting").mr_auto(),
                                Act::DeleteSitting {
                                    kindle: serial.to_string(),
                                    logged: sitting.logged.clone(),
                                },
                            )
                            .child(w.delete),
                    )
                    .child(
                        cx.ui
                            .on(style::act(look).id("cancel-sitting"), Act::Cancel)
                            .child(s.cancel),
                    )
                    .child(
                        cx.ui
                            .on(style::button(look).id("save-sitting"), Act::SaveSitting)
                            .child(w.save),
                    ),
            );
        return row.pt(px(12.)).pb(px(8.)).child(editor).into_any_element();
    }
    let secs = sitting.span().map_or(0, |(from, to)| to - from);
    let pages = w
        .pages_span
        .replace("{a}", &sitting.from_page.to_string())
        .replace("{b}", &sitting.to_page.to_string());
    let ended = closes.then(|| {
        div()
            .text_size(px(12.))
            .mt(style::sink(12., 13.))
            .font_weight(SEMIBOLD)
            .text_color(c(look.ink))
            .child(s.shelf_finished)
    });
    let edit = cx
        .ui
        .on(
            div()
                .id(SharedString::from(format!(
                    "edit-sitting-{}",
                    sitting.logged
                )))
                .flex_none()
                .text_size(px(12.))
                .mt(style::sink(12., 13.))
                .text_color(c(look.soft))
                .hover(|this| this.text_color(c(look.ink)))
                .invisible()
                .group_hover("sitting", |this| this.visible()),
            Act::EditSitting(Box::new(Sitting {
                kindle: serial.to_string(),
                logged: sitting.logged.clone(),
                day: date::day_of(&sitting.from).to_string(),
                from: minute(&sitting.from).to_string(),
                to: minute(&sitting.to).to_string(),
                from_page: sitting.from_page.to_string(),
                to_page: sitting.to_page.to_string(),
            })),
        )
        .child(w.edit);
    row.group("sitting")
        .flex()
        .items_start()
        .gap(px(12.))
        .py(px(7.))
        .child(
            div()
                .flex_none()
                .w(px(80.))
                .child(day.map(|day| date::short_day(day, s)).unwrap_or_default()),
        )
        .child(
            div()
                .flex_none()
                .w(px(96.))
                .text_color(c(look.soft))
                .child(format!("{}–{}", minute(&sitting.from), minute(&sitting.to))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .justify_end()
                .items_start()
                .gap(px(10.))
                .text_color(c(look.soft))
                .children(ended)
                .child(pages),
        )
        .child(
            div()
                .flex_none()
                .w(px(80.))
                .text_right()
                .child(date::duration(secs, s)),
        )
        .child(edit)
        .into_any_element()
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
        Refusal::KindleFinished => w.refused_kindle_finished,
        Refusal::Joined => w.refused_joined,
        Refusal::NoBook | Refusal::NoSitting | Refusal::NoHighlight | Refusal::NoKindleBook => {
            w.refused_gone
        }
    })
}
