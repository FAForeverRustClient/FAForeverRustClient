//! The player card's Statistics tab, a port of
//! `ui/src/features/player-card/PlayerStatistics.tsx`: faftracker.xyz's
//! player report, read off the same game-history scan as the Maps and Results
//! tabs (issue 606). Only what the games themselves say.
//!
//! Two parts behind a switch (issue 748): Performance, the tracker's report,
//! and Activity ([`activity`]), when and how long the games were played. Both
//! read the same scan, so switching costs nothing.

mod activity;
mod ranked;

use std::collections::{HashMap, HashSet};

use faf_domain::state::player_report::{PlayerMapTrend, PlayerPeriodStat, PlayerRelation};
use faf_domain::state::{PlayerCardCommand, PlayerCardProfile, PlayerCardStatus, PlayerMapStats};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, IconName, Selectable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::parts::{self, Record3, StatTile};
use super::{CardTab, PlayerCard};
use crate::i18n::{t, t_args};
use crate::theme::tokens;
use crate::views::leaderboard::format;

pub(super) use activity::played_hours;

/// The two parts of the tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum StatisticsView {
    #[default]
    Performance,
    Activity,
}

/// A column sorted, and which way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sort {
    column: usize,
    descending: bool,
}

/// A teammate or opponent table's search and how many rows it shows.
#[derive(Default)]
struct RelationState {
    input: Option<Entity<InputState>>,
    /// Rows past the first ten, twenty per "show more".
    more: usize,
    _subscription: Option<Subscription>,
}

#[derive(Default)]
pub(super) struct State {
    /// The part shown. The Overview's time played opens Activity.
    pub(super) view: StatisticsView,
    /// The sorted column of each table, by the table's id.
    sorts: HashMap<&'static str, Sort>,
    teammates: RelationState,
    opponents: RelationState,
    /// The insights opened past their first three, by id.
    expanded: HashSet<&'static str>,
    activity: activity::ActivityState,
}

// ---- Factions, shared with the Overview.

/// The faction's name in the reader's language, by the game's faction id.
pub(super) fn faction_label(id: i32) -> String {
    t(match id {
        1 => "factions.uef",
        2 => "factions.aeon",
        3 => "factions.cybran",
        4 => "factions.seraphim",
        5 => "factions.random",
        _ => "factions.unknown",
    })
}

/// The faction's colour, by the game's faction id.
pub(super) fn faction_color(id: i32, cx: &App) -> Hsla {
    let colors = tokens(cx);
    match id {
        1 => colors.color("faction-uef"),
        2 => colors.color("faction-aeon"),
        3 => colors.color("faction-cybran"),
        4 => colors.color("faction-seraphim"),
        _ => colors.muted,
    }
}

/// The achievement events that count each faction's plays and wins, by the
/// game's faction id, in the web client's order.
const FACTION_EVENTS: [(i32, &str, &str); 4] = [
    (
        2,
        "96ccc66a-c5a0-4f48-acaa-888b00778b57",
        "a6b51c26-64e6-4e7a-bda7-ea1cfe771ebb",
    ),
    (
        3,
        "ad193982-e7ca-465c-80b0-5493f9739559",
        "56b06197-1890-42d0-8b59-25e1add8dc9a",
    ),
    (
        1,
        "1b900d26-90d2-43d0-a64e-ed90b74c3704",
        "7be6fdc5-7867-4467-98ce-f7244a66625a",
    ),
    (
        4,
        "fefcb392-848f-4836-9683-300b283bc308",
        "15b6c19a-6084-4e82-ada9-6c30e282191f",
    ),
];

/// Games and wins per faction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FactionRecord {
    pub faction: i32,
    pub games: i32,
    pub wins: i32,
}

/// Games and wins per faction, from the profile's event counters. The
/// Overview's faction strip reads these; this tab counts the games instead.
pub(super) fn faction_records(profile: &PlayerCardProfile) -> Vec<FactionRecord> {
    let count = |id: &str| {
        profile
            .events
            .iter()
            .find(|event| event.event_id == id)
            .map_or(0, |event| event.count)
    };
    FACTION_EVENTS
        .iter()
        .map(|(faction, plays, wins)| FactionRecord {
            faction: *faction,
            games: count(plays),
            wins: count(wins).min(count(plays)),
        })
        .collect()
}

// ---- Figures.

/// Wins out of wins and losses, in percent; `None` with neither.
fn decided_rate(wins: i32, losses: i32) -> Option<f64> {
    (wins + losses > 0).then(|| f64::from(wins) / f64::from(wins + losses) * 100.)
}

/// A percentage to one decimal, or a dash for none.
fn percent(value: Option<f64>) -> String {
    value.map_or("\u{2013}".to_string(), |value| {
        format!("{}%", format::decimal(value))
    })
}

