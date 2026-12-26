//! Who waits in a queue, by rating: the figure over a hovered queue card, a
//! port of `QueueRatingPlot` in `MatchmakerQueueCard.tsx`.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::{QueueRatingGraph, RATING_GRAPH_DOMAIN, RATING_GRAPH_TICKS};
use crate::theme::tokens;

/// The figure, the gap to its card and the room it takes with its heading.
const WIDTH: f32 = 240.;
const GAP: f32 = 8.;
const PLOT_HEIGHT: f32 = 84.;
const HEIGHT: f32 = PLOT_HEIGHT + 42.;
const PAD: f32 = 8.;
const AXIS_ROOM: f32 = 18.;

/// Whether a card whose top edge is `top` below the window's has the room
/// above it, under the window's own bar.
pub(super) fn fits_above(top: Pixels) -> bool {
    top >= px(HEIGHT + GAP + 36.)
}

/// The figure over its `relative` card, or under it. Drawn after everything
/// else, so neither the scrolled column nor the next card covers it, and
/// without a hitbox, so the pointer stays on the card.
pub(super) fn popover(graph: &QueueRatingGraph, above: bool, cx: &App) -> impl IntoElement {
    let colors = tokens(cx);
    let graph = graph.clone();
    div()
        .absolute()
        .left(px(10.))
        .right(px(10.))
        .map(|at| {
            if above {
                at.top(px(-GAP)).items_end()
            } else {
                at.bottom(px(-GAP)).items_start()
            }
        })
        .h(px(0.))
        .flex()
        .justify_center()
        .child(
            deferred(
                div()
                    .flex_none()
                    .w(px(WIDTH))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .px(px(10.))
                    .py(px(8.))
                    .bg(colors.surface_raised)
                    .border_1()
                    .border_color(colors.border_strong)
                    .rounded(colors.radius("md"))
                    .shadow(colors.popover_shadow())
                    .child(
                        div()
                            .px(px(2.))
                            .pb(px(5.))
                            .border_b_1()
                            .border_color(colors.border)
                            .truncate()
                            .text_size(px(11.))
                            .line_height(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.muted)
                            .child(crate::i18n::t("lobby.matchmaker.queueByRating").to_uppercase()),
                    )
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, cx| plot(&graph, bounds, window, cx),
                        )
                        .w_full()
                        .h(px(PLOT_HEIGHT)),
                    ),
            )
            .priority(1),
        )
}

fn plot(graph: &QueueRatingGraph, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let colors = tokens(cx).clone();
    let (from, to) = RATING_GRAPH_DOMAIN;
    let left = bounds.left() + px(PAD);
    let right = bounds.right() - px(PAD);
    let top = bounds.top() + px(PAD);
    let base = bounds.bottom() - px(AXIS_ROOM);
    let x = |rating: f64| left + (right - left) * ((rating - from) / (to - from)) as f32;
    let y = |value: f64| base - (base - top) * value as f32;
    let line =
        |from: Point<Pixels>, to: Point<Pixels>, color, dash: &[Pixels], window: &mut Window| {
            let mut builder = PathBuilder::stroke(px(1.));
            if !dash.is_empty() {
                builder = builder.dash_array(dash);
            }
            builder.move_to(from);
            builder.line_to(to);
            if let Ok(path) = builder.build() {
                window.paint_path(path, color);
            }
        };

    let middle = y(0.5);
    line(
        point(left, middle),
        point(right, middle),
        colors.border,
        &[px(2.), px(3.)],
        window,
    );
    // Behind the curve: the ratings this search can be matched with now.
    if let Some((min, max)) = graph.range {
        window.paint_quad(fill(
            Bounds::from_corners(point(x(min), top), point(x(max), base)),
            colors.text.opacity(0.09),
        ));
    }
    let mut area = PathBuilder::fill();
    area.move_to(point(left, base));
    let mut curve = PathBuilder::stroke(px(1.75));
    for (index, sample) in graph.points.iter().enumerate() {
        let at = point(x(sample.rating), y(sample.value));
        area.line_to(at);
        if index == 0 {
            curve.move_to(at);
        } else {
            curve.line_to(at);
        }
    }
    area.line_to(point(right, base));
    area.close();
    if let Ok(path) = area.build() {
        window.paint_path(path, colors.accent.opacity(0.14));
    }
    if let Ok(path) = curve.build() {
        window.paint_path(path, colors.accent);
    }
    line(
        point(left, base),
        point(right, base),
        colors.border_strong,
        &[],
        window,
    );

    let font = window.text_style().font();
    for (index, tick) in RATING_GRAPH_TICKS.iter().enumerate() {
        let at = x(f64::from(*tick));
        line(
            point(at, base),
            point(at, base + px(3.)),
            colors.border_strong,
            &[],
            window,
        );
        let label = crate::views::leaderboard::format::number(i64::from(*tick));
        let run = TextRun {
            len: label.len(),
            font: font.clone(),
            color: colors.muted,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window
            .text_system()
            .shape_line(label.into(), px(11.), &[run], None);
        let start = if index == 0 {
            at
        } else if index + 1 == RATING_GRAPH_TICKS.len() {
            at - shaped.width()
        } else {
            at - shaped.width() / 2.
        };
        let _ = shaped.paint(
            point(start, base + px(4.)),
            px(14.),
            TextAlign::Left,
            None,
            window,
            cx,
        );
    }
    if let Some(marker) = &graph.marker {
        let at = point(x(marker.rating), y(marker.value));
        line(
            point(at.x, top),
            point(at.x, base),
            colors.muted,
            &[px(2.), px(2.)],
            window,
        );
        for (radius, color) in [(px(4.5), colors.surface_raised), (px(2.75), colors.accent)] {
            window.paint_quad(
                fill(
                    Bounds::new(at - point(radius, radius), size(radius * 2., radius * 2.)),
                    color,
                )
                .corner_radii(radius),
            );
        }
    }
}
