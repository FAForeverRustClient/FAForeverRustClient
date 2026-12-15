//! The player card's Ratings tab, a port of `PlayerRatingHistory` in
//! `ui/src/features/player-card/PlayerCardModal.tsx`: the queue, the period
//! (or, by game, how many of the latest games) and the axis, four figures
//! about the player in that queue, the chart with its peak line, and what was
//! loaded with the way to the rest.

use crate::checkbox::CheckboxText;
use crate::menu::AccessibleMenu;
use faf_domain::state::{
    PlayerCardCommand, PlayerCardProfile, PlayerCardStatus, PlayerRatingSummary,
    RatingHistoryPeriod, RatingHistoryQuery,
};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::Disableable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::chart::{self, ChartInput, ChartState, HistoryAxis};
use super::parts;
use super::PlayerCard;
use crate::i18n::{t, t_args};
use crate::theme::tokens;
use crate::views::leaderboard::format;

const PERIODS: [(RatingHistoryPeriod, &str); 5] = [
    (RatingHistoryPeriod::Day, "playerCard.period.day"),
    (RatingHistoryPeriod::Week, "playerCard.period.week"),
    (RatingHistoryPeriod::Month, "playerCard.period.month"),
    (RatingHistoryPeriod::Year, "playerCard.period.year"),
    (RatingHistoryPeriod::All, "playerCard.period.all"),
];

/// How many of the latest games the chart shows by game (#645); 0 is all.
const GAME_COUNTS: [i32; 4] = [100, 500, 1_000, 0];

/// The page size the web client asks for: every page of the period is loaded
/// by the one command anyway.
const PAGE_SIZE: i32 = 10_000;

#[derive(Default)]
pub(super) struct State {
    /// The last month first, the rest on request (issue 631).
    period: RatingHistoryPeriod,
    /// The peak line is on unless switched off.
    hide_maximum: bool,
    axis: HistoryAxis,
    /// Index into [`GAME_COUNTS`]: the latest 100 first.
    game_count: usize,
    /// The query last sent, so a render sends only a changed one.
    last_query: Option<RatingHistoryQuery>,
    pub(super) chart: ChartState,
}

impl State {
    fn game_count(&self) -> i32 {
        GAME_COUNTS[self.game_count.min(GAME_COUNTS.len() - 1)]
    }

    /// What the history load asks for: by game, the whole period cut to the
    /// latest games (#709); by date, the chosen period.
    fn query(&self, player_id: i32, rating: &PlayerRatingSummary) -> RatingHistoryQuery {
        let by_games = self.axis == HistoryAxis::Games;
        RatingHistoryQuery {
            player_id,
            leaderboard_id: rating.leaderboard_id,
            leaderboard: rating.technical_name.clone(),
            period: if by_games {
                RatingHistoryPeriod::All
            } else {
                self.period
            },
            page: 1,
            page_size: PAGE_SIZE,
            latest_games: (by_games && self.game_count() > 0).then(|| self.game_count()),
        }
    }
}

fn chart_state(card: &mut PlayerCard) -> &mut ChartState {
    &mut card.ratings.chart
}

/// The peak the second figure shows, and whether it is the all-time one. The
/// server's maximum is all-time; falling back to the highest loaded point
/// and still calling it all-time is how the old tile claimed a number it had
/// no way to know.
fn peak(maximum: Option<f64>, loaded: impl Iterator<Item = f64>) -> (Option<f64>, bool) {
    match maximum.filter(|value| value.is_finite()) {
        Some(value) => (Some(value), true),
        None => (
            loaded
                .filter(|value| value.is_finite())
                .fold(None, |best: Option<f64>, value| {
                    Some(best.map_or(value, |best| best.max(value)))
                }),
            false,
        ),
    }
}

/// By game, the number of the first game shown: the latest `shown` of the
/// queue's `games_played`, numbered from the player's first game.
fn first_game(latest: Option<i32>, games_played: i32, shown: usize) -> i32 {
    match latest {
        Some(_) => (games_played - shown as i32 + 1).max(1),
        None => 1,
    }
}

