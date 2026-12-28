//! Statistics summaries share a single surface. Each group wraps as a unit.
use faf_domain::state::{PlayerCardProfile, PlayerMapStats};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::super::{
    maps::record_split,
    parts::{self, Record3, StatTile},
};
use super::{percent, ranked, streak_detail};
use crate::i18n::{t, t_args, t_count};
use crate::theme::tokens;
use crate::views::leaderboard::format;

fn strip(cx: &App) -> Div {
    parts::panel(cx)
        .flex()
        .flex_wrap()
        .gap(px(1.))
        .bg(tokens(cx).border)
        .overflow_hidden()
}

fn group(width: f32, cx: &App) -> Div {
    let colors = tokens(cx);
    div()
        .flex()
        .flex_col()
        .flex_grow(1.)
        .flex_basis(px(width))
        .min_w_0()
        .bg(colors.surface)
        .p(colors.space(4))
        .gap(colors.space(2))
}

fn metric(tile: StatTile, cx: &App) -> Div {
    let colors = tokens(cx);
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(3.))
        .text_size(px(12.))
        .text_color(colors.muted)
        .child(tile.label)
        .child(
            div()
                .text_size(px(22.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if tile.empty {
                    colors.muted
                } else {
                    colors.text
                })
                .child(tile.value),
        )
        .when_some(tile.detail, |cell, detail| cell.child(detail))
}

pub(super) fn activity(tiles: [StatTile; 5], cx: &App) -> Div {
    strip(cx).children(
        tiles
            .into_iter()
            .map(|tile| group(180., cx).child(metric(tile, cx))),
    )
}

fn pair(left: StatTile, right: StatTile, cx: &App) -> Div {
    group(320., cx).child(
        div()
            .flex()
            .gap(tokens(cx).space(3))
            .child(metric(left, cx).flex_1())
            .child(metric(right, cx).flex_1()),
    )
}

pub(super) fn performance(profile: &PlayerCardProfile, stats: &PlayerMapStats, cx: &App) -> Div {
    let report = &stats.report;
    let summary = ranked::ranked_record(
        stats,
        ranked::leaderboard_total_games(Some(&profile.ratings)),
    );
    let record = Record3 {
        wins: summary.wins,
        losses: summary.losses,
        draws: summary.draws,
    };
    let recent = (report.recent_decided > 0)
        .then(|| f64::from(report.recent_wins) / f64::from(report.recent_decided) * 100.);
    let rates = pair(
        StatTile::new(
            t("playerCard.stats.rankedWinRate"),
            percent(summary.win_rate),
        )
        .empty(summary.win_rate.is_none()),
        StatTile::new(t("playerCard.stats.recentWinRate"), percent(recent)).empty(recent.is_none()),
        cx,
    )
    .child(parts::record_bar(record, 6., cx))
    .child(super::muted_line(record_split(record), cx));

    let games = pair(
        StatTile::new(
            t("playerCard.stats.loadedGames"),
            format::number(stats.total_games.into()),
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
        cx,
    )
    .child(
        super::muted_line(
            t_args(
                "playerCard.maps.gamesSplit",
                &[
                    ("ranked", &format::number(summary.ranked_games.into())),
                    ("unranked", &format::number(summary.unranked_games.into())),
                ],
            ),
            cx,
        )
        .mt_auto(),
    );

    let streak = |label: &str,
                  key: &str,
                  none: &str,
                  run: &faf_domain::state::player_report::PlayerStreak| {
        if run.size == 0 {
            StatTile::new(t(label), t(none)).empty(true)
        } else {
            StatTile::new(t(label), t_count(key, run.size.into()))
                .detail(streak_detail(&run.first, &run.last))
        }
    };
    let streaks = pair(
        streak(
            "playerCard.stats.maxWinStreak",
            "playerCard.stats.winStreak",
            "playerCard.stats.noWins",
            &report.max_win_streak,
        ),
        streak(
            "playerCard.stats.maxLossStreak",
            "playerCard.stats.lossStreak",
            "playerCard.stats.noLosses",
            &report.max_loss_streak,
        ),
        cx,
    );

    let missing = summary.draws - stats.undecided;
    strip(cx)
        .child(rates)
        .child(games)
        .child(streaks)
        .when(missing > 0, |row| {
            row.child(
                super::muted_line(
                    t_count("playerCard.maps.leaderboardGapNote", missing.into()),
                    cx,
                )
                .w_full()
                .px(tokens(cx).space(4))
                .py(tokens(cx).space(2))
                .bg(parts::tint(cx)),
            )
        })
}
