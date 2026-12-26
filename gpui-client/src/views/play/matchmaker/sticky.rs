//! `position: sticky; bottom: 0`: an element that stays at the bottom of the
//! area that scrolls it while its own place is further down.

use gpui_kit::*;

pub(super) fn sticky_bottom(child: impl IntoElement) -> Sticky {
    Sticky(child.into_any_element())
}

pub(super) struct Sticky(AnyElement);

impl Element for Sticky {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let child = self.0.request_layout(window, cx);
        // Over the section's own 20 px of padding on three sides.
        let mut style = Style::default();
        style.margin.left = px(-20.).into();
        style.margin.right = px(-20.).into();
        style.margin.bottom = px(-20.).into();
        style.flex_shrink = 0.;
        (window.request_layout(style, [child], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let below = bounds.bottom() - window.content_mask().bounds.bottom();
        window.with_element_offset(point(px(0.), -below.max(px(0.))), |window| {
            self.0.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.0.paint(window, cx);
    }
}
