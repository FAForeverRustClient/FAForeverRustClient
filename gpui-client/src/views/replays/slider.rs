//! Range and single-value sliders styled like the web client's `RangeSlider`
//! (`range-slider.css`): 4 px rounded rail, accent fill, and 10 px solid thumb
//! dots inside a 14 px surface cutout (avoiding GPUI's border-over-background
//! halo artifact).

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

impl ReplaySlider {
    pub(crate) fn single(state: Entity<SliderState>, label: String) -> UiSlider {
        UiSlider {
            state,
            label,
            unbounded: false,
            disabled: false,
            height: px(24.),
        }
    }
}

#[derive(IntoElement)]
pub(crate) struct UiSlider {
    pub state: Entity<SliderState>,
    pub label: String,
    pub unbounded: bool,
    pub disabled: bool,
    pub height: Pixels,
}

impl UiSlider {
    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub(crate) fn height(mut self, height: Pixels) -> Self {
        self.height = height;
        self
    }
}

impl RenderOnce for ReplaySlider {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        UiSlider {
            state: self.state,
            label: self.label,
            unbounded: self.unbounded,
            disabled: false,
            height: px(34.),
        }
    }
}

impl RenderOnce for UiSlider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = tokens(cx);
        let rail = colors.border_strong;
        let fill = colors.accent;
        let cutout = colors.surface;
        let state = self.state.read(cx);
        let is_range = state.value().is_range();
        let range = state.percentage();
        let thumb_color = if self.unbounded || self.disabled {
            colors.muted
        } else {
            fill
        };
        let focus = window
            .use_keyed_state(
                ("replay-slider-focus", self.state.entity_id()),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let focused = focus.is_focused(window);
        // Nest a 10 px solid dot inside a 14 px surface-coloured circle rather
        // than stroking a 2 px border over a bright fill, which leaks an outer
        // anti-aliased fringe in GPUI's quad shader.
        let thumb = |position, start| {
            SliderThumb::new(&self.state)
                .start(start)
                .disabled(self.disabled)
                .absolute()
                .left(relative(position))
                .ml(px(-7.))
                .top(px(-5.))
                .size(px(14.))
                .rounded_full()
                .bg(cutout)
                .flex()
                .items_center()
                .justify_center()
                .when(!self.disabled, |thumb| thumb.cursor_grab())
                .child(div().size(px(10.)).rounded_full().bg(thumb_color))
                .when(focused && !start && !self.disabled, |thumb| {
                    thumb.child(
                        div()
                            .absolute()
                            .top(px(-4.))
                            .right(px(-4.))
                            .bottom(px(-4.))
                            .left(px(-4.))
                            .rounded_full()
                            .border_2()
                            .border_color(fill),
                    )
                })
        };
        Slider::new(&self.state)
            .disabled(self.disabled)
            .when(!self.disabled || focused, |slider| {
                slider.track_focus(&focus.tab_stop(!self.disabled))
            })
            .accessibility_label(self.label)
            .w_full()
            .when(self.disabled, |slider| slider.opacity(0.5))
            .child(
                SliderTrack::new(&self.state)
                    .disabled(self.disabled)
                    .w_full()
                    .h(self.height)
                    // Keep the 14 px thumbs inside the track bounds at 0% and
                    // 100%, matching native `<input type="range">` geometry.
                    .px(px(7.))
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
                                        .left(relative(if is_range { range.start } else { 0. }))
                                        .right(relative(1. - range.end))
                                        .h_full()
                                        .rounded_full()
                                        .bg(fill),
                                )
                            })
                            .when(is_range, |track| track.child(thumb(range.start, true)))
                            .child(thumb(range.end, false)),
                    ),
            )
    }
}
