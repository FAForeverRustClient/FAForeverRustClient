//! Game stats tab: what each player ordered built over the whole game as
//! lines, and the simulation's own totals as a table.
//!
//! A replay records orders, not their outcome: score, resources and losses
//! are in the file once, written when the game ended. So the lines are made
//! of the build orders, and the totals stay a table.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Weak};

use faf_domain::protocol::unit_history::{UnitKind, UnitRole, UnitSummary};
use faf_domain::state::{ReplayAnalysis, ReplayPlayerStats};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::t;
use crate::theme::tokens;
use crate::views::leaderboard::format;

use super::layout::{
    column, empty_state, player_dot, player_pill, segment, segments, table_card, table_head,
    table_row,
};
use super::model::{
    axis_label, chart_players, compact_number, format_game_time, player_color_hsla,
    sort_by_position, AnalysedPlayer, COMMAND_IDS,
};
use super::{chart_frame, ReplayInsightsDialog};

const NORMAL_HEIGHT: f32 = 240.;
const ZOOMED_HEIGHT: f32 = 460.;
const PAD_LEFT: f32 = 46.;
const PAD_RIGHT: f32 = 14.;
const PAD_TOP: f32 = 10.;
const PAD_BOTTOM: f32 = 24.;
/// Steps along a line.
const SAMPLES: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum StatsTab {
    #[default]
    Course,
    Totals,
}

/// What a build order is counted under, one chart each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum BuildKind {
    Any,
    Land,
    Air,
    Naval,
    Experimental,
    Engineer,
    Factory,
    Extractor,
    Power,
}

impl BuildKind {
    pub(super) fn title(self) -> String {
        t(match self {
            Self::Any => "replays.insights.course.any",
            Self::Land => "replays.insights.course.land",
            Self::Air => "replays.insights.course.air",
            Self::Naval => "replays.insights.course.naval",
            Self::Experimental => "replays.insights.course.experimental",
            Self::Engineer => "replays.insights.course.engineer",
            Self::Factory => "replays.insights.course.factory",
            Self::Extractor => "replays.insights.course.extractor",
            Self::Power => "replays.insights.course.power",
        })
    }

    /// The kind of a unit beside [`Self::Any`], which counts them all.
    fn of(unit: &UnitSummary) -> Option<Self> {
        if unit.tech == Some(4) {
            return Some(Self::Experimental);
        }
        let symbol = unit.strategic_icon.as_deref().unwrap_or("");
        match unit.role {
            Some(UnitRole::LandFactory | UnitRole::AirFactory | UnitRole::NavalFactory) => {
                return Some(Self::Factory)
            }
            Some(UnitRole::MassExtractor) => return Some(Self::Extractor),
            Some(UnitRole::Hydrocarbon) => return Some(Self::Power),
            Some(UnitRole::EnergyStorage) => return None,
            None => {}
        }
        if symbol.contains("engineer") {
            return Some(Self::Engineer);
        }
        match unit.kind {
            UnitKind::Structure => symbol.ends_with("_energy").then_some(Self::Power),
            UnitKind::Land => Some(Self::Land),
            UnitKind::Air => Some(Self::Air),
            UnitKind::Naval => Some(Self::Naval),
        }
    }
}

/// One chart: how many a player had ordered by each sample, by source.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Course {
    kind: BuildKind,
    lines: Rc<BTreeMap<i32, Vec<i32>>>,
    peak: i32,
}

