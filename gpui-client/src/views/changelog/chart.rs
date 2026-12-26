//! Values over the game releases, as a step chart: a value holds from the
//! release that set it until the release that changed it. Releases sit at
//! equal distances rather than by date, because what a reader compares is
//! which patch changed a value. Ported from `UnitHistoryChart.tsx`, painted
//! with `canvas`.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::*;

/// One drawn line.
#[derive(Clone)]
pub struct ChartSeries {
    pub label: String,
    /// Aligned with the chart's releases; `None` where unset.
    pub values: Vec<Option<f64>>,
    pub color: Hsla,
    /// A dash pattern in pixels, to tell lines of one colour apart.
    pub dash: &'static [f32],
    /// What the tooltip says per release, when the drawn number is not it.
    pub describe: Option<Vec<String>>,
}

/// Everything one chart draws.
pub struct ChartData {
    /// Release id and date, oldest first.
    pub releases: Vec<(String, String)>,
    pub series: Vec<ChartSeries>,
    /// A tick on the value axis, and a drawn value without `describe`.
    pub format: Rc<dyn Fn(f64) -> String>,
    /// Where the value axis starts: zero for absolute values, `None` to fit.
    pub floor: Option<f64>,
    /// A line at this value, such as 100% for "where it started".
    pub baseline: Option<f64>,
}

pub const HEIGHT: f32 = 280.;
pub const LEFT: f32 = 60.;
const RIGHT: f32 = 16.;
const TOP: f32 = 16.;
const BOTTOM: f32 = 30.;

/// The dashes that tell several values of one unit apart, in order.
pub const DASHES: [&[f32]; 4] = [&[], &[7., 4.], &[2., 3.], &[10., 3., 2., 3.]];

/// Round tick values over a range, about five of them.
pub fn nice_ticks(min: f64, max: f64, count: usize) -> Vec<f64> {
    if !min.is_finite() || !max.is_finite() {
        return Vec::new();
    }
    if min == max {
        return vec![min];
    }
    let raw = (max - min) / count as f64;
    let magnitude = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0]
        .iter()
        .map(|factor| factor * magnitude)
        .find(|candidate| *candidate >= raw)
        .unwrap_or(raw);
    let mut ticks = Vec::new();
    let mut tick = (min / step).ceil() * step;
    while tick <= max + step * 1e-9 && ticks.len() < 50 {
        ticks.push((tick * 1e6).round() / 1e6);
        tick += step;
    }
    ticks
}

/// The value axis: from `floor` (or the smallest value) to a little above the
/// largest. `None` with nothing to draw.
pub fn value_extent(
    series: &[ChartSeries],
    floor: Option<f64>,
    baseline: Option<f64>,
) -> Option<(f64, f64)> {
    fn take(value: f64, min: &mut Option<f64>, max: &mut Option<f64>) {
        if min.is_none_or(|current| value < current) {
            *min = Some(value);
        }
        if max.is_none_or(|current| value > current) {
            *max = Some(value);
        }
    }
    let mut min = floor;
    let mut max: Option<f64> = None;
    for one in series {
        for value in one.values.iter().flatten() {
            take(*value, &mut min, &mut max);
        }
    }
    max?;
    if let Some(baseline) = baseline {
        take(baseline, &mut min, &mut max);
    }
    let (mut low, mut high) = (min?, max?);
    if high == low {
        high = low + (low.abs() * 0.1).max(1.0);
        if floor.is_none() {
            low -= (low.abs() * 0.1).max(1.0);
        }
    }
    let room = (high - low) * 0.06;
    Some((if floor.is_none() { low - room } else { low }, high + room))
}

/// The horizontal runs of one series: for each set value, from its release
/// to the next, joined into one polyline until a value is unknown.
pub fn step_runs(values: &[Option<f64>]) -> Vec<Vec<(usize, f64)>> {
    let mut runs: Vec<Vec<(usize, f64)>> = Vec::new();
    let mut open = false;
    for (index, value) in values.iter().enumerate() {
        match value {
            None => open = false,
            Some(value) => {
                if !open {
                    runs.push(Vec::new());
                }
                let run = runs.last_mut().expect("a run was just opened");
                run.push((index, *value));
                run.push((index + 1, *value));
                open = true;
            }
        }
    }
    runs
}

/// The releases where a value changed from the previous set value.
pub fn change_points(values: &[Option<f64>]) -> Vec<(usize, f64)> {
    let mut previous: Option<f64> = None;
    let mut points = Vec::new();
    for (index, value) in values.iter().enumerate() {
        if let Some(value) = value {
            if previous.is_some_and(|previous| previous != *value) {
                points.push((index, *value));
            }
            previous = Some(*value);
        }
    }
    points
}

