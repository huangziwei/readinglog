//! `plot`: a chart drawn as an SVG is: rects, lines and texts painted in order on one canvas, each
//! text on its baseline and anchor; over them the parts the pointer lands on, each stating its
//! tip and taking its act, the topmost one answering.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Corners, Edges, ElementId, FontWeight, Hsla, InteractiveElement,
    IntoElement, MouseMoveEvent, ParentElement, Pixels, SharedString, StatefulInteractiveElement,
    Styled, TextRun, Window, canvas, div, fill, point, px, quad, size, svg, transparent_black,
};

use super::Act;
use super::act::Ui;
use super::style::Face;

/// `Anchor`: where a text stands on its `x`, as `text-anchor` puts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

enum Kind {
    Rect {
        bounds: [f32; 4],
        fill: Option<Hsla>,
        stroke: Option<(Hsla, f32)>,
        radius: f32,
    },
    Text {
        x: f32,
        y: f32,
        px: f32,
        anchor: Anchor,
        color: Hsla,
        weight: FontWeight,
        text: SharedString,
        lang: String,
    },
    Slash {
        x: f32,
        y: f32,
        color: Hsla,
    },
}

/// `Part`: one part of a chart: what it paints, the tip it states, the act of the link it stands
/// in, and whether the pointer lands on it.
pub struct Part {
    kind: Kind,
    tip: Option<SharedString>,
    act: Option<Act>,
    target: bool,
}

impl Part {
    /// `tip`: the part states `tip` under the pointer.
    pub fn tip(&mut self, tip: impl Into<SharedString>) -> &mut Self {
        self.tip = Some(tip.into());
        self
    }

    /// `silent`: the pointer passes through the part, as `pointer-events="none"` lets it.
    pub fn silent(&mut self) -> &mut Self {
        self.target = false;
        self
    }

    /// `area`: where the pointer lands on the part: a rect's own box, its outline's outer edge
    /// where it has one, a text's run as [`wide`] reckons it.
    fn area(&self) -> [f32; 4] {
        match &self.kind {
            Kind::Rect {
                bounds: [x, y, w, h],
                stroke,
                ..
            } => match stroke {
                Some((_, width)) => [x - width / 2.0, y - width / 2.0, w + width, h + width],
                None => [*x, *y, *w, *h],
            },
            Kind::Text {
                x,
                y,
                px,
                anchor,
                text,
                ..
            } => {
                let w = wide(text, *px);
                let left = match anchor {
                    Anchor::Start => *x,
                    Anchor::Middle => x - w / 2.0,
                    Anchor::End => x - w,
                };
                [left, y - px * 0.8, w, px * 1.05]
            }
            Kind::Slash { x, y, .. } => [*x, y - 9.0, 10.0, 9.0],
        }
    }
}

/// `char_wide`: how wide `c` sets at `px`: a Han or kana character a full `px`, a space or a stop
/// three tenths of it, any other six tenths.
pub fn char_wide(c: char, px: f32) -> f32 {
    match c {
        ' ' | '.' | ',' | ':' => px * 0.3,
        c if c as u32 >= 0x2E80 => px,
        _ => px * 0.6,
    }
}

/// `wide`: how wide `text` sets at `px`, by [`char_wide`].
pub fn wide(text: &str, px: f32) -> f32 {
    text.chars().map(|c| char_wide(c, px)).sum()
}

/// `Plot`: a chart `width` by `height`, drawn in the order its parts are added.
pub struct Plot {
    width: f32,
    height: f32,
    lang: String,
    parts: Vec<Part>,
    link: Option<Act>,
}

impl Plot {
    /// `new`: an empty chart, its texts in the sans stack of `lang`, as `svg text` sets them.
    pub fn new(width: f32, height: f32, lang: &str) -> Self {
        Self {
            width,
            height,
            lang: lang.to_string(),
            parts: Vec::new(),
            link: None,
        }
    }

    /// `link`: the parts added from here stand in a link taking `act`, none for `None`.
    pub fn link(&mut self, act: Option<Act>) {
        self.link = act;
    }

    fn push(&mut self, kind: Kind, target: bool) -> &mut Part {
        let act = self.link.clone();
        self.parts.push(Part {
            kind,
            tip: None,
            act,
            target,
        });
        self.parts.last_mut().expect("a part was just pushed")
    }