/// The running totals of every build order and factory queue change.
fn build_courses(analysis: &ReplayAnalysis, units: &HashMap<String, BuildKind>) -> Vec<Course> {
    let ticks = u64::from(analysis.ticks.max(1));
    // The first sample at or after the order, so a line never runs ahead.
    let sample =
        |tick: u32| ((u64::from(tick) * SAMPLES as u64).div_ceil(ticks) as usize).min(SAMPLES);
    let mut changes: BTreeMap<BuildKind, BTreeMap<i32, Vec<i32>>> = BTreeMap::new();
    let mut add = |source: i32, tick: u32, blueprint: &str, amount: i32| {
        if source < 0 || blueprint.is_empty() {
            return;
        }
        let kind = units.get(&blueprint.to_ascii_uppercase()).copied();
        for kind in std::iter::once(BuildKind::Any).chain(kind) {
            changes
                .entry(kind)
                .or_default()
                .entry(source)
                .or_insert_with(|| vec![0; SAMPLES + 1])[sample(tick)] += amount;
        }
    };
    for order in &analysis.orders {
        let name = usize::try_from(order.command)
            .ok()
            .and_then(|command| COMMAND_IDS.get(command).copied());
        let amount = match name {
            Some("buildMobile") => 1,
            Some("buildFactory" | "upgrade") => order.units.max(1) as i32,
            _ => continue,
        };
        add(order.source, order.tick, &order.blueprint, amount);
    }
    for change in &analysis.queue_changes {
        add(change.source, change.tick, &change.blueprint, change.delta);
    }
    changes
        .into_iter()
        .map(|(kind, mut lines)| {
            for line in lines.values_mut() {
                let mut total = 0;
                for value in line.iter_mut() {
                    total += *value;
                    *value = total.max(0);
                }
            }
            let peak = lines.values().flatten().copied().max().unwrap_or(0);
            Course {
                kind,
                lines: Rc::new(lines),
                peak,
            }
        })
        .filter(|course| course.peak > 0)
        .collect()
}

#[derive(Default)]
pub(super) struct GameStatsState {
    pub tab: StatsTab,
    analysis: Weak<ReplayAnalysis>,
    units: Option<Rc<Vec<UnitSummary>>>,
    players: Vec<AnalysedPlayer>,
    courses: Vec<Course>,
    hidden: HashSet<i32>,
    /// The sample under the pointer, and the chart the pointer is over. Every
    /// chart marks the same moment.
    hover: Option<(String, usize)>,
    bounds: HashMap<String, Rc<Cell<Option<Bounds<Pixels>>>>>,
}

impl GameStatsState {
    fn sync(&mut self, analysis: &Arc<ReplayAnalysis>, units: &Rc<Vec<UnitSummary>>) {
        let source = Arc::downgrade(analysis);
        let same_units = self
            .units
            .as_ref()
            .is_some_and(|held| Rc::ptr_eq(held, units));
        let same_analysis = self.analysis.ptr_eq(&source);
        if same_analysis && same_units {
            return;
        }
        if !same_analysis {
            self.players = chart_players(analysis);
            self.players.retain(|player| player.source >= 0);
            sort_by_position(&mut self.players);
            self.hidden.clear();
            self.hover = None;
        }
        let kinds: HashMap<String, BuildKind> = units
            .iter()
            .filter_map(|unit| Some((unit.id.to_ascii_uppercase(), BuildKind::of(unit)?)))
            .collect();
        self.courses = build_courses(analysis, &kinds);
        self.analysis = source;
        self.units = Some(units.clone());
    }

    fn bounds_cell(&mut self, id: &str) -> Rc<Cell<Option<Bounds<Pixels>>>> {
        self.bounds.entry(id.to_owned()).or_default().clone()
    }
}

