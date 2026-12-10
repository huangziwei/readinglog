//! `field`: a text field the way WebKit's `<input>` and `<textarea>` take text: a caret and a
//! selection moved by the keys and the pointer, the clipboard, undo, and an input method's marked
//! text, underlined while it composes and told as no change until it commits.

use std::ops::Range;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AvailableSpace, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, FocusHandle, Focusable, GlobalElementId, Hsla,
    InspectorElementId, InteractiveElement, IntoElement, KeyBinding, LayoutId, Menu, MenuItem,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point,
    Render, SharedString, Size, Style, Styled, TextRun, TextStyle, UTF16Selection, UnderlineStyle,
    Window, WrappedLine, actions, div, fill, point, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation as _;

actions!(
    field,
    [
        Backspace,
        Delete,
        DeleteWordLeft,
        DeleteToLineStart,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        LineStart,
        LineEnd,
        SelectLineStart,
        SelectLineEnd,
        DocStart,
        DocEnd,
        SelectDocStart,
        SelectDocEnd,
        SelectAll,
        Copy,
        Cut,
        Paste,
        Undo,
        Redo,
        Enter,
        Keep,
        Cancel,
        Next,
        Prev,
        CharacterPalette,
    ]
);

/// `CONTEXT`: the key context a field's bindings answer in.
const CONTEXT: &str = "Field";

/// `bind` binds the keys every field answers, as WebKit's fields take them on macOS.
pub fn bind(cx: &mut App) {
    let at = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, at),
        KeyBinding::new("shift-backspace", Backspace, at),
        KeyBinding::new("ctrl-h", Backspace, at),
        KeyBinding::new("delete", Delete, at),
        KeyBinding::new("ctrl-d", Delete, at),
        KeyBinding::new("alt-backspace", DeleteWordLeft, at),
        KeyBinding::new("cmd-backspace", DeleteToLineStart, at),
        KeyBinding::new("left", Left, at),
        KeyBinding::new("right", Right, at),
        KeyBinding::new("up", Up, at),
        KeyBinding::new("down", Down, at),
        KeyBinding::new("ctrl-b", Left, at),
        KeyBinding::new("ctrl-f", Right, at),
        KeyBinding::new("ctrl-p", Up, at),
        KeyBinding::new("ctrl-n", Down, at),
        KeyBinding::new("shift-left", SelectLeft, at),
        KeyBinding::new("shift-right", SelectRight, at),
        KeyBinding::new("shift-up", SelectUp, at),
        KeyBinding::new("shift-down", SelectDown, at),
        KeyBinding::new("alt-left", WordLeft, at),
        KeyBinding::new("alt-right", WordRight, at),
        KeyBinding::new("alt-shift-left", SelectWordLeft, at),
        KeyBinding::new("alt-shift-right", SelectWordRight, at),
        KeyBinding::new("cmd-left", LineStart, at),
        KeyBinding::new("cmd-right", LineEnd, at),
        KeyBinding::new("ctrl-a", LineStart, at),
        KeyBinding::new("ctrl-e", LineEnd, at),
        KeyBinding::new("home", LineStart, at),
        KeyBinding::new("end", LineEnd, at),
        KeyBinding::new("cmd-shift-left", SelectLineStart, at),
        KeyBinding::new("cmd-shift-right", SelectLineEnd, at),
        KeyBinding::new("shift-home", SelectLineStart, at),
        KeyBinding::new("shift-end", SelectLineEnd, at),
        KeyBinding::new("cmd-up", DocStart, at),
        KeyBinding::new("cmd-down", DocEnd, at),
        KeyBinding::new("cmd-shift-up", SelectDocStart, at),
        KeyBinding::new("cmd-shift-down", SelectDocEnd, at),
        KeyBinding::new("cmd-a", SelectAll, at),
        KeyBinding::new("cmd-c", Copy, at),
        KeyBinding::new("cmd-x", Cut, at),
        KeyBinding::new("cmd-v", Paste, at),
        KeyBinding::new("cmd-z", Undo, at),
        KeyBinding::new("cmd-shift-z", Redo, at),
        KeyBinding::new("enter", Enter, at),
        KeyBinding::new("shift-enter", Enter, at),
        KeyBinding::new("cmd-enter", Keep, at),
        KeyBinding::new("ctrl-enter", Keep, at),
        KeyBinding::new("escape", Cancel, at),
        KeyBinding::new("tab", Next, at),
        KeyBinding::new("shift-tab", Prev, at),
        KeyBinding::new("ctrl-cmd-space", CharacterPalette, at),
    ]);
}

