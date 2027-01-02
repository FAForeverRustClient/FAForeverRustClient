//! Range and single-value sliders styled like the web client's `RangeSlider`
//! (`range-slider.css`): 4 px rounded rail, accent fill, and 10 px solid thumb
//! dots inside a 14 px surface cutout (avoiding GPUI's border-over-background
//! halo artifact).

use gpui_kit::base::slider::{Slider, SliderIndicator, SliderState, SliderThumb, SliderTrack};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderValue};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args};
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
            native: true,
            framed: false,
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
    /// Drawn as the browser draws its own `<input type="range">`, which the
    /// web client leaves alone wherever there is one value: a thicker rail and
    /// a solid thumb.
    pub native: bool,
    /// Lies in a field's box rather than on the panel.
    pub framed: bool,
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
            native: false,
            framed: false,
        }
    }
}

impl RenderOnce for UiSlider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let rail = colors.border_strong;
        let fill = colors.accent;
        let cutout = if self.framed {
            colors.bg
        } else {
            colors.surface
        };
        let native = self.native;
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
                .ml(if native { px(-16. * position) } else { px(-7.) })
                .top(px(-5.))
                .size(px(if native { 16. } else { 14. }))
                .rounded_full()
                .bg(if native { thumb_color } else { cutout })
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
                    .px(px(if native { 1. } else { 7. }))
                    .flex()
                    .items_center()
                    .child(
                        SliderIndicator::new(&self.state)
                            .relative()
                            .w_full()
                            .h(px(if native { 8. } else { 4. }))
                            .rounded_full()
                            .when(native, |track| {
                                track.border_1().border_color(colors.muted.opacity(0.7))
                            })
                            .bg(if native { colors.surface_raised } else { rail })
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

/// Where a [`RangeField`]'s slider starts, how far it goes and in what steps.
#[derive(Clone, Copy)]
pub(crate) struct Scale {
    pub min: f32,
    pub max: f32,
    pub step: f32,
}

/// Two bounds as one slider, as the web `RangeSlider`: the label and what is
/// chosen over the track. The bounds live in two text states, where an empty
/// one means the slider's end, so presets, saved searches and Clear set them
/// like any other field.
#[derive(IntoElement)]
pub(crate) struct RangeField {
    pub id: &'static str,
    pub label: &'static str,
    pub scale: Scale,
    pub low: Entity<InputState>,
    pub high: Entity<InputState>,
    /// How a value reads, such as "3★".
    pub format: fn(f32) -> String,
}

struct RangeFieldSlider {
    slider: Entity<SliderState>,
    _change: Subscription,
}

impl RenderOnce for RangeField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            id,
            label,
            scale: Scale { min, max, step },
            low,
            high,
            format,
        } = self;
        let bound = |input: &Entity<InputState>, cx: &App| -> Option<f32> {
            input.read(cx).value().trim().replace(',', ".").parse().ok()
        };
        let from = bound(&low, cx).filter(|value| *value > min);
        let to = bound(&high, cx).filter(|value| *value < max);
        let held = window.use_keyed_state(id, cx, |window, cx| {
            let slider = cx.new(|_| {
                SliderState::new()
                    .min(min)
                    .max(max)
                    .step(step)
                    .default_value(SliderValue::Range(min, max))
            });
            let _change = cx.subscribe_in(
                &slider,
                window,
                move |_, _, event: &SliderEvent, window, cx| {
                    let SliderEvent::Change(value) = event else {
                        return;
                    };
                    let (from, to) = (value.start(), value.end());
                    for (input, open, value) in [(&low, from <= min, from), (&high, to >= max, to)]
                    {
                        let text = if open {
                            String::new()
                        } else {
                            value.to_string()
                        };
                        if input.read(cx).value().as_ref() != text {
                            input.update(cx, |input, cx| {
                                input.set_value(text, window, cx);
                                // Setting a value is silent; the search
                                // listens for typing.
                                cx.emit(InputEvent::Change);
                            });
                        }
                    }
                },
            );
            RangeFieldSlider { slider, _change }
        });
        let slider = held.read(cx).slider.clone();
        // The fields may have changed some other way.
        let low_value = from.unwrap_or(min).clamp(min, max);
        let high_value = to.unwrap_or(max).clamp(min, max);
        let value = SliderValue::Range(low_value.min(high_value), high_value.max(low_value));
        if slider.read(cx).value() != value {
            slider.update(cx, |state, cx| state.set_value(value, window, cx));
        }

        let readout = match (from, to) {
            (None, None) => None,
            (Some(a), Some(b)) if a == b => Some(format(a)),
            (Some(a), None) => Some(t_args("common.rangeFrom", &[("low", &format(a))])),
            (None, Some(b)) => Some(t_args("common.rangeUpTo", &[("high", &format(b))])),
            (Some(a), Some(b)) => Some(t_args(
                "common.rangeBetween",
                &[("low", &format(a)), ("high", &format(b))],
            )),
        };
        range_box(slider, t(label), readout, None, cx)
    }
}

/// A slider for two bounds as a field of the filter panel: its name and what
/// is chosen on one line that never wraps, the track in a box like the inputs
/// beside it. `hint` stands right after the name.
pub(crate) fn range_box(
    slider: Entity<SliderState>,
    label: String,
    readout: Option<String>,
    hint: Option<AnyElement>,
    cx: &App,
) -> Div {
    let colors = tokens(cx);
    let unbounded = readout.is_none();
    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(colors.space(2))
                .text_size(px(12.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .text_color(colors.muted)
                        .child(div().min_w_0().truncate().child(label.clone()))
                        .children(hint),
                )
                .child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if unbounded {
                            colors.subtle
                        } else {
                            colors.text
                        })
                        .child(readout.unwrap_or_else(|| t("common.any"))),
                ),
        )
        .child(
            div()
                .h(crate::views::maps::vault::FIELD_HEIGHT)
                .px(px(5.))
                .flex()
                .items_center()
                .bg(colors.bg)
                .border_1()
                .border_color(if unbounded {
                    colors.border
                } else {
                    colors.border_strong
                })
                .rounded(colors.radius("md"))
                .child(UiSlider {
                    state: slider,
                    label,
                    unbounded,
                    disabled: false,
                    height: px(32.),
                    native: false,
                    framed: true,
                }),
        )
}
