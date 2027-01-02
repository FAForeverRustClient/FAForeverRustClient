//! Players tab: who played, and how much each of them did.

use faf_domain::state::replays::{ReplayAnalysis, ReplayDetails};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_count};
use crate::theme::tokens;
use crate::views::leaderboard::format;

use super::icons::faction_icon;
use super::layout::{column, empty_state, group_head, tab_pane, table_card, table_head, table_row};
use super::model::{
    activity_rows, analysed_players, format_game_time, is_observer_team, player_color_hsla,
    team_title,
};
use super::ReplayInsightsDialog;

/// A player's line, from the full analysis or, before that is read, from the
/// replay's command counts alone.
struct PlayerLine {
    name: String,
    color: Option<Hsla>,
    faction: Option<i32>,
    country: String,
    rating: Option<i32>,
    commands: usize,
    per_minute: Option<f64>,
    last_tick: Option<u32>,
}

/// Players under one heading, such as their team.
struct PlayerGroup {
    title: Option<String>,
    players: Vec<PlayerLine>,
}

/// The columns' shares of a row: player, rating, commands, commands per
/// minute, last action.
const SHARES: [f32; 5] = [0.30, 0.13, 0.27, 0.15, 0.15];
/// The same in a narrow pane: no bar beside the commands, and the last action
/// under the player's name.
const NARROW_SHARES: [f32; 4] = [0.46, 0.17, 0.18, 0.19];
const NARROW_BELOW: f32 = 640.;

impl ReplayInsightsDialog {
    pub(super) fn render_players_pane(
        &self,
        analysis: &ReplayAnalysis,
        width: f32,
        cx: &App,
    ) -> AnyElement {
        let players = analysed_players(analysis);
        let has_teams = players.iter().any(|player| player.team > 1);
        let mut groups: Vec<PlayerGroup> = Vec::new();
        let mut last_team = None;
        // They come sorted by team.
        for player in players {
            if groups.is_empty() || (has_teams && last_team != Some(player.team)) {
                groups.push(PlayerGroup {
                    title: has_teams.then(|| team_title(player.team)),
                    players: Vec::new(),
                });
            }
            last_team = Some(player.team);
            if let Some(group) = groups.last_mut() {
                group.players.push(PlayerLine {
                    color: Some(player_color_hsla(player.color_index)),
                    name: player.name,
                    faction: Some(player.faction),
                    country: player.country,
                    rating: player.rating,
                    commands: player.commands,
                    per_minute: player.per_minute,
                    last_tick: Some(player.last_tick),
                });
            }
        }
        self.render_player_groups(groups, width, cx)
    }

    pub(super) fn render_activity_fallback_pane(
        &self,
        details: &ReplayDetails,
        width: f32,
        cx: &App,
    ) -> AnyElement {
        let players: Vec<PlayerLine> =
            activity_rows(&details.command_stats, &self.teams, details.sim_seconds)
                .into_iter()
                .map(|row| PlayerLine {
                    name: row.player,
                    color: None,
                    faction: row
                        .faction
                        .filter(|_| row.team.is_some_and(|team| !is_observer_team(team))),
                    country: String::new(),
                    rating: row.rating,
                    commands: row.commands as usize,
                    per_minute: row.per_minute,
                    last_tick: None,
                })
                .collect();
        let groups = if players.is_empty() {
            Vec::new()
        } else {
            vec![PlayerGroup {
                title: None,
                players,
            }]
        };
        self.render_player_groups(groups, width, cx)
    }

    fn render_player_groups(&self, groups: Vec<PlayerGroup>, width: f32, cx: &App) -> AnyElement {
        let colors = tokens(cx);
        let narrow = width < NARROW_BELOW;
        let shares: &[f32] = if narrow { &NARROW_SHARES } else { &SHARES };
        if groups.is_empty() {
            return tab_pane(
                None,
                empty_state("users", t("replays.insights.noActivity"), cx),
                cx,
            );
        }
        let lines = || groups.iter().flat_map(|group| &group.players);
        let busiest = lines().map(|player| player.commands).max().unwrap_or(0);

        let names = [
            "replays.insights.player",
            "replays.insights.rating",
            "replays.insights.commands",
            "replays.insights.perMinute",
            "replays.insights.lastAction",
        ];
        let header = table_head(colors).children(
            shares
                .iter()
                .copied()
                .zip(names)
                .map(|(share, name)| column(share).truncate().child(crate::i18n::label(name))),
        );

        let missing = || t("common.notAvailable");
        let mut rows: Vec<AnyElement> = Vec::new();
        for group in &groups {
            if let Some(title) = &group.title {
                rows.push(
                    group_head(title.clone(), colors)
                        .child(div().text_color(colors.muted).child(t_count(
                            "replays.detail.playerCount",
                            group.players.len() as i64,
                        )))
                        .into_any_element(),
                );
            }
            for player in &group.players {
                let ix = rows.len();
                let share = if busiest > 0 {
                    (player.commands as f32 / busiest as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let flag = (!player.country.is_empty())
                    .then(|| crate::flags::flag(&player.country))
                    .flatten()
                    .map(|image| {
                        crate::flags::labelled(
                            ("replay-player-flag", ix),
                            &player.country,
                            image,
                            true,
                        )
                        .w(px(20.))
                        .h(px(14.))
                    });
                rows.push(
                    table_row(("replay-player-row", ix), colors)
                        .child(
                            column(shares[0])
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .children(flag)
                                .children(player.faction.and_then(|id| {
                                    faction_icon(id, px(16.), cx).map(Styled::flex_none)
                                }))
                                .child(
                                    div()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .truncate()
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(player.name.clone()),
                                        )
                                        .children(player.last_tick.filter(|_| narrow).map(
                                            |tick| {
                                                div()
                                                    .truncate()
                                                    .text_size(px(11.))
                                                    .text_color(colors.muted)
                                                    .child(format!(
                                                        "{}: {}",
                                                        t("replays.insights.lastAction"),
                                                        format_game_time(tick)
                                                    ))
                                            },
                                        )),
                                ),
                        )
                        .child(
                            column(shares[1])
                                .child(player.rating.map_or_else(missing, |r| r.to_string())),
                        )
                        .child(
                            column(shares[2])
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .w(px(52.))
                                        .flex_none()
                                        .child(format::number(player.commands as i64)),
                                )
                                .when(!narrow, |cell| {
                                    cell.child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .h(px(6.))
                                            .rounded(px(3.))
                                            .bg(colors.surface_raised)
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .h_full()
                                                    .w(relative(share))
                                                    .min_w(px(2.))
                                                    .rounded(px(3.))
                                                    .bg(player.color.unwrap_or(colors.accent)),
                                            ),
                                    )
                                }),
                        )
                        .child(
                            column(shares[3])
                                .child(player.per_minute.map_or_else(missing, format::decimal)),
                        )
                        .when(!narrow, |row| {
                            row.child(
                                column(SHARES[4])
                                    .text_color(colors.muted)
                                    .child(player.last_tick.map_or_else(missing, format_game_time)),
                            )
                        })
                        .into_any_element(),
                );
            }
        }

        tab_pane(
            None,
            table_card(false, cx).child(header).child(
                div()
                    .id("replay-players-scroll")
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .flex()
                    .flex_col()
                    .children(rows),
            ),
            cx,
        )
    }
}