/// `edit_menu`: the Edit menu, its items the actions a field takes.
pub fn edit_menu() -> Menu {
    Menu {
        name: "Edit".into(),
        items: vec![
            MenuItem::action("Undo", Undo),
            MenuItem::action("Redo", Redo),
            MenuItem::separator(),
            MenuItem::action("Cut", Cut),
            MenuItem::action("Copy", Copy),
            MenuItem::action("Paste", Paste),
            MenuItem::action("Select All", SelectAll),
        ],
        disabled: false,
    }
}

/// `Said`: what a field tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    /// `Changed`: its words changed and no input method holds any of them marked.
    Changed,
    /// `Enter`: Enter pressed in a field of one line.
    Enter,
    /// `Keep`: Enter pressed with Command or Control.
    Keep,
    /// `Cancel`: Escape pressed.
    Cancel,
    /// `Step`: ArrowUp (`true`) or ArrowDown in a field that steps.
    Step(bool),
}

type Tell = Rc<dyn Fn(Said, &mut Window, &mut App)>;

/// `Snap`: the words and selection an undo goes back to.
#[derive(Clone)]
struct Snap {
    text: String,
    selected: Range<usize>,
}

/// `Laid`: the field as last laid out: each paragraph's shaped lines, where each opens, its
/// bounds and line height.
struct Laid {
    lines: Vec<WrappedLine>,
    /// `tops`: each paragraph's top, in the field's own space.
    tops: Vec<Pixels>,
    /// `starts`: each paragraph's first byte in the words.
    starts: Vec<usize>,
    bounds: Bounds<Pixels>,
    line_height: Pixels,
    /// `scroll`: how far a one-line field's words stand scrolled left.
    scroll: Pixels,
    /// `placeholder`: whether the lines drawn are the placeholder.
    placeholder: bool,
}

/// `Field`: one field's words, caret and selection.
pub struct Field {
    focus: FocusHandle,
    text: String,
    placeholder: SharedString,
    selected: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    multi: bool,
    steps: bool,
    /// `fit`: the room a field as wide as its words keeps past them for the caret; `None` fills
    /// the width it is given.
    fit: Option<f32>,
    /// `least`: the narrowest a fitted field stands, in `em` of its size.
    least: f32,
    faint: Hsla,
    selection: Hsla,
    laid: Option<Laid>,
    selecting: bool,
    scroll: Pixels,
    past: Vec<Snap>,
    undone: Vec<Snap>,
    tell: Option<Tell>,
}

