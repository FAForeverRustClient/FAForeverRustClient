//! Recorded build-order analysis: side-by-side build flow and map route panes
//! sharing one hover (`RunAnalysis.tsx`, `BuildFlow.tsx`, `RunMap.tsx`).
//!
//! Canvas drawing primitives (`paint_time_grid`, `paint_branch_connector`,
//! `paint_lane_rail`, `paint_duration_bar`) are shared with the replay
//! build flow (`views::replays::analysis::build_flow_view`).

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use faf_domain::state::training::{TrainingResource, TrainingStatus};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::tooltip::Tooltip;

use super::recording::{
    category_color, dist_sq_to_segment, ellipsize, marker_paths, mmss, parse_envelope,
    reclaim_leg_color, route_geometry, run_stalls, to_lanes, Envelope, Lane, MarkerPath,
    RouteGeometry, StallSpan, Stalls,
};
use super::*;
use crate::theme::Tokens;
use crate::views::replays::analysis::build_flow_view::{
    paint_branch_connector, paint_duration_bar, paint_lane_rail, paint_time_grid,
};
use crate::views::replays::analysis::build_order::FlowCategory;

const ROW_H: f32 = 36.0;
const NODE_R: f32 = 5.0;
const TOP: f32 = 18.0;
const PAD_R: f32 = 20.0;
const LABEL_MIN_W: f32 = 108.0;
const LABEL_MAX_W: f32 = 200.0;
const CHAR_W: f32 = 6.6;
const LABEL_GAP: f32 = 8.0;
const STRIP_H: f32 = 5.0;

struct PreparedPath {
    path: MarkerPath,
    geometry: RouteGeometry,
}