impl ReplayInsightsDialog {
    pub(super) fn render_game_stats(
        &mut self,
        analysis: &Arc<ReplayAnalysis>,
        units: &Rc<Vec<UnitSummary>>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.game_stats.sync(analysis, units);
        let colors = tokens(cx).clone();
        let has_totals = !analysis.stats.is_empty();
        if self.game_stats.courses.is_empty() && !has_totals {
            return empty_state("leaderboard", t("replays.insights.noGameStats"), cx)
                .into_any_element();
        }
        let active = match self.game_stats.tab {
            StatsTab::Totals if has_totals => StatsTab::Totals,
            _ if self.game_stats.courses.is_empty() => StatsTab::Totals,
            _ => StatsTab::Course,
        };

        let both = has_totals && !self.game_stats.courses.is_empty();
        let tab_bar = both.then(|| {
            let order = [StatsTab::Course, StatsTab::Totals];
            let names = ["replays.insights.course", "replays.insights.totals"];
            segments("replay-stats-tabs", &colors)
                .role(Role::TabList)
                .aria_label(t("replays.insights.statsTabsAria"))
                .children(
                    order
                        .into_iter()
                        .zip(names)
                        .enumerate()
                        .map(|(ix, (tab, name))| {
                            let focus = self.stats_tab_focus[ix].clone();
                            let handles = self.stats_tab_focus.clone();
                            segment(
                                ("stats-subtab", ix),
                                t(name),
                                active == tab,
                                &focus,
                                &colors,
                            )
                            .on_click(cx.listener(move |dialog, _, _, cx| {
                                dialog.game_stats.tab = tab;
                                cx.notify();
                            }))
                            .on_key_down(cx.listener(
                                move |dialog, event: &KeyDownEvent, window, cx| {
                                    let Some(next) =
                                        crate::tab_keys::tab_key_target(event, ix, order.len())
                                    else {
                                        return;
                                    };
                                    handles[next].focus(window, cx);
                                    dialog.game_stats.tab = order[next];
                                    cx.notify();
                                    cx.stop_propagation();
                                },
                            ))
                        }),
                )
        });

        let pane = div().flex().flex_col().gap(colors.space(3));
        if active == StatsTab::Totals {
            return pane
                .children(tab_bar.map(|bar| div().flex().child(bar)))
                .child(totals_table(&analysis.stats, cx))
                .into_any_element();
        }

        let legend = self.stats_legend("stats-leg", cx);
        let kinds: Vec<BuildKind> = self.game_stats.courses.iter().map(|c| c.kind).collect();
        let charts: Vec<AnyElement> = kinds
            .into_iter()
            .filter_map(|kind| self.render_course(kind, analysis.ticks, false, cx))
            .collect();
        pane.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(colors.space(3))
                .children(tab_bar)
                .child(legend),
        )
        .child(
            div()
                .grid()
                .grid_cols(if width >= 860. { 2 } else { 1 })
                .gap(colors.space(3))
                .children(charts),
        )
        .into_any_element()
    }

    fn stats_legend(&self, id: &'static str, cx: &mut Context<Self>) -> Div {
        let gap = tokens(cx).space(2);
        let pills: Vec<_> = self
            .game_stats
            .players
            .iter()
            .enumerate()
            .map(|(ix, player)| {
                let source = player.source;
                player_pill(
                    (id, ix),
                    player.name.clone(),
                    player_color_hsla(player.color_index),
                    self.game_stats.hidden.contains(&source),
                    cx,
                )
                .on_click(cx.listener(move |dialog, _, _, cx| {
                    let hidden = &mut dialog.game_stats.hidden;
                    if !hidden.remove(&source) {
                        hidden.insert(source);
                    }
                    cx.notify();
                }))
            })
            .collect();
        div().flex().flex_wrap().gap(gap).children(pills)
    }

    /// One kind's chart at full size, with the players to choose from.
    pub(super) fn render_enlarged_course(
        &mut self,
        kind: BuildKind,
        analysis: &Arc<ReplayAnalysis>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let units = self.cached_units.clone();
        self.game_stats.sync(analysis, &units);
        let legend = self.stats_legend("stats-leg-z", cx);
        let chart = self.render_course(kind, analysis.ticks, true, cx);
        div()
            .flex()
            .flex_col()
            .gap(tokens(cx).space(3))
            .child(legend)
            .children(chart)
            .into_any_element()
    }

    fn render_course(
        &mut self,
        kind: BuildKind,
        ticks: u32,
        zoomed: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let colors = tokens(cx).clone();
        let course = self
            .game_stats
            .courses
            .iter()
            .find(|course| course.kind == kind)?
            .clone();
        let height = if zoomed { ZOOMED_HEIGHT } else { NORMAL_HEIGHT };
        let chart_id = format!("{kind:?}{}", if zoomed { "-zoom" } else { "" });
        let bounds_cell = self.game_stats.bounds_cell(&chart_id);
        let peak = course.peak.max(1);

        let shown: Vec<(i32, String, Hsla)> = self
            .game_stats
            .players
            .iter()
            .filter(|player| !self.game_stats.hidden.contains(&player.source))
            .filter(|player| course.lines.contains_key(&player.source))
            .map(|player| {
                (
                    player.source,
                    player.name.clone(),
                    player_color_hsla(player.color_index),
                )
            })
            .collect();
        let hover = self.game_stats.hover.clone();
        let marked = hover.as_ref().map(|(_, sample)| *sample);

        let mut grid_values: Vec<i32> = [0.0_f64, 0.25, 0.5, 0.75, 1.0]
            .into_iter()
            .map(|share| (f64::from(peak) * share).round() as i32)
            .collect();
        grid_values.dedup();

        let y_of = move |value: i32| {
            let plot_h = (height - PAD_TOP - PAD_BOTTOM).max(1.0);
            PAD_TOP + plot_h - (value as f32 / peak as f32) * plot_h
        };
        let lines = course.lines.clone();
        let strokes: Vec<(i32, Hsla)> = shown.iter().map(|(id, _, color)| (*id, *color)).collect();
        let grid = grid_values.clone();
        let (border, cursor_color) = (colors.border, colors.text.opacity(0.8));
        let cell = bounds_cell.clone();
        let plot = canvas(
            move |bounds, _, _| cell.set(Some(bounds)),
            move |bounds, _, window, _| {
                let plot_w = (f32::from(bounds.size.width) - PAD_LEFT - PAD_RIGHT).max(1.0);
                let at = |x: f32, y: f32| point(bounds.origin.x + px(x), bounds.origin.y + px(y));
                let x_of = |sample: usize| PAD_LEFT + sample as f32 / SAMPLES as f32 * plot_w;
                for value in grid {
                    window.paint_quad(fill(
                        Bounds::new(at(PAD_LEFT, y_of(value)), size(px(plot_w), px(1.0))),
                        border,
                    ));
                }
                for (source, color) in strokes {
                    let Some(values) = lines.get(&source) else {
                        continue;
                    };
                    let mut builder = PathBuilder::stroke(px(2.));
                    for (ix, &value) in values.iter().enumerate() {
                        let to = at(x_of(ix), y_of(value));
                        if ix == 0 {
                            builder.move_to(to);
                        } else {
                            builder.line_to(to);
                        }
                    }
                    if let Ok(path) = builder.build() {
                        window.paint_path(path, color);
                    }
                }
                if let Some(sample) = marked {
                    let x = x_of(sample);
                    let mut cursor = PathBuilder::stroke(px(1.0)).dash_array(&[px(3.0), px(3.0)]);
                    cursor.move_to(at(x, PAD_TOP));
                    cursor.line_to(at(x, height - PAD_BOTTOM));
                    if let Ok(path) = cursor.build() {
                        window.paint_path(path, cursor_color);
                    }
                }
            },
        )
        .absolute()
        .inset_0();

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
                .child(compact_number(f64::from(value)))
        });
        let time_of = |sample: usize| (u64::from(ticks) * sample as u64 / SAMPLES as u64) as u32;
        let x_labels = div()
            .absolute()
            .left(px(PAD_LEFT))
            .right(px(PAD_RIGHT))
            .top(px(height - PAD_BOTTOM + 4.0))
            .flex()
            .justify_between()
            .children([0, 1, 2, 3, 4].map(|quarter| {
                div()
                    .text_size(px(11.))
                    .text_color(colors.muted)
                    .whitespace_nowrap()
                    .child(format_game_time(time_of(SAMPLES * quarter / 4)))
            }));

        // The values at the pointer, on the side of the line that has room.
        let values_at = |sample: usize| {
            let mut values: Vec<(&str, Hsla, i32)> = shown
                .iter()
                .map(|(source, name, color)| {
                    let value = course.lines.get(source).map_or(0, |line| line[sample]);
                    (name.as_str(), *color, value)
                })
                .collect();
            values.sort_by_key(|(_, _, value)| std::cmp::Reverse(*value));
            values
        };
        let tooltip = hover
            .filter(|(chart, _)| *chart == chart_id)
            .zip(bounds_cell.get())
            .map(|((_, sample), bounds)| {
                let width = f32::from(bounds.size.width);
                let plot_w = (width - PAD_LEFT - PAD_RIGHT).max(1.0);
                let x = PAD_LEFT + sample as f32 / SAMPLES as f32 * plot_w;
                let values = values_at(sample);
                let columns = if values.len() > 8 { 2 } else { 1 };
                div()
                    .absolute()
                    .top(px(PAD_TOP))
                    .map(|card| {
                        if x > width / 2. {
                            card.right(px(width - x + 10.))
                        } else {
                            card.left(px(x + 10.))
                        }
                    })
                    .w(px(f32::from(columns) * 170.))
                    .px(px(10.))
                    .py(px(6.))
                    .bg(colors.surface_raised)
                    .border_1()
                    .border_color(colors.border_strong)
                    .rounded(colors.radius("md"))
                    .text_size(px(11.))
                    .child(
                        div()
                            .text_color(colors.muted)
                            .child(format_game_time(time_of(sample))),
                    )
                    .child(div().grid().grid_cols(columns).gap_x(px(12.)).children(
                        values.into_iter().map(|(name, color, value)| {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .min_w_0()
                                .child(player_dot(color, &colors))
                                .child(div().flex_1().min_w_0().truncate().child(name.to_owned()))
                                .child(
                                    div()
                                        .flex_none()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(format::number(i64::from(value))),
                                )
                        }),
                    ))
            });

        let title = kind.title();
        let summary = values_at(SAMPLES)
            .iter()
            .map(|(name, _, value)| format!("{name} {value}"))
            .collect::<Vec<_>>()
            .join(", ");
        let (move_id, leave_id) = (chart_id.clone(), chart_id.clone());
        let surface = div()
            .id(SharedString::from(format!("stats-plot-{chart_id}")))
            .role(Role::Image)
            .aria_label(format!("{title}: {summary}"))
            .relative()
            .w_full()
            .h(px(height))
            .child(plot)
            .children(y_labels)
            .child(x_labels)
            .children(tooltip)
            .on_mouse_move(cx.listener(move |dialog, event: &MouseMoveEvent, _, cx| {
                let Some(bounds) = bounds_cell.get() else {
                    return;
                };
                let plot_w = (f32::from(bounds.size.width) - PAD_LEFT - PAD_RIGHT).max(1.0);
                let x = f32::from(event.position.x - bounds.origin.x) - PAD_LEFT;
                let sample = ((x / plot_w).clamp(0.0, 1.0) * SAMPLES as f32).round() as usize;
                let next = Some((move_id.clone(), sample));
                if dialog.game_stats.hover != next {
                    dialog.game_stats.hover = next;
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(move |dialog, hovered: &bool, _, cx| {
                let here = dialog
                    .game_stats
                    .hover
                    .as_ref()
                    .is_some_and(|(chart, _)| *chart == leave_id);
                if !*hovered && here {
                    dialog.game_stats.hover = None;
                    cx.notify();
                }
            }));

        let chart = super::EnlargedChart::Stats(kind);
        let away = !zoomed && self.enlarged.as_ref() == Some(&chart);
        let heading = (!zoomed).then(|| {
            div()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(14.))
                .child(title.clone())
                .into_any_element()
        });
        Some(
            chart_frame(
                SharedString::from(format!("stats-frame-{chart_id}")),
                (title, heading),
                (zoomed, away),
                Some(cx.listener(move |dialog, _, window, cx| {
                    dialog.open_enlarged_chart(chart.clone(), window, cx);
                })),
                surface.into_any_element(),
                None,
                cx,
            )
            .into_any_element(),
        )
    }
}