impl Focusable for Field {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Field {
    /// `new`: an empty field of one line.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            text: String::new(),
            placeholder: SharedString::default(),
            selected: 0..0,
            reversed: false,
            marked: None,
            multi: false,
            steps: false,
            fit: None,
            least: 0.0,
            faint: gpui::hsla(0., 0., 0., 0.35),
            selection: gpui::hsla(0.58, 1.0, 0.5, 0.25),
            laid: None,
            selecting: false,
            scroll: px(0.),
            past: Vec::new(),
            undone: Vec::new(),
            tell: None,
        }
    }

    /// `multi`: the field takes several lines, wrapping at its width and growing to hold them.
    pub fn set_multi(&mut self, multi: bool) {
        self.multi = multi;
    }

    /// `set_steps`: ArrowUp and ArrowDown tell [`Said::Step`].
    pub fn set_steps(&mut self, steps: bool) {
        self.steps = steps;
    }

    /// `set_fit`: the field stands as wide as its words, or its placeholder, or `least` em, with
    /// `room` past them; `None` fills its width.
    pub fn set_fit(&mut self, room: Option<f32>, least: f32) {
        self.fit = room;
        self.least = least;
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>) {
        self.placeholder = placeholder.into();
    }

    /// `set_colors`: the placeholder's colour and the selection's ground.
    pub fn set_colors(&mut self, faint: Hsla, selection: Hsla) {
        self.faint = faint;
        self.selection = selection;
    }

    /// `set_tell`: what hears each [`Said`].
    pub fn set_tell(&mut self, tell: impl Fn(Said, &mut Window, &mut App) + 'static) {
        self.tell = Some(Rc::new(tell));
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// `composing`: whether an input method holds words marked.
    pub fn composing(&self) -> bool {
        self.marked.is_some()
    }

    /// `set_text` puts `text` in the field, the caret after it, nothing to undo.
    pub fn set_text(&mut self, text: &str) {
        if self.text == text {
            return;
        }
        self.text = text.to_string();
        self.selected = self.text.len()..self.text.len();
        self.reversed = false;
        self.marked = None;
        self.past.clear();
        self.undone.clear();
    }

    /// `focus` gives the field the keys, `all` selecting its words.
    pub fn focus(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        if all {
            self.selected = 0..self.text.len();
            self.reversed = false;
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    /// `selection`: the words selected, an empty range at the caret where none are.
    pub fn selection(&self) -> Range<usize> {
        self.selected.clone()
    }

    /// `select` selects `range` of the words, held inside them.
    pub fn select(&mut self, range: Range<usize>) {
        let end = self.text.len();
        self.selected = range.start.min(end)..range.end.min(end);
        self.reversed = false;
    }

    fn tell(&self, said: Said, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tell) = self.tell.clone() {
            window.defer(cx, move |window, cx| tell(said, window, cx));
        }
    }

    fn caret(&self) -> usize {
        match self.reversed {
            true => self.selected.start,
            false => self.selected.end,
        }
    }

    fn move_to(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = at..at;
        self.reversed = false;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn select_to(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.reversed {
            true => self.selected.start = at,
            false => self.selected.end = at,
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn before(&self, at: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .rev()
            .find_map(|(i, _)| (i < at).then_some(i))
            .unwrap_or(0)
    }

    fn after(&self, at: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .find_map(|(i, _)| (i > at).then_some(i))
            .unwrap_or(self.text.len())
    }

    /// `word_before`: where the word the caret at `at` stands in or after opens.
    fn word_before(&self, at: usize) -> usize {
        let mut out = 0;
        for (i, word) in self.text[..at].split_word_bound_indices().rev() {
            out = i;
            if word.chars().any(char::is_alphanumeric) {
                break;
            }
        }
        out
    }

    /// `word_after`: where the word the caret at `at` stands in or before closes.
    fn word_after(&self, at: usize) -> usize {
        for (i, word) in self.text[at..].split_word_bound_indices() {
            if word.chars().any(char::is_alphanumeric) {
                return at + i + word.len();
            }
        }
        self.text.len()
    }

    /// `line_start`: where the visual line holding `at` opens.
    fn line_start(&self, at: usize) -> usize {
        match self.row_of(at) {
            Some((start, _)) => start,
            None => self.text[..at].rfind('\n').map_or(0, |i| i + 1),
        }
    }

    /// `line_end`: where the visual line holding `at` closes.
    fn line_end(&self, at: usize) -> usize {
        match self.row_of(at) {
            Some((_, end)) => end,
            None => self.text[at..]
                .find('\n')
                .map_or(self.text.len(), |i| at + i),
        }
    }

    /// `row_of`: the visual line holding `at`, as its first and last byte, where the field was
    /// laid out over the words it holds.
    fn row_of(&self, at: usize) -> Option<(usize, usize)> {
        let laid = self.laid.as_ref().filter(|laid| !laid.placeholder)?;
        let p = paragraph_of(&laid.starts, at);
        let line = laid.lines.get(p)?;
        let local = at - laid.starts[p];
        let rows = rows_of(line);
        let r = row_index(&rows, local);
        let (start, end, _) = rows[r];
        Some((laid.starts[p] + start, laid.starts[p] + end))
    }

    /// `point_of`: where the caret at `at` stands in the field's own space, and the height of its
    /// line.
    fn point_of(&self, at: usize) -> Option<Point<Pixels>> {
        let laid = self.laid.as_ref().filter(|laid| !laid.placeholder)?;
        let p = paragraph_of(&laid.starts, at);
        let line = laid.lines.get(p)?;
        let local = at - laid.starts[p];
        let rows = rows_of(line);
        let r = row_index(&rows, local);
        let (_, _, x0) = rows[r];
        let x = line.unwrapped_layout.x_for_index(local) - x0;
        Some(point(
            x - laid.scroll,
            laid.tops[p] + laid.line_height * r as f32,
        ))
    }

    /// `index_at`: the byte closest to `at`, a point in the field's own space.
    fn index_at(&self, at: Point<Pixels>) -> usize {
        let Some(laid) = self.laid.as_ref().filter(|laid| !laid.placeholder) else {
            return 0;
        };
        let lh = laid.line_height;
        let mut p = 0;
        for (n, top) in laid.tops.iter().enumerate() {
            if at.y >= *top {
                p = n;
            }
        }
        let Some(line) = laid.lines.get(p) else {
            return self.text.len();
        };
        let rows = rows_of(line);
        let r = (((at.y - laid.tops[p]) / lh).floor().max(0.0) as usize).min(rows.len() - 1);
        let (start, end, x0) = rows[r];
        let x = at.x + laid.scroll + x0;
        let local = line
            .unwrapped_layout
            .closest_index_for_x(x)
            .clamp(start, end);
        laid.starts[p] + local
    }

    /// `vertical`: where the caret lands a line up (`up`) or down from `at`.
    fn vertical(&self, at: usize, up: bool) -> usize {
        let (Some(spot), Some(laid)) = (self.point_of(at), self.laid.as_ref()) else {
            return at;
        };
        let lh = laid.line_height;
        let y = match up {
            true => spot.y - lh,
            false => spot.y + lh,
        };
        let bottom: Pixels = laid
            .lines
            .iter()
            .map(|line| line.size(lh).height.max(lh))
            .fold(px(0.), |a, b| a + b);
        if y < px(0.) {
            return 0;
        }
        if y >= bottom {
            return self.text.len();
        }
        self.index_at(point(spot.x, y + lh / 2.0))
    }

    fn snap(&mut self) {
        self.past.push(Snap {
            text: self.text.clone(),
            selected: self.selected.clone(),
        });
        if self.past.len() > 200 {
            self.past.remove(0);
        }
        self.undone.clear();
    }

    /// `edited` tells [`Said::Changed`] once no words stand marked.
    fn edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.notify_text_input_changed(&self.focus);
        cx.notify();
        if self.marked.is_none() {
            self.tell(Said::Changed, window, cx);
        }
    }

    fn put(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        let words = match self.multi {
            true => words.replace("\r\n", "\n").replace('\r', "\n"),
            false => words.replace(['\r', '\n'], " "),
        };
        self.snap();
        let range = self.marked.take().unwrap_or(self.selected.clone());
        self.text.replace_range(range.clone(), &words);
        let at = range.start + words.len();
        self.selected = at..at;
        self.reversed = false;
        self.edited(window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            let at = self.before(self.caret());
            if at == self.caret() {
                return;
            }
            self.select_to(at, window, cx);
        }
        self.put("", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            let at = self.after(self.caret());
            if at == self.caret() {
                return;
            }
            self.select_to(at, window, cx);
        }
        self.put("", window, cx);
    }

    fn delete_word_left(
        &mut self,
        _: &DeleteWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected.is_empty() {
            self.select_to(self.word_before(self.caret()), window, cx);
        }
        self.put("", window, cx);
    }

    fn delete_to_line_start(
        &mut self,
        _: &DeleteToLineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected.is_empty() {
            self.select_to(self.line_start(self.caret()), window, cx);
        }
        self.put("", window, cx);
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        let at = match self.selected.is_empty() {
            true => self.before(self.caret()),
            false => self.selected.start,
        };
        self.move_to(at, window, cx);
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        let at = match self.selected.is_empty() {
            true => self.after(self.caret()),
            false => self.selected.end,
        };
        self.move_to(at, window, cx);
    }

    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        if self.steps {
            self.tell(Said::Step(true), window, cx);
            return;
        }
        let at = match self.multi {
            true => self.vertical(self.caret(), true),
            false => 0,
        };
        self.move_to(at, window, cx);
    }

    fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        if self.steps {
            self.tell(Said::Step(false), window, cx);
            return;
        }
        let at = match self.multi {
            true => self.vertical(self.caret(), false),
            false => self.text.len(),
        };
        self.move_to(at, window, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.before(self.caret()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.after(self.caret()), window, cx);
    }

    fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        let at = match self.multi {
            true => self.vertical(self.caret(), true),
            false => 0,
        };
        self.select_to(at, window, cx);
    }

    fn select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        let at = match self.multi {
            true => self.vertical(self.caret(), false),
            false => self.text.len(),
        };
        self.select_to(at, window, cx);
    }

    fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.word_before(self.caret()), window, cx);
    }

    fn word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.word_after(self.caret()), window, cx);
    }

    fn select_word_left(
        &mut self,
        _: &SelectWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(self.word_before(self.caret()), window, cx);
    }

    fn select_word_right(
        &mut self,
        _: &SelectWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(self.word_after(self.caret()), window, cx);
    }

    fn line_start_action(&mut self, _: &LineStart, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.line_start(self.caret()), window, cx);
    }

    fn line_end_action(&mut self, _: &LineEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.line_end(self.caret()), window, cx);
    }

    fn select_line_start(
        &mut self,
        _: &SelectLineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(self.line_start(self.caret()), window, cx);
    }

    fn select_line_end(&mut self, _: &SelectLineEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.line_end(self.caret()), window, cx);
    }

    fn doc_start(&mut self, _: &DocStart, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn doc_end(&mut self, _: &DocEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.text.len(), window, cx);
    }

    fn select_doc_start(
        &mut self,
        _: &SelectDocStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(0, window, cx);
    }

    fn select_doc_end(&mut self, _: &SelectDocEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.text.len(), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = 0..self.text.len();
        self.reversed = false;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.text[self.selected.clone()].to_string(),
            ));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.text[self.selected.clone()].to_string(),
            ));
            self.put("", window, cx);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.put(&text, window, cx);
        }
    }

    fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        let Some(snap) = self.past.pop() else {
            return;
        };
        self.undone.push(Snap {
            text: self.text.clone(),
            selected: self.selected.clone(),
        });
        self.text = snap.text;
        self.selected = snap.selected;
        self.marked = None;
        self.edited(window, cx);
    }

    fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        let Some(snap) = self.undone.pop() else {
            return;
        };
        self.past.push(Snap {
            text: self.text.clone(),
            selected: self.selected.clone(),
        });
        self.text = snap.text;
        self.selected = snap.selected;
        self.marked = None;
        self.edited(window, cx);
    }

    fn enter(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        match self.multi {
            true => self.put("\n", window, cx),
            false => self.tell(Said::Enter, window, cx),
        }
    }

    fn keep(&mut self, _: &Keep, window: &mut Window, cx: &mut Context<Self>) {
        self.tell(Said::Keep, window, cx);
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        self.tell(Said::Cancel, window, cx);
    }

    fn next(&mut self, _: &Next, window: &mut Window, cx: &mut Context<Self>) {
        window.focus_next(cx);
    }

    fn prev(&mut self, _: &Prev, window: &mut Window, cx: &mut Context<Self>) {
        window.focus_prev(cx);
    }

    fn palette(&mut self, _: &CharacterPalette, window: &mut Window, _: &mut Context<Self>) {
        window.show_character_palette();
    }

    fn local(&self, at: Point<Pixels>) -> Point<Pixels> {
        match &self.laid {
            Some(laid) => at - laid.bounds.origin,
            None => point(px(0.), px(0.)),
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let at = self.index_at(self.local(event.position));
        match event.click_count {
            2 => {
                let (start, end) = (self.word_before(self.after(at)), self.word_after(at));
                self.selected = start.min(at)..end.max(at);
                self.reversed = false;
                cx.notify();
            }
            n if n >= 3 => {
                self.selected = self.line_start(at)..self.line_end(at);
                self.reversed = false;
                cx.notify();
            }
            _ => {
                self.selecting = true;
                match event.modifiers.shift {
                    true => self.select_to(at, window, cx),
                    false => self.move_to(at, window, cx),
                }
            }
        }
        cx.stop_propagation();
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.selecting && event.pressed_button == Some(MouseButton::Left) {
            let at = self.index_at(self.local(event.position));
            self.select_to(at, window, cx);
        }
    }

    fn utf16_to(&self, utf16: usize) -> usize {
        let (mut utf8, mut count) = (0, 0);
        for c in self.text.chars() {
            if count >= utf16 {
                break;
            }
            count += c.len_utf16();
            utf8 += c.len_utf8();
        }
        utf8
    }

    fn to_utf16(&self, utf8: usize) -> usize {
        let (mut utf16, mut count) = (0, 0);
        for c in self.text.chars() {
            if count >= utf8 {
                break;
            }
            count += c.len_utf8();
            utf16 += c.len_utf16();
        }
        utf16
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.to_utf16(range.start)..self.to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.utf16_to(range.start)..self.utf16_to(range.end)
    }
}

