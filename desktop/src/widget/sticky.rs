//! `sticky`: an element held in view as `position: sticky` holds it: `top` under the top of the
//! area the page clips it to, never past the foot of the box it stands in.

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Refineable as _, Style, StyleRefinement, Styled, Window, point, px,
};

/// `Sticky`: `child` at the top of the box this element fills, moved down to stay `top` under
/// the clipped area's top while the box reaches that far.
pub struct Sticky {
    child: AnyElement,
    top: Pixels,
    style: StyleRefinement,
}

impl Sticky {
    pub fn new(child: impl IntoElement, top: Pixels) -> Self {
        Self {
            child: child.into_any_element(),
            top,
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for Sticky {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl Element for Sticky {
    type RequestLayoutState = LayoutId;
    type PrepaintState = ();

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
        let child = self.child.request_layout(window, cx);
        let mut style = Style::default();
        style.refine(&self.style);
        (window.request_layout(style, [child], cx), child)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let laid = window.layout_bounds(*child);
        let view = window.content_mask().bounds;
        let room = (bounds.bottom() - laid.bottom()).max(px(0.));
        let shift = (view.top() + self.top - laid.top()).max(px(0.)).min(room);
        window.with_element_offset(point(px(0.), shift), |window| {
            self.child.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}
