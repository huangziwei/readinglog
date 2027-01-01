//! `style`: the window's look as GPUI styles: [`Look`]'s colours, the face stacks each Han
//! convention takes, and one function per kind of block a page is built of.

use gpui::{
    BoxShadow, Div, Font, FontFallbacks, FontWeight, Hsla, IntoElement, ParentElement, Pixels,
    Rgba, SharedString, Styled, div, point, px, relative,
};

use gpui::prelude::FluentBuilder as _;

use super::look::Look;

/// `c`: an RGB triple as a colour.
pub fn c([r, g, b]: [u8; 3]) -> Hsla {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
    .into()
}

/// `ca`: an RGB triple at opacity `a`.
pub fn ca(rgb: [u8; 3], a: f32) -> Hsla {
    let mut out = c(rgb);
    out.a = a;
    out
}

/// `shade`: the shadow cards and lit items cast, `rgba(0, 0, 0, 0.06)`.
pub fn shade() -> Hsla {
    Hsla {
        h: 0.0,
        s: 0.0,
        l: 0.0,
        a: 0.06,
    }
}

/// `white`: `#fff`.
pub fn white() -> Hsla {
    c([0xFF, 0xFF, 0xFF])
}

/// `selection`: the ground selected words stand on in a field, as macOS sets it.
pub fn selection() -> Hsla {
    c([0xB3, 0xD7, 0xFF])
}

/// `drop`: a shadow `y` down, `blur` soft and `spread` wide, in `color`.
pub fn drop(y: f32, blur: f32, spread: f32, color: Hsla) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset: false,
    }
}

/// `Han`: which convention a language draws Han in, each with its own faces; Simplified for a
/// language naming none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Han {
    Simplified,
    Traditional,
    Japanese,
    Korean,
}

impl Han {
    /// `of`: the convention `tag` names, its subtags compared from the first.
    pub fn of(tag: &str) -> Han {
        let tag = tag.trim().to_ascii_lowercase();
        let under = |range: &str| tag == range || tag.starts_with(&format!("{range}-"));
        if under("zh-hant") {
            Han::Traditional
        } else if under("ja") {
            Han::Japanese
        } else if under("ko") {
            Han::Korean
        } else {
            Han::Simplified
        }
    }

    /// `sans_stack`: the faces after the system face.
    pub fn sans_stack(self) -> &'static [&'static str] {
        match self {
            Han::Simplified => &["Helvetica Neue", "PingFang SC"],
            Han::Traditional => &["Helvetica Neue", "PingFang TC"],
            Han::Japanese => &[
                "Helvetica Neue",
                "Hiragino Sans",
                "Hiragino Kaku Gothic ProN",
            ],
            Han::Korean => &["Helvetica Neue", "Apple SD Gothic Neo"],
        }
    }

    /// `serif_stack`: the faces after New York.
    pub fn serif_stack(self) -> &'static [&'static str] {
        match self {
            Han::Simplified => &["Iowan Old Style", "Charter", "Georgia", "Songti SC"],
            Han::Traditional => &["Iowan Old Style", "Charter", "Georgia", "Songti TC"],
            Han::Japanese => &[
                "Iowan Old Style",
                "Charter",
                "Georgia",
                "Hiragino Mincho ProN",
            ],
            Han::Korean => &["Iowan Old Style", "Charter", "Georgia", "AppleMyungjo"],
        }
    }
}

/// `SANS`: the system face.
pub const SANS: &str = ".SystemUIFont";

/// `SERIF`: New York, the system's serif design, `ui-serif` in WebKit.
pub const SERIF: &str = ".AppleSystemUIFontSerif";

/// `MONO`: SF Mono, the system's monospaced design, `ui-monospace` in WebKit.
pub const MONO: &str = ".AppleSystemUIFontMonospaced";

/// `Face`: a stack's first family and the ones after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    Sans,
    Serif,
}

/// `LINE`: the body's line height, per px of text.
pub const LINE: f32 = 1.45;

