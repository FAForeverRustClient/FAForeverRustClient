//! The player card's Results tab, a port of
//! `ui/src/features/player-card/PlayerResults.tsx` with its filter panel
//! (`ResultFiltersMenu.tsx`): the player's games, newest first, under the
//! Maps tab's three figures taken over the filtered games.
//!
//! As on the web, the list grows fifty rows per "Show more" and scrolls with
//! the rest of the tab: the card's content area is the one scroll container,
//! so the table has no scrollbar of its own.

mod filters;

use gpui_kit::component::scroll::ScrollableElement;

use crate::checkbox::Checkbox;
use faf_domain::state::{PlayerCardProfile, PlayerCardStatus, PlayerGameResult};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable, Icon, IconName, Selectable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::maps::{self, VaultIndex};
use super::parts::{self, Record3, StatTile};
use super::{CardTab, PlayerCard};
use crate::i18n::{t, t_args};
use crate::theme::tokens;
use crate::views::leaderboard::format;
use filters::{RatedFilter, ResultFilters};

/// Rows added per press of "Show more". A long history is thousands.
const PAGE: usize = 50;

/// The columns after the map, which takes the rest.
const DATE_WIDTH: f32 = 120.;
const QUEUE_WIDTH: f32 = 128.;
const RESULT_WIDTH: f32 = 92.;
const RATING_WIDTH: f32 = 104.;
const REPLAY_WIDTH: f32 = 96.;

#[derive(Default)]
pub(super) struct State {
    rated: RatedFilter,
    queues: Vec<String>,
    from: Option<Entity<InputState>>,
    to: Option<Entity<InputState>>,
    panel_open: bool,
    /// Where the press that last closed the panel from outside landed.
    closed_at: Option<Point<Pixels>>,
    extra_rows: usize,
    vault: VaultIndex,
    _subscriptions: Vec<Subscription>,
}

impl State {
    fn reset_rows(&mut self) {
        self.extra_rows = 0;
    }
}

/// Hundredths of a point, signed the way a change reads: +12.5, -11.14.
fn rating_change(hundredths: i32) -> String {
    let magnitude = hundredths.unsigned_abs();
    let whole = format::number((magnitude / 100).into());
    let cents = magnitude % 100;
    let mut text = whole;
    if cents > 0 {
        let fraction = format!("{cents:02}");
        text.push(decimal_separator());
        text.push_str(fraction.trim_end_matches('0'));
    }
    match hundredths.signum() {
        1 => format!("+{text}"),
        -1 => format!("-{text}"),
        _ => text,
    }
}

/// The reader's decimal mark, as `format::decimal` writes it.
fn decimal_separator() -> char {
    if format::decimal(0.5).contains(',') {
        ','
    } else {
        '.'
    }
}

/// One decimal place, signed the way a change reads: +12.5, -3.0.
fn signed_decimal(value: f64) -> String {
    let text = format::decimal(value.abs());
    if value > 0.0 {
        format!("+{text}")
    } else if value < 0.0 {
        format!("-{text}")
    } else {
        text
    }
}

/// Wins, losses and draws among `games`.
fn tally<'a>(games: impl Iterator<Item = &'a PlayerGameResult>) -> Record3 {
    let mut record = Record3::default();
    for game in games {
        match game.outcome.as_str() {
            "win" => record.wins += 1,
            "loss" => record.losses += 1,
            "draw" => record.draws += 1,
            _ => {}
        }
    }
    record
}

/// The sum of every rating change among `games`, and that sum spread over
/// the games that carried one; `None` when none did. An unrated game does
/// not pull the average towards zero.
fn rating_summary<'a>(games: impl Iterator<Item = &'a PlayerGameResult>) -> Option<(f64, f64)> {
    let (total, rated) = games
        .filter_map(|game| game.rating_change_hundredths)
        .fold((0_i64, 0_i64), |(total, rated), change| {
            (total + i64::from(change), rated + 1)
        });
    (rated > 0).then(|| {
        let total = total as f64 / 100.0;
        (total, total / rated as f64)
    })
}

