//! The Statistics tab's Activity part (issue 748): when, how long and in
//! which queue a player played. A port of
//! `ui/src/features/player-card/PlayerActivityView.tsx` and the figures in
//! `playerActivity.ts`. Everything is read off the scan the rest of the tab
//! holds; the activity itself is built in `faf_domain::state::player_activity`.

use std::collections::BTreeMap;

use faf_domain::state::player_activity::{PlayerActivity, PlayerActivityMonth, WEEK_HOURS};
use faf_domain::state::PlayerMapStats;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{Selectable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::super::chart::{day_label, parse_instant};
use super::super::parts::{self, tip, StatTile};
use super::super::PlayerCard;
use super::{faction_color, faction_label};
use crate::i18n::{t, t_args};
use crate::theme::tokens;
use crate::views::leaderboard::format;

/// The queues the hours chart tells apart, in the order they take the
/// chart's colours. A queue keeps its colour whatever else a player played.
const ACTIVITY_QUEUES: [&str; 6] = [
    "global",
    "ladder_1v1",
    "tmm_2v2",
    "tmm_3v3",
    "tmm_4v4_full_share",
    "tmm_4v4_share_until_death",
];

/// Everything else: co-op, a queue added after this was written. Takes the
/// colour after the named queues'.
const OTHER_QUEUE: usize = ACTIVITY_QUEUES.len();

/// The hours chart's area, inside its gutters.
const CHART_HEIGHT: f32 = 230.;
const CHART_TOP: f32 = 10.;
const CHART_BOTTOM: f32 = 22.;
const CHART_LEFT: f32 = 44.;

#[derive(Default)]
pub(super) struct ActivityState {
    /// One bar per year rather than per month.
    years: bool,
    /// The bar under the cursor.
    hovered: Option<usize>,
}

/// Minutes as hours: one decimal below ten hours, where a tenth is still six
/// minutes worth telling apart, whole hours above.
pub(in super::super) fn played_hours(minutes: f64) -> String {
    let hours = minutes / 60.;
    if hours < 10. {
        format::decimal((hours * 10.).round() / 10.)
    } else {
        format::number(hours.round() as i64)
    }
}

/// Which of the chart's queues a leaderboard name falls under: its index in
/// [`ACTIVITY_QUEUES`], or [`OTHER_QUEUE`].
fn activity_queue(queue: &str) -> usize {
    ACTIVITY_QUEUES
        .iter()
        .position(|known| *known == queue)
        .unwrap_or(OTHER_QUEUE)
}

/// One bar of the hours chart: a month (`YYYY-MM`) or a year (`YYYY`).
#[derive(Debug, Clone, PartialEq)]
struct ActivityBar {
    period: String,
    games: i32,
    minutes: i32,
    /// Minutes per queue, in colour order, other last; none empty.
    queues: Vec<(usize, i32)>,
}

fn bar(period: &str, rows: &[&PlayerActivityMonth]) -> ActivityBar {
    let mut by_queue: BTreeMap<usize, i32> = BTreeMap::new();
    let (mut games, mut minutes) = (0, 0);
    for row in rows {
        games += row.games;
        minutes += row.minutes;
        for entry in &row.queues {
            *by_queue.entry(activity_queue(&entry.queue)).or_default() += entry.minutes;
        }
    }
    ActivityBar {
        period: period.to_string(),
        games,
        minutes,
        queues: by_queue
            .into_iter()
            .filter(|(_, minutes)| *minutes > 0)
            .collect(),
    }
}

/// The last `count` months, oldest first.
fn month_bars(months: &[PlayerActivityMonth], count: usize) -> Vec<ActivityBar> {
    months[months.len().saturating_sub(count)..]
        .iter()
        .map(|month| bar(&month.period, &[month]))
        .collect()
}

/// One bar per calendar year, oldest first.
fn year_bars(months: &[PlayerActivityMonth]) -> Vec<ActivityBar> {
    let mut years: BTreeMap<&str, Vec<&PlayerActivityMonth>> = BTreeMap::new();
    for month in months {
        years
            .entry(month.period.get(..4).unwrap_or(&month.period))
            .or_default()
            .push(month);
    }
    years
        .into_iter()
        .map(|(year, rows)| bar(year, &rows))
        .collect()
}

/// The queues that appear in any of `bars`, in colour order: the legend.
fn queues_in(bars: &[ActivityBar]) -> Vec<usize> {
    let mut present: Vec<usize> = bars
        .iter()
        .flat_map(|bar| bar.queues.iter().map(|(queue, _)| *queue))
        .collect();
    present.sort_unstable();
    present.dedup();
    present
}

/// The month with the most minutes, the earlier of a tie; `None` with none
/// played.
fn busiest_month(months: &[PlayerActivityMonth]) -> Option<&PlayerActivityMonth> {
    months.iter().fold(None, |best, month| match best {
        _ if month.minutes <= 0 => best,
        Some(best) if month.minutes <= best.minutes => Some(best),
        _ => Some(month),
    })
}

/// The scan's UTC week (Monday 00:00 first) moved into a time zone
/// `offset_minutes` east of UTC, rounded to the hour.
fn local_week(week_utc: &[i32], offset_minutes: i32) -> Vec<i32> {
    let hours = WEEK_HOURS as i32;
    let mut local = vec![0; WEEK_HOURS];
    if week_utc.len() != WEEK_HOURS {
        return local;
    }
    let shift = (f64::from(offset_minutes) / 60.).round() as i32;
    for (utc, minutes) in week_utc.iter().enumerate() {
        local[(utc as i32 + shift).rem_euclid(hours) as usize] += minutes;
    }
    local
}

/// A gridline step for hours: the smallest of 1, 2, 5 times a power of ten
/// giving at most four lines.
fn hour_step(max_hours: f64) -> f64 {
    if max_hours <= 0. {
        return 1.;
    }
    let rough = max_hours / 4.;
    let power = 10f64.powf(rough.log10().floor());
    [1., 2., 5., 10.]
        .into_iter()
        .map(|factor| factor * power)
        .find(|step| *step >= rough)
        .unwrap_or(10. * power)
}

/// Whole days from `from` to `to`, both ISO; `None` when either is not a
/// date.
fn days_between(from: &str, to: &str) -> Option<i64> {
    let (start, end) = (parse_instant(from)?, parse_instant(to)?);
    Some(((end - start) / 86_400_000.).floor().max(0.) as i64)
}

/// The months from `now`'s back eleven, as `YYYY-MM`.
fn last_twelve_months(now_ms: f64) -> Vec<String> {
    let today = day_label(now_ms);
    let year: i32 = today[..4].parse().unwrap_or(1970);
    let month: i32 = today[5..7].parse().unwrap_or(1);
    (0..12)
        .map(|back| {
            let index = year * 12 + (month - 1) - back;
            format!(
                "{:04}-{:02}",
                index.div_euclid(12),
                index.rem_euclid(12) + 1
            )
        })
        .collect()
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0., |elapsed| elapsed.as_millis() as f64)
}

