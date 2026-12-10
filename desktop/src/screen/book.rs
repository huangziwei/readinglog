//! [`page`]: one book: its head; the Kindle's part, the reading picked as the Graphs tab draws it
//! and its figures as a board; and its journal, its highlights and notes in either order,
//! narrowed by a search, each part opening its editor in place.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, Stateful, Styled, div, px, relative,
};

use readinglog_native::clippings::Kind;
use readinglog_native::date;
use readinglog_native::highlights::Highlight;
use readinglog_native::ui::paint;
use readinglog_native::view::Way;
use readinglog_native::view::book as book_view;
use readinglog_native::view::book_graphs;
use readinglog_native::view::journal as journal_view;

use super::act::{Act, Editing, Key};
use super::chart::{self, BookStrip};
use super::look::Look;
use super::style::{self, SEMIBOLD, c, drop};
use super::{Ctx, Route, key_of, language_of, markdown, or_page};
use crate::edits::HighlightId;
use crate::widget::trailed::{Trail, Trailed, pre_line};

/// `JOURNAL_COLUMN`: the journal's column beside the Kindle's part.
const JOURNAL_COLUMN: f32 = 640.0;

/// `BESIDE_GAP`: the gap between the Kindle's part and [`JOURNAL_COLUMN`].
const BESIDE_GAP: f32 = 40.0;

/// `BESIDE_CHART`: the narrowest a chart of the Kindle's part is drawn beside the journal.
const BESIDE_CHART: f32 = 560.0;

/// `ROW`: the group every highlight row's hidden buttons stand in, shown under the pointer.
const ROW: &str = "highlight";

/// `APART`: the margin between the parts of a row.
const APART: f32 = 16.0;

/// `beside`: the width the Kindle's part draws its charts at beside the journal, where `width`, a
/// whole card's chart, leaves it [`BESIDE_CHART`] at the least.
fn beside(width: f32) -> Option<f32> {
    Some(width - JOURNAL_COLUMN - BESIDE_GAP).filter(|chart| *chart >= BESIDE_CHART)
}

pub(super) fn page(
    cx: &Ctx,
    at: usize,
    reading: Option<usize>,
    way: Way,
    query: &str,
) -> AnyElement {
    let s = cx.s;
    let look = &cx.look;
    let book = &cx.stats.books[at];
    let tone = cx.tones[at];
    let percent = book.bar_percent().max(0);
    let standing = match (book.is_finished(), book.has_percent()) {
        (true, _) => s.shelf_finished.to_string(),
        (false, true) => s.percent_plain.replace("{d}", &percent.to_string()),
        (false, false) => String::new(),
    };
    let listed = journal_view::listing(
        cx.stats,
        at,
        book,
        way,
        (!query.is_empty()).then_some(query),
    );
    let charted = beside(cx.width);
    let meter = div()
        .flex()
        .items_center()
        .gap(px(12.))
        .max_w(px(520.))
        .child(
            div()
                .flex_1()
                .h(px(6.))
                .rounded(px(3.))
                .bg(c(look.l0))
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(relative(percent as f32 / 100.0))
                        .rounded(px(3.))
                        .bg(c(tone)),
                ),
        )
        .child(
            div()
                .text_size(px(13.))
                .font_weight(SEMIBOLD)
                .text_color(c(look.soft))
                .child(standing),
        );
    let meter = super::paper::standing(cx, at, meter);
    let title_tag = language_of(&book.language, &book.title);
    let jumps = charted.is_none().then_some((s.graphs_tab, listed.len()));
    cx.drawn.borrow_mut().slim = Some(slim(cx, &book.title, &title_tag, jumps));
    let editing = matches!(cx.held.editing, Some(Editing::Meta));
    let cover = super::paper::jacket(cx, at).unwrap_or_else(|| {
        cover_box(look)
            .w(px(168.))
            .rounded(px(5.))
            .shadow(vec![
                drop(2., 4., 0., gpui::hsla(0., 0., 0., 0.14)),
                drop(12., 28., 0., gpui::hsla(0., 0., 0., 0.16)),
            ])
            .child(cx.cover(at, true))
            .into_any_element()
    });
    let stated = book_view::headline(book, cx.from, s);
    let told: Vec<(String, String)> = stated
        .iter()
        .filter(|(value, _)| value != book_view::DASH)
        .filter(|(_, name)| !(book.is_finished() && *name == s.left))
        .map(|(value, name)| (value.clone(), name.to_string()))
        .collect();
    let words = div()
        .flex_1()
        .min_w_0()
        .pb(px(4.))
        .when(!editing, |this| {
            this.child(
                style::serif(div(), or_page(&title_tag, &cx.tag))
                    .text_size(px(30.))
                    .line_height(relative(1.2))
                    .font_weight(SEMIBOLD)
                    .mb(px(4.))
                    .child(book.title.clone()),
            )
        })
        .child(super::metadata::head(cx, at))
        .child(meter)
        .child(super::day::figures(cx, &told).mt(px(18.)));
    let hero = cx.track(
        "hero",
        div()
            .flex()
            .gap(px(30.))
            .when(!editing, |this| this.items_end())
            .when(editing, |this| this.items_start())
            .mb(px(8.))
            .child(div().flex_none().self_start().child(cover))
            .child(words),
    );
    let panel = super::paper::panel(cx, at, charted.unwrap_or(cx.width));
    let after_panel = panel.is_some();
    let kindles_part = cx.track(
        "kindles",
        div().children(panel).children(kindles(
            cx,
            at,
            reading,
            way,
            query,
            charted.unwrap_or(cx.width),
            after_panel,
        )),
    );
    let journal_part = div().child(journal(cx, at, reading, way, query, &listed));
    let parts = match charted {
        Some(_) => div()
            .flex()
            .items_start()
            .gap(px(BESIDE_GAP))
            .child(kindles_part.flex_1().min_w_0())
            .child(journal_part.flex_none().w(px(JOURNAL_COLUMN))),
        None => div().child(kindles_part).child(
            journal_part
                .mt(px(48.))
                .border_t_1()
                .border_color(c(look.rule)),
        ),
    };
    div().child(hero).child(parts).into_any_element()
}