pub(super) fn render(
    card: &mut PlayerCard,
    profile: &PlayerCardProfile,
    window: &mut Window,
    cx: &mut Context<PlayerCard>,
) -> AnyElement {
    let player_id = profile.player_id;
    card.ensure_history(CardTab::Results, player_id, cx);
    if card.card.map_stats_status == PlayerCardStatus::Failed {
        let error = card.card.map_stats_error.clone();
        return parts::history_failure(&error, player_id, cx);
    }
    match card.history(player_id) {
        None => return maps::loading(cx),
        Some(stats) if stats.games.is_empty() => {
            return parts::empty(t("playerCard.results.empty"), cx).into_any_element();
        }
        Some(_) => {}
    }
    maps::sync_vault(card, |card| &mut card.results.vault, cx);
    let (from, to) = date_inputs(card, window, cx);
    let Some(stats) = card.history(player_id) else {
        return maps::loading(cx);
    };
    let filters = ResultFilters {
        rated: card.results.rated,
        queues: card.results.queues.clone(),
        from: from.read(cx).value().to_string(),
        to: to.read(cx).value().to_string(),
    };
    let colors = tokens(cx).clone();
    let shown: Vec<usize> = filters::filter_results(&stats.games, &filters);
    let games = || shown.iter().map(|&index| &stats.games[index]);

    // Over every game the filters keep: the tiles answer "how did these games
    // go", whatever is scrolled.
    let record = tally(games());
    let rate = maps::win_rate(record.wins, record.losses);
    let rating = rating_summary(games());
    let rated_games = games()
        .filter(|game| game.rating_change_hundredths.is_some())
        .count();
    let rating_tile = match rating {
        Some((total, average)) => {
            StatTile::new(t("playerCard.results.ratingTotal"), signed_decimal(total)).detail(
                format!(
                    "{} {}",
                    signed_decimal(average),
                    t("playerCard.results.ratingAverage")
                ),
            )
        }
        None => StatTile::new(t("playerCard.results.ratingTotal"), "\u{2013}")
            .empty(true)
            .detail(t("playerCard.results.noRating")),
    };
    let tiles = parts::stat_tiles(
        vec![
            StatTile::new(
                t("playerCard.maps.gamesTotal"),
                format::number(shown.len() as i64),
            )
            .detail(t_args(
                "playerCard.maps.gamesSplit",
                &[
                    ("ranked", &format::number(rated_games as i64)),
                    (
                        "unranked",
                        &format::number((shown.len() - rated_games) as i64),
                    ),
                ],
            )),
            StatTile::new(t("playerCard.maps.winRate"), maps::rate_text(rate))
                .empty(rate.is_none())
                .record(record)
                .detail(maps::record_split(record)),
            rating_tile,
        ],
        3,
        cx,
    );

    let count = shown.len();
    let visible = count.min(PAGE + card.results.extra_rows);
    let more = visible < count;
    let compact = super::content_width(window) < 780.;
    let body = if count == 0 {
        // `.player-tab-card-empty`.
        div()
            .py(colors.space(4))
            .text_center()
            .text_size(px(13.))
            .text_color(colors.muted)
            .child(t("playerCard.results.filter.empty"))
            .into_any_element()
    } else {
        let vault = &card.results.vault;
        // `.player-tab-table`: to the card's sides under the list head. The
        // rows are part of the tab's own flow, so the card's content area is
        // the one thing that scrolls, as on the web. With no "Show more"
        // after it, the table runs onto the footnote, which takes the last
        // row's rule as its own.
        let table = div()
            .flex()
            .flex_col()
            .mx(-colors.space(4))
            .when(!more, |table| table.mb(px(-10.)))
            .child(header_row(compact, cx))
            .children(shown[..visible].iter().enumerate().map(|(index, &game)| {
                let last = !more && index + 1 == visible;
                game_row(vault, &stats.games[game], last, compact, cx)
            }));
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(table)
            .when(more, |body| {
                // `.player-tab-card-foot`: under the rows, where the reader
                // reaches their end.
                body.child(
                    div().flex().justify_center().child(
                        crate::controls::button("player-card-results-show-more")
                            .label(t_args(
                                "playerCard.results.showMore",
                                &[
                                    ("shown", &format::number(visible as i64)),
                                    ("total", &format::number(count as i64)),
                                ],
                            ))
                            .on_click(cx.listener(|card, _, _, cx| {
                                card.results.extra_rows += PAGE;
                                cx.notify();
                            })),
                    ),
                )
            })
            .into_any_element()
    };
    let hidden = (stats.total_games - stats.games.len() as i32).max(0);
    let options = filters::queue_options(&stats.games);
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .children(parts::history_bar(
            stats,
            player_id,
            card.history_full(player_id),
            None,
            cx,
        ))
        .child(tiles)
        .child(parts::tab_card(
            t("playerCard.tab.results"),
            Some(format::number(count as i64)),
            Some(filter_menu(card, &filters, options, &from, &to, cx)),
            Some(t_args(
                "playerCard.results.note",
                &[("hidden", &format::number(hidden.into()))],
            )),
            body,
            cx,
        ))
        .into_any_element()
}