/// `paragraph_of`: the paragraph holding the byte `at`, by the paragraphs' first bytes.
fn paragraph_of(starts: &[usize], at: usize) -> usize {
    starts.iter().rposition(|start| *start <= at).unwrap_or(0)
}

/// `rows_of`: each visual line of `line` as its first byte, its last and where it opens in the
/// unwrapped line.
fn rows_of(line: &WrappedLine) -> Vec<(usize, usize, Pixels)> {
    let layout = &line.unwrapped_layout;
    let mut rows = Vec::new();
    let (mut start, mut x0) = (0, px(0.));
    for boundary in line.wrap_boundaries() {
        let glyph = &layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix];
        rows.push((start, glyph.index, x0));
        start = glyph.index;
        x0 = glyph.position.x;
    }
    rows.push((start, line.len(), x0));
    rows
}

/// `row_index`: the row of `rows` the byte `at` stands on, the later one where it closes one row
/// and opens the next.
fn row_index(rows: &[(usize, usize, Pixels)], at: usize) -> usize {
    rows.iter()
        .rposition(|(start, _, _)| *start <= at)
        .unwrap_or(0)
}

impl EntityInputHandler for Field {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range);
        actual.replace(self.range_to_utf16(&range));
        Some(self.text[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected),
            reversed: self.reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = self.range_from_utf16(&range);
        self.reversed = false;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.text.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked.take().is_some() {
            self.edited(window, cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        let text = match self.multi {
            true => text.to_string(),
            false => text.replace(['\r', '\n'], " "),
        };
        self.snap();
        self.text.replace_range(range.clone(), &text);
        let at = range.start + text.len();
        self.selected = at..at;
        self.reversed = false;
        self.marked = None;
        self.edited(window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        if self.marked.is_none() {
            self.snap();
        }
        self.text.replace_range(range.clone(), text);
        self.marked = (!text.is_empty()).then(|| range.start..range.start + text.len());
        let opens = self.to_utf16(range.start);
        let long = text.encode_utf16().count();
        self.selected = selected
            .map(|inner| {
                self.range_from_utf16(&(opens + inner.start.min(long)..opens + inner.end.min(long)))
            })
            .unwrap_or_else(|| range.start + text.len()..range.start + text.len());
        self.reversed = false;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range);
        let lh = self.laid.as_ref()?.line_height;
        let from = self.point_of(range.start)?;
        let to = self.point_of(range.end)?;
        let to = match to.y > from.y {
            true => point(from.x + px(1.), from.y),
            false => to,
        };
        Some(Bounds::from_corners(
            bounds.origin + from,
            bounds.origin + point(to.x, to.y + lh),
        ))
    }

    fn character_index_for_point(
        &mut self,
        at: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let laid = self.laid.as_ref()?;
        let local = at - laid.bounds.origin;
        Some(self.to_utf16(self.index_at(local)))
    }
}

impl Render for Field {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .when(self.fit.is_none(), |this| this.w_full())
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_to_line_start))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::line_start_action))
            .on_action(cx.listener(Self::line_end_action))
            .on_action(cx.listener(Self::select_line_start))
            .on_action(cx.listener(Self::select_line_end))
            .on_action(cx.listener(Self::doc_start))
            .on_action(cx.listener(Self::doc_end))
            .on_action(cx.listener(Self::select_doc_start))
            .on_action(cx.listener(Self::select_doc_end))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::keep))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::next))
            .on_action(cx.listener(Self::prev))
            .on_action(cx.listener(Self::palette))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .child(Words { field: me })
    }
}