/// `cover_box`: a book's cover in a box 2 by 3, the picture or a made one filling it.
pub(super) fn cover_box(look: &Look) -> Div {
    div()
        .relative()
        .flex_none()
        .aspect_ratio(2. / 3.)
        .overflow_hidden()
        .bg(c(look.l0))
}

/// `slim`: the bar the window holds over a book page scrolled past its head: the title,
/// and where the parts stand one over the other, the jumps to each, the one in view lit.
fn slim(cx: &Ctx, title: &str, tag: &str, jumps: Option<(&str, usize)>) -> AnyElement {
    let look = &cx.look;
    let lit = cx.held.slim.unwrap_or("");
    let jump = |id: &'static str, said: String| {
        cx.ui
            .on(
                style::chip(look, lit == id)
                    .id(SharedString::from(format!("jump-{id}")))
                    .text_size(px(12.)),
                Act::Jump(id),
            )
            .child(said)
    };
    div()
        .flex()
        .items_center()
        .gap(px(14.))
        .px(px(40.))
        .py(px(10.))
        .bg(c(look.paper))
        .border_b_1()
        .border_color(c(look.rule))
        .shadow(vec![drop(2., 6., 0., style::shade())])
        .child(
            style::serif(div(), or_page(tag, &cx.tag))
                .flex_1()
                .min_w_0()
                .text_size(px(16.))
                .font_weight(SEMIBOLD)
                .truncate()
                .child(title.to_string()),
        )
        .when_some(jumps, |this, (graphs, count)| {
            this.child(
                style::chips()
                    .child(jump("kindles", graphs.to_string()))
                    .child(jump("journal", format!("{} {count}", cx.s.journal_tab))),
            )
        })
        .into_any_element()
}