/// The reader's offset from UTC in minutes. The client has no time zone
/// source yet (no date library in this crate), so the week is shown in UTC.
fn local_offset_minutes() -> i32 {
    0
}

fn queue_color(queue: usize, cx: &App) -> Hsla {
    tokens(cx).color(&format!("chart-{}", queue.min(OTHER_QUEUE) + 1))
}

fn queue_name(queue: usize) -> String {
    match ACTIVITY_QUEUES.get(queue) {
        Some(name) => format::leaderboard_label(name),
        None => t("playerCard.activity.otherQueue"),
    }
}

fn hours(minutes: f64) -> String {
    t_args(
        "playerCard.stats.hours",
        &[("hours", &played_hours(minutes))],
    )
}

fn bar_tooltip(bar: &ActivityBar) -> String {
    t_args(
        "playerCard.activity.barTooltip",
        &[
            ("hours", &played_hours(bar.minutes.into())),
            ("count", &bar.games.to_string()),
        ],
    )
}

pub(super) fn render(
    state: &ActivityState,
    stats: &PlayerMapStats,
    full: bool,
    registered_at: &str,
    cx: &mut Context<PlayerCard>,
) -> AnyElement {
    let colors = tokens(cx).clone();
    let report = &stats.report;
    let activity = &report.activity;
    let busiest = busiest_month(&activity.months);
    let recent_months = last_twelve_months(now_ms());
    let recent: i32 = activity
        .months
        .iter()
        .filter(|month| recent_months.contains(&month.period))
        .map(|month| month.minutes)
        .sum();
    let first_game = activity
        .milestones
        .iter()
        .find(|milestone| milestone.games == 1)
        .map(|milestone| milestone.reached.clone())
        .unwrap_or_default();

    let mut busiest_tile = StatTile::new(
        t("playerCard.activity.busiestMonth"),
        busiest.map_or("-".to_string(), |month| month.period.clone()),
    )
    .empty(busiest.is_none());
    if let Some(month) = busiest {
        busiest_tile = busiest_tile.detail(hours(month.minutes.into()));
    }
    let tiles = parts::stat_tiles(
        vec![
            StatTile::new(
                t("playerCard.stats.timePlayed"),
                hours(report.played_minutes.into()),
            ),
            StatTile::new(t("playerCard.activity.lastYear"), hours(recent.into())),
            StatTile::new(
                t("playerCard.activity.perWeek"),
                hours(f64::from(recent) / 52.),
            ),
            busiest_tile,
            StatTile::new(
                t("playerCard.activity.firstGame"),
                if first_game.is_empty() {
                    "-".to_string()
                } else {
                    format::date(&first_game)
                },
            )
            .empty(first_game.is_empty()),
        ],
        5,
        cx,
    );

    let milestones = if !full || stats.truncated {
        parts::empty(t("playerCard.activity.milestonesNeedFull"), cx).into_any_element()
    } else {
        milestones(activity, registered_at, cx)
    };

    div()
        .flex()
        .flex_col()
        .gap(colors.space(3))
        .child(tiles)
        .child(hours_chart(state, activity, cx))
        .child(
            div()
                .flex()
                .gap(colors.space(3))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(week_heatmap(&activity.week_minutes, cx)),
                )
                .child(div().flex_1().min_w_0().child(faction_time(activity, cx))),
        )
        .child(parts::tab_card(
            t("playerCard.activity.milestonesTitle"),
            None,
            None,
            None,
            milestones,
            cx,
        ))
        .into_any_element()
}