/// Parsed and derived state for the currently open recorded build order.
pub(super) struct RunState {
    resource_id: String,
    recording_ptr: usize,
    recording_len: usize,
    recording_sample: u64,
    pub(super) env: Option<Envelope>,
    lanes: Vec<Lane>,
    stalls: Stalls,
    paths: Vec<PreparedPath>,
    cat_counts: BTreeMap<String, usize>,
    active_cats: HashSet<String>,
    pub(super) hovered: Option<String>,
    hovered_note: Option<String>,
    map_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl RunState {
    fn from_recording(resource_id: String, recording: &str, sample: u64) -> Self {
        let env = parse_envelope(recording);
        let (lanes, stalls, paths, cat_counts, active_cats) = match &env {
            Some(env) => {
                let lanes = to_lanes(&env.bo);
                let stalls = run_stalls(env);
                // The ACU is dropped from the map: it barely moves and clutters the view.
                let paths: Vec<PreparedPath> = marker_paths(env)
                    .into_iter()
                    .filter(|p| p.cat != "acu")
                    .map(|path| {
                        let geometry = route_geometry(&path.points);
                        PreparedPath { path, geometry }
                    })
                    .collect();
                let mut cat_counts = BTreeMap::new();
                for p in &paths {
                    *cat_counts.entry(p.path.cat.clone()).or_insert(0) += 1;
                }
                // Engineers start on; everything else starts off.
                let mut active_cats = HashSet::new();
                if cat_counts.contains_key("engie") {
                    active_cats.insert("engie".to_owned());
                }
                (lanes, stalls, paths, cat_counts, active_cats)
            }
            None => (
                Vec::new(),
                Stalls::default(),
                Vec::new(),
                BTreeMap::new(),
                HashSet::new(),
            ),
        };
        Self {
            resource_id,
            recording_ptr: recording.as_ptr() as usize,
            recording_len: recording.len(),
            recording_sample: sample,
            env,
            lanes,
            stalls,
            paths,
            cat_counts,
            active_cats,
            hovered: None,
            hovered_note: None,
            map_bounds: Rc::new(Cell::new(None)),
        }
    }

    fn hit_test_route(&self, position: Point<Pixels>) -> Option<String> {
        let env = self.env.as_ref()?;
        let size_x = env.meta.map.size_x?;
        let size_z = env.meta.map.size_z?;
        let bounds = self.map_bounds.get()?;
        let w = f32::from(bounds.size.width);
        let h = f32::from(bounds.size.height);
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let lx = f32::from(position.x - bounds.origin.x);
        let lz = f32::from(position.y - bounds.origin.y);
        if lx < 0.0 || lz < 0.0 || lx > w || lz > h {
            return None;
        }
        let wx = f64::from(lx / w) * size_x;
        let wz = f64::from(lz / h) * size_z;
        // Matches SVG hit stroke width `sizeX / 60` (half-width radius `sizeX / 120`,
        // widened slightly to `sizeX / 80` for crisp pointer targeting).
        let threshold = size_x / 80.0;
        let mut best_dist_sq = threshold * threshold;
        let mut best_id: Option<&str> = None;
        for prepared in &self.paths {
            if !self.active_cats.contains(&prepared.path.cat) {
                continue;
            }
            for pair in prepared.path.points.windows(2) {
                let d_sq = dist_sq_to_segment(wx, wz, pair[0].x, pair[0].z, pair[1].x, pair[1].z);
                if d_sq < best_dist_sq {
                    best_dist_sq = d_sq;
                    best_id = Some(prepared.path.id.as_str());
                }
            }
        }
        best_id.map(str::to_owned)
    }
}

/// Fast O(1) content fingerprint (start + middle + end slices) so per-frame
/// staleness checks do not hash up to 8 MiB of recording JSON at 60-240 Hz.
fn recording_sample(text: &str) -> u64 {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut hasher = DefaultHasher::new();
    len.hash(&mut hasher);
    if len <= 768 {
        bytes.hash(&mut hasher);
    } else {
        bytes[..256].hash(&mut hasher);
        let mid = len / 2;
        bytes[mid - 128..mid + 128].hash(&mut hasher);
        bytes[len - 256..].hash(&mut hasher);
    }
    hasher.finish()
}

fn cat_label(cat: &str) -> String {
    let key = match cat {
        "acu" => Some("training.run.cat.acu"),
        "factory" => Some("training.run.cat.factory"),
        "engie" => Some("training.run.cat.engie"),
        "mex" => Some("training.run.cat.mex"),
        "power" => Some("training.run.cat.power"),
        "reclaim" => Some("training.run.cat.reclaim"),
        "structure" => Some("training.run.cat.structure"),
        "unit" => Some("training.run.cat.unit"),
        "bomber" => Some("training.run.cat.bomber"),
        "interceptor" => Some("training.run.cat.interceptor"),
        _ => None,
    };
    key.map_or_else(|| cat.to_owned(), t)
}

fn format_dimension(n: f64) -> String {
    if n.fract() == 0.0 {
        format!("{}", n as i64)
    } else {
        format!("{n:.0}")
    }
}

impl TrainingView {
    /// Ensure `self.run_analysis` is parsed for the currently selected entry's
    /// recording when `recording_status == Ready`.
    pub(super) fn sync_run_analysis(&mut self, resource: &TrainingResource) -> bool {
        let document = &self.training.document;
        if resource.recording_url.is_empty()
            || document.resource_id != resource.id
            || document.recording_status != TrainingStatus::Ready
        {
            return false;
        }
        let ptr = document.recording.as_ptr() as usize;
        let len = document.recording.len();
        let sample = recording_sample(&document.recording);
        let stale = self.run_analysis.as_ref().is_none_or(|run| {
            run.resource_id != resource.id
                || run.recording_ptr != ptr
                || run.recording_len != len
                || run.recording_sample != sample
        });
        if stale {
            self.run_analysis = Some(RunState::from_recording(
                resource.id.clone(),
                &document.recording,
                sample,
            ));
        }
        self.run_analysis
            .as_ref()
            .is_some_and(|run| run.env.is_some())
    }

    pub(super) fn render_run_analysis(
        &mut self,
        resource: &TrainingResource,
        prose: Option<AnyElement>,
        window: &mut Window,
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let wide = Self::workspace_width(window, cx) + 56.0 >= 900.0;
        let flow = self.render_run_flow_section(colors, cx);
        let map = self.render_run_map_section(resource, colors, cx);

        let body = if wide {
            div()
                .flex()
                .items_start()
                .gap(colors.space(4))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(colors.space(4))
                        .flex_1()
                        .min_w_0()
                        .children(prose)
                        .child(flow),
                )
                .child(div().flex_none().w(px(360.)).max_w(px(480.)).child(map))
        } else {
            div()
                .flex()
                .flex_col()
                .gap(colors.space(4))
                .children(prose)
                .child(map)
                .child(flow)
        };

        div()
            .id("training-run-analysis")
            .flex()
            .flex_col()
            .gap(colors.space(4))
            .pt(colors.space(4))
            .border_t_1()
            .border_color(colors.border)
            .child(body)
            .into_any_element()
    }