/// `Words`: the element setting a field's words, caret and selection.
struct Words {
    field: Entity<Field>,
}

/// `Shaped`: what [`Words`] lays out before it paints.
pub struct Shaped {
    lines: Vec<WrappedLine>,
    tops: Vec<Pixels>,
    starts: Vec<usize>,
    line_height: Pixels,
    placeholder: bool,
}

/// `runs`: `text` in `style`'s face, the range `marked` underlined.
fn runs(text: &str, style: &TextStyle, color: Hsla, marked: Option<&Range<usize>>) -> Vec<TextRun> {
    let run = TextRun {
        len: text.len(),
        font: style.font(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    match marked {
        Some(marked) if marked.end <= text.len() => [
            TextRun {
                len: marked.start,
                ..run.clone()
            },
            TextRun {
                len: marked.end - marked.start,
                underline: Some(UnderlineStyle {
                    color: Some(color),
                    thickness: px(1.0),
                    wavy: false,
                }),
                ..run.clone()
            },
            TextRun {
                len: text.len() - marked.end,
                ..run
            },
        ]
        .into_iter()
        .filter(|run| run.len > 0)
        .collect(),
        _ => vec![run],
    }
}

/// `shape`: the field's words, or its placeholder where it holds none, laid `wrap` wide.
fn shape(field: &Field, style: &TextStyle, wrap: Option<Pixels>, window: &mut Window) -> Shaped {
    let font_size = style.font_size.to_pixels(window.rem_size());
    let line_height = style.line_height_in_pixels(window.rem_size());
    let placeholder = field.text.is_empty();
    let (text, color): (SharedString, Hsla) = match placeholder {
        true => (field.placeholder.clone(), field.faint),
        false => (field.text.clone().into(), style.color),
    };
    let marked = field.marked.as_ref().filter(|_| !placeholder);
    let wrap = wrap.filter(|_| field.multi);
    let lines: Vec<WrappedLine> = match text.is_empty() {
        true => Vec::new(),
        false => window
            .text_system()
            .shape_text(
                text.clone(),
                font_size,
                &runs(&text, style, color, marked),
                wrap,
                None,
            )
            .map(|lines| lines.into_iter().collect())
            .unwrap_or_default(),
    };
    let mut tops = Vec::with_capacity(lines.len());
    let mut starts = Vec::with_capacity(lines.len());
    let (mut y, mut start) = (px(0.), 0);
    for line in &lines {
        tops.push(y);
        starts.push(start);
        y += line.size(line_height).height.max(line_height);
        start += line.len() + 1;
    }
    Shaped {
        lines,
        tops,
        starts,
        line_height,
        placeholder,
    }
}

/// `measured`: how wide the shaped lines stand, the widest of them.
fn measured(shaped: &Shaped) -> Pixels {
    shaped
        .lines
        .iter()
        .map(|line| line.width())
        .fold(px(0.), |a, b| a.max(b))
}

impl Element for Words {
    type RequestLayoutState = ();
    type PrepaintState = Option<Shaped>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = window.text_style();
        let field = self.field.clone();
        let fit = field.read(cx).fit;
        let mut layout = Style::default();
        if fit.is_none() {
            layout.size.width = relative(1.).into();
        }
        let id = window.request_measured_layout(layout, move |known, space, window, cx| {
            let field = field.read(cx);
            let line_height = style.line_height_in_pixels(window.rem_size());
            let wrap = known.width.or(match space.width {
                AvailableSpace::Definite(width) => Some(width),
                _ => None,
            });
            let shaped = shape(field, &style, wrap, window);
            let tall = shaped
                .lines
                .iter()
                .map(|line| line.size(line_height).height.max(line_height))
                .fold(px(0.), |a, b| a + b)
                .max(line_height);
            let wide = match field.fit {
                Some(room) => {
                    let font_size = style.font_size.to_pixels(window.rem_size());
                    let words = measured(&shaped);
                    let placeholder = match shaped.placeholder {
                        true => words,
                        false => shape_placeholder(field, &style, window),
                    };
                    (words.max(placeholder) + px(room)).max(font_size * field.least)
                }
                None => known.width.unwrap_or(match space.width {
                    AvailableSpace::Definite(width) => width,
                    _ => measured(&shaped),
                }),
            };
            Size {
                width: wide,
                height: tall,
            }
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let style = window.text_style();
        let field = self.field.read(cx);
        Some(shape(field, &style, Some(bounds.size.width), window))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        shaped: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(shaped) = shaped.take() else {
            return;
        };
        let style = window.text_style();
        let (focus, focused, selected, caret, multi, selection) = {
            let field = self.field.read(cx);
            (
                field.focus.clone(),
                field.focus.is_focused(window),
                field.selected.clone(),
                field.caret(),
                field.multi,
                field.selection,
            )
        };
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.field.clone()),
            cx,
        );
        let lh = shaped.line_height;
        // `scroll` keeps a one-line field's caret in view.
        let mut scroll = self.field.read(cx).scroll;
        if !multi && !shaped.placeholder {
            if let Some(line) = shaped.lines.first() {
                let x = line.unwrapped_layout.x_for_index(caret.min(line.len()));
                let room = bounds.size.width - px(2.);
                if x - scroll > room {
                    scroll = x - room;
                }
                if x < scroll {
                    scroll = x;
                }
                let most = (line.width() - room).max(px(0.));
                scroll = scroll.min(most).max(px(0.));
            }
        } else {
            scroll = px(0.);
        }
        let laid = Laid {
            lines: shaped.lines,
            tops: shaped.tops,
            starts: shaped.starts,
            bounds,
            line_height: lh,
            scroll,
            placeholder: shaped.placeholder,
        };
        self.field.update(cx, |field, _| {
            field.scroll = scroll;
            field.laid = Some(laid);
        });
        let field = self.field.read(cx);
        let Some(laid) = field.laid.as_ref() else {
            return;
        };
        let mask = gpui::ContentMask {
            bounds: Bounds::new(
                bounds.origin - point(px(0.), px(0.)),
                size(bounds.size.width + px(2.), bounds.size.height),
            ),
        };
        let mut quads = Vec::new();
        if focused && !laid.placeholder && !selected.is_empty() {
            for (p, line) in laid.lines.iter().enumerate() {
                let start = laid.starts[p];
                for (row, (a, b, x0)) in rows_of(line).into_iter().enumerate() {
                    let (from, to) = (start + a, start + b);
                    let (lo, hi) = (selected.start.max(from), selected.end.min(to));
                    let through = selected.end > to && p + 1 < laid.lines.len();
                    if lo > hi || (lo == hi && !through) {
                        continue;
                    }
                    let xa = line.unwrapped_layout.x_for_index(lo - start) - x0 - laid.scroll;
                    let mut xb = line.unwrapped_layout.x_for_index(hi - start) - x0 - laid.scroll;
                    if through && hi == to {
                        xb += px(4.);
                    }
                    let y = laid.tops[p] + lh * row as f32;
                    quads.push(fill(
                        Bounds::from_corners(
                            bounds.origin + point(xa, y),
                            bounds.origin + point(xb, y + lh),
                        ),
                        selection,
                    ));
                }
            }
        }
        let caret_at = (focused && selected.is_empty())
            .then(|| match laid.placeholder {
                true => Some(point(px(0.), px(0.))),
                false => field.point_of(caret),
            })
            .flatten();
        let origins: Vec<Point<Pixels>> = laid
            .tops
            .iter()
            .map(|top| bounds.origin + point(-laid.scroll, *top))
            .collect();
        let lines = self.field.update(cx, |field, _| {
            field
                .laid
                .as_mut()
                .map(|laid| std::mem::take(&mut laid.lines))
                .unwrap_or_default()
        });
        let color = style.color;
        window.with_content_mask(Some(mask), |window| {
            for quad in quads {
                window.paint_quad(quad);
            }
            for (origin, line) in origins.iter().zip(&lines) {
                let _ = line.paint(*origin, lh, gpui::TextAlign::Left, None, window, cx);
            }
            if let Some(at) = caret_at {
                window.paint_quad(fill(
                    Bounds::new(bounds.origin + at, size(px(1.5), lh)),
                    color,
                ));
            }
        });
        self.field.update(cx, |field, _| {
            if let Some(laid) = field.laid.as_mut() {
                laid.lines = lines;
            }
        });
    }
}

/// `shape_placeholder`: how wide the field's placeholder stands.
fn shape_placeholder(field: &Field, style: &TextStyle, window: &mut Window) -> Pixels {
    if field.placeholder.is_empty() {
        return px(0.);
    }
    let font_size = style.font_size.to_pixels(window.rem_size());
    let run = TextRun {
        len: field.placeholder.len(),
        font: style.font(),
        color: field.faint,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(field.placeholder.clone(), font_size, &[run], None)
        .width()
}
