//! A map picture that can be zoomed, panned and copied, a port of
//! `ui/src/shared/components/MapPreviewZoom.tsx` (`ZoomableImage`) and its
//! arithmetic in `ui/src/shared/mapZoom.ts`.
//!
//! A client that is not run full screen shows a preview at whatever size the
//! window allows, which for a 1024 px picture of a twenty kilometre map is not
//! enough to read a mex layout. Wheel to zoom at the pointer, drag to pan,
//! double-click to jump in and back out, and the same through the buttons and
//! the keyboard (plus, minus, 0, arrow keys).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use crate::controls::Button;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args};
use crate::theme::{icon, tokens};

/// The pan and zoom of a picture that fills its viewport at scale 1. The
/// picture is drawn from the top-left corner at `(x, y)`, `scale` times the
/// viewport's size, so keeping the viewport covered means
/// `width * (1 - scale) <= x <= 0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::views) struct Zoom {
    pub scale: f32,
    pub x: f32,
    pub y: f32,
}

/// The whole map, which the dialog opens on and the reset button goes back to.
pub(in crate::views) const NO_ZOOM: Zoom = Zoom {
    scale: 1.,
    x: 0.,
    y: 0.,
};

const MIN_SCALE: f32 = 1.;
/// Six times is roughly one map cell filling the dialog on a 1024 preview.
const MAX_SCALE: f32 = 6.;
/// The levels the buttons and keys step through, so a zoom stays round.
const ZOOM_STEPS: [f32; 9] = [1., 1.25, 1.5, 2., 2.5, 3., 4., 5., 6.];
/// Where a double click lands: a quarter of the map filling the viewport.
const DOUBLE_CLICK_SCALE: f32 = 2.5;
/// How far an arrow key moves the view, in viewport pixels.
const KEY_PAN: f32 = 60.;
/// The pixels a wheel notch counts as, like a browser's `deltaY`.
const LINE_PIXELS: f32 = 100.;

fn clamp_scale(scale: f32) -> f32 {
    scale.clamp(MIN_SCALE, MAX_SCALE)
}

/// Push a transform back inside its viewport, so no edge of the picture ever
/// leaves a gap.
fn clamp_pan(zoom: Zoom, size: Size<f32>) -> Zoom {
    let min_x = size.width * (1. - zoom.scale);
    let min_y = size.height * (1. - zoom.scale);
    Zoom {
        scale: zoom.scale,
        x: zoom.x.clamp(min_x.min(0.), 0.),
        y: zoom.y.clamp(min_y.min(0.), 0.),
    }
}

/// Zoom to `scale`, keeping `point` (viewport coordinates) over the same part
/// of the map.
fn zoom_to(zoom: Zoom, scale: f32, point: Point<f32>, size: Size<f32>) -> Zoom {
    let next = clamp_scale(scale);
    let content_x = (point.x - zoom.x) / zoom.scale;
    let content_y = (point.y - zoom.y) / zoom.scale;
    clamp_pan(
        Zoom {
            scale: next,
            x: point.x - content_x * next,
            y: point.y - content_y * next,
        },
        size,
    )
}

/// The next or previous preset level.
fn zoom_by_step(zoom: Zoom, direction: i8, point: Point<f32>, size: Size<f32>) -> Zoom {
    let current = zoom.scale;
    let target = if direction > 0 {
        ZOOM_STEPS
            .iter()
            .copied()
            .find(|step| *step > current + 0.01)
            .unwrap_or(MAX_SCALE)
    } else {
        ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|step| *step < current - 0.01)
            .unwrap_or(MIN_SCALE)
    };
    zoom_to(zoom, target, point, size)
}

/// A wheel or trackpad delta (positive scrolls down, as in a browser):
/// dampened exponential scaling, so a trackpad cannot shoot past the bounds
/// while a wheel notch still answers.
fn zoom_by_wheel(zoom: Zoom, delta_y: f32, point: Point<f32>, size: Size<f32>) -> Zoom {
    let clamped = delta_y.clamp(-80., 80.);
    let mut next = clamp_scale(zoom.scale * (-clamped * 0.0025).exp());
    if (next - MIN_SCALE).abs() < 0.02 {
        next = MIN_SCALE;
    }
    zoom_to(zoom, next, point, size)
}

