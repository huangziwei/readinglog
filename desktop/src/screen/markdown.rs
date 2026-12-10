//! `markdown`: a note written here, drawn from its Markdown: CommonMark with
//! tables, footnotes, strikethrough and task lists, any HTML it holds set as its own text; a
//! heading in the serif at its own size, paragraphs and lists apart, a quotation ruled as a
//! passage is with the place under it, and each run a search finds washed.

use std::ops::Range;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, FontStyle, FontWeight, HighlightStyle, IntoElement, ParentElement,
    SharedString, StrikethroughStyle, Styled, StyledText, div, px, relative,
};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use readinglog_native::ui::paint;
use readinglog_native::view::journal as journal_view;

use super::look::Look;
use super::style::{self, SEMIBOLD, c};

/// `Mark`: how a run of a block's words is set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Mark {
    strong: bool,
    emphasis: bool,
    strike: bool,
    code: bool,
    link: bool,
}

/// `Line`: a block's words, each run of one [`Mark`].
#[derive(Debug, Default)]
struct Line {
    text: String,
    runs: Vec<(Range<usize>, Mark)>,
}

impl Line {
    fn push(&mut self, text: &str, mark: Mark) {
        let start = self.text.len();
        self.text.push_str(text);
        match self.runs.last_mut() {
            Some((range, was)) if *was == mark && range.end == start => range.end = self.text.len(),
            _ => self.runs.push((start..self.text.len(), mark)),
        }
    }

    /// `split` cuts the line at the byte `at`, the byte itself dropped, the rest returned.
    fn split(&mut self, at: usize) -> Line {
        let mut rest = Line::default();
        for (range, mark) in &self.runs {
            if range.end > at + 1 {
                let from = range.start.max(at + 1);
                rest.push(&self.text[from..range.end], *mark);
            }
        }
        self.runs.retain_mut(|(range, _)| {
            range.end = range.end.min(at);
            range.start < range.end
        });
        self.text.truncate(at);
        rest
    }
}

/// `Block`: one block of a note.
enum Block {
    Paragraph(Line),
    Heading(HeadingLevel, Line),
    /// `List`: its items, numbered from the first where it is ordered.
    List(Option<u64>, Vec<Vec<Block>>),
    Quote(Vec<Block>),
    Code(String),
    Rule,
    /// `Table`: its rows of cells, the head's first.
    Table(Vec<Vec<Line>>),
    /// `Footnote`: a footnote's number and what it says.
    Footnote(usize, Vec<Block>),
}

/// `Open`: a block whose end the parser has not reached.
enum Open {
    Root(Vec<Block>),
    Quote(Vec<Block>),
    Code(String),
    List(Option<u64>, Vec<Vec<Block>>),
    Item(Vec<Block>),
    Footnote(usize, Vec<Block>),
    Table(Vec<Vec<Line>>),
    Row(Vec<Line>),
}

/// `Reader`: the blocks read so far, the words of the block being read and how they are set.
struct Reader {
    stack: Vec<Open>,
    line: Line,
    mark: Mark,
    /// `numbers`: each footnote's label, in the order its number goes.
    numbers: Vec<String>,
}

impl Reader {
    /// `number`: the number of the footnote `label`, given the next where it has none.
    fn number(&mut self, label: &str) -> usize {
        match self.numbers.iter().position(|held| held == label) {
            Some(at) => at + 1,
            None => {
                self.numbers.push(label.to_string());
                self.numbers.len()
            }
        }
    }

    /// `put` puts `block` in the block open over it.
    fn put(&mut self, block: Block) {
        if let Some(
            Open::Root(blocks)
            | Open::Quote(blocks)
            | Open::Item(blocks)
            | Open::Footnote(_, blocks),
        ) = self.stack.last_mut()
        {
            blocks.push(block);
        }
    }