/// Hundredths of a rating point, signed, to two decimals as the tracker
/// prints them.
fn signed_rating(hundredths: i32) -> String {
    let value = f64::from(hundredths) / 100.;
    let mut text = format!("{:.2}", value.abs());
    if crate::i18n::language() != "en" {
        text = text.replace('.', ",");
    }
    match hundredths.signum() {
        1 => format!("+{text}"),
        -1 => format!("-{text}"),
        _ => text,
    }
}

fn signed_cell(hundredths: i32, cx: &App) -> AnyElement {
    parts::signed(f64::from(hundredths), signed_rating(hundredths), cx).into_any_element()
}

/// The span of a streak's first and last days as months.
fn streak_detail(first: &str, last: &str) -> String {
    let month = |day: &str| day.get(..7).unwrap_or(day).to_string();
    if first.is_empty() {
        t("playerCard.stats.noGames")
    } else if month(first) == month(last) {
        month(first)
    } else {
        t_args(
            "playerCard.stats.monthRange",
            &[("from", &month(first)), ("to", &month(last))],
        )
    }
}

// ---- Sortable tables.

/// What a column sorts by: a number, or text for a name column.
#[derive(Debug, Clone, PartialEq)]
enum SortKey {
    Number(f64),
    Text(String),
}

/// How a column draws one row's cell.
type CellRenderer<T> = Box<dyn Fn(&T, &App) -> AnyElement>;

/// One column of a statistics table: its heading, width, what it sorts by
/// and what it shows.
struct Column<T> {
    label: String,
    /// The width of a figure column; the first column takes the slack.
    width: f32,
    key: Box<dyn Fn(&T) -> SortKey>,
    cell: CellRenderer<T>,
}

impl<T> Column<T> {
    fn new(
        label: String,
        width: f32,
        key: impl Fn(&T) -> SortKey + 'static,
        cell: impl Fn(&T, &App) -> AnyElement + 'static,
    ) -> Self {
        Self {
            label,
            width,
            key: Box::new(key),
            cell: Box::new(cell),
        }
    }
}

/// The order of `rows` the sort asks for, as indices, or as given while no
/// column is chosen. Ties keep their given order.
fn sort_rows(keys: &[SortKey], sort: Option<Sort>) -> Vec<usize> {
    let mut order: Vec<usize> = (0..keys.len()).collect();
    let Some(sort) = sort else {
        return order;
    };
    order.sort_by(|&a, &b| {
        let ordering = match (&keys[a], &keys[b]) {
            (SortKey::Number(left), SortKey::Number(right)) => left.total_cmp(right),
            (SortKey::Text(left), SortKey::Text(right)) => left
                .to_lowercase()
                .cmp(&right.to_lowercase())
                .then_with(|| left.cmp(right)),
            (SortKey::Number(_), SortKey::Text(_)) => std::cmp::Ordering::Less,
            (SortKey::Text(_), SortKey::Number(_)) => std::cmp::Ordering::Greater,
        };
        if sort.descending {
            ordering.reverse()
        } else {
            ordering
        }
    });
    order
}

fn number_key(value: impl Into<f64>) -> SortKey {
    SortKey::Number(value.into())
}