/// `kindles`: the Kindle's part, its charts `width` wide: every reading as a chip where there are
/// several, The Days and Where You Sat in one frame on one day axis, The Clock, and the reading's
/// figures as a board; the first 26 px under the part's top unless `after_panel`, a paper book's
/// sittings standing over it.
fn kindles(
    cx: &Ctx,
    at: usize,
    reading: Option<usize>,
    way: Way,
    query: &str,
    width: f32,
    after_panel: bool,
) -> Vec<AnyElement> {
    let s = cx.s;
    let look = &cx.look;
    let book = &cx.stats.books[at];
    let tone = cx.tones[at];
    let mut out: Vec<Div> = Vec::new();
    let reads = cx.stats.book_readings(at);
    let picked = reads
        .len()
        .checked_sub(1)
        .map(|last| reading.unwrap_or(last).min(last));
    if reads.len() > 1 {
        out.push(readings(cx, at, &reads, picked.unwrap_or(0), way, query));
    }
    if let Some(on) = picked {
        let strip = BookStrip::of(cx.stats, at, reads[on], cx.week, s, width);
        let whole = book_graphs::whole(on, reads.len(), book.is_finished());
        let said = format!(
            "{} · {}",
            date::duration(cx.stats.book_seconds_over(at, strip.from..=strip.to), s),
            book_graphs::spanned(strip.from, strip.to, whole, s)
        );
        let days = chart::book_days(&strip, s, look, tone, &cx.tag);
        let sat = chart::book_sat(cx.stats, at, &strip, s, look, tone, &cx.tag);
        out.push(
            style::section()
                .child(style::section_head(look, s.the_days, Some(said)))
                .child(
                    style::card(look)
                        .child(days.draw("book-days", cx.ui))
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .mt(px(16.))
                                .mb(px(8.))
                                .pt(px(14.))
                                .border_t_1()
                                .border_color(c(look.rule))
                                .text_size(px(12.))
                                .font_weight(SEMIBOLD)
                                .child(s.where_you_sat),
                        )
                        .child(sat.draw("book-sat", cx.ui)),
                ),
        );
    }
    let (from, to) = picked.map_or((book.first_day, book.last_day), |on| reads[on]);
    let hours = cx.stats.book_hours(at, from..=to);
    let fold = cx.stats.fold(hours.to_vec(), hours.iter().sum());
    let names: Vec<String> = (0..24).map(|h| format!("{h:02}")).collect();
    let toned = Look {
        bar: tone,
        ..cx.look
    };
    // `fold.busiest` names an hour only where the reading holds time in one.
    if fold.busiest.is_some() {
        let said = chart::stated(&fold, &names, date::duration(fold.each, s), s);
        let plot = chart::fold(
            &fold,
            &names,
            book_graphs::HOURS_NAMED,
            s,
            &toned,
            width,
            &cx.tag,
        );
        out.push(
            style::section()
                .child(style::section_head(look, s.the_clock, Some(said)))
                .child(style::card(look).child(plot.draw("book-clock", cx.ui))),
        );
    }
    let rows = book_view::reading_rows(book, cx.from, s);
    let board = div()
        .grid()
        .grid_cols(cx.columns(width, 120.0, 10.0))
        .gap_x(px(10.))
        .gap_y(px(14.))
        .children(
            rows.iter()
                .filter(|(_, value)| value != book_view::DASH)
                .map(|(name, value)| {
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(16.))
                                .font_weight(SEMIBOLD)
                                .child(value.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(c(look.soft))
                                .child(name.to_string()),
                        )
                }),
        );
    out.push(
        style::section()
            .child(style::section_head(look, s.the_reading, None))
            .child(style::card(look).px(px(20.)).py(px(16.)).child(board)),
    );
    out.into_iter()
        .enumerate()
        .map(|(nth, section)| {
            match nth == 0 && !after_panel {
                true => section.mt(px(26.)),
                false => section,
            }
            .into_any_element()
        })
        .collect()
}

/// `readings`: every reading the book has been given, each its span and the time it took, the one
/// `picked` lit and each a link onto its own graphs.
fn readings(
    cx: &Ctx,
    at: usize,
    reads: &[(i64, i64)],
    picked: usize,
    way: Way,
    query: &str,
) -> Div {
    let s = cx.s;
    let book = &cx.stats.books[at];
    let mut chips = style::chips();
    for (on, (from, to)) in reads.iter().enumerate() {
        let whole = book_graphs::whole(on, reads.len(), book.is_finished());
        let to_route = Route::Book {
            key: key_of(book),
            reading: Some(on),
            way,
            query: query.to_string(),
        };
        let said = format!(
            "{} · {}",
            date::duration(cx.stats.book_seconds_over(at, *from..=*to), s),
            book_graphs::spanned(*from, *to, whole, s)
        );
        chips = chips.child(cx.chip(("reading", on), to_route, &said, on == picked));
    }
    style::section()
        .child(style::section_head(
            &cx.look,
            s.read_through_band,
            Some(reads.len().to_string()),
        ))
        .child(chips)
}

/// `heading`: a section's heading: its `name`, `count` beside it, and `acts` at the line's other
/// end.
pub(super) fn heading(cx: &Ctx, name: &str, count: usize, acts: Vec<AnyElement>) -> Div {
    let look = &cx.look;
    div()
        .flex()
        .justify_between()
        .mb(px(10.))
        .text_size(px(12.))
        .font_weight(SEMIBOLD)
        .text_color(c(look.soft))
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(8.))
                .child(style::upper(name))
                .child(
                    div()
                        .font_weight(FontWeight::NORMAL)
                        .text_color(c(look.faint))
                        .child(count.to_string()),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .font_weight(FontWeight::NORMAL)
                .text_color(c(look.faint))
                .children(acts),
        )
}

