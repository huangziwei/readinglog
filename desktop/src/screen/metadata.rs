//! [`head`], [`listed`], [`chip`], [`renaming`], [`linking`], [`chosen`], [`sheet`],
//! [`suggestions`] and [`charts`]: a book's metadata on its head, the tags over Books, Books
//! narrowed and picked, the bulk editor, and the charts.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, InteractiveElement, IntoElement, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, deferred, div, px, relative, transparent_black,
};

use readinglog_native::date;
use readinglog_native::lang::counted;
use readinglog_native::metadata::breakdown::{self, Languages, Ranks};
use readinglog_native::view::{Shelf, Sort, Way, Window, alltime};

use super::act::{Act, Editing, Key, Offer, Same, Sheet};
use super::look::Look;
use super::style::{self, SEMIBOLD, c, drop};
use super::{Card, Ctx, Route, chart, labelled, language_of, split};
use crate::metadata::links::{Linked, Linking, Name};
use crate::metadata::{self, By, Change, Named, Patch, Tag, Values, names};

/// `HUES`: each language's hue, by the record's languages in time read; `OTHER` past the fourth.
const HUES: [[u8; 3]; 4] = [
    [0x0f, 0x86, 0xa3],
    [0xb8, 0x78, 0x1e],
    [0x7d, 0x4f, 0xb0],
    [0xc4, 0x45, 0x6e],
];
const OTHER: [u8; 3] = [0x9a, 0x95, 0x8b];

/// `UNSET`, `BAR`, `MOST`: the bar of a value no book sets, a ranked bar, the most read one.
const UNSET: [u8; 3] = [0xcc, 0xc8, 0xbf];
const BAR: [u8; 3] = [0x79, 0xa2, 0x60];
const MOST: [u8; 3] = [0xd2, 0x3f, 0x6b];

/// `TOP`: the bars a ranked chart shows until Show all opens the rest.
const TOP: usize = 10;

/// `values`: what the book at `at` states.
pub(super) fn values(cx: &Ctx, at: usize) -> Values {
    cx.shown.values(at)
}

/// `named`: the [`Named`] of the book at `at`, as the commands take it.
pub(super) fn named(cx: &Ctx, at: usize) -> Named {
    cx.shown.named(at)
}

/// `narrowed`: [`Route::Books`] narrowed to `by`, under `window`.
pub(super) fn narrowed(by: By, window: Option<Window>) -> Route {
    Route::Books {
        shelf: Shelf::All,
        order: Sort::Recent,
        way: Way::Down,
        query: String::new(),
        window,
        by: vec![by],
        editing: false,
    }
}

/// `code`'s name in `cx.lang`; `code` itself where [`names`] lists none.
fn language_name(cx: &Ctx, code: &str) -> String {
    names::name(code, cx.lang).unwrap_or(code).to_string()
}

/// `others`, a value's other names, as its tooltip says them.
fn said_also(cx: &Ctx, others: &[&str]) -> String {
    cx.w.also.replace("{names}", &others.join(" / "))
}

/// `tip`: `el` stating `others`, a value's other names, as its tooltip; `el` as it is where it
/// has none.
fn tip<E: InteractiveElement>(cx: &Ctx, el: E, others: &[&str]) -> E {
    match others.is_empty() {
        true => el,
        false => cx.ui.tipped(el, said_also(cx, others)),
    }
}

/// `typed`: the words of the field `key` names, empty where the page holds none.
fn typed(cx: &Ctx, key: &Key) -> String {
    cx.held.text(key, &cx.app.borrow())
}

/// `id`: an element id spelled from `parts`.
fn id(parts: std::fmt::Arguments) -> SharedString {
    SharedString::from(parts.to_string())
}

/// `line`, an author line, as the book holds it, each of `names` in it opening Books narrowed to
/// it, the other names of its value in its tooltip; joined by `、` where `line` holds one, else by
/// ` & `, where `line` holds the joined names and no more.
fn author_line(cx: &Ctx, line: &str, names: &[String]) -> Vec<AnyElement> {
    let link = |nth: usize, name: &str| {
        tip(
            cx,
            cx.link(
                id(format_args!("author-{nth}")),
                narrowed(By::Author(Some(name.to_string())), None),
            ),
            &cx.linked.others(Name::Author(name), name),
        )
        .min_w_0()
        .hover(|this| this.underline())
        .child(name.to_string())
        .into_any_element()
    };
    let plain = |text: &str| {
        div()
            .whitespace_nowrap()
            .child(text.to_string())
            .into_any_element()
    };
    let joint = match line.contains('、') {
        true => "、",
        false => " & ",
    };
    let joined = || {
        let mut out = Vec::new();
        for (nth, name) in names.iter().enumerate() {
            if nth > 0 {
                out.push(plain(joint));
            }
            out.push(link(nth, name));
        }
        out
    };
    if names.join(joint) == line {
        return joined();
    }
    let mut out = Vec::new();
    let mut rest = line;
    for (nth, name) in names.iter().enumerate() {
        let Some(at) = rest.find(name.as_str()) else {
            return joined();
        };
        if at > 0 {
            out.push(plain(&rest[..at]));
        }
        out.push(link(nth, name));
        rest = &rest[at + name.len()..];
    }
    if !rest.is_empty() {
        out.push(plain(rest));
    }
    out
}

/// `head`: the book at `at`'s head under its title: its authors (each opening the books by them),
/// the facts line with Edit, and [`types`]; while [`Editing::Meta`] holds, the editor in their
/// place.
pub(super) fn head(cx: &Ctx, at: usize) -> AnyElement {
    let look = &cx.look;
    let book = &cx.stats.books[at];
    let values = values(cx, at);
    if matches!(cx.held.editing, Some(Editing::Meta)) {
        return editor(cx, at, &values).into_any_element();
    }
    let author = (!values.authors.is_empty()).then(|| {
        style::tagged(div(), &language_of(&book.language, &book.author))
            .flex()
            .flex_wrap()
            .items_start()
            .mb(px(6.))
            .text_size(px(16.))
            .text_color(c(look.soft))
            .children(author_line(cx, &book.author, &values.authors))
    });
    let publisher = values.publisher.as_ref().map(|publisher| {
        tip(
            cx,
            cx.link(
                "publisher",
                narrowed(By::Publisher(Some(publisher.clone())), None),
            ),
            &cx.linked.others(Name::Publisher(publisher), publisher),
        )
        .min_w_0()
        .hover(|this| this.underline())
        .child(publisher.clone())
    });
    let edit = cx
        .ui
        .on(
            div()
                .id("edit-meta")
                .text_size(px(12.))
                .when(publisher.is_some(), |this| this.mt(style::sink(12., 13.)))
                .text_color(c(look.faint))
                .hover(|this| this.text_color(c(look.ink))),
            Act::EditMeta,
        )
        .child(cx.w.edit);
    let facts = div()
        .flex()
        .flex_wrap()
        .items_start()
        .gap(px(8.))
        .mb(px(10.))
        .text_size(px(13.))
        .text_color(c(look.soft))
        .children(publisher)
        .child(edit);
    div()
        .children(author)
        .child(facts)
        .child(types(cx, at, &values))
        .into_any_element()
}

/// `most_held`: of `names`, a field's, the one the most books hold, the first on a tie.
fn most_held<'a>(cx: &Ctx, names: impl Iterator<Item = Name<'a>>) -> Option<&'a str> {
    let mut best: Option<(&'a str, usize)> = None;
    for name in names {
        let books = cx.linked.books(name);
        if best.is_none_or(|(_, most)| books > most) {
            best = Some((name.words(), books));
        }
    }
    best.map(|(words, _)| words)
}

/// `name_field`: a type's or a tag's name as a field, the field `key` names holding `init` once
/// made, as wide as its words or `placeholder`: soft words that take a card and the accent's ring
/// while it holds the keys.
fn name_field(cx: &Ctx, key: Key, init: &str, placeholder: &str) -> Div {
    let look = &cx.look;
    let focused = cx.focused(&key);
    let field = cx.field(
        key,
        || init.to_string(),
        |field| {
            field.set_fit(Some(2.), 0.);
            field.set_placeholder(placeholder.to_string());
            field.set_colors(c(look.faint), style::selection());
        },
    );
    let el = div()
        .flex_none()
        .ml(px(-6.))
        .px(px(5.))
        .py(px(2.))
        .rounded(px(6.))
        .border_1()
        .text_size(px(12.))
        .map(|this| match focused {
            true => this
                .border_color(c(look.accent))
                .bg(c(look.card))
                .text_color(c(look.ink))
                .shadow(vec![drop(0., 0., 3., c(look.accent_soft))]),
            false => this
                .border_color(transparent_black())
                .text_color(c(look.soft))
                .hover(|this| this.bg(style::shade())),
        });
    div().flex().child(cx.input(el, &field))
}

