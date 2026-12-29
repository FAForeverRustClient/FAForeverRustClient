//! Activity chart tab: rolling actions-per-minute lines per player with
//! interactive time cursor and per-minute order breakdown readout.
//!
//! Ported from `ui/src/features/replays/analysis/ReplayActivityChart.tsx`.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use faf_domain::state::ReplayAnalysis;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args, t_count};
use crate::theme::tokens;

use super::model::{
    activity_series, chart_players, command_name, format_game_time, index_orders,
    orders_in_window_indexed, peak_of, player_color_hsla, ActivitySeries, AnalysedPlayer,
    ACTIVITY_WINDOW_TICKS,
};
use super::{chart_frame, ReplayInsightsDialog};

const NORMAL_HEIGHT: f32 = 264.;
const ZOOMED_HEIGHT: f32 = 420.;
const PAD_LEFT: f32 = 46.;
const PAD_RIGHT: f32 = 14.;
const PAD_TOP: f32 = 10.;
const PAD_BOTTOM: f32 = 24.;
const FALLBACK_WIDTH: f32 = 860.;

#[derive(Default)]
pub(super) struct ActivityChartState {
    source_key: Option<(String, u32, usize, usize)>,
    players: Vec<AnalysedPlayer>,
    series: Rc<BTreeMap<i32, ActivitySeries>>,
    peak: u32,
    /// Positions in the analysis's own orders.
    indexed_orders: Vec<u32>,
    hidden: HashSet<i32>,
    pub(super) hover_tick: Option<u32>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl ActivityChartState {
    pub fn sync(&mut self, analysis: &ReplayAnalysis) {
        let key = (
            analysis.key.clone(),
            analysis.ticks,
            analysis.activity.len(),
            analysis.orders.len(),
        );
        if self.source_key.as_ref() == Some(&key) {
            return;
        }
        self.players = chart_players(analysis);
        self.series = Rc::new(activity_series(&analysis.activity, analysis.ticks));
        self.peak = peak_of(self.series.values());
        self.indexed_orders = index_orders(&analysis.orders);
        self.hidden.clear();
        self.hover_tick = None;
        self.source_key = Some(key);
    }

    fn track_mouse(&mut self, position: Point<Pixels>, total_ticks: u32) -> bool {
        let Some(bounds) = self.bounds.get() else {
            return false;
        };
        let width = f32::from(bounds.size.width);
        let plot_width = (width - PAD_LEFT - PAD_RIGHT).max(1.0);
        let local_x = f32::from(position.x - bounds.origin.x);
        let ratio = ((local_x - PAD_LEFT) / plot_width).clamp(0.0, 1.0);
        let max_tick = total_ticks.saturating_sub(1);
        let next = Some(((ratio * total_ticks as f32).round() as u32).min(max_tick));
        if self.hover_tick != next {
            self.hover_tick = next;
            true
        } else {
            false
        }
    }

    pub fn render(
        &mut self,
        analysis: &ReplayAnalysis,
        zoomed: bool,
        away: bool,
        cx: &mut Context<ReplayInsightsDialog>,
    ) -> AnyElement {
        self.sync(analysis);
        let colors = tokens(cx).clone();
        if self.peak == 0 {
            return div()
                .py(colors.space(4))
                .text_color(colors.muted)
                .child(t("replays.insights.noActivity"))
                .into_any_element();
        }

        let height = if zoomed { ZOOMED_HEIGHT } else { NORMAL_HEIGHT };
        let total_ticks = analysis.ticks.max(1);
        let peak = self.peak.max(1);
        let grid_values: Vec<u32> = [0.0_f64, 0.25, 0.5, 0.75, 1.0]
            .into_iter()
            .map(|share| (f64::from(peak) * share).round() as u32)
            .collect();
        let x_shares = [0.0_f64, 0.25, 0.5, 0.75, 1.0];

        let visible_players: Vec<&AnalysedPlayer> = self
            .players
            .iter()
            .filter(|player| !self.hidden.contains(&player.source))
            .collect();
        let summary = format!(
            "{}: {} players shown, peak {} APM, duration {}",
            t("replays.insights.graphAria"),
            visible_players.len(),
            peak,
            format_game_time(analysis.ticks),
        );

        // A cursor move repaints the chart. Retain the immutable series for
        // that paint instead of copying every player's samples into the canvas.
        let series = self.series.clone();
        let lines_data: Vec<_> = visible_players
            .iter()
            .map(|player| (player_color_hsla(player.color_index), player.source))
            .collect();

        let hover_tick = self.hover_tick;
        let bounds_cell = self.bounds.clone();
        let grid_for_paint = grid_values.clone();
        let paint_colors = colors.clone();
        let plot_canvas = canvas(
            move |bounds, _, _| bounds_cell.set(Some(bounds)),
            move |bounds, _, window, _| {
                let width = f32::from(bounds.size.width).max(PAD_LEFT + PAD_RIGHT + 1.0);
                let plot_w = width - PAD_LEFT - PAD_RIGHT;
                let plot_h = (height - PAD_TOP - PAD_BOTTOM).max(1.0);
                let origin = bounds.origin;
                let at = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));
                let x_of = |tick: u32| PAD_LEFT + (tick as f32 / total_ticks as f32) * plot_w;
                let y_of = |value: u32| PAD_TOP + plot_h - (value as f32 / peak as f32) * plot_h;

                for &value in &grid_for_paint {
                    let y = y_of(value);
                    window.paint_quad(fill(
                        Bounds::new(at(PAD_LEFT, y), size(px(plot_w), px(1.0))),
                        paint_colors.border,
                    ));
                }

                for (stroke_color, source) in &lines_data {
                    let Some(ActivitySeries { step, values }) = series.get(source) else {
                        continue;
                    };
                    if values.is_empty() {
                        continue;
                    }
                    let mut builder = PathBuilder::stroke(px(1.5));
                    for (ix, &value) in values.iter().enumerate() {
                        let pt = at(x_of((ix as u32).saturating_mul(*step)), y_of(value));
                        if ix == 0 {
                            builder.move_to(pt);
                        } else {
                            builder.line_to(pt);
                        }
                    }
                    if values.len() == 1 {
                        let pt = at(x_of(0) + 0.5, y_of(values[0]));
                        builder.line_to(pt);
                    }
                    if let Ok(path) = builder.build() {
                        window.paint_path(path, *stroke_color);
                    }
                }

                if let Some(tick) = hover_tick {
                    let x = x_of(tick);
                    let mut cursor = PathBuilder::stroke(px(1.0)).dash_array(&[px(3.0), px(3.0)]);
                    cursor.move_to(at(x, PAD_TOP));
                    cursor.line_to(at(x, PAD_TOP + plot_h));
                    if let Ok(path) = cursor.build() {
                        window.paint_path(path, paint_colors.text.opacity(0.8));
                    }
                }
            },
        )
        .absolute()
        .inset_0();