/// A table with a name column that takes the slack and figures after it,
/// every column sortable by a click on its heading: numbers high to low on
/// the first click, text A to Z, the second click reversing. `limit` shows
/// only the first rows of the sorted whole.
fn stats_table<T>(
    id: &'static str,
    rows: &[T],
    columns: &[Column<T>],
    limit: Option<usize>,
    card: &PlayerCard,
    cx: &mut Context<PlayerCard>,
) -> AnyElement {
    let colors = tokens(cx).clone();
    let sort = card.statistics.sorts.get(id).copied();
    let order = match sort {
        Some(sort) => {
            let keys: Vec<SortKey> = rows
                .iter()
                .map(|row| (columns[sort.column].key)(row))
                .collect();
            sort_rows(&keys, Some(sort))
        }
        None => (0..rows.len()).collect(),
    };
    let cell_box = |index: usize, column: &Column<T>| {
        let cell = div()
            .flex()
            .items_center()
            .px(colors.space(3))
            .py(px(8.))
            .whitespace_nowrap();
        let cell = if index == 0 {
            cell.flex_1().min_w_0().pl(colors.space(4))
        } else {
            cell.w(px(column.width)).flex_none().justify_end()
        };
        // The last column ends where the card's padding does.
        cell.when(index + 1 == columns.len(), |cell| cell.pr(colors.space(4)))
    };
    let head = div()
        .flex()
        .bg(colors.sidebar)
        .border_t_1()
        .border_b_1()
        .border_color(colors.border)
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.subtle)
        .children(columns.iter().enumerate().map(|(index, column)| {
            let active = sort.filter(|sort| sort.column == index);
            let first_descending = rows
                .first()
                .is_some_and(|row| matches!((column.key)(row), SortKey::Number(_)));
            cell_box(index, column).py(px(7.)).child(
                div()
                    .id(SharedString::from(format!("{id}-sort-{index}")))
                    .role(Role::Button)
                    .aria_label(column.label.clone())
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .cursor_pointer()
                    .when(active.is_some(), |this| this.text_color(colors.text))
                    .hover(|style| style.text_color(colors.text))
                    .on_click(cx.listener(move |card, _, _, cx| {
                        let sorts = &mut card.statistics.sorts;
                        let next = match sorts.get(id) {
                            Some(sort) if sort.column == index => Sort {
                                column: index,
                                descending: !sort.descending,
                            },
                            _ => Sort {
                                column: index,
                                descending: first_descending,
                            },
                        };
                        sorts.insert(id, next);
                        cx.notify();
                    }))
                    .child(column.label.to_uppercase())
                    .when_some(active, |this, sort| {
                        this.child(
                            Icon::new(if sort.descending {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronUp
                            })
                            .size(px(11.)),
                        )
                    }),
            )
        }));
    let shown = limit.map_or(order.len(), |limit| limit.min(order.len()));
    let body = order[..shown].iter().map(|&row| {
        div()
            .flex()
            .border_b_1()
            .border_color(colors.border)
            .text_size(px(12.))
            .hover(|style| style.bg(colors.surface_hover.opacity(0.55)))
            .children(columns.iter().enumerate().map(|(index, column)| {
                cell_box(index, column).child((column.cell)(&rows[row], cx))
            }))
    });
    // The table runs to the card's edges, as the web client's does.
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .mx(-colors.space(4))
        .child(head)
        .children(body)
        .into_any_element()
}

/// W-L-D, sorted by the wins.
fn record_column<T: 'static>(label: String, record: fn(&T) -> Record3) -> Column<T> {
    Column::new(
        label,
        96.,
        move |row| number_key(record(row).wins),
        move |row, cx| parts::record_text(record(row), "\u{2013}", cx).into_any_element(),
    )
}

/// Wins out of wins and losses, with the record as a bar; a row with neither
/// sorts below every rate.
fn rate_column<T: 'static>(label: String, record: fn(&T) -> Record3) -> Column<T> {
    Column::new(
        label,
        120.,
        move |row| {
            let r = record(row);
            number_key(decided_rate(r.wins, r.losses).unwrap_or(-1.))
        },
        move |row, cx| {
            let r = record(row);
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(percent(decided_rate(r.wins, r.losses)))
                .child(parts::record_bar(r, 6., cx).w(px(40.)))
                .into_any_element()
        },
    )
}

fn games_column<T: 'static>(games: fn(&T) -> i32) -> Column<T> {
    Column::new(
        t("playerCard.stats.games"),
        72.,
        move |row| number_key(games(row)),
        move |row, _| format::number(games(row).into()).into_any_element(),
    )
}

pub(super) fn render(
    card: &mut PlayerCard,
    profile: &PlayerCardProfile,
    window: &mut Window,
    cx: &mut Context<PlayerCard>,
) -> AnyElement {
    let colors = tokens(cx).clone();
    let player_id = profile.player_id;
    card.ensure_history(CardTab::Statistics, player_id, cx);
    if card.card.map_stats_status == PlayerCardStatus::Failed {
        return parts::history_failure(&card.card.map_stats_error, player_id, cx);
    }
    let full = card.history_full(player_id);
    let Some(stats) = card.history(player_id) else {
        return parts::empty(t("playerCard.maps.loading"), cx).into_any_element();
    };
    if stats.total_games == 0 {
        return parts::empty(t("playerCard.maps.empty"), cx).into_any_element();
    }
    let view = card.statistics.view;
    if view == StatisticsView::Performance {
        ensure_search(card, true, window, cx);
        ensure_search(card, false, window, cx);
    }
    // Re-borrowed: the searches above needed the card mutably.
    let Some(stats) = card
        .card
        .map_stats
        .as_ref()
        .filter(|s| s.player_id == player_id)
    else {
        return div().into_any_element();
    };

    let switcher = div()
        .id("stats-views")
        .flex()
        .gap(px(2.))
        .role(Role::Group)
        .aria_label(t("playerCard.stats.viewsAria"))
        .children(
            [
                (
                    StatisticsView::Performance,
                    IconName::LayoutDashboard,
                    "playerCard.stats.viewPerformance",
                ),
                (
                    StatisticsView::Activity,
                    IconName::ChartPie,
                    "playerCard.stats.viewActivity",
                ),
            ]
            .map(|(option, icon, key)| {
                crate::controls::button(match option {
                    StatisticsView::Performance => "stats-view-performance",
                    StatisticsView::Activity => "stats-view-activity",
                })
                .small()
                .ghost()
                .selected(view == option)
                .icon(icon)
                .label(t(key))
                .on_click(cx.listener(move |card, _, _, cx| {
                    card.statistics.view = option;
                    cx.notify();
                }))
            }),
        )
        .into_any_element();
    // One bar over both parts: the switch at its start, the scope after it,
    // so switching moves nothing above the figures.
    let bar = parts::history_bar(stats, player_id, full, Some(switcher), cx)
        .unwrap_or_else(|| div().into_any_element());

    let body = match view {
        StatisticsView::Activity => activity::render(
            &card.statistics.activity,
            stats,
            full,
            &profile.registered_at,
            cx,
        ),
        StatisticsView::Performance => performance(card, profile, stats, cx),
    };
    div()
        .flex()
        .flex_col()
        .gap(colors.space(3))
        .min_w_0()
        .child(bar)
        .child(body)
        .into_any_element()
}