/// `named_type`: the name field of `r#type`, renaming it on every book.
fn named_type(cx: &Ctx, r#type: &str) -> AnyElement {
    let field = name_field(cx, Key::Type(r#type.to_string()), r#type, "");
    cx.ui
        .tipped(field, cx.w.rename_every_tip)
        .into_any_element()
}

/// `more`: the field `key` names adding a tag under the type `r#type` (lower case, as
/// drawn), a narrow `placeholder` until it holds the keys, `fresh` a wide box from the first; its
/// pick list of tags of that type, those of `held` left out.
fn more(cx: &Ctx, key: Key, placeholder: &str, r#type: &str, held: &[String], fresh: bool) -> Div {
    let look = &cx.look;
    let focused = cx.focused(&key);
    let field = cx.field(key.clone(), String::new, |field| {
        field.set_placeholder(placeholder.to_string());
        field.set_colors(c(look.faint), style::selection());
    });
    let wide = focused || fresh;
    let room = match wide {
        true => 108.,
        false => 14.4,
    };
    let inset = match wide {
        true => 0.,
        false => ((room - super::plot::wide(placeholder, 12.)) / 2.).max(0.),
    };
    let el = div()
        .flex_none()
        .w(px(room + 12.))
        .pl(px(5. + inset))
        .pr(px(5.))
        .py(px(2.))
        .rounded(px(999.))
        .border_1()
        .text_size(px(12.))
        .map(|this| match (focused, fresh) {
            (true, _) => this
                .border_color(c(look.accent))
                .bg(c(look.card))
                .text_color(c(look.ink))
                .shadow(vec![drop(0., 0., 3., c(look.accent_soft))]),
            (false, true) => this.border_color(c(look.rule)).bg(c(look.card)),
            (false, false) => this
                .border_color(transparent_black())
                .hover(|this| this.bg(style::shade())),
        });
    div()
        .relative()
        .flex()
        .child(cx.input(el, &field))
        .children(pick(cx, &key, Offer::Tags, r#type, held, &[], Some(220.)))
}

/// `pill`: a tag the book `named` holds, opening Books narrowed to it, × taking it off the book.
fn pill(cx: &Ctx, named: &Named, tag: &Tag, row: usize, nth: usize) -> AnyElement {
    let look = &cx.look;
    let link = tip(
        cx,
        cx.link(
            id(format_args!("tag-{row}-{nth}")),
            narrowed(By::Tag(tag.r#type.clone(), Some(tag.tag.clone())), None),
        ),
        &cx.linked.others(Name::Tag(&tag.r#type, &tag.tag), &tag.tag),
    )
    .min_w_0()
    .py(px(2.))
    .hover(|this| this.text_color(c(look.accent)))
    .child(tag.tag.clone());
    let off = off(
        cx,
        id(format_args!("untag-{row}-{nth}")),
        Act::Untag(named.clone(), tag.clone()),
        cx.w.remove_tip,
        false,
        false,
    );
    div()
        .group("tag")
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(2.))
        .pl(px(9.))
        .pr(px(5.))
        .rounded(px(999.))
        .text_size(px(12.))
        .bg(c(look.card))
        .border_1()
        .border_color(c(look.rule))
        .child(link)
        .child(off)
        .into_any_element()
}

/// `off`: the × taking a tag away, stating `said`; `shown` from the first, else only while
/// the pointer is over its tag; `keep`, the field holding the keys keeping them as it is pressed.
fn off(cx: &Ctx, id: SharedString, act: Act, said: &str, shown: bool, keep: bool) -> AnyElement {
    let look = &cx.look;
    let el = cx.ui.on(
        div()
            .id(id)
            .px(px(2.))
            .text_size(px(12.))
            .line_height(px(12.))
            .text_color(c(look.faint))
            .hover(|this| this.text_color(c(look.ink)))
            .when(!shown, |this| {
                this.invisible().group_hover("tag", |this| this.visible())
            }),
        act,
    );
    let el = match keep {
        true => cx.ui.kept(el),
        false => el,
    };
    cx.ui
        .tipped(el, said.to_string())
        .child("×")
        .into_any_element()
}

/// `types`: each type [`in_use`] by the name of it `values` holds ([`most_held`] of two,
/// else the one drawn), a field renaming it on every book, the book's tags of it opening Books
/// with × beside each, a field adding one; under them, the new type row: a type and its first
/// tag.
fn types(cx: &Ctx, at: usize, values: &Values) -> Div {
    let w = cx.w;
    let (in_use, _) = in_use(cx);
    let named = named(cx, at);
    let mut out = div()
        .grid()
        .grid_cols_max_content(2)
        .items_start()
        .gap_x(px(14.))
        .gap_y(px(6.))
        .mb(px(16.));
    for (row, (shown, _)) in in_use.iter().enumerate() {
        let held: Vec<&Tag> = values
            .tags
            .iter()
            .filter(|t| cx.linked.same(Name::Type(&t.r#type), Name::Type(shown)))
            .collect();
        let drawn = most_held(cx, held.iter().map(|t| Name::Type(&t.r#type)))
            .unwrap_or(shown)
            .to_string();
        let held_names: Vec<String> = held.iter().map(|t| t.tag.to_lowercase()).collect();
        let pills = held
            .iter()
            .enumerate()
            .map(|(nth, tag)| pill(cx, &named, tag, row, nth));
        let more = more(
            cx,
            Key::More(drawn.clone()),
            "+",
            &shown.to_lowercase(),
            &held_names,
            false,
        );
        out = out.child(named_type(cx, &drawn)).child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .min_h(px(24.))
                .children(pills)
                .child(more),
        );
    }
    let fresh = typed(cx, &Key::FreshType);
    let kind = shown_type(cx, &fresh.trim().to_lowercase());
    out.child(name_field(cx, Key::FreshType, "", w.add_type))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .min_h(px(24.))
                .when(!fresh.trim().is_empty(), |this| {
                    this.child(more(cx, Key::FreshTag, w.tag_field, &kind, &[], true))
                }),
        )
}

/// `listed`: over Books, each type [`in_use`] with each tag and `not set` lit by `by` or held among
/// the books `shown`, by how many there and stating it, each opening Books with it put into `by`
/// or taken out where lit, through `to`; `editing`, those types and tags as fields; the last
/// column's link switching the two. `None` where no book holds a tag.
pub(super) fn listed(
    cx: &Ctx,
    by: &[By],
    shown: &[usize],
    editing: bool,
    to: impl Fn(Vec<By>, bool) -> Route,
) -> Option<AnyElement> {
    let w = cx.w;
    let look = &cx.look;
    let used = cx.held.blocks.kept("listed-in-use", || in_use(cx));
    let (types, tags) = &*used;
    if types.is_empty() {
        return None;
    }
    let block = cx.block(("listed", 0), || {
        let spelled = cx.held.blocks.kept("listed-spelled", || spelled(cx));
        let among = cx
            .held
            .blocks
            .kept("listed-among", || held_among(cx, shown.iter().copied()).1);
        let names = |held: &By, r#type: &str, tag: Option<&str>| match held {
            By::Tag(t, held) if cx.linked.same(Name::Type(t), Name::Type(r#type)) => {
                match (held, tag) {
                    (Some(held), Some(tag)) => {
                        cx.linked.same(Name::Tag(t, held), Name::Tag(r#type, tag))
                    }
                    (None, None) => true,
                    _ => false,
                }
            }
            _ => false,
        };
        // `lit_pill`: whether `r#type`'s `tag` (`None`, not set) is lit, and the route taking it
        // off `by` where it is, adding it where it is not.
        let lit_pill = |r#type: &str, tag: Option<&str>| {
            let lit = by.iter().any(|held| names(held, r#type, tag));
            let link = match lit {
                true => by
                    .iter()
                    .filter(|held| !names(held, r#type, tag))
                    .cloned()
                    .collect(),
                false => {
                    let mut more = by.to_vec();
                    more.push(By::Tag(r#type.to_string(), tag.map(str::to_string)));
                    more
                }
            };
            (lit, to(link, false))
        };
        let held = |r#type: &str, tag: &str| {
            among
                .iter()
                .find(|(t, g, _)| t == r#type && g == tag)
                .map_or(0, |(.., n)| *n)
        };
        let unset = cx.held.blocks.kept("listed-unset", || {
            let held: Vec<Values> = shown.iter().map(|at| values(cx, *at)).collect();
            types
                .iter()
                .map(|(r#type, _)| {
                    let none = By::Tag(r#type.to_string(), None);
                    held.iter()
                        .filter(|values| none.holds(values, cx.linked))
                        .count()
                })
                .collect::<Vec<usize>>()
        });
        let mut out = div()
            .grid()
            .grid_cols_max_content(2)
            .flex_1()
            .min_w_0()
            .items_start()
            .gap_x(px(14.))
            .gap_y(px(6.));
        for (row, (r#type, _)) in types.iter().enumerate() {
            let mut under: Vec<&str> = tags
                .iter()
                .filter(|(t, ..)| t == r#type)
                .map(|(_, tag, _)| tag.as_str())
                .collect();
            let numbered = under.iter().all(|tag| tag.parse::<i64>().is_ok());
            if numbered {
                under.sort_by_key(|tag| tag.parse::<i64>().unwrap_or(0));
            }
            let mut offered: Vec<(&str, bool, Route, usize)> = under
                .into_iter()
                .filter_map(|tag| {
                    let (lit, link) = lit_pill(r#type, Some(tag));
                    let n = held(r#type, tag);
                    (lit || n > 0).then_some((tag, lit, link, n))
                })
                .collect();
            if !numbered {
                offered.sort_by_key(|offer| std::cmp::Reverse(offer.3));
            }
            let (lit_unset, unset_link) = lit_pill(r#type, None);
            let unset_n = unset[row];
            if offered.is_empty() && !lit_unset && unset_n == 0 {
                continue;
            }
            let row_of = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .min_h(px(24.));
            if editing {
                let fields: Vec<AnyElement> = offered
                    .iter()
                    .enumerate()
                    .flat_map(|(nth, (tag, ..))| tag_fields(cx, r#type, tag, &spelled, row, nth))
                    .collect();
                out = out
                    .child(type_fields(cx, r#type, &spelled, row).col_start(1))
                    .child(row_of.col_start(2).children(fields));
                continue;
            }
            let name = tip(
                cx,
                div()
                    .ml(px(-6.))
                    .px(px(6.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .text_size(px(12.))
                    .text_color(c(look.soft)),
                &cx.linked.also(Name::Type(r#type)),
            )
            .child(r#type.clone());
            let pills = offered
                .into_iter()
                .enumerate()
                .map(|(nth, (tag, lit, link, n))| {
                    let also = cx.linked.also(Name::Tag(r#type, tag));
                    listed_pill(
                        cx,
                        id(format_args!("pill-{row}-{nth}")),
                        tag,
                        lit,
                        link,
                        n,
                        false,
                        &also,
                    )
                });
            let unset_pill = (lit_unset || unset_n > 0).then(|| {
                listed_pill(
                    cx,
                    id(format_args!("unset-{row}")),
                    w.not_set,
                    lit_unset,
                    unset_link,
                    unset_n,
                    true,
                    &[],
                )
            });
            out = out
                .child(div().col_start(1).flex().child(name))
                .child(row_of.col_start(2).children(pills).children(unset_pill));
        }
        let edit = cx
            .link("edit-tags", to(by.to_vec(), !editing))
            .flex_none()
            .pt(px(3.))
            .text_size(px(12.))
            .text_color(c(look.soft))
            .whitespace_nowrap()
            .hover(|this| this.text_color(c(look.ink)))
            .child(match editing {
                true => w.done,
                false => w.edit_tags,
            });
        div()
            .flex()
            .items_start()
            .gap_x(px(14.))
            .child(out)
            .child(edit)
            .into_any_element()
    });
    Some(block.mt(px(-8.)).mb(px(24.)).into_any_element())
}

/// `listed_pill`: a tag over Books opening `link`, `n` books holding it set
/// small after it, lit in ink where `lit`; `unset` in a dashed rule, `not set`.
#[allow(clippy::too_many_arguments)]
fn listed_pill(
    cx: &Ctx,
    id: SharedString,
    name: &str,
    lit: bool,
    link: Route,
    n: usize,
    unset: bool,
    also: &[&str],
) -> AnyElement {
    let look = &cx.look;
    let sup = div()
        .ml(px(3.))
        .text_size(px(9.))
        .line_height(px(11.))
        .map(|this| match lit {
            true => this.opacity(0.6),
            false => this.text_color(c(look.faint)),
        })
        .child(n.to_string());
    let a = tip(cx, cx.link(id, link), also)
        .min_w_0()
        .flex()
        .items_start()
        .px(px(9.))
        .py(px(2.))
        .when(!lit, |this| {
            this.hover(|this| this.text_color(c(look.accent)))
        })
        .child(div().min_w_0().child(name.to_string()))
        .child(sup);
    div()
        .min_w_0()
        .flex()
        .rounded(px(999.))
        .border_1()
        .text_size(px(12.))
        .map(|this| match (lit, unset) {
            (true, _) => this
                .bg(c(look.ink))
                .border_color(c(look.ink))
                .text_color(c(look.paper)),
            (false, true) => this
                .border_dashed()
                .border_color(c(look.faint))
                .text_color(c(look.soft)),
            (false, false) => this.bg(c(look.card)).border_color(c(look.rule)),
        })
        .child(a)
        .into_any_element()
}

/// `type_fields`: the name fields of the type `shown` and of its other names in use, together
/// in a [`linked`] group with *Separate* where an `l` row joins them; *Same as…* after them but
/// for a type of [`names::TYPES`], which links no other.
fn type_fields(cx: &Ctx, shown: &str, spelled: &Spelled, row: usize) -> Div {
    let named: Vec<&str> = spelled
        .types
        .iter()
        .map(|(t, _)| t.as_str())
        .filter(|t| cx.linked.same(Name::Type(t), Name::Type(shown)))
        .collect();
    let named = match named.is_empty() {
        true => vec![shown],
        false => named,
    };
    let fields: Vec<AnyElement> = named.iter().map(|t| named_type(cx, t)).collect();
    let asked = |names: Vec<String>| Linking {
        linked: Linked::Type,
        r#type: String::new(),
        names,
    };
    let mut out = div().flex().flex_wrap().items_center().gap(px(4.));
    out = match cx.linked.linked(Name::Type(shown)) {
        true => out.child(linked(cx).children(fields).child(separate(
            cx,
            &asked(owned(&named)),
            false,
            id(format_args!("apart-type-{row}")),
        ))),
        false => out.children(fields),
    };
    if !names::is_type(shown) {
        let mut not: Vec<&str> = named.clone();
        not.extend(names::TYPES);
        out = out.child(same_as(
            cx,
            &asked(vec![shown.to_string()]),
            Offer::Types,
            shown,
            &not,
            id(format_args!("same-type-{row}")),
        ));
    }
    div().flex().child(out)
}

/// `linked`: the names of one value together in a dashed rule.
fn linked(cx: &Ctx) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .pt(px(2.))
        .pb(px(2.))
        .pl(px(2.))
        .pr(px(4.))
        .rounded(px(999.))
        .border_1()
        .border_dashed()
        .border_color(c(cx.look.faint))
}

/// `tag_fields`: the fields of the tag `shown` of `r#type` and its other names in use, each with ×
/// taking it off every book, in a [`linked`] group with *Separate* where an `l` row joins them, and
/// *Same as…* beside them but under a type of [`names::TYPES`], whose tags link by their codes.
fn tag_fields(
    cx: &Ctx,
    r#type: &str,
    shown: &str,
    spelled: &Spelled,
    row: usize,
    nth: usize,
) -> Vec<AnyElement> {
    let look = &cx.look;
    let w = cx.w;
    let named: Vec<(&str, &str)> = spelled
        .tags
        .iter()
        .map(|(t, g, _)| (t.as_str(), g.as_str()))
        .filter(|(t, g)| cx.linked.same(Name::Tag(t, g), Name::Tag(r#type, shown)))
        .collect();
    let named = match named.is_empty() {
        true => vec![(r#type, shown)],
        false => named,
    };
    let asked = |names: Vec<String>| Linking {
        linked: Linked::Tag,
        r#type: r#type.to_string(),
        names,
    };
    let same = |at: usize| {
        (!names::is_type(r#type)).then(|| {
            let not: Vec<&str> = named.iter().map(|(_, g)| *g).collect();
            same_as(
                cx,
                &asked(vec![shown.to_string()]),
                Offer::Tags,
                shown,
                &not,
                id(format_args!("same-tag-{row}-{nth}-{at}")),
            )
        })
    };
    let is_linked = cx.linked.linked(Name::Tag(r#type, shown));
    let mut pills: Vec<AnyElement> = Vec::new();
    for (at, (own, tag)) in named.iter().enumerate() {
        let key = Key::Tag(own.to_string(), tag.to_string());
        let focused = cx.focused(&key);
        let field = cx.field(
            key,
            || tag.to_string(),
            |field| {
                field.set_fit(Some(2.), 0.);
                field.set_colors(c(look.faint), style::selection());
            },
        );
        let input = cx
            .ui
            .tipped(cx.input(div().py(px(2.)), &field), w.rename_every_tip);
        pills.push(
            div()
                .group("tag")
                .flex()
                .items_center()
                .gap(px(2.))
                .pl(px(9.))
                .pr(px(5.))
                .rounded(px(999.))
                .bg(c(look.card))
                .border_1()
                .text_size(px(12.))
                .map(|this| match focused {
                    true => this.border_color(c(look.accent)).shadow(vec![drop(
                        0.,
                        0.,
                        3.,
                        c(look.accent_soft),
                    )]),
                    false => this.border_color(c(look.rule)),
                })
                .child(input)
                .when(!is_linked, |this| this.children(same(at)))
                .child(off(
                    cx,
                    id(format_args!("untag-every-{row}-{nth}-{at}")),
                    Act::UntagEvery(Tag {
                        r#type: own.to_string(),
                        tag: tag.to_string(),
                    }),
                    w.remove_every_tip,
                    true,
                    focused,
                ))
                .into_any_element(),
        );
    }
    match is_linked {
        true => {
            let names: Vec<&str> = named.iter().map(|(_, g)| *g).collect();
            vec![
                linked(cx)
                    .children(pills)
                    .children(same(named.len()))
                    .child(separate(
                        cx,
                        &asked(owned(&names)),
                        false,
                        id(format_args!("apart-tag-{row}-{nth}")),
                    ))
                    .into_any_element(),
            ]
        }
        false => pills,
    }
}

/// `names` owned.
fn owned(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

/// `same`: what *Same as…* sets out to count `asked`'s value, drawn as `shown`, as one with a name
/// of the pick list `pick`, `not` left out of it.
fn same(cx: &Ctx, asked: &Linking, pick: Offer, shown: &str, not: &[&str]) -> Same {
    Same {
        linking: asked.clone(),
        ask: cx.w.same_as_ask.replace("{v}", shown),
        pick,
        r#type: asked.r#type.to_lowercase(),
        not: not.iter().map(|n| n.to_lowercase()).collect(),
    }
}

/// `same_as`: the `=` setting *Same as…* out as [`same`] does.
fn same_as(
    cx: &Ctx,
    asked: &Linking,
    pick: Offer,
    shown: &str,
    not: &[&str],
    id: SharedString,
) -> AnyElement {
    let look = &cx.look;
    cx.ui
        .tipped(
            cx.ui.on(
                div()
                    .id(id)
                    .px(px(2.))
                    .text_size(px(12.))
                    .line_height(px(12.))
                    .text_color(c(look.faint))
                    .hover(|this| this.text_color(c(look.accent))),
                Act::SameAs(Box::new(same(cx, asked, pick, shown, not))),
            ),
            cx.w.same_as.to_string(),
        )
        .child("=")
        .into_any_element()
}

/// `separate`: *Separate*, counting `asked`'s names apart again: soft words among fields, an
/// [`act_chip`] where `chip`.
fn separate(cx: &Ctx, asked: &Linking, chip: bool, id: SharedString) -> AnyElement {
    let look = &cx.look;
    let w = cx.w;
    let el = match chip {
        true => act_chip(look).id(id),
        false => div()
            .id(id)
            .px(px(4.))
            .text_size(px(12.))
            .text_color(c(look.soft))
            .hover(|this| this.text_color(c(look.ink))),
    };
    cx.ui
        .tipped(
            cx.ui.on(
                el,
                Act::Separate(Box::new(asked.clone()), w.counted_apart.to_string()),
            ),
            w.separate_tip.to_string(),
        )
        .child(w.separate)
        .into_any_element()
}

/// `act_chip`: a chip in the accent asking for an act.
fn act_chip(look: &Look) -> Div {
    style::chip(look, false)
        .text_color(c(look.accent))
        .border_color(c(look.accent))
}

/// `editor`: the book at `at`'s editor: its title, authors and publisher, each field holding what
/// `values` states, the book's own words with Revert under a title or authors `cx.metadata` sets,
/// and a paper book's part (`paper::editing`, `paper::deleting`): its pages, cover, Delete or
/// Separate.
fn editor(cx: &Ctx, at: usize, values: &Values) -> Div {
    let look = &cx.look;
    let w = cx.w;
    let book = &cx.stats.books[at];
    let set = &cx.metadata[at];
    let (own_title, own_author) = &cx.own[at];
    let named = named(cx, at);
    let says = |own: &str, field: &'static str| {
        div()
            .flex()
            .flex_wrap()
            .items_start()
            .mt(px(-6.))
            .mb(px(12.))
            .text_size(px(12.))
            .text_color(c(look.faint))
            .child(div().min_w_0().child(w.book_says.replace("{s}", own)))
            .child(
                cx.ui
                    .on(
                        div()
                            .id(id(format_args!("revert-{field}")))
                            .ml(px(8.))
                            .text_color(c(look.accent)),
                        Act::RevertField(named.clone(), field),
                    )
                    .child(w.revert),
            )
    };
    let field = |label: &str, key: &'static str, value: &str, title: bool| {
        let boxed = cx.boxed(Key::Meta(key), || value.to_string(), |_| {});
        let boxed = match title {
            true => style::serif(boxed, &cx.tag)
                .text_size(px(22.))
                .font_weight(SEMIBOLD),
            false => boxed,
        };
        labelled(look, label.to_string(), boxed)
    };
    let authors = metadata::joined(&values.authors);
    let acts = div()
        .flex()
        .justify_end()
        .gap(px(6.))
        .mt(px(6.))
        .children(super::paper::deleting(cx, at))
        .child(
            cx.ui
                .on(style::act(look).id("cancel-meta"), Act::CloseMeta)
                .child(cx.s.cancel),
        )
        .child(
            cx.ui
                .on(style::button(look).id("save-meta"), Act::SaveMeta)
                .child(w.save),
        );
    div()
        .max_w(px(560.))
        .child(field(w.title_field, "title", &book.title, true))
        .when(set.title.is_some(), |this| {
            this.child(says(own_title, "title"))
        })
        .child(field(w.authors_field, "authors", &authors, false))
        .when(set.authors.is_some(), |this| {
            this.child(says(own_author, "authors"))
        })
        .child(field(
            w.publisher_field,
            "publisher",
            values.publisher.as_deref().unwrap_or_default(),
            false,
        ))
        .children(super::paper::editing(cx, at))
        .child(acts)
}

/// `Types`: each type in use and the books holding a tag of it.
type Types = Vec<(String, usize)>;

/// `Tags`: each tag in use, its type and the books holding it.
type Tags = Vec<(String, String, usize)>;

/// `Spelled`: each type and each tag in use as the books hold them, a value of several
/// names under each name apart.
struct Spelled {
    types: Types,
    tags: Tags,
}

/// [`Spelled`] across `cx.metadata`, most held first.
fn spelled(cx: &Ctx) -> Spelled {
    let mut types: Types = Vec::new();
    let mut tags: Tags = Vec::new();
    for set in cx.metadata {
        let mut seen: Vec<&str> = Vec::new();
        for tag in &set.tags {
            if !seen.contains(&tag.r#type.as_str()) {
                seen.push(&tag.r#type);
                match types.iter_mut().find(|(t, _)| *t == tag.r#type) {
                    Some((_, n)) => *n += 1,
                    None => types.push((tag.r#type.clone(), 1)),
                }
            }
            match tags
                .iter_mut()
                .find(|(t, g, _)| *t == tag.r#type && *g == tag.tag)
            {
                Some((.., n)) => *n += 1,
                None => tags.push((tag.r#type.clone(), tag.tag.clone(), 1)),
            }
        }
    }
    types.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    tags.sort_by(|a, b| b.2.cmp(&a.2).then(a.1.cmp(&b.1)));
    Spelled { types, tags }
}

/// [`Types`] and [`Tags`] across `cx.metadata`, a value of several names once under the
/// name it is drawn by, a book holding two of its names counted once; most held first.
fn in_use(cx: &Ctx) -> (Types, Tags) {
    held_among(cx, 0..cx.metadata.len())
}

/// `held_among`: [`in_use`] over the books `among` alone.
fn held_among(cx: &Ctx, among: impl IntoIterator<Item = usize>) -> (Types, Tags) {
    let mut types: Types = Vec::new();
    let mut tags: Tags = Vec::new();
    for set in among.into_iter().map(|at| &cx.metadata[at]) {
        let mut seen: Vec<&str> = Vec::new();
        let mut had: Vec<(&str, &str)> = Vec::new();
        for tag in &set.tags {
            let r#type = cx.linked.shown(Name::Type(&tag.r#type));
            if !seen.contains(&r#type) {
                seen.push(r#type);
                match types.iter_mut().find(|(t, _)| t == r#type) {
                    Some((_, n)) => *n += 1,
                    None => types.push((r#type.to_string(), 1)),
                }
            }
            let shown = cx.linked.shown(Name::Tag(&tag.r#type, &tag.tag));
            if had.contains(&(r#type, shown)) {
                continue;
            }
            had.push((r#type, shown));
            match tags.iter_mut().find(|(t, g, _)| t == r#type && g == shown) {
                Some((.., n)) => *n += 1,
                None => tags.push((r#type.to_string(), shown.to_string(), 1)),
            }
        }
    }
    types.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    tags.sort_by(|a, b| b.2.cmp(&a.2).then(a.1.cmp(&b.1)));
    (types, tags)
}

/// `Offered`: one option of a pick list: the words it puts in its field, the words typed are
/// matched against, the type it is a tag of (lower case, as drawn), whether it is a language of
/// [`names::LANGUAGES`], the type a type is drawn among, and what it shows, its count beside.
struct Offered {
    name: String,
    words: String,
    r#type: String,
    lang: bool,
    among: Option<String>,
    shown: String,
    small: String,
}

/// `offers`: what the pick list `offer` lists: [`spelled`]'s types or tags, each with the books
/// holding it (a tag under its type's drawn name, the languages of [`names::LANGUAGES`] no tag
/// names after them), or `names`.
fn offers(cx: &Ctx, offer: Offer, names_held: &[(String, usize)]) -> Vec<Offered> {
    let books = |n: usize| counted(cx.s.n_books, n as i64);
    match offer {
        Offer::Types => spelled(cx)
            .types
            .into_iter()
            .map(|(r#type, n)| {
                let shown = cx.linked.shown(Name::Type(&r#type)).to_lowercase();
                Offered {
                    words: r#type.to_lowercase(),
                    among: (shown != r#type.to_lowercase()).then_some(shown),
                    shown: r#type.clone(),
                    name: r#type,
                    r#type: String::new(),
                    lang: false,
                    small: books(n),
                }
            })
            .collect(),
        Offer::Tags => {
            let Spelled { tags, .. } = spelled(cx);
            let mut out: Vec<Offered> = tags
                .iter()
                .map(|(r#type, tag, n)| Offered {
                    name: tag.clone(),
                    words: tag.to_lowercase(),
                    r#type: cx.linked.shown(Name::Type(r#type)).to_lowercase(),
                    lang: false,
                    among: None,
                    shown: tag.clone(),
                    small: books(*n),
                })
                .collect();
            let held: Vec<&str> = tags
                .iter()
                .filter(|(r#type, ..)| names::is_type(r#type))
                .filter_map(|(_, tag, _)| names::code_of(tag))
                .collect();
            for (code, ..) in names::LANGUAGES.iter().filter(|(c, ..)| !held.contains(c)) {
                let name = language_name(cx, code);
                let own = names::own(code).unwrap_or(code);
                let shown = match own == name {
                    true => name.clone(),
                    false => format!("{own} · {name}"),
                };
                out.push(Offered {
                    words: format!("{own} {name} {code}").to_lowercase(),
                    name,
                    r#type: String::new(),
                    lang: true,
                    among: None,
                    shown,
                    small: code.to_string(),
                });
            }
            out
        }
        Offer::Names => names_held
            .iter()
            .map(|(name, n)| Offered {
                name: name.clone(),
                words: name.to_lowercase(),
                r#type: String::new(),
                lang: false,
                among: None,
                shown: name.clone(),
                small: books(*n),
            })
            .collect(),
    }
}

/// `shown_type`: the type `words` (lower case) name as its tags are listed under, the one a type
/// drawn among another's names is drawn by.
fn shown_type(cx: &Ctx, words: &str) -> String {
    offers(cx, Offer::Types, &[])
        .into_iter()
        .find(|o| o.name.to_lowercase() == words)
        .and_then(|o| o.among)
        .unwrap_or_else(|| words.to_string())
}

/// `pick`: while the field `key` names holds the keys, the options of `offer` its words
/// match, a tag's under the type `r#type` names (lower case; the languages too under a type of
/// [`names::TYPES`]), less `held` and `not` (lower case); laid under the field, `least` wide at
/// the least where given, else as wide as it; `None` where it lacks the keys or none match.
fn pick(
    cx: &Ctx,
    key: &Key,
    offer: Offer,
    r#type: &str,
    held: &[String],
    not: &[String],
    least: Option<f32>,
) -> Option<AnyElement> {
    pick_of(cx, key, offers(cx, offer, &[]), r#type, held, not, least)
}

/// `pick_of`: [`pick`] over `offered`.
fn pick_of(
    cx: &Ctx,
    key: &Key,
    offered: Vec<Offered>,
    r#type: &str,
    held: &[String],
    not: &[String],
    least: Option<f32>,
) -> Option<AnyElement> {
    if !cx.focused(key) || cx.held.shut.as_ref() == Some(key) {
        return None;
    }
    let look = &cx.look;
    let typed = typed(cx, key).trim().to_lowercase();
    let languages: Vec<String> = names::TYPES.iter().map(|t| t.to_lowercase()).collect();
    let spoken = !r#type.is_empty() && languages.iter().any(|t| t == r#type);
    let shown: Vec<Offered> = offered
        .into_iter()
        .filter(|o| typed.is_empty() || o.words.contains(&typed))
        .filter(|o| r#type.is_empty() || o.r#type == r#type || (spoken && o.lang))
        .filter(|o| {
            let name = o.name.to_lowercase();
            !held.contains(&name) && !not.contains(&name)
        })
        .collect();
    if shown.is_empty() {
        return None;
    }
    let options = shown.into_iter().enumerate().map(|(nth, o)| {
        cx.ui
            .held(
                div()
                    .id(("pick", nth))
                    .flex()
                    .justify_between()
                    .gap(px(10.))
                    .px(px(12.))
                    .py(px(5.))
                    .hover(|this| this.bg(c(look.accent_soft))),
                Act::Option(key.clone(), o.name.clone()),
            )
            .cursor_default()
            .child(div().min_w_0().child(o.shown))
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(c(look.faint))
                    .child(o.small),
            )
    });
    let list = div()
        .id("pick-list")
        .absolute()
        .top(relative(1.))
        .left_0()
        .map(|this| match least {
            Some(least) => this.min_w(px(least)),
            None => this.right_0(),
        })
        .mt(px(4.))
        .max_h(px(280.))
        .overflow_y_scroll()
        .rounded(px(8.))
        .bg(c(look.card))
        .shadow(vec![
            drop(0., 0., 1., c(look.rule)),
            drop(8., 20., 0., gpui::hsla(0., 0., 0., 0.12)),
        ])
        .py(px(4.))
        .text_size(px(13.))
        .text_color(c(look.ink))
        .font_weight(gpui::FontWeight::NORMAL)
        .occlude()
        .children(options);
    Some(deferred(list).with_priority(1).into_any_element())
}

/// `adder`: the bulk editor's Type and Tag fields with Add, each offering its pick list,
/// the tags under the type typed.
fn adder(cx: &Ctx) -> Div {
    let look = &cx.look;
    let w = cx.w;
    let kind = shown_type(cx, &typed(cx, &Key::AddType).trim().to_lowercase());
    let r#type = labelled(
        look,
        w.type_field,
        cx.boxed(Key::AddType, String::new, |_| {}),
    )
    .mb_0()
    .children(pick(cx, &Key::AddType, Offer::Types, "", &[], &[], None));
    let tag = labelled(
        look,
        w.tag_field,
        cx.boxed(Key::AddTag, String::new, |_| {}),
    )
    .mb_0()
    .children(pick(cx, &Key::AddTag, Offer::Tags, &kind, &[], &[], None));
    div()
        .flex()
        .items_start()
        .gap(px(8.))
        .mb(px(16.))
        .child(div().flex_none().w(px(150.)).child(r#type))
        .child(div().flex_none().w(px(200.)).child(tag))
        .child(
            div().pt(px(19.)).flex().gap(px(6.)).child(
                cx.ui
                    .on(style::button(look).id("save-tag"), Act::SaveTag)
                    .child(w.add),
            ),
        )
}

/// `by`'s name and field: the [`Name`] its value is, and the field it links in.
fn name_of(by: &By) -> Option<(Name<'_>, Linked)> {
    match by {
        By::Author(Some(v)) => Some((Name::Author(v), Linked::Author)),
        By::Publisher(Some(v)) => Some((Name::Publisher(v), Linked::Publisher)),
        By::Tag(t, Some(v)) => Some((Name::Tag(t, v), Linked::Tag)),
        _ => None,
    }
}

/// `chip`: `by`'s chip on Books, its value drawn by its most held name, the others in its tooltip,
/// its × going back to `back`, with Rename… where `by` names a value, *Same as…* for an author or
/// a publisher, and *Separate* where an `l` row joins its names.
pub(super) fn chip(cx: &Ctx, by: &By, back: Route) -> Vec<AnyElement> {
    let look = &cx.look;
    let w = cx.w;
    let what = match by {
        By::Author(_) => w.author_chip.to_string(),
        By::Publisher(_) => w.publisher_field.to_string(),
        By::Tag(t, _) => t.clone(),
    };
    let named = name_of(by);
    let also = named
        .map(|(name, _)| cx.linked.also(name))
        .unwrap_or_default();
    let filter = tip(
        cx,
        style::chip(look, true).flex().items_start().gap(px(6.)),
        &also,
    )
    .child(
        div()
            .text_size(px(10.))
            .mt(style::sink(10., 12.))
            .opacity(0.7)
            .child(what),
    )
    .child(
        div().min_w_0().child(
            named
                .map_or(w.not_set, |(name, _)| cx.linked.shown(name))
                .to_string(),
        ),
    )
    .child(
        cx.link("chip-off", back)
            .opacity(0.6)
            .hover(|this| this.opacity(1.))
            .child("×"),
    );
    let mut out = vec![filter.into_any_element()];
    let Some((name, linked)) = named else {
        return out;
    };
    out.push(
        cx.ui
            .on(act_chip(look).id("rename"), Act::Rename)
            .child(w.rename)
            .into_any_element(),
    );
    if linked == Linked::Tag {
        return out;
    }
    let shown = cx.linked.shown(name);
    let every = cx.linked.every(name);
    let asked = |names: Vec<String>| Linking {
        linked,
        r#type: String::new(),
        names,
    };
    out.push(
        cx.ui
            .on(
                act_chip(look).id("same-as"),
                Act::SameAs(Box::new(same(
                    cx,
                    &asked(vec![shown.to_string()]),
                    Offer::Names,
                    shown,
                    &every,
                ))),
            )
            .child(w.same_as)
            .into_any_element(),
    );
    if cx.linked.linked(name) {
        out.push(separate(
            cx,
            &asked(owned(&every)),
            true,
            "separate-chip".into(),
        ));
    }
    out
}

/// `renaming`: while Rename… stands open, the field renaming `by` on the books `shown`
/// holding it; for a value of several names, a field for each name the books shown hold, renaming
/// that name alone.
pub(super) fn renaming(cx: &Ctx, by: &By, shown: &[usize]) -> Option<AnyElement> {
    if !matches!(cx.held.editing, Some(Editing::Renaming)) {
        return None;
    }
    let look = &cx.look;
    let w = cx.w;
    let (name, _) = name_of(by)?;
    let field = |value: &str, count: usize| {
        labelled(
            look,
            counted(w.rename_ask, count as i64).replace("{v}", value),
            cx.boxed(Key::Rename(value.to_string()), || value.to_string(), |_| {}),
        )
        .mb_0()
        .into_any_element()
    };
    let fields: Vec<AnyElement> = match cx.linked.linked(name) {
        false => vec![field(name.words(), shown.len())],
        true => cx
            .linked
            .every(name)
            .into_iter()
            .filter_map(|each| {
                let one = match by {
                    By::Author(_) => By::Author(Some(each.to_string())),
                    By::Publisher(_) => By::Publisher(Some(each.to_string())),
                    By::Tag(t, _) => By::Tag(t.clone(), Some(each.to_string())),
                };
                let count = shown
                    .iter()
                    .filter(|at| one.holds(&values(cx, **at), &Default::default()))
                    .count();
                (count > 0).then(|| field(each, count))
            })
            .collect(),
    };
    Some(
        div()
            .flex()
            .items_start()
            .gap(px(8.))
            .mb(px(16.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .max_w(px(420.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .children(fields),
            )
            .child(
                div()
                    .pt(px(19.))
                    .flex()
                    .gap(px(6.))
                    .child(
                        cx.ui
                            .on(style::act(look).id("cancel-rename"), Act::CloseMeta)
                            .child(cx.s.cancel),
                    )
                    .child(
                        cx.ui
                            .on(style::button(look).id("save-rename"), Act::SaveRename)
                            .child(w.rename_do),
                    ),
            )
            .into_any_element(),
    )
}

/// `linking`: while *Same as…* stands set out, the field counting a value as one with
/// another, its pick list as asked; with `by` an author or a publisher, that field's names in use,
/// each apart, most held first.
pub(super) fn linking(cx: &Ctx, by: Option<&By>) -> Option<AnyElement> {
    let Some(Editing::Linking(same)) = &cx.held.editing else {
        return None;
    };
    let look = &cx.look;
    let w = cx.w;
    let named = |at: usize| -> Vec<String> {
        let values = values(cx, at);
        match by {
            Some(By::Author(Some(_))) => values.authors,
            Some(By::Publisher(Some(_))) => values.publisher.into_iter().collect(),
            _ => Vec::new(),
        }
    };
    let mut held: Vec<(String, usize)> = Vec::new();
    for at in 0..cx.stats.books.len() {
        for name in named(at) {
            match held.iter_mut().find(|(n, _)| *n == name) {
                Some((_, books)) => *books += 1,
                None => held.push((name, 1)),
            }
        }
    }
    held.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let r#type = match same.pick {
        Offer::Tags => shown_type(cx, &same.r#type),
        _ => String::new(),
    };
    let offered = offers(cx, same.pick, &held);
    let field = labelled(
        look,
        same.ask.clone(),
        cx.boxed(Key::Link, String::new, |_| {}),
    )
    .mb_0()
    .children(pick_of(
        cx,
        &Key::Link,
        offered,
        &r#type,
        &[],
        &same.not,
        None,
    ));
    Some(
        div()
            .flex()
            .items_start()
            .gap(px(8.))
            .mb(px(16.))
            .child(div().flex_1().min_w_0().max_w(px(420.)).child(field))
            .child(
                div()
                    .pt(px(19.))
                    .flex()
                    .gap(px(6.))
                    .child(
                        cx.ui
                            .on(style::act(look).id("cancel-link"), Act::CloseMeta)
                            .child(cx.s.cancel),
                    )
                    .child(
                        cx.ui
                            .on(style::button(look).id("save-link"), Act::SaveLink)
                            .child(w.same_as_do),
                    ),
            )
            .into_any_element(),
    )
}

/// `chosen`: the selection's bar over `total` books in the shelf chips' place: how many
/// are picked, Edit… opening the bulk editor, and Unpick.
pub(super) fn chosen(cx: &Ctx, total: usize) -> Div {
    let look = &cx.look;
    let w = cx.w;
    let n = cx.held.picked.len();
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .text_size(px(13.))
        .child(div().font_weight(SEMIBOLD).child(counted(
            &w.chosen.replace("{n}", &n.to_string()),
            total as i64,
        )))
        .child(
            cx.ui
                .on(style::button(look).id("bulk"), Act::Bulk)
                .child(w.edit_many),
        )
        .child(
            cx.ui
                .on(
                    style::quiet(look)
                        .id("unpick")
                        .px(px(6.))
                        .py(px(4.))
                        .hover(|this| this.text_color(c(look.ink))),
                    Act::Unpick,
                )
                .child(w.unpick),
        )
}

/// `sheet`: the bulk editor `held` holds open on the books picked: the authors and the
/// publisher, each field stating what the books hold, or giving each its own back; their tags,
/// each type's group a field for the type and a pill for each tag, how many of the books hold it
/// where not all do; the fields adding a tag; Cancel and Apply.
pub(super) fn sheet(cx: &Ctx, sheet: &Sheet) -> AnyElement {
    let look = &cx.look;
    let w = cx.w;
    let total = sheet.books.len();
    let picked: Vec<Values> = sheet.books.iter().map(|at| values(cx, *at)).collect();
    let field = |label: &str, field: &'static str, back: &str, held: Vec<String>| {
        let on = sheet.back.contains(field);
        let mut distinct: Vec<String> = Vec::new();
        for value in held.into_iter().filter(|v| !v.is_empty()) {
            if !distinct.contains(&value) {
                distinct.push(value);
            }
        }
        let placeholder = match distinct.len() {
            0 => w.leave_none.to_string(),
            1 => format!("{} · {}", w.leave, distinct[0]),
            n => counted(w.leave_values, n as i64),
        };
        let clear = cx
            .ui
            .on(
                div()
                    .id(id(format_args!("bulk-back-{field}")))
                    .ml(px(8.))
                    .text_size(px(11.))
                    .map(|this| match on {
                        true => this
                            .px(px(8.))
                            .rounded(px(999.))
                            .bg(c(look.accent))
                            .text_color(c(look.paper)),
                        false => this.text_color(c(look.accent)),
                    }),
                Act::BulkBack(field),
            )
            .child(back.to_string());
        let label = div()
            .flex()
            .items_start()
            .child(label.to_string())
            .child(clear);
        let boxed = match on {
            true => div()
                .w_full()
                .px(px(12.))
                .py(px(7.))
                .rounded(px(8.))
                .border_1()
                .border_color(c(look.rule))
                .bg(c(look.card))
                .text_size(px(14.))
                .text_color(c(look.faint))
                .opacity(0.45)
                .child(placeholder),
            false => cx.boxed(Key::Sheet(field), String::new, |f| {
                f.set_placeholder(placeholder.clone())
            }),
        };
        labelled(look, label, boxed)
    };
    let authors: Vec<String> = picked.iter().map(|v| v.authors.join(" & ")).collect();
    let publishers: Vec<String> = picked
        .iter()
        .map(|v| v.publisher.clone().unwrap_or_default())
        .collect();
    let mut groups: Vec<&str> = Vec::new();
    for tag in &sheet.tags {
        if !groups.contains(&tag.r#type.as_str()) {
            groups.push(&tag.r#type);
        }
    }
    let retag = groups.into_iter().enumerate().map(|(row, r#type)| {
        let under: Vec<&super::act::SheetTag> =
            sheet.tags.iter().filter(|t| t.r#type == r#type).collect();
        let kind = match under.iter().all(|t| t.new) {
            true => div().child(r#type.to_string()),
            false => {
                let key = Key::SheetType(r#type.to_string());
                let focused = cx.focused(&key);
                let field = cx.field(
                    key.clone(),
                    || r#type.to_string(),
                    |field| {
                        field.set_fit(Some(2.), 0.);
                        field.set_colors(c(look.faint), style::selection());
                    },
                );
                let el = div()
                    .px(px(12.))
                    .py(px(5.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(c(if focused { look.accent } else { look.rule }))
                    .bg(c(look.card))
                    .text_size(px(13.))
                    .text_color(c(look.soft))
                    .when(focused, |this| {
                        this.shadow(vec![drop(0., 0., 3., c(look.accent_soft))])
                    });
                div().relative().child(cx.input(el, &field)).children(pick(
                    cx,
                    &key,
                    Offer::Types,
                    "",
                    &[],
                    &[],
                    Some(220.),
                ))
            }
        };
        let kind_typed = match under.iter().all(|t| t.new) {
            true => String::new(),
            false => {
                let words = typed(cx, &Key::SheetType(r#type.to_string()));
                shown_type(cx, &words.trim().to_lowercase())
            }
        };
        let pills = under.iter().enumerate().map(|(nth, t)| {
            let key = Key::SheetTag(t.r#type.clone(), t.tag.clone());
            let focused = cx.focused(&key);
            let words = match t.new {
                true => div()
                    .py(px(5.))
                    .pl(px(11.))
                    .text_color(c(look.accent))
                    .child(t.tag.clone()),
                false => {
                    let field = cx.field(
                        key.clone(),
                        || t.tag.clone(),
                        |field| {
                            field.set_fit(Some(2.), 0.);
                            field.set_colors(c(look.faint), style::selection());
                        },
                    );
                    let el = div()
                        .py(px(5.))
                        .pl(px(11.))
                        .when(t.gone, |this| this.line_through().text_color(c(look.faint)));
                    div().relative().child(cx.input(el, &field)).children(pick(
                        cx,
                        &key,
                        Offer::Tags,
                        &kind_typed,
                        &[],
                        &[],
                        Some(220.),
                    ))
                }
            };
            let some = (t.held > 0 && t.held < total).then(|| {
                div()
                    .text_size(px(11.))
                    .text_color(c(look.faint))
                    .whitespace_nowrap()
                    .child(counted(
                        &w.of_some.replace("{n}", &t.held.to_string()),
                        total as i64,
                    ))
            });
            let drop_tag = cx
                .ui
                .tipped(
                    cx.ui.on(
                        div()
                            .id(id(format_args!("drop-tag-{row}-{nth}")))
                            .px(px(2.))
                            .text_size(px(12.))
                            .line_height(px(12.))
                            .text_color(c(look.faint))
                            .hover(|this| this.text_color(c(look.ink))),
                        Act::DropTag(
                            sheet
                                .tags
                                .iter()
                                .position(|held| std::ptr::eq(held, *t))
                                .unwrap_or_default(),
                        ),
                    ),
                    w.remove_tip.to_string(),
                )
                .child("×");
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .pr(px(7.))
                .rounded(px(999.))
                .bg(c(look.card))
                .border_1()
                .text_size(px(13.))
                .map(|this| match (focused, t.new) {
                    (true, _) => this.border_color(c(look.accent)).shadow(vec![drop(
                        0.,
                        0.,
                        3.,
                        c(look.accent_soft),
                    )]),
                    (false, true) => this.border_color(c(look.accent)),
                    (false, false) => this.border_color(c(look.rule)),
                })
                .child(words)
                .children(some)
                .child(drop_tag)
        });
        div()
            .flex()
            .items_start()
            .gap(px(6.))
            .mb(px(8.))
            .child(
                div()
                    .flex_none()
                    .w(px(150.))
                    .min_h(px(30.))
                    .flex()
                    .items_center()
                    .text_size(px(12.))
                    .text_color(c(look.soft))
                    .child(kind),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .children(pills),
            )
    });
    let tags = div()
        .relative()
        .mb(px(12.))
        .child(
            div()
                .mb(px(4.))
                .text_size(px(11.))
                .text_color(c(look.soft))
                .child(w.tags_field),
        )
        .children(retag);
    let card = style::serif(div(), &cx.tag)
        .w_full()
        .max_w(px(560.))
        .mx_auto()
        .mb(px(28.))
        .rounded(px(14.))
        .bg(c(look.paper))
        .shadow(vec![
            drop(0., 0., 1., c(look.rule)),
            drop(2., 6., 0., gpui::hsla(0., 0., 0., 0.12)),
            drop(24., 60., 0., gpui::hsla(0., 0., 0., 0.22)),
        ])
        .pt(px(22.))
        .px(px(24.))
        .pb(px(18.))
        .child(
            div()
                .text_size(px(20.))
                .font_weight(SEMIBOLD)
                .mb(px(4.))
                .child(counted(w.edit_books, total as i64)),
        )
        .child(
            style::sans(div(), &cx.tag)
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(look.soft))
                        .mb(px(16.))
                        .child(w.leave_note),
                )
                .child(field(w.authors_field, "authors", w.each_own, authors))
                .child(field(w.publisher_field, "publisher", w.empty, publishers))
                .child(tags)
                .child(adder(cx))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(6.))
                        .mt(px(6.))
                        .child(
                            cx.ui
                                .on(style::act(look).id("cancel-bulk"), Act::CloseMeta)
                                .child(cx.s.cancel),
                        )
                        .child(
                            cx.ui
                                .on(style::button(look).id("apply-bulk"), Act::ApplyBulk)
                                .child(counted(w.apply_to, total as i64)),
                        ),
                ),
        );
    cx.track("sheet", card).into_any_element()
}

/// `suggestions`: what Books suggests for the books `shown`: a language tag their characters
/// settle where `cx.metadata` holds none, and authors written surname first turned round; `None`
/// where there is none to make.
pub(super) fn suggestions(cx: &Ctx, shown: &[usize]) -> Option<AnyElement> {
    let look = &cx.look;
    let w = cx.w;
    let (types, tags) = in_use(cx);
    // `kind`: the type of `names::TYPES` most held, else the one `cx.lang` names.
    let kind = types
        .iter()
        .find(|(t, _)| names::is_type(t))
        .map_or_else(|| names::type_word(cx.lang).to_string(), |(t, _)| t.clone());
    let mut by_language: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    let mut turned: Vec<(usize, String)> = Vec::new();
    for &at in shown {
        let book = &cx.stats.books[at];
        let spoken = cx.metadata[at]
            .tags
            .iter()
            .any(|t| names::is_type(&t.r#type));
        if !spoken && let Some(code) = metadata::suggested_language(&book.title, &book.author) {
            by_language.entry(code).or_default().push(at);
        }
        if let Some(authors) = metadata::suggested_authors(&book.author) {
            turned.push((at, authors));
        }
    }
    let line = |nth: usize, said: String, act: Act, button: String| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .my(px(4.))
            .child(div().min_w_0().child(said))
            .child(
                cx.ui
                    .on(style::button(look).id(("suggest", nth)), act)
                    .child(button),
            )
            .into_any_element()
    };
    let mut out: Vec<AnyElement> = Vec::new();
    for (code, books) in &by_language {
        let titles: Vec<String> = books
            .iter()
            .map(|at| cx.stats.books[*at].title.clone())
            .collect();
        // `name`: the tag in use naming `code`, else its name in `cx.lang`.
        let name = tags
            .iter()
            .find(|(t, tag, _)| names::is_type(t) && names::code_of(tag) == Some(*code))
            .map_or_else(|| language_name(cx, code), |(_, tag, _)| tag.clone());
        let patch = Patch {
            add: vec![Tag {
                r#type: kind.clone(),
                tag: name.clone(),
            }],
            ..Patch::default()
        };
        let each: Vec<(Named, Patch)> = books
            .iter()
            .map(|at| (named(cx, *at), patch.clone()))
            .collect();
        out.push(line(
            out.len(),
            counted(w.look_lang, books.len() as i64)
                .replace("{lang}", &name)
                .replace("{titles}", &titles.join(", ")),
            Act::Suggest(each),
            w.set_lang.replace("{lang}", &name),
        ));
    }
    if !turned.is_empty() {
        let list: Vec<String> = turned
            .iter()
            .map(|(at, to)| format!("{} → {to}", cx.stats.books[*at].author))
            .collect();
        let each: Vec<(Named, Patch)> = turned
            .iter()
            .map(|(at, to)| {
                (
                    named(cx, *at),
                    Patch {
                        authors: Some(Change::To(to.clone())),
                        ..Patch::default()
                    },
                )
            })
            .collect();
        out.push(line(
            out.len(),
            counted(w.surname_first, turned.len() as i64).replace("{list}", &list.join(" · ")),
            Act::Suggest(each),
            w.turn_them.to_string(),
        ));
    }
    (!out.is_empty()).then(|| {
        div()
            .bg(c(look.card))
            .shadow(vec![drop(0., 0., 1., c(look.rule))])
            .rounded(px(10.))
            .px(px(14.))
            .py(px(8.))
            .mb(px(22.))
            .text_size(px(13.))
            .children(out)
            .into_any_element()
    })
}

/// `Bar`: one value's bar, its name, time and books, the Books it opens, and the
/// value's other names its tooltip says.
struct Bar {
    name: String,
    lang: Option<String>,
    secs: i64,
    books: usize,
    to: Route,
    also: String,
}

/// `bar`'s tooltip: its name, the value's other names, then `figures`.
fn bar_tip(bar: &Bar, figures: &[&str]) -> String {
    let mut parts: Vec<&str> = vec![bar.name.as_str()];
    if !bar.also.is_empty() {
        parts.push(&bar.also);
    }
    parts.extend(figures);
    parts.join(" · ")
}

/// `headed`: a card's head naming `head`, its other names in its tooltip.
fn headed(cx: &Ctx, head: &str, others: &[&str]) -> Div {
    tip(cx, div(), others).child(style::upper(head))
}

/// `card_head`: a chart's heading, `head` at the left and `said` at the right.
fn card_head(cx: &Ctx, head: Div, said: String) -> Div {
    let look = &cx.look;
    div()
        .flex()
        .justify_between()
        .mb(px(10.))
        .text_size(px(12.))
        .font_weight(SEMIBOLD)
        .text_color(c(look.soft))
        .child(head)
        .child(
            div()
                .min_w_0()
                .font_weight(gpui::FontWeight::NORMAL)
                .text_color(c(look.faint))
                .child(said),
        )
}

/// `note`: a small faint line closing a card.
fn note(cx: &Ctx) -> Div {
    div()
        .mt(px(10.))
        .text_size(px(11.))
        .text_color(c(cx.look.faint))
}

/// `charts`: `days`' charts off `breakdown`, the whole record's where `None`: authors, publishers,
/// languages and each type of tag, a value not set as its own bar, each opening Books narrowed to
/// it under `window`, [`Ctx::per_row`] cards to a row; empty where no book read sets any.
pub(super) fn charts(
    cx: &Ctx,
    days: Option<RangeInclusive<i64>>,
    window: Option<Window>,
) -> Vec<AnyElement> {
    let w = cx.w;
    let figures = cx.held.blocks.kept("charts", || {
        let read = breakdown::read(
            cx.stats,
            days.as_ref(),
            |at| cx.stats.books[at].read_seconds(cx.from),
            |at| values(cx, at),
        );
        (!read.is_empty()).then(|| {
            let months = months(cx, days.as_ref());
            let spans: Vec<RangeInclusive<i64>> =
                months.iter().map(|(_, span)| span.clone()).collect();
            Figures {
                total: read.iter().map(|(_, secs, _)| secs).sum(),
                figured: breakdown::ranked(&read, cx.linked),
                languages: breakdown::languages(cx.stats, &read, &every(cx), cx.linked, &spans),
                months,
            }
        })
    });
    let Some(Figures {
        total,
        figured,
        months,
        languages,
    }) = figures.as_ref()
    else {
        return Vec::new();
    };
    let total = *total;
    let count = figured.len() + usize::from(languages.is_some());
    let wide = |at: usize| cx.card_width(at, count);
    let mut cards: Vec<Card> = Vec::new();
    for card in figured
        .iter()
        .filter(|c| !matches!(c.ranks, Ranks::Type(_)))
    {
        let (chart, head) = match card.ranks {
            Ranks::Authors => ("authors", w.authors_head),
            _ => ("publishers", w.publishers_head),
        };
        cards.push(Box::new(move || {
            let (bars, unset) = drawn(cx, card, window);
            let head = div().child(style::upper(head));
            ranked(cx, chart, head, total, bars, unset, None)
        }));
    }
    if let Some(card) = languages {
        let width = wide(cards.len());
        cards.push(Box::new(move || {
            languages_chart(cx, card, months, window, total, width)
        }));
    }
    for card in figured {
        let Ranks::Type(r#type) = &card.ranks else {
            continue;
        };
        let width = wide(cards.len());
        cards.push(Box::new(move || {
            let (bars, unset) = drawn(cx, card, window);
            let note = card
                .doubled
                .then(|| w.counts_each.replace("{t}", &date::duration(total, cx.s)));
            let also: Vec<&str> = card.also.iter().map(String::as_str).collect();
            let head = headed(cx, r#type, &also);
            match card.numbers {
                true => columns(cx, r#type, head, bars, unset, note, width),
                false => ranked(
                    cx,
                    &format!("type {}", r#type),
                    head,
                    total,
                    bars,
                    unset,
                    note,
                ),
            }
        }));
    }
    split(cx, "chart", cards)
}

/// `Figures`: what [`charts`] draws: the time read, the ranked cards, the months and the
/// languages card.
struct Figures {
    total: i64,
    figured: Vec<breakdown::Ranked>,
    months: Vec<(String, RangeInclusive<i64>)>,
    languages: Option<breakdown::Languages>,
}

/// `drawn`: `card`'s bars and its bar not set as a card draws them, each opening Books
/// narrowed to its value under `window`, an author's name in its first book's language.
fn drawn(cx: &Ctx, card: &breakdown::Ranked, window: Option<Window>) -> (Vec<Bar>, Vec<Bar>) {
    let w = cx.w;
    let one = |bar: &breakdown::Bar| {
        let by = match &card.ranks {
            Ranks::Authors => By::Author(bar.name.clone()),
            Ranks::Publishers => By::Publisher(bar.name.clone()),
            Ranks::Type(r#type) => By::Tag(r#type.clone(), bar.name.clone()),
        };
        let lang = match (&card.ranks, &bar.name) {
            (Ranks::Authors, Some(name)) => {
                let named = language_of(&cx.stats.books[bar.first].language, name);
                (!named.is_empty()).then_some(named)
            }
            _ => None,
        };
        let also: Vec<&str> = bar.also.iter().map(String::as_str).collect();
        Bar {
            name: bar.name.as_deref().unwrap_or(w.not_set).to_string(),
            lang,
            secs: bar.secs,
            books: bar.books,
            to: narrowed(by, window),
            also: match also.is_empty() {
                true => String::new(),
                false => said_also(cx, &also),
            },
        }
    };
    (
        card.bars.iter().map(one).collect(),
        card.unset.iter().map(one).collect(),
    )
}

/// `ranked`: the card `chart` keys, of ranked bars headed `head`: `bars` by time, the most read in
/// the mark's colour, the first [`TOP`] shown and the rest behind Show all, then `unset` and
/// `note`; its head states `total` and the most.
fn ranked(
    cx: &Ctx,
    chart: &str,
    head: Div,
    total: i64,
    mut bars: Vec<Bar>,
    unset: Vec<Bar>,
    note_said: Option<String>,
) -> AnyElement {
    let look = &cx.look;
    let s = cx.s;
    let w = cx.w;
    bars.sort_by(|a, b| b.secs.cmp(&a.secs).then(a.name.cmp(&b.name)));
    let most = bars
        .iter()
        .chain(&unset)
        .map(|b| b.secs)
        .max()
        .unwrap_or(0)
        .max(1);
    let whole = cx.held.whole.contains(chart);
    let books = |n: usize| counted(s.n_books, n as i64);
    let said = format!(
        "{} · {} {}",
        date::duration(total, s),
        s.most,
        bars.first().map(|b| b.name.as_str()).unwrap_or_default()
    );
    let rows = bars
        .iter()
        .map(|bar| (bar, false))
        .chain(unset.iter().map(|bar| (bar, true)));
    let mut list = div();
    for (n, (bar, not_set)) in rows.enumerate() {
        let colour = match (n, not_set) {
            (_, true) => UNSET,
            (0, false) => MOST,
            _ => BAR,
        };
        if !not_set && n >= TOP && !whole {
            continue;
        }
        let time = date::duration(bar.secs, s);
        let share = bar.secs as f32 / most as f32 * 0.78;
        let who = style::tagged(div(), bar.lang.as_deref().unwrap_or_default())
            .flex_none()
            .w(px(132.))
            .text_size(px(12.))
            .text_color(c(if not_set { look.faint } else { look.ink }))
            .truncate()
            .group_hover("ranked", |this| this.underline())
            .child(bar.name.clone());
        let row = cx
            .ui
            .tipped(
                cx.link(id(format_args!("{chart}-{n}")), bar.to.clone()),
                bar_tip(bar, &[&time, &books(bar.books)]),
            )
            .group("ranked")
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(27.))
            .child(who)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(17.))
                    .child(div().h_full().w(relative(share)).bg(c(colour))),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(64.))
                    .text_size(px(11.))
                    .text_color(c(look.ink))
                    .text_right()
                    .whitespace_nowrap()
                    .child(time),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(54.))
                    .text_size(px(11.))
                    .text_color(c(look.faint))
                    .text_right()
                    .child(books(bar.books)),
            );
        list = list.child(row);
    }
    let more = (bars.len() > TOP).then(|| {
        let said = match whole {
            true => w.show_top.replace("{d}", &TOP.to_string()),
            false => w.show_all.replace("{d}", &bars.len().to_string()),
        };
        whole_button(cx, chart).child(said)
    });
    let notes = note_said.map(|said| note(cx).child(said));
    div()
        .child(card_head(cx, head, said))
        .child(style::card(look).child(list).children(more).children(notes))
        .into_any_element()
}

/// `whole_button`: the button showing the chart `chart` keys whole, or short again.
pub(super) fn whole_button(cx: &Ctx, chart: &str) -> Stateful<Div> {
    let look = &cx.look;
    cx.ui.on(
        div()
            .id(id(format_args!("whole-{chart}")))
            .mt(px(8.))
            .text_size(px(12.))
            .text_color(c(look.accent))
            .hover(|this| this.underline()),
        Act::Whole(chart.to_string()),
    )
}

/// `columns`: `bars` as columns `width` wide under `head`, for the type `r#type` whose tags are
/// all numbers: a column a number, every whole number between standing, the most read in the mark
/// and each holding books opening Books narrowed to it; `unset` stated under them.
fn columns(
    cx: &Ctx,
    r#type: &str,
    head: Div,
    bars: Vec<Bar>,
    unset: Vec<Bar>,
    note_said: Option<String>,
    width: f32,
) -> AnyElement {
    let look = &cx.look;
    let s = cx.s;
    let w = cx.w;
    let numbered: Vec<(i64, &Bar)> = bars
        .iter()
        .filter_map(|b| b.name.parse::<i64>().ok().map(|n| (n, b)))
        .collect();
    let low = numbered.iter().map(|(n, _)| *n).min().unwrap_or(0).min(1);
    let high = numbered.iter().map(|(n, _)| *n).max().unwrap_or(0);
    let top = numbered
        .iter()
        .max_by_key(|(n, b)| (b.secs, *n))
        .map(|(n, _)| *n);
    let said = format!(
        "{} {}",
        s.most,
        top.map(|n| n.to_string()).unwrap_or_default()
    );
    let bar_of = |n: i64| numbered.iter().find(|(m, _)| *m == n).map(|(_, bar)| *bar);
    let shown: Vec<(i64, Option<&Bar>)> =
        (low..=high.min(low + 40)).map(|n| (n, bar_of(n))).collect();
    let values: Vec<i64> = shown
        .iter()
        .map(|(_, bar)| bar.map_or(0, |b| b.secs))
        .collect();
    let axis: Vec<String> = shown.iter().map(|(n, _)| n.to_string()).collect();
    let plot = chart::columns(
        &values,
        &axis,
        chart::spacing(&axis, width),
        top.and_then(|top| shown.iter().position(|(n, _)| *n == top)),
        &|secs| alltime::duration_rows(secs, s),
        &|at| {
            shown[at].1.map_or_else(String::new, |bar| {
                bar_tip(bar, &[&counted(s.n_books, bar.books as i64)])
            })
        },
        &|at| shown[at].1.map(|bar| bar.to.clone()),
        &Look {
            bar: BAR,
            mark: MOST,
            ..cx.look
        },
        width,
        150.0,
        &cx.tag,
    );
    let unset_note = unset.first().map(|bar| {
        note(cx).child(
            cx.link(
                id(format_args!("unset-{type}", type = r#type)),
                bar.to.clone(),
            )
            .hover(|this| this.underline())
            .child(format!(
                "{} · {} · {}",
                w.not_set,
                date::duration(bar.secs, s),
                counted(s.n_books, bar.books as i64)
            )),
        )
    });
    let notes = note_said.map(|said| note(cx).child(said));
    div()
        .child(card_head(cx, head, said))
        .child(
            style::card(look)
                .child(plot.draw(id(format_args!("columns-{type}", type = r#type)), cx.ui))
                .children(unset_note)
                .children(notes),
        )
        .into_any_element()
}

/// `every`: each book's values, by its place in `cx.stats.books`.
fn every(cx: &Ctx) -> Vec<Values> {
    (0..cx.metadata.len()).map(|at| values(cx, at)).collect()
}

/// `languages_chart`: the languages card `card`, off `breakdown::languages`: each language's share
/// of the time read, a book's split evenly among its languages, its legend, and where `months` are
/// more than one, each month's time split by language in columns `width` wide.
fn languages_chart(
    cx: &Ctx,
    card: &Languages,
    months: &[(String, RangeInclusive<i64>)],
    window: Option<Window>,
    total: i64,
    width: f32,
) -> AnyElement {
    let look = &cx.look;
    let s = cx.s;
    let w = cx.w;
    let kind = &card.r#type;
    let hue = hues(cx);
    let colour = |tag: &Option<Tag>| match tag {
        None => UNSET,
        Some(tag) => hue(&tag.tag),
    };
    let top = card
        .parts
        .iter()
        .find_map(|(tag, _)| tag.as_ref().map(|t| t.tag.clone()))
        .unwrap_or_default();
    let also: Vec<&str> = card.also.iter().map(String::as_str).collect();
    let said = format!("{} · {} {}", date::duration(total, s), s.most, top);
    let share = div()
        .flex()
        .gap(px(2.))
        .h(px(22.))
        .mt(px(2.))
        .mb(px(14.))
        .children(card.parts.iter().map(|(tag, secs)| {
            div()
                .h_full()
                .flex_grow(*secs as f32)
                .flex_shrink_1()
                .flex_basis(relative(0.))
                .bg(c(colour(tag)))
        }));
    let legend =
        card.parts
            .iter()
            .zip(&card.shares)
            .enumerate()
            .map(|(nth, ((tag, secs), share))| {
                let (unset, name, by) = match tag {
                    Some(tag) => (
                        false,
                        tag.tag.as_str(),
                        By::Tag(tag.r#type.clone(), Some(tag.tag.clone())),
                    ),
                    None => (true, w.not_set, By::Tag(kind.clone(), None)),
                };
                // `tip` states the name a narrow card cuts, and its other names.
                let mut said = vec![name.to_string()];
                if let Some(t) = tag {
                    let others = cx.linked.also(Name::Tag(&t.r#type, &t.tag));
                    if !others.is_empty() {
                        said.push(said_also(cx, &others));
                    }
                }
                cx.ui
                    .tipped(
                        cx.link(id(format_args!("legend-{nth}")), narrowed(by, window)),
                        said.join(" · "),
                    )
                    .group("legend")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(24.))
                    .text_size(px(12.))
                    .when(unset, |this| this.text_color(c(look.faint)))
                    .child(
                        div()
                            .flex_none()
                            .w(px(12.))
                            .child(div().size(px(10.)).bg(c(colour(tag)))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .group_hover("legend", |this| this.underline())
                            .child(name.to_string()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_right()
                            .text_color(c(look.ink))
                            .whitespace_nowrap()
                            .child(date::duration(*secs, s)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(40.))
                            .text_right()
                            .text_color(c(look.faint))
                            .child(format!("{share}%")),
                    )
            });
    let stacked = (months.len() > 1).then(|| {
        let axis: Vec<String> = months.iter().map(|(name, _)| name.clone()).collect();
        let named: Vec<&str> = card
            .parts
            .iter()
            .map(|(tag, _)| tag.as_ref().map_or(w.not_set, |t| t.tag.as_str()))
            .collect();
        let plot = chart::stacked(
            &card.months,
            &axis,
            &|part| colour(&card.parts[part].0),
            &|at, part| {
                let time = date::duration(card.months[at][part], s);
                format!("{} · {} · {time}", axis[at], named[part])
            },
            &|secs| alltime::duration_rows(secs, s),
            &cx.look,
            width,
            140.0,
            &cx.tag,
        );
        div()
            .mt(px(18.))
            .child(plot.draw("languages-months", cx.ui))
    });
    let split_note = card.split.then(|| note(cx).child(w.split_each));
    div()
        .child(card_head(cx, headed(cx, kind, &also), said))
        .child(
            style::card(look)
                .child(share)
                .child(div().children(legend))
                .children(stacked)
                .children(split_note),
        )
        .into_any_element()
}

/// [`HUES`] by a language's words, in the order the whole record's languages take by
/// time read (`breakdown::language_order`), the same on every span.
fn hues<'a>(cx: &'a Ctx) -> impl Fn(&str) -> [u8; 3] + 'a {
    let order = breakdown::language_order(&every(cx), cx.linked, |at| {
        cx.stats.books[at].read_seconds(cx.from)
    });
    move |words: &str| {
        order
            .iter()
            .position(|held| held == words)
            .and_then(|n| HUES.get(n))
            .copied()
            .unwrap_or(OTHER)
    }
}

/// `days`' months up to `cx.today`'s, the record's from its first day where `None`,
/// each named and as its days.
fn months(cx: &Ctx, days: Option<&RangeInclusive<i64>>) -> Vec<(String, RangeInclusive<i64>)> {
    let (first, last) = match days {
        Some(days) => (*days.start(), (*days.end()).min(cx.today)),
        None => (cx.opened, cx.today),
    };
    let (mut y, mut m, _) = date::civil_from_days(first);
    let (ly, lm, _) = date::civil_from_days(last);
    let mut out = Vec::new();
    while (y, m) <= (ly, lm) && out.len() < 240 {
        let start = date::days_from_civil(y, m, 1);
        let end = date::days_from_civil(y, m, date::days_in_month(y, m));
        let name = cx.s.months_short[(m - 1).clamp(0, 11) as usize].to_string();
        out.push((name, start.max(first)..=end.min(last)));
        (y, m) = match m {
            12 => (y + 1, 1),
            _ => (y, m + 1),
        };
    }
    out
}
