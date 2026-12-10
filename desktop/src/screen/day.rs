//! One day, as the Kindle's Today and a day picked off Rhythm state it: three
//! figures, the twenty-four hours with the reading along them, and each book
//! read on it a row; and the highlights made on it.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, IntoElement, ParentElement, SharedString, Styled, div, hsla, px, relative,
};

use readinglog_native::date;
use readinglog_native::view::{covered, highlights_said, home, rhythm};

use super::rhythm::{arrow, named, spannav};
use super::style::{self, SEMIBOLD, c, drop};
use super::{Ctx, Route, chart, language_of};

/// `day` in full: `today` states `home::today_figures`, the current streak
/// among them, and a picked day `rhythm::day_figures`.
pub(super) fn page(cx: &Ctx, day: i64, today: bool) -> AnyElement {
    let s = cx.s;
    let stated = match today {
        true => home::today_figures(cx.stats, day, s),
        false => rhythm::day_figures(cx.stats, day, s),
    };
    let timeline = chart::timeline(&cx.stats.day_blocks(day), &cx.look, cx.width, s, &cx.tag);
    div()
        .child(super::rhythm::head(cx, None, day))
        .child(nav(cx, day))
        .child(figures(cx, &stated).mt(px(6.)).mb(px(22.)))
        .child(style::card(&cx.look).child(timeline.draw("timeline", cx.ui)))
        .child(books(cx, day))
        .children(highlights(cx, day))
        .into_any_element()
}

/// `figures`: each figure over its name, 34 px apart.
pub(super) fn figures<S: AsRef<str>>(cx: &Ctx, stated: &[(String, S)]) -> Div {
    let look = &cx.look;
    div()
        .flex()
        .gap(px(34.))
        .children(stated.iter().map(|(value, name)| {
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(20.))
                        .font_weight(SEMIBOLD)
                        .child(value.clone()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(look.soft))
                        .child(name.as_ref().to_string()),
                )
        }))
}

/// The day's name between the arrows onto the day either side, an arrow
/// standing only where the record holds a day that way, and `s.now` where
/// `day` is not `cx.today`.
fn nav(cx: &Ctx, day: i64) -> Div {
    let prev = (day > cx.opened).then(|| Route::Day(day - 1));
    let next = (day < cx.today).then(|| Route::Day(day + 1));
    cx.drawn.borrow_mut().arrows = (prev.clone(), next.clone());
    spannav()
        .child(arrow(cx, "prev", "‹", prev))
        .child(named(cx, date::long_day(day, cx.s)))
        .child(arrow(cx, "next", "›", next))
        .when(day != cx.today, |this| {
            this.child(cx.chip("now", Route::Day(cx.today), cx.s.now, false))
        })
}

/// The books read on `day`, longest first, a row each as the Kindle's day
/// list draws it, and the unidentified books' note under them.
fn books(cx: &Ctx, day: i64) -> Div {
    let s = cx.s;
    let mut read = cx.stats.book_totals(day..=day);
    covered(cx.stats, cx.uncovered, &mut read);
    let head = style::section_head(
        &cx.look,
        s.what_was_read,
        Some(date::duration(cx.stats.day_seconds(day), s)),
    );
    let body = match read.is_empty() {
        true => style::lede(&cx.look)
            .child(s.nothing_read)
            .into_any_element(),
        false => {
            let last = read.len() - 1;
            style::card(&cx.look)
                .py(px(6.))
                .flex()
                .flex_col()
                .children(
                    read.iter()
                        .enumerate()
                        .map(|(nth, (at, secs))| row(cx, day, *at, *secs, nth == last)),
                )
                .into_any_element()
        }
    };
    style::section()
        .child(head)
        .child(body)
        .children(cx.unidentified(day..=day))
}