/// The search field of a teammate (`teammates`) or opponent table, made once.
fn ensure_search(
    card: &mut PlayerCard,
    teammates: bool,
    window: &mut Window,
    cx: &mut Context<PlayerCard>,
) {
    let state = if teammates {
        &mut card.statistics.teammates
    } else {
        &mut card.statistics.opponents
    };
    if state.input.is_some() {
        return;
    }
    let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("playerCard.stats.search")));
    let subscription = cx.subscribe_in(&input, window, |_, _, event: &InputEvent, _, cx| {
        if matches!(event, InputEvent::Change) {
            cx.notify();
        }
    });
    state.input = Some(input);
    state._subscription = Some(subscription);
}

/// The tracker's report: the figures, the queue, month and faction tables,
/// teammates and opponents, and the improvement detector.
fn performance(
    card: &PlayerCard,
    profile: &PlayerCardProfile,
    stats: &PlayerMapStats,
    cx: &mut Context<PlayerCard>,
) -> AnyElement {
    let colors = tokens(cx).clone();
    let report = &stats.report;
    let summary = ranked::ranked_record(
        stats,
        ranked::leaderboard_total_games(Some(&profile.ratings)),
    );
    let streak = |size: i32, key: &str, none: &str| {
        if size > 0 {
            t_args(key, &[("count", &size.to_string())])
        } else {
            t(none)
        }
    };
    let tiles = parts::stat_tiles(
        vec![
            StatTile::new(
                t("playerCard.stats.loadedGames"),
                format::number(stats.total_games.into()),
            ),
            StatTile::new(
                t("playerCard.stats.rankedGames"),
                format::number(summary.ranked_games.into()),
            ),
            StatTile::new(
                t("playerCard.stats.unrankedGames"),
                format::number(summary.unranked_games.into()),
            ),
            StatTile::new(
                t("playerCard.stats.draws"),
                format::number(summary.draws.into()),
            ),
            StatTile::new(
                t("playerCard.stats.rankedRecord"),
                format!(
                    "{}\u{2013}{}",
                    format::number(summary.wins.into()),
                    format::number(summary.losses.into())
                ),
            )
            .record(Record3 {
                wins: summary.wins,
                losses: summary.losses,
                draws: summary.draws,
            }),
            StatTile::new(
                t("playerCard.stats.rankedWinRate"),
                percent(summary.win_rate),
            ),
            StatTile::new(
                t("playerCard.stats.recentWinRate"),
                percent((report.recent_decided > 0).then(|| {
                    f64::from(report.recent_wins) / f64::from(report.recent_decided) * 100.
                })),
            ),
            StatTile::new(
                t("playerCard.stats.averageDuration"),
                t_args(
                    "playerCard.stats.minutes",
                    &[(
                        "minutes",
                        &format::decimal(f64::from(report.average_minutes_tenths) / 10.),
                    )],
                ),
            ),
            StatTile::new(
                t("playerCard.stats.maxWinStreak"),
                streak(
                    report.max_win_streak.size,
                    "playerCard.stats.winStreak",
                    "playerCard.stats.noWins",
                ),
            )
            .detail(streak_detail(
                &report.max_win_streak.first,
                &report.max_win_streak.last,
            )),
            StatTile::new(
                t("playerCard.stats.maxLossStreak"),
                streak(
                    report.max_loss_streak.size,
                    "playerCard.stats.lossStreak",
                    "playerCard.stats.noLosses",
                ),
            )
            .detail(streak_detail(
                &report.max_loss_streak.first,
                &report.max_loss_streak.last,
            )),
        ],
        5,
        cx,
    );

    // ---- Per queue, per month, per faction.
    use faf_domain::state::player_card::PlayerQueueStat;
    use faf_domain::state::player_report::PlayerFactionStat;
    let queue_record: fn(&PlayerQueueStat) -> Record3 = |q| Record3 {
        wins: q.wins,
        losses: q.losses,
        draws: q.draws,
    };
    let queues = stats_table(
        "stats-queues",
        &stats.queues,
        &[
            Column::new(
                t("playerCard.stats.queue"),
                0.,
                |q: &PlayerQueueStat| SortKey::Text(format::leaderboard_label(&q.queue)),
                |q, _| format::leaderboard_label(&q.queue).into_any_element(),
            ),
            games_column(|q: &PlayerQueueStat| q.games),
            record_column(t("playerCard.stats.recordColumn"), queue_record),
            rate_column(t("playerCard.stats.winRate"), queue_record),
            Column::new(
                t("playerCard.stats.total"),
                80.,
                |q: &PlayerQueueStat| number_key(q.rating_delta_hundredths),
                |q, cx| signed_cell(q.rating_delta_hundredths, cx),
            ),
            Column::new(
                t("playerCard.stats.average"),
                80.,
                |q: &PlayerQueueStat| {
                    number_key(f64::from(q.rating_delta_hundredths) / f64::from(q.games.max(1)))
                },
                |q, cx| {
                    let average =
                        (f64::from(q.rating_delta_hundredths) / f64::from(q.games.max(1))).round();
                    signed_cell(average as i32, cx)
                },
            ),
        ],
        None,
        card,
        cx,
    );
    let months: Vec<PlayerPeriodStat> = report.months.iter().rev().cloned().collect();
    let period_record: fn(&PlayerPeriodStat) -> Record3 = |p| Record3 {
        wins: p.wins,
        losses: p.losses,
        draws: p.draws,
    };
    let monthly = stats_table(
        "stats-months",
        &months,
        &[
            // By the period itself, `YYYY-MM`, which sorts as the calendar does.
            Column::new(
                t("playerCard.stats.month"),
                0.,
                |p: &PlayerPeriodStat| SortKey::Text(p.period.clone()),
                |p, _| p.period.clone().into_any_element(),
            ),
            games_column(|p: &PlayerPeriodStat| p.games),
            record_column(t("playerCard.stats.recordColumn"), period_record),
            rate_column(t("playerCard.stats.winRate"), period_record),
            Column::new(
                t("playerCard.stats.rating"),
                80.,
                |p: &PlayerPeriodStat| number_key(p.rating_delta_hundredths),
                |p, cx| signed_cell(p.rating_delta_hundredths, cx),
            ),
        ],
        None,
        card,
        cx,
    );
    let faction_record: fn(&PlayerFactionStat) -> Record3 = |f| Record3 {
        wins: f.wins,
        losses: f.losses,
        draws: f.draws,
    };
    let factions = stats_table(
        "stats-factions",
        &report.factions,
        &[
            Column::new(
                t("playerCard.stats.faction"),
                0.,
                |f: &PlayerFactionStat| SortKey::Text(faction_label(f.faction)),
                |f, cx| faction_name(f.faction, cx),
            ),
            games_column(|f: &PlayerFactionStat| f.games),
            record_column(t("playerCard.stats.recordColumn"), faction_record),
            rate_column(t("playerCard.stats.winRate"), faction_record),
        ],
        None,
        card,
        cx,
    );
    let pair = |left: AnyElement, right: AnyElement| {
        div()
            .flex()
            .gap(colors.space(3))
            .items_start()
            .child(div().flex_1().min_w_0().child(left))
            .child(div().flex_1().min_w_0().child(right))
    };
    let card_of = |title: String, body: AnyElement, cx: &App| {
        parts::tab_card(title, None, None, None, body, cx).into_any_element()
    };

    let tables = div()
        .flex()
        .flex_col()
        .gap(colors.space(3))
        .child(pair(
            card_of(t("playerCard.stats.ratingGainTitle"), queues, cx),
            card_of(t("playerCard.stats.monthlyTitle"), monthly, cx),
        ))
        .child(card_of(t("playerCard.stats.factionsTitle"), factions, cx));

    let relations = pair(
        relation_table(
            "stats-teammates",
            true,
            t("playerCard.stats.teammatesTitle"),
            t("playerCard.stats.teammate"),
            &report.teammates,
            card,
            cx,
        ),
        relation_table(
            "stats-opponents",
            false,
            t("playerCard.stats.opponentsTitle"),
            t("playerCard.stats.opponent"),
            &report.opponents,
            card,
            cx,
        ),
    );

    let worst_streak = (report.worst_loss_streak > 0).then(|| {
        t_args(
            "playerCard.stats.worstLossStreak",
            &[("count", &report.worst_loss_streak.to_string())],
        )
    });
    let insights = div()
        .flex()
        .flex_wrap()
        .gap(colors.space(3))
        .mt(colors.space(2))
        .child(period_insight(
            "best-months",
            true,
            t("playerCard.stats.bestMonths"),
            &report.best_months,
            t("playerCard.stats.bestMonthsEmpty"),
            None,
            card,
            cx,
        ))
        .child(period_insight(
            "worst-months",
            false,
            t("playerCard.stats.worstMonths"),
            &report.worst_months,
            t("playerCard.stats.worstMonthsEmpty"),
            worst_streak,
            card,
            cx,
        ))
        .child(period_insight(
            "best-days",
            true,
            t("playerCard.stats.bestDays"),
            &report.best_days,
            t("playerCard.stats.bestDaysEmpty"),
            None,
            card,
            cx,
        ))
        .child(period_insight(
            "worst-days",
            false,
            t("playerCard.stats.worstDays"),
            &report.worst_days,
            t("playerCard.stats.worstDaysEmpty"),
            None,
            card,
            cx,
        ))
        .child(map_insight(
            true,
            t("playerCard.stats.mapsGaining"),
            &report.maps_gaining,
            &report.recent_from,
            &report.recent_to,
            t("playerCard.stats.mapsGainingEmpty"),
            cx,
        ))
        .child(map_insight(
            false,
            t("playerCard.stats.mapsLosing"),
            &report.maps_losing,
            &report.recent_from,
            &report.recent_to,
            t("playerCard.stats.mapsLosingEmpty"),
            cx,
        ))
        .child({
            let rows = &report.runbacks;
            let entries = rows.iter().map(|row| {
                entry(
                    row.login.clone(),
                    t_args(
                        "playerCard.stats.runbackLine",
                        &[
                            (
                                "early",
                                &percent(Some(
                                    f64::from(row.early_wins) / f64::from(row.early_games.max(1))
                                        * 100.,
                                )),
                            ),
                            (
                                "late",
                                &percent(Some(
                                    f64::from(row.late_wins) / f64::from(row.late_games.max(1))
                                        * 100.,
                                )),
                            ),
                            ("count", &row.late_games.to_string()),
                        ],
                    ),
                    cx,
                )
            });
            insight(true, !rows.is_empty(), t("playerCard.stats.runbacks"), cx)
                .when(rows.is_empty(), |this| {
                    this.child(muted_line(t("playerCard.stats.runbacksEmpty"), cx))
                })
                .when(!rows.is_empty(), |this| {
                    this.child(entries_list(entries.collect(), cx))
                        .child(muted_line(t("playerCard.stats.runbacksNote"), cx))
                })
        });

    div()
        .flex()
        .flex_col()
        .gap(colors.space(3))
        .child(tiles)
        .child(tables)
        .child(relations)
        .child(card_of(
            t("playerCard.stats.improvementTitle"),
            insights.into_any_element(),
            cx,
        ))
        .into_any_element()
}

