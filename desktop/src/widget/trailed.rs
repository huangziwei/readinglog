//! `trailed`: words set as a paragraph of the page sets them, wrapping at its width, each run a
//! search found washed, and an element after the last word on the line it ends, or on a line of
//! its own where that line has no room, as an inline button after text stands.

use std::ops::Range;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, Hsla,
    InspectorElementId, LayoutId, Pixels, SharedString, Size, Style, TextRun, TextStyle, Window,
    WrappedLine, point, px, relative,
};

/// `Trail`: what stands after the words: `element`, set at `size`, `label` its words, `gap` from
/// the last word.
pub struct Trail {
    pub element: AnyElement,
    pub label: SharedString,
    pub size: Pixels,
    pub gap: Pixels,
}

/// `Trailed`: `text`, `pre-line` as its paragraph sets it, `marks` on `mark`'s ground, `trail`
/// after it.
pub struct Trailed {
    text: SharedString,
    marks: Vec<Range<usize>>,
    mark: Hsla,
    trail: Option<Trail>,
}

impl Trailed {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            marks: Vec::new(),
            mark: gpui::transparent_black(),
            trail: None,
        }
    }

    /// `marks`: the runs washed in `ground`, each a byte range of the words.
    pub fn marks(mut self, marks: Vec<Range<usize>>, ground: Hsla) -> Self {
        self.marks = marks;
        self.mark = ground;
        self
    }

    pub fn trail(mut self, trail: Option<Trail>) -> Self {
        self.trail = trail;
        self
    }
}