    fn render_run_flow_section(&self, colors: &Tokens, cx: &mut Context<Self>) -> Div {
        let Some(run) = self.run_analysis.as_ref() else {
            return div();
        };
        let Some(env) = run.env.as_ref() else {
            return div();
        };
        let duration_ms = env.meta.duration_ms;
        let duration_text = t_args("training.run.duration", &[("time", &mmss(duration_ms))]);
        let note = run.hovered_note.clone();

        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .min_w_0()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_baseline()
                    .justify_between()
                    .gap(colors.space(2))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.muted)
                            .child(t("training.run.flow").to_uppercase()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(colors.muted)
                            .child(note.unwrap_or(duration_text)),
                    ),
            )
            .child(self.render_build_flow(run, duration_ms, colors, cx))
    }

    fn render_build_flow(
        &self,
        run: &RunState,
        duration_ms: f64,
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> Div {
        let lanes = &run.lanes;
        let longest = lanes
            .iter()
            .map(|lane| lane.name.chars().count())
            .max()
            .unwrap_or(0);
        let label_w =
            ((longest as f32 * CHAR_W).ceil() + LABEL_GAP + 4.0).clamp(LABEL_MIN_W, LABEL_MAX_W);
        let label_chars = ((label_w - LABEL_GAP - 4.0) / CHAR_W).floor().max(1.0) as usize;

        let mut stall_kinds: Vec<(&'static str, &[StallSpan], Hsla)> = Vec::new();
        if !run.stalls.mass.is_empty() {
            stall_kinds.push((
                "mass",
                &run.stalls.mass,
                colors.color(FlowCategory::Mex.color_token()),
            ));
        }
        if !run.stalls.energy.is_empty() {
            stall_kinds.push((
                "energy",
                &run.stalls.energy,
                colors.color(FlowCategory::Power.color_token()),
            ));
        }
        let strips_h = if stall_kinds.is_empty() {
            0.0
        } else {
            stall_kinds.len() as f32 * (STRIP_H + 1.0) + 3.0
        };
        let lanes_top = TOP + strips_h;

        let plot_w = ((duration_ms / 60_000.0) as f32 * 260.0).max(560.0);
        let svg_w = label_w + plot_w + PAD_R;
        let svg_h = lanes.len() as f32 * ROW_H + lanes_top + 6.0;

        let x_of = |ms: f64| label_w + ((ms / duration_ms) as f32) * plot_w;
        let mid_of = |row: usize| lanes_top + row as f32 * ROW_H + ROW_H / 2.0;

        let mut ticks = Vec::new();
        let mut tick = 0.0;
        while tick <= duration_ms {
            ticks.push(tick);
            tick += 60_000.0;
        }

        let hovered = run.hovered.as_deref();

        // Producer-to-child vertical branches.
        let row_of: HashMap<&str, usize> = lanes
            .iter()
            .enumerate()
            .map(|(row, lane)| (lane.id.as_str(), row))
            .collect();
        struct BranchPaint {
            child_id: String,
            bx: f32,
            mid: f32,
            child_mid: f32,
            color: Hsla,
        }
        let mut branches = Vec::new();
        for (row, lane) in lanes.iter().enumerate() {
            for bar in &lane.bars {
                if let Some(&child_row) = row_of.get(bar.entity_id.as_str()) {
                    branches.push(BranchPaint {
                        child_id: bar.entity_id.clone(),
                        bx: x_of(bar.start),
                        mid: mid_of(row),
                        child_mid: mid_of(child_row),
                        color: category_color(&bar.cat, colors),
                    });
                }
            }
        }

        struct StallBandPaint {
            x0: f32,
            w: f32,
            strip_y: f32,
            color: Hsla,
        }
        let mut stall_paints = Vec::new();
        let mut stall_overlays: Vec<AnyElement> = Vec::new();
        for (strip_ix, &(kind, spans, color)) in stall_kinds.iter().enumerate() {
            let strip_y = TOP + strip_ix as f32 * (STRIP_H + 1.0);
            for (span_ix, span) in spans.iter().enumerate() {
                let x0 = x_of(span.from);
                let w = (x_of(span.to) - x0).max(2.0);
                stall_paints.push(StallBandPaint {
                    x0,
                    w,
                    strip_y,
                    color,
                });
                let label = t_args(
                    if kind == "mass" {
                        "training.build.stallMassSpan"
                    } else {
                        "training.build.stallEnergySpan"
                    },
                    &[("from", &mmss(span.from)), ("to", &mmss(span.to))],
                );
                let tip = label.clone();
                stall_overlays.push(
                    div()
                        .id(("training-flow-stall", strip_ix * 10_000 + span_ix))
                        .absolute()
                        .left(px(x0))
                        .top(px(strip_y - 2.0))
                        .w(px(w.max(6.0)))
                        .h(px(STRIP_H + 4.0))
                        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                        .on_hover(cx.listener(move |this, is_hovered: &bool, _, cx| {
                            if let Some(run) = this.run_analysis.as_mut() {
                                let next = is_hovered.then(|| label.clone());
                                if run.hovered_note != next {
                                    run.hovered_note = next;
                                    cx.notify();
                                }
                            }
                        }))
                        .into_any_element(),
                );
            }
        }

        struct BarPaint {
            start_x: f32,
            width: f32,
            color: Hsla,
            unfinished: bool,
        }
        struct LanePaint {
            id: String,
            mid: f32,
            bars: Vec<BarPaint>,
        }
        let lane_paints: Vec<LanePaint> = lanes
            .iter()
            .enumerate()
            .map(|(row, lane)| {
                let mid = mid_of(row);
                let bars = lane
                    .bars
                    .iter()
                    .map(|bar| {
                        let start_x = x_of(bar.start);
                        let end_x = x_of(bar.end.unwrap_or(duration_ms));
                        BarPaint {
                            start_x,
                            width: (end_x - start_x).max(2.0),
                            color: category_color(&bar.cat, colors),
                            unfinished: bar.end.is_none(),
                        }
                    })
                    .collect();
                LanePaint {
                    id: lane.id.clone(),
                    mid,
                    bars,
                }
            })
            .collect();

        let grid_xs: Vec<f32> = ticks.iter().map(|&tick| x_of(tick)).collect();
        let grid_color = colors.border.opacity(0.5);
        let rail_color = colors.border;
        let hovered_owned = hovered.map(str::to_owned);

        let flow_canvas = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let origin = bounds.origin;
                let at = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));

                // 1. Vertical minute gridlines (shared with the replay build flow).
                paint_time_grid(
                    origin,
                    &grid_xs,
                    TOP - 4.0,
                    (svg_h - (TOP - 4.0)).max(0.0),
                    grid_color,
                    window,
                );

                // 2. Stall background washes and top indicator strips.
                for stall in &stall_paints {
                    window.paint_quad(fill(
                        Bounds::new(
                            at(stall.x0, lanes_top),
                            size(px(stall.w), px((svg_h - lanes_top).max(0.0))),
                        ),
                        stall.color.opacity(0.08),
                    ));
                    window.paint_quad(quad(
                        Bounds::new(at(stall.x0, stall.strip_y), size(px(stall.w), px(STRIP_H))),
                        px(1.0),
                        stall.color.opacity(0.8),
                        px(0.0),
                        stall.color.opacity(0.0),
                        BorderStyle::Solid,
                    ));
                }

                // 3. Producer-to-child vertical branches (shared with the replay build flow).
                for b in &branches {
                    let hot = hovered_owned.as_deref() == Some(b.child_id.as_str());
                    let dim = hovered_owned.is_some() && !hot;
                    paint_branch_connector(
                        origin,
                        b.bx,
                        b.mid,
                        b.child_mid,
                        None,
                        b.color,
                        if hot { 2.0 } else { 1.0 },
                        if dim { 0.12 } else { 0.45 },
                        window,
                    );
                }

                // 4. Lanes: horizontal rail, duration bars (shared with the replay build flow), and start nodes.
                for lp in &lane_paints {
                    let lane_alpha = if hovered_owned.is_some()
                        && hovered_owned.as_deref() != Some(lp.id.as_str())
                    {
                        0.3
                    } else {
                        1.0
                    };
                    paint_lane_rail(
                        origin,
                        label_w,
                        svg_w - PAD_R,
                        lp.mid,
                        1.0,
                        rail_color.opacity(lane_alpha),
                        window,
                    );
                    for bar in &lp.bars {
                        let bar_alpha = if bar.unfinished { 0.45 } else { 0.75 } * lane_alpha;
                        paint_duration_bar(
                            origin,
                            bar.start_x,
                            lp.mid,
                            bar.width,
                            6.0,
                            bar.color.opacity(bar_alpha),
                            None,
                            window,
                        );
                        // Circular build-start node.
                        window.paint_quad(quad(
                            Bounds::new(
                                at(bar.start_x - NODE_R, lp.mid - NODE_R),
                                size(px(NODE_R * 2.0), px(NODE_R * 2.0)),
                            ),
                            px(NODE_R),
                            bar.color.opacity(lane_alpha),
                            px(0.0),
                            bar.color.opacity(0.0),
                            BorderStyle::Solid,
                        ));
                    }
                }
            },
        )
        .absolute()
        .inset_0();

        let time_labels = ticks.iter().map(|&tick| {
            let gx = x_of(tick);
            div()
                .absolute()
                .left(px((gx - 22.0).max(label_w - 10.0)))
                .top(px(1.0))
                .w(px(44.0))
                .flex()
                .justify_center()
                .text_size(px(11.))
                .text_color(colors.muted)
                .whitespace_nowrap()
                .child(mmss(tick))
        });

        let mut lane_overlays: Vec<AnyElement> = Vec::new();
        for (row, lane) in lanes.iter().enumerate() {
            let row_y = lanes_top + row as f32 * ROW_H;
            let mid = mid_of(row);
            let lane_id = lane.id.clone();
            let dimmed = hovered.is_some() && hovered != Some(lane.id.as_str());
            let full_name = lane.name.clone();
            let short_name = ellipsize(&lane.name, label_chars);

            // Row-wide hover band + right-aligned label in the left gutter.
            let hover_id = lane_id.clone();
            lane_overlays.push(
                div()
                    .id(("training-flow-lane", row))
                    .absolute()
                    .left(px(0.0))
                    .top(px(row_y))
                    .w(px(svg_w))
                    .h(px(ROW_H))
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, is_hovered: &bool, _, cx| {
                        if let Some(run) = this.run_analysis.as_mut() {
                            if *is_hovered {
                                if run.hovered.as_deref() != Some(hover_id.as_str()) {
                                    run.hovered = Some(hover_id.clone());
                                    cx.notify();
                                }
                            } else if run.hovered.as_deref() == Some(hover_id.as_str()) {
                                run.hovered = None;
                                cx.notify();
                            }
                        }
                    }))
                    .child(
                        div()
                            .id(("training-flow-lbl", row))
                            .w(px((label_w - LABEL_GAP).max(16.0)))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_end()
                            .text_size(px(11.))
                            .text_color(colors.muted)
                            .opacity(if dimmed { 0.3 } else { 1.0 })
                            .whitespace_nowrap()
                            .tooltip(move |window, cx| {
                                Tooltip::new(full_name.clone()).build(window, cx)
                            })
                            .child(short_name),
                    )
                    .into_any_element(),
            );

            // Bar hover targets for individual build tooltips & readout.
            for (bar_ix, bar) in lane.bars.iter().enumerate() {
                let start_x = x_of(bar.start);
                let end_x = x_of(bar.end.unwrap_or(duration_ms));
                let hit_w = (end_x - start_x).max(NODE_R * 2.0);
                let label = match bar.end {
                    Some(end) => t_args(
                        "training.build.barSpan",
                        &[
                            ("name", &bar.name),
                            ("from", &mmss(bar.start)),
                            ("to", &mmss(end)),
                        ],
                    ),
                    None => format!("{} \u{00b7} {}", bar.name, mmss(bar.start)),
                };
                let tip = label.clone();
                let bar_lane_id = lane_id.clone();
                lane_overlays.push(
                    div()
                        .id(("training-flow-bar", row * 100_000 + bar_ix))
                        .absolute()
                        .left(px(start_x - NODE_R))
                        .top(px(mid - NODE_R - 2.0))
                        .w(px(hit_w + NODE_R))
                        .h(px(NODE_R * 2.0 + 4.0))
                        .cursor_pointer()
                        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                        .on_hover(cx.listener(move |this, is_hovered: &bool, _, cx| {
                            if let Some(run) = this.run_analysis.as_mut() {
                                if *is_hovered {
                                    run.hovered = Some(bar_lane_id.clone());
                                    run.hovered_note = Some(label.clone());
                                } else {
                                    if run.hovered_note.as_deref() == Some(label.as_str()) {
                                        run.hovered_note = None;
                                    }
                                    if run.hovered.as_deref() == Some(bar_lane_id.as_str()) {
                                        run.hovered = None;
                                    }
                                }
                                cx.notify();
                            }
                        }))
                        .into_any_element(),
                );
            }
        }

        let legend = (!stall_kinds.is_empty()).then(|| {
            div()
                .flex()
                .flex_wrap()
                .gap(colors.space(3))
                .px(colors.space(3))
                .py(colors.space(2))
                .border_t_1()
                .border_color(colors.border)
                .text_size(px(11.))
                .text_color(colors.muted)
                .children(stall_kinds.iter().map(|&(kind, _, color)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(div().size(px(8.)).rounded(px(2.)).bg(color))
                        .child(t(if kind == "mass" {
                            "training.build.stallMass"
                        } else {
                            "training.build.stallEnergy"
                        }))
                }))
        });

        div()
            .flex()
            .flex_col()
            .w_full()
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("md"))
            .overflow_hidden()
            .child(
                div()
                    .id("training-flow-scroll")
                    .role(Role::Image)
                    .aria_label(t("training.build.chartLabel"))
                    .w_full()
                    .overflow_x_scroll()
                    .child(
                        div()
                            .relative()
                            .w(px(svg_w))
                            .h(px(svg_h))
                            .child(flow_canvas)
                            .children(time_labels)
                            .children(lane_overlays)
                            .children(stall_overlays),
                    ),
            )
            .children(legend)
    }

    fn render_run_map_section(
        &mut self,
        resource: &TrainingResource,
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(run) = self.run_analysis.as_ref() else {
            return div();
        };
        let Some(env) = run.env.as_ref() else {
            return div();
        };
        let heading = div()
            .text_size(px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.muted)
            .child(t("training.run.map").to_uppercase());

        let (Some(size_x), Some(size_z)) = (env.meta.map.size_x, env.meta.map.size_z) else {
            return div()
                .flex()
                .flex_col()
                .gap(colors.space(2))
                .child(heading)
                .child(
                    div()
                        .id("training-run-no-map-size")
                        .text_size(px(13.))
                        .text_color(colors.muted)
                        .child(t("training.run.noMapSize")),
                );
        };

        let legend = div()
            .flex()
            .flex_wrap()
            .gap(colors.space(2))
            .text_size(px(11.))
            .children(
                run.cat_counts
                    .iter()
                    .enumerate()
                    .map(|(ix, (cat, &count))| {
                        let checked = run.active_cats.contains(cat);
                        let cat_owned = cat.clone();
                        let swatch = category_color(cat, colors);
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(
                                Checkbox::new(("training-run-cat", ix))
                                    .checked(checked)
                                    .on_click(cx.listener(
                                        move |this, is_checked: &bool, _, cx| {
                                            if let Some(run) = this.run_analysis.as_mut() {
                                                if *is_checked {
                                                    run.active_cats.insert(cat_owned.clone());
                                                } else {
                                                    run.active_cats.remove(&cat_owned);
                                                }
                                                cx.notify();
                                            }
                                        },
                                    )),
                            )
                            .child(div().size(px(8.)).rounded(px(2.)).bg(swatch))
                            .child(div().text_color(colors.muted).child(cat_label(cat)))
                            .child(div().text_color(colors.subtle).child(count.to_string()))
                    }),
            );

        // Prepare canvas paint data from `env` and `run`.
        let playable = env.meta.map.playable.filter(|rect| {
            (rect.x1 - rect.x0 - size_x).abs() > f64::EPSILON
                || (rect.z1 - rect.z0 - size_z).abs() > f64::EPSILON
        });
        let mass: Vec<(f64, f64)> = env
            .markers
            .iter()
            .filter(|m| m.kind == "Mass")
            .map(|m| (m.x, m.z))
            .collect();
        let hydro: Vec<(f64, f64)> = env
            .markers
            .iter()
            .filter(|m| m.kind == "Hydrocarbon")
            .map(|m| (m.x, m.z))
            .collect();
        let spawns: Vec<(f64, f64)> = env
            .markers
            .iter()
            .filter(|m| m.kind == "Blank Marker" || m.kind == "Spawn")
            .map(|m| (m.x, m.z))
            .collect();

        struct RoutePaint {
            id: String,
            color: Hsla,
            all_points: Vec<(f64, f64)>,
            travel: Vec<Vec<(f64, f64)>>,
            reclaim: Vec<Vec<(f64, f64)>>,
        }
        let routes: Vec<RoutePaint> = run
            .paths
            .iter()
            .filter(|p| run.active_cats.contains(&p.path.cat))
            .map(|p| RoutePaint {
                id: p.path.id.clone(),
                color: category_color(&p.path.cat, colors),
                all_points: p.path.points.iter().map(|pt| (pt.x, pt.z)).collect(),
                travel: p.geometry.travel.clone(),
                reclaim: p.geometry.reclaim.clone(),
            })
            .collect();

        let caption = match run
            .hovered
            .as_deref()
            .and_then(|id| run.paths.iter().find(|p| p.path.id == id))
        {
            Some(p) => t_args(
                "training.run.pathSummary",
                &[
                    ("name", &p.path.name),
                    ("ordinal", &p.path.ordinal.to_string()),
                    ("from", &mmss(p.path.birth)),
                ],
            ),
            None => t_args(
                "training.run.mapSummary",
                &[
                    ("map", &env.meta.map.name),
                    (
                        "size",
                        &format!("{}x{}", format_dimension(size_x), format_dimension(size_z)),
                    ),
                    ("mass", &mass.len().to_string()),
                    ("hydro", &hydro.len().to_string()),
                ],
            ),
        };

        let hovered_owned = run.hovered.clone();
        let map_bounds = run.map_bounds.clone();
        let playable_color = colors.color("faction-uef");
        let mass_color = colors.color("on-picture");
        let hydro_color = colors.color(FlowCategory::Power.color_token());
        let spawn_color = colors.color("on-picture");
        let halo_color = colors.color("picture-backdrop");
        let reclaim_color = reclaim_leg_color(colors);

        let overlay_canvas = canvas(
            move |bounds, _, _| {
                map_bounds.set(Some(bounds));
            },
            move |bounds, _, window, _| {
                let w = f32::from(bounds.size.width);
                let h = f32::from(bounds.size.height);
                if w <= 0.0 || h <= 0.0 {
                    return;
                }
                let sx = w / size_x as f32;
                let sz = h / size_z as f32;
                let to_pt = |wx: f64, wz: f64| {
                    point(
                        bounds.origin.x + px(wx as f32 * sx),
                        bounds.origin.y + px(wz as f32 * sz),
                    )
                };
                let unit_px = (w / 42.0).max(2.0);
                let stroke_px = (w / 330.0).max(1.25);

                // Playable rect when smaller than declared map.
                if let Some(rect) = playable {
                    let dash_w = (w / 90.0).max(3.0);
                    let stroke_w = (w / 300.0).max(1.0);
                    let p00 = to_pt(rect.x0, rect.z0);
                    let p10 = to_pt(rect.x1, rect.z0);
                    let p11 = to_pt(rect.x1, rect.z1);
                    let p01 = to_pt(rect.x0, rect.z1);
                    for (a, b) in [(p00, p10), (p10, p11), (p11, p01), (p01, p00)] {
                        paint_dashed_segment(
                            a,
                            b,
                            dash_w,
                            stroke_w,
                            playable_color.opacity(0.7),
                            window,
                        );
                    }
                }

                // Mass markers: hollow circles.
                let mass_r = (unit_px * 0.28).max(2.5);
                for &(mx, mz) in &mass {
                    paint_ring(
                        to_pt(mx, mz),
                        mass_r,
                        stroke_px,
                        mass_color.opacity(0.85),
                        window,
                    );
                }

                // Hydrocarbon markers: hollow squares.
                let hydro_half = (unit_px * 0.3).max(2.5);
                for &(hx, hz) in &hydro {
                    let center = to_pt(hx, hz);
                    window.paint_quad(quad(
                        Bounds::new(
                            point(center.x - px(hydro_half), center.y - px(hydro_half)),
                            size(px(hydro_half * 2.0), px(hydro_half * 2.0)),
                        ),
                        px(0.0),
                        hydro_color.opacity(0.0),
                        px(stroke_px),
                        hydro_color.opacity(0.85),
                        BorderStyle::Solid,
                    ));
                }

                // Spawn markers: translucent filled dots.
                let spawn_r = (unit_px * 0.22).max(2.0);
                for &(sp_x, sp_z) in &spawns {
                    let center = to_pt(sp_x, sp_z);
                    window.paint_quad(quad(
                        Bounds::new(
                            point(center.x - px(spawn_r), center.y - px(spawn_r)),
                            size(px(spawn_r * 2.0), px(spawn_r * 2.0)),
                        ),
                        px(spawn_r),
                        spawn_color.opacity(0.6),
                        px(0.0),
                        spawn_color.opacity(0.0),
                        BorderStyle::Solid,
                    ));
                }

                // Unit routes: dark halo under travel + reclaim legs.
                let halo_w = (w / 150.0).max(2.6);
                let hot_w = (w / 190.0).max(2.2);
                for route in &routes {
                    let hot = hovered_owned.as_deref() == Some(route.id.as_str());
                    let dimmed = hovered_owned.is_some() && !hot;
                    paint_polyline(
                        &route.all_points,
                        &to_pt,
                        halo_w,
                        halo_color.opacity(if dimmed { 0.12 } else { 0.5 }),
                        window,
                    );
                    let line_w = if hot { hot_w } else { stroke_px };
                    let alpha = if dimmed { 0.25 } else { 1.0 };
                    for run in &route.travel {
                        paint_polyline(run, &to_pt, line_w, route.color.opacity(alpha), window);
                    }
                    for run in &route.reclaim {
                        paint_polyline(run, &to_pt, line_w, reclaim_color.opacity(alpha), window);
                    }
                }
            },
        )
        .absolute()
        .inset_0();

        let background = self.run_map_background(resource, cx);

        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(heading)
            .child(legend)
            .child(
                div()
                    .id("training-run-map-canvas")
                    .role(Role::Image)
                    .aria_label(caption.clone())
                    .relative()
                    .w_full()
                    .aspect_ratio((size_x / size_z) as f32)
                    .rounded(colors.radius("md"))
                    .overflow_hidden()
                    .bg(colors.surface)
                    .border_1()
                    .border_color(colors.border)
                    .cursor_pointer()
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        let next = this
                            .run_analysis
                            .as_ref()
                            .and_then(|run| run.hit_test_route(event.position));
                        if let Some(run) = this.run_analysis.as_mut() {
                            if run.hovered != next {
                                run.hovered = next;
                                cx.notify();
                            }
                        }
                    }))
                    .on_hover(cx.listener(|this, is_hovered: &bool, _, cx| {
                        if !*is_hovered {
                            if let Some(run) = this.run_analysis.as_mut() {
                                if run.hovered.is_some() {
                                    run.hovered = None;
                                    cx.notify();
                                }
                            }
                        }
                    }))
                    .children(background)
                    .child(overlay_canvas),
            )
            .child(
                div()
                    .min_h(px(16.))
                    .text_size(px(11.))
                    .text_color(colors.muted)
                    .child(caption),
            )
    }

    fn run_map_background(
        &mut self,
        resource: &TrainingResource,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let stated = model::art_candidates(resource)
            .into_iter()
            .find(|url| !url.is_empty());
        if let Some(url) = stated.filter(|_| !resource.maps.is_empty()) {
            return Some(
                crate::http::pictures::img(url)
                    .size_full()
                    .object_fit(ObjectFit::Fill)
                    .into_any_element(),
            );
        }
        let first_map = resource
            .maps
            .iter()
            .map(|m| m.trim())
            .find(|m| !m.is_empty())?;
        Some(
            self.map_previews
                .image(&self.core, &self.map_index, first_map, true, cx),
        )
    }
}

