//! The rating page's figures, a port of `RatingFigures.tsx`: bell curves on
//! one rating axis, the five teams' trajectories, and the chain of players a
//! beta apart. The lines are painted on a canvas from the page's own numbers;
//! the labels are text laid over it, so they stay at the 11 px floor and take
//! the theme like any other text.

use super::*;

/// Where a label sits against its point, as SVG's `text-anchor` says it.
#[derive(Clone, Copy)]
enum Anchor {
    Start,
    Middle,
    End,
}

/// Inner padding of a drawing, in pixels.
#[derive(Clone, Copy)]
struct Pad {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

/// The x of a share of the plot's width, inside the padding.
fn plot_x(bounds: &Bounds<Pixels>, pad: Pad, share: f32) -> Pixels {
    bounds.origin.x + px(pad.left) + (bounds.size.width - px(pad.left + pad.right)) * share
}

/// A label over a drawing at a share of its width and a text baseline `y`.
fn label(
    text: impl Into<SharedString>,
    share: f32,
    pad: Pad,
    baseline: f32,
    anchor: Anchor,
    color: Hsla,
) -> Div {
    // The plot is inset by the padding; a relative offset alone would place
    // the label against the whole width.
    let inset = pad.left - (pad.left + pad.right) * share;
    let holder = div()
        .absolute()
        .top(px(baseline - 13.))
        .left(relative(share))
        .ml(px(inset))
        .text_size(px(12.))
        .text_color(color)
        .whitespace_nowrap();
    match anchor {
        Anchor::Start => holder.child(text.into()),
        Anchor::Middle | Anchor::End => holder
            .w(px(0.))
            .flex()
            .when(matches!(anchor, Anchor::Middle), |this| {
                this.justify_center()
            })
            .when(matches!(anchor, Anchor::End), |this| this.justify_end())
            .child(div().flex_none().child(text.into())),
    }
}

fn stroke(points: &[Point<Pixels>], width: f32, color: Hsla, window: &mut Window) {
    if points.len() < 2 {
        return;
    }
    let mut builder = PathBuilder::stroke(px(width));
    builder.move_to(points[0]);
    for point in &points[1..] {
        builder.line_to(*point);
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

fn fill(points: &[Point<Pixels>], color: Hsla, window: &mut Window) {
    if points.len() < 3 {
        return;
    }
    let mut builder = PathBuilder::fill();
    builder.add_polygon(points, true);
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

/// One curve: a mean and a deviation, an optional name over it (at its peak,
/// or at `label_at`), and whether it is the one the figure is about.
#[derive(Clone)]
pub struct Curve {
    pub mean: f64,
    pub deviation: f64,
    pub label: Option<String>,
    pub label_at: Option<f64>,
    pub focus: bool,
}

impl Curve {
    pub fn new(mean: f64, deviation: f64) -> Self {
        Self {
            mean,
            deviation,
            label: None,
            label_at: None,
            focus: true,
        }
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn label_at(mut self, value: f64) -> Self {
        self.label_at = Some(value);
        self
    }

    /// A curve kept as a yardstick behind the others.
    pub fn context(mut self) -> Self {
        self.focus = false;
        self
    }
}

/// A line at a value, labelled over the plot.
pub struct Marker {
    pub value: f64,
    pub label: String,
}

/// A span between two values, labelled over the plot.
pub struct Span {
    pub from: f64,
    pub to: f64,
    pub label: String,
}

const BELL_HEIGHT: f32 = 190.;
const BELL_PAD: Pad = Pad {
    left: 10.,
    right: 10.,
    top: 34.,
    bottom: 28.,
};

/// Bell curves over one rating axis. Every curve peaks at the same height:
/// the width is what the section is about, and each curve is drawn to four
/// deviations either side of its mean.
#[allow(clippy::too_many_arguments)]
pub fn bell_curves(
    id: &'static str,
    curves: Vec<Curve>,
    domain: (f64, f64),
    tick_step: f64,
    markers: Vec<Marker>,
    span: Option<Span>,
    aria_label: String,
    cx: &App,
) -> Stateful<Div> {
    let colors = tokens(cx).clone();
    let (from, to) = domain;
    let share = move |value: f64| ((value - from) / (to - from)) as f32;
    let base = BELL_HEIGHT - BELL_PAD.bottom;
    let peak = base - BELL_PAD.top;
    let height = move |curve: &Curve, value: f64| {
        peak * (-0.5 * ((value - curve.mean) / curve.deviation).powi(2)).exp() as f32
    };
    let mut ticks = Vec::new();
    let mut tick = (from / tick_step).ceil() * tick_step;
    while tick <= to {
        ticks.push(tick);
        tick += tick_step;
    }

    let mut labels: Vec<Div> = ticks
        .iter()
        .map(|&tick| {
            label(
                format::number(tick as i64),
                share(tick),
                BELL_PAD,
                base + 18.,
                Anchor::Middle,
                colors.muted,
            )
        })
        .collect();
    for curve in &curves {
        if let Some(text) = &curve.label {
            let at = curve.label_at.unwrap_or(curve.mean);
            labels.push(label(
                text.clone(),
                share(at),
                BELL_PAD,
                base - height(curve, at) - 10.,
                Anchor::Middle,
                if curve.focus {
                    colors.text
                } else {
                    colors.muted
                },
            ));
        }
    }
    for marker in &markers {
        labels.push(label(
            marker.label.clone(),
            share(marker.value),
            BELL_PAD,
            BELL_PAD.top - 12.,
            Anchor::Middle,
            colors.text,
        ));
    }
    if let Some(span) = &span {
        labels.push(label(
            span.label.clone(),
            (share(span.from) + share(span.to)) / 2.,
            BELL_PAD,
            BELL_PAD.top - 12.,
            Anchor::Middle,
            colors.muted,
        ));
    }

    let paint_colors = colors.clone();
    let drawing = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let colors = paint_colors;
            let y = |offset: f32| bounds.origin.y + px(offset);
            let x = |value: f64| plot_x(&bounds, BELL_PAD, share(value));
            stroke(
                &[
                    point(bounds.origin.x + px(BELL_PAD.left), y(base)),
                    point(
                        bounds.origin.x + bounds.size.width - px(BELL_PAD.right),
                        y(base),
                    ),
                ],
                1.,
                colors.border_strong,
                window,
            );
            for &tick in &ticks {
                stroke(
                    &[point(x(tick), y(base)), point(x(tick), y(base + 4.))],
                    1.,
                    colors.border_strong,
                    window,
                );
            }
            for curve in &curves {
                let start = from.max(curve.mean - 4. * curve.deviation);
                let end = to.min(curve.mean + 4. * curve.deviation);
                let outline: Vec<Point<Pixels>> = (0..=160)
                    .map(|step| {
                        let value = start + (end - start) * f64::from(step) / 160.;
                        point(x(value), y(base - height(curve, value)))
                    })
                    .collect();
                let (line, area) = if curve.focus {
                    (colors.accent, colors.accent.opacity(0.14))
                } else {
                    (colors.muted, colors.muted.opacity(0.08))
                };
                let mut shape = outline.clone();
                shape.push(point(x(end), y(base)));
                shape.push(point(x(start), y(base)));
                fill(&shape, area, window);
                stroke(&outline, if curve.focus { 2. } else { 1.5 }, line, window);
            }
            for marker in &markers {
                stroke(
                    &[
                        point(x(marker.value), y(base)),
                        point(x(marker.value), y(BELL_PAD.top - 6.)),
                    ],
                    1.,
                    colors.muted,
                    window,
                );
            }
            if let Some(span) = &span {
                stroke(
                    &[
                        point(x(span.from), y(BELL_PAD.top - 4.)),
                        point(x(span.to), y(BELL_PAD.top - 4.)),
                    ],
                    1.,
                    colors.muted,
                    window,
                );
            }
        },
    )
    .absolute()
    .size_full();

    div()
        .id(SharedString::from(format!("rating-figure-{id}")))
        .role(Role::Image)
        .aria_label(aria_label)
        .relative()
        .w_full()
        .h(px(BELL_HEIGHT))
        .child(drawing)
        .children(labels)
}

// Five teams over their last forty games, read off the wiki's chart: the
// TrueSkill mean on its own scale (25 for a newcomer), oldest game first.
const SETTLED_TEAMS: [[f32; 41]; 4] = [
    [
        29.2, 29.3, 29.35, 29.4, 29.45, 29.5, 29.5, 29.55, 29.6, 29.65, 29.7, 29.45, 29.2, 29.3,
        29.35, 29., 29.05, 29.35, 29.3, 29.6, 29.45, 29.6, 29.8, 29.7, 29.6, 29.75, 29.6, 29.75,
        29.9, 29.8, 29.75, 29.95, 29.9, 30.1, 30.05, 30.25, 30.4, 30.4, 30.45, 30.45, 30.5,
    ],
    [
        27.7, 28.1, 28.4, 28.7, 28.9, 28.95, 28.95, 28.95, 28.95, 28.7, 28.5, 28.3, 28.6, 28.4,
        28.2, 27.9, 27.95, 27.7, 27.8, 27.9, 27.95, 28.2, 28., 27.8, 28., 28.1, 28.25, 28.1, 28.4,
        28.5, 28.4, 28.1, 28.15, 28., 28., 28., 27.85, 27.75, 27.65, 27.6, 27.8,
    ],
    [
        25.15, 24.9, 24.95, 24.95, 24.95, 25.4, 25.7, 26., 25.8, 26.1, 26.4, 26.75, 26.6, 26.9,
        27.15, 26.9, 26.7, 26.85, 26.95, 27., 27.25, 27.05, 26.85, 27., 27.25, 27.1, 27.25, 27.1,
        26.95, 26.75, 26.95, 26.8, 27., 27.2, 27.05, 27.3, 27.5, 27.65, 27.75, 27.8, 27.65,
    ],
    [
        20.1, 22.3, 24.7, 26.45, 26., 25.4, 25.05, 24.95, 23.95, 23.3, 22.75, 22.4, 23.3, 24.,
        23.65, 24.4, 25., 24.6, 25., 24.65, 24.45, 25.05, 25.65, 25.75, 25.8, 25.85, 25.3, 25.55,
        25., 24.75, 25.15, 25.55, 25.3, 25.6, 26.05, 25.85, 25.65, 25.9, 26.15, 25.9, 25.85,
    ],
];
const NEW_TEAM: [f32; 41] = [
    15.6, 17.2, 17., 16.9, 16.85, 16.8, 18.2, 16.8, 18.3, 20.9, 20.5, 22.4, 22.2, 24.1, 25.6, 26.2,
    26.6, 25.8, 26.7, 26.1, 25.8, 26.7, 27.5, 28.2, 27.8, 28.5, 29., 28.6, 29.1, 28.7, 29.1, 28.7,
    28.3, 28.1, 28.5, 28.9, 29.3, 28.9, 28.7, 28.9, 28.7,
];

/// The five teams as lines: the four settled ones receding, the new one in
/// the accent on top. No numbers on the y axis: they are TrueSkill's own
/// scale, and the figure is about the shape.
pub fn trajectory_chart(aria_label: String, cx: &App) -> Stateful<Div> {
    const HEIGHT: f32 = 230.;
    const PAD: Pad = Pad {
        left: 10.,
        right: 10.,
        top: 14.,
        bottom: 30.,
    };
    const LOW: f32 = 13.;
    const HIGH: f32 = 31.;
    let colors = tokens(cx).clone();
    let games = (NEW_TEAM.len() - 1) as f32;
    let share = move |index: f32| index / games;
    let y = |value: f32| PAD.top + (HIGH - value) / (HIGH - LOW) * (HEIGHT - PAD.top - PAD.bottom);
    let base = HEIGHT - PAD.bottom;

    let mut labels: Vec<Div> = [40., 30., 20., 10., 0.]
        .into_iter()
        .map(|ago: f32| {
            let anchor = if ago == 40. {
                Anchor::Start
            } else if ago == 0. {
                Anchor::End
            } else {
                Anchor::Middle
            };
            label(
                format::number(ago as i64),
                share(games - ago),
                PAD,
                base + 18.,
                anchor,
                colors.muted,
            )
        })
        .collect();
    labels.push(label(
        t("leaderboard.rating.figure.settledTeams"),
        0.,
        PAD,
        y(30.55),
        Anchor::Start,
        colors.muted,
    ));
    labels.push(
        label(
            t("leaderboard.rating.figure.newTeam"),
            share(1.),
            PAD,
            y(14.4),
            Anchor::Start,
            colors.text,
        )
        .pl(px(4.)),
    );
    labels.push(label(
        t("leaderboard.rating.figure.gamesAgo"),
        1.,
        PAD,
        PAD.top - 2. + 12.,
        Anchor::End,
        colors.muted,
    ));

    let paint_colors = colors.clone();
    let drawing = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let colors = paint_colors;
            let at = |index: usize, value: f32| {
                point(
                    plot_x(&bounds, PAD, share(index as f32)),
                    bounds.origin.y + px(y(value)),
                )
            };
            let left = bounds.origin.x + px(PAD.left);
            let right = bounds.origin.x + bounds.size.width - px(PAD.right);
            for value in [16., 20., 24., 28.] {
                let row = bounds.origin.y + px(y(value));
                stroke(
                    &[point(left, row), point(right, row)],
                    1.,
                    colors.border,
                    window,
                );
            }
            let floor = bounds.origin.y + px(base);
            stroke(
                &[point(left, floor), point(right, floor)],
                1.,
                colors.border_strong,
                window,
            );
            for team in &SETTLED_TEAMS {
                let line: Vec<_> = team.iter().enumerate().map(|(i, v)| at(i, *v)).collect();
                stroke(&line, 1.5, colors.muted.opacity(0.7), window);
            }
            let line: Vec<_> = NEW_TEAM
                .iter()
                .enumerate()
                .map(|(i, v)| at(i, *v))
                .collect();
            stroke(&line, 6., colors.surface, window);
            stroke(&line, 2.5, colors.accent, window);
        },
    )
    .absolute()
    .size_full();

    div()
        .id("rating-figure-trajectories")
        .role(Role::Image)
        .aria_label(aria_label)
        .relative()
        .w_full()
        .h(px(HEIGHT))
        .child(drawing)
        .children(labels)
}

/// Five players in a row, weakest to strongest, each a beta from the next:
/// the gap that makes the stronger of two an 80 percent favourite.
pub fn skill_chain(aria_label: String, cx: &App) -> Stateful<Div> {
    let colors = tokens(cx).clone();
    let player = |index: usize| {
        div()
            .id(("rating-chain-player", index))
            .flex()
            .flex_col()
            .items_center()
            .gap(colors.space(2))
            .flex_none()
            .w(px(72.))
            .child(
                div()
                    .size(px(44.))
                    .rounded_full()
                    .border_1()
                    .border_color(colors.border_strong)
                    .bg(colors.surface_raised)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(colors.muted)
                    .child(Icon::new(IconName::User).size(px(22.))),
            )
            .child(
                div()
                    .h(px(16.))
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(match index {
                        0 => t("leaderboard.rating.figure.weakest"),
                        4 => t("leaderboard.rating.figure.strongest"),
                        _ => String::new(),
                    }),
            )
    };
    let link = |index: usize| {
        div()
            .id(("rating-chain-link", index))
            .flex()
            .flex_col()
            .items_center()
            .flex_1()
            .min_w(px(40.))
            .mb(px(24.))
            .text_size(px(12.))
            .child(div().text_color(colors.text).child("\u{3b2}"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .w_full()
                    .text_color(colors.muted)
                    .child(Icon::new(IconName::ChevronLeft).size(px(12.)))
                    .child(div().flex_1().h(px(1.)).bg(colors.muted))
                    .child(Icon::new(IconName::ChevronRight).size(px(12.))),
            )
            .child(div().text_color(colors.muted).child("20 : 80"))
    };
    let mut row = div().flex().items_center().w_full().px(colors.space(2));
    for index in 0..5 {
        if index > 0 {
            row = row.child(link(index));
        }
        row = row.child(player(index));
    }
    div()
        .id("rating-figure-chain")
        .role(Role::Image)
        .aria_label(aria_label)
        .w_full()
        .py(colors.space(3))
        .child(row)
}