/// `said_chip`: a chip in a heading, in ink.
pub(super) fn said_chip(look: &Look) -> Div {
    style::chip(look, false)
        .px(px(8.))
        .py(px(1.))
        .text_color(c(look.ink))
        .font_weight(FontWeight::NORMAL)
}

/// `journal`: the book's highlights and notes as its Journal tab lists them through
/// `journal_view::listing`, newest first or turned over and narrowed by `query`, under a heading
/// carrying the search and, on a paper book, Add highlight; and the field a note is written in.
fn journal(
    cx: &Ctx,
    at: usize,
    reading: Option<usize>,
    way: Way,
    query: &str,
    listed: &[journal_view::Row],
) -> AnyElement {
    let s = cx.s;
    let w = cx.w;
    let look = &cx.look;
    let book = &cx.stats.books[at];
    let serial = cx.serial(at).to_string();
    let flipped = Route::Book {
        key: key_of(book),
        reading,
        way: way.flipped(),
        query: query.to_string(),
    };
    let mut acts: Vec<AnyElement> = Vec::new();
    let paper = cx.paper_of(at).map(|(_, paper)| paper.added.clone());
    if let Some(added) = &paper {
        acts.push(
            cx.ui
                .on(
                    said_chip(look).id("add-highlight"),
                    Act::AddPassage {
                        kindle: serial.clone(),
                        added: added.clone(),
                    },
                )
                .child(w.add_highlight)
                .into_any_element(),
        );
    }
    let held = cx.stats.highlights_held(at) > 0;
    if held {
        acts.push(
            cx.search(query, s.search_hint_journal, true)
                .into_any_element(),
        );
        acts.push(
            cx.ui
                .on(said_chip(look).id("way"), Act::Go(flipped))
                .child(way.caret())
                .into_any_element(),
        );
    }
    let (key, extent) = own(book);
    let mut list = div().flex().flex_col().gap(px(14.));
    let drafting = matches!(&cx.held.editing, Some(Editing::Draft { kindle, added })
        if *kindle == serial && Some(added) == paper.as_ref());
    if drafting {
        let lang = language_of(&book.language, "");
        list = list.child(
            row_box(cx, ElementId::Name("draft".into()))
                .child(passage_editor(cx, "", "", true, &lang)),
        );
    }
    if listed.is_empty() && held {
        list = list.child(style::lede(look).child(s.no_highlights_here));
    }
    for row in listed {
        let notes: Vec<&Highlight> = row.notes.iter().chain(&row.written).collect();
        list = list.child(highlight(cx, at, &row.highlight, &notes, query));
    }
    cx.track(
        "journal",
        style::section()
            .mt(px(26.))
            .child(heading(cx, s.journal_tab, listed.len(), acts))
            .child(composer(cx, &serial, &key, extent))
            .child(list),
    )
    .into_any_element()
}

/// `composer`: the field a note on the book alone is written in, its buttons standing
/// while it holds the keys.
fn composer(cx: &Ctx, kindle: &str, key: &str, extent: i64) -> Div {
    let look = &cx.look;
    let w = cx.w;
    let focused = cx.focused(&Key::Composer);
    let field = cx.field(Key::Composer, String::new, |field| {
        field.set_multi(true);
        field.set_placeholder(w.write_note);
        field.set_colors(c(look.faint), style::selection());
    });
    let area = div()
        .w_full()
        .min_h(px(42.))
        .px(px(15.))
        .pt(px(11.))
        .pb(px(11.));
    let acts = div()
        .flex()
        .justify_end()
        .gap(px(6.))
        .px(px(11.))
        .pb(px(11.))
        .child(
            cx.ui
                .kept(
                    cx.ui
                        .on(style::act(look).id("cancel-note"), Act::CancelNote),
                )
                .child(cx.s.cancel),
        )
        .child(
            cx.ui
                .kept(cx.ui.on(
                    style::button(look).id("write-note"),
                    Act::WriteNote {
                        kindle: kindle.to_string(),
                        key: key.to_string(),
                        extent,
                    },
                ))
                .child(w.save),
        );
    div()
        .mb(px(12.))
        .rounded(px(10.))
        .bg(c(look.card))
        .border_1()
        .border_color(c(if focused { look.accent } else { look.rule }))
        .when(focused, |this| {
            this.shadow(vec![drop(0., 0., 3., c(look.accent_soft))])
        })
        .child(cx.input(area, &field))
        .when(focused, |this| this.child(acts))
}