/// A faction's colour and name.
fn faction_name(faction: i32, cx: &App) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(tokens(cx).space(2))
        .child(
            div()
                .size(px(10.))
                .rounded_full()
                .bg(faction_color(faction, cx)),
        )
        .child(faction_label(faction))
        .into_any_element()
}

/// The tracker's teammate or opponent table: search, the first ten, more on
/// request.
fn relation_table(
    id: &'static str,
    teammates: bool,
    title: String,
    column: String,
    rows: &[PlayerRelation],
    card: &PlayerCard,
    cx: &mut Context<PlayerCard>,
) -> AnyElement {
    let colors = tokens(cx).clone();
    let state = if teammates {
        &card.statistics.teammates
    } else {
        &card.statistics.opponents
    };
    let needle = state
        .input
        .as_ref()
        .map(|input| input.read(cx).value().trim().to_lowercase())
        .unwrap_or_default();
    let matching: Vec<PlayerRelation> = rows
        .iter()
        .filter(|row| needle.is_empty() || row.login.to_lowercase().contains(&needle))
        .cloned()
        .collect();
    let shown = 10 + state.more;
    let search = state.input.as_ref().map(|input| {
        div()
            .w(px(180.))
            .child(
                Input::new(input)
                    .small()
                    .h(px(30.))
                    .bg(colors.surface)
                    .border_color(colors.border)
                    .rounded(colors.radius("md"))
                    .text_size(px(12.))
                    .prefix(
                        Icon::new(IconName::Search)
                            .size(px(13.))
                            .text_color(colors.muted),
                    )
                    .cleanable(true)
                    .aria_label(t_args("playerCard.stats.searchAria", &[("table", &title)])),
            )
            .into_any_element()
    });
    let body = if matching.is_empty() {
        parts::empty(t("playerCard.stats.noRelations"), cx).into_any_element()
    } else {
        let card_handle = cx.entity().downgrade();
        let columns = [
            Column::new(
                column,
                0.,
                |row: &PlayerRelation| SortKey::Text(row.login.to_lowercase()),
                move |row, cx| {
                    let colors = tokens(cx);
                    let login = row.login.clone();
                    let card = card_handle.clone();
                    div()
                        .id(SharedString::from(format!("{id}-{login}")))
                        .role(Role::Link)
                        .truncate()
                        .cursor_pointer()
                        .hover(|style| style.underline())
                        .text_color(colors.text)
                        .on_click(move |_, _, cx| {
                            let login = login.clone();
                            let _ = card.update(cx, |card, cx| {
                                card.send(
                                    PlayerCardCommand::Open {
                                        player_id: None,
                                        login,
                                    },
                                    cx,
                                );
                            });
                        })
                        .child(row.login.clone())
                        .into_any_element()
                },
            ),
            games_column(|row: &PlayerRelation| row.games),
            Column::new(
                t("playerCard.stats.winRate"),
                80.,
                // The tracker's own rate here: wins out of games, draws included.
                |row: &PlayerRelation| {
                    number_key(f64::from(row.wins) / f64::from(row.games.max(1)))
                },
                |row, _| {
                    percent(Some(
                        f64::from(row.wins) / f64::from(row.games.max(1)) * 100.,
                    ))
                    .into_any_element()
                },
            ),
            Column::new(
                t("playerCard.stats.net"),
                88.,
                |row: &PlayerRelation| number_key(row.net_hundredths),
                |row, cx| signed_cell(row.net_hundredths, cx),
            ),
            Column::new(
                t("playerCard.stats.gained"),
                80.,
                |row: &PlayerRelation| number_key(row.gained_hundredths),
                |row, cx| signed_cell(row.gained_hundredths, cx),
            ),
            Column::new(
                t("playerCard.stats.lostRating"),
                80.,
                |row: &PlayerRelation| number_key(row.lost_hundredths),
                |row, cx| signed_cell(-row.lost_hundredths, cx),
            ),
        ];
        let table = stats_table(id, &matching, &columns, Some(shown), card, cx);
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(table)
            .when(matching.len() > shown, |this| {
                let more = (matching.len() - shown).min(20);
                this.child(
                    div().pt(colors.space(2)).child(
                        crate::controls::button(SharedString::from(format!("{id}-more")))
                            .small()
                            .label(t_args(
                                "playerCard.stats.showMore",
                                &[("count", &more.to_string())],
                            ))
                            .on_click(cx.listener(move |card, _, _, cx| {
                                let state = if teammates {
                                    &mut card.statistics.teammates
                                } else {
                                    &mut card.statistics.opponents
                                };
                                state.more += 20;
                                cx.notify();
                            })),
                    ),
                )
            })
            .into_any_element()
    };
    parts::tab_card(
        title,
        Some(format::number(rows.len() as i64)),
        search,
        None,
        body,
        cx,
    )
    .into_any_element()
}