/// One book of `day`: its cover, title, author, Kindle and that day's
/// highlights, the time read, the band at the day's close, and its own
/// stretches under the day's hours.
fn row(cx: &Ctx, day: i64, at: usize, secs: i64, last: bool) -> AnyElement {
    let s = cx.s;
    let look = &cx.look;
    let book = &cx.stats.books[at];
    let marks = highlights_said(s, cx.stats.highlights_counted_on(at, day));
    let mut under = div()
        .mt(px(1.))
        .mb(px(6.))
        .text_size(px(12.))
        .text_color(c(look.soft))
        .flex()
        .flex_wrap();
    let mut parts: Vec<AnyElement> = Vec::new();
    if !book.author.is_empty() {
        parts.push(
            style::tagged(div(), &language_of(&book.language, &book.author))
                .child(book.author.clone())
                .into_any_element(),
        );
    }
    if let Some(kindle) = cx.kindle(at) {
        parts.push(div().child(kindle.to_string()).into_any_element());
    }
    if !marks.is_empty() {
        parts.push(div().child(marks).into_any_element());
    }
    for (nth, part) in parts.into_iter().enumerate() {
        if nth > 0 {
            under = under.child(div().child(" · "));
        }
        under = under.child(part);
    }
    let band = |width: i64| {
        div()
            .flex_1()
            .h(px(4.))
            .rounded(px(2.))
            .bg(c(look.l0))
            .overflow_hidden()
            .child(
                div()
                    .h_full()
                    .w(relative(width as f32 / 100.0))
                    .bg(c(look.accent)),
            )
    };
    let figure = |said: String, done: bool| {
        div()
            .text_size(px(12.))
            .font_weight(SEMIBOLD)
            .text_color(c(if done { look.ink } else { look.soft }))
            .child(said)
    };
    let meter = match (
        cx.stats.percent_over(at, day..=day),
        cx.stats.finished_on(at, day),
    ) {
        (_, true) => Some((band(100), figure(s.shelf_finished.to_string(), true))),
        (Some(percent), false) => Some((
            band(percent.clamp(0, 100)),
            figure(s.percent_plain.replace("{d}", &percent.to_string()), false),
        )),
        (None, false) => None,
    };
    let words = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            style::tagged(div(), &language_of(&book.language, &book.title))
                .text_size(px(14.))
                .font_weight(SEMIBOLD)
                .truncate()
                .child(book.title.clone()),
        )
        .child(under)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .max_w(px(360.))
                .when_some(meter, |this, (band, figure)| this.child(band).child(figure)),
        );
    let thumb = div()
        .relative()
        .flex_none()
        .w(px(34.))
        .aspect_ratio(2. / 3.)
        .rounded(px(2.))
        .overflow_hidden()
        .bg(c(look.l0))
        .shadow(vec![drop(1., 2., 0., hsla(0., 0., 0., 0.15))])
        .child(cx.cover(at, false));
    let spans = chart::spans(
        &cx.stats.day_blocks_of(day, Some(at)),
        look,
        cx.tones[at],
        cx.width,
        &cx.tag,
    );
    cx.link(
        SharedString::from(format!("dayrow-{at}")),
        cx.book_route(at),
    )
    .flex()
    .flex_col()
    .gap(px(8.))
    .py(px(12.))
    .when(!last, |this| this.border_b_1().border_color(c(look.edge)))
    .child(
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .child(thumb)
            .child(words)
            .child(
                div()
                    .flex_none()
                    .text_size(px(14.))
                    .font_weight(SEMIBOLD)
                    .child(date::duration(secs, s)),
            ),
    )
    .child(spans.draw(SharedString::from(format!("spans-{at}")), cx.ui))
    .into_any_element()
}

/// The highlights whose passage or a note on it was made on `day`, newest first,
/// each book's run as `journal::run` sets it over `day`, the count beside the
/// heading's name.
fn highlights(cx: &Ctx, day: i64) -> Option<Div> {
    let made = |at: &str| date::parse_day(date::day_of(at)) == Some(day);
    let rows: Vec<_> = cx
        .stats
        .highlights_across()
        .into_iter()
        .filter(|row| made(&row.highlight.at) || row.notes.iter().any(|n| made(&n.at)))
        .collect();
    if rows.is_empty() {
        return None;
    }
    let mut out = style::section().child(super::book::heading(
        cx,
        cx.s.journal_tab,
        rows.len(),
        Vec::new(),
    ));
    for (nth, held) in rows.chunk_by(|a, b| a.book == b.book).enumerate() {
        let block = cx.block(("run", nth), || {
            super::journal::run(cx, held, "", Some(day..=day))
        });
        out = out.child(block.when(nth > 0, |this| this.mt(px(30.))));
    }
    Some(out)
}