/// Move the picture by a pointer or key delta, staying inside the viewport.
fn pan_by(zoom: Zoom, delta: Point<f32>, size: Size<f32>) -> Zoom {
    clamp_pan(
        Zoom {
            scale: zoom.scale,
            x: zoom.x + delta.x,
            y: zoom.y + delta.y,
        },
        size,
    )
}

/// What Copy puts on the clipboard: the picture when its bytes are at hand,
/// otherwise its address, which chat programs unfurl into the picture.
#[derive(Clone)]
pub(in crate::views) enum CopySource {
    Image(Arc<Image>),
    Lazy(Rc<dyn Fn(&App) -> CopySource>),
    Link(String),
    Nothing,
}

#[derive(Clone, Copy, PartialEq)]
enum Copied {
    Idle,
    Image,
    Link,
    Failed,
}

/// The zoom of one open preview.
pub(in crate::views) struct ZoomState {
    label: String,
    zoom: Zoom,
    viewport: Rc<Cell<Bounds<Pixels>>>,
    /// The button that drags the picture, and where it last was.
    drag: Option<(MouseButton, Point<Pixels>)>,
    /// Whether the left button draws on the picture instead of dragging it.
    drawn_on: bool,
    focus: FocusHandle,
    copied: Copied,
}

impl ZoomState {
    pub fn new(label: String, cx: &mut Context<Self>) -> Self {
        Self {
            label,
            zoom: NO_ZOOM,
            viewport: Rc::new(Cell::new(Bounds::default())),
            drag: None,
            drawn_on: false,
            focus: cx.focus_handle(),
            copied: Copied::Idle,
        }
    }

    /// A different map in the same dialog starts from the whole picture.
    pub fn show(&mut self, label: &str) {
        if self.label != label {
            label.clone_into(&mut self.label);
            self.zoom = NO_ZOOM;
            self.copied = Copied::Idle;
        }
    }

    /// Leave the left button to the picture. The right one still drags it.
    pub fn draw_on(&mut self, drawn_on: bool) {
        self.drawn_on = drawn_on;
    }

    fn size(&self) -> Size<f32> {
        let size = self.viewport.get().size;
        Size {
            width: f32::from(size.width),
            height: f32::from(size.height),
        }
    }

    fn point_in(&self, position: Point<Pixels>) -> Point<f32> {
        let origin = self.viewport.get().origin;
        point(
            f32::from(position.x - origin.x),
            f32::from(position.y - origin.y),
        )
    }

    fn centre(&self) -> Point<f32> {
        let size = self.size();
        point(size.width / 2., size.height / 2.)
    }

    fn step(&mut self, direction: i8) {
        self.zoom = zoom_by_step(self.zoom, direction, self.centre(), self.size());
    }

    fn pan(&mut self, x: f32, y: f32) {
        self.zoom = pan_by(self.zoom, point(x, y), self.size());
    }

    fn copy(&mut self, source: &CopySource, cx: &mut App) {
        let resolved;
        let source = match source {
            CopySource::Lazy(resolve) => {
                resolved = resolve(cx);
                &resolved
            }
            other => other,
        };
        self.copied = match source {
            CopySource::Image(image) => {
                cx.write_to_clipboard(ClipboardItem::new_image(image));
                Copied::Image
            }
            CopySource::Link(url) => {
                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                Copied::Link
            }
            CopySource::Lazy(_) | CopySource::Nothing => Copied::Failed,
        };
    }
}

