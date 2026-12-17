//! Scrollbars for the client's lists, which GPUI draws without one.
//!
//! A panel that scrolls takes `overflow_y_scrollbar()` from GPUI Component.
//! Lists are separate elements without children, so they get the wrappers
//! here: [`uniform`] for a `uniform_list` and [`variable`] for a `list`.
//! Each takes over the list's place in the layout and lays the scrollbar
//! over it, as the browser does beside the web client's overflowing lists.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::scroll::{ScrollableElement, ScrollbarHandle};
use gpui_kit::prelude::*;
use gpui_kit::*;

/// Width of GPUI's vertical track including its hover and drag area.
/// Keep edge-to-edge rows clear even before the list starts overflowing.
pub(crate) const GUTTER: Pixels = px(16.);

/// A `uniform_list` with a scrollbar. Give the handle the list already
/// tracks, if it has one; otherwise the wrapper keeps one of its own.
#[track_caller]
pub(crate) fn uniform(list: UniformList, handle: Option<&UniformListScrollHandle>) -> Uniform {
    Uniform {
        id: ElementId::CodeLocation(*std::panic::Location::caller()),
        list,
        gutter: false,
        handle: handle.cloned(),
    }
}

/// A panel that scrolls itself (`overflow_y_scroll`) with a scrollbar. For
/// panels whose border, corners or scroll handle must stay on the scrolling
/// element, which `overflow_y_scrollbar()` would move into its content.
#[track_caller]
pub(crate) fn panel(panel: Stateful<Div>, handle: Option<&ScrollHandle>) -> Panel {
    Panel {
        id: ElementId::CodeLocation(*std::panic::Location::caller()),
        panel,
        handle: handle.cloned(),
    }
}

#[derive(IntoElement)]
pub(crate) struct Panel {
    id: ElementId,
    panel: Stateful<Div>,
    handle: Option<ScrollHandle>,
}

// The panel stays the element callers build on: children, styles and
// listeners added to the wrapper go to it.
impl ParentElement for Panel {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.panel.extend(elements)
    }
}

impl Styled for Panel {
    fn style(&mut self) -> &mut StyleRefinement {
        self.panel.style()
    }
}

impl InteractiveElement for Panel {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.panel.interactivity()
    }
}

impl StatefulInteractiveElement for Panel {}

impl RenderOnce for Panel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle = self.handle.unwrap_or_else(|| {
            window
                .use_keyed_state(self.id.clone(), cx, |_, _| ScrollHandle::default())
                .read(cx)
                .clone()
        });
        let panel = self.panel.track_scroll(&handle);
        Framed::new(self.id, panel, handle)
    }
}

/// A list that measures all rows on layout. Use GPUI's pixel offsets directly
/// so the thumb stays the same size as rows of different heights pass by.
#[track_caller]
pub(crate) fn measured(state: ListState, list: List) -> Framed<List, ListState> {
    Framed::new(
        ElementId::CodeLocation(*std::panic::Location::caller()),
        list,
        state,
    )
}

/// A `list` with a scrollbar sized by [`ListScrollbar`].
#[track_caller]
pub(crate) fn variable(state: ListState, list: List) -> Framed<List, ListScrollbar> {
    Framed::new(
        ElementId::CodeLocation(*std::panic::Location::caller()),
        list,
        ListScrollbar::new(state),
    )
}

#[derive(IntoElement)]
pub(crate) struct Uniform {
    id: ElementId,
    list: UniformList,
    gutter: bool,
    handle: Option<UniformListScrollHandle>,
}

impl Uniform {
    pub(crate) fn with_gutter(mut self) -> Self {
        self.gutter = true;
        self
    }
}

impl RenderOnce for Uniform {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle = self.handle.unwrap_or_else(|| {
            window
                .use_keyed_state(self.id.clone(), cx, |_, _| UniformListScrollHandle::new())
                .read(cx)
                .clone()
        });
        let list = self.list.track_scroll(&handle);
        let mut frame = Framed::new(self.id, list, handle);
        frame.gutter = self.gutter;
        frame
    }
}

impl<E, H> Styled for Framed<E, H>
where
    E: Styled + IntoElement + 'static,
    H: ScrollbarHandle + Clone,
{
    /// The list's own style: the frame takes its size from it when drawn.
    fn style(&mut self) -> &mut StyleRefinement {
        self.element.style()
    }
}

/// The element in a frame that takes its size and place in the layout,
/// with the scrollbar over the frame.
#[derive(IntoElement)]
pub(crate) struct Framed<E, H>
where
    E: Styled + IntoElement + 'static,
    H: ScrollbarHandle + Clone,
{
    id: ElementId,
    element: E,
    handle: H,
    gutter: bool,
}

impl<E: Styled + IntoElement + 'static, H: ScrollbarHandle + Clone> Framed<E, H> {
    fn new(id: ElementId, element: E, handle: H) -> Self {
        Self {
            id,
            element,
            handle,
            gutter: false,
        }
    }

    pub(crate) fn with_gutter(mut self) -> Self {
        self.gutter = true;
        self
    }
}

/// Extract layout, positioning and shadow styles from a wrapped scrolling
/// element onto its outer frame, keeping `Relative` as the default positioning
/// so the overlay scrollbar anchors to the frame without clobbering `Absolute`.
fn lift_frame_style(style: &mut StyleRefinement) -> StyleRefinement {
    let outer = StyleRefinement {
        size: style.size.clone(),
        min_size: style.min_size.clone(),
        max_size: style.max_size.clone(),
        flex_grow: style.flex_grow,
        flex_shrink: style.flex_shrink,
        flex_basis: style.flex_basis,
        align_self: style.align_self,
        position: style.position,
        inset: style.inset.clone(),
        margin: style.margin.clone(),
        box_shadow: style.box_shadow.take(),
        corner_radii: style.corner_radii.clone(),
        ..Default::default()
    };
    // The element fills the frame, which now holds its size and place.
    style.max_size = Default::default();
    style.flex_basis = None;
    style.position = None;
    style.inset = Default::default();
    style.margin = Default::default();
    outer
}