    /// `flush` puts the words read outside any paragraph, a tight list item's, as a paragraph.
    fn flush(&mut self) {
        if !self.line.text.is_empty() {
            let line = std::mem::take(&mut self.line);
            self.put(Block::Paragraph(line));
        }
    }
}

/// `blocks`: `markdown` read into its blocks.
fn blocks(markdown: &str) -> Vec<Block> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS;
    let mut at = Reader {
        stack: vec![Open::Root(Vec::new())],
        line: Line::default(),
        mark: Mark::default(),
        numbers: Vec::new(),
    };
    for event in Parser::new_ext(markdown, options) {
        match event {
            Event::Start(tag) => match tag {
                Tag::BlockQuote(_) => {
                    at.flush();
                    at.stack.push(Open::Quote(Vec::new()));
                }
                Tag::CodeBlock(_) => {
                    at.flush();
                    at.stack.push(Open::Code(String::new()));
                }
                Tag::List(first) => {
                    at.flush();
                    at.stack.push(Open::List(first, Vec::new()));
                }
                Tag::Item => {
                    at.flush();
                    at.stack.push(Open::Item(Vec::new()));
                }
                Tag::FootnoteDefinition(label) => {
                    at.flush();
                    let number = at.number(&label);
                    at.stack.push(Open::Footnote(number, Vec::new()));
                }
                Tag::Table(_) => {
                    at.flush();
                    at.stack.push(Open::Table(Vec::new()));
                }
                Tag::TableHead | Tag::TableRow => at.stack.push(Open::Row(Vec::new())),
                Tag::Emphasis => at.mark.emphasis = true,
                Tag::Strong => at.mark.strong = true,
                Tag::Strikethrough => at.mark.strike = true,
                Tag::Link { .. } => at.mark.link = true,
                _ => {}
            },
            Event::End(end) => match end {
                TagEnd::Paragraph => {
                    let line = std::mem::take(&mut at.line);
                    at.put(Block::Paragraph(line));
                }
                TagEnd::Heading(level) => {
                    let line = std::mem::take(&mut at.line);
                    at.put(Block::Heading(level, line));
                }
                TagEnd::BlockQuote(_) => {
                    at.flush();
                    if let Some(Open::Quote(blocks)) = at.stack.pop() {
                        at.put(Block::Quote(blocks));
                    }
                }
                TagEnd::CodeBlock => {
                    if let Some(Open::Code(text)) = at.stack.pop() {
                        at.put(Block::Code(text));
                    }
                }
                TagEnd::List(_) => {
                    if let Some(Open::List(first, items)) = at.stack.pop() {
                        at.put(Block::List(first, items));
                    }
                }
                TagEnd::Item => {
                    at.flush();
                    if let Some(Open::Item(blocks)) = at.stack.pop()
                        && let Some(Open::List(_, items)) = at.stack.last_mut()
                    {
                        items.push(blocks);
                    }
                }
                TagEnd::FootnoteDefinition => {
                    at.flush();
                    if let Some(Open::Footnote(number, blocks)) = at.stack.pop() {
                        at.put(Block::Footnote(number, blocks));
                    }
                }
                TagEnd::TableCell => {
                    let line = std::mem::take(&mut at.line);
                    if let Some(Open::Row(cells)) = at.stack.last_mut() {
                        cells.push(line);
                    }
                }
                TagEnd::TableHead | TagEnd::TableRow => {
                    if let Some(Open::Row(cells)) = at.stack.pop()
                        && let Some(Open::Table(rows)) = at.stack.last_mut()
                    {
                        rows.push(cells);
                    }
                }
                TagEnd::Table => {
                    if let Some(Open::Table(rows)) = at.stack.pop() {
                        at.put(Block::Table(rows));
                    }
                }
                TagEnd::Emphasis => at.mark.emphasis = false,
                TagEnd::Strong => at.mark.strong = false,
                TagEnd::Strikethrough => at.mark.strike = false,
                TagEnd::Link => at.mark.link = false,
                _ => {}
            },
            Event::Text(text) => match at.stack.last_mut() {
                Some(Open::Code(code)) => code.push_str(&text),
                _ => at.line.push(&text, at.mark),
            },
            Event::Code(text) => {
                let mark = Mark {
                    code: true,
                    ..at.mark
                };
                at.line.push(&text, mark);
            }
            Event::Html(raw) | Event::InlineHtml(raw) => at.line.push(&raw, at.mark),
            Event::SoftBreak => at.line.push(" ", at.mark),
            Event::HardBreak => at.line.push("\n", at.mark),
            Event::FootnoteReference(label) => {
                let number = at.number(&label);
                let mark = Mark {
                    link: true,
                    ..at.mark
                };
                at.line.push(&raised(number), mark);
            }
            Event::TaskListMarker(done) => {
                at.line.push(if done { "☑ " } else { "☐ " }, at.mark);
            }
            Event::Rule => {
                at.flush();
                at.put(Block::Rule);
            }
            _ => {}
        }
    }
    at.flush();
    match at.stack.into_iter().next() {
        Some(Open::Root(blocks)) => blocks,
        _ => Vec::new(),
    }
}

