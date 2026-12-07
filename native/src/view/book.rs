//! [`draw`]: one book, its cover, how far through it, how long it has taken, and what is left.

use crate::date;
use crate::font::Script;
use crate::lang::{Lang, Strings};
use crate::settings::StatsFrom;
use crate::stats::{BookStat, Stats};
use crate::ui::chrome;
use crate::ui::cover;
use crate::ui::paint::{self, DARK, INK, LIGHT, Rect};
use crate::ui::text::TextRenderer;
use crate::ui::theme::Theme;

use super::{
    Ask, BookTab, Ctx, Hit, Search, State, Way, band, book_graphs, books, journal, search,
};

/// `TITLE_LINES`: lines a title takes before the rest of it is ellipsized.
const TITLE_LINES: usize = 2;

/// `TAG_JOIN`: what stands between two tags of one type.
const TAG_JOIN: &str = " · ";

/// `unit`: the [`Strings`] pair a book's count and rate are stated in: by the character for Han and
/// kana, by the word for every other script.
pub fn unit(book: &BookStat, s: &Strings) -> (&'static str, &'static str) {
    match Script::resolve(Script::of_language(&book.language), &book.title) {
        Script::Japanese | Script::SimplifiedChinese | Script::TraditionalChinese => {
            (s.characters, s.cpm)
        }
        Script::Korean | Script::Unknown => (s.words, s.wpm),
    }
}

/// `DASH`: what a row states in place of a figure it has none of.
pub const DASH: &str = "—";

/// `cover_height`: the cover's height: four rows.
fn cover_height(theme: &Theme) -> i32 {
    theme.row_h * 4
}

/// `control_labels`: the labels of the two controls that hand the book over, both under
/// [`BookStat::can_open`], the first shorter where the second joins it.
fn control_labels(book: &BookStat, s: &Strings) -> [Option<&'static str>; 2] {
    let open = book.can_open();
    let again = open && book.can_restart();
    [
        open.then_some(match again {
            true => s.continue_short,
            false => s.continue_reading,
        }),
        again.then_some(s.restart),
    ]
}

/// `controls_split`: where the controls land across `width`, from the left edge.
fn controls_split(
    text: &mut TextRenderer,
    theme: &Theme,
    script: Script,
    width: i32,
    said: [Option<&str>; 2],
) -> Vec<Rect> {
    text.set_px(theme.body_px);
    let pad = chrome::chip_pad(theme) * 4;
    let read: Vec<i32> = said
        .iter()
        .flatten()
        .map(|l| (text.measure_width_in(script, l) as i32 + pad).min(width))
        .collect();
    split_from(theme, width, &read)
}

/// `split_from`: [`controls_split`]'s arithmetic over measured widths, each box from the left
/// edge in the order given, on a new row where the last cannot hold it.
fn split_from(theme: &Theme, width: i32, read: &[i32]) -> Vec<Rect> {
    let h = chrome::chip_height(theme);
    let step = h + theme.gap;
    let (mut row, mut x) = (0, 0);
    let mut boxes = Vec::with_capacity(read.len());
    for w in read {
        let w = (*w).min(width);
        if x > 0 && x + w > width {
            row += 1;
            x = 0;
        }
        boxes.push(Rect::new(x, row * step, w, h));
        x += w + theme.gap;
    }
    boxes
}

/// `controls_bottom`: the foot of the lowest control [`split_from`] placed, and 0 where it placed
/// none.
fn controls_bottom(read: &[Rect]) -> i32 {
    read.iter().map(Rect::bottom).max().unwrap_or(0)
}

/// `resets`: whether the reset control stands under `book`'s bar: only where `book.paper_seconds`
/// is 0.
fn resets(book: &BookStat) -> bool {
    book.paper_seconds == 0
}

/// `open_height`: the band the controls take, the gap above them included, at least one
/// [`chrome::chip_height`] tall where [`resets`] holds; 0 on a paper book or where no control
/// stands.
fn open_height(
    text: &mut TextRenderer,
    theme: &Theme,
    script: Script,
    book: &BookStat,
    s: &Strings,
) -> i32 {
    if book.is_paper() {
        return 0;
    }
    let width = chrome::content_box(theme).w;
    let read = controls_split(text, theme, script, width, control_labels(book, s));
    let foot = match resets(book) {
        true => controls_bottom(&read).max(chrome::chip_height(theme)),
        false => controls_bottom(&read),
    };
    match foot {
        0 => 0,
        foot => theme.gap * 2 + foot,
    }
}

/// `reset_box`: where the reset control sits: against the right edge of the last row the reading
/// controls took.
fn reset_box(
    text: &mut TextRenderer,
    theme: &Theme,
    script: Script,
    band: Rect,
    s: &Strings,
) -> Rect {
    text.set_px(theme.body_px);
    let w =
        (text.measure_width_in(script, s.clear) as i32 + chrome::chip_pad(theme) * 4).min(band.w);
    let h = chrome::chip_height(theme);
    let step = h + theme.gap;
    let rows = (band.h + theme.gap) / step.max(1);
    let y = band.y + (rows - 1).max(0) * step;
    Rect::new(band.right() - w, y, w, h)
}

/// `open_box`: where the controls sit inside the band [`open_height`] took: their own height at the
/// foot, the air above them.
fn open_box(theme: &Theme, band: Rect) -> Rect {
    band.split_bottom((band.h - theme.gap * 2).max(1)).0
}

/// `cover_and_words`: the box the cover is drawn in and the column of words beside it: `cover_box`
/// `placed`'s width at `top`'s left edge and height, the words' box from two gaps past it to
/// `top`'s right edge, over `top`'s own depth.
fn cover_and_words(theme: &Theme, top: Rect, placed: Rect) -> (Rect, Rect) {
    let cover_box = Rect::new(top.x, top.y, placed.w, top.h);
    let x = cover_box.right() + theme.gap * 2;
    (
        cover_box,
        Rect::new(x, top.y, (top.right() - x).max(1), top.h),
    )
}