/// The zoomable picture with its controls underneath: the zoom stepper with
/// its reset, then Copy image. `picture` fills the viewport at scale 1;
/// `height` is the viewport's height.
pub(in crate::views) fn zoomable(
    state: &Entity<ZoomState>,
    picture: AnyElement,
    copy: CopySource,
    height: Pixels,
    cx: &App,
) -> Div {
    let colors = tokens(cx).clone();
    let current = state.read(cx);
    let zoom = current.zoom;
    let zoomed = zoom.scale > MIN_SCALE;
    let dragging = current.drag.is_some();
    let drawn_on = current.drawn_on;
    let label = current.label.clone();
    let copied = current.copied;
    let focus = current.focus.clone();
    let viewport = current.viewport.clone();
    // Inside the one-pixel border. Before the first frame has measured the
    // viewport, its width is taken to be its height.
    let inner_height = height - px(2.);
    let measured = viewport.get().size.width;
    let inner_width = if measured > px(0.) {
        measured
    } else {
        inner_height
    };

    let wheel = state.downgrade();
    let down = state.downgrade();
    let moved = state.downgrade();
    let right = state.downgrade();
    let right_up = state.downgrade();
    let up = state.downgrade();
    let up_out = state.downgrade();
    let keys = state.downgrade();
    let view = div()
        .id("map-zoom-viewport")
        .role(Role::Image)
        .aria_label(t_args("maps.preview.zoomAria", &[("name", &label)]))
        .track_focus(&focus)
        .tab_index(0)
        .relative()
        .w_full()
        .h(height)
        .overflow_hidden()
        .rounded(colors.radius("md"))
        .border_1()
        .border_color(colors.border)
        .bg(colors.bg)
        .focus_visible(|style| style.border_color(colors.accent))
        .when(zoomed, |node| {
            node.cursor(if dragging {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
        })
        .when(drawn_on && !dragging, |node| {
            node.cursor(CursorStyle::Crosshair)
        })
        .child(
            canvas(move |bounds, _, _| viewport.set(bounds), |_, _, _, _| {})
                .absolute()
                .size_full(),
        )
        .child(
            div()
                .absolute()
                .left(px(zoom.x))
                .top(px(zoom.y))
                .w(inner_width * zoom.scale)
                .h(inner_height * zoom.scale)
                .flex()
                .items_center()
                .justify_center()
                // Map previews are square. A GPUI image takes its own
                // proportions rather than fitting inside a box of another
                // shape, so it gets a square that fits the viewport, centred,
                // and the whole map shows at scale 1.
                .child(
                    div()
                        .flex_none()
                        .size(inner_width.min(inner_height) * zoom.scale)
                        .child(picture),
                ),
        )
        .on_scroll(move |event: &ScrollEvent, _, cx| {
            // Positive scrolls down, the way the web client's arithmetic reads it.
            let delta_y = match event.delta {
                ScrollDelta::Lines(lines) => -lines.y * LINE_PIXELS,
                ScrollDelta::Pixels(pixels) => -f32::from(pixels.y),
            };
            let _ = wheel.update(cx, |state, cx| {
                state.zoom = zoom_by_wheel(
                    state.zoom,
                    delta_y,
                    state.point_in(event.position),
                    state.size(),
                );
                cx.notify();
            });
            // The wheel zooms the picture rather than scrolling the dialog.
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            let _ = down.update(cx, |state, cx| {
                window.focus(&state.focus, cx);
                if event.click_count == 2 {
                    // In, unless already in: a closer look is what somebody
                    // double-clicks a map for.
                    let target = if state.zoom.scale >= DOUBLE_CLICK_SCALE {
                        MIN_SCALE
                    } else {
                        DOUBLE_CLICK_SCALE
                    };
                    state.zoom = zoom_to(
                        state.zoom,
                        target,
                        state.point_in(event.position),
                        state.size(),
                    );
                    state.drag = None;
                } else if state.zoom.scale > MIN_SCALE && !state.drawn_on {
                    state.drag = Some((MouseButton::Left, event.position));
                }
                cx.notify();
            });
        })
        .on_mouse_down(MouseButton::Right, move |event, _, cx| {
            let _ = right.update(cx, |state, cx| {
                if state.zoom.scale > MIN_SCALE {
                    state.drag = Some((MouseButton::Right, event.position));
                    cx.notify();
                }
            });
        })
        .on_mouse_up(MouseButton::Right, move |_, _, cx| {
            let _ = right_up.update(cx, |state, cx| {
                state.drag = None;
                cx.notify();
            });
        })
        .on_mouse_move(move |event, _, cx| {
            let _ = moved.update(cx, |state, cx| {
                let Some((button, last)) = state.drag else {
                    return;
                };
                if event.pressed_button != Some(button) {
                    state.drag = None;
                    cx.notify();
                    return;
                }
                let delta = event.position - last;
                state.drag = Some((button, event.position));
                state.pan(f32::from(delta.x), f32::from(delta.y));
                cx.notify();
            });
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            let _ = up.update(cx, |state, cx| {
                state.drag = None;
                cx.notify();
            });
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            let _ = up_out.update(cx, |state, cx| {
                state.drag = None;
                cx.notify();
            });
        })
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            let handled = keys
                .update(cx, |state, cx| {
                    match event.keystroke.key.as_str() {
                        "+" | "=" => state.step(1),
                        "-" => state.step(-1),
                        "0" => state.zoom = NO_ZOOM,
                        "left" => state.pan(KEY_PAN, 0.),
                        "right" => state.pan(-KEY_PAN, 0.),
                        "up" => state.pan(0., KEY_PAN),
                        "down" => state.pan(0., -KEY_PAN),
                        _ => return false,
                    }
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if handled {
                cx.stop_propagation();
            }
        });

    let stepper_button = |id: &'static str, glyph: &'static str, label: &'static str| {
        crate::controls::button(id)
            .ghost()
            .small()
            .size(px(30.))
            .icon(icon(glyph).size(px(14.)))
            .accessibility_label(t(label))
            .tooltip(t(label))
    };
    let out = state.downgrade();
    let into = state.downgrade();
    let reset = state.downgrade();
    let copier = state.downgrade();
    let copy_label = t(match copied {
        Copied::Image => "maps.preview.imageCopied",
        Copied::Link => "maps.preview.linkCopied",
        Copied::Failed => "maps.preview.copyFailed",
        Copied::Idle => "maps.preview.copyImage",
    });
    let done = matches!(copied, Copied::Image | Copied::Link);
    let controls = div()
        .flex()
        .items_center()
        .gap(colors.space(2))
        .child(
            div()
                .id("map-zoom-buttons")
                .role(Role::Group)
                .aria_label(t("maps.preview.zoomGroup"))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(t("maps.preview.zoomHint"))
                        .build(window, cx)
                })
                .flex()
                .items_center()
                .gap(px(2.))
                .p(px(2.))
                .rounded(colors.radius("md"))
                .border_1()
                .border_color(colors.border)
                .child(
                    stepper_button("map-zoom-out", "minus", "maps.preview.zoomOut")
                        .disabled(zoom.scale <= MIN_SCALE)
                        .on_click(move |_, _, cx| {
                            let _ = out.update(cx, |state, cx| {
                                state.step(-1);
                                cx.notify();
                            });
                        }),
                )
                .child(
                    div()
                        .min_w(px(48.))
                        .text_center()
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(format!("{}%", (zoom.scale * 100.).round() as i32)),
                )
                .child(
                    stepper_button("map-zoom-in", "plus", "maps.preview.zoomIn")
                        .disabled(zoom.scale >= MAX_SCALE)
                        .on_click(move |_, _, cx| {
                            let _ = into.update(cx, |state, cx| {
                                state.step(1);
                                cx.notify();
                            });
                        }),
                )
                .child(
                    stepper_button("map-zoom-reset", "refresh", "maps.preview.resetZoom")
                        .disabled(!zoomed)
                        .on_click(move |_, _, cx| {
                            let _ = reset.update(cx, |state, cx| {
                                state.zoom = NO_ZOOM;
                                cx.notify();
                            });
                        }),
                ),
        )
        .child(
            crate::controls::button("map-zoom-copy")
                .ghost()
                .small()
                .size(px(32.))
                .icon(icon(if done { "check" } else { "copy" }).size(px(15.)))
                .accessibility_label(copy_label.clone())
                .tooltip(copy_label)
                .on_click(move |_, _, cx| {
                    let _ = copier.update(cx, |state, cx| {
                        state.copy(&copy, cx);
                        cx.notify();
                    });
                }),
        );

    div()
        .flex()
        .flex_col()
        .gap(colors.space(2))
        .w_full()
        .child(view)
        .child(controls)
}