/// An insight's panel: green for what went well, red for what went badly,
/// and neutral with nothing in it.
fn insight(good: bool, has_entries: bool, title: String, cx: &App) -> Div {
    let colors = tokens(cx).clone();
    let tone = if good { colors.ok } else { colors.error };
    div()
        .flex_1()
        .min_w(px(220.))
        .flex()
        .flex_col()
        .gap(colors.space(2))
        .p(colors.space(3))
        .rounded(colors.radius("sm"))
        .border_1()
        .map(|this| {
            if has_entries {
                this.border_color(tone.opacity(0.4))
                    .bg(colors.surface_raised.blend(tone.opacity(0.04)))
            } else {
                this.border_color(colors.border).bg(colors.surface_raised)
            }
        })
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
}

fn muted_line(text: String, cx: &App) -> Div {
    div()
        .text_size(px(12.))
        .text_color(tokens(cx).muted)
        .child(text)
}

/// One entry of an insight: its name strong, its line muted under it.
fn entry(name: String, line: String, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
        .child(muted_line(line, cx))
}

/// Entries with a hairline between them.
fn entries_list(entries: Vec<Div>, cx: &App) -> Div {
    let colors = tokens(cx).clone();
    div()
        .flex()
        .flex_col()
        .gap(colors.space(2))
        .text_size(px(12.))
        .children(entries.into_iter().enumerate().map(|(index, entry)| {
            entry.when(index > 0, |this| {
                this.pt(colors.space(2))
                    .border_t_1()
                    .border_color(colors.border)
            })
        }))
}