        let plot_h = (height - PAD_TOP - PAD_BOTTOM).max(1.0);
        let y_of = |value: u32| PAD_TOP + plot_h - (value as f32 / peak as f32) * plot_h;
        let _known_width = self
            .bounds
            .get()
            .map_or(FALLBACK_WIDTH, |bounds| f32::from(bounds.size.width));

        let y_labels = grid_values.iter().map(|&value| {
            div()
                .absolute()
                .left_0()
                .w(px(PAD_LEFT - 8.0))
                .top(px(y_of(value) - 7.0))
                .flex()
                .justify_end()
                .text_size(px(11.))
                .text_color(colors.muted)
                .whitespace_nowrap()
                .child(value.to_string())
        });

        let x_labels = div()
            .absolute()
            .left(px(PAD_LEFT))
            .right(px(PAD_RIGHT))
            .top(px(height - PAD_BOTTOM + 4.0))
            .flex()
            .justify_between()
            .children(x_shares.into_iter().map(|share| {
                let tick = (f64::from(analysis.ticks) * share).round() as u32;
                div()
                    .text_size(px(11.))
                    .text_color(colors.muted)
                    .whitespace_nowrap()
                    .child(format_game_time(tick))
            }));

        let ticks_for_move = analysis.ticks;
        let plot_surface = div()
            .id(if zoomed {
                "replay-activity-plot-zoom"
            } else {
                "replay-activity-plot"
            })
            .role(Role::Image)
            .aria_label(summary)
            .relative()
            .w_full()
            .h(px(height))
            .bg(colors.bg)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("md"))
            .overflow_hidden()
            .child(plot_canvas)
            .children(y_labels)
            .child(x_labels)
            .on_mouse_move(cx.listener(move |dialog, event: &MouseMoveEvent, _, cx| {
                if dialog
                    .activity_chart
                    .track_mouse(event.position, ticks_for_move)
                {
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|dialog, hovered: &bool, _, cx| {
                if !*hovered && dialog.activity_chart.hover_tick.take().is_some() {
                    cx.notify();
                }
            }));

        let legend = div().flex().flex_wrap().gap(colors.space(1)).children(
            self.players.iter().enumerate().map(|(ix, player)| {
                let source = player.source;
                let off = self.hidden.contains(&source);
                let swatch = player_color_hsla(player.color_index);
                let name = player.name.clone();
                crate::controls::button((if zoomed { "act-leg-z" } else { "act-leg" }, ix))
                    .ghost()
                    .h(px(28.))
                    .px(colors.space(2))
                    .border_1()
                    .border_color(colors.border)
                    .rounded(colors.radius("sm"))
                    .bg(colors.surface)
                    .when(off, |node| node.opacity(0.45))
                    .accessibility_label(name.clone())
                    .on_click(cx.listener(move |dialog, _, _, cx| {
                        let hidden = &mut dialog.activity_chart.hidden;
                        if !hidden.remove(&source) {
                            hidden.insert(source);
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(12.))
                            .child(
                                div()
                                    .size(px(10.))
                                    .rounded(px(2.))
                                    .bg(swatch)
                                    .border_1()
                                    .border_color(colors.border_strong),
                            )
                            .child(name),
                    )
            }),
        );

        let readout = self.render_readout(analysis, zoomed, cx);

        let footer = div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(legend)
            .child(readout)
            .into_any_element();

        chart_frame(
            if zoomed {
                "activity-chart-frame-zoom"
            } else {
                "activity-chart-frame"
            },
            t("replays.insights.graph"),
            (zoomed, away),
            Some(cx.listener(|dialog, _, window, cx| {
                dialog.open_enlarged_chart(super::EnlargedChart::Activity, window, cx);
            })),
            plot_surface.into_any_element(),
            Some(footer),
            cx,
        )
        .into_any_element()
    }

    fn render_readout(
        &self,
        analysis: &ReplayAnalysis,
        zoomed: bool,
        cx: &App,
    ) -> crate::scrollbars::Panel {
        let colors = tokens(cx);
        let container = crate::scrollbars::panel(
            div()
                .id(if zoomed {
                    "replay-activity-readout-zoom"
                } else {
                    "replay-activity-readout"
                })
                .h(px(168.))
                .w_full()
                .overflow_y_scroll()
                .p(colors.space(2))
                .px(colors.space(3))
                .bg(colors.surface)
                .border_1()
                .border_color(colors.border)
                .rounded(colors.radius("md"))
                .flex()
                .flex_col()
                .gap(colors.space(2)),
            None,
        );

        let Some(tick) = self.hover_tick else {
            return container.child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(t("replays.insights.graphHint")),
            );
        };

        let grouped = orders_in_window_indexed(
            &analysis.orders,
            &self.indexed_orders,
            tick,
            ACTIVITY_WINDOW_TICKS,
        );
        let to_tick = tick
            .saturating_add(ACTIVITY_WINDOW_TICKS)
            .min(analysis.ticks);
        let heading = t_args(
            "replays.insights.window",
            &[
                ("from", &format_game_time(tick)),
                ("to", &format_game_time(to_tick)),
            ],
        );

        let player_cards =
            self.players
                .iter()
                .filter(|player| !self.hidden.contains(&player.source))
                .map(|player| {
                    let orders = grouped
                        .get(&player.source)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);
                    let mut counted: HashMap<String, usize> = HashMap::new();
                    for order in orders {
                        let label = if !order.blueprint.is_empty() {
                            order.blueprint.clone()
                        } else {
                            command_name(order.command)
                        };
                        *counted.entry(label).or_insert(0) += 1;
                    }
                    let mut items: Vec<(String, usize)> = counted.into_iter().collect();
                    items.sort_by(|left, right| {
                        right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0))
                    });
                    items.truncate(12);

                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .min_w(px(210.))
                        .flex_1()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(colors.space(2))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(px(12.))
                                        .text_color(player_color_hsla(player.color_index))
                                        .child(player.name.clone()),
                                )
                                .child(div().text_size(px(11.)).text_color(colors.muted).child(
                                    t_count("replays.insights.actionCount", orders.len() as i64),
                                )),
                        )
                        .child(div().flex().flex_wrap().gap(px(4.)).children(
                            items.into_iter().map(|(label, count)| {
                                div()
                                    .px(px(6.))
                                    .py(px(2.))
                                    .rounded(colors.radius("sm"))
                                    .bg(colors.surface_raised)
                                    .border_1()
                                    .border_color(colors.border)
                                    .text_size(px(11.))
                                    .flex()
                                    .gap(px(4.))
                                    .child(label)
                                    .when(count > 1, |node| {
                                        node.child(
                                            div()
                                                .text_color(colors.muted)
                                                .child(format!("x{count}")),
                                        )
                                    })
                            }),
                        ))
                });

        container
            .child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.muted)
                    .child(heading.to_uppercase()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(colors.space(3))
                    .children(player_cards),
            )
    }
}