/// Hours per month or year, stacked by queue.
fn hours_chart(
    state: &ActivityState,
    activity: &PlayerActivity,
    cx: &mut Context<PlayerCard>,
) -> AnyElement {
    let colors = tokens(cx).clone();
    let bars = if state.years {
        year_bars(&activity.months)
    } else {
        month_bars(&activity.months, 24)
    };
    let scale = div()
        .id("activity-scale")
        .flex()
        .gap(px(2.))
        .role(Role::Group)
        .aria_label(t("playerCard.activity.scaleAria"))
        .children(
            [
                (false, "playerCard.activity.byMonth"),
                (true, "playerCard.activity.byYear"),
            ]
            .map(|(years, key)| {
                crate::controls::button(if years {
                    "activity-years"
                } else {
                    "activity-months"
                })
                .ghost()
                .small()
                .selected(state.years == years)
                .label(t(key))
                .on_click(cx.listener(move |card, _, _, cx| {
                    card.statistics.activity.years = years;
                    card.statistics.activity.hovered = None;
                    cx.notify();
                }))
            }),
        );

    let body = if bars.is_empty() {
        parts::empty(t("playerCard.maps.empty"), cx).into_any_element()
    } else {
        let legend = queues_in(&bars);
        let max_hours = bars
            .iter()
            .map(|bar| f64::from(bar.minutes) / 60.)
            .fold(0., f64::max);
        let step = hour_step(max_hours);
        let top = step.max((max_hours / step).ceil() * step);
        let lines: Vec<f64> = (0..=((top / step).floor() as usize))
            .map(|index| index as f64 * step)
            .collect();
        // A label under every bar would overlap at 24 months; every few bars
        // instead, counted from the newest.
        let label_every = bars.len().div_ceil(12).max(1);
        let plot_height = CHART_HEIGHT - CHART_TOP - CHART_BOTTOM;
        let hovered = state.hovered.filter(|index| *index < bars.len());
        let count = bars.len();

        let gridlines = div()
            .absolute()
            .top(px(CHART_TOP))
            .bottom(px(CHART_BOTTOM))
            .left(px(CHART_LEFT))
            .right_0()
            .children(lines.iter().map(|value| {
                let y = plot_height * (1. - (*value / top) as f32);
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(y))
                    .h(px(1.))
                    .bg(colors.border)
                    .child(
                        div()
                            .absolute()
                            .right(relative(1.))
                            .mr(px(6.))
                            .top(px(-8.))
                            .flex()
                            .justify_end()
                            .text_size(px(11.))
                            .text_color(colors.muted)
                            .whitespace_nowrap()
                            .child(t_args(
                                "playerCard.stats.hours",
                                &[(
                                    "hours",
                                    &if value.fract() == 0. {
                                        format::number(*value as i64)
                                    } else {
                                        format::decimal(*value)
                                    },
                                )],
                            )),
                    )
            }));

        let bar_elements = bars.iter().enumerate().map(|(index, bar)| {
            let share = (f64::from(bar.minutes) / 60. / top) as f32;
            let label = bar.period.clone();
            let aria = format!("{label}: {}", bar_tooltip(bar));
            div()
                .id(("activity-bar", index))
                .role(Role::Image)
                .aria_label(aria)
                .relative()
                .flex()
                .flex_col()
                .justify_end()
                .flex_1()
                .min_w_0()
                .h_full()
                .on_hover(cx.listener(move |card, hovered: &bool, _, cx| {
                    let state = &mut card.statistics.activity;
                    if *hovered {
                        state.hovered = Some(index);
                    } else if state.hovered == Some(index) {
                        state.hovered = None;
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .flex_col_reverse()
                        .gap(px(2.))
                        .w_full()
                        .max_w(px(28.))
                        .mx_auto()
                        .h(relative(share.clamp(0., 1.)))
                        .overflow_hidden()
                        .rounded_t(px(4.))
                        .when(hovered == Some(index), |this| {
                            this.border_1().border_color(colors.muted)
                        })
                        .children(bar.queues.iter().map(|(queue, minutes)| {
                            div()
                                .flex_grow(*minutes as f32)
                                .flex_basis(px(0.))
                                .min_h(px(1.))
                                .bg(queue_color(*queue, cx))
                        })),
                )
        });
        let labels = div()
            .absolute()
            .left(px(CHART_LEFT))
            .right_0()
            .bottom_0()
            .h(px(CHART_BOTTOM - 4.))
            .flex()
            .gap(px(3.))
            .children(bars.iter().enumerate().map(|(index, bar)| {
                let shown = (count - 1 - index) % label_every == 0;
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .justify_center()
                    .text_size(px(11.))
                    .text_color(colors.muted)
                    .whitespace_nowrap()
                    .when(shown, |this| this.child(bar.period.clone()))
            }));

        let tooltip = hovered.map(|index| {
            let bar = &bars[index];
            let at = (index as f32 + 0.5) / count as f32;
            let panel = div()
                .absolute()
                .top_0()
                .min_w(px(160.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .px(colors.space(3))
                .py(colors.space(2))
                .bg(colors.surface)
                .border_1()
                .border_color(colors.border)
                .rounded(colors.radius("sm"))
                .shadow(colors.popover_shadow())
                .text_size(px(12.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(bar.period.clone()),
                )
                .child(div().child(bar_tooltip(bar)))
                .children(bar.queues.iter().rev().map(|(queue, minutes)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .size(px(10.))
                                .rounded(px(2.))
                                .bg(queue_color(*queue, cx)),
                        )
                        .child(queue_name(*queue))
                        .child(div().flex_1())
                        .child(div().pl(colors.space(3)).child(hours((*minutes).into())))
                }));
            // Near either edge the box hangs off the bar's side instead of
            // its middle, so it never runs out of the chart.
            if at < 0.2 {
                panel.left(relative(at))
            } else if at > 0.8 {
                panel.right(relative(1. - at))
            } else {
                panel.left(relative(at)).ml(px(-80.))
            }
        });

        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .when(legend.len() > 1, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x(colors.space(3))
                        .gap_y(colors.space(1))
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .children(legend.iter().map(|queue| {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .size(px(10.))
                                        .rounded(px(2.))
                                        .bg(queue_color(*queue, cx)),
                                )
                                .child(queue_name(*queue))
                        })),
                )
            })
            .child(
                div()
                    .relative()
                    .h(px(CHART_HEIGHT))
                    .child(gridlines)
                    .child(
                        div()
                            .absolute()
                            .top(px(CHART_TOP))
                            .bottom(px(CHART_BOTTOM))
                            .left(px(CHART_LEFT))
                            .right_0()
                            .flex()
                            .gap(px(3.))
                            .children(bar_elements)
                            .children(tooltip),
                    )
                    .child(labels),
            )
            .into_any_element()
    };

    parts::tab_card(
        t("playerCard.activity.hoursTitle"),
        None,
        Some(scale.into_any_element()),
        None,
        body,
        cx,
    )
    .into_any_element()
}