/// Where the chart was laid out last, so the pointer can be mapped to a
/// release.
#[derive(Clone, Default)]
pub struct ChartGeometry(pub Rc<Cell<Option<Bounds<Pixels>>>>);

impl ChartGeometry {
    /// The release under a window position, if any.
    pub fn index_at(&self, position: Point<Pixels>, releases: usize) -> Option<usize> {
        let bounds = self.0.get()?;
        let width = f32::from(bounds.size.width) - LEFT - RIGHT;
        if releases == 0 || width <= 0. {
            return None;
        }
        let step = width / releases as f32;
        let x = f32::from(position.x - bounds.origin.x) - LEFT;
        let y = f32::from(position.y - bounds.origin.y);
        if x < 0. || !(0. ..=HEIGHT).contains(&y) {
            return None;
        }
        let index = (x / step).floor() as usize;
        (index < releases).then_some(index)
    }

    /// The left edge of a release's column, relative to the chart, for the
    /// tooltip.
    pub fn column_x(&self, index: usize, releases: usize) -> Option<(f32, f32)> {
        let bounds = self.0.get()?;
        let width = f32::from(bounds.size.width);
        let step = (width - LEFT - RIGHT) / releases.max(1) as f32;
        Some((LEFT + index as f32 * step, width))
    }
}

/// Colours the chart paints with, from the theme.
#[derive(Clone, Copy)]
pub struct ChartColors {
    pub grid: Hsla,
    pub axis: Hsla,
    pub label: Hsla,
    pub baseline: Hsla,
    pub hover: Hsla,
    pub surface: Hsla,
}

/// The chart itself, as a canvas filling its parent's width.
pub fn chart_canvas(
    data: Rc<ChartData>,
    hover: Option<usize>,
    geometry: ChartGeometry,
    colors: ChartColors,
) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            geometry.0.set(Some(bounds));
            bounds
        },
        move |_, bounds, window, cx| paint(&data, hover, bounds, colors, window, cx),
    )
    .w_full()
    .h(px(HEIGHT))
}

