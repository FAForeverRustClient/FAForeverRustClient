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
mod summary;

use std::collections::{HashMap, HashSet};

use faf_domain::state::player_report::{PlayerMapTrend, PlayerPeriodStat, PlayerRelation};
use faf_domain::state::{PlayerCardCommand, PlayerCardProfile, PlayerCardStatus, PlayerMapStats};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, IconName, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::parts::{self, Record3};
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

/// The faction's emblem in its colour, as the web's `FactionIcon` draws it
/// beside a faction's name (the glyphs of
/// `ui/src/shared/components/FactionIcon.tsx`). An id without an emblem
/// (random, unknown) gets the faction-coloured dot instead, the same size.
pub(super) fn faction_mark(id: i32, size: f32, cx: &App) -> AnyElement {
    const UEF: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 1.5 45 55" fill="currentColor"><path d="M9 34.5 3.4 28.9 9 23.3l5.6 5.6L9 34.5Zm6.7 6.7-5.6-5.6 5.6-5.6 5.6 5.6-5.6 5.6Zm6.7 6.7-5.6-5.6 5.6-5.6 5.6 5.6-5.6 5.6Zm6.7-6.7-5.6-5.6 5.6-5.6 5.6 5.6-5.6 5.6Zm6.7-6.7-5.6-5.6 5.6-5.6 5.6 5.6-5.6 5.6ZM22.4 34.5 10.1 22.3 22.4 10l12.3 12.3-12.3 12.2Z"/></svg>"#;
    const AEON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 1 47 56" fill="currentColor"><path d="M23.2 28.7c-3.4 0-6.1-4.9-6.1-10.9 0-3.6 1-6.8 2.5-8.8C13.5 11.6 9 20.5 9 31.1h.4c5.3 0 9.7 3.7 10.7 8.7.4-3.4 1.7-5.9 3.1-5.9s2.7 2.5 3.1 5.9c1-5 5.4-8.7 10.7-8.7h.4c0-10.6-4.5-19.5-10.6-22.1 1.5 2 2.5 5.2 2.5 8.8 0 6-2.7 10.9-6.1 10.9Zm0 7.8c-1 0-1.9 2.7-1.9 6.1s.8 6.1 1.9 6.1 1.9-2.7 1.9-6.1-.9-6.1-1.9-6.1Z"/></svg>"#;
    const CYBRAN: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 2.75 25 27" fill="currentColor"><path d="m12.4 14.9-2.5 4.3h5l-2.5-4.3Zm4.3 4.8 6.5 3.7-3.3-5.6-.7.4-1-1.8 1.7-3h-3.5l-1-1.8.8-.4-3.3-5.7v7.5l3.8 6.7Zm-8.2.9L2 24.3h6.5v-.8h2.1l1.8 3 1.7-3h2.1v.8h6.5l-6.5-3.7H8.5Zm3.3-7.6V5.5l-3.2 5.7.7.4-1 1.8H4.8l1.7 3-1 1.8-.8-.4-3.2 5.6L8 19.7l3.8-6.7Z"/></svg>"#;
    const SERAPHIM: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 2.75 48 56" fill="currentColor"><path d="M18.7 35.7c1.1-1.9 3-3.1 5-3.1s3.9 1.2 5 3.1c-.9-3.7-2.8-6.3-5-6.3s-4.1 2.6-5 6.3Zm10.2 5.3c0-3.6-2.3-6.6-5.2-6.6s-5.1 3-5.1 6.6 2.3 6.6 5.1 6.6 5.2-3 5.2-6.6Zm-1 6.3c1.5-1.5 2.5-3.9 2.5-6.5 0-.9-.1-1.8-.3-2.6 0-.7.2-2.2-.4-4.4-.6-2.2-2-3.8-2.8-4.7 1.3-.3 2.4-1.4 3.2-2.7.8-1.4 1.7-3.5 2-7.1.3-3.6-.7-8.3-1.2-10 1.2 1.5 2.9 4.4 4 7.2 1.1 2.7 2.3 7 2.7 10 .5 3 .6 4.9.2 6.9-1.4-.8-2.3-.2-2.7.1-.4.3-1.2 1.2-1.6 2.3-.4 1.1-.6 2.7-.4 3.9.2 1.2.7 1.5 1.1 1.5s1.1-.2 2.6-2c1.5-1.7 2.6-3.8 3-4.9.4-1.1 1-2.8 1.5-4.7.4 3.5-.3 6.9-1.2 9.2-.9 2.4-2.2 4.8-5 7.8-2.7 3.1-5.6 4.9-8.6 5.6.4-.6.8-1.5 1-2.3.3-.9.3-1.8.4-2.6Zm-8.3 0c-1.5-1.5-2.6-3.9-2.6-6.5 0-1 .2-2 .4-2.9-.1-1.3 0-2.1.2-3.2.2-1.1.7-2.4 1.1-3.2-2.5-.8-3.7-2.3-4.4-4-.7-1.6-.9-4.3-.8-6.6.1-2.4.5-4 1-5.5-1.4 1.7-3 4.4-3.7 6-.7 1.7-1.4 4.3-1.6 6.2-.2 1.9-.2 3.7.4 5.8 1.5-.9 2.4-.2 2.7.1.4.3 1.2 1.3 1.7 2.5.4 1.3.5 2.5.3 3.7-.2 1.1-.7 1.4-1.1 1.4s-1.1-.2-2.6-1.9c-1.5-1.8-2.6-3.9-3-5-.4-1-.9-2.5-1.3-4.5-.5 3.4 0 6.1 1 9 1.1 2.9 3.3 5.8 5 7.8 1.7 2 4.6 4.5 8.6 5.6-.5-.9-.7-1.5-1-2.5-.2-.9-.3-1.7-.3-2.4Z"/></svg>"#;
    let color = faction_color(id, cx);
    let glyph = match id {
        1 => Some(UEF),
        2 => Some(AEON),
        3 => Some(CYBRAN),
        4 => Some(SERAPHIM),
        _ => None,
    };
    match glyph {
        Some(bytes) => gpui_kit::component::Icon::default()
            .data(bytes)
            .size(px(size))
            .flex_none()
            .text_color(color)
            .into_any_element(),
        None => div()
            .size(px(size))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(div().size(px(size * 0.6)).rounded_full().bg(color))
            .into_any_element(),
    }
}