/// The row labels of the week, Monday first, in the client language.
fn weekday_label(row: usize) -> String {
    crate::datetime::weekday_short((row as u32 + 1) % 7).to_owned()
}

/// Hours played by weekday and hour of day.
fn week_heatmap(week_minutes: &[i32], cx: &mut Context<PlayerCard>) -> AnyElement {
    let colors = tokens(cx).clone();
    let week = local_week(week_minutes, local_offset_minutes());
    let max = week.iter().copied().max().unwrap_or(0);
    let heat = colors.color("chart-1");
    let label_width = px(64.);
    let rows = (0..7).map(|row| {
        let day = weekday_label(row);
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(
                div()
                    .w(label_width)
                    .flex_none()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(colors.muted)
                    .child(day.clone()),
            )
            .children((0..24).map(|hour| {
                let minutes = week[row * 24 + hour];
                // One hue, light to strong: the share of the busiest hour.
                let share = if max > 0 && minutes > 0 {
                    0.15 + 0.85 * minutes as f32 / max as f32
                } else {
                    0.
                };
                let text = t_args(
                    "playerCard.activity.cellTooltip",
                    &[
                        ("day", &day),
                        ("from", &format!("{hour:02}")),
                        ("to", &format!("{:02}", (hour + 1) % 24)),
                        ("hours", &played_hours(minutes.into())),
                    ],
                )
                .trim()
                .to_string();
                div()
                    .id(("week-cell", row * 24 + hour))
                    .role(Role::Cell)
                    .aria_label(text.clone())
                    .flex_1()
                    .min_w_0()
                    .h(px(14.))
                    .rounded(px(2.))
                    .bg(colors.surface_raised.blend(heat.opacity(share)))
                    .tooltip(tip(text))
            }))
    });
    let hours_row = div()
        .flex()
        .gap(px(2.))
        .child(div().w(label_width).flex_none())
        .children((0..24).map(|hour| {
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.))
                .text_color(colors.muted)
                .whitespace_nowrap()
                .when(hour % 6 == 0, |this| this.child(format!("{hour:02}")))
        }));
    parts::tab_card(
        t("playerCard.activity.weekTitle"),
        None,
        None,
        Some(t("playerCard.activity.weekNote")),
        div()
            .id("activity-week")
            .role(Role::Table)
            .aria_label(t("playerCard.activity.weekTitle"))
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(rows)
            .child(hours_row),
        cx,
    )
    .into_any_element()
}