impl Face {
    /// `baseline`: how far under its line's top text `size` px in the face stands at [`LINE`],
    /// the first family's ascent and descent centred in the line as CSS centres them.
    pub fn baseline(self, size: f32) -> f32 {
        let (ascent, descent) = match self {
            Face::Sans => (0.9668, 0.2109),
            Face::Serif => (0.9521, 0.2412),
        };
        (LINE - ascent - descent) * size / 2.0 + ascent * size
    }

    /// `stack`: the face's first family, and the ones after it under the Han convention of `tag`.
    fn stack(self, tag: &str) -> (&'static str, FontFallbacks) {
        let han = Han::of(tag);
        let (family, rest) = match self {
            Face::Sans => (SANS, han.sans_stack()),
            Face::Serif => (SERIF, han.serif_stack()),
        };
        let rest = rest.iter().map(|f| f.to_string()).collect();
        (family, FontFallbacks::from_fonts(rest))
    }

    /// `font`: the face's stack under `tag` at `weight`, as a shaped run takes it.
    pub fn font(self, tag: &str, weight: FontWeight) -> Font {
        let (family, rest) = self.stack(tag);
        Font {
            weight,
            fallbacks: Some(rest),
            ..gpui::font(family)
        }
    }
}

/// `sink`: how far sans text `size` px stands under sans text `over` px on one baseline.
pub fn sink(size: f32, over: f32) -> Pixels {
    px(Face::Sans.baseline(over) - Face::Sans.baseline(size))
}

/// `boxed_baseline`: how far under a box's top its sans text `size` px stands, `pad` px of
/// padding and a 1 px border over it.
pub fn boxed_baseline(size: f32, pad: f32) -> f32 {
    1. + pad + Face::Sans.baseline(size)
}

/// `boxed_height`: that box's height, as much padding and border under the text.
pub fn boxed_height(size: f32, pad: f32) -> f32 {
    2. * (1. + pad) + size * LINE
}

/// `beside_title`: how far under a [`head`]'s top what stands at its right starts, on the
/// `title`'s baseline, its own baseline `baseline` px under its top.
pub fn beside_title(baseline: f32) -> Pixels {
    px(Face::Serif.baseline(32.) - baseline)
}

/// `face`: `of` set in `face` under the Han convention of `tag`.
pub fn face<E: Styled>(of: E, face: Face, tag: &str) -> E {
    let (family, rest) = face.stack(tag);
    let mut of = of.font_family(family);
    of.text_style().font_fallbacks = Some(rest);
    of
}

/// `sans`: `of` set in the sans stack of `tag`.
pub fn sans<E: Styled>(of: E, tag: &str) -> E {
    face(of, Face::Sans, tag)
}

/// `serif`: `of` set in the serif stack of `tag`.
pub fn serif<E: Styled>(of: E, tag: &str) -> E {
    face(of, Face::Serif, tag)
}

/// `tagged`: `of` in the sans stack of `tag` where it names a language.
pub fn tagged<E: Styled>(of: E, tag: &str) -> E {
    match tag.is_empty() {
        true => of,
        false => sans(of, tag),
    }
}

/// `body`: the window's ground: paper, ink, 14 px at 1.45.
pub fn body(look: &Look, tag: &str) -> Div {
    sans(div(), tag)
        .bg(c(look.paper))
        .text_color(c(look.ink))
        .text_size(px(14.))
        .line_height(relative(1.45))
}

pub const SEMIBOLD: FontWeight = FontWeight::SEMIBOLD;
pub const BOLD: FontWeight = FontWeight::BOLD;

/// `upper`: `text` set in capitals, as `text-transform: uppercase`.
pub fn upper(text: &str) -> SharedString {
    text.to_uppercase().into()
}

/// `card`: a white block on 18 px by 20 px, its corners 12 px round.
pub fn card(look: &Look) -> Div {
    div()
        .bg(c(look.card))
        .rounded(px(12.))
        .shadow(vec![
            drop(1., 2., 0., shade()),
            drop(0., 0., 1., c(look.edge)),
        ])
        .px(px(20.))
        .py(px(18.))
}

/// `section`: a page's section, 30 px under what is over it, its blocks' margins collapsing as the
/// page's do.
pub fn section() -> Div {
    div().mt(px(30.))
}