/// `own`: the book's key and extent as its own Kindle states them.
fn own(book: &readinglog_native::stats::BookStat) -> (String, i64) {
    (
        crate::kindles::key_origin(&book.cde_key).1.to_string(),
        crate::kindles::origin(book.extent).1,
    )
}

/// `row_id`: what names the row of `id` in the record of `kindle` among the page's elements.
fn row_id(kindle: &str, id: &HighlightId) -> ElementId {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    kindle.hash(&mut hasher);
    id.hash(&mut hasher);
    ElementId::Integer(hasher.finish())
}

/// `row_box`: a row's card, its hidden buttons shown under the pointer.
fn row_box(cx: &Ctx, id: ElementId) -> Stateful<Div> {
    let look = &cx.look;
    div()
        .id(id)
        .group(ROW)
        .bg(c(look.card))
        .rounded(px(10.))
        .px(px(20.))
        .py(px(16.))
        .shadow(vec![
            drop(1., 2., 0., style::shade()),
            drop(0., 0., 1., c(look.edge)),
        ])
}

/// `edit_button`: a soft button standing only under the pointer.
fn edit_button(cx: &Ctx, id: impl Into<ElementId>, label: &str, act: Act) -> Stateful<Div> {
    let look = &cx.look;
    cx.ui
        .on(
            div()
                .id(id)
                .text_size(px(12.))
                .text_color(c(look.soft))
                .hover(|this| this.text_color(c(look.ink)))
                .invisible()
                .group_hover(ROW, |this| this.visible()),
            act,
        )
        .child(label.to_string())
}

/// `washed`: the runs of `needle` `journal_view::runs_in` finds in `text`.
fn washed(text: &str, needle: &str) -> Vec<std::ops::Range<usize>> {
    match needle.is_empty() {
        true => Vec::new(),
        false => journal_view::runs_in(text, needle)
            .into_iter()
            .map(|(opens, closes)| opens..closes)
            .collect(),
    }
}

/// `trailed`: `text` as a passage or a note sets it, line breaks kept, `needle` washed, `edit`
/// after its last word.
fn trailed(cx: &Ctx, text: &str, needle: &str, edit: Option<Stateful<Div>>) -> Trailed {
    let text = pre_line(text);
    let marks = washed(&text, needle);
    let label = cx.w.edit;
    Trailed::new(text)
        .marks(marks, c(cx.look.accent_soft))
        .trail(edit.map(|element| Trail {
            element: element.into_any_element(),
            label: label.into(),
            size: px(12.),
            gap: px(10.),
        }))
}

/// `blockquote`: a passage behind a rule in `colour`, in the serif of its language, `edit` ending
/// its words.
fn blockquote(
    cx: &Ctx,
    language: &str,
    text: &str,
    needle: &str,
    colour: [u8; 3],
    edit: Option<Stateful<Div>>,
) -> Div {
    style::serif(div(), or_page(&language_of(language, text), &cx.tag))
        .pl(px(16.))
        .py(px(2.))
        .border_l(px(3.))
        .border_color(c(colour))
        .text_size(px(16.))
        .line_height(relative(1.55))
        .child(trailed(cx, text, needle, edit))
}

/// `note_words`: `p.note`, a Kindle's note in its own words, `edit` ending them.
fn note_words(cx: &Ctx, text: &str, needle: &str, edit: Option<Stateful<Div>>) -> Div {
    style::tagged(div(), &language_of("", text)).child(trailed(cx, text, needle, edit))
}

/// `stamp`: the day under a note and its Edit.
fn stamp(cx: &Ctx, day: String, edit: Stateful<Div>) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(10.))
        .mt(px(2.))
        .text_size(px(12.))
        .text_color(c(cx.look.faint))
        .child(day)
        .child(edit)
}

/// `place`: `top` under what is over it: a row's label at the left and, at the right, `edit`
/// and the day.
fn place(cx: &Ctx, label: String, edit: Stateful<Div>, day: String, top: f32) -> Div {
    div()
        .flex()
        .justify_between()
        .gap(px(12.))
        .mt(px(top))
        .text_size(px(12.))
        .text_color(c(cx.look.faint))
        .child(div().child(label))
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(10.))
                .child(edit)
                .child(day),
        )
}