pub(super) fn render(
    card: &mut PlayerCard,
    profile: &PlayerCardProfile,
    _window: &mut Window,
    cx: &mut Context<PlayerCard>,
) -> AnyElement {
    let colors = tokens(cx).clone();
    let Some(rating) = profile
        .ratings
        .iter()
        .find(|rating| Some(rating.leaderboard_id) == card.rating_id)
        .or_else(|| profile.ratings.first())
        .cloned()
    else {
        return parts::empty(t("playerCard.noRatingHistory"), cx).into_any_element();
    };

    // The web view's effect: load on first show and whenever the queue,
    // period, axis or game count changes.
    let query = card.ratings.query(profile.player_id, &rating);
    if card.ratings.last_query.as_ref() != Some(&query) {
        card.ratings.last_query = Some(query.clone());
        card.send(PlayerCardCommand::LoadHistory { query }, cx);
    }

    let state = &card.ratings;
    let history = &card.card.history;
    let by_games = state.axis == HistoryAxis::Games;
    let latest = (by_games && state.game_count() > 0).then(|| state.game_count());
    let shown = match latest {
        Some(count) => &history[history.len().saturating_sub(count as usize)..],
        None => &history[..],
    };
    let first = first_game(latest, rating.games_played, shown.len());
    let (peak, all_time) = peak(
        card.card.history_maximum.as_ref().map(|point| point.rating),
        history.iter().map(|point| point.rating),
    );
    let busy = card.card.history_status == PlayerCardStatus::Loading;
    let failed = card.card.history_status == PlayerCardStatus::Failed;
    let loaded_all = by_games || state.period == RatingHistoryPeriod::All;
    let show_maximum = !state.hide_maximum;
    let entity = cx.entity().downgrade();

    // ---- Queue, period or game count, axis.
    let field = |label: String, control: AnyElement| {
        div()
            .flex()
            .flex_col()
            .gap(colors.space(1))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(colors.muted)
                    .child(label),
            )
            .child(control)
    };
    let queue_menu = {
        let ratings: Vec<(i32, String)> = profile
            .ratings
            .iter()
            .map(|r| {
                (
                    r.leaderboard_id,
                    format::leaderboard_label(&r.technical_name),
                )
            })
            .collect();
        let current = rating.leaderboard_id;
        let entity = entity.clone();
        crate::controls::button("rating-queue")
            .h(px(34.))
            .min_w(px(150.))
            .bg(colors.bg)
            .border_1()
            .border_color(colors.border_strong)
            .rounded(colors.radius("md"))
            .label(format::leaderboard_label(&rating.technical_name))
            .dropdown_caret(true)
            .font_weight(FontWeight::NORMAL)
            .accessible_menu(move |menu, _, _| {
                ratings.iter().fold(menu, |menu, (id, label)| {
                    let (id, entity) = (*id, entity.clone());
                    menu.item(
                        PopupMenuItem::new(label.clone())
                            .checked(id == current)
                            .on_click(move |_, _, cx| {
                                let _ = entity.update(cx, |card, cx| {
                                    card.rating_id = Some(id);
                                    cx.notify();
                                });
                            }),
                    )
                })
            })
            .into_any_element()
    };
    let scope_menu = if by_games {
        let current = state.game_count;
        let entity = entity.clone();
        let label = |count: i32| {
            if count > 0 {
                t_args(
                    "playerCard.history.gameCount.last",
                    &[("count", &format::number(count.into()))],
                )
            } else {
                t("playerCard.history.gameCount.all")
            }
        };
        field(
            t("playerCard.history.gameCount"),
            crate::controls::button("rating-game-count")
                .h(px(34.))
                .min_w(px(150.))
                .bg(colors.bg)
                .border_1()
                .border_color(colors.border_strong)
                .rounded(colors.radius("md"))
                .label(label(state.game_count()))
                .dropdown_caret(true)
                .font_weight(FontWeight::NORMAL)
                .accessible_menu(move |menu, _, _| {
                    GAME_COUNTS
                        .iter()
                        .enumerate()
                        .fold(menu, |menu, (index, count)| {
                            let entity = entity.clone();
                            menu.item(
                                PopupMenuItem::new(label(*count))
                                    .checked(index == current)
                                    .on_click(move |_, _, cx| {
                                        let _ = entity.update(cx, |card, cx| {
                                            card.ratings.game_count = index;
                                            cx.notify();
                                        });
                                    }),
                            )
                        })
                })
                .into_any_element(),
        )
    } else {
        let current = state.period;
        let entity = entity.clone();
        let current_key = PERIODS
            .iter()
            .find(|(period, _)| *period == current)
            .map_or("playerCard.period.month", |(_, key)| key);
        field(
            t("playerCard.history.period"),
            crate::controls::button("rating-period")
                .h(px(34.))
                .min_w(px(150.))
                .bg(colors.bg)
                .border_1()
                .border_color(colors.border_strong)
                .rounded(colors.radius("md"))
                .label(t(current_key))
                .dropdown_caret(true)
                .font_weight(FontWeight::NORMAL)
                .accessible_menu(move |menu, _, _| {
                    PERIODS.iter().fold(menu, |menu, &(period, key)| {
                        let entity = entity.clone();
                        menu.item(
                            PopupMenuItem::new(t(key))
                                .checked(period == current)
                                .on_click(move |_, _, cx| {
                                    let _ = entity.update(cx, |card, cx| {
                                        card.ratings.period = period;
                                        cx.notify();
                                    });
                                }),
                        )
                    })
                })
                .into_any_element(),
        )
    };
    let axis_menu = {
        let current = state.axis;
        let entity = entity.clone();
        let key = |axis: HistoryAxis| match axis {
            HistoryAxis::Date => "playerCard.history.axis.date",
            HistoryAxis::Games => "playerCard.history.axis.games",
        };
        crate::controls::button("rating-axis")
            .h(px(34.))
            .min_w(px(150.))
            .bg(colors.bg)
            .border_1()
            .border_color(colors.border_strong)
            .rounded(colors.radius("md"))
            .label(t(key(current)))
            .dropdown_caret(true)
            .font_weight(FontWeight::NORMAL)
            .accessible_menu(move |menu, _, _| {
                [HistoryAxis::Date, HistoryAxis::Games]
                    .into_iter()
                    .fold(menu, |menu, axis| {
                        let entity = entity.clone();
                        menu.item(
                            PopupMenuItem::new(t(key(axis)))
                                .checked(axis == current)
                                .on_click(move |_, _, cx| {
                                    let _ = entity.update(cx, |card, cx| {
                                        card.ratings.axis = axis;
                                        cx.notify();
                                    });
                                }),
                        )
                    })
            })
            .into_any_element()
    };
    // "Plot against" at the right edge (#645): it changes what the chart and
    // the dropdown beside it mean, so it is set apart from them.
    let toolbar = div()
        .flex()
        .flex_wrap()
        .items_end()
        .gap(colors.space(3))
        .child(field(t("playerCard.history.queue"), queue_menu))
        .child(scope_menu)
        .child(div().flex_1())
        .child(field(t("playerCard.history.axis"), axis_menu));

    // ---- Four facts about the player in this queue.
    let not_available = t("common.notAvailable");
    let peak_note = peak.map(|peak| {
        let above = peak - f64::from(rating.rating);
        if above >= 0. {
            t_args(
                "playerCard.history.aboveCurrent",
                &[("amount", &format!("{above:.0}"))],
            )
        } else {
            t("playerCard.history.isRecord")
        }
    });
    let facts = [
        (
            t("playerCard.history.current"),
            rating.rating.to_string(),
            Some(format::leaderboard_label(&rating.technical_name)),
        ),
        (
            t(if all_time {
                "playerCard.history.peakAllTime"
            } else {
                "playerCard.history.peakLoaded"
            }),
            peak.map_or(not_available.clone(), |peak| format!("{peak:.0}")),
            peak_note,
        ),
        (
            t("playerCard.history.games"),
            format::number(rating.games_played.into()),
            Some(t("playerCard.history.inThisQueue")),
        ),
        (
            t("playerCard.history.deviation"),
            format!("\u{b1}{:.0}", rating.deviation),
            Some(t_args(
                "playerCard.history.skillEstimate",
                &[("mean", &format!("{:.0}", rating.mean))],
            )),
        ),
    ];
    // `.player-history-summary`: one panel split into four cells by hairlines
    // (the border colour showing through a 1 px gap), each a quiet label, the
    // number and its one line of context.
    let inner_radius = colors.radius("lg") - px(1.);
    let last_fact = facts.len() - 1;
    let tiles = parts::panel(cx)
        .flex()
        .gap(px(1.))
        .bg(colors.border)
        .overflow_hidden()
        .children(
            facts
                .into_iter()
                .enumerate()
                .map(|(index, (label, value, note))| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .min_h(px(70.))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(px(2.))
                        .p(colors.space(3))
                        .bg(colors.surface)
                        .when(index == 0, |cell| {
                            cell.rounded_tl(inner_radius).rounded_bl(inner_radius)
                        })
                        .when(index == last_fact, |cell| {
                            cell.rounded_tr(inner_radius).rounded_br(inner_radius)
                        })
                        .child(
                            div()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(colors.muted)
                                .child(label),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(22.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .line_height(relative(1.15))
                                .child(value),
                        )
                        .children(note.map(|note| {
                            div()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(colors.subtle)
                                .child(note)
                        }))
                }),
        );

    // ---- Retry, only when the load failed: a rating history is a
    // near-static record.
    let failure = failed.then(|| {
        let entity = entity.clone();
        parts::failure(
            "rating-history-failure",
            &card.card.history_error,
            "errors.cause.unknown",
            move |_, cx| {
                let _ = entity.update(cx, |card, cx| {
                    if let Some(query) = card.ratings.last_query.clone() {
                        card.send(PlayerCardCommand::LoadHistory { query }, cx);
                    }
                });
            },
            cx,
        )
    });

    // ---- The chart.
    let chart_head = div()
        .flex()
        .items_center()
        .gap(colors.space(3))
        .min_h(px(24.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(t("playerCard.history.dragHint")),
        )
        .child(
            Checkbox::new("rating-peak-line")
                .text_label(cx, t("playerCard.history.peakLine"))
                .checked(show_maximum)
                .on_click(cx.listener(|card, checked: &bool, _, cx| {
                    card.ratings.hide_maximum = !*checked;
                    cx.notify();
                })),
        );
    // The placeholder is the chart's own frame at the chart's height, so the
    // card does not open short and grow when the points arrive.
    let chart = if busy && history.is_empty() {
        parts::panel(cx)
            .bg(colors.bg)
            .flex()
            .items_center()
            .justify_center()
            .h(px(chart::HEIGHT + 20.))
            .text_color(colors.muted)
            .child(t("playerCard.history.loading"))
            .into_any_element()
    } else {
        let axis = state.axis;
        chart::render(
            &mut card.ratings.chart,
            ChartInput {
                points: shown,
                maximum: card.card.history_maximum.as_ref(),
                show_maximum,
                axis,
                first_game: first,
            },
            chart_state,
            cx,
        )
    };

    // ---- What was loaded, and the way to the rest: the same as choosing
    // "All time" above, one click away under the chart it extends.
    let loaded = t_args(
        "playerCard.history.entriesLoaded",
        &[("count", &format::number(card.card.history.len() as i64))],
    );
    let paging = div()
        .flex()
        .items_center()
        .gap(colors.space(2))
        .child(
            div()
                .flex_1()
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(if busy {
                    format!("{} {loaded}", t("playerCard.history.loadingShort"))
                } else {
                    loaded
                }),
        )
        .when(!loaded_all, |this| {
            this.child(
                crate::controls::button("rating-load-all")
                    .primary()
                    .disabled(busy)
                    .label(t("playerCard.history.loadAll"))
                    .on_click(cx.listener(|card, _, _, cx| {
                        card.ratings.period = RatingHistoryPeriod::All;
                        cx.notify();
                    })),
            )
        });

    // `.player-history-view`: 16 px between its parts.
    div()
        .flex()
        .flex_col()
        .gap(colors.space(4))
        .child(toolbar)
        .child(tiles)
        .children(failure)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(colors.space(2))
                .child(chart_head)
                .child(chart),
        )
        .child(paging)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    fn rating() -> PlayerRatingSummary {
        PlayerRatingSummary {
            leaderboard_id: 2,
            technical_name: "ladder_1v1".into(),
            rating: 1_500,
            mean: 1_600.,
            deviation: 50.,
            games_played: 3_450,
            won_games: 0,
            update_time: String::new(),
        }
    }

    #[test]
    fn by_game_loads_the_whole_period_cut_to_the_latest_games() {
        let mut state = State::default();
        let by_date = state.query(7, &rating());
        assert_eq!(by_date.period, RatingHistoryPeriod::Month);
        assert_eq!(by_date.latest_games, None);
        state.axis = HistoryAxis::Games;
        let by_game = state.query(7, &rating());
        assert_eq!(by_game.period, RatingHistoryPeriod::All);
        assert_eq!(by_game.latest_games, Some(100));
        state.game_count = 3;
        assert_eq!(state.query(7, &rating()).latest_games, None);
    }

    #[test]
    fn calls_only_the_server_peak_all_time() {
        assert_eq!(
            peak(Some(1_800.), [1_700.].into_iter()),
            (Some(1_800.), true)
        );
        assert_eq!(
            peak(None, [1_650., 1_720., 1_690.].into_iter()),
            (Some(1_720.), false)
        );
        assert_eq!(peak(None, std::iter::empty()), (None, false));
    }

    #[test]
    fn numbers_the_latest_games_from_the_first_one() {
        assert_eq!(first_game(Some(100), 3_450, 100), 3_351);
        assert_eq!(first_game(Some(100), 40, 40), 1);
        assert_eq!(first_game(None, 3_450, 100), 1);
    }
}
