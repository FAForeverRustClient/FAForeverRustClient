//! Activity chart tab: rolling actions-per-minute lines per player with
//! interactive time cursor and, under it, what each player ordered in that minute
//! in the pictures of the game.
//!
//! Ported from `ui/src/features/replays/analysis/ReplayActivityChart.tsx`.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use faf_domain::state::ReplayAnalysis;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args, t_count};
use crate::theme::tokens;

use super::icons::icon_chain;
use super::layout::{empty_state, player_pill};
use super::model::{
    activity_series, chart_players, command_name, command_symbol, format_game_time, index_orders,
    mirror_rows, orders_in_window_indexed, peak_of, player_color_hsla, sort_by_position,
    spaced_words, ActivitySeries, AnalysedPlayer, ACTIVITY_WINDOW_TICKS,
};
use super::{chart_frame, ReplayInsightsDialog};

/// Where the readout finds the pictures and names of units.
#[derive(Clone)]
pub(super) struct UnitArt {
    pub game_path: String,
    /// By upper-case blueprint id.
    pub names: Rc<HashMap<String, String>>,
}

const PAD_LEFT: f32 = 46.;
const PAD_RIGHT: f32 = 14.;
const PAD_TOP: f32 = 10.;
const PAD_BOTTOM: f32 = 24.;
/// From this chart width on, the readout has two cards beside each other.
const PAIRS_FROM: f32 = 640.;

