use super::{observer_team, team_name, team_stats, PlayView};
use crate::i18n::{t, t_args, t_count};
use crate::theme::{tokens, Tokens};
use crate::views::leaderboard::{format::number, player_card};
use faf_domain::state::{lobby::rating_for_game, Game};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::WindowExt;
use gpui_kit::prelude::*;
use gpui_kit::*;

pub(super) struct Lineup {
    play: WeakEntity<PlayView>,
    game_id: i32,
}

impl Lineup {
    pub(super) fn new(play: WeakEntity<PlayView>, game_id: i32) -> Self {
        Self { play, game_id }
    }
}

struct Player<'a> {
    name: &'a str,
    id: Option<i32>,
    country: String,
    rating: Option<i32>,
}

impl Render for Lineup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if window.has_active_dialog(cx) {
            return div();
        }
        let Some(play) = self.play.upgrade() else {
            return div();
        };
        let play = play.read(cx);
        let Some(game) = play.game(self.game_id) else {
            return div();
        };
        let colors = tokens(cx);
        let mut teams: Vec<_> = game
            .teams
            .iter()
            .filter(|(team, players)| !observer_team(team) && !players.is_empty())
            .collect();
        teams.sort_by_key(|(id, _)| id.parse::<i32>().unwrap_or(i32::MAX));
        let teams: Vec<_> = play.core.read(cx).read(|state| {
            teams
                .into_iter()
                .map(|(team, players)| {
                    let roster = players
                        .iter()
                        .map(|name| {
                            let profile = state
                                .social
                                .players
                                .iter()
                                .find(|p| p.login.eq_ignore_ascii_case(name));
                            Player {
                                name,
                                id: profile.map(|p| p.id),
                                country: profile.map(|p| p.country.clone()).unwrap_or_default(),
                                rating: profile.and_then(|p| rating_for_game(p, game)),
                            }
                        })
                        .collect::<Vec<_>>();
                    let ratings: Vec<_> = roster.iter().map(|p| p.rating).collect();
                    (
                        team_name(game, team),
                        roster,
                        team_stats(&ratings).map(|(_, total)| total),
                    )
                })
                .collect()
        });
        let mirrored = teams.len() == 2;
        let balance = if let [(_, _, Some(left)), (_, _, Some(right))] = &teams[..] {
            rating_share(*left, *right).map(|share| balance_bar(share, colors))
        } else {
            None
        };
        let roster =
            if teams.is_empty() {
                div()
                    .text_color(colors.muted)
                    .child(t("lobby.browser.noLineup"))
            } else {
                div()
                    .flex()
                    .when(!mirrored, |layout| layout.flex_col())
                    .gap(colors.space(2))
                    .children(teams.iter().enumerate().flat_map(
                        |(index, (name, players, total))| {
                            let summary = total
                                .map(|rating| {
                                    t_args(
                                        "lobby.browser.teamRating",
                                        &[("rating", &number(rating))],
                                    )
                                })
                                .unwrap_or_else(|| {
                                    t_count("lobby.browser.playerCount", players.len() as i64)
                                });
                            let team = div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(colors.space(1))
                                .p(colors.space(2))
                                .rounded(colors.radius("sm"))
                                .bg(colors.surface)
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(colors.space(2))
                                        .child(
                                            div()
                                                .truncate()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(name.clone()),
                                        )
                                        .child(
                                            div()
                                                .id(("lineup-team-rating", index))
                                                .text_color(colors.muted)
                                                .flex_none()
                                                .when(total.is_some(), |label| {
                                                    label.tooltip(|window, cx| {
                                                        Tooltip::new(t(
                                                            "lobby.browser.combinedRating",
                                                        ))
                                                        .build(window, cx)
                                                    })
                                                })
                                                .child(summary),
                                        ),
                                )
                                .children(players.iter().enumerate().map(
                                    |(player_index, player)| {
                                        let name = player.name.to_owned();
                                        let core = play.core.clone();
                                        let id = player.id;
                                        let hint =
                                            t_args("lobby.browser.openProfile", &[("name", &name)]);
                                        let name_color = play.name_color(&name, cx);
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(colors.space(1))
                                            .children(crate::flags::flag(&player.country).map(
                                                |flag| {
                                                    img(flag)
                                                        .size(px(16.))
                                                        .flex_none()
                                                        .object_fit(ObjectFit::Contain)
                                                },
                                            ))
                                            .child(
                                                crate::controls::button((
                                                    "lineup-player",
                                                    index * 100 + player_index,
                                                ))
                                                .ghost()
                                                .h(px(26.))
                                                .flex_1()
                                                .min_w_0()
                                                .justify_start()
                                                .px(colors.space(1))
                                                .accessibility_label(hint.clone())
                                                .tooltip(hint)
                                                .child(
                                                    div()
                                                        .w_full()
                                                        .truncate()
                                                        .text_left()
                                                        .text_color(name_color)
                                                        .child(name.clone()),
                                                )
                                                .on_click(move |_, window, cx| {
                                                    player_card::open(
                                                        &core,
                                                        id,
                                                        name.clone(),
                                                        None,
                                                        window,
                                                        cx,
                                                    )
                                                }),
                                            )
                                            .child(
                                                div().flex_none().text_color(colors.muted).child(
                                                    player
                                                        .rating
                                                        .map(|rating| number(i64::from(rating)))
                                                        .unwrap_or_else(|| {
                                                            t("common.notAvailable")
                                                        }),
                                                ),
                                            )
                                    },
                                ));
                            let versus = (mirrored && index == 0).then(|| {
                                div()
                                    .self_center()
                                    .text_color(colors.muted)
                                    .child(t("lobby.browser.versus"))
                            });
                            std::iter::once(team).chain(versus)
                        },
                    ))
            };
        let observers = game
            .teams
            .iter()
            .filter(|(team, _)| observer_team(team))
            .flat_map(|(_, names)| names.iter().map(String::as_str))
            .collect::<Vec<_>>();
        let (mods, remaining) = mod_summary(game, if teams.len() == 1 { 2 } else { 4 });
        let all_mods = (remaining > 0).then(|| {
            game.sim_mods
                .iter()
                .map(|(uid, name)| mod_name(uid, name))
                .collect::<Vec<_>>()
                .join(", ")
        });
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .w(px(if mirrored { 440. } else { 280. }))
            .max_h(px(420.))
            .p(colors.space(3))
            .rounded(colors.radius("md"))
            .border_1()
            .border_color(colors.border_strong)
            .bg(colors.surface_raised)
            .text_color(colors.text)
            .text_size(px(12.))
            .child(
                div()
                    .id("lineup-content")
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(colors.space(2))
                    .children(balance)
                    .child(roster)
                    .when(!observers.is_empty(), |body| {
                        body.child(fact(
                            t("lobby.browser.observers"),
                            observers.join(", "),
                            colors,
                        ))
                    })
                    .when(!mods.is_empty(), |body| {
                        body.child(
                            div()
                                .id("lineup-sim-mods")
                                .when_some(all_mods, |row, all_mods| {
                                    row.tooltip(move |window, cx| {
                                        Tooltip::new(all_mods.clone()).build(window, cx)
                                    })
                                })
                                .child(fact(t("lobby.browser.simMods"), mods, colors)),
                        )
                    }),
            )
    }
}

