//! One book as its cover tile, the one every page laying books out as covers
//! draws: the cover, a bar of its progress, its title, author and Kindle, its
//! time and where it stands, and its highlights.

use std::ops::RangeInclusive;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, hsla, px, relative,
};

use readinglog_native::date;
use readinglog_native::view::highlights_said;

use super::act::Act;
use super::style::{self, SEMIBOLD, c, drop, white};
use super::{Ctx, language_of};

/// The book at `at` as a tile over the whole record, or over `over`: the time
/// read there, where it stood as `over` closed and the highlights made there.
/// `pickable` takes a click with Command, Control or Shift as picking it, as
/// Books' grid does.
pub(super) fn tile(
    cx: &Ctx,
    at: usize,
    over: Option<RangeInclusive<i64>>,
    pickable: bool,
) -> AnyElement {
    let s = cx.s;
    let look = &cx.look;
    let book = &cx.stats.books[at];
    let (secs, finished, percent, marks) = match over {
        None => (
            book.read_seconds(cx.from),
            book.is_finished(),
            book.has_percent().then(|| book.percent_shown()),
            cx.stats.highlights_counted(at),
        ),
        Some(days) => (
            cx.stats.book_seconds_over(at, days.clone()),
            book.is_finished() && days.contains(&book.last_day),
            cx.stats.percent_over(at, days.clone()),
            cx.stats.highlights_counted_over(at, days),
        ),
    };
    let bar = match finished {
        true => 100,
        false => percent.unwrap_or(0).clamp(0, 100),
    };
    let read = date::duration(secs, s);
    let stands = match (finished, percent) {
        (true, _) => format!("{read} · {}", s.shelf_finished),
        (false, Some(p)) => format!(
            "{read} · {}",
            s.percent_plain.replace("{d}", &p.to_string())
        ),
        (false, None) => read,
    };
    let picked = pickable && cx.held.picked.contains(&at);
    let meta = |said: String| {
        div()
            .text_size(px(12.))
            .text_color(c(look.soft))
            .child(said)
    };
    let shadow = |lifted: bool| match lifted {
        false => vec![
            drop(1., 2., 0., hsla(0., 0., 0., 0.12)),
            drop(6., 14., 0., hsla(0., 0., 0., 0.10)),
        ],
        true => vec![
            drop(2., 4., 0., hsla(0., 0., 0., 0.14)),
            drop(10., 22., 0., hsla(0., 0., 0., 0.14)),
        ],
    };
    let ring = vec![drop(0., 0., 3., c(look.accent))];
    let cover = div()
        .relative()
        .w_full()
        .aspect_ratio(2. / 3.)
        .rounded(px(4.))
        .overflow_hidden()
        .bg(c(look.l0))
        .shadow(match picked {
            true => ring.clone(),
            false => shadow(false),
        })
        .group_hover("tile", |this| {
            this.top(px(-2.)).shadow(match picked {
                true => ring.clone(),
                false => shadow(true),
            })
        })
        .child(cx.cover(at, true))
        .when(picked, |this| {
            this.child(
                div()
                    .absolute()
                    .top(px(8.))
                    .right(px(8.))
                    .size(px(22.))
                    .rounded(px(11.))
                    .bg(c(look.accent))
                    .shadow(vec![drop(0., 0., 2., white())])
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.))
                    .text_color(white())
                    .child("✓"),
            )
        });
    let progress = div()
        .mt(px(9.))
        .h(px(3.))
        .rounded(px(2.))
        .bg(c(look.l0))
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(bar as f32 / 100.0))
                .bg(c(look.accent)),
        );
    let title = style::tagged(div(), &language_of(&book.language, &book.title))
        .mt(px(7.))
        .mb(px(1.))
        .text_size(px(13.))
        .font_weight(SEMIBOLD)
        .line_height(relative(1.3))
        .line_clamp(2)
        .text_ellipsis()
        .child(book.title.clone());
    let author = style::tagged(div(), &language_of(&book.language, &book.author))
        .mb(px(1.))
        .text_size(px(12.))
        .text_color(c(look.soft))
        .truncate()
        .child(book.author.clone());
    let marks = highlights_said(s, marks);
    let route = cx.book_route(at);
    let ui = cx.ui.clone();
    div()
        .id(SharedString::from(format!("tile-{at}")))
        .group("tile")
        .flex()
        .flex_col()
        .min_w_0()
        .cursor_pointer()
        .on_click(move |event: &ClickEvent, window, cx| {
            cx.stop_propagation();
            let keys = event.modifiers();
            let act = match pickable && (keys.platform || keys.control || keys.shift) {
                true => Act::Tile {
                    at,
                    range: keys.shift,
                },
                false => Act::Go(route.clone()),
            };
            ui.ask(act, window, cx);
        })
        .child(cover)
        .child(progress)
        .child(title)
        .child(author)
        .when_some(cx.kindle(at), |this, kindle| {
            this.child(meta(kindle.to_string()))
        })
        .child(meta(stands))
        .when(!marks.is_empty(), |this| this.child(meta(marks)))
        .into_any_element()
}
