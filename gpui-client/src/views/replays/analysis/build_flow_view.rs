//! Painting of a build flow on a canvas: time grid, lanes, branches and
//! duration bars. Training draws its recorded build orders with it.

use gpui_kit::*;

/// Shared build-flow canvas primitive: vertical time-axis gridlines.
pub(in crate::views) fn paint_time_grid(
    origin: Point<Pixels>,
    xs: &[f32],
    top: f32,
    height: f32,
    color: Hsla,
    window: &mut Window,
) {
    for &gx in xs {
        window.paint_quad(fill(
            Bounds::new(
                point(origin.x + px(gx), origin.y + px(top)),
                size(px(1.0), px(height)),
            ),
            color,
        ));
    }
}

/// Shared build-flow canvas primitive: orthogonal branch connector from a
/// producer build down to its child lane (vertical only when `child_x` is
/// `None`).
#[allow(clippy::too_many_arguments)]
pub(in crate::views) fn paint_branch_connector(
    origin: Point<Pixels>,
    bx: f32,
    mid: f32,
    child_mid: f32,
    child_x: Option<f32>,
    color: Hsla,
    stroke_w: f32,
    opacity: f32,
    window: &mut Window,
) {
    let at = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));
    let mut path = PathBuilder::stroke(px(stroke_w));
    path.move_to(at(bx, mid));
    path.line_to(at(bx, child_mid));
    if let Some(cx) = child_x {
        path.line_to(at(cx, child_mid));
    }
    if let Ok(built) = path.build() {
        window.paint_path(built, color.opacity(opacity));
    }
}

/// Shared build-flow canvas primitive: horizontal lane spine / rail line.
pub(in crate::views) fn paint_lane_rail(
    origin: Point<Pixels>,
    start_x: f32,
    end_x: f32,
    mid_y: f32,
    thickness: f32,
    color: Hsla,
    window: &mut Window,
) {
    window.paint_quad(fill(
        Bounds::new(
            point(
                origin.x + px(start_x),
                origin.y + px(mid_y - thickness / 2.0),
            ),
            size(px((end_x - start_x).max(1.0)), px(thickness)),
        ),
        color,
    ));
}

/// Shared build-flow canvas primitive: rounded build duration bar with optional
/// diagonal cancellation hatching.
#[allow(clippy::too_many_arguments)]
pub(in crate::views) fn paint_duration_bar(
    origin: Point<Pixels>,
    x: f32,
    mid_y: f32,
    width: f32,
    height: f32,
    color: Hsla,
    hatch: Option<Hsla>,
    window: &mut Window,
) {
    let at = |px_x: f32, px_y: f32| point(origin.x + px(px_x), origin.y + px(px_y));
    let half = height / 2.0;
    window.paint_quad(quad(
        Bounds::new(at(x, mid_y - half), size(px(width), px(height))),
        px(half),
        color,
        px(0.0),
        color.opacity(0.0),
        BorderStyle::Solid,
    ));
    if let Some(hatch_color) = hatch {
        let mut hx = x + 2.0;
        let inset = (half - 0.5).max(1.0);
        while hx < x + width - 1.0 {
            let mut line = PathBuilder::stroke(px(1.2));
            line.move_to(at(hx, mid_y + inset));
            line.line_to(at((hx + 4.0).min(x + width), mid_y - inset));
            if let Ok(built) = line.build() {
                window.paint_path(built, hatch_color);
            }
            hx += 5.0;
        }
    }
}