impl<E: Styled + IntoElement + 'static, H: ScrollbarHandle + Clone> RenderOnce for Framed<E, H> {
    fn render(mut self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let outer = lift_frame_style(self.element.style());
        let element = self.element.flex_1().min_h_0().w_full();
        let mut frame = div().id(self.id).relative();
        frame.style().refine(&outer);
        frame
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_hidden()
            .when(self.gutter, |frame| frame.pr(GUTTER))
            .child(element)
            .vertical_scrollbar(&self.handle)
    }
}

/// Used until a row has been laid out: one line of 13 px text with its padding.
const FALLBACK_ROW_HEIGHT: f32 = 24.0;

/// A `ListState`'s scrollbar.
///
/// GPUI's `ListState` reports only the rows it has laid out, and counts
/// every other row as zero pixels tall. In a chat log of a thousand messages
/// it has laid out the forty on screen, so the thumb it implies fills nearly
/// the whole track. Measuring every row instead would lay out the whole list
/// again on each width change. This handle estimates the list's height from
/// the rows on screen and places the thumb by row index: where in the list the
/// view is, and how much list there is.
#[derive(Clone)]
pub(crate) struct ListScrollbar {
    log: ListState,
    /// The average row height last seen, held still while the thumb is dragged
    /// so the thumb does not slide away from the pointer as rows of other
    /// heights come into view.
    row_height: Rc<Cell<f32>>,
    dragging: Rc<Cell<bool>>,
}

impl ListScrollbar {
    pub(crate) fn new(log: ListState) -> Self {
        Self {
            log,
            row_height: Rc::new(Cell::new(FALLBACK_ROW_HEIGHT)),
            dragging: Rc::new(Cell::new(false)),
        }
    }

    /// The average height of the rows on screen, or the last one seen.
    fn row_height(&self) -> f32 {
        if self.dragging.get() {
            return self.row_height.get();
        }
        let viewport = self.log.viewport_bounds();
        let first = self.log.logical_scroll_top().item_ix;
        let (mut rows, mut height) = (0u32, 0.0f32);
        for ix in first..self.log.item_count() {
            let Some(bounds) = self.log.bounds_for_item(ix) else {
                break;
            };
            rows += 1;
            height += f32::from(bounds.size.height);
            if bounds.top() > viewport.bottom() {
                break;
            }
        }
        if rows > 0 && height > 0.0 {
            self.row_height.set(height / rows as f32);
        }
        self.row_height.get()
    }

    fn scroll_range(&self, row: f32) -> f32 {
        let viewport = f32::from(self.log.viewport_bounds().size.height);
        (row * self.log.item_count() as f32 - viewport).max(0.0)
    }
}

impl ScrollbarHandle for ListScrollbar {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.log.viewport_bounds()
    }

    fn offset(&self) -> Point<Pixels> {
        let row = self.row_height();
        let range = self.scroll_range(row);
        let top = self.log.logical_scroll_top();
        let at = if self.log.is_following_tail() {
            range
        } else {
            (top.item_ix as f32 * row + f32::from(top.offset_in_item)).min(range)
        };
        point(px(0.), px(-at))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        let row = self.row_height().max(1.0);
        let range = self.scroll_range(row);
        let at = (-f32::from(offset.y)).clamp(0.0, range);
        if range > 0.0 && at >= range - 0.5 {
            self.log.set_follow_mode(FollowMode::Tail);
            return;
        }
        // Whole rows: an offset into a row shorter than the average would
        // point past its end.
        self.log.scroll_to(ListOffset {
            item_ix: (at / row) as usize,
            offset_in_item: px(0.),
        });
    }

    fn content_size(&self) -> Size<Pixels> {
        let viewport = self.log.viewport_bounds().size;
        let row = self.row_height();
        size(viewport.width, px(self.scroll_range(row)) + viewport.height)
    }

    fn start_drag(&self) {
        self.dragging.set(true);
    }

    fn end_drag(&self) {
        self.dragging.set(false);
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{div, hsla, point, px, BoxShadow, Position, Refineable, Styled};

    use super::lift_frame_style;

    #[test]
    fn framed_panel_preserves_absolute_position_and_lifts_shadow() {
        let mut inner = div()
            .absolute()
            .top(px(24.))
            .right(px(40.))
            .w(px(460.))
            .max_h(px(320.))
            .shadow(vec![BoxShadow {
                color: hsla(0., 0., 0., 0.3),
                offset: point(px(0.), px(4.)),
                blur_radius: px(12.),
                spread_radius: px(0.),
                inset: false,
            }]);
        let outer = lift_frame_style(inner.style());

        let mut frame = div().relative();
        frame.style().refine(&outer);

        assert_eq!(frame.style().position, Some(Position::Absolute));
        assert_eq!(frame.style().inset.top, Some(px(24.).into()));
        assert_eq!(frame.style().inset.right, Some(px(40.).into()));
        assert!(frame.style().box_shadow.is_some());
        assert_eq!(inner.style().position, None);
        assert_eq!(inner.style().inset.top, None);
        assert!(inner.style().box_shadow.is_none());
    }

    #[test]
    fn framed_panel_defaults_to_relative_when_unpositioned() {
        let mut inner = div().w(px(300.)).max_h(px(200.));
        let outer = lift_frame_style(inner.style());

        let mut frame = div().relative();
        frame.style().refine(&outer);

        assert_eq!(frame.style().position, Some(Position::Relative));
    }
}