/// `highlight`: one row of the book at `at`, as the Kindle's highlights row sets it: the passage
/// behind a rule in `paint::highlight_colour`; the Kindle's note under it, then the notes written
/// here with their days; a note alone, unruled. The part the window holds open stands in its
/// editor in its place.
pub(super) fn highlight(
    cx: &Ctx,
    at: usize,
    highlight: &Highlight,
    notes: &[&Highlight],
    needle: &str,
) -> AnyElement {
    if highlight.kind == Kind::Note {
        return alone(cx, at, highlight, needle);
    }
    let book = &cx.stats.books[at];
    let w = cx.w;
    let serial = cx.serial(at).to_string();
    let id = HighlightId::of(highlight);
    let (kindles, mine) = ordered(cx, at, notes);
    let edited = |h: &Highlight| cx.corrected.contains(&(serial.clone(), HighlightId::of(h)));
    // `typed`: a passage typed from a paper book, on its own page or on the Kindle book's it is
    // joined to, its row stating its moment and page.
    let typed = book.is_paper()
        || cx.paper_of(at).is_some_and(|(rows, paper)| {
            rows.paper_passage(&id)
                .is_some_and(|(_, from)| from.added == paper.added)
        });
    let editing = cx.held.editing.as_ref();
    let open_passage = matches!(editing, Some(Editing::Words { kindle, id: open, note: false, .. })
        if *kindle == serial && *open == id);
    let open_paper = typed
        && matches!(editing, Some(Editing::Passage { kindle, made, .. })
            if *kindle == serial && *made == highlight.at);
    let adding = matches!(editing, Some(Editing::Adding { kindle, id: open })
        if *kindle == serial && *open == id);
    let lang = language_of(&book.language, &highlight.body);
    let mut row = row_box(cx, row_id(&serial, &id));
    if open_passage {
        row = row.child(words_editor(
            cx,
            &highlight.body,
            edited(highlight),
            true,
            &lang,
        ));
    } else if open_paper {
        row = row.child(passage_editor(
            cx,
            &highlight.body,
            &highlight.page,
            false,
            &lang,
        ));
    } else {
        let act = match typed {
            true => Act::EditPassage {
                kindle: serial.clone(),
                made: highlight.at.clone(),
                words: highlight.body.clone(),
                page: highlight.page.clone(),
            },
            false => Act::Edit {
                kindle: serial.clone(),
                id: id.clone(),
                note: false,
                edited: edited(highlight),
                words: highlight.body.clone(),
            },
        };
        row = row.child(
            blockquote(
                cx,
                &book.language,
                &highlight.body,
                needle,
                paint::highlight_colour(&highlight.colour, true),
                Some(edit_button(cx, "edit", w.edit, act)),
            )
            .mt(px(5.)),
        );
    }
    for (nth, note) in kindles.iter().enumerate() {
        let note_id = HighlightId::of(note);
        let open = matches!(editing, Some(Editing::Words { kindle, id, note: true, .. })
            if *kindle == serial && *id == note_id);
        let act = Act::Edit {
            kindle: serial.clone(),
            id: note_id,
            note: true,
            edited: edited(note),
            words: note.body.clone(),
        };
        let edit = edit_button(cx, ("edit-knote", nth), w.edit, act);
        let on = match mine.is_empty() {
            true => String::new(),
            false => made(cx, note),
        };
        let knote = div().mt(px(APART));
        row = row.child(match (open, on.is_empty()) {
            (true, _) => knote.child(words_editor(
                cx,
                &note.body,
                edited(note),
                false,
                &language_of("", &note.body),
            )),
            (false, true) => knote.child(note_words(cx, &note.body, needle, Some(edit))),
            (false, false) => knote
                .child(note_words(cx, &note.body, needle, None))
                .child(stamp(cx, on, edit)),
        });
    }
    for (nth, note) in mine.iter().enumerate() {
        let written = cx.laid(at, note).map_or("", |l| l.written.as_str());
        let open = matches!(editing, Some(Editing::Written { kindle, written: open })
            if *kindle == serial && open == written);
        let dnote = div().mt(px(APART));
        row = row.child(match open {
            true => dnote.child(note_editor(
                cx,
                &note.body,
                false,
                &language_of("", &note.body),
            )),
            false => {
                let act = Act::EditWritten {
                    kindle: serial.clone(),
                    written: written.to_string(),
                };
                let edit = edit_button(cx, ("edit-dnote", nth), w.edit, act);
                dnote
                    .child(written_note(cx, note, needle))
                    .child(stamp(cx, made(cx, note), edit))
            }
        });
    }
    if adding {
        row = row.child(div().mt(px(APART)).child(note_editor(cx, "", true, "")));
    }
    if !open_paper {
        let label = journal_view::label(highlight, crate::kindles::origin(book.extent).1, cx.s);
        let act = Act::AddNote {
            kindle: serial.clone(),
            id: id.clone(),
        };
        let edit = edit_button(cx, "add-note", w.add_note, act);
        row = row.child(place(cx, label, edit, made(cx, highlight), APART));
    }
    row.into_any_element()
}