/// The simulation's totals at the end of the game, the best score first.
fn totals_table(stats: &[ReplayPlayerStats], cx: &App) -> Div {
    const NAME: f32 = 0.19;
    const VALUE: f32 = 0.09;
    let colors = tokens(cx);
    let heads = [
        t("replays.insights.score"),
        t("replays.insights.mass"),
        t("replays.insights.massWasted"),
        t("replays.insights.energy"),
        t("replays.insights.energyWasted"),
        t("replays.insights.built"),
        t("replays.insights.kills"),
        t("replays.insights.lost"),
        t("replays.insights.ratio"),
    ];
    let mut players: Vec<&ReplayPlayerStats> = stats.iter().collect();
    players.sort_by_key(|player| std::cmp::Reverse(player.score));
    let rows = players.into_iter().enumerate().map(|(ix, player)| {
        let resource = |key: &str| player.resources.iter().find(|entry| entry.resource == key);
        let collected =
            |key: &str| compact_number(f64::from(resource(key).map_or(0, |entry| entry.total)));
        let wasted =
            |key: &str| compact_number(f64::from(resource(key).map_or(0, |entry| entry.excess)));
        let ratio = f64::from(player.kills.count) / f64::from(player.lost.count.max(1));
        let values = [
            format::number(i64::from(player.score)),
            collected("massin"),
            wasted("massout"),
            collected("energyin"),
            wasted("energyout"),
            format::number(i64::from(player.built.count)),
            format::number(i64::from(player.kills.count)),
            format::number(i64::from(player.lost.count)),
            axis_label(ratio, ratio),
        ];
        table_row(("replay-stats-total", ix), colors)
            .child(
                column(NAME)
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(player.name.clone()),
            )
            .children(values.map(|value| column(VALUE).text_right().child(value)))
    });
    table_card(false, cx)
        .child(
            table_head(colors)
                .h(px(44.))
                .child(column(NAME).child(crate::i18n::label("replays.insights.player")))
                .children(heads.map(|head| column(VALUE).text_right().child(head))),
        )
        .children(rows)
}