/// `raised`: `number` in superscript digits, a footnote's mark.
fn raised(number: usize) -> String {
    const DIGITS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    number
        .to_string()
        .chars()
        .map(|d| DIGITS[d.to_digit(10).unwrap_or(0) as usize])
        .collect()
}

/// `Set`: what every block of one note is drawn with.
struct Set<'a> {
    needle: &'a str,
    look: &'a Look,
    tag: &'a str,
}

/// `note`: `markdown` drawn, each run of `needle` washed; `tag` is the language the
/// page's serif headings take their faces from.
pub(super) fn note(markdown: &str, needle: &str, look: &Look, tag: &str) -> Div {
    let set = Set { needle, look, tag };
    div().children(laid(&blocks(markdown), &set, 0, true))
}

/// `laid`: `blocks`, each drawn, `outer` the note's own, whose first opens and last closes with no
/// margin; `depth` the lists `blocks` stand in.
fn laid(blocks: &[Block], set: &Set, depth: usize, outer: bool) -> Vec<AnyElement> {
    let last = blocks.len().saturating_sub(1);
    blocks
        .iter()
        .enumerate()
        .map(|(nth, block)| {
            let el = block_of(block, set, depth);
            let el = match outer {
                true => el
                    .when(nth == 0, |this| this.mt_0())
                    .when(nth == last, |this| this.mb_0()),
                false => el,
            };
            el.into_any_element()
        })
        .collect()
}

