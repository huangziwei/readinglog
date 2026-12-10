//! [`page`]: Books, each book's cover on the shelves `books_view::shelves` offers, in an order,
//! narrowed to a window, the values Books is narrowed to and a search over titles, authors,
//! publishers and tags, the tags in use over the grid, its tiles picked for the bulk editor.

use gpui::prelude::FluentBuilder as _;
use gpui::{AnyElement, InteractiveElement, IntoElement, ParentElement, Styled, div, px};

use readinglog_native::date;
use readinglog_native::hanfold;
use readinglog_native::lang::counted;
use readinglog_native::view::books as books_view;
use readinglog_native::view::search;
use readinglog_native::view::{Shelf, Sort, Way, Window};

use super::act::Editing;
use super::{Ctx, Route, metadata, paper, style, tile};
use crate::metadata::links::Name;
use crate::metadata::{By, narrows};

#[allow(clippy::too_many_arguments)]
pub(super) fn page(
    cx: &Ctx,
    shelf: Shelf,
    order: Sort,
    way: Way,
    query: &str,
    window: Option<Window>,
    by: &[By],
    editing: bool,
) -> AnyElement {
    let s = cx.s;
    let w = cx.w;
    let look = &cx.look;
    let route = |shelf: Shelf,
                 order: Sort,
                 way: Way,
                 window: Option<Window>,
                 by: Vec<By>,
                 editing: bool| Route::Books {
        shelf,
        order,
        way,
        query: query.to_string(),
        window,
        by,
        editing,
    };
    let to = |shelf: Shelf, order: Sort, way: Way, window: Option<Window>| {
        route(shelf, order, way, window, by.to_vec(), editing)
    };
    // `named`: the author or publisher Books is narrowed to, drawn as a chip; `tags`, the rest.
    let named = by.iter().find(|by| !matches!(by, By::Tag(..)));
    let tags: Vec<By> = by
        .iter()
        .filter(|by| matches!(by, By::Tag(..)))
        .cloned()
        .collect();
    let (add, adding) = paper::adding(cx);
    // `add` stands centred on the search, and its baseline is the row's.
    let ((size, pad), (chip, chip_pad)) = (super::SEARCH, style::CHIP);
    let baseline = (style::boxed_height(size, pad) - style::boxed_height(chip, chip_pad)) / 2.
        + style::boxed_baseline(chip, chip_pad);
    let head = style::head().child(style::title(&cx.tag, s.books)).child(
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .mt(style::beside_title(baseline))
            .child(add)
            .child(cx.search(query, w.search_books, false)),
    );
    let found = searched(cx, query);
    let over = window.map(|window| window.days(cx.week));
    let (drawn, nameless): (Vec<usize>, Vec<usize>) =
        books_view::listed(cx.stats, shelf, order, way, over, cx.uncovered, None)
            .into_iter()
            .filter(|at| found.contains(at))
            .filter(|at| narrows(by, &metadata::values(cx, *at), cx.linked))
            .partition(|at| {
                let book = &cx.stats.books[*at];
                !book.title.is_empty() || book.has_cover()
            });
    let left = match cx.held.picked.is_empty() {
        true => {
            let shelves = books_view::shelves(cx.stats, shelf, cx.uncovered)
                .iter()
                .enumerate()
                .map(|(nth, each)| {
                    cx.chip(
                        ("shelf", nth),
                        to(*each, order, way, window),
                        each.label(cx.lang),
                        *each == shelf,
                    )
                });
            let narrowed = window.map(|window| {
                cx.chip(
                    "window",
                    to(shelf, order, way, None),
                    &format!("{} ▾", window.name(cx.week, s)),
                    true,
                )
            });
            let chip = named.map(|named| {
                metadata::chip(
                    cx,
                    named,
                    route(shelf, order, way, window, tags.clone(), editing),
                )
            });
            style::chips()
                .min_w_0()
                .children(shelves)
                .children(narrowed)
                .children(chip.into_iter().flatten())
        }
        false => metadata::chosen(cx, drawn.len()),
    };
    let sorts = Sort::ALL.iter().enumerate().map(|(nth, each)| {
        cx.chip(
            ("sort", nth),
            to(shelf, *each, way, window),
            each.label(cx.lang),
            *each == order,
        )
    });
    let bar = style::bar()
        .child(left)
        .child(style::chips().children(sorts).child(cx.chip(
            "way",
            to(shelf, order, way.flipped(), window),
            way.caret(),
            false,
        )));
    let shown: Vec<usize> = drawn.iter().chain(&nameless).copied().collect();
    let listed = metadata::listed(cx, by, &shown, editing, |by, editing| {
        route(shelf, order, way, window, by, editing)
    });
    let valued = named.filter(|by| matches!(by, By::Author(Some(_)) | By::Publisher(Some(_))));
    let linking = (valued.is_some() || editing)
        .then(|| metadata::linking(cx, valued))
        .flatten();
    let renaming = named.and_then(|named| metadata::renaming(cx, named, &drawn));
    let not_set = by.iter().any(|by| {
        matches!(
            by,
            By::Author(None) | By::Publisher(None) | By::Tag(_, None)
        )
    });
    let suggestions = not_set.then(|| metadata::suggestions(cx, &drawn)).flatten();
    let out = div()
        .child(head)
        .children(adding)
        .child(bar)
        .children(listed)
        .children(linking)
        .children(renaming)
        .children(suggestions);
    if drawn.is_empty() && nameless.is_empty() {
        return out
            .child(style::lede(look).child(s.nothing_on_the_shelf))
            .into_any_element();
    }
    let sheet = match &cx.held.editing {
        Some(Editing::Sheet(sheet)) => Some(metadata::sheet(cx, sheet)),
        _ => None,
    };
    let under = sheet.is_some();
    cx.drawn.borrow_mut().pickable = drawn.clone();
    let grid = cx
        .grid()
        .relative()
        .children(drawn.iter().map(|at| tile::tile(cx, *at, None, true)))
        .when(under, |this| {
            this.opacity(0.3)
                .child(div().id("under").absolute().inset_0().occlude())
        });
    let more = (!nameless.is_empty()).then(|| {
        let secs: i64 = nameless.iter().map(|at| cx.stats.books[*at].seconds).sum();
        style::more(look).mt(px(12.)).child(format!(
            "{} · {}",
            counted(s.n_books, nameless.len() as i64),
            date::duration(secs, s)
        ))
    });
    out.children(sheet)
        .child(grid)
        .children(more)
        .into_any_element()
}

/// `searched`: the books `query` finds, `search::listed`'s over titles and authors
/// and each book whose publisher or a tag holds it, or another name of a value it holds.
fn searched(cx: &Ctx, query: &str) -> Vec<usize> {
    let mut out = search::listed(cx.stats, query, cx.uncovered);
    let wanted = hanfold::fold(&query.trim().to_lowercase()).into_owned();
    if wanted.is_empty() {
        return out;
    }
    let holds = |text: &str| hanfold::fold(&text.to_lowercase()).contains(&wanted);
    let any = |name: Name| cx.linked.every(name).into_iter().any(holds);
    for at in 0..cx.stats.books.len() {
        if out.contains(&at) {
            continue;
        }
        let values = metadata::values(cx, at);
        let found = values
            .authors
            .iter()
            .any(|a| cx.linked.others(Name::Author(a), a).into_iter().any(holds))
            || values
                .publisher
                .as_deref()
                .is_some_and(|p| any(Name::Publisher(p)))
            || values
                .tags
                .iter()
                .any(|t| any(Name::Tag(&t.r#type, &t.tag)) || any(Name::Type(&t.r#type)));
        if found {
            out.push(at);
        }
    }
    out
}