/// `notes`, a row's in the book at `at`: the Kindle's in the order given, then
/// those written here in the order they were written.
pub(super) fn ordered<'a>(
    cx: &Ctx,
    at: usize,
    notes: &[&'a Highlight],
) -> (Vec<&'a Highlight>, Vec<&'a Highlight>) {
    let (kindles, mut mine): (Vec<&Highlight>, Vec<&Highlight>) =
        notes.iter().partition(|n| cx.laid(at, n).is_none());
    mine.sort_by(|a, b| a.at.cmp(&b.at));
    (kindles, mine)
}

/// `alone`: a note standing as a row of its own, set as a note with no rule: under the passage it
/// was written on where that passage is gone, its place the Kindle's label where it has one, and
/// none for a note on the book alone.
fn alone(cx: &Ctx, at: usize, note: &Highlight, needle: &str) -> AnyElement {
    let book = &cx.stats.books[at];
    let w = cx.w;
    let serial = cx.serial(at).to_string();
    let laid = cx.laid(at, note);
    let id = HighlightId::of(note);
    let label = match (laid, note.location >= 0) {
        (Some(_), false) => String::new(),
        _ => journal_view::label(note, crate::kindles::origin(book.extent).1, cx.s),
    };
    let edited = cx.corrected.contains(&(serial.clone(), id.clone()));
    let editing = cx.held.editing.as_ref();
    let open = match laid {
        Some(laid) => matches!(editing, Some(Editing::Written { kindle, written })
            if *kindle == serial && *written == laid.written),
        None => matches!(editing, Some(Editing::Words { kindle, id: open, note: true, .. })
            if *kindle == serial && *open == id),
    };
    let mut row = row_box(cx, row_id(&serial, &id));
    let gone = laid.and_then(|l| l.gone.as_deref());
    if let Some(words) = gone {
        row = row.child(
            blockquote(
                cx,
                &book.language,
                words,
                needle,
                paint::highlight_colour("", true),
                None,
            )
            .mt(px(5.)),
        );
    }
    let lang = language_of("", &note.body);
    if open {
        row = row.child(match laid {
            Some(_) => note_editor(cx, &note.body, false, &lang),
            None => words_editor(cx, &note.body, edited, false, &lang),
        });
        return row.into_any_element();
    }
    let top = if gone.is_some() { APART } else { 0.0 };
    let (words, act) = match laid {
        Some(laid) => (
            written_note(cx, note, needle).mt(px(top)),
            Act::EditWritten {
                kindle: serial.clone(),
                written: laid.written.clone(),
            },
        ),
        None => (
            note_words(cx, &note.body, needle, None).mt(px(top)),
            Act::Edit {
                kindle: serial.clone(),
                id,
                note: true,
                edited,
                words: note.body.clone(),
            },
        ),
    };
    let edit = edit_button(cx, "edit", w.edit, act);
    let under = if gone.is_some() { APART } else { 10.0 };
    row.child(words)
        .child(place(cx, label, edit, made(cx, note), under))
        .into_any_element()
}

/// `written_note`: a note written here, its Markdown drawn and each run of `needle` washed in its
/// words.
fn written_note(cx: &Ctx, note: &Highlight, needle: &str) -> Div {
    let lang = language_of("", &note.body);
    style::tagged(div(), &lang).child(markdown::note(
        &note.body,
        needle,
        &cx.look,
        or_page(&lang, &cx.tag),
    ))
}

/// `made`: the day `highlight` was made, as the Kindle's `year_day` states it.
fn made(cx: &Ctx, highlight: &Highlight) -> String {
    highlight
        .day()
        .map(|day| date::year_day(day, cx.s))
        .unwrap_or_default()
}