/// Time played per faction, as a share of all the time with a known faction.
fn faction_time(activity: &PlayerActivity, cx: &mut Context<PlayerCard>) -> AnyElement {
    let colors = tokens(cx).clone();
    let total: i32 = activity.factions.iter().map(|row| row.minutes).sum();
    let body = if total == 0 {
        parts::empty(t("playerCard.maps.empty"), cx).into_any_element()
    } else {
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .children(activity.factions.iter().map(|row| {
                let share = row.minutes as f32 / total as f32;
                div()
                    .flex()
                    .items_center()
                    .gap(colors.space(3))
                    .child(
                        div()
                            .min_w(px(90.))
                            .flex()
                            .items_center()
                            .gap(colors.space(2))
                            .child(
                                div()
                                    .size(px(10.))
                                    .rounded_full()
                                    .bg(faction_color(row.faction, cx)),
                            )
                            .child(faction_label(row.faction)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(8.))
                            .overflow_hidden()
                            .rounded(px(4.))
                            .bg(colors.surface_raised)
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(share))
                                    .rounded(px(4.))
                                    .bg(faction_color(row.faction, cx)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .whitespace_nowrap()
                            .child(hours(row.minutes.into()))
                            .child(div().text_color(colors.muted).child(format!(
                                " \u{b7} {}%",
                                format::decimal(f64::from(share) * 100.)
                            ))),
                    )
            }))
            .into_any_element()
    };
    parts::tab_card(
        t("playerCard.activity.factionsTitle"),
        None,
        None,
        None,
        body,
        cx,
    )
    .into_any_element()
}

