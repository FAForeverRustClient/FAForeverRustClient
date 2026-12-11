//! Replay range controls use the same rail, fill, and thumb sizes as the web vault.

use gpui_kit::base::slider::{Slider, SliderIndicator, SliderState, SliderThumb, SliderTrack};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::theme::tokens;

#[derive(IntoElement)]
pub(crate) struct ReplaySlider {
    pub state: Entity<SliderState>,
    pub label: String,
    pub unbounded: bool,
}

impl RenderOnce for ReplaySlider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = tokens(cx);
        let rail = colors.border_strong;
        let fill = colors.accent;
        let border = colors.surface;
        let thumb_color = if self.unbounded { colors.muted } else { fill };
        let range = self.state.read(cx).percentage();
        let focus = window
            .use_keyed_state(
                ("replay-slider-focus", self.state.entity_id()),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let focused = focus.is_focused(window);
        let thumb = |position, start| {
            SliderThumb::new(&self.state)
                .start(start)
                .absolute()
                .left(relative(position))
                .ml(px(-7.))
                .top(px(-5.))
                .size(px(14.))
                .rounded_full()
                .border_2()
                .border_color(border)
                .bg(thumb_color)
                .cursor_grab()
                .when(focused && !start, |thumb| {
                    thumb.child(
                        div()
                            .absolute()
                            .top(px(-5.))
                            .right(px(-5.))
                            .bottom(px(-5.))
                            .left(px(-5.))
                            .rounded_full()
                            .border_2()
                            .border_color(fill),
                    )
                })
        };
        Slider::new(&self.state)
            .track_focus(&focus.tab_stop(true))
            .accessibility_label(self.label)
            .w_full()
            .child(
                SliderTrack::new(&self.state)
                    .w_full()
                    .h(px(34.))
                    .flex()
                    .items_center()
                    .child(
                        SliderIndicator::new(&self.state)
                            .relative()
                            .w_full()
                            .h(px(4.))
                            .rounded_full()
                            .bg(rail)
                            .when(!self.unbounded, |track| {
                                track.child(
                                    div()
                                        .absolute()
                                        .left(relative(range.start))
                                        .right(relative(1. - range.end))
                                        .h_full()
                                        .rounded_full()
                                        .bg(fill),
                                )
                            })
                            .child(thumb(range.start, true))
                            .child(thumb(range.end, false)),
                    ),
            )
    }
}