/// The two date fields, made on first use. Each redraws the card as it is
/// typed into, so the list follows the dates.
fn date_inputs(
    card: &mut PlayerCard,
    window: &mut Window,
    cx: &mut Context<PlayerCard>,
) -> (Entity<InputState>, Entity<InputState>) {
    if let (Some(from), Some(to)) = (&card.results.from, &card.results.to) {
        return (from.clone(), to.clone());
    }
    let mut field = |cx: &mut Context<PlayerCard>| {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("____-__-__")
                .validate(|text, _| {
                    text.len() <= 10 && text.chars().all(|c| c.is_ascii_digit() || c == '-')
                })
        });
        let subscription = cx.subscribe(&input, |card, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                card.results.reset_rows();
                cx.notify();
            }
        });
        (input, subscription)
    };
    let (from, from_subscription) = field(cx);
    let (to, to_subscription) = field(cx);
    card.results
        ._subscriptions
        .extend([from_subscription, to_subscription]);
    card.results.from = Some(from.clone());
    card.results.to = Some(to.clone());
    (from, to)
}

/// The "Filters" button and the panel it opens under itself: rated or not,
/// the period, and the queues.
fn filter_menu(
    card: &PlayerCard,
    filters: &ResultFilters,
    queues: Vec<(String, usize)>,
    from: &Entity<InputState>,
    to: &Entity<InputState>,
    cx: &mut Context<PlayerCard>,
) -> AnyElement {
    let colors = tokens(cx).clone();
    let count = filters.active_count();
    let open = card.results.panel_open;
    let typed = !filters.from.is_empty() || !filters.to.is_empty();
    let title = t("playerCard.results.filter.button");
    // `.player-results-filter-button`: the client's button with the filter
    // mark and its word on the page's ground; it turns accent while a filter
    // is set. The count of set filters follows the word.
    let tone = if count > 0 {
        colors.accent
    } else if open {
        colors.text
    } else {
        colors.muted
    };
    let button = crate::controls::button("player-card-results-filters")
        .h(px(30.))
        .px(colors.space(3))
        .rounded(colors.radius("md"))
        .text_size(px(13.))
        .font_weight(FontWeight::NORMAL)
        .bg(colors.bg)
        .border_color(if count > 0 {
            colors.accent
        } else if open {
            colors.border_strong
        } else {
            colors.border
        })
        .text_color(tone)
        .icon(crate::theme::icon("filter").size(px(14.)).text_color(tone))
        .label(title.clone())
        .accessibility_label(title.clone())
        .aria_expanded(open)
        .when(count > 0, |this| {
            this.child(parts::count_chip(count.to_string(), cx))
        })
        .on_click(cx.listener(|card, event: &ClickEvent, _, cx| {
            // A press on the button while the panel is open has already
            // closed it from the panel's outside-press handler; that press
            // must not open it again.
            let pressed_at = match event {
                ClickEvent::Mouse(click) => Some(click.down.position),
                _ => None,
            };
            let just_closed = pressed_at.is_some() && card.results.closed_at == pressed_at;
            card.results.closed_at = None;
            if !just_closed {
                card.results.panel_open = !card.results.panel_open;
            }
            cx.notify();
        }));

    let section = |label: String, content: AnyElement| {
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(label),
            )
            .child(content)
    };
    let rated = div()
        .flex()
        .gap(colors.space(2))
        .children(
            [
                (RatedFilter::All, "playerCard.results.filter.ratedAll"),
                (RatedFilter::Rated, "playerCard.results.filter.ratedOnly"),
                (
                    RatedFilter::Unrated,
                    "playerCard.results.filter.unratedOnly",
                ),
            ]
            .into_iter()
            .map(|(value, key)| {
                crate::controls::button(SharedString::from(format!(
                    "player-card-results-rated-{key}"
                )))
                .small()
                .flex_1()
                .selected(filters.rated == value)
                .label(t(key))
                .on_click(cx.listener(move |card, _, _, cx| {
                    card.results.rated = value;
                    card.results.reset_rows();
                    cx.notify();
                }))
            }),
        )
        .into_any_element();
    let date = |key: &str, input: &Entity<InputState>| {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(2.))
            .text_size(px(12.))
            .child(div().text_color(colors.muted).child(t(key)))
            .child(Input::new(input).small().bg(colors.bg).aria_label(t(key)))
    };
    let period = div()
        .flex()
        .gap(colors.space(2))
        .child(date("playerCard.results.filter.from", from))
        .child(date("playerCard.results.filter.to", to))
        .into_any_element();
    let queue_list = div()
        .id("player-card-results-queues")
        .flex()
        .flex_col()
        .gap(px(2.))
        .max_h(px(220.))
        .overflow_y_scrollbar()
        .children(queues.into_iter().map(|(queue, games)| {
            let checked = filters.queues.contains(&queue);
            let toggled = queue.clone();
            div()
                .flex()
                .items_center()
                .gap(colors.space(2))
                .child(
                    Checkbox::new(SharedString::from(format!(
                        "player-card-results-queue-{queue}"
                    )))
                    .checked(checked)
                    .text_label(cx, format::leaderboard_label(&queue))
                    .on_click(cx.listener(move |card, on: &bool, _, cx| {
                        let queues = &mut card.results.queues;
                        queues.retain(|held| *held != toggled);
                        if *on {
                            queues.push(toggled.clone());
                        }
                        card.results.reset_rows();
                        cx.notify();
                    })),
                )
                .child(
                    div()
                        .ml_auto()
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(format::number(games as i64)),
                )
        }))
        .into_any_element();
    let panel = div()
        .id("player-card-results-filter-panel")
        .role(Role::Dialog)
        .aria_label(title)
        .occlude()
        .mt(px(34.))
        .w(px(300.))
        .flex()
        .flex_col()
        .gap(colors.space(3))
        .p(colors.space(3))
        .bg(colors.surface_raised)
        .border_1()
        .border_color(colors.border_strong)
        .rounded(colors.radius("md"))
        .shadow(colors.popover_shadow())
        .on_key_down(cx.listener(|card, event: &KeyDownEvent, _, cx| {
            // Escape closes the panel, not the card under it.
            if event.keystroke.key == "escape" {
                card.results.panel_open = false;
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .on_mouse_down_out(cx.listener(|card, event: &MouseDownEvent, _, cx| {
            card.results.panel_open = false;
            card.results.closed_at = Some(event.position);
            cx.notify();
        }))
        .child(section(t("playerCard.results.filter.rated"), rated))
        .child(section(t("playerCard.results.filter.period"), period))
        .child(section(t("playerCard.results.queue"), queue_list))
        .child(
            div().flex().justify_end().child(
                crate::controls::button("player-card-results-reset")
                    .ghost()
                    .small()
                    .disabled(count == 0 && !typed)
                    .label(t("playerCard.results.filter.reset"))
                    .on_click(cx.listener(|card, _, window, cx| {
                        card.results.rated = RatedFilter::All;
                        card.results.queues.clear();
                        card.results.reset_rows();
                        for input in [&card.results.from, &card.results.to].into_iter().flatten() {
                            input.update(cx, |input, cx| input.set_value("", window, cx));
                        }
                        cx.notify();
                    })),
            ),
        );
    div()
        .relative()
        .flex_none()
        .child(button)
        .when(open, |this| {
            // Under the button towards the left: the button sits at the
            // card's right edge. The card is a dialog, which is drawn deferred
            // itself: without a popup's priority the panel lands under it.
            this.child(
                div().absolute().top_0().right_0().child(
                    deferred(
                        anchored()
                            .anchor(Anchor::TopRight)
                            .snap_to_window()
                            .child(panel),
                    )
                    .with_priority(gpui_kit::base::POPUP_PRIORITY),
                ),
            )
        })
        .into_any_element()
}

/// The table's head, the Maps tab's list head.
fn header_row(compact: bool, cx: &App) -> impl IntoElement {
    let colors = tokens(cx).clone();
    let cell = |key: &str| div().truncate().child(t(key).to_uppercase());
    div()
        .flex()
        .items_center()
        .gap(colors.space(3))
        .when(compact, |row| row.flex_wrap().gap_y(px(4.)))
        .px(colors.space(4))
        .py(px(7.))
        .bg(colors.sidebar)
        .border_t_1()
        .border_b_1()
        .border_color(colors.border)
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.subtle)
        .child(cell("playerCard.maps.map").flex_1().min_w_0())
        .child(
            cell("playerCard.results.date")
                .w(px(DATE_WIDTH))
                .flex_none(),
        )
        .child(
            cell("playerCard.results.queue")
                .w(px(QUEUE_WIDTH))
                .flex_none(),
        )
        .child(
            parts::trailing_columns(compact, colors.space(3))
                .child(
                    cell("playerCard.results.result")
                        .w(px(RESULT_WIDTH))
                        .flex_none(),
                )
                .child(
                    cell("playerCard.results.rating")
                        .w(px(RATING_WIDTH))
                        .flex_none(),
                )
                .child(
                    cell("playerCard.results.replay")
                        .w(px(REPLAY_WIDTH))
                        .flex_none(),
                ),
        )
}

/// One game. `last` is the table's last row, whose rule the footnote under it
/// takes over.
fn game_row(
    vault: &VaultIndex,
    game: &PlayerGameResult,
    last: bool,
    compact: bool,
    cx: &mut Context<PlayerCard>,
) -> AnyElement {
    let colors = tokens(cx).clone();
    let map = if game.generated {
        t("playerCard.maps.generated")
    } else {
        game.map.clone()
    };
    let (outcome_key, tone) = match game.outcome.as_str() {
        "win" => (Some("replays.roster.victory"), Some(colors.ok)),
        "loss" => (Some("replays.roster.defeat"), Some(colors.error)),
        "draw" => (Some("replays.roster.draw"), None),
        _ => (None, None),
    };
    let outcome_text = outcome_key.map(t).unwrap_or_else(|| game.outcome.clone());
    let badge = div()
        .h(px(22.))
        .px(px(8.))
        .flex()
        .items_center()
        .rounded(colors.radius("sm"))
        .border_1()
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .child(outcome_text.to_uppercase());
    let badge = match tone {
        Some(tone) => badge
            .text_color(if game.outcome == "win" {
                colors.color("ok-text")
            } else {
                colors.color("error-text")
            })
            .bg(tone.opacity(0.12))
            .border_color(tone.opacity(0.25)),
        None => badge
            .text_color(colors.muted)
            .bg(colors.surface)
            .border_color(colors.border),
    };
    let rating = match game.rating_change_hundredths {
        Some(change) => parts::signed(f64::from(change), rating_change(change), cx),
        None => div()
            .text_color(colors.muted)
            .truncate()
            .child(t("playerCard.results.noRating")),
    };
    let game_id = game.game_id;
    // `.player-tab-table td`: 8 px above and below the 28 px picture, the
    // columns as wide as the head's (`header_row`), the map taking the rest.
    div()
        .id(("player-card-result", game_id as u64))
        .w_full()
        .py(px(8.))
        .flex()
        .items_center()
        .gap(colors.space(3))
        .when(compact, |row| row.flex_wrap().gap_y(px(4.)))
        .px(colors.space(4))
        .when(!last, |row| row.border_b_1().border_color(colors.border))
        .text_size(px(12.))
        .hover(|style| style.bg(colors.surface_hover.opacity(0.55)))
        .child(
            div()
                .id(("player-card-result-map", game_id as u64))
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(colors.space(2))
                .child(maps::map_art(
                    vault,
                    &game.map_folder,
                    game.generated,
                    true,
                    28.,
                    cx,
                ))
                .child(div().min_w_0().truncate().child(map.clone()))
                .tooltip(parts::tip(map)),
        )
        .child(
            div()
                .w(px(DATE_WIDTH))
                .flex_none()
                .truncate()
                .text_color(colors.muted)
                .child(if game.played_at.is_empty() {
                    "\u{2013}".to_string()
                } else {
                    format::date_time(&game.played_at)
                }),
        )
        .child(
            // `.player-results-queue`: the counter chip's shape.
            div().w(px(QUEUE_WIDTH)).flex_none().flex().child(
                div()
                    .min_w_0()
                    .px(px(6.))
                    .py(px(1.))
                    .rounded(colors.radius("sm") - px(2.))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.surface_raised)
                    .text_size(px(11.))
                    .text_color(colors.muted)
                    .truncate()
                    .child(format::leaderboard_label(&game.queue)),
            ),
        )
        .child(
            parts::trailing_columns(compact, colors.space(3))
                .child(div().w(px(RESULT_WIDTH)).flex_none().flex().child(badge))
                .child(div().w(px(RATING_WIDTH)).flex_none().child(rating))
                .child(
                    div().w(px(REPLAY_WIDTH)).flex_none().flex().child(
                        // `.player-results-replay`: square-cornered like the badge
                        // beside it, on the raised ground.
                        crate::controls::button(("player-card-result-replay", game_id as u64))
                            .xsmall()
                            .h(px(22.))
                            .pl(px(6.))
                            .pr(px(8.))
                            .rounded(colors.radius("sm"))
                            .bg(colors.surface_raised)
                            .border_1()
                            .border_color(colors.border)
                            .text_size(px(12.))
                            .icon(
                                Icon::new(IconName::Play)
                                    .size(px(11.))
                                    .text_color(colors.muted),
                            )
                            .label(format!("#{game_id}"))
                            .on_click(cx.listener(|card, _, window, cx| {
                                // The web client opens the Replays tab on this game;
                                // the native tab cannot take a search yet.
                                card.browse_replays(window, cx);
                            })),
                    ),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    #[test]
    fn result_rating_changes_read_signed_in_points() {
        let _guard = crate::i18n::lock_language();
        crate::i18n::set_language("en");
        assert_eq!(rating_change(1250), "+12.5");
        assert_eq!(rating_change(-1114), "-11.14");
        assert_eq!(rating_change(1500), "+15");
        assert_eq!(rating_change(0), "0");
    }

    #[test]
    fn result_tiles_average_over_rated_games_only() {
        let game = |change: Option<i32>, outcome: &str| PlayerGameResult {
            game_id: 1,
            played_at: String::new(),
            queue: "global".into(),
            map: String::new(),
            map_folder: String::new(),
            generated: false,
            outcome: outcome.into(),
            rating_change_hundredths: change,
        };
        let games = [
            game(Some(1500), "win"),
            game(Some(-500), "loss"),
            game(None, "win"),
        ];
        assert_eq!(rating_summary(games.iter()), Some((10.0, 5.0)));
        assert_eq!(
            tally(games.iter()),
            Record3 {
                wins: 2,
                losses: 1,
                draws: 0
            }
        );
        assert_eq!(rating_summary(games[2..].iter()), None);
    }
}
