//! Game options tab: the lobby's settings in columns, and beside them what it
//! recorded about its players and start positions as tables.

use std::collections::HashMap;

use faf_domain::state::replays::{ReplayAnalysis, ReplayDetails};
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::Sizable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::t;
use crate::theme::tokens;
use crate::views::leaderboard::format;

use super::layout::{
    beside_scrollbar, column, empty_state, group_head, tab_pane, table_card, table_head, table_row,
};
use super::model::{
    game_option_label, game_option_value, is_table_option, lobby_players, position_groups,
    team_title,
};
use super::ReplayInsightsDialog;

/// From this width the tables stand beside the settings, not under them.
const BESIDE_FROM: f32 = 900.;
const TABLES_WIDTH: f32 = 400.;

impl ReplayInsightsDialog {
    /// Each player's team by name, in the game's numbers. The analysis knows
    /// the armies; until it is read, the replay list's line-up has to do.
    fn player_teams(&self, analysis: Option<&ReplayAnalysis>) -> HashMap<String, i32> {
        match analysis {
            Some(analysis) => analysis
                .armies
                .iter()
                .map(|army| (army.name.clone(), army.team))
                .collect(),
            None => self
                .teams
                .iter()
                .flat_map(|team| {
                    team.players
                        .iter()
                        .map(|player| (player.name.clone(), team.team))
                })
                .collect(),
        }
    }