/// `heading_height`: the height the heading draws into: the cover, the progress under it, and the
/// controls under that.
fn heading_height(
    text: &mut TextRenderer,
    theme: &Theme,
    script: Script,
    book: &BookStat,
    s: &Strings,
) -> i32 {
    cover_height(theme)
        + theme.gap * 2
        + band::height(text, theme)
        + open_height(text, theme, script, book, s)
}

/// `picker_height`: the height of the strip the book's pages are picked off, its air included.
pub fn picker_height(theme: &Theme) -> i32 {
    chrome::chip_height(theme) + theme.gap * 2
}

/// `pages_box`: the box the book's pages take: the head row less the search's own square and the
/// air after it.
fn pages_box(theme: &Theme, head: Rect) -> Rect {
    let opens = books::search_box(theme, head).right() + chrome::chip_gap(theme);
    Rect::new(opens, head.y, (head.right() - opens).max(1), head.h)
}

/// `search_button`: the search at the head of the row, in the square and the outline the Books list
/// gives it. `search_button` answers [`pages_box`].
fn search_button(cx: &mut Ctx, area: Rect) -> Rect {
    let theme: &Theme = cx.theme;
    let box_ = books::search_box(theme, area);
    paint::stroke(cx.fb, box_, INK, theme.rule());
    books::magnifier(cx, box_);
    cx.hit(Hit::Search, box_);
    pages_box(theme, area)
}

/// `tab_label`: what one tab reads; an `order` puts the caret on `BookTab::Journal`.
fn tab_label(tab: BookTab, lang: Lang, highlights: usize, order: Option<Way>) -> String {
    let name = tab.label(lang);
    match (tab, order) {
        (BookTab::Journal, Some(order)) => format!("{name} ({highlights}) {}", order.caret()),
        (BookTab::Journal, None) => format!("{name} ({highlights})"),
        _ => name.to_string(),
    }
}

/// `picker`: the book's three pages as a segmented control, each its own hit box and an equal cell,
/// in the shape `rhythm::picker` gives the spans, every label at the one size that fits its cell.
fn picker(cx: &mut Ctx, area: Rect, on: BookTab, highlights: usize, order: Way) {
    let theme: &Theme = cx.theme;
    let cells = area.columns(BookTab::ALL.len() as i32, 0);
    let script = cx.ui_script();
    // `labels` measures the caret on every tab; only the tab showing draws it.
    let labels: Vec<String> = BookTab::ALL
        .iter()
        .map(|tab| tab_label(*tab, cx.lang, highlights, (*tab == on).then_some(order)))
        .collect();
    let measured: Vec<String> = BookTab::ALL
        .iter()
        .map(|tab| tab_label(*tab, cx.lang, highlights, Some(order)))
        .collect();
    let room = (cells[0].w - chrome::chip_pad(theme)).max(1);
    let said: Vec<&str> = measured.iter().map(String::as_str).collect();
    let floor = theme.body_px * chrome::SHRINK_FLOOR;
    let px = chrome::shrink_to_fit(theme.body_px, floor, &said, &|_| room, |px, line| {
        cx.text.set_px(px);
        cx.text.measure_width_in(script, line) as i32
    });
    cx.text.set_px(px);
    let baseline = area.center_y() + cx.text.cap_height() as i32 / 2;
    for ((tab, label), cell) in BookTab::ALL.iter().zip(&labels).zip(cells) {
        let lit = *tab == on;
        match lit {
            true => paint::fill(cx.fb, cell, INK),
            false => paint::stroke(cx.fb, cell, LIGHT, 1),
        }
        // `wrap_and_clamp_in` cuts a label wider than its cell at the floor size.
        let label = cx.text.wrap_and_clamp_in(script, label, room as u32, 1);
        let label = label.first().map(String::as_str).unwrap_or_default();
        let w = cx.text.measure_width_in(script, label) as i32;
        cx.text.draw_in(
            script,
            cx.fb,
            cell.x + (cell.w - w) / 2,
            baseline,
            label,
            lit,
        );
        cx.hit(Hit::BookTab(*tab), cell);
    }
}

pub fn draw(cx: &mut Ctx, area: Rect, index: usize, state: &State) {
    let Some(book) = cx.stats.books.get(index) else {
        return;
    };
    let theme: &Theme = cx.theme;
    let book = book.clone();

    let s = cx.s();
    // `air` stands between the bands.
    let air = theme.gap * 2;
    let ui = cx.ui_script();
    let tab = state.book_tab;
    let (bar, area) = area.split_top(picker_height(theme));
    let head = Rect::new(bar.x, bar.y, bar.w, chrome::chip_height(theme));
    // `book_search`'s field takes the whole head row, over the pages' tabs.
    if let Some(open) = state.book_search.as_ref() {
        field(cx, head, open);
        journal::draw(
            cx,
            area,
            index,
            open.from,
            None,
            state.journal_way,
            Some(open),
        );
        return;
    }
    let cells = search_button(cx, head);
    picker(
        cx,
        cells,
        tab,
        cx.stats.highlights_held(index),
        state.journal_way,
    );
    // `BookTab::Journal` and `BookTab::Graphs` take the whole box under the head
    // row, `BookTab::Statistics` the cover, figures, bar and controls.
    match tab {
        BookTab::Journal => {
            return journal::draw(
                cx,
                area,
                index,
                state.journal_from,
                state.journal_entry,
                state.journal_way,
                None,
            );
        }
        BookTab::Graphs => {
            return book_graphs::draw(cx, area, index, state.reading);
        }
        BookTab::Statistics => {}
    }
    let publisher = cx
        .stats
        .sets
        .get(index)
        .is_some_and(|set| set.publisher.is_some());
    let named = publisher || !book.author.is_empty();
    let extra = grown(cx.text, theme, named, kinds(cx.stats, index).len());
    let (head, rest) = area.split_top(heading_height(cx.text, theme, ui, &book, s) + extra + air);
    heading(
        cx,
        Rect::new(head.x, head.y, head.w, head.h - air),
        &book,
        index,
    );

    let inner = chrome::section(cx.fb, cx.text, theme, rest, s.the_reading);

    // [`figures`] states the other three.
    let lines = reading_rows(&book, cx.stats_from, s);
    // `deep`: `theme.row_h` a row, or what the section leaves.
    let deep = (theme.row_h * lines.len() as i32).min(inner.h);
    let rows = Rect::new(inner.x, inner.y, inner.w, deep).rows(lines.len() as i32, 0);
    for ((key, value), row) in lines.iter().zip(&rows) {
        chrome::row(cx.fb, cx.text, theme, *row, key, value);
    }
}