/// `area`: the open words' field holding `words` as it opens, set as the
/// passage is where `passage`, ringed in the accent while it holds the keys; as tall as its lines.
fn area(cx: &Ctx, words: &str, passage: bool, lang: &str, placeholder: &str) -> Div {
    let look = &cx.look;
    let focused = cx.focused(&Key::Editor);
    let field = cx.field(
        Key::Editor,
        || words.to_string(),
        |field| {
            field.set_multi(true);
            field.set_placeholder(placeholder.to_string());
            field.set_colors(c(look.faint), style::selection());
        },
    );
    let el = div()
        .w_full()
        .min_h(px(44.))
        .mb(px(10.))
        .pt(px(11.))
        .pb(px(13.))
        .px(px(15.))
        .rounded(px(10.))
        .bg(c(look.card))
        .border_1()
        .border_color(c(if focused { look.accent } else { look.rule }))
        .text_color(c(look.ink))
        .when(focused, |this| {
            this.shadow(vec![drop(0., 0., 3., c(look.accent_soft))])
        });
    let el = match passage {
        true => style::serif(el, or_page(lang, &cx.tag))
            .text_size(px(16.))
            .line_height(relative(1.55)),
        false => style::tagged(el, lang),
    };
    cx.input(el, &field)
}

/// `acts`: an editor's buttons at its right.
fn acts() -> Div {
    div().flex().justify_end().items_center().gap(px(6.))
}

/// `words_editor`: a passage's or a Kindle's note's words in a field, Revert standing
/// where a correction set them.
fn words_editor(cx: &Ctx, words: &str, edited: bool, passage: bool, lang: &str) -> Div {
    let look = &cx.look;
    let w = cx.w;
    let revert = edited.then(|| {
        cx.ui
            .tipped(
                cx.ui.on(style::act(look).id("revert"), Act::Revert),
                w.revert_tip,
            )
            .mr_auto()
            .child(w.revert)
    });
    div().child(area(cx, words, passage, lang, "")).child(
        acts()
            .children(revert)
            .child(
                cx.ui
                    .on(style::act(look).id("cancel"), Act::Cancel)
                    .child(cx.s.cancel),
            )
            .child(
                cx.ui
                    .on(style::button(look).id("save"), Act::Save)
                    .child(w.save),
            ),
    )
}

/// `note_editor`: `#note-editor`, a note written here in a field over Delete, Cancel and Save;
/// `adding`, a new note with no Delete.
fn note_editor(cx: &Ctx, words: &str, adding: bool, lang: &str) -> Div {
    let look = &cx.look;
    let w = cx.w;
    let delete = (!adding).then(|| {
        cx.ui
            .on(style::act(look).id("delete-note"), Act::DeleteNote)
            .mr_auto()
            .child(w.delete)
    });
    div().child(area(cx, words, false, lang, "")).child(
        acts()
            .children(delete)
            .child(
                cx.ui
                    .on(style::act(look).id("cancel-note"), Act::CancelNote)
                    .child(cx.s.cancel),
            )
            .child(
                cx.ui
                    .on(style::button(look).id("save-note"), Act::SaveNote)
                    .child(w.save),
            ),
    )
}

/// `passage_editor`: `#passage-editor`, a paper book's passage: its words over its page and
/// Delete…, Cancel and Save; `adding`, a new passage with no Delete….
fn passage_editor(cx: &Ctx, words: &str, page: &str, adding: bool, lang: &str) -> Div {
    let look = &cx.look;
    let w = cx.w;
    let focused = cx.focused(&Key::Page);
    let field = cx.field(
        Key::Page,
        || page.to_string(),
        |field| field.set_colors(c(look.faint), style::selection()),
    );
    let page_box = div()
        .w(px(76.))
        .px(px(10.))
        .py(px(4.))
        .rounded(px(8.))
        .border_1()
        .border_color(c(if focused { look.accent } else { look.rule }))
        .bg(c(look.card))
        .text_color(c(look.ink))
        .text_size(px(13.))
        .when(focused, |this| {
            this.shadow(vec![drop(0., 0., 3., c(look.accent_soft))])
        });
    let onpage = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .mr_auto()
        .text_size(px(12.))
        .text_color(c(look.faint))
        .child(cx.s.at_page)
        .child(cx.input(page_box, &field));
    let delete = (!adding).then(|| {
        cx.ui
            .on(style::act(look).id("delete-passage"), Act::DeletePassage)
            .mr(px(6.))
            .child(w.delete)
    });
    div()
        .child(area(cx, words, true, lang, w.type_passage))
        .child(
            acts()
                .child(onpage)
                .children(delete)
                .child(
                    cx.ui
                        .on(style::act(look).id("cancel"), Act::Cancel)
                        .child(cx.s.cancel),
                )
                .child(
                    cx.ui
                        .on(style::button(look).id("save-passage"), Act::SavePassage)
                        .child(w.save),
                ),
        )
}
