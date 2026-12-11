//! Recent matchmaker games table under the queues card.

use faf_domain::state::replays::{ReplayQuery, VaultStatus};
use faf_domain::state::{NavCommand, ReplayCommand, Tab};
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::ContextMenuExt;
use gpui_kit::component::Disableable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args};
use crate::theme::tokens;
use crate::views::leaderboard::player_card;

use super::model::{
    format_age_or_date, format_signed_rating, now_millis, recent_game_side, OutcomeKind,
};
use super::party::player_context_menu_for_game;
use super::MatchmakerView;

impl MatchmakerView {
    pub(super) fn render_recent_games(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        if self.recent_games.is_empty() {
            let status_text = match &self.recent_status {
                VaultStatus::Failed { reason } => {
                    t_args("lobby.matchmaker.recent.failed", &[("reason", reason)])
                }
                VaultStatus::Loading | VaultStatus::Idle => t("lobby.matchmaker.recent.loading"),
                VaultStatus::Ready => t("lobby.matchmaker.recent.empty"),
            };
            let failed = matches!(self.recent_status, VaultStatus::Failed { .. });
            return div()
                .id("matchmaker-recent-compact")
                .p(colors.space(3))
                .bg(colors.surface)
                .border_1()
                .border_color(colors.border)
                .rounded(colors.radius("md"))
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(colors.space(3))
                .child(
                    div()
                        .id("matchmaker-recent-title")
                        .role(Role::Heading)
                        .aria_level(2)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t("lobby.matchmaker.recent.title")),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(160.))
                        .truncate()
                        .text_size(px(12.))
                        .text_color(if failed { colors.error } else { colors.muted })
                        .child(status_text),
                )
                .when(failed, |el| {
                    el.child(
                        crate::controls::button("recent-games-retry")
                            .h(px(30.))
                            .label(t("common.retry"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.send(ReplayCommand::LoadRecentMatchmaker, cx);
                            })),
                    )
                })
                .children(self.results_button(30., cx));
        }

        let now = now_millis();
        let failed_reason = match &self.recent_status {
            VaultStatus::Failed { reason } => Some(reason.clone()),
            _ => None,
        };
        let games = self.recent_games.clone();
        let player_name = self.own_name.clone();

        let rows: Vec<AnyElement> = games
            .into_iter()
            .map(|game| {
                let side = recent_game_side(&game, &player_name);
                let map_name = self.maps.display_name(&game.map).to_owned();
                let art = self.art.image(&self.core, &self.maps, &game.map, false, cx);
                let change = side.me.as_ref().and_then(|me| me.rating_change);
                let outcome_color = match side.outcome {
                    OutcomeKind::Victory => colors.ok,
                    OutcomeKind::Defeat => colors.error,
                    OutcomeKind::Draw | OutcomeKind::Unknown => colors.muted,
                };
                let change_color = match change {
                    Some(delta) if delta > 0 => colors.ok,
                    Some(delta) if delta < 0 => colors.error,
                    _ => colors.muted,
                };
                let uid = game.uid;
                let available = game.replay_available;
                let age = format_age_or_date(&game.start_time, now);

                div()
                    .id(("recent-mm-game", uid as usize))
                    .role(Role::ListItem)
                    .px(colors.space(2))
                    .py(colors.space(1))
                    .border_b_1()
                    .border_color(colors.border)
                    .flex()
                    .items_center()
                    .gap(colors.space(2))
                    .hover(|s| s.bg(colors.surface_hover))
                    .child(
                        div()
                            .w(px(40.))
                            .h(px(40.))
                            .flex_none()
                            .rounded(colors.radius("sm"))
                            .overflow_hidden()
                            .child(art),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(90.))
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(map_name),
                    )
                    .child(
                        div()
                            .w(px(46.))
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(side.mode),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(90.))
                            .overflow_hidden()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(4.))
                            .children(side.opponents.into_iter().enumerate().map(
                                |(idx, opponent)| {
                                    let is_friend = self.friends.contains(&opponent.to_lowercase());
                                    let is_foe = self.foes.contains(&opponent.to_lowercase());
                                    let name_color = if is_friend {
                                        colors.color("friend")
                                    } else if is_foe {
                                        colors.color("foe")
                                    } else {
                                        colors.text
                                    };
                                    let core = self.core.clone();
                                    let target = opponent.clone();
                                    let label = if idx > 0 {
                                        format!(", {opponent}")
                                    } else {
                                        opponent
                                    };
                                    div()
                                        .id(("recent-opp", (uid as usize) * 16 + idx))
                                        .text_size(px(12.))
                                        .text_color(name_color)
                                        .cursor_pointer()
                                        .context_menu(move |menu, _, cx| {
                                            player_context_menu_for_game(
                                                menu,
                                                &core,
                                                &target,
                                                None,
                                                Some(uid),
                                                cx,
                                            )
                                        })
                                        .child(label)
                                },
                            )),
                    )
                    .child(
                        div()
                            .w(px(64.))
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(age),
                    )
                    .child(
                        div()
                            .w(px(66.))
                            .flex_none()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(outcome_color)
                            .child(side.outcome.label()),
                    )
                    .child(
                        div()
                            .w(px(52.))
                            .flex_none()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(change_color)
                            .child(change.map(format_signed_rating).unwrap_or_default()),
                    )
                    .child(
                        div()
                            .w(px(116.))
                            .flex_none()
                            .flex()
                            .justify_end()
                            .gap(px(4.))
                            .child(
                                crate::controls::button(("recent-watch", uid as usize))
                                    .h(px(28.))
                                    .label(t("lobby.matchmaker.recent.watch"))
                                    .tooltip(t(if available {
                                        "lobby.matchmaker.recent.watchHint"
                                    } else {
                                        "lobby.matchmaker.recent.notYetAvailable"
                                    }))
                                    .disabled(!available)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.send(ReplayCommand::WatchVault { uid }, cx);
                                    })),
                            )
                            .child(
                                crate::controls::button(("recent-vault", uid as usize))
                                    .h(px(28.))
                                    .label("#")
                                    .accessibility_label(t_args(
                                        "lobby.matchmaker.recent.openAria",
                                        &[("id", &uid.to_string())],
                                    ))
                                    .tooltip(t_args(
                                        "lobby.matchmaker.recent.openAria",
                                        &[("id", &uid.to_string())],
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let query = ReplayQuery {
                                            replay_id: uid.to_string(),
                                            ..Default::default()
                                        };
                                        this.send(
                                            ReplayCommand::SearchVault {
                                                query: Box::new(query),
                                            },
                                            cx,
                                        );
                                        this.send(NavCommand::Select { tab: Tab::Replays }, cx);
                                    })),
                            ),
                    )
                    .into_any_element()
            })
            .collect();

        div()
            .id("matchmaker-recent-games")
            .p(colors.space(4))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("md"))
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(colors.space(3))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(colors.muted)
                                    .child(t("lobby.matchmaker.recent.kicker")),
                            )
                            .child(
                                div()
                                    .id("matchmaker-recent-title")
                                    .role(Role::Heading)
                                    .aria_level(2)
                                    .text_size(px(17.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t("lobby.matchmaker.recent.title")),
                            ),
                    )
                    .children(self.results_button(32., cx)),
            )
            .when_some(failed_reason, |el, reason| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(colors.space(2))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(colors.error)
                                .child(t_args(
                                    "lobby.matchmaker.recent.failed",
                                    &[("reason", &reason)],
                                )),
                        )
                        .child(
                            crate::controls::button("recent-games-retry-list")
                                .h(px(28.))
                                .label(t("common.retry"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.send(ReplayCommand::LoadRecentMatchmaker, cx);
                                })),
                        ),
                )
            })
            .child(
                div()
                    .border_1()
                    .border_color(colors.border)
                    .rounded(colors.radius("sm"))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(colors.space(2))
                            .py(colors.space(2))
                            .bg(colors.surface_raised)
                            .border_b_1()
                            .border_color(colors.border)
                            .flex()
                            .items_center()
                            .gap(colors.space(2))
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.muted)
                            .child(
                                div()
                                    .id("recent-mm-preview-header")
                                    .role(Role::ColumnHeader)
                                    .aria_label(t("lobby.matchmaker.recent.column.preview"))
                                    .w(px(40.))
                                    .flex_none(),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(90.))
                                    .child(t("lobby.matchmaker.recent.column.map")),
                            )
                            .child(
                                div()
                                    .w(px(46.))
                                    .flex_none()
                                    .child(t("lobby.matchmaker.recent.column.mode")),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(90.))
                                    .child(t("lobby.matchmaker.recent.column.opponents")),
                            )
                            .child(
                                div()
                                    .w(px(64.))
                                    .flex_none()
                                    .child(t("lobby.matchmaker.recent.column.when")),
                            )
                            .child(
                                div()
                                    .w(px(66.))
                                    .flex_none()
                                    .child(t("lobby.matchmaker.recent.column.result")),
                            )
                            .child(
                                div()
                                    .w(px(52.))
                                    .flex_none()
                                    .child(t("lobby.matchmaker.recent.ratingChange")),
                            )
                            .child(
                                div()
                                    .w(px(116.))
                                    .flex_none()
                                    .text_right()
                                    .child(t("lobby.matchmaker.recent.column.replay")),
                            ),
                    )
                    .child(
                        div()
                            .id("recent-mm-list")
                            .role(Role::List)
                            .flex()
                            .flex_col()
                            .children(rows),
                    ),
            )
    }
}

impl MatchmakerView {
    /// "View results on profile": the signed-in player's own card, opened on
    /// its Results tab (`MatchmakerRecentGames.tsx`).
    fn results_button(&self, height: f32, cx: &mut Context<Self>) -> Option<Button> {
        if self.own_name.is_empty() {
            return None;
        }
        Some(
            crate::controls::button("recent-games-open-results")
                .h(px(height))
                .label(t("lobby.matchmaker.recent.openResults"))
                .tooltip(t("lobby.matchmaker.recent.openResultsHint"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_own_profile(Some(player_card::CardTab::Results), window, cx);
                })),
        )
    }
}