/// Best or worst months or days: three, the rest on request.
#[allow(clippy::too_many_arguments)]
fn period_insight(
    id: &'static str,
    good: bool,
    title: String,
    rows: &[PlayerPeriodStat],
    empty: String,
    first_note: Option<String>,
    card: &PlayerCard,
    cx: &mut Context<PlayerCard>,
) -> Div {
    let all = card.statistics.expanded.contains(id);
    let shown = if all { rows.len() } else { rows.len().min(3) };
    let entries: Vec<Div> = rows[..shown]
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let mut line = t_args(
                "playerCard.stats.periodLine",
                &[
                    ("rating", &signed_rating(row.rating_delta_hundredths)),
                    ("rate", &percent(decided_rate(row.wins, row.losses))),
                    ("count", &row.games.to_string()),
                ],
            );
            if let (0, Some(note)) = (index, &first_note) {
                line = format!("{line}, {note}");
            }
            entry(row.period.clone(), line, cx)
        })
        .collect();
    insight(good, !rows.is_empty(), title, cx)
        .when(rows.is_empty(), |this| this.child(muted_line(empty, cx)))
        .when(!rows.is_empty(), |this| {
            this.child(entries_list(entries, cx))
        })
        .when(rows.len() > 3, |this| {
            this.child(
                div().child(
                    crate::controls::button(SharedString::from(format!("insight-{id}")))
                        .small()
                        .label(if all {
                            t("playerCard.stats.showFewer")
                        } else {
                            t_args(
                                "playerCard.stats.showMore",
                                &[("count", &(rows.len() - 3).to_string())],
                            )
                        })
                        .on_click(cx.listener(move |card, _, _, cx| {
                            let expanded = &mut card.statistics.expanded;
                            if !expanded.remove(id) {
                                expanded.insert(id);
                            }
                            cx.notify();
                        })),
                ),
            )
        })
}