/// `block_of`: one block, set as its kind is.
fn block_of(block: &Block, set: &Set, depth: usize) -> Div {
    let look = set.look;
    match block {
        Block::Paragraph(line) => paragraph(line, set),
        Block::Heading(level, line) => {
            let (size, margin) = match level {
                HeadingLevel::H1 => (21., None),
                HeadingLevel::H2 => (18., None),
                HeadingLevel::H3 => (16., None),
                HeadingLevel::H4 => (14., Some(18.62)),
                HeadingLevel::H5 => (11.62, Some(19.43)),
                HeadingLevel::H6 => (9.38, Some(21.87)),
            };
            let el = match margin {
                None => style::serif(div(), set.tag)
                    .mt(px(14.))
                    .mb(px(6.))
                    .font_weight(SEMIBOLD)
                    .line_height(relative(1.3))
                    .text_color(c(look.ink)),
                Some(margin) => div().my(px(margin)).font_weight(FontWeight::BOLD),
            };
            el.text_size(px(size)).child(words(line, set))
        }
        Block::List(first, items) => {
            let marker = |nth: usize| match first {
                Some(first) => format!("{}.", first + nth as u64),
                None => match depth {
                    0 => "•".to_string(),
                    1 => "◦".to_string(),
                    _ => "▪".to_string(),
                },
            };
            div()
                .mb(px(8.))
                .children(items.iter().enumerate().map(|(nth, item)| {
                    div()
                        .flex()
                        .child(
                            div()
                                .flex_none()
                                .w(px(22.))
                                .pr(px(6.))
                                .flex()
                                .justify_end()
                                .child(marker(nth)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .children(laid(item, set, depth + 1, false)),
                        )
                }))
        }
        Block::Quote(blocks) => div()
            .mb(px(8.))
            .pl(px(14.))
            .py(px(2.))
            .border_l(px(3.))
            .border_color(c(paint::highlight_colour("", true)))
            .children(blocks.iter().map(|block| match block {
                Block::Paragraph(line) => paragraph(line, set).m_0().into_any_element(),
                other => block_of(other, set, depth).into_any_element(),
            })),
        Block::Code(text) => div()
            .my(px(14.))
            .font_family(style::MONO)
            .text_size(px(12.))
            .whitespace_nowrap()
            .child(text.trim_end_matches('\n').to_string()),
        Block::Rule => div().my(px(7.)).border_t_1().border_color(c(look.rule)),
        Block::Table(rows) => {
            let columns = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
            div().grid().grid_cols(columns as u16).gap(px(2.)).children(
                rows.iter().enumerate().flat_map(|(nth, row)| {
                    row.iter().map(move |cell| {
                        div()
                            .p(px(1.))
                            .when(nth == 0, |this| {
                                this.font_weight(FontWeight::BOLD).flex().justify_center()
                            })
                            .child(words(cell, set))
                    })
                }),
            )
        }
        Block::Footnote(number, blocks) => div()
            .child(raised(*number))
            .children(laid(blocks, set, depth, false)),
    }
}

/// `paragraph`: `line` as a paragraph, 8 px over the next, its words after a line break opening
/// on `— ` set as the quotation's place.
fn paragraph(line: &Line, set: &Set) -> Div {
    let place = line.text.find("\n— ");
    match place {
        None => div().mb(px(8.)).child(words(line, set)),
        Some(at) => {
            let mut head = Line {
                text: line.text.clone(),
                runs: line.runs.clone(),
            };
            let place = head.split(at);
            div().mb(px(8.)).child(words(&head, set)).child(
                div()
                    .mt(px(4.))
                    .text_size(px(12.))
                    .text_color(c(set.look.faint))
                    .child(words(&place, set)),
            )
        }
    }
}

/// `words`: `line` as styled text: strong, emphasis, struck through, code in the mono face, a link
/// in the accent, each run of the needle washed.
fn words(line: &Line, set: &Set) -> StyledText {
    let look = set.look;
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let mut families: Vec<(Range<usize>, SharedString)> = Vec::new();
    for (range, mark) in &line.runs {
        let style = |washed: bool| HighlightStyle {
            color: mark.link.then(|| c(look.accent)),
            font_weight: mark.strong.then_some(FontWeight::BOLD),
            font_style: mark.emphasis.then_some(FontStyle::Italic),
            background_color: washed.then(|| c(look.accent_soft)),
            strikethrough: mark.strike.then(|| StrikethroughStyle {
                thickness: px(1.),
                color: None,
            }),
            ..HighlightStyle::default()
        };
        let mut from = range.start;
        if !set.needle.is_empty() {
            for (opens, closes) in journal_view::runs_in(&line.text[range.clone()], set.needle) {
                let (opens, closes) = (range.start + opens, range.start + closes);
                if opens > from {
                    highlights.push((from..opens, style(false)));
                }
                highlights.push((opens..closes, style(true)));
                from = closes;
            }
        }
        if from < range.end {
            highlights.push((from..range.end, style(false)));
        }
        if mark.code {
            families.push((range.clone(), SharedString::from(style::MONO)));
        }
    }
    StyledText::new(line.text.clone())
        .with_highlights(highlights)
        .with_font_family_overrides(families)
}