/// The picture's side in the web's `MapPreviewDialog`
/// (`.map-preview-dialog`): `min(88vh - allowance, 84vw, 1040px)`, at least
/// 280 px, where the allowance is 280 px with something under the picture and
/// 250 px without.
pub(in crate::views) fn preview_side(window: &Window, footer: bool) -> f32 {
    let size = window.viewport_size();
    let width = f32::from(size.width);
    let allowance = if footer { 280. } else { 250. };
    (f32::from(size.height) * 0.88 - allowance)
        .clamp(280., 1040.)
        .min(width * 0.84)
        .min((width - 100.).max(140.))
}

/// `.modal-panel.map-preview-modal`: 20 px above and below, 24 px at the
/// sides, on the plain surface, as wide as the square picture inside it.
pub(in crate::views) fn preview_frame(
    dialog: gpui_kit::component::dialog::Dialog,
    side: f32,
    cx: &App,
) -> gpui_kit::component::dialog::Dialog {
    let colors = tokens(cx);
    dialog
        .centered()
        .entrance(gpui_kit::component::dialog::DialogEntrance::None)
        .width(px(side + 50.))
        .px(px(24.))
        .py(px(20.))
        .bg(colors.surface)
        .border_color(colors.border)
        .rounded(colors.radius("xl"))
}