/// Maps gaining or losing rating in the recent games.
fn map_insight(
    good: bool,
    title: String,
    rows: &[PlayerMapTrend],
    from: &str,
    to: &str,
    empty: String,
    cx: &App,
) -> Div {
    let entries: Vec<Div> = rows
        .iter()
        .map(|row| {
            entry(
                if row.map.is_empty() {
                    t("playerCard.maps.generated")
                } else {
                    row.map.clone()
                },
                t_args(
                    "playerCard.stats.mapLine",
                    &[
                        ("rating", &signed_rating(row.rating_delta_hundredths)),
                        ("count", &row.games.to_string()),
                    ],
                ),
                cx,
            )
        })
        .collect();
    insight(good, !rows.is_empty(), title, cx)
        .when(rows.is_empty(), |this| this.child(muted_line(empty, cx)))
        .when(!rows.is_empty() && !from.is_empty(), |this| {
            this.child(muted_line(
                t_args(
                    "playerCard.stats.recentPeriod",
                    &[("from", from), ("to", to)],
                ),
                cx,
            ))
        })
        .when(!rows.is_empty(), |this| {
            this.child(entries_list(entries, cx))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    #[test]
    fn sorts_numbers_and_names_keeping_ties_in_order() {
        let names = ["Bravo", "alpha", "Charlie"].map(|n| SortKey::Text(n.into()));
        let games = [5., 9., 5.].map(SortKey::Number);
        assert_eq!(sort_rows(&games, None), vec![0, 1, 2]);
        let descending = Sort {
            column: 1,
            descending: true,
        };
        assert_eq!(sort_rows(&games, Some(descending)), vec![1, 0, 2]);
        let ascending = Sort {
            column: 1,
            descending: false,
        };
        assert_eq!(sort_rows(&games, Some(ascending)), vec![0, 2, 1]);
        assert_eq!(sort_rows(&names, Some(ascending)), vec![1, 0, 2]);
    }

    #[test]
    fn writes_rates_and_rating_changes() {
        let _guard = crate::i18n::lock_language();
        crate::i18n::set_language("en");
        assert_eq!(decided_rate(0, 0), None);
        assert_eq!(decided_rate(3, 1), Some(75.));
        assert_eq!(percent(Some(52.47)), "52.5%");
        assert_eq!(signed_rating(1_234), "+12.34");
        assert_eq!(signed_rating(-5), "-0.05");
        assert_eq!(signed_rating(0), "0.00");
    }

    #[test]
    fn says_a_streak_in_months() {
        let _guard = crate::i18n::lock_language();
        crate::i18n::set_language("en");
        assert_eq!(streak_detail("2026-01-03", "2026-01-20"), "2026-01");
        assert_eq!(
            streak_detail("2025-12-30", "2026-01-02"),
            "2025-12 to 2026-01"
        );
    }
}