    pub(super) fn render_options_pane(
        &self,
        details: &ReplayDetails,
        analysis: Option<&ReplayAnalysis>,
        width: f32,
        cx: &App,
    ) -> AnyElement {
        let colors = tokens(cx);
        let query = self.option_filter.trim().to_lowercase();
        let found = |text: &str| query.is_empty() || text.to_lowercase().contains(&query);

        let settings: Vec<(String, String)> = details
            .game_options
            .iter()
            .filter(|option| !is_table_option(&option.key))
            .map(|option| {
                (
                    game_option_label(&option.key),
                    game_option_value(&option.key, &option.value),
                    option,
                )
            })
            .filter(|(label, value, option)| {
                found(label) || found(value) || found(&option.key) || found(&option.value)
            })
            .map(|(label, value, _)| (label, value))
            .collect();
        let players: Vec<_> = lobby_players(&details.game_options)
            .into_iter()
            .filter(|player| found(&player.name) || found(&player.clan) || found(&player.division))
            .collect();
        let positions = if found(&t("replays.insights.positionGroups")) {
            position_groups(&details.game_options)
        } else {
            Vec::new()
        };

        let tools = div().w(px(240.)).child(
            Input::new(&self.option_filter_input)
                .small()
                .min_h(px(32.))
                .bg(colors.surface)
                .text_size(crate::text_scale::body())
                .aria_label(crate::i18n::label("replays.detail.filterOptions")),
        );
        if settings.is_empty() && players.is_empty() && positions.is_empty() {
            return tab_pane(
                Some(tools.into_any_element()),
                empty_state("search", t("replays.detail.noOptionsMatch"), cx),
                cx,
            );
        }

        let mut tables: Vec<AnyElement> = Vec::new();
        if !players.is_empty() {
            let clans = players.iter().any(|player| !player.clan.is_empty());
            let divisions = players.iter().any(|player| !player.division.is_empty());
            let teams = self.player_teams(analysis);
            let team_of = |name: &str| teams.get(name).copied().unwrap_or(i32::MAX);
            let has_teams = players
                .iter()
                .any(|player| (2..i32::MAX).contains(&team_of(&player.name)));
            // Stable, so each team keeps the highest rating first.
            let mut players = players;
            players.sort_by_key(|player| team_of(&player.name));
            let mut rows: Vec<AnyElement> = Vec::new();
            for (ix, player) in players.iter().enumerate() {
                let team = team_of(&player.name);
                if has_teams && (ix == 0 || team_of(&players[ix - 1].name) != team) {
                    rows.push(
                        group_head(
                            if team == i32::MAX {
                                t("replays.insights.noTeam")
                            } else {
                                team_title(team)
                            },
                            colors,
                        )
                        .into_any_element(),
                    );
                }
                let rating = player.rating.map(format::number).unwrap_or_default();
                rows.push(
                    table_row(("replay-opt-player", ix), colors)
                        .child(
                            column(0.4)
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(player.name.clone()),
                        )
                        .child(column(0.2).child(rating))
                        .when(clans, |row| {
                            row.child(
                                column(0.15)
                                    .truncate()
                                    .text_color(colors.muted)
                                    .child(player.clan.clone()),
                            )
                        })
                        .when(divisions, |row| {
                            row.child(
                                column(0.25)
                                    .truncate()
                                    .text_color(colors.muted)
                                    .child(player.division.clone()),
                            )
                        })
                        .into_any_element(),
                );
            }
            tables.push(
                table_card(false, cx)
                    .flex_none()
                    .child(
                        table_head(colors)
                            .child(
                                column(0.4)
                                    .truncate()
                                    .child(crate::i18n::label("replays.insights.player")),
                            )
                            .child(
                                column(0.2)
                                    .truncate()
                                    .child(crate::i18n::label("replays.insights.rating")),
                            )
                            .when(clans, |head| {
                                head.child(
                                    column(0.15)
                                        .truncate()
                                        .child(crate::i18n::label("replays.insights.clan")),
                                )
                            })
                            .when(divisions, |head| {
                                head.child(
                                    column(0.25)
                                        .truncate()
                                        .child(crate::i18n::label("replays.insights.division")),
                                )
                            }),
                    )
                    .children(rows)
                    .into_any_element(),
            );
        }
        if !positions.is_empty() {
            tables.push(
                table_card(false, cx)
                    .flex_none()
                    .child(
                        table_head(colors)
                            .child(crate::i18n::label("replays.insights.positionGroups")),
                    )
                    .children(positions.iter().enumerate().map(|(ix, (team, spots))| {
                        table_row(("replay-opt-positions", ix), colors)
                            .child(
                                div()
                                    .w(px(72.))
                                    .flex_none()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(team_title(*team)),
                            )
                            .child(div().flex().flex_1().flex_wrap().gap(px(4.)).children(
                                spots.iter().map(|spot| {
                                    div()
                                        .min_w(px(26.))
                                        .px(px(6.))
                                        .py(px(1.))
                                        .text_center()
                                        .rounded(colors.radius("sm"))
                                        .bg(colors.surface_raised)
                                        .text_size(px(12.))
                                        .child(spot.to_string())
                                }),
                            ))
                    }))
                    .into_any_element(),
            );
        }

        let beside = width >= BESIDE_FROM && !tables.is_empty() && !settings.is_empty();
        let settings_width = if beside { width - TABLES_WIDTH } else { width };
        // Read downwards, in two columns where there is room for them.
        let columns = if settings_width >= 700. { 2 } else { 1 };
        let per_column = settings.len().div_ceil(columns).max(1);
        let settings_card = (!settings.is_empty()).then(|| {
            table_card(false, cx)
                .flex_row()
                .items_start()
                .map(|card| {
                    if beside {
                        card.flex_1().min_w_0()
                    } else {
                        card.w_full().flex_none()
                    }
                })
                .children(settings.chunks(per_column).enumerate().map(|(col, rows)| {
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .when(col > 0, |list| {
                            list.border_l_1().border_color(colors.border)
                        })
                        .children(rows.iter().enumerate().map(|(row, (label, value))| {
                            table_row(("replay-opt-row", col * per_column + row), colors)
                                .items_start()
                                .child(column(0.55).text_color(colors.muted).child(label.clone()))
                                .child(
                                    column(0.45)
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(value.clone()),
                                )
                        }))
                }))
        });

        tab_pane(
            Some(tools.into_any_element()),
            beside_scrollbar(
                div()
                    .id("replay-options-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .pr(crate::scrollbars::GUTTER)
                    .child(
                        div()
                            .flex()
                            .gap(colors.space(3))
                            .map(|body| {
                                if beside {
                                    body.items_start()
                                } else {
                                    body.flex_col()
                                }
                            })
                            .children(settings_card)
                            .when(!tables.is_empty(), |body| {
                                body.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .flex_none()
                                        .gap(colors.space(3))
                                        .map(|side| {
                                            if beside {
                                                side.w(px(TABLES_WIDTH))
                                            } else {
                                                side.w_full()
                                            }
                                        })
                                        .children(tables),
                                )
                            }),
                    ),
            ),
            cx,
        )
    }
}