/// `.map-preview-dialog-header`: the map's name at 20 px with the button that
/// copies it, and the line under it.
pub(in crate::views) fn preview_header(
    title: String,
    copy: Option<Button>,
    meta: Option<AnyElement>,
    cx: &App,
) -> Div {
    let colors = tokens(cx);
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .pr(px(16.))
        .child(
            div()
                .flex()
                .items_center()
                .min_w_0()
                .gap(colors.space(2))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(20.))
                        .font_weight(FontWeight(650.))
                        .child(title),
                )
                .children(copy),
        )
        .children(meta.map(|meta| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(4.))
                .mt(px(4.))
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(meta)
        }))
}

/// `.map-preview-title-copy`: 28 px, the icon only, a check while copied.
pub(in crate::views) fn copy_name_button(
    id: impl Into<ElementId>,
    copied: bool,
    generated: bool,
    cx: &App,
) -> Button {
    let colors = tokens(cx);
    let words = t(if copied {
        "lobby.browser.mapNameCopied"
    } else if generated {
        "lobby.browser.copyMapNameGenerated"
    } else {
        "lobby.browser.copyMapName"
    });
    crate::controls::button(id)
        .ghost()
        .size(px(28.))
        .p_0()
        .flex_none()
        .text_color(colors.muted)
        .icon(icon(if copied { "check" } else { "copy" }).size(px(15.)))
        .accessibility_label(words.clone())
        .tooltip(words)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::rust_2021::test;

    const SIZE: Size<f32> = Size {
        width: 400.,
        height: 300.,
    };

    #[test]
    fn keeps_the_point_under_the_pointer_still() {
        let at = point(100., 50.);
        let zoomed = zoom_to(NO_ZOOM, 2., at, SIZE);
        assert_eq!(zoomed.scale, 2.);
        // The map point under the pointer before is under it after.
        assert_eq!((at.x - zoomed.x) / zoomed.scale, 100.);
        assert_eq!((at.y - zoomed.y) / zoomed.scale, 50.);
    }

    #[test]
    fn never_shows_the_background_behind_the_picture() {
        let zoomed = zoom_to(NO_ZOOM, 2., point(400., 300.), SIZE);
        assert_eq!((zoomed.x, zoomed.y), (-400., -300.));
        let panned = pan_by(zoomed, point(-50., -50.), SIZE);
        assert_eq!((panned.x, panned.y), (-400., -300.));
        let back = pan_by(zoomed, point(1_000., 1_000.), SIZE);
        assert_eq!((back.x, back.y), (0., 0.));
        assert_eq!(pan_by(NO_ZOOM, point(30., 30.), SIZE), NO_ZOOM);
    }

    #[test]
    fn steps_through_round_levels_both_ways() {
        let centre = point(200., 150.);
        let mut zoom = NO_ZOOM;
        let mut seen = Vec::new();
        for _ in 0..10 {
            zoom = zoom_by_step(zoom, 1, centre, SIZE);
            seen.push(zoom.scale);
        }
        assert_eq!(seen, [1.25, 1.5, 2., 2.5, 3., 4., 5., 6., 6., 6.]);
        zoom = zoom_by_step(zoom, -1, centre, SIZE);
        assert_eq!(zoom.scale, 5.);
        let odd = Zoom { scale: 1.7, ..zoom };
        assert_eq!(zoom_by_step(odd, -1, centre, SIZE).scale, 1.5);
        assert_eq!(zoom_by_step(odd, 1, centre, SIZE).scale, 2.);
    }

    #[test]
    fn wheels_in_and_out_within_the_bounds() {
        let centre = point(200., 150.);
        let zoomed_in = zoom_by_wheel(NO_ZOOM, -100., centre, SIZE);
        assert!(zoomed_in.scale > 1.2 && zoomed_in.scale < 1.3);
        let out = zoom_by_wheel(
            Zoom {
                scale: 1.01,
                ..NO_ZOOM
            },
            100.,
            centre,
            SIZE,
        );
        assert_eq!(out, NO_ZOOM);
        let mut far = NO_ZOOM;
        for _ in 0..100 {
            far = zoom_by_wheel(far, -10_000., centre, SIZE);
        }
        assert_eq!(far.scale, MAX_SCALE);
    }
}