/// A timeline: a dot per milestone on one rule, the count over the day it
/// was reached and how long after registering that was.
fn milestones(activity: &PlayerActivity, registered_at: &str, cx: &App) -> AnyElement {
    let colors = tokens(cx).clone();
    let last = activity.milestones.len().saturating_sub(1);
    div()
        .flex()
        .flex_wrap()
        .gap_y(colors.space(4))
        .mt(colors.space(1))
        .children(
            activity
                .milestones
                .iter()
                .enumerate()
                .map(|(index, milestone)| {
                    let days = days_between(registered_at, &milestone.reached);
                    div()
                        .flex_1()
                        .min_w(px(130.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .pr(colors.space(3))
                        .text_size(px(12.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(2.))
                                .h(px(12.))
                                .mb(px(10.))
                                .child(
                                    div()
                                        .size(px(12.))
                                        .flex_none()
                                        .rounded_full()
                                        .border_2()
                                        .border_color(colors.surface)
                                        .bg(colors.color("chart-1")),
                                )
                                .when(index < last, |this| {
                                    this.child(
                                        div()
                                            .flex_1()
                                            .h(px(2.))
                                            .rounded(px(1.))
                                            .bg(colors.border_strong),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_color(colors.muted)
                                .child(if milestone.games == 1 {
                                    t("playerCard.activity.milestoneFirst")
                                } else {
                                    t_args(
                                        "playerCard.activity.milestoneGames",
                                        &[("count", &milestone.games.to_string())],
                                    )
                                }),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format::date(&milestone.reached)),
                        )
                        .children(days.map(|days| {
                            div().text_color(colors.muted).child(t_args(
                                "playerCard.activity.afterRegistering",
                                &[("count", &days.to_string())],
                            ))
                        }))
                }),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::state::player_activity::PlayerQueueMinutes;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    fn month(period: &str, queues: &[(&str, i32)]) -> PlayerActivityMonth {
        PlayerActivityMonth {
            period: period.into(),
            games: queues.len() as i32,
            minutes: queues.iter().map(|(_, minutes)| minutes).sum(),
            queues: queues
                .iter()
                .map(|(queue, minutes)| PlayerQueueMinutes {
                    queue: (*queue).into(),
                    minutes: *minutes,
                })
                .collect(),
        }
    }

    #[test]
    fn keeps_a_queue_colour_and_folds_unknown_queues_into_other() {
        assert_eq!(activity_queue("global"), 0);
        assert_eq!(activity_queue("tmm_3v3"), 3);
        assert_eq!(activity_queue("coop"), OTHER_QUEUE);
        let bars = month_bars(
            &[month(
                "2026-01",
                &[
                    ("coop", 10),
                    ("ladder_1v1", 30),
                    ("global", 20),
                    ("custom", 5),
                ],
            )],
            24,
        );
        assert_eq!(bars[0].queues, vec![(0, 20), (1, 30), (OTHER_QUEUE, 15)]);
    }

    #[test]
    fn shows_the_last_months_or_one_bar_per_year() {
        let months = [
            month("2025-11", &[("global", 60)]),
            month("2025-12", &[]),
            month("2026-01", &[("tmm_2v2", 30)]),
        ];
        let recent: Vec<String> = month_bars(&months, 2)
            .into_iter()
            .map(|b| b.period)
            .collect();
        assert_eq!(recent, vec!["2025-12", "2026-01"]);
        let years = year_bars(&months);
        assert_eq!(
            years
                .iter()
                .map(|b| (b.period.as_str(), b.minutes, b.games))
                .collect::<Vec<_>>(),
            vec![("2025", 60, 1), ("2026", 30, 1)]
        );
        assert_eq!(queues_in(&years), vec![0, 2]);
    }

    #[test]
    fn finds_the_busiest_month_the_earlier_of_a_tie() {
        let months = [
            month("2026-01", &[("global", 30)]),
            month("2026-02", &[("global", 30)]),
            month("2026-03", &[]),
        ];
        assert_eq!(busiest_month(&months).unwrap().period, "2026-01");
        assert!(busiest_month(&months[2..]).is_none());
    }

    #[test]
    fn moves_the_utc_week_into_a_time_zone() {
        let mut utc = vec![0; WEEK_HOURS];
        utc[0] = 10;
        utc[167] = 5;
        let berlin = local_week(&utc, 60);
        assert_eq!((berlin[1], berlin[0]), (10, 5));
        assert_eq!(local_week(&utc, -300)[163], 10);
        assert_eq!(local_week(&[], 60).len(), WEEK_HOURS);
    }

    #[test]
    fn picks_round_steps_hours_and_days() {
        assert_eq!(hour_step(0.), 1.);
        assert_eq!(hour_step(7.), 2.);
        assert_eq!(hour_step(37.), 10.);
        assert_eq!(hour_step(180.), 50.);
        assert_eq!(
            days_between("2026-01-01T00:00:00Z", "2026-01-10T12:00:00Z"),
            Some(9)
        );
        assert_eq!(days_between("", "2026-01-10T12:00:00Z"), None);
        let _guard = crate::i18n::lock_language();
        crate::i18n::set_language("en");
        assert_eq!(played_hours(0.), "0.0");
        assert_eq!(played_hours(90.), "1.5");
        assert_eq!(played_hours(596.), "9.9");
        assert_eq!(played_hours(1_234. * 60. + 20.), "1,234");
    }

    #[test]
    fn counts_back_twelve_months() {
        let months = last_twelve_months(parse_instant("2026-02-15T00:00:00Z").unwrap());
        assert_eq!(months.first().unwrap(), "2026-02");
        assert_eq!(months.last().unwrap(), "2025-03");
        assert_eq!(months.len(), 12);
    }
}