fn paint_polyline(
    pts: &[(f64, f64)],
    to_pt: &impl Fn(f64, f64) -> Point<Pixels>,
    stroke_w: f32,
    color: Hsla,
    window: &mut Window,
) {
    let Some((first, rest)) = pts.split_first() else {
        return;
    };
    if rest.is_empty() {
        return;
    }
    let mut path = PathBuilder::stroke(px(stroke_w));
    path.move_to(to_pt(first.0, first.1));
    for &(x, z) in rest {
        path.line_to(to_pt(x, z));
    }
    if let Ok(built) = path.build() {
        window.paint_path(built, color);
    }
}

fn paint_ring(center: Point<Pixels>, radius: f32, stroke_w: f32, color: Hsla, window: &mut Window) {
    const SEGMENTS: usize = 16;
    let mut path = PathBuilder::stroke(px(stroke_w));
    for i in 0..=SEGMENTS {
        let angle = (i as f32 / SEGMENTS as f32) * std::f32::consts::TAU;
        let pt = point(
            center.x + px(radius * angle.cos()),
            center.y + px(radius * angle.sin()),
        );
        if i == 0 {
            path.move_to(pt);
        } else {
            path.line_to(pt);
        }
    }
    if let Ok(built) = path.build() {
        window.paint_path(built, color);
    }
}

fn paint_dashed_segment(
    a: Point<Pixels>,
    b: Point<Pixels>,
    dash: f32,
    stroke_w: f32,
    color: Hsla,
    window: &mut Window,
) {
    let dx = f32::from(b.x - a.x);
    let dy = f32::from(b.y - a.y);
    let len = (dx * dx + dy * dy).sqrt();
    if len <= 0.5 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let mut pos = 0.0;
    while pos < len {
        let end = (pos + dash).min(len);
        let mut seg = PathBuilder::stroke(px(stroke_w));
        seg.move_to(point(a.x + px(ux * pos), a.y + px(uy * pos)));
        seg.line_to(point(a.x + px(ux * end), a.y + px(uy * end)));
        if let Ok(built) = seg.build() {
            window.paint_path(built, color);
        }
        pos += dash * 2.0;
    }
}