fn paint(
    data: &ChartData,
    hover: Option<usize>,
    bounds: Bounds<Pixels>,
    colors: ChartColors,
    window: &mut Window,
    cx: &mut App,
) {
    let Some((min, max)) = value_extent(&data.series, data.floor, data.baseline) else {
        return;
    };
    if data.releases.is_empty() || max <= min {
        return;
    }
    let origin = bounds.origin;
    let width = f32::from(bounds.size.width);
    let plot_width = width - LEFT - RIGHT;
    let step = plot_width / data.releases.len() as f32;
    let x = |index: usize| origin.x + px(LEFT + index as f32 * step);
    let y = |value: f64| {
        origin.y + px(TOP + (HEIGHT - TOP - BOTTOM) * (1. - ((value - min) / (max - min)) as f32))
    };
    let right = origin.x + px(width - RIGHT);
    let font = window.text_style().font();
    let label_size = px(11.);
    let text = |content: String,
                at: Point<Pixels>,
                align: TextAlign,
                color: Hsla,
                window: &mut Window,
                cx: &mut App| {
        let run = TextRun {
            len: content.len(),
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window
            .text_system()
            .shape_line(content.into(), label_size, &[run], None);
        let left = match align {
            TextAlign::Right => at.x - line.width(),
            TextAlign::Center => at.x - line.width() / 2.,
            _ => at.x,
        };
        let _ = line.paint(
            point(left, at.y),
            px(14.),
            TextAlign::Left,
            None,
            window,
            cx,
        );
    };
    let hline = |at: Pixels, color: Hsla, dash: &[Pixels], window: &mut Window| {
        let mut builder = PathBuilder::stroke(px(1.));
        if !dash.is_empty() {
            builder = builder.dash_array(dash);
        }
        builder.move_to(point(origin.x + px(LEFT), at));
        builder.line_to(point(right, at));
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    };

    if let Some(index) = hover {
        window.paint_quad(fill(
            Bounds::new(
                point(x(index), origin.y + px(TOP)),
                size(px(step), px(HEIGHT - TOP - BOTTOM)),
            ),
            colors.hover.opacity(0.6),
        ));
    }
    let grid_dash = [px(2.), px(4.)];
    for tick in nice_ticks(min, max, 5) {
        hline(y(tick), colors.grid, &grid_dash, window);
        text(
            (data.format)(tick),
            point(origin.x + px(LEFT - 8.), y(tick) - px(7.)),
            TextAlign::Right,
            colors.label,
            window,
            cx,
        );
    }
    if let Some(baseline) = data.baseline {
        hline(y(baseline), colors.baseline, &[px(4.), px(4.)], window);
    }
    hline(origin.y + px(HEIGHT - BOTTOM), colors.axis, &[], window);
    // Release labels thin out to about one per 70 pixels.
    let every = ((70. / step).ceil() as usize).max(1);
    for (index, (id, _)) in data.releases.iter().enumerate() {
        if index % every == 0 {
            text(
                id.clone(),
                point(x(index) + px(step / 2.), origin.y + px(HEIGHT - 22.)),
                TextAlign::Center,
                colors.label,
                window,
                cx,
            );
        }
    }
    for series in &data.series {
        for run in step_runs(&series.values) {
            let mut builder = PathBuilder::stroke(px(2.25));
            if !series.dash.is_empty() {
                let dash: Vec<Pixels> = series.dash.iter().map(|length| px(*length)).collect();
                builder = builder.dash_array(&dash);
            }
            for (position, (index, value)) in run.iter().enumerate() {
                let at = point(x(*index), y(*value));
                if position == 0 {
                    builder.move_to(at);
                } else {
                    builder.line_to(at);
                }
            }
            if let Ok(path) = builder.build() {
                window.paint_path(path, series.color);
            }
        }
        // A dot where a value changed, ringed in the surface colour so a small
        // step stands out from its line (`.unit-history-change`).
        for (index, value) in change_points(&series.values) {
            let center = point(x(index), y(value));
            window.paint_quad(
                fill(
                    Bounds::new(center - point(px(6.), px(6.)), size(px(12.), px(12.))),
                    colors.surface,
                )
                .corner_radii(px(6.)),
            );
            window.paint_quad(
                fill(
                    Bounds::new(center - point(px(4.), px(4.)), size(px(8.), px(8.))),
                    series.color,
                )
                .corner_radii(px(4.)),
            );
        }
    }
}

/// A short piece of a line, for a legend.
pub fn line_sample(color: Hsla, dash: &'static [f32]) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let mut builder = PathBuilder::stroke(px(2.));
            if !dash.is_empty() {
                let dash: Vec<Pixels> = dash.iter().map(|length| px(*length)).collect();
                builder = builder.dash_array(&dash);
            }
            let middle = bounds.origin.y + bounds.size.height / 2.;
            builder.move_to(point(bounds.origin.x + px(1.), middle));
            builder.line_to(point(bounds.origin.x + bounds.size.width - px(1.), middle));
            if let Ok(path) = builder.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w(px(22.))
    .h(px(8.))
    .flex_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::rust_2021::test;

    fn series(values: Vec<Option<f64>>) -> ChartSeries {
        ChartSeries {
            label: String::new(),
            values,
            color: hsla(0., 0., 0., 1.),
            dash: &[],
            describe: None,
        }
    }

    #[test]
    fn ticks_are_round() {
        assert_eq!(nice_ticks(0., 100., 5), [0., 20., 40., 60., 80., 100.]);
        assert_eq!(nice_ticks(0., 12., 5), [0., 2.5, 5., 7.5, 10.]);
        assert_eq!(nice_ticks(5., 5., 5), [5.]);
        assert!(nice_ticks(f64::NAN, 1., 5).is_empty());
    }

    #[test]
    fn the_axis_starts_at_the_floor_with_room_above() {
        let (min, max) =
            value_extent(&[series(vec![Some(300.), Some(320.)])], Some(0.), None).unwrap();
        assert_eq!(min, 0.);
        assert!((max - 339.2).abs() < 1e-9);
        let (min, max) = value_extent(&[series(vec![Some(100.)])], None, Some(100.)).unwrap();
        assert!(min < 100. && max > 100.);
        assert!(value_extent(&[series(vec![None])], Some(0.), None).is_none());
    }

    #[test]
    fn steps_break_where_a_value_is_unknown() {
        let values = vec![Some(1.), Some(2.), None, Some(2.)];
        assert_eq!(
            step_runs(&values),
            vec![
                vec![(0, 1.), (1, 1.), (1, 2.), (2, 2.)],
                vec![(3, 2.), (4, 2.)]
            ]
        );
        assert_eq!(change_points(&values), vec![(1, 2.)]);
    }
}