/// A player's name and the places for pictures beside it, in the readout.
const NAME_WIDTH: f32 = 128.;
const CHIP_WIDTH: f32 = 62.;
const CHIP_HEIGHT: f32 = 30.;
const CHIP_GAP: f32 = 4.;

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
        sort_by_position(&mut self.players);
        self.series = Rc::new(activity_series(&analysis.activity, analysis.ticks));
        self.peak = peak_of(self.series.values());
        self.indexed_orders = index_orders(&analysis.orders);
        self.hidden.clear();
        // The opening, until the pointer picks another minute.
        self.hover_tick = Some(0);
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
        // Whole minutes: the readout changes once a minute, not with every
        // pixel the pointer moves.
        let tick = ((ratio * total_ticks as f32) as u32).min(total_ticks.saturating_sub(1));
        let next = Some(tick / ACTIVITY_WINDOW_TICKS * ACTIVITY_WINDOW_TICKS);
        if self.hover_tick != next {
            self.hover_tick = next;
            true
        } else {
            false
        }
    }

    /// The width and height are the plot's. With `zoomed` the plot shares the
    /// height with the readout under it: there both are to be seen at once.
    pub fn render(
        &mut self,
        analysis: &ReplayAnalysis,
        (width, height): (f32, f32),
        (zoomed, away): (bool, bool),
        art: &UnitArt,
        cx: &mut Context<ReplayInsightsDialog>,
    ) -> AnyElement {
        self.sync(analysis);
        let colors = tokens(cx).clone();
        if self.peak == 0 {
            return empty_state("activity", t("replays.insights.noActivity"), cx)
                .into_any_element();
        }

        let cards = card_rows(&self.shown_players(), width).len();
        let mut lines = card_lines(cards, zoomed);
        let plot_beside = |lines| height - 40. - cards as f32 * (card_height(lines) + 8.);
        if zoomed && plot_beside(lines) < 240. {
            lines = 1;
        }
        let height = if zoomed {
            plot_beside(lines).max(180.)
        } else {
            height
        };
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
                    let mut builder = PathBuilder::stroke(px(2.));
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
                    let (from, to) = (
                        x_of(tick),
                        x_of((tick + ACTIVITY_WINDOW_TICKS).min(total_ticks)),
                    );
                    window.paint_quad(fill(
                        Bounds::new(at(from, PAD_TOP), size(px(to - from), px(plot_h))),
                        paint_colors.text.opacity(0.1),
                    ));
                }
            },
        )
        .absolute()
        .inset_0();

        let plot_h = (height - PAD_TOP - PAD_BOTTOM).max(1.0);
        let y_of = |value: u32| PAD_TOP + plot_h - (value as f32 / peak as f32) * plot_h;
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
            }));

        let legend = div().flex().flex_wrap().gap(colors.space(2)).children(
            self.players.iter().enumerate().map(|(ix, player)| {
                let source = player.source;
                let off = self.hidden.contains(&source);
                player_pill(
                    (if zoomed { "act-leg-z" } else { "act-leg" }, ix),
                    player.name.clone(),
                    player_color_hsla(player.color_index),
                    off,
                    cx,
                )
                .on_click(cx.listener(move |dialog, _, _, cx| {
                    let hidden = &mut dialog.activity_chart.hidden;
                    if !hidden.remove(&source) {
                        hidden.insert(source);
                    }
                    cx.notify();
                }))
            }),
        );

        let readout = self.render_readout(analysis, art, (width, lines), zoomed, cx);

        chart_frame(
            if zoomed {
                "activity-chart-frame-zoom"
            } else {
                "activity-chart-frame"
            },
            (t("replays.insights.graph"), Some(legend.into_any_element())),
            (zoomed, away),
            Some(cx.listener(|dialog, _, window, cx| {
                dialog.open_enlarged_chart(super::EnlargedChart::Activity, window, cx);
            })),
            plot_surface.into_any_element(),
            Some(readout.into_any_element()),
            cx,
        )
        .into_any_element()
    }

    fn shown_players(&self) -> Vec<AnalysedPlayer> {
        self.players
            .iter()
            .filter(|player| !self.hidden.contains(&player.source))
            .cloned()
            .collect()
    }

    /// The minute under the cursor: a card per player with the units and
    /// commands they ordered most. The cards keep their size and the kinds
    /// their order, so that nothing moves from one minute to the next but the
    /// pictures themselves.
    fn render_readout(
        &self,
        analysis: &ReplayAnalysis,
        art: &UnitArt,
        (width, lines): (f32, usize),
        zoomed: bool,
        cx: &App,
    ) -> Div {
        let colors = tokens(cx);
        let tick = self.hover_tick.unwrap_or(0);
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

        let shown = self.shown_players();
        let pairs = card_rows(&shown, width);
        // A card's width less its padding and the name.
        let card = if width >= PAIRS_FROM {
            (width - 8.) / 2.
        } else {
            width
        };
        let room = card - 16. - NAME_WIDTH - 10.;
        let per_line = (((room + CHIP_GAP) / (CHIP_WIDTH + CHIP_GAP)) as usize).max(2);
        let places = per_line * lines;
        let card_height = card_height(lines);
        let line =
            |ix: usize| {
                let player = &shown[ix];
                let orders = grouped
                    .get(&player.source)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let mut counted: HashMap<Ordered, usize> = HashMap::new();
                for order in orders {
                    let what = if !order.blueprint.is_empty() {
                        Ordered::Unit(order.blueprint.to_ascii_uppercase())
                    } else if !order.enhancement.is_empty() {
                        Ordered::Enhancement(order.enhancement.clone())
                    } else {
                        Ordered::Command(order.command)
                    };
                    *counted.entry(what).or_insert(0) += 1;
                }
                let mut items: Vec<(Ordered, usize)> = counted.into_iter().collect();
                items
                    .sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
                let more = if items.len() > places {
                    items.split_off(places - 1).len()
                } else {
                    0
                };
                items.sort_by(|left, right| left.0.cmp(&right.0));
                div()
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .h(px(card_height))
                    .overflow_hidden()
                    .p(px(8.))
                    .rounded(colors.radius("md"))
                    .bg(colors.bg)
                    .child(
                        div()
                            .w(px(NAME_WIDTH))
                            .flex_none()
                            .pl(px(8.))
                            .border_l_2()
                            .border_color(player_color_hsla(player.color_index))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(player.name.clone()),
                            )
                            .child(div().text_size(px(11.)).text_color(colors.muted).child(
                                t_count("replays.insights.actionCount", orders.len() as i64),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .flex_wrap()
                            .gap(px(CHIP_GAP))
                            .children(items.into_iter().enumerate().map(|(item, (what, count))| {
                                let id = (ix * 10_000 + item) * 2 + usize::from(zoomed);
                                order_chip(id, &what, count, art, cx)
                            }))
                            .when(more > 0, |chips| {
                                chips.child(
                                    div()
                                        .h(px(CHIP_HEIGHT))
                                        .w(px(CHIP_WIDTH))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(12.))
                                        .text_color(colors.muted)
                                        .child(format!("+{more}")),
                                )
                            }),
                    )
            };
        let rows = pairs.into_iter().map(|row| {
            div().flex().gap(px(8.)).children(
                row.into_iter()
                    .map(|ix| div().flex_1().min_w_0().children(ix.map(line))),
            )
        });

        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(heading),
            )
            .children(rows)
    }
}

