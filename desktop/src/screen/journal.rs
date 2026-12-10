//! Journal: every highlight and note the record holds, laid out by a [`Mode`]
//! and running either way, each run of one book's beside its tile, narrowed by
//! the Kindle's own search.

use std::ops::RangeInclusive;

use gpui::prelude::FluentBuilder as _;
use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, px};

use readinglog_native::lang::counted;
use readinglog_native::stats::Across;
use readinglog_native::view::book as book_view;
use readinglog_native::view::{Way, search};

use super::style::{self, c};
use super::{Ctx, Route, Words, book, tile};
use crate::widget::sticky::Sticky;

/// How the Journal lays its rows out, each as it stands under `Way::Down`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Every row by `Highlight::at`, newest first, a book standing once for
    /// each run of its rows.
    #[default]
    Timeline,
    /// Each book in one run, most recently read first, its rows newest first.
    Book,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Timeline, Mode::Book];

    /// What this mode's chip says, in `w`'s language.
    fn label(self, w: &Words) -> &'static str {
        match self {
            Mode::Timeline => w.mode_timeline,
            Mode::Book => w.mode_book,
        }
    }
}

pub(super) fn page(cx: &Ctx, mode: Mode, way: Way, query: &str) -> AnyElement {
    let s = cx.s;
    let look = &cx.look;
    let mut rows = search::listed_highlights(cx.stats, query, cx.uncovered);
    // `sort_by_key` is stable: each book's rows keep their newest-first order.
    if mode == Mode::Book {
        rows.sort_by_key(|row| row.book);
    }
    if way == Way::Up {
        rows.reverse();
    }
    let head = style::head()
        .child(style::title(&cx.tag, s.journal_tab))
        .child(
            cx.search(query, s.search_hint_journal, false)
                .mt(style::beside_title(style::boxed_baseline(
                    super::SEARCH.0,
                    super::SEARCH.1,
                ))),
        );
    let said = match rows.is_empty() {
        true => s.no_highlights_here.to_string(),
        false => counted(s.n_highlights, rows.len() as i64),
    };
    let out = div().child(head);
    // `rows` and `query` both empty: the lede alone, with no bar.
    if rows.is_empty() && query.is_empty() {
        return out.child(style::lede(look).child(said)).into_any_element();
    }
    let to = |mode: Mode, way: Way| Route::Journal {
        mode,
        way,
        query: query.to_string(),
    };
    let w = cx.w;
    let mut chips = style::chips();
    for (nth, each) in Mode::ALL.into_iter().enumerate() {
        chips = chips.child(cx.chip(
            SharedString::from(format!("mode-{nth}")),
            to(each, way),
            each.label(w),
            each == mode,
        ));
    }
    chips = chips.child(cx.chip("way", to(mode, way.flipped()), way.caret(), false));
    let bar = style::bar()
        .child(style::lede(look).mb_0().child(said))
        .child(chips);
    let mut out = out.child(bar);
    for held in rows.chunk_by(|a, b| a.book == b.book) {
        out = out.child(run(cx, held, query, None, false));
    }
    out.into_any_element()
}

/// One book's `rows` beside its [`tile::tile`] over `over`, each as
/// [`book::highlight`] sets it with `needle` washed; `over` `None` adds the
/// day the book was last read. `first` sets it straight under its heading.
pub(super) fn run(
    cx: &Ctx,
    rows: &[Across<'_>],
    needle: &str,
    over: Option<RangeInclusive<i64>>,
    first: bool,
) -> AnyElement {
    let at = rows[0].book;
    let book = &cx.stats.books[at];
    let last = match over {
        Some(_) => None,
        None => Some(book_view::day_note(book.last_day, book, cx.s))
            .filter(|said| said != book_view::DASH),
    };
    let aside = div()
        .child(tile::tile(cx, at, over, false))
        .when_some(last, |this, said| {
            this.child(
                div()
                    .text_size(px(12.))
                    .text_color(c(cx.look.soft))
                    .child(format!("{} {said}", cx.s.last_read)),
            )
        });
    let highlights = div()
        .min_w_0()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(14.))
        .children(
            rows.iter()
                .map(|row| book::highlight(cx, row.book, row.highlight, &row.notes, needle)),
        );
    div()
        .flex()
        .gap(px(28.))
        .mt(px(if first { 0. } else { 30. }))
        .child(Sticky::new(aside, px(22.)).flex_none().w(px(150.)))
        .child(highlights)
        .into_any_element()
}