/// A report period as the web writes it: a month (`YYYY-MM`) as its short
/// name and year (`monthLabel`, "Dec 2026"), a day (`YYYY-MM-DD`) as a date
/// (`dayLabel`). Anything else stays as sent.
fn period_label(period: &str) -> String {
    let mut parts = period.split('-');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(year), Some(month), None) => match (year.parse::<i64>(), month.parse::<u32>()) {
            (Ok(year), Ok(month)) if (1..=12).contains(&month) => {
                format!("{} {year}", crate::datetime::month_short(month))
            }
            _ => period.to_string(),
        },
        (Some(_), Some(_), Some(_)) => format::date(&format!("{period}T12:00:00Z")),
        _ => period.to_string(),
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

/// A percentage to one decimal, when a result is available.
fn percent(value: Option<f64>) -> String {
    value.map_or_else(
        || t("common.notAvailable"),
        |value| format!("{}%", format::decimal(value)),
    )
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
    let month = |day: &str| period_label(day.get(..7).unwrap_or(day));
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
/// only the first rows of the sorted whole. `last` is a table nothing follows
/// in its card, which runs onto the card's foot.
fn stats_table<T>(
    id: &'static str,
    rows: &[T],
    columns: &[Column<T>],
    limit: Option<usize>,
    last: bool,
    card: &PlayerCard,
    cx: &mut Context<PlayerCard>,
) -> AnyElement {
    if rows.is_empty() {
        return muted_line(t("playerCard.stats.noGames"), cx).into_any_element();
    }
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
            .px(px(6.))
            .py(px(9.))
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
        .bg(parts::tint(cx))
        .border_t_1()
        .border_b_1()
        .border_color(colors.border)
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.muted)
        .children(columns.iter().enumerate().map(|(index, column)| {
            let active = sort.filter(|sort| sort.column == index);
            let first_descending = rows
                .first()
                .is_some_and(|row| matches!((column.key)(row), SortKey::Number(_)));
            let toggle = move |card: &mut PlayerCard, cx: &mut Context<PlayerCard>| {
                let sorts = &mut card.statistics.sorts;
                let descending = sorts
                    .get(id)
                    .filter(|current| current.column == index)
                    .map_or(first_descending, |current| !current.descending);
                sorts.insert(
                    id,
                    Sort {
                        column: index,
                        descending,
                    },
                );
                cx.notify();
            };
            cell_box(index, column).py(px(5.)).child(
                div()
                    .id(SharedString::from(format!("{id}-sort-{index}")))
                    .role(Role::Button)
                    .aria_label(column.label.clone())
                    .tab_index(0)
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(3.))
                    .min_h(px(22.))
                    .cursor_pointer()
                    .when(active.is_some(), |this| this.text_color(colors.text))
                    .hover(|style| style.text_color(colors.text).underline())
                    .active(|style| style.opacity(0.75))
                    .focus_visible(|style| style.text_color(colors.text).underline())
                    .tooltip(parts::tip(column.label.clone()))
                    .on_click(cx.listener(move |card, _, _, cx| toggle(card, cx)))
                    .on_key_down(cx.listener(move |card, event: &KeyDownEvent, _, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            toggle(card, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .child(div().truncate().child(column.label.clone()))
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
    let body = order[..shown].iter().enumerate().map(|(position, &row)| {
        // `.player-tab-table:last-child`: the last row of a table that ends
        // the card sits on the card's own edge and draws no rule.
        let edge = last && position + 1 == shown;
        div()
            .id(("stats-row", row))
            .flex()
            .when(!edge, |row| row.border_b_1().border_color(colors.border))
            .text_size(px(12.))
            .hover(|style| style.bg(colors.surface_hover.opacity(0.55)))
            .children(columns.iter().enumerate().map(|(index, column)| {
                cell_box(index, column)
                    .when(index == 0, |cell| cell.font_weight(FontWeight::MEDIUM))
                    .child((column.cell)(&rows[row], cx))
            }))
    });
    // Keep column alignment on narrow windows. Only the table scrolls sideways.
    let minimum = 90.
        + columns
            .iter()
            .skip(1)
            .map(|column| column.width)
            .sum::<f32>();
    div()
        .id(id)
        .min_w_0()
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .mx(-colors.space(4))
        .when(last, |table| table.mb(-colors.space(4)))
        .child(
            div()
                .min_w(px(minimum))
                .flex()
                .flex_col()
                .child(head)
                .children(body),
        )
        .into_any_element()
}

/// W-L-D, sorted by the wins.
fn record_column<T: 'static>(label: String, record: fn(&T) -> Record3) -> Column<T> {
    Column::new(
        label,
        110.,
        move |row| number_key(record(row).wins),
        move |row, cx| parts::record_text(record(row), " / ", cx).into_any_element(),
    )
}

/// Wins out of wins and losses. A row with neither
/// sorts below every rate.
fn rate_column<T: 'static>(label: String, record: fn(&T) -> Record3) -> Column<T> {
    Column::new(
        label,
        104.,
        move |row| {
            let r = record(row);
            number_key(decided_rate(r.wins, r.losses).unwrap_or(-1.))
        },
        move |row, cx| {
            let r = record(row);
            let rate = decided_rate(r.wins, r.losses);
            let colors = tokens(cx);
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .when_some(rate, |row, rate| {
                    row.child(
                        div()
                            .w(px(32.))
                            .h(px(4.))
                            .rounded_full()
                            .bg(colors.border)
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .bg(colors.muted)
                                    .w(relative(rate as f32 / 100.)),
                            ),
                    )
                })
                .child(div().flex().justify_end().w(px(44.)).child(percent(rate)))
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

    // `.settings-segmented.player-stats-views`: the two views with their
    // icons, the chosen one on the hover ground.
    let switcher = parts::segmented("stats-views", t("playerCard.stats.viewsAria"), cx)
        .children(
            [
                (
                    StatisticsView::Performance,
                    "stats-view-performance",
                    "leaderboard",
                    "playerCard.stats.viewPerformance",
                ),
                (
                    StatisticsView::Activity,
                    "stats-view-activity",
                    "activity",
                    "playerCard.stats.viewActivity",
                ),
            ]
            .map(|(option, id, icon, key)| {
                parts::segment(
                    id,
                    t(key),
                    Some(icon),
                    view == option,
                    false,
                    move |card, cx| {
                        card.statistics.view = option;
                        cx.notify();
                    },
                    cx,
                )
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

/// Let an entire table wrap to the next line before its columns get crowded.
fn paired(left: AnyElement, right: AnyElement, minimum: f32, cx: &App) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_start()
        .gap(tokens(cx).space(3))
        .children([left, right].map(|body| {
            div()
                .flex_grow(1.)
                .flex_basis(px(minimum))
                .min_w_0()
                .child(body)
        }))
}

fn section(
    title: String,
    count: Option<String>,
    action: Option<AnyElement>,
    body: AnyElement,
    cx: &App,
) -> AnyElement {
    let colors = tokens(cx);
    parts::panel(cx)
        .flex()
        .flex_col()
        .min_w_0()
        .overflow_hidden()
        .p(colors.space(4))
        .gap(colors.space(3))
        .child(
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap(colors.space(2))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .when_some(count, |head, count| {
                    head.child(parts::count_chip(count, cx))
                })
                .when_some(action, |head, action| {
                    head.child(div().ml_auto().child(action))
                }),
        )
        .child(body)
        .into_any_element()
}

/// The report holds up to twelve active months. Keep the plot chronological
/// even when the table below is sorted by games, record or rating.
fn monthly_chart(months: &[PlayerPeriodStat], cx: &App) -> Div {
    let colors = tokens(cx);
    let peak = months
        .iter()
        .map(|m| m.rating_delta_hundredths.unsigned_abs())
        .max()
        .unwrap_or(0)
        .max(1);
    let half = 44.;
    let axis = div()
        .absolute()
        .left_0()
        .right_0()
        .top(px(half))
        .h(px(1.))
        .bg(colors.border_strong);
    let bars = months.iter().enumerate().map(|(index, month)| {
        let delta = month.rating_delta_hundredths;
        let height = (half * delta.unsigned_abs() as f32 / peak as f32).max(2.);
        let label = period_label(&month.period);
        let tooltip = format!(
            "{} \u{b7} {} {}",
            label,
            t("playerCard.stats.rating"),
            signed_rating(delta)
        );
        let color = if delta > 0 { colors.ok } else { colors.error };
        div()
            .id(("monthly-rating", index))
            .role(Role::Image)
            .aria_label(tooltip.clone())
            .flex()
            .flex_col()
            .items_center()
            .flex_1()
            .min_w_0()
            .rounded(colors.radius("sm"))
            .hover(|style| style.bg(colors.surface_hover.opacity(0.5)))
            .tooltip(parts::tip(tooltip))
            .child(
                div()
                    .flex()
                    .justify_center()
                    .w_full()
                    .h(px(half * 2. + 1.))
                    .when(delta != 0, |plot| {
                        plot.child(
                            div()
                                .mt(px(if delta > 0 { half - height } else { half + 1. }))
                                .h(px(height))
                                .w(relative(0.62))
                                .max_w(px(32.))
                                .bg(color.opacity(0.68))
                                .when(delta > 0, |bar| bar.rounded_t(px(3.)))
                                .when(delta < 0, |bar| bar.rounded_b(px(3.))),
                        )
                    }),
            )
            .child(
                div()
                    .mt(px(4.))
                    .text_size(px(11.))
                    .text_color(colors.muted)
                    .truncate()
                    .max_w_full()
                    .child(
                        label
                            .rsplit_once(' ')
                            .map_or(label.as_str(), |(name, _)| name)
                            .to_owned(),
                    ),
            )
    });
    let span = match (months.first(), months.last()) {
        (Some(first), Some(last)) => t_args(
            "playerCard.stats.monthRange",
            &[
                ("from", &period_label(&first.period)),
                ("to", &period_label(&last.period)),
            ],
        ),
        _ => String::new(),
    };
    div()
        .flex()
        .flex_col()
        .gap(colors.space(2))
        .child(
            div()
                .flex()
                .justify_between()
                .text_color(colors.muted)
                .text_size(px(12.))
                .child(t("playerCard.stats.rating"))
                .child(span),
        )
        .child(div().relative().flex().child(axis).children(bars))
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
    let overview = summary::performance(profile, stats, cx);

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
                |q, _| {
                    div()
                        .truncate()
                        .child(format::leaderboard_label(&q.queue))
                        .into_any_element()
                },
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
        true,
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
                |p, _| period_label(&p.period).into_any_element(),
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
        true,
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
        true,
        card,
        cx,
    );
    let card_of = |title: String, body: AnyElement, cx: &App| section(title, None, None, body, cx);
    let breakdown = div()
        .flex()
        .flex_col()
        .gap(colors.space(3))
        .child(card_of(t("playerCard.stats.ratingGainTitle"), queues, cx))
        .child(card_of(t("playerCard.stats.factionsTitle"), factions, cx));
    let timeline = div()
        .flex()
        .flex_col()
        .gap(colors.space(3))
        .when(report.months.len() >= 2, |timeline| {
            timeline.child(monthly_chart(&report.months, cx))
        })
        .child(monthly);
    let tables = paired(
        breakdown.into_any_element(),
        card_of(
            t("playerCard.stats.monthlyTitle"),
            timeline.into_any_element(),
            cx,
        ),
        540.,
        cx,
    );

    let relations = paired(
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
        540.,
        cx,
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
        .child(overview)
        .child(tables)
        .child(relations)
        .child(card_of(
            t("playerCard.stats.improvementTitle"),
            insights.into_any_element(),
            cx,
        ))
        .into_any_element()
}

/// A faction's emblem and name (`.player-stats-faction`).
fn faction_name(faction: i32, cx: &App) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(tokens(cx).space(2))
        .child(faction_mark(faction, 16., cx))
        .child(div().truncate().child(faction_label(faction)))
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
                    .min_h(px(30.))
                    .gap(px(8.))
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
        let last = matching.len() <= shown;
        let table = stats_table(id, &matching, &columns, Some(shown), last, card, cx);
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(table)
            .when(!last, |this| {
                let more = (matching.len() - shown).min(20);
                // `.player-tab-card-foot`: centred under the rows.
                this.child(
                    div().flex().justify_center().child(
                        crate::controls::button(SharedString::from(format!("{id}-more")))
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
    section(
        title,
        Some(format::number(rows.len() as i64)),
        search,
        body,
        cx,
    )
}

/// An insight's panel: green for what went well, red for what went badly,
/// and neutral with nothing in it.
fn insight(good: bool, has_entries: bool, title: String, cx: &App) -> Div {
    let colors = tokens(cx).clone();
    let tone = if good { colors.ok } else { colors.error };
    div()
        .flex_grow(1.)
        .flex_basis(px(236.))
        .min_w_0()
        .flex()
        .flex_col()
        .gap(colors.space(2))
        .p(colors.space(3))
        .rounded(colors.radius("md"))
        .bg(parts::tint(cx))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .flex()
                .items_center()
                .gap(colors.space(2))
                .when(has_entries, |head| {
                    head.child(div().flex_none().size(px(6.)).rounded_full().bg(tone))
                })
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
            entry(period_label(&row.period), line, cx)
        })
        .collect();
    insight(good, !rows.is_empty(), title, cx)
        .when(rows.is_empty(), |this| this.child(muted_line(empty, cx)))
        .when(!rows.is_empty(), |this| {
            this.child(entries_list(entries, cx).flex_grow(1.))
        })
        .when(rows.len() > 3, |this| {
            this.child(
                div().child(
                    crate::controls::button(SharedString::from(format!("insight-{id}")))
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
    fn names_a_report_month_and_keeps_what_it_cannot_read() {
        let _guard = crate::i18n::lock_language();
        crate::i18n::set_language("en");
        assert_eq!(period_label("2026-12"), "Dec 2026");
        assert_eq!(period_label("2026-13"), "2026-13");
        assert_eq!(period_label("soon"), "soon");
        assert_ne!(period_label("2026-12-14"), "2026-12-14");
    }

    #[test]
    fn says_a_streak_in_months() {
        let _guard = crate::i18n::lock_language();
        crate::i18n::set_language("en");
        assert_eq!(streak_detail("2026-01-03", "2026-01-20"), "Jan 2026");
        assert_eq!(
            streak_detail("2025-12-30", "2026-01-02"),
            "Dec 2025 to Jan 2026"
        );
    }
}