/// Positions of `players` on the rows of cards: mirrored pairs, or one below
/// the other where two cards would leave no room for the pictures.
fn card_rows(players: &[AnalysedPlayer], width: f32) -> Vec<Vec<Option<usize>>> {
    if width >= PAIRS_FROM {
        mirror_rows(players).into_iter().map(Vec::from).collect()
    } else {
        (0..players.len()).map(|ix| vec![Some(ix)]).collect()
    }
}

/// Lines of pictures on a player's card, by how many rows of cards there are.
/// The enlarged view has wider cards and less height to spare.
fn card_lines(rows: usize, zoomed: bool) -> usize {
    match (rows, zoomed) {
        (0..=2, false) => 4,
        (3..=4, false) => 3,
        (0..=4, true) | (_, false) => 2,
        (_, true) => 1,
    }
}

/// Never lower than the player's name and count beside the pictures.
fn card_height(lines: usize) -> f32 {
    (16. + lines as f32 * (CHIP_HEIGHT + CHIP_GAP) - CHIP_GAP).max(56.)
}

/// What an order in the readout was for.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Ordered {
    Unit(String),
    Enhancement(String),
    Command(i32),
}

/// A picture with its count. The name is in the tooltip, and in place of the
/// picture where the game has none.
fn order_chip(id: usize, what: &Ordered, count: usize, art: &UnitArt, cx: &App) -> Stateful<Div> {
    let colors = tokens(cx);
    let (name, address) = match what {
        Ordered::Unit(unit) => (
            art.names.get(unit).cloned().unwrap_or_else(|| unit.clone()),
            Some(format!("unit-{unit}")),
        ),
        Ordered::Enhancement(enhancement) => (
            spaced_words(enhancement),
            Some("order-enhancement".to_owned()),
        ),
        Ordered::Command(command) => (
            command_name(*command),
            command_symbol(*command).map(str::to_owned),
        ),
    };
    let fallback = {
        let name = name.clone();
        Rc::new(move || {
            div()
                .h(px(CHIP_HEIGHT))
                .min_w_0()
                .px(px(4.))
                .flex()
                .items_center()
                .text_size(px(10.))
                .child(div().min_w_0().truncate().child(name.clone()))
                .into_any_element()
        })
    };
    let label = if count > 1 {
        format!("{name} x{count}")
    } else {
        name
    };
    let tooltip = label.clone();
    div()
        .id(("replay-activity-order", id))
        .role(Role::Image)
        .aria_label(label)
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
        })
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .w(px(CHIP_WIDTH))
        .h(px(CHIP_HEIGHT))
        .rounded(colors.radius("sm"))
        .overflow_hidden()
        .bg(colors.surface_raised)
        .child(icon_chain(
            &art.game_path,
            address.into_iter().collect(),
            px(CHIP_HEIGHT),
            fallback,
        ))
        .child(
            div()
                .flex_none()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .child(count.to_string()),
        )
}