/// `section_head`: a section's heading, its name in small capitals at the left and `said` at the
/// right in faint words.
pub fn section_head(look: &Look, name: &str, said: Option<String>) -> Div {
    div()
        .flex()
        .justify_between()
        .mb(px(10.))
        .text_size(px(12.))
        .font_weight(SEMIBOLD)
        .text_color(c(look.soft))
        .child(upper(name))
        .when_some(said, |this, said| {
            this.child(
                div()
                    .min_w_0()
                    .font_weight(FontWeight::NORMAL)
                    .text_color(c(look.faint))
                    .child(said),
            )
        })
}

/// `lede`: the soft line under a page's head, its words wrapping in its width.
pub fn lede(look: &Look) -> Div {
    div()
        .text_color(c(look.soft))
        .mb(px(22.))
        .text_size(px(14.))
}

/// `sep`: the faint stop between two figures of a lede.
pub fn sep(look: &Look) -> Div {
    div().text_color(c(look.faint)).mx(px(7.)).child("·")
}

/// `strong`: a figure in ink.
pub fn strong(look: &Look, text: impl Into<SharedString>) -> Div {
    div()
        .text_color(c(look.ink))
        .font_weight(SEMIBOLD)
        .child(text.into())
}

/// `more`: a small soft note.
pub fn more(look: &Look) -> Div {
    div().text_size(px(12.)).text_color(c(look.soft))
}

/// `CHIP`: a chip's text size and the padding over its text.
pub const CHIP: (f32, f32) = (12., 4.);

/// `chip`: a pill ringed by a rule, lit in ink where `on`.
pub fn chip(look: &Look, on: bool) -> Div {
    let d = div()
        .min_w_0()
        .px(px(11.))
        .py(px(CHIP.1))
        .rounded(px(999.))
        .border_1()
        .text_size(px(CHIP.0))
        .line_height(relative(1.45));
    match on {
        true => d
            .bg(c(look.ink))
            .border_color(c(look.ink))
            .text_color(c(look.paper)),
        false => d
            .bg(c(look.card))
            .border_color(c(look.rule))
            .text_color(c(look.soft)),
    }
}

/// `chips`: a wrapping row of chips 6 px apart.
pub fn chips() -> Div {
    div().flex().flex_wrap().gap(px(6.))
}

/// `button`: white on the accent.
pub fn button(look: &Look) -> Div {
    div()
        .px(px(12.))
        .py(px(5.))
        .rounded(px(7.))
        .bg(c(look.accent))
        .text_color(white())
        .text_size(px(12.))
        .font_weight(SEMIBOLD)
        .line_height(relative(1.45))
        .whitespace_nowrap()
}

/// `act`: ink on a card ringed by a rule.
pub fn act(look: &Look) -> Div {
    div()
        .px(px(12.))
        .py(px(5.))
        .rounded(px(7.))
        .bg(c(look.card))
        .text_color(c(look.ink))
        .text_size(px(12.))
        .font_weight(SEMIBOLD)
        .line_height(relative(1.45))
        .shadow(vec![drop(0., 0., 1., c(look.rule))])
        .whitespace_nowrap()
}

/// `quiet`: a soft button with no ground.
pub fn quiet(look: &Look) -> Div {
    div()
        .px(px(10.))
        .py(px(6.))
        .rounded(px(7.))
        .text_color(c(look.soft))
        .text_size(px(13.))
}

/// `head`: the page's title and what stands at its right, set on its baseline by
/// [`beside_title`].
pub fn head() -> Div {
    div()
        .flex()
        .items_start()
        .justify_between()
        .gap(px(16.))
        .mb(px(4.))
}

/// `title`: the page's name in the serif at 32 px.
pub fn title(tag: &str, text: impl Into<SharedString>) -> Div {
    serif(div(), tag)
        .text_size(px(32.))
        .font_weight(SEMIBOLD)
        .line_height(relative(1.45))
        .child(text.into())
}

/// `bar`: a row spread to both ends, 14 px over and 24 px under.
pub fn bar() -> Div {
    div()
        .flex()
        .justify_between()
        .items_center()
        .mt(px(14.))
        .mb(px(24.))
        .gap(px(16.))
}

/// `nothing`: an empty element.
pub fn nothing() -> gpui::AnyElement {
    div().into_any_element()
}