/// `field`: the query over one book's passages, across the whole head row, the magnifier in the
/// square `search_button` drew it in.
fn field(cx: &mut Ctx, head: Rect, open: &Search) {
    let hint = cx.s().search_hint_journal;
    search::field(cx, head, &open.query, &open.preedit, hint);
}

/// `kinds`: the book at `index`'s tags by type, in the order its tags hold them, each tag by
/// its place in `Set::tags`.
fn kinds(stats: &Stats, index: usize) -> Vec<(&str, Vec<(usize, &str)>)> {
    let mut out: Vec<(&str, Vec<(usize, &str)>)> = Vec::new();
    let Some(set) = stats.sets.get(index) else {
        return out;
    };
    for (at, tag) in set.tags.iter().enumerate() {
        match out.iter_mut().find(|(t, _)| *t == tag.r#type) {
            Some((_, held)) => held.push((at, tag.tag.as_str())),
            None => out.push((tag.r#type.as_str(), vec![(at, tag.tag.as_str())])),
        }
    }
    out
}

/// `kinds_in` sets `kinds`, the book at `index`'s types, a line each from `baseline` down
/// `words`: the type's name in [`DARK`] capitals, its tags after it.
fn kinds_in(
    cx: &mut Ctx,
    words: Rect,
    baseline: i32,
    index: usize,
    kinds: &[(&str, Vec<(usize, &str)>)],
) {
    let theme: &Theme = cx.theme;
    let ui = cx.ui_script();
    cx.text.set_px(theme.small_px);
    let line = cx.text.line_height() as i32;
    let named: Vec<(String, Script)> = kinds
        .iter()
        .map(|(r#type, _)| (r#type.to_uppercase(), Script::resolve(ui, r#type)))
        .collect();
    let type_w = named
        .iter()
        .map(|(said, _)| cx.text.measure_width_in(ui, said) as i32)
        .max()
        .unwrap_or(0)
        + theme.gap * 2;
    let tags = Rect::new(words.x + type_w, words.y, (words.w - type_w).max(1), line);
    for (at, ((_, held), (said, script))) in kinds.iter().zip(&named).enumerate() {
        let y = baseline + at as i32 * line;
        cx.text.set_px(theme.small_px);
        cx.text.draw_inked(*script, cx.fb, words.x, y, said, DARK);
        tag_line(cx, tags, y, index, held);
    }
}

/// `tag_line` sets `held`, one type's tags, across `tags` on `baseline`, each after [`TAG_JOIN`],
/// `…` closing the line where the rest do not fit; each tag's [`Hit::Tagged`] runs to the next.
fn tag_line(cx: &mut Ctx, tags: Rect, baseline: i32, index: usize, held: &[(usize, &str)]) {
    let theme: &Theme = cx.theme;
    let ui = cx.ui_script();
    cx.text.set_px(theme.small_px);
    let cap = cx.text.cap_height() as i32;
    let join = cx.text.measure_width_in(ui, TAG_JOIN) as i32;
    let top = baseline - cap - (tags.h - cap) / 2;
    let mut x = 0;
    let mut taps: Vec<(usize, i32)> = Vec::new();
    for (at, tag) in held {
        let script = Script::resolve(ui, tag);
        let lead = match x {
            0 => 0,
            _ => join,
        };
        let cut = cx
            .text
            .wrap_and_clamp_in(script, tag, (tags.w - x - lead).max(1) as u32, 1);
        let said = cut.first().map(String::as_str).unwrap_or_default();
        let w = cx.text.measure_width_in(script, said) as i32;
        if x > 0 && (said != *tag || x + lead + w > tags.w) {
            let rest = format!("{TAG_JOIN}…");
            if x + cx.text.measure_width_in(ui, &rest) as i32 <= tags.w {
                cx.text
                    .draw_in(ui, cx.fb, tags.x + x, baseline, &rest, false);
            }
            break;
        }
        if lead > 0 {
            cx.text
                .draw_in(ui, cx.fb, tags.x + x, baseline, TAG_JOIN, false);
        }
        let tag_x = tags.x + x + lead;
        cx.text.draw_in(script, cx.fb, tag_x, baseline, said, false);
        taps.push((*at, tags.x + x));
        x += lead + w;
    }
    let ends = taps
        .iter()
        .skip(1)
        .map(|(_, from)| *from)
        .chain([tags.right()]);
    for ((at, from), to) in taps.iter().zip(ends.collect::<Vec<i32>>()) {
        cx.hit(
            Hit::Tagged(index, *at),
            Rect::new(*from, top, to - from, tags.h),
        );
    }
}

/// `heading`: the cover, beside it the title, the author line, the types and the three figures,
/// the progress bar under both and the controls under that, [`Hit::Finished`] on the bar's band.
fn heading(cx: &mut Ctx, area: Rect, book: &BookStat, index: usize) {
    let theme: &Theme = cx.theme;
    let script = Script::of_language(&book.language);

    let band = open_height(cx.text, theme, cx.ui_script(), book, cx.s());
    let (open, area) = area.split_bottom(band);
    if band > 0 {
        controls(cx, open_box(theme, open), book, index);
    }

    let (foot, top) = area.split_bottom(band::height(cx.text, theme));
    // `top` stops `theme.gap * 2` above `foot`.
    let top = Rect::new(top.x, top.y, top.w, (top.h - theme.gap * 2).max(1));
    let cover_top = Rect::new(top.x, top.y, top.w, top.h.min(cover_height(theme)));
    let slot = cover_top.split_left(cover::width_for(cover_top.h)).0;
    let (cover_box, words) = cover_and_words(theme, top, cx.covers.box_in(slot, &book.thumbnail));
    let cover_box = Rect::new(cover_box.x, cover_box.y, cover_box.w, cover_top.h);
    // `cover::note` fills a box no cover draws into.
    if !cx.covers.draw(cx.fb, cover_box, &book.thumbnail) {
        cover::note(cx, cover_box);
    }

    let publisher = cx
        .stats
        .sets
        .get(index)
        .and_then(|set| set.publisher.as_deref());
    let (named, named_in) = match publisher {
        Some(publisher) => {
            let named = match book.author.is_empty() {
                true => publisher.to_string(),
                false => format!("{} · {publisher}", book.author),
            };
            let named_in = Script::resolve(script, &named);
            (named, named_in)
        }
        None => (book.author.clone(), script),
    };
    let kinds = kinds(cx.stats, index);
    let deep = title_lines(cx.text, theme, words.h, !named.is_empty(), kinds.len());
    cx.text.set_px(theme.head_px);
    let lines = cx
        .text
        .wrap_and_clamp_in(script, &book.title, words.w as u32, deep);
    let mut y = words.y + cx.text.cap_height() as i32;
    for line in &lines {
        cx.text.draw_in(script, cx.fb, words.x, y, line, false);
        y += cx.text.line_height() as i32;
    }
    if !named.is_empty() {
        cx.text.set_px(theme.small_px);
        let author = cx
            .text
            .wrap_and_clamp_in(named_in, &named, words.w as u32, 1);
        y += theme.gap;
        cx.text.draw_in(
            named_in,
            cx.fb,
            words.x,
            y,
            author.first().map(String::as_str).unwrap_or_default(),
            false,
        );
    }
    if !kinds.is_empty() {
        cx.text.set_px(theme.small_px);
        let line = cx.text.line_height() as i32;
        let first = match named.is_empty() {
            true => y + theme.gap,
            false => y + theme.gap / 2 + line,
        };
        kinds_in(cx, words, first, index, &kinds);
    }

    figures(cx, words, book);

    band::draw(cx, foot, band::Band::of(book, book.is_finished()));
    if book.can_mark() {
        cx.hit(Hit::Finished(index, !book.finished), foot);
    }
}

/// `controls`: the controls under the progress bar: the reading pair from the left at the places
/// [`controls_split`] put them, and the reset control against the right edge where [`resets`]
/// stands it.
fn controls(cx: &mut Ctx, band: Rect, book: &BookStat, index: usize) {
    let theme: &Theme = cx.theme;
    let script = cx.ui_script();
    let said = control_labels(book, cx.s());
    let read = controls_split(cx.text, theme, script, band.w, said);
    let mut placed = read.iter();
    for (said, hit) in said.iter().zip([Hit::Open(index), Hit::Restart(index)]) {
        let (Some(said), Some(box_)) = (said, placed.next()) else {
            continue;
        };
        let box_ = onto(band, *box_);
        chrome::outlined(cx, box_, said);
        cx.hit(hit, box_);
    }

    if !resets(book) {
        return;
    }
    let clear = cx.s().clear;
    let box_ = reset_box(cx.text, theme, script, band, cx.s());
    chrome::outlined(cx, box_, clear);
    cx.hit(Hit::Clear(index), box_);
}

/// `onto`: a box [`split_from`] placed, moved onto `band`.
fn onto(band: Rect, box_: Rect) -> Rect {
    Rect::new(band.x + box_.x, band.y + box_.y, box_.w, box_.h)
}

/// `question`: what `ask` puts up: the headline, what it states, and the label on the answer.
/// [`Ask::Clear`] states figures and has two answers; [`asking`] draws that one itself.
fn question(ask: Ask, s: &Strings) -> (&'static str, &'static str, &'static str) {
    match ask {
        Ask::Restart => (s.restart_ask, s.restart_note, s.restart),
        Ask::Mark(true) => (s.mark_ask, s.mark_note, s.mark_finished),
        Ask::Mark(false) => (s.unmark_ask, s.unmark_note, s.mark_unfinished),
        Ask::Clear => (s.clear_ask, s.clear_note, s.clear_keep),
    }
}

/// `clearing_note`: what [`Ask::Clear`] states: the reading that goes, and the streak where
/// clearing this book moves it.
pub fn clearing_note(stats: &crate::stats::Stats, index: usize, s: &Strings) -> String {
    let Some(book) = stats.books.get(index) else {
        return s.clear_note.to_string();
    };
    let what = format!(
        "{} · {}",
        crate::lang::counted(s.n_sittings, book.sittings),
        date::duration(book.seconds, s)
    );
    let mut out = s.clear_note.replace("{what}", &what);
    let without = stats.streak_without(index);
    if without < stats.longest_streak {
        out.push(' ');
        out.push_str(
            &s.streak_note
                .replace("{a}", &stats.longest_streak.to_string())
                .replace("{b}", &without.to_string()),
        );
    }
    out
}

/// `asking`: a question drawn over the book's own screen, through [`crate::ui::dialog`].
pub fn asking(cx: &mut Ctx, area: Rect, ask: Ask, index: usize) {
    let s = cx.s();
    if ask == Ask::Clear {
        let note = clearing_note(cx.stats, index, s);
        crate::ui::dialog::draw(
            cx,
            area,
            &crate::ui::dialog::Question {
                heading: s.clear_ask,
                note: &note,
                answers: &[
                    (s.cancel, Hit::Dismiss),
                    (s.clear_keep, Hit::ClearBook(index)),
                    (s.clear_forget, Hit::ForgetBook(index)),
                ],
            },
        );
        return;
    }
    let (heading, note, answer) = question(ask, s);
    crate::ui::dialog::draw(
        cx,
        area,
        &crate::ui::dialog::Question {
            heading,
            note,
            answers: &[(s.cancel, Hit::Dismiss), (answer, Hit::Answer)],
        },
    );
}

/// `title_lines`: lines the title takes in a column `high` tall: [`TITLE_LINES`], fewer where
/// `author`, a line for each of `kinds` ([`words_block`]) and [`figures`] leave room for fewer,
/// and never none.
fn title_lines(
    text: &mut TextRenderer,
    theme: &Theme,
    high: i32,
    author: bool,
    kinds: usize,
) -> usize {
    if kinds > 0 {
        let two = words_block(text, theme, author, kinds, TITLE_LINES);
        return match two <= high {
            true => TITLE_LINES,
            false => 1,
        };
    }
    let stood = chrome::figure_height(text, theme);
    text.set_px(theme.small_px);
    let named = match author {
        true => theme.gap + text.line_height() as i32,
        false => 0,
    };
    text.set_px(theme.head_px);
    let each = (text.line_height() as i32).max(1);
    let room = (high - stood - named) / each;
    room.clamp(1, TITLE_LINES as i32) as usize
}

/// `words_block`: the height the words column takes with `title` lines of title, the author line
/// where `author`, a line for each of `kinds` set as `heading` sets them, a gap, and [`figures`].
fn words_block(
    text: &mut TextRenderer,
    theme: &Theme,
    author: bool,
    kinds: usize,
    title: usize,
) -> i32 {
    let stood = chrome::figure_height(text, theme);
    text.set_px(theme.head_px);
    let titled = text.cap_height() as i32 + text.line_height() as i32 * title as i32;
    text.set_px(theme.small_px);
    let line = text.line_height() as i32;
    let named = match author {
        true => theme.gap + theme.gap / 2 + line,
        false => theme.gap,
    };
    titled + named + line * kinds as i32 - text.cap_height() as i32 + theme.gap + stood
}

/// `grown`: what the heading takes over [`cover_height`] for `kinds` lines of types under a
/// one-line title and the author line where `author`; 0 where they fit beside the cover.
fn grown(text: &mut TextRenderer, theme: &Theme, author: bool, kinds: usize) -> i32 {
    match kinds {
        0 => 0,
        _ => (words_block(text, theme, author, kinds, 1) - cover_height(theme)).max(0),
    }
}

/// `reading_rows`: the rows the reading section states, each its name and its figure, the file's
/// own last. A book [`BookStat::in_pages`] states its speed in pages a minute and no words; a paper
/// book no file either.
pub fn reading_rows(book: &BookStat, from: StatsFrom, s: &Strings) -> Vec<(&'static str, String)> {
    let mut lines: Vec<(&str, String)> = vec![
        (s.sittings, book.sittings.to_string()),
        (s.days, days_note(book, s)),
        (s.average_a_day, date::duration(book.per_day(from), s)),
        (
            s.average_a_sitting,
            date::duration(book.per_sitting(from), s),
        ),
    ];
    match book.in_pages() {
        true => lines.push((s.reading_speed, ppm_note(book, from, s))),
        false => {
            let (count, rate) = unit(book, s);
            lines.push((count, date::words(book.words_read(from))));
            lines.push((
                s.reading_speed,
                book.wpm(from)
                    .map_or(DASH.into(), |w| format!("{w} {rate}")),
            ));
        }
    }
    lines.extend([
        (s.started, day_note(book.first_day, book, s)),
        (s.last_read, day_note(book.last_day, book, s)),
        (s.finished_on, finished_note(book, s)),
    ]);
    // `restarted_on` stands where a restart emptied `finished_on`.
    if !book.restarted_on.is_empty() {
        let said = crate::lang::counted(s.n_times, book.times_finished());
        lines.push((s.read_through_row, said));
    }
    // `s.on_the_kindle`, the file's row, last whatever stands above it.
    if !book.is_paper() {
        lines.push((s.on_the_kindle, where_note(book, s)));
    }
    lines
}

/// `headline`: the book's three headline figures, each with its name.
pub fn headline(book: &BookStat, from: StatsFrom, s: &Strings) -> [(String, &'static str); 3] {
    [
        (date::duration(book.read_seconds(from), s), s.read),
        (book.page_turns.to_string(), s.pages_turned),
        (
            book.time_left(from)
                .map_or(DASH.into(), |t| date::duration(t, s)),
            s.left,
        ),
    ]
}

/// `figures`: the book's three headline figures, along the foot of the words column.
fn figures(cx: &mut Ctx, words: Rect, book: &BookStat) {
    let theme: &Theme = cx.theme;
    let stated = headline(book, cx.stats_from, cx.s());
    let height = chrome::figure_height(cx.text, theme);
    let row = Rect::new(words.x, words.bottom() - height, words.w, height);
    chrome::figures(cx.fb, cx.text, theme, row, &stated);
}

/// `ppm_note`: `BookStat::ppm` to one place, paper running half a page to two a minute and a book
/// of pictures a few; [`DASH`] where no page was turned.
pub fn ppm_note(book: &BookStat, from: StatsFrom, s: &Strings) -> String {
    book.ppm(from)
        .map_or(DASH.into(), |p| format!("{p:.1} {}", s.ppm))
}

/// `where_note`: `BookStat::on_kindle` as `s.yes` or `s.no`.
pub fn where_note(book: &BookStat, s: &Strings) -> String {
    match book.on_kindle {
        true => s.yes.into(),
        false => s.no.into(),
    }
}

/// `finished_note`: the day a book read through was last put down, [`DASH`] for one short of the
/// end or with no reading.
pub fn finished_note(book: &BookStat, s: &Strings) -> String {
    match book.is_finished() {
        true => day_note(book.last_day, book, s),
        false => DASH.into(),
    }
}

/// `day_note`: `day` as a date, [`DASH`] for a book carrying no reading.
pub fn day_note(day: i64, book: &BookStat, s: &Strings) -> String {
    match book.sittings {
        0 => DASH.into(),
        _ => date::year_day(day, s),
    }
}

/// `days_note`: the days read of the days between the first and the last.
pub fn days_note(book: &BookStat, s: &Strings) -> String {
    match book.sittings {
        0 => DASH.into(),
        _ => format!("{} {} {}", book.days, s.of, book.span_days()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Lang;
    use crate::ui::theme::tests::PANELS;

    fn en() -> &'static Strings {
        Lang::English.strings()
    }

    /// `stub_width`: a label's width as a share of the size it is set at, standing in for a font:
    /// every character 0.62 em.
    fn stub_width(px: f32, said: &str) -> i32 {
        (said.chars().count() as f32 * px * 0.62).round() as i32
    }

    #[test]
    fn only_the_tab_showing_carries_the_caret() {
        let lang = Lang::English;
        let on = tab_label(BookTab::Journal, lang, 8, Some(Way::Down));
        let off = tab_label(BookTab::Journal, lang, 8, None);
        assert!(on.ends_with(Way::Down.caret()), "{on}");
        assert_eq!(off, "Journal (8)");
        assert!(on.contains("(8)") && off.contains("(8)"));
        for tab in [BookTab::Statistics, BookTab::Graphs] {
            let said = tab_label(tab, lang, 8, Some(Way::Down));
            assert_eq!(said, tab.label(lang), "{said}");
        }
    }

    /// `tab_label` never reaches the floor `chrome` shrinks to, in any language,
    /// on any panel, at any text size; `wrap_and_clamp_in` cuts one that does.
    #[test]
    fn the_three_tabs_fit_their_cells_in_every_language() {
        for (w, h) in PANELS {
            for size in crate::settings::TextSize::ALL {
                let theme = Theme::sized(w, h, size);
                let cells = pages_box(&theme, chrome::content_box(&theme))
                    .columns(BookTab::ALL.len() as i32, 0);
                let room = (cells[0].w - chrome::chip_pad(&theme)).max(1);
                for lang in Lang::ALL {
                    // `said`: the longest count the strip ever carries, and the caret that stands
                    // beside it whichever way it points.
                    let said: Vec<String> = BookTab::ALL
                        .iter()
                        .map(|tab| tab_label(*tab, lang, 999, Some(Way::Down)))
                        .collect();
                    let lines: Vec<&str> = said.iter().map(String::as_str).collect();
                    let floor = theme.body_px * chrome::SHRINK_FLOOR;
                    let px =
                        chrome::shrink_to_fit(theme.body_px, floor, &lines, &|_| room, |px, l| {
                            stub_width(px, l)
                        });
                    assert!(
                        px > floor,
                        "{w}x{h} {size:?} {lang:?}: {px} px at the floor"
                    );
                    for label in &lines {
                        let wide = stub_width(px, label);
                        assert!(
                            wide <= room,
                            "{w}x{h} {size:?} {lang:?}: `{label}` {wide} in {room}"
                        );
                    }
                }
            }
        }
    }

    fn book(seconds: i64, paged: i64, awake: i64) -> BookStat {
        BookStat {
            extent: 1,
            cde_key: "KEY1".into(),
            cde_type: "EBOK".into(),
            finished: false,
            restarted_on: Vec::new(),
            through_on_paper: false,
            title: "A Book".into(),
            author: String::new(),
            thumbnail: String::new(),
            percent: -1.0,
            on_kindle: false,
            location: String::new(),
            language: String::new(),
            seconds,
            counted_seconds: 0,
            paged_seconds: paged,
            awake_seconds: awake,
            timer_counted: false,
            paper_seconds: 0,
            sittings: 1,
            page_turns: 0,
            words: 0,
            days: 1,
            first_day: 0,
            last_day: 0,
            last_secs: 0,
            covered: 0.0,
            covered_seconds: 0,
            timer_seconds: 0,
            timer_words: 0,
            timer_covered: 0.0,
            stated_time_left: None,
            stated_wpm: None,
            highlights: Vec::new(),
        }
    }

    /// `set_in`: [`book`] under a language tag and a title.
    fn set_in(language: &str, title: &str) -> BookStat {
        BookStat {
            language: language.into(),
            title: title.into(),
            ..book(600, 0, 0)
        }
    }

    #[test]
    fn a_book_in_han_or_kana_is_counted_by_the_character() {
        let ja = Lang::Japanese.strings();
        assert_eq!(unit(&set_in("ja", "点と線"), ja), ("文字数", "文字/分"));
        assert_eq!(
            unit(&set_in("zh-hant", "請把門鎖好"), ja),
            ("文字数", "文字/分")
        );
        // `Kokoro`: a romanised title under the tag its library row states.
        assert_eq!(unit(&set_in("ja", "Kokoro"), ja), ("文字数", "文字/分"));
        // `""`, no tag: `unit` reads the title.
        assert_eq!(unit(&set_in("", "毛澤東選集"), ja), ("文字数", "文字/分"));
        assert_eq!(unit(&set_in("", "Neuromancer"), ja), ("語数", "語/分"));
        assert_eq!(unit(&set_in("en", "Post Office"), en()), ("Words", "wpm"));
        // `unit` counts Hangul by the word.
        assert_eq!(unit(&set_in("ko", "채식주의자"), en()), ("Words", "wpm"));
    }

    /// `held`: [`book`] with the library naming a file for it.
    fn held(location: &str) -> BookStat {
        BookStat {
            on_kindle: true,
            location: location.into(),
            ..book(600, 0, 0)
        }
    }

    #[test]
    fn only_a_book_the_reader_can_be_handed_takes_the_reading_controls() {
        // `on_kindle`: three `location` values: a path, a book carrying none, and an empty one.
        let on_kindle = held("/mnt/us/documents/a.kfx");
        assert_eq!(
            control_labels(&on_kindle, en()),
            [Some("Continue reading"), None],
            "a book with no progress has none to give up"
        );
        assert_eq!(control_labels(&book(600, 0, 0), en()), [None, None]);
        assert_eq!(control_labels(&held(""), en()), [None, None]);

        // `part`, with progress to give up, takes the restarting control beside
        // the other, the first shortened.
        let part = BookStat {
            percent: 46.0,
            ..on_kindle
        };
        assert_eq!(
            control_labels(&part, en()),
            [Some("Continue"), Some("Restart")]
        );
        // `gone`, the same book with no `location`, offers neither control.
        let gone = BookStat {
            percent: 46.0,
            ..book(600, 0, 0)
        };
        assert_eq!(control_labels(&gone, en()), [None, None]);
    }

    #[test]
    fn the_marking_question_names_the_state_an_answer_would_leave() {
        assert_eq!(question(Ask::Mark(true), en()).2, "Mark Finished");
        assert_eq!(question(Ask::Mark(false), en()).2, "Mark Unfinished");
        assert_eq!(question(Ask::Restart, en()).2, "Restart");
        // `question` states each ask's own outcome.
        for ask in [Ask::Mark(true), Ask::Mark(false), Ask::Restart] {
            let (heading, note, _) = question(ask, en());
            assert!(heading.ends_with('?'), "{ask:?} puts no question");
            assert!(note.len() > heading.len(), "{ask:?} states nothing");
        }
    }

    #[test]
    fn a_book_read_to_the_end_leaves_the_mark_to_the_record() {
        // `percent` states this one read through, and `can_mark` is false.
        let done = BookStat {
            percent: 100.0,
            finished: true,
            ..held("/mnt/us/documents/a.kfx")
        };
        assert!(done.is_finished());
        assert!(
            !done.can_mark(),
            "the bar takes no tap on a book read through"
        );
        assert_eq!(
            control_labels(&done, en()),
            [Some("Continue"), Some("Restart")],
            "and reading it again is the way out of the mark"
        );
        // `back`: short of [`FINISHED_PERCENT`], `can_mark` holds.
        let back = BookStat {
            percent: 96.0,
            ..done
        };
        assert!(back.can_mark());
    }

    #[test]
    fn the_head_row_carries_the_search_where_the_shelf_does() {
        for (w, h) in PANELS {
            let theme = Theme::for_screen(w, h);
            let area = chrome::content_box(&theme);
            // `shelf` and `head` split off the same content box.
            let shelf = area
                .split_top(chrome::chip_height(&theme) + theme.gap * 2)
                .0;
            let head = area.split_top(picker_height(&theme)).0;
            assert_eq!(head, shelf, "{w}x{h}");
            let square = books::search_box(&theme, head);
            assert_eq!(square.x, area.x, "{w}x{h}");
            assert_eq!(square.w, chrome::chip_height(&theme), "{w}x{h}");
            // `pages` opens after the square and ends where `head` ends.
            let pages = pages_box(&theme, head);
            assert!(pages.x > square.right(), "{w}x{h}");
            assert_eq!(pages.right(), head.right(), "{w}x{h}");
        }
    }

    #[test]
    fn every_control_stands_inside_the_width_it_was_given() {
        for (w, h) in PANELS {
            let theme = Theme::for_screen(w, h);
            let width = chrome::content_box(&theme).w;
            // `read`: two that fit one row, and two that cannot.
            for read in [vec![300, 260], vec![width * 3 / 5, width * 3 / 5]] {
                let boxes = split_from(&theme, width, &read);
                assert_eq!(boxes.len(), read.len());
                assert_eq!(boxes[0].x, 0, "{w}x{h}: the first control floats");
                for box_ in &boxes {
                    assert!(
                        box_.right() <= width,
                        "{w}x{h}: a control runs past the edge"
                    );
                }
                assert!(
                    boxes[0].y != boxes[1].y || boxes[0].right() <= boxes[1].x,
                    "{w}x{h}: the two reading controls overlap"
                );
            }
            // `controls_bottom` is 0 with no control: the band takes no height.
            assert_eq!(controls_bottom(&split_from(&theme, width, &[])), 0);
        }
    }

    #[test]
    fn the_controls_stand_inside_the_band_the_heading_took_for_them() {
        for (w, h) in PANELS {
            let theme = Theme::for_screen(w, h);
            let one = chrome::chip_height(&theme);
            for rows in [1, 2] {
                let tall = theme.gap * 2 + one * rows + theme.gap * (rows - 1);
                let band = Rect::new(0, 400, chrome::content_box(&theme).w, tall);
                let box_ = open_box(&theme, band);
                assert_eq!(box_.bottom(), band.bottom(), "{w}x{h}: the controls float");
                assert_eq!(
                    box_.y - band.y,
                    theme.gap * 2,
                    "{w}x{h}: the controls sit against the progress bar"
                );
            }
        }
    }

    #[test]
    fn the_cover_is_the_size_of_a_cover_and_still_leaves_the_words_room() {
        for (w, h) in PANELS {
            let theme = Theme::for_screen(w, h);
            let cover_w = cover::width_for(cover_height(&theme));
            // `cover_w` reaches 250 design pixels, the words over half the box
            // beside it.
            assert!(
                cover_w >= theme.px(250),
                "{w}x{h}: a {cover_w} px cover is a stamp"
            );
            let box_ = chrome::content_box(&theme);
            assert!(
                box_.w - cover_w - theme.gap * 2 > box_.w / 2,
                "{w}x{h}: the cover took the measure the title needs"
            );
        }
    }

    #[test]
    fn a_cover_narrower_than_its_slot_stands_on_the_left_edge() {
        for (w, h) in PANELS {
            let theme = Theme::for_screen(w, h);
            let box_ = chrome::content_box(&theme);
            let top = Rect::new(box_.x, box_.y, box_.w, cover_height(&theme));
            let slot = top.split_left(cover::width_for(top.h)).0;
            // `placed`, a cover a third narrower than its slot and short of its
            // height, as `Covers::box_in` centres one it does not sample up.
            let narrow = slot.w * 2 / 3;
            let placed = Rect::new(
                slot.x + (slot.w - narrow) / 2,
                slot.y + 20,
                narrow,
                slot.h - 40,
            );
            let (cover_box, words) = cover_and_words(&theme, top, placed);

            assert_eq!(cover_box.x, top.x, "{w}x{h}: the cover sits off the edge");
            assert_eq!(
                cover_box.w, placed.w,
                "{w}x{h}: the box is wider than the cover"
            );
            assert_eq!(words.x, cover_box.right() + theme.gap * 2);
            assert_eq!(words.right(), top.right(), "{w}x{h}: the words fall short");
            // `words` keeps the block's own depth, whatever the cover's.
            assert_eq!((words.y, words.h), (top.y, top.h), "{w}x{h}");
            // `words` takes every pixel the cover is narrower than its slot.
            assert_eq!(words.w, top.w - narrow - theme.gap * 2);
        }
    }

    #[test]
    fn a_cover_that_will_not_draw_keeps_the_whole_slot() {
        let theme = Theme::for_screen(PANELS[0].0, PANELS[0].1);
        let box_ = chrome::content_box(&theme);
        let top = Rect::new(box_.x, box_.y, box_.w, cover_height(&theme));
        // `slot`: what `Covers::box_in` answers for a path naming no cover.
        let slot = top.split_left(cover::width_for(top.h)).0;
        let (cover_box, words) = cover_and_words(&theme, top, slot);
        assert_eq!(
            (cover_box.x, cover_box.w, cover_box.h),
            (slot.x, slot.w, slot.h)
        );
        assert_eq!(words.x, slot.right() + theme.gap * 2);
    }

    #[test]
    fn the_last_two_rows_answer_the_mark_and_the_library() {
        let day = crate::date::days_from_civil(2026, 9, 3);
        let read = BookStat {
            last_day: day,
            ..book(600, 0, 0)
        };
        assert_eq!(finished_note(&read, en()), "—");
        assert_eq!(where_note(&read, en()), "no");
        // `finished_note` dates the row by the day the book was last put down.
        let done = BookStat {
            finished: true,
            on_kindle: true,
            ..read
        };
        assert_eq!(finished_note(&done, en()), "Sep 3, 2026");
        assert_eq!(where_note(&done, en()), "yes");
    }

    /// `paper`: [`book`] read on paper, 90 pages over an hour and a half.
    fn paper() -> BookStat {
        BookStat {
            cde_key: "paper-20261101T100000".into(),
            cde_type: String::new(),
            page_turns: 90,
            ..book(5_400, 5_400, 0)
        }
    }

    #[test]
    fn a_paper_book_states_pages_a_minute_and_neither_words_nor_a_file() {
        let names = |book: &BookStat| -> Vec<&str> {
            reading_rows(book, StatsFrom::App, en())
                .iter()
                .map(|(name, _)| *name)
                .collect()
        };
        let kindle = book(600, 0, 0);
        let s = en();
        assert!(names(&kindle).contains(&s.words));
        assert_eq!(names(&kindle).last(), Some(&s.on_the_kindle));
        let rows = reading_rows(&paper(), StatsFrom::App, s);
        assert!(!names(&paper()).contains(&s.words));
        assert!(!names(&paper()).contains(&s.on_the_kindle));
        assert_eq!(names(&paper()).len(), names(&kindle).len() - 2);
        let speed = rows.iter().find(|(name, _)| *name == s.reading_speed);
        assert_eq!(speed.map(|(_, said)| said.as_str()), Some("1.0 ppm"));
        let unread = BookStat {
            page_turns: 0,
            ..paper()
        };
        assert_eq!(ppm_note(&unread, StatsFrom::App, s), DASH);
        for lang in Lang::ALL {
            assert!(!lang.strings().ppm.is_empty(), "{lang:?}");
        }
    }

    /// `fixed`: [`book`] of a fixed-layout book on the Kindle, 147 pages turned over 1694 s and no
    /// word stated.
    fn fixed() -> BookStat {
        BookStat {
            page_turns: 147,
            on_kindle: true,
            ..book(1_694, 1_694, 0)
        }
    }

    #[test]
    fn a_fixed_layout_book_states_pages_a_minute_and_no_words_but_its_file() {
        let s = en();
        let rows = reading_rows(&fixed(), StatsFrom::App, s);
        let names: Vec<&str> = rows.iter().map(|(name, _)| *name).collect();
        assert!(!names.contains(&s.words) && !names.contains(&s.characters));
        assert_eq!(names.last(), Some(&s.on_the_kindle));
        let speed = rows.iter().find(|(name, _)| *name == s.reading_speed);
        assert_eq!(speed.map(|(_, said)| said.as_str()), Some("5.2 ppm"));
        assert_eq!(reading_rows(&fixed(), StatsFrom::Kindle, s), rows);
    }

    #[test]
    fn a_paper_books_page_draws_no_controls() {
        let Ok(mut text) = TextRenderer::load(24.0) else {
            return;
        };
        for (w, h) in PANELS {
            let theme = Theme::for_screen(w, h);
            let script = Script::Unknown;
            assert_eq!(open_height(&mut text, &theme, script, &paper(), en()), 0);
            assert!(open_height(&mut text, &theme, script, &book(600, 0, 0), en()) > 0);
            // `held`: 300 seconds on paper, no reset control; `on_kindle` and a `location` open it.
            let mut held = book(600, 0, 0);
            held.paper_seconds = 300;
            assert_eq!(open_height(&mut text, &theme, script, &held, en()), 0);
            held.on_kindle = true;
            held.location = "/documents/A Book.azw3".into();
            assert!(open_height(&mut text, &theme, script, &held, en()) > 0);
        }
        assert!(!paper().can_mark() && !paper().can_open());
    }

    #[test]
    fn a_books_types_all_stand_in_the_heading_with_the_figures_under_them() {
        let Ok(mut text) = TextRenderer::load(24.0) else {
            return;
        };
        for (w, h) in PANELS {
            for size in crate::settings::TextSize::ALL {
                let theme = Theme::sized(w, h, size);
                for (author, kinds) in [true, false]
                    .into_iter()
                    .flat_map(|a| (1..=6).map(move |k| (a, k)))
                {
                    let high = cover_height(&theme) + grown(&mut text, &theme, author, kinds);
                    let deep = title_lines(&mut text, &theme, high, author, kinds);
                    let block = words_block(&mut text, &theme, author, kinds, deep);
                    assert!(
                        block <= high,
                        "{w}x{h} {size:?}: {kinds} types take {block} of {high} px"
                    );
                }
            }
        }
    }
}