/// `pre_line`: `text` as `white-space: pre-line` sets it: each run of spaces and tabs one space,
/// none at a line's either end, every line break kept.
pub fn pre_line(text: &str) -> String {
    text.split('\n')
        .map(|line| {
            line.split([' ', '\t'])
                .filter(|w| !w.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `runs`: `text` in `style`, each of `marks` on `ground`.
fn runs(text: &str, style: &TextStyle, marks: &[Range<usize>], ground: Hsla) -> Vec<TextRun> {
    let plain = TextRun {
        len: 0,
        font: style.font(),
        color: style.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let mut out = Vec::new();
    let mut at = 0;
    for mark in marks {
        let (start, end) = (mark.start.clamp(at, text.len()), mark.end.min(text.len()));
        if end <= start {
            continue;
        }
        if start > at {
            out.push(TextRun {
                len: start - at,
                ..plain.clone()
            });
        }
        out.push(TextRun {
            len: end - start,
            background_color: Some(ground),
            ..plain.clone()
        });
        at = end;
    }
    if at < text.len() {
        out.push(TextRun {
            len: text.len() - at,
            ..plain
        });
    }
    out
}

/// `Set`: the words laid out at one width, and where the trail stands.
pub struct Set {
    lines: Vec<WrappedLine>,
    line_height: Pixels,
    /// `trail_at`: the trail's left and the top of the line it stands on.
    trail_at: Option<(Pixels, Pixels)>,
    ascent: Pixels,
    descent: Pixels,
}

/// `set`: `text` laid `wrap` wide, and where a trail `trail` wide past `gap` stands.
fn set(
    text: &SharedString,
    marks: &[Range<usize>],
    ground: Hsla,
    trail: Option<(Pixels, Pixels)>,
    wrap: Option<Pixels>,
    style: &TextStyle,
    window: &mut Window,
) -> Set {
    let font_size = style.font_size.to_pixels(window.rem_size());
    let line_height = style.line_height_in_pixels(window.rem_size());
    let lines: Vec<WrappedLine> = match text.is_empty() {
        true => Vec::new(),
        false => window
            .text_system()
            .shape_text(
                text.clone(),
                font_size,
                &runs(text, style, marks, ground),
                wrap,
                None,
            )
            .map(|lines| lines.into_iter().collect())
            .unwrap_or_default(),
    };
    let rows: usize = lines
        .iter()
        .map(|line| line.wrap_boundaries().len() + 1)
        .sum();
    let font = window.text_system().resolve_font(&style.font());
    let ascent = window.text_system().ascent(font, font_size);
    let descent = window.text_system().descent(font, font_size);
    let trail_at = trail.map(|(width, gap)| {
        let Some(last) = lines.last() else {
            return (gap, px(0.));
        };
        let x0 = match last.wrap_boundaries().last() {
            Some(boundary) => {
                last.unwrapped_layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix]
                    .position
                    .x
            }
            None => px(0.),
        };
        let end = last.unwrapped_layout.width - x0;
        let top = line_height * (rows - 1) as f32;
        match wrap.is_none_or(|wrap| end + gap + width <= wrap) {
            true => (end + gap, top),
            false => (gap, top + line_height),
        }
    });
    Set {
        lines,
        line_height,
        trail_at,
        ascent,
        descent,
    }
}

/// `trail_width`: how wide `label` sets at `size` in `style`'s face.
fn trail_width(
    label: &SharedString,
    size: Pixels,
    style: &TextStyle,
    window: &mut Window,
) -> Pixels {
    let run = TextRun {
        len: label.len(),
        font: style.font(),
        color: style.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(label.clone(), size, &[run], None)
        .width()
}

/// `Painted`: what [`Trailed`] lays out before it paints.
pub struct Painted {
    set: Set,
}

impl Element for Trailed {
    type RequestLayoutState = ();
    type PrepaintState = Painted;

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
        _: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = window.text_style();
        let text = self.text.clone();
        let marks = self.marks.clone();
        let ground = self.mark;
        let trail = self
            .trail
            .as_ref()
            .map(|t| (t.label.clone(), t.size, t.gap));
        let mut layout = Style::default();
        layout.size.width = relative(1.).into();
        let id = window.request_measured_layout(layout, move |known, space, window, _| {
            let wrap = known.width.or(match space.width {
                AvailableSpace::Definite(width) => Some(width),
                _ => None,
            });
            let trail = trail
                .as_ref()
                .map(|(label, size, gap)| (trail_width(label, *size, &style, window), *gap));
            let set = set(&text, &marks, ground, trail, wrap, &style, window);
            let rows: usize = set
                .lines
                .iter()
                .map(|line| line.wrap_boundaries().len() + 1)
                .sum();
            let mut tall = set.line_height * rows.max(1) as f32;
            if let Some((_, top)) = set.trail_at {
                tall = tall.max(top + set.line_height);
            }
            let wide = wrap.unwrap_or_else(|| {
                set.lines
                    .iter()
                    .map(|line| line.width())
                    .fold(px(0.), |a, b| a.max(b))
            });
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
        let trail = self
            .trail
            .as_ref()
            .map(|t| (trail_width(&t.label, t.size, &style, window), t.gap));
        let set = set(
            &self.text,
            &self.marks,
            self.mark,
            trail,
            Some(bounds.size.width),
            &style,
            window,
        );
        if let (Some(trail), Some((x, top))) = (self.trail.as_mut(), set.trail_at) {
            let tall = trail
                .element
                .layout_as_root(AvailableSpace::min_size(), window, cx);
            // `baseline` sets the trail's words on the line's baseline, scaled to its size.
            let font_size = style.font_size.to_pixels(window.rem_size());
            let scale = trail.size / font_size;
            let (ascent, descent) = (set.ascent * scale, set.descent * scale);
            let line = top + (set.line_height - set.ascent - set.descent) / 2.0 + set.ascent;
            let inner = (tall.height - ascent - descent) / 2.0 + ascent;
            trail
                .element
                .prepaint_at(bounds.origin + point(x, line - inner), window, cx);
        }
        Painted { set }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        painted: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let lh = painted.set.line_height;
        let mut y = px(0.);
        for line in &painted.set.lines {
            let origin = bounds.origin + point(px(0.), y);
            let _ = line.paint_background(origin, lh, gpui::TextAlign::Left, None, window, cx);
            let _ = line.paint(origin, lh, gpui::TextAlign::Left, None, window, cx);
            y += lh * (line.wrap_boundaries().len() + 1) as f32;
        }
        if let (Some(trail), Some(_)) = (self.trail.as_mut(), painted.set.trail_at) {
            trail.element.paint(window, cx);
        }
    }
}