    /// `rect`: a rect `x`, `y`, `w`, `h` in `fill`, its corners `radius` round.
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, fill: Hsla, radius: f32) -> &mut Part {
        self.push(
            Kind::Rect {
                bounds: [x, y, w, h],
                fill: Some(fill),
                stroke: None,
                radius,
            },
            true,
        )
    }

    /// `framed`: a rect whose outline `width` wide straddles its edge, as SVG strokes one; `fill`
    /// inside it where given, the pointer passing through where none is.
    #[allow(clippy::too_many_arguments)]
    pub fn framed(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fill: Option<Hsla>,
        stroke: Hsla,
        width: f32,
        radius: f32,
    ) -> &mut Part {
        let target = fill.is_some();
        self.push(
            Kind::Rect {
                bounds: [x, y, w, h],
                fill,
                stroke: Some((stroke, width)),
                radius,
            },
            target,
        )
    }

    /// `line`: a line from `x1`, `y1` to `x2`, `y2`, level or upright, 1 px wide centred on it.
    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, color: Hsla) -> &mut Part {
        let (x, y) = (x1.min(x2), y1.min(y2));
        let (w, h) = ((x2 - x1).abs(), (y2 - y1).abs());
        let bounds = match w >= h {
            true => [x, y - 0.5, w, 1.0],
            false => [x - 0.5, y, 1.0, h],
        };
        self.push(
            Kind::Rect {
                bounds,
                fill: Some(color),
                stroke: None,
                radius: 0.0,
            },
            true,
        )
    }

    /// `text`: `text` at `px` with its baseline at `y`, standing on `x` as `anchor` says.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        x: f32,
        y: f32,
        px: f32,
        anchor: Anchor,
        color: Hsla,
        weight: FontWeight,
        text: impl Into<SharedString>,
    ) -> &mut Part {
        let lang = self.lang.clone();
        self.text_in(x, y, px, anchor, color, weight, text, &lang)
    }

    /// `text_in`: [`Plot::text`] in the sans stack of `lang`, as an `xml:lang` sets it.
    #[allow(clippy::too_many_arguments)]
    pub fn text_in(
        &mut self,
        x: f32,
        y: f32,
        px: f32,
        anchor: Anchor,
        color: Hsla,
        weight: FontWeight,
        text: impl Into<SharedString>,
        lang: &str,
    ) -> &mut Part {
        self.push(
            Kind::Text {
                x,
                y,
                px,
                anchor,
                color,
                weight,
                text: text.into(),
                lang: lang.to_string(),
            },
            true,
        )
    }

    /// `slashes`: two strokes 1.5 px wide, each `l4,-9`, the first opening at `x` on the baseline
    /// `y` and the second 6 px on.
    pub fn slashes(&mut self, x: f32, y: f32, color: Hsla) -> &mut Part {
        self.push(Kind::Slash { x, y, color }, true)
    }

    /// `boxes`: the box of each rect, in the order they were added.
    #[cfg(test)]
    pub fn boxes(&self) -> Vec<[f32; 4]> {
        let of = |part: &Part| match part.kind {
            Kind::Rect { bounds, .. } => Some(bounds),
            _ => None,
        };
        self.parts.iter().filter_map(of).collect()
    }

    /// `texts`: where each text stands as [`wide`] reckons it, in the order they were added.
    #[cfg(test)]
    pub fn texts(&self) -> Vec<[f32; 4]> {
        let text = |part: &&Part| matches!(part.kind, Kind::Text { .. });
        self.parts.iter().filter(text).map(Part::area).collect()
    }

    /// `draw`: the chart as an element `id` names, its parts answering the pointer through `ui`.
    pub fn draw(self, id: impl Into<ElementId>, ui: &Ui) -> AnyElement {
        let Plot {
            width,
            height,
            lang,
            parts,
            ..
        } = self;
        let tips = parts.iter().any(|part| part.tip.is_some());
        let acts = parts.iter().any(|part| part.act.is_some());
        let areas: Vec<AnyElement> = match tips || acts {
            false => Vec::new(),
            true => parts
                .iter()
                .enumerate()
                .filter(|(_, part)| part.target)
                .map(|(nth, part)| {
                    let [x, y, w, h] = part.area();
                    let mut area = div()
                        .id(("part", nth))
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(w.max(0.0)))
                        .h(px(h.max(0.0)));
                    area = match &part.act {
                        Some(act) => ui.on(area, act.clone()),
                        None if acts => area
                            .cursor_default()
                            .on_click(|_, _, cx| cx.stop_propagation()),
                        None => area,
                    };
                    if tips {
                        let said = part.tip.clone();
                        let ui = ui.clone();
                        area = area.on_mouse_move(move |event: &MouseMoveEvent, window, cx| {
                            ui.tell_tip(said.clone(), event.position, window, cx);
                            cx.stop_propagation();
                        });
                    }
                    area.into_any_element()
                })
                .collect(),
        };
        let slashes: Vec<AnyElement> = parts
            .iter()
            .filter_map(|part| match part.kind {
                Kind::Slash { x, y, color } => Some(
                    svg()
                        .path(SLASHES)
                        .absolute()
                        .left(px(x))
                        .top(px(y - 9.0))
                        .w(px(10.0))
                        .h(px(9.0))
                        .text_color(color)
                        .into_any_element(),
                ),
                _ => None,
            })
            .collect();
        let parts = Rc::new(parts);
        let painted = {
            let shaping = parts.clone();
            canvas(
                move |_, window, _| {
                    shaping
                        .iter()
                        .map(|part| match &part.kind {
                            Kind::Text {
                                px: size,
                                weight,
                                text,
                                color,
                                lang: tag,
                                ..
                            } => {
                                let tag = match tag.is_empty() {
                                    true => lang.as_str(),
                                    false => tag.as_str(),
                                };
                                let run = TextRun {
                                    len: text.len(),
                                    font: Face::Sans.font(tag, *weight),
                                    color: *color,
                                    background_color: None,
                                    underline: None,
                                    strikethrough: None,
                                };
                                Some(window.text_system().shape_line(
                                    text.clone(),
                                    px(*size),
                                    &[run],
                                    None,
                                ))
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                },
                move |bounds: Bounds<Pixels>, lines, window: &mut Window, cx: &mut App| {
                    let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
                    for (part, line) in parts.iter().zip(lines) {
                        match (&part.kind, line) {
                            (
                                Kind::Rect {
                                    bounds: [x, y, w, h],
                                    fill: inside,
                                    stroke,
                                    radius,
                                },
                                _,
                            ) => {
                                let (mut x, mut y, mut w, mut h, mut r) = (*x, *y, *w, *h, *radius);
                                let mut edge = None;
                                if let Some((color, width)) = stroke {
                                    x -= width / 2.0;
                                    y -= width / 2.0;
                                    w += width;
                                    h += width;
                                    r += width / 2.0;
                                    edge = Some((*color, *width));
                                }
                                let clear = inside.is_none_or(|c| c.a == 0.0);
                                if w <= 0.0 || h <= 0.0 || (clear && edge.is_none()) {
                                    continue;
                                }
                                let area = Bounds::new(at(x, y), size(px(w), px(h)));
                                let ground = inside.unwrap_or(transparent_black());
                                match edge {
                                    None => {
                                        window.paint_quad(fill(area, ground).corner_radii(px(r)))
                                    }
                                    Some((color, width)) => window.paint_quad(quad(
                                        area,
                                        Corners::all(px(r)),
                                        ground,
                                        Edges::all(px(width)),
                                        color,
                                        Default::default(),
                                    )),
                                }
                            }
                            (Kind::Text { x, y, anchor, .. }, Some(line)) => {
                                let w = f32::from(line.width());
                                let left = match anchor {
                                    Anchor::Start => *x,
                                    Anchor::Middle => x - w / 2.0,
                                    Anchor::End => x - w,
                                };
                                let tall = line.ascent + line.descent;
                                let origin = at(left, *y) - point(px(0.), line.ascent);
                                let _ = line.paint(
                                    origin,
                                    tall,
                                    gpui::TextAlign::Left,
                                    None,
                                    window,
                                    cx,
                                );
                            }
                            _ => {}
                        }
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .w(px(width))
            .h(px(height))
        };
        div()
            .id(id)
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .child(painted)
            .children(slashes)
            .children(areas)
            .into_any_element()
    }
}

/// `SLASHES`: the picture [`Plot::slashes`] draws, served by the window's assets.
pub const SLASHES: &str = "slashes.svg";

/// `SLASHES_SVG`: the two strokes of [`SLASHES`] in a 10 by 9 box.
pub const SLASHES_SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 9\" \
     width=\"10\" height=\"9\"><path d=\"M0,9 l4,-9 M6,9 l4,-9\" stroke=\"#000\" \
     stroke-width=\"1.5\" fill=\"none\"/></svg>";