fn fact(label: String, value: String, colors: &Tokens) -> Div {
    div()
        .flex()
        .gap(colors.space(2))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .flex_none()
                .child(label),
        )
        .child(div().min_w_0().text_color(colors.muted).child(value))
}

fn mod_name<'a>(uid: &'a str, name: &'a str) -> &'a str {
    if name.is_empty() {
        uid
    } else {
        name
    }
}

fn mod_summary(game: &Game, limit: usize) -> (String, usize) {
    let remaining = game.sim_mods.len().saturating_sub(limit);
    let mut names: Vec<_> = game
        .sim_mods
        .iter()
        .take(limit)
        .map(|(uid, name)| mod_name(uid, name).to_owned())
        .collect();
    if remaining > 0 {
        names.push(t_count("lobby.browser.moreMods", remaining as i64));
    }
    (names.join(", "), remaining)
}

fn rating_share(left: i64, right: i64) -> Option<u32> {
    let total = left + right;
    (total > 0 && left >= 0 && right >= 0)
        .then(|| ((left as f64 / total as f64) * 100.).round() as u32)
}

fn balance_bar(left: u32, colors: &Tokens) -> Div {
    let right = 100 - left;
    div()
        .flex()
        .items_center()
        .gap(colors.space(2))
        .child(
            div()
                .id("lineup-rating-share")
                .role(Role::Image)
                .aria_label(t_args(
                    "lobby.browser.shareAria",
                    &[("left", &left.to_string()), ("right", &right.to_string())],
                ))
                .h(px(6.))
                .flex_1()
                .overflow_hidden()
                .rounded(colors.radius("pill"))
                .bg(colors.color("faction-cybran"))
                .child(
                    div()
                        .h_full()
                        .w(relative(left as f32 / 100.))
                        .bg(colors.color("faction-uef")),
                ),
        )
        .child(
            div()
                .text_color(colors.muted)
                .child(format!("{left}% / {right}%")),
        )
}

#[cfg(test)]
mod tests {
    #[test]
    fn brief_38_lineup_rating_share_requires_a_meaningful_total() {
        assert_eq!(super::rating_share(2000, 1000), Some(67));
        assert_eq!(super::rating_share(0, 1000), Some(0));
        assert_eq!(super::rating_share(0, 0), None);
        assert_eq!(super::rating_share(-200, 1000), None);
    }
}