#[cfg(test)]
mod tests {
    use std::prelude::rust_2021::test;

    use faf_domain::state::{ReplayOrder, ReplayQueueChange};

    use super::*;

    #[test]
    fn courses_add_up_orders_and_queue_changes() {
        let order = |tick, command, blueprint: &str, units| ReplayOrder {
            source: 0,
            tick,
            command,
            blueprint: blueprint.into(),
            enhancement: String::new(),
            units,
            id: tick,
            unit: 0,
        };
        let change = |tick, delta| ReplayQueueChange {
            source: 0,
            tick,
            blueprint: "uel0201".into(),
            delta,
            order: 0,
        };
        let analysis = ReplayAnalysis {
            ticks: 300,
            orders: vec![
                order(0, 8, "ueb0101", 3),
                order(100, 7, "uel0201", 2),
                // Moving is no build order.
                order(120, 2, "", 1),
            ],
            queue_changes: vec![change(200, 4), change(250, -1)],
            ..Default::default()
        };
        let kinds = HashMap::from([("UEL0201".to_owned(), BuildKind::Land)]);
        let courses = build_courses(&analysis, &kinds);
        let kinds: Vec<BuildKind> = courses.iter().map(|course| course.kind).collect();
        assert_eq!(kinds, [BuildKind::Any, BuildKind::Land]);
        let all = &courses[0].lines[&0];
        assert_eq!(
            [all[0], all[99], all[100], all[200], all[300]],
            [1, 1, 3, 7, 6]
        );
        assert_eq!(courses[1].lines[&0][300], 5);
        assert_eq!(courses[0].peak, 7);
    }
}
