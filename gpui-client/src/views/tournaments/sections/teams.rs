use gpui_kit::component::scroll::ScrollableElement;
use std::collections::BTreeMap;

use faf_domain::state::tourney::{TourneyAdmin, TourneyPlayer, TourneyStatus, TourneyTeam};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{Selectable, WindowExt};

use super::*;
use crate::i18n::{t_args, t_count};
use crate::theme::icon;

pub(super) fn render(
    event: &Tourney,
    state: &TourneyState,
    d: &DetailContext<'_>,
    organiser: bool,
    cx: &App,
) -> Div {
    let colors = d.colors;
    let busy = !ready_write(state);
    let mine = event.my_team();
    let open = event.teams_are_open();
    let columns = if d.narrow { 2 } else { 4 };
    let mut body = stack(colors).gap(colors.space(4));
    let mut forming = None;
    if event.premade_teams && event.team_size > 1 && event.status == TourneyStatus::Signup {
        body = body.child(premade(event, d, organiser, busy));
    }
    if event.may_create_team() {
        body = body.child(
            page_panel(colors)
                .child(panel_label(
                    "tourney-create-team",
                    t("tournaments.teams.createLabel"),
                    colors,
                ))
                .child(muted(
                    t_args(
                        "tournaments.teams.createHint",
                        &[("size", &event.team_size.to_string())],
                    ),
                    colors,
                ))
                .child(actions(colors).child(text_button(
                    "tournaments.teams.create",
                    "tournaments.teams.createPlaceholder",
                    String::new(),
                    event,
                    busy,
                    d,
                    |tournament_id, name| TourneyWrite::CreateTeam {
                        tournament_id,
                        name,
                    },
                ))),
        );
    }
    let invited = event.my_invites();
    if !invited.is_empty() {
        body = body.child(
            page_panel(colors)
                .child(panel_label(
                    "tourney-my-team-invitations",
                    t("tournaments.teams.invitedYou"),
                    colors,
                ))
                .children(invited.into_iter().map(|team| {
                    let response = |accept| TourneyWrite::RespondInvite {
                        tournament_id: event.id.clone(),
                        team_id: team.id.clone(),
                        accept,
                    };
                    actions(colors)
                        .id((
                            ElementId::from("team-invitation"),
                            SharedString::from(team.id.clone()),
                        ))
                        .child(div().flex_1().child(name_of(event, Some(&team.id))))
                        .child(write(
                            "accept",
                            "tournaments.teams.accept",
                            response(true),
                            busy || event.would_exceed_team_cap(team),
                            d.core,
                        ))
                        .child(write(
                            "decline",
                            "tournaments.teams.decline",
                            response(false),
                            busy,
                            d.core,
                        ))
                })),
        );
    }
    if event.teams.is_empty() {
        body = body.child(panel(colors).child(muted(
            t(if event.teams_are_self_organised() {
                "tournaments.teams.none"
            } else {
                "tournaments.teams.notYours"
            }),
            colors,
        )));
    } else if open {
        let lineup = event.team_lineup();
        for (key, ids) in [
            ("tournaments.teams.participants", &lineup.participants),
            ("tournaments.teams.waiting", &lineup.waiting),
            ("tournaments.teams.forming", &lineup.forming),
        ] {
            if ids.is_empty() && key != "tournaments.teams.participants" {
                continue;
            }
            let mut group = page_panel(colors).child(team_group_title(key, ids.len(), colors));
            if ids.is_empty() {
                group = group.child(muted(t("tournaments.teams.noFullTeams"), colors));
            }
            if key == "tournaments.teams.waiting" {
                let mut hint = t_args(
                    "tournaments.teams.waitingHint",
                    &[("cap", &event.max_teams.to_string())],
                );
                if organiser {
                    hint = format!("{hint} {}", t("tournaments.teams.waitingSwapHint"));
                }
                group = group.child(section_hint(hint, colors));
            }
            if key == "tournaments.teams.forming" {
                group = group.child(section_hint(
                    t_args(
                        "tournaments.teams.formingHint",
                        &[("size", &event.team_size.to_string())],
                    ),
                    colors,
                ));
            }
            let mut cards = card_row(colors).items_start();
            for team in ids.iter().filter_map(|id| event.team(id)) {
                let mut card = team_card(event, state, team, d, organiser, cx).map(team_width);
                if organiser
                    && key == "tournaments.teams.waiting"
                    && !lineup.participants.is_empty()
                {
                    let choices = lineup
                        .participants
                        .iter()
                        .map(|out_id| {
                            (
                                name_of(event, Some(out_id)),
                                admin(
                                    &event.id,
                                    TourneyAdmin::SwapTeam {
                                        in_id: team.id.clone(),
                                        out_id: out_id.clone(),
                                    },
                                ),
                            )
                        })
                        .collect();
                    card = card.child(actions(colors).child(choose_button_with(
                        "swap",
                        "tournaments.teams.swapIn",
                        t_args(
                            "tournaments.teams.swapTitle",
                            &[("team", &name_of(event, Some(&team.id)))],
                        ),
                        Some((
                            t("tournaments.teams.swapHint"),
                            t("tournaments.teams.swapOut"),
                            "tournaments.teams.swap",
                        )),
                        choices,
                        busy,
                        d.core,
                    )));
                }
                cards = cards.child(card);
            }
            if !ids.is_empty() {
                group = group.child(cards.children(row_end()));
            }
            if key == "tournaments.teams.forming" {
                forming = Some(group);
            } else {
                body = body.child(group);
            }
        }
    } else {
        let mut teams = event.teams.iter().collect::<Vec<_>>();
        teams.sort_by_key(|team| {
            (
                (team.division <= 0, team.division),
                team.final_rank.unwrap_or(i32::MAX),
                team.seed <= 0,
                team.seed,
            )
        });
        if event.divisions > 1 {
            for group in teams.chunk_by(|a, b| a.division == b.division) {
                let division = group[0].division;
                let label = if division > 0 {
                    t_args(
                        "tournaments.bracket.divisionNumber",
                        &[("number", &division.to_string())],
                    )
                } else {
                    t("tournaments.teams.unassignedDivision")
                };
                body = body.child(
                    stack(colors)
                        .mb(px(16.))
                        .child(
                            // The division once, over its teams, with a rule
                            // that holds them together.
                            div()
                                .flex()
                                .items_center()
                                .gap(colors.space(3))
                                .child(
                                    panel_label(
                                        ("teams-division", division.max(0) as usize),
                                        label,
                                        colors,
                                    )
                                    .text_size(px(18.))
                                    .line_height(px(26.)),
                                )
                                .child(super::super::super::chrome::count_chip(
                                    group.len().to_string(),
                                    false,
                                    colors,
                                ))
                                .child(div().flex_1().h(px(1.)).bg(colors.border_strong)),
                        )
                        .child(
                            card_row(colors)
                                .children(group.iter().map(|team| {
                                    team_card(event, state, team, d, organiser, cx).map(team_width)
                                }))
                                .children(row_end()),
                        ),
                );
            }
        } else {
            body = body.child(
                card_row(colors)
                    .children(teams.into_iter().map(|team| {
                        team_card(event, state, team, d, organiser, cx).map(team_width)
                    }))
                    .children(row_end()),
            );
        }
    }

    let mut free = if event.subs.is_empty() {
        event.unteamed()
    } else {
        event
            .subs
            .iter()
            .filter_map(|id| event.player(id))
            .collect()
    };
    if !free.is_empty() {
        let sort = d.ui.read(cx).free_agent_sort;
        match sort {
            FreeAgentSort::Rating => free.sort_by_key(|p| std::cmp::Reverse(p.rating)),
            FreeAgentSort::Name => free.sort_by_cached_key(|p| p.name.to_lowercase()),
            FreeAgentSort::Newest => free.sort_by_key(|p| std::cmp::Reverse(p.signed_at)),
        }
        let recruiting =
            mine.filter(|team| open && event.is_captain_of(team) && !event.team_is_full(team));
        let rated = free.iter().filter_map(|p| p.rating).collect::<Vec<_>>();
        let mut looking = t("tournaments.teams.freeAgentsLooking");
        if !rated.is_empty() {
            let average = (rated.iter().map(|&r| f64::from(r)).sum::<f64>() / rated.len() as f64)
                .round() as i32;
            looking = format!(
                "{looking} · {}",
                t_args(
                    "tournaments.teams.averageRating",
                    &[("rating", &average.to_string())]
                )
            );
        }
        let mut header = actions(colors)
            .child(
                team_group_title(
                    if event.subs.is_empty() {
                        "tournaments.teams.freeAgents"
                    } else {
                        "tournaments.teams.reserves"
                    },
                    free.len(),
                    colors,
                )
                .flex_1(),
            )
            .child(
                div()
                    .id("tourney-agent-sort")
                    .role(Role::Group)
                    .aria_label(crate::i18n::label("tournaments.teams.sortBy"))
                    .flex()
                    .items_center()
                    .border_1()
                    .border_color(colors.border_strong)
                    .rounded(colors.radius("md"))
                    .overflow_hidden()
                    .children(
                        [
                            (FreeAgentSort::Rating, "tournaments.teams.sortRating"),
                            (FreeAgentSort::Name, "tournaments.teams.sortName"),
                            (FreeAgentSort::Newest, "tournaments.teams.sortNewest"),
                        ]
                        .map(|(order, key)| {
                            let ui = d.ui.clone();
                            button(key, t(key))
                                .ghost()
                                .h(px(28.))
                                .rounded(px(0.))
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .when(sort != order, |button| button.text_color(colors.muted))
                                .when(order != FreeAgentSort::Rating, |button| {
                                    button.border_l_1().border_color(colors.border_strong)
                                })
                                .selected(sort == order)
                                .when(sort == order, |button| button.primary())
                                .on_click(move |_, _, cx| {
                                    ui.update(cx, |ui, cx| {
                                        ui.free_agent_sort = order;
                                        App::notify(cx, ui.owner.entity_id());
                                    })
                                })
                        }),
                    ),
            );
        if organiser && open {
            let choices = free
                .iter()
                .filter(|player| player.team_id.is_none() && !player.pending)
                .map(|player| (player.id.clone(), player.name.clone()))
                .collect::<Vec<_>>();
            if !choices.is_empty() {
                let core = d.core.clone();
                let event_id = event.id.clone();
                header = header.child(
                    button(
                        "tourney-team-from-agent",
                        t("tournaments.teams.fromFreeAgent"),
                    )
                    .icon(icon("plus").size(px(14.)))
                    .disabled(busy)
                    .on_click(move |_, window, cx| {
                        let dialog = cx.new(|cx| FreeAgentTeam {
                            core: core.clone(),
                            event_id: event_id.clone(),
                            players: choices.clone(),
                            selected: None,
                            name: cx
                                .new(|cx| gpui_kit::component::input::InputState::new(window, cx)),
                        });
                        window.open_dialog(cx, move |frame, window, cx| {
                            crate::controls::dialog_frame(frame, cx)
                                .title(t("tournaments.teams.fromFreeAgent"))
                                .width(px(460.).min(window.viewport_size().width - px(32.)))
                                .child(dialog.clone())
                        });
                    }),
                );
            }
        }
        let mut group = page_panel(colors)
            .child(header)
            .when(event.subs.is_empty(), |p| {
                p.child(section_hint(looking, colors))
            });
        if let Some(team) = recruiting {
            group = group
                .child(muted(t("tournaments.teams.youCanInvite"), colors))
                .children(free.into_iter().map(|p| {
                    let invited = team.invites.iter().any(|invite| invite.player_id == p.id);
                    let command = if invited {
                        admin(
                            &event.id,
                            TourneyAdmin::CancelTeamInvite {
                                team_id: team.id.clone(),
                                player_id: p.id.clone(),
                            },
                        )
                    } else {
                        TourneyWrite::InviteToTeam {
                            tournament_id: event.id.clone(),
                            team_id: team.id.clone(),
                            player_id: p.id.clone(),
                        }
                    };
                    actions(colors)
                        .id((
                            ElementId::from("tourney-team-agent"),
                            SharedString::from(p.id.clone()),
                        ))
                        .child(div().flex_1().child(p.name.clone()))
                        .child(muted(
                            p.rating
                                .map_or_else(|| t("common.notAvailable"), |r| r.to_string()),
                            colors,
                        ))
                        .child(write(
                            "invite-agent",
                            if invited {
                                "tournaments.teams.cancelInvite"
                            } else {
                                "tournaments.teams.inviteAction"
                            },
                            command,
                            busy || (!invited
                                && event.rating.max_team.is_some_and(|max| {
                                    event.team_rating(team) + p.rating.unwrap_or_default() > max
                                })),
                            d.core,
                        ))
                }));
        } else {
            let rows = free
                .into_iter()
                .map(|p| (p.clone(), state.profile_of(p).cloned()))
                .collect::<Vec<_>>();
            let columns = columns as usize;
            let len = rows.len().div_ceil(columns);
            let palette = colors.clone();
            let core = d.core.clone();
            group = group.child(crate::scrollbars::uniform(
                uniform_list("tourney-free-agent-rows", len, move |range, _, cx| {
                    range
                        .map(|i| {
                            div()
                                .w_full()
                                .grid()
                                .grid_cols(columns as u16)
                                .h(px(52.))
                                .pb(palette.space(1))
                                .gap(palette.space(2))
                                .children(
                                    rows[i * columns..((i + 1) * columns).min(rows.len())]
                                        .iter()
                                        .map(|(player, profile)| {
                                            div()
                                                .flex()
                                                .min_w_0()
                                                .items_center()
                                                .gap(palette.space(2))
                                                .px(palette.space(2))
                                                .border_1()
                                                .border_color(palette.border)
                                                .rounded(palette.radius("md"))
                                                .bg(palette.surface)
                                                .child(
                                                    div()
                                                        .flex_none()
                                                        .size(px(30.))
                                                        .rounded(palette.radius("md"))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .bg(palette.surface_raised)
                                                        .text_color(palette.muted)
                                                        .child(icon("user").size(px(14.))),
                                                )
                                                .child(div().flex_1().min_w_0().child(
                                                    shared::entrant_name_only(
                                                        SharedString::from(player.id.clone()),
                                                        &player.name,
                                                        player.faf_id,
                                                        profile.as_ref(),
                                                        &core,
                                                        cx,
                                                    ),
                                                ))
                                                .children(player.rating.map(|rating| {
                                                    muted(rating.to_string(), &palette)
                                                        .text_size(px(12.))
                                                }))
                                        }),
                                )
                        })
                        .collect::<Vec<_>>()
                })
                .w_full()
                .h(px((52. * len as f32).min(1040.))),
                None,
            ));
        }
        body = body.child(group);
    }
    body = body.children(forming);
    if open && !event.teams.is_empty() {
        body = body.child(places_panel(event, colors));
    }
    if open && !event.viewer.is_signed_up() && !event.may_create_team() {
        body = body.child(
            page_panel(colors).child(section_hint(t("tournaments.teams.enterFirst"), colors)),
        );
    }
    if let Some(at) = event.check_in_deadline {
        body = body.child(
            page_panel(colors)
                .child(panel_label(
                    "tourney-team-checkin-deadline",
                    t("tournaments.teams.checkInTitle"),
                    colors,
                ))
                .child(muted(
                    t_args(
                        if at < super::super::super::unix_now() {
                            "tournaments.teams.deadlinePassed"
                        } else {
                            "tournaments.teams.deadline"
                        },
                        &[("when", &present::date(Some(at), true))],
                    ),
                    colors,
                )),
        );
    }
    body
}

/// As wide as a name, a captain's mark and a rating need, and no wider.
const TEAM_CARD: f32 = 318.;

fn card_row(colors: &Tokens) -> Div {
    div().flex().flex_wrap().gap_x(colors.space(3))
}

/// A card takes its share of the row, so a full row ends where the panels above
/// and below it do.
fn team_width(card: Stateful<Div>) -> Stateful<Div> {
    card.flex_basis(px(TEAM_CARD))
        .flex_grow(1.)
        .max_w_full()
        .mb(px(12.))
}

/// Empty places behind the last card, so that a row which is not full keeps its
/// cards as wide as those above.
fn row_end() -> impl Iterator<Item = Div> {
    (0..6).map(|_| div().flex_basis(px(TEAM_CARD)).flex_grow(1.).h(px(0.)))
}

/// The line under a group's title (`.tournament-team-section-hint`).
fn section_hint(text: String, colors: &Tokens) -> Div {
    muted(text, colors)
        .text_size(px(12.))
        .line_height(px(18.))
        .max_w(px(582.))
}

fn team_group_title(key: &'static str, count: usize, colors: &Tokens) -> Div {
    actions(colors)
        .min_h(px(28.))
        .child(panel_label(key, t(key), colors))
        .child(super::super::super::chrome::count_chip(
            count.to_string(),
            false,
            colors,
        ))
}

/// How places are given out while teams form: first come, the waiting list,
/// and the minimum the organiser aims for.
struct FreeAgentTeam {
    core: Entity<Core>,
    event_id: String,
    players: Vec<(String, String)>,
    selected: Option<usize>,
    name: Entity<gpui_kit::component::input::InputState>,
}

impl Render for FreeAgentTeam {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = crate::theme::tokens(cx).clone();
        let label = t("tournaments.teams.fromFreeAgentName");
        let active = self.selected.and_then(|index| self.players.get(index));
        let current = active.map_or_else(
            || t("tournaments.teams.fromFreeAgentPlayer"),
            |(_, name)| name.clone(),
        );
        let entity = cx.entity();
        let ready = self.core.read(cx).read(|state| ready_write(&state.tourney));
        stack(&colors)
            .child(super::bracket::choice(
                "free-agent-player",
                current,
                t("tournaments.teams.fromFreeAgentPlayer"),
                self.selected,
                self.players
                    .iter()
                    .enumerate()
                    .map(|(index, (_, name))| (Some(index), name.clone()))
                    .collect(),
                false,
                move |index, _, cx| {
                    entity.update(cx, |form, cx| {
                        form.selected = index;
                        cx.notify();
                    })
                },
            ))
            .child(div().child(label.clone()))
            .child(
                gpui_kit::component::input::Input::new(&self.name)
                    .bg(colors.bg)
                    .aria_label(label),
            )
            .child(
                actions(&colors)
                    .justify_end()
                    .child(
                        button("free-agent-cancel", t("common.cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        button("free-agent-create", t("tournaments.teams.create"))
                            .disabled(!ready || active.is_none())
                            .on_click(cx.listener(|form, _, window, cx| {
                                let Some((id, _)) =
                                    form.selected.and_then(|index| form.players.get(index))
                                else {
                                    return;
                                };
                                let valid = form.core.read(cx).read(|state| {
                                    ready_write(&state.tourney)
                                        && state.tourney.open_event().is_some_and(|event| {
                                            event.id == form.event_id
                                                && event.viewer.organiser
                                                && event.teams_are_open()
                                                && event.player(id).is_some_and(|p| {
                                                    !p.pending && p.team_id.is_none()
                                                })
                                        })
                                });
                                if valid {
                                    form.core.read(cx).dispatch(admin(
                                        &form.event_id,
                                        TourneyAdmin::CreateTeamFor {
                                            player_id: id.clone(),
                                            name: form
                                                .name
                                                .read(cx)
                                                .value()
                                                .trim()
                                                .chars()
                                                .take(30)
                                                .collect(),
                                        },
                                    ));
                                    window.close_dialog(cx);
                                }
                            })),
                    ),
            )
    }
}

fn places_panel(event: &Tourney, colors: &Tokens) -> Div {
    let minimum = (event.min_teams > 0).then(|| {
        if event.max_teams > 0 {
            t_args(
                "tournaments.teams.minMax",
                &[
                    ("min", &event.min_teams.to_string()),
                    ("max", &event.max_teams.to_string()),
                ],
            )
        } else {
            t_args(
                "tournaments.teams.minOnly",
                &[("min", &event.min_teams.to_string())],
            )
        }
    });
    let rules = [Some(t("tournaments.teams.firstCome"))]
        .into_iter()
        .chain([
            (event.max_teams > 0).then(|| t("tournaments.teams.signUpAnyway")),
            minimum,
        ])
        .flatten();
    page_panel(colors)
        .child(panel_label(
            "tourney-team-places",
            t("tournaments.teams.howPlaces"),
            colors,
        ))
        .child(stack(colors).gap(px(10.)).children(rules.map(|rule| {
            section_hint(rule, colors).pl(px(14.)).relative().child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(7.))
                    .size(px(4.))
                    .rounded_full()
                    .bg(colors.border_strong),
            )
        })))
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum FreeAgentSort {
    #[default]
    Rating,
    Name,
    Newest,
}

/// One line of a team's roster, a hairline over every line but the first. All
/// are as high as one with a Discord name, so the cards beside each other can be
/// compared line by line.
fn roster_row(index: usize, colors: &Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .min_w_0()
        .h(px(42.))
        .when(index > 0, |row| {
            row.border_t_1().border_color(colors.border)
        })
}

/// The team's average rating, which stands beside its name, and where the event
/// caps the combined one how much of that is used.
fn team_rating(
    event: &Tourney,
    team: &TourneyTeam,
    colors: &Tokens,
) -> Option<(Stateful<Div>, Option<Div>)> {
    let rated = event
        .members(team)
        .iter()
        .filter(|member| member.rating.is_some())
        .count() as i32;
    if rated == 0 {
        return None;
    }
    let combined = event.team_rating(team);
    let average = (f64::from(combined) / f64::from(rated)).round() as i32;
    let cap = event.rating.max_team.filter(|max| *max > 0);
    let over = cap.is_some_and(|max| combined > max);
    let hint = t_args(
        "tournaments.teams.averageRating",
        &[("rating", &average.to_string())],
    );
    let label = div()
        .id("team-rating")
        .flex_none()
        .flex()
        .items_baseline()
        .gap(px(4.))
        .text_size(px(15.))
        .line_height(px(22.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.color("rating"))
        .child(
            muted(t("tournaments.teams.averageShort"), colors)
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM),
        )
        .child(average.to_string())
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(hint.clone()).build(window, cx)
        });
    let bar = cap.map(|max| {
        let share = (combined as f32 / max as f32).clamp(0., 1.);
        div()
            .flex()
            .items_center()
            .gap(colors.space(2))
            .text_size(px(11.))
            .line_height(px(15.))
            .child(muted(t("tournaments.teams.combinedTitle"), colors))
            .child(
                div()
                    .flex_1()
                    .h(px(3.))
                    .rounded(px(1.))
                    .overflow_hidden()
                    .bg(colors.border)
                    .child(div().h_full().w(relative(share)).bg(if over {
                        colors.error
                    } else {
                        colors.color("rating")
                    })),
            )
            .child(
                div()
                    .text_color(if over {
                        colors.color("error-text")
                    } else {
                        colors.muted
                    })
                    .child(format!("{combined} / {max}")),
            )
    });
    Some((label, bar))
}

pub(super) fn team_card(
    event: &Tourney,
    state: &TourneyState,
    team: &TourneyTeam,
    d: &DetailContext<'_>,
    organiser: bool,
    cx: &App,
) -> Stateful<Div> {
    let colors = d.colors;
    let busy = !ready_write(state);
    let open = event.teams_are_open();
    let mine = event.viewer.member_team_id.as_deref() == Some(&team.id);
    let captain = event.is_captain_of(team);
    let name = name_of(event, Some(&team.id));
    let count = team.player_ids.len();
    let (rating, rating_bar) = team_rating(event, team, colors).unzip();
    let waits = mine && !team.checked_in && open && event.team_is_full(team);
    let mut body = panel(colors)
        .p(px(14.))
        .gap(px(8.))
        .rounded(colors.radius("lg"))
        .when(mine, |card| card.border_color(colors.accent))
        .id((
            ElementId::from("event-team"),
            SharedString::from(team.id.clone()),
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .pb(px(8.))
                .border_b_1()
                .border_color(colors.border_strong)
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(colors.space(2))
                        .child(
                            heading("heading", name.clone())
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(15.))
                                .line_height(px(22.))
                                .font_weight(FontWeight(650.)),
                        )
                        .children(rating),
                )
                .children(rating_bar.flatten())
                .when(
                    mine || team.checked_in || waits || team.final_rank.is_some(),
                    |header| {
                        header.child(
                            actions(colors)
                                .children(team.final_rank.map(|rank| {
                                    let ink = if rank <= 3 {
                                        colors.color("rating")
                                    } else {
                                        colors.muted
                                    };
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.))
                                        .text_size(px(12.))
                                        .text_color(ink)
                                        .child(icon("trophy").size(px(12.)))
                                        .child(format!("{rank}."))
                                }))
                                .when(mine, |p| {
                                    p.child(present::badge(
                                        t("tournaments.teams.yourTeam"),
                                        colors.accent,
                                        colors,
                                    ))
                                })
                                .when(team.checked_in, |p| {
                                    p.child(present::badge(
                                        t("tournaments.entrants.checkedIn"),
                                        colors.ok,
                                        colors,
                                    ))
                                })
                                .when(waits, |p| {
                                    p.child(present::badge(
                                        t("tournaments.teams.notCheckedIn"),
                                        colors.warn,
                                        colors,
                                    ))
                                }),
                        )
                    },
                ),
        );
    let members = event.members(team);
    let shows_open = open || event.status == TourneyStatus::Draft;
    let slots = if shows_open {
        (event.team_size.max(0) as usize).saturating_sub(members.len())
    } else {
        0
    };
    body = body.child(
        div()
            .id("roster")
            .role(Role::List)
            .flex()
            .flex_col()
            .children(members.iter().enumerate().map(|(index, member)| {
                let leads = event.team_size > 1 && team.captain_id.as_deref() == Some(&member.id);
                let profile = state.profile_of(member);
                roster_row(index, colors)
                    .gap(colors.space(2))
                    .child(shared::avatar_slot(profile, colors))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .min_w_0()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(shared::entrant_name_only(
                                        SharedString::from(format!("roster-member-{}", member.id)),
                                        &member.name,
                                        member.faf_id,
                                        profile,
                                        d.core,
                                        cx,
                                    ))
                                    .when(leads, |name| {
                                        name.child(
                                            div()
                                                .id("captain")
                                                .flex_none()
                                                .role(Role::Image)
                                                .aria_label(t("tournaments.teams.captain"))
                                                .child(
                                                    icon("crown")
                                                        .size(px(13.))
                                                        .text_color(colors.color("rating")),
                                                )
                                                .tooltip(|window, cx| {
                                                    gpui_kit::component::tooltip::Tooltip::new(t(
                                                        "tournaments.teams.captain",
                                                    ))
                                                    .build(window, cx)
                                                }),
                                        )
                                    }),
                            )
                            .when(!member.discord.is_empty(), |who| {
                                who.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.))
                                        // The name's focus ring takes a pixel.
                                        .pl(px(1.))
                                        .min_w_0()
                                        .text_size(px(11.))
                                        .line_height(px(15.))
                                        .text_color(colors.subtle)
                                        .child(icon("discord").size(px(11.)).flex_none())
                                        .child(div().truncate().child(member.discord.clone())),
                                )
                            }),
                    )
                    .child(
                        muted(
                            member
                                .rating
                                .map_or_else(|| "–".to_owned(), |rating| rating.to_string()),
                            colors,
                        )
                        .flex_none()
                        .text_size(px(12.)),
                    )
            }))
            .children((0..slots).map(|slot| {
                roster_row(members.len() + slot, colors)
                    .gap(px(6.))
                    .text_size(px(12.))
                    .text_color(colors.subtle)
                    .child(icon("plus").size(px(12.)))
                    .child(t("tournaments.teams.openSlot"))
            })),
    );
    if mine && open && !team.checked_in && event.team_is_full(team) {
        let now = super::super::super::unix_now();
        if event.may_check_in(now) {
            body = body.child(muted(t("tournaments.teams.anyMember"), colors));
        } else if let Some(opens) = event.check_in_opens_at.filter(|opens| *opens > now) {
            body = body.child(muted(
                t_args(
                    "tournaments.teams.checkInOpens",
                    &[("when", &present::date(Some(opens), true))],
                ),
                colors,
            ));
        }
    }
    let mut controls = Vec::new();
    let id = &event.id;
    let team_id = &team.id;
    if event.may_rename(team) && (organiser || captain) {
        let team_id = team_id.clone();
        controls.push(text_button(
            "tournaments.teams.rename",
            "tournaments.teams.renamePrompt",
            team.name.clone(),
            event,
            busy,
            d,
            move |tournament_id, name| TourneyWrite::RenameTeam {
                tournament_id,
                team_id: team_id.clone(),
                name,
            },
        ));
    }
    if open && mine {
        controls.push(confirm(
            "leave",
            "tournaments.teams.leave",
            t("tournaments.teams.leaveConfirm"),
            TourneyWrite::LeaveTeam {
                tournament_id: id.clone(),
            },
            busy,
            d.core,
        ));
    }
    if open && (captain || organiser) {
        controls.push(confirm(
            "disband",
            "tournaments.teams.disband",
            t("tournaments.teams.disbandConfirm"),
            TourneyWrite::DisbandTeam {
                tournament_id: id.clone(),
                team_id: team_id.clone(),
            },
            busy,
            d.core,
        ));
        let choices = members
            .into_iter()
            .filter(|p| team.captain_id.as_deref() != Some(&p.id))
            .map(|p| {
                (
                    p.name.clone(),
                    TourneyWrite::SetCaptain {
                        tournament_id: id.clone(),
                        team_id: team_id.clone(),
                        player_id: p.id.clone(),
                    },
                )
            })
            .collect::<Vec<_>>();
        if !choices.is_empty() {
            let current = team
                .captain_id
                .as_deref()
                .and_then(|id| event.player(id))
                .map(|player| player.name.clone())
                .unwrap_or_default();
            controls.push(choose_button_with(
                "captain",
                "tournaments.teams.changeCaptain",
                t_args("tournaments.teams.changeCaptainTitle", &[("team", &name)]),
                Some((
                    t_args("tournaments.teams.changeCaptainHint", &[("name", &current)]),
                    t("tournaments.teams.newCaptain"),
                    "tournaments.teams.makeCaptain",
                )),
                choices,
                busy,
                d.core,
            ));
        }
    }
    if organiser && event.team_is_full(team) && event.status == TourneyStatus::Signup {
        controls.push(write(
            "check-in",
            if team.checked_in {
                "tournaments.teams.uncheck"
            } else {
                "tournaments.action.checkIn"
            },
            admin(
                id,
                TourneyAdmin::TeamCheckIn {
                    team_id: team_id.clone(),
                    checked_in: !team.checked_in,
                },
            ),
            busy,
            d.core,
        ));
    }
    if open && event.has_asked_to_join(team) {
        body = body.child(present::badge(
            t("tournaments.teams.requestPending"),
            colors.warn,
            colors,
        ));
        controls.push(write(
            "withdraw-request",
            "tournaments.teams.cancelAsk",
            TourneyWrite::CancelJoin {
                tournament_id: id.clone(),
                team_id: team_id.clone(),
            },
            busy,
            d.core,
        ));
    } else if event.may_request_join(team) {
        let slots = (event.team_size - count as i32).max(0);
        let core = d.core.clone();
        let command = TourneyWrite::RequestJoin {
            tournament_id: id.clone(),
            team_id: team_id.clone(),
        };
        controls.push(
            button(
                "join",
                t_count("tournaments.teams.askOpen", i64::from(slots)),
            )
            .disabled(busy)
            .on_click(move |_, _, cx| core.read(cx).dispatch(command.clone())),
        );
    } else if open
        && event.may_create_team()
        && !event.team_is_full(team)
        && event.would_exceed_team_cap(team)
    {
        body = body.child(muted(t("tournaments.teams.overCap"), colors));
    }
    if open && captain && !team.join_requests.is_empty() {
        body = body
            .child(heading("requests", t("tournaments.teams.requests")))
            .children(team.join_requests.iter().map(|request| {
                let command = |accept| TourneyWrite::RespondJoin {
                    tournament_id: id.clone(),
                    team_id: team_id.clone(),
                    player_id: request.player_id.clone(),
                    accept,
                };
                actions(colors)
                    .id((
                        ElementId::from("request"),
                        SharedString::from(request.player_id.clone()),
                    ))
                    .child(div().flex_1().child(request.name.clone()))
                    .child(write(
                        "accept",
                        "tournaments.teams.accept",
                        command(true),
                        busy || event.team_is_full(team),
                        d.core,
                    ))
                    .child(write(
                        "decline",
                        "tournaments.teams.decline",
                        command(false),
                        busy,
                        d.core,
                    ))
            }));
    }
    if open && (captain || organiser) && !team.invites.is_empty() {
        body = body
            .child(heading(
                "sent-invites",
                t_count("tournaments.teams.invitesSent", team.invites.len() as i64),
            ))
            .children(team.invites.iter().map(|invite| {
                actions(colors)
                    .id((
                        ElementId::from("sent"),
                        SharedString::from(invite.player_id.clone()),
                    ))
                    .child(div().flex_1().child(invite.name.clone()))
                    .child(muted(t("tournaments.teams.waitingForReply"), colors))
                    .child(write(
                        "cancel",
                        "tournaments.teams.cancelInvite",
                        admin(
                            id,
                            TourneyAdmin::CancelTeamInvite {
                                team_id: team_id.clone(),
                                player_id: invite.player_id.clone(),
                            },
                        ),
                        busy,
                        d.core,
                    ))
            }));
    }
    body.when(!controls.is_empty(), |p| {
        p.child(actions(colors).children(controls))
    })
}

fn premade(event: &Tourney, d: &DetailContext<'_>, organiser: bool, busy: bool) -> Div {
    let colors = d.colors;
    let size = event.team_size.max(1) as usize;
    let mut groups: BTreeMap<String, (&str, Vec<&TourneyPlayer>)> = BTreeMap::new();
    for entrant in &event.players {
        let name = entrant.team_name.trim();
        groups
            .entry(name.to_lowercase())
            .or_insert_with(|| (name, Vec::new()))
            .1
            .push(entrant);
    }
    let mut groups = groups.into_values().collect::<Vec<_>>();
    groups.sort_by_key(|(name, roster)| (name.is_empty(), std::cmp::Reverse(roster.len())));
    let own = event
        .viewer
        .signed_up_player_id
        .as_deref()
        .and_then(|id| event.player(id));
    let set_name = |id: Option<String>, key: &'static str, value: String| {
        text_button(
            key,
            if id.is_some() {
                "tournaments.premade.editTitle"
            } else {
                "tournaments.premade.teamName"
            },
            value,
            event,
            busy,
            d,
            move |tournament_id, team_name| {
                admin(
                    &tournament_id,
                    TourneyAdmin::SetTeamName {
                        player_id: id.clone(),
                        team_name,
                    },
                )
            },
        )
    };
    page_panel(colors)
        .child(panel_label(
            "tourney-premade",
            t("tournaments.overview.formationPremade"),
            colors,
        ))
        .children(own.map(|player| {
            let name = player.team_name.trim();
            stack(colors)
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(crate::i18n::label("tournaments.premade.yours")),
                )
                .child(div().child(if name.is_empty() {
                    t("tournaments.premade.none")
                } else {
                    t_args("tournaments.premade.entered", &[("name", name)])
                }))
                .child(actions(colors).child(set_name(
                    None,
                    "tournaments.premade.placeholder",
                    player.team_name.clone(),
                )))
        }))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(crate::i18n::label("tournaments.premade.forming")),
        )
        .child(muted(
            t_args(
                "tournaments.premade.formingHint",
                &[("size", &event.team_size.to_string())],
            ),
            colors,
        ))
        .children(groups.into_iter().map(|(name, roster)| {
            let count = roster.len();
            stack(colors)
                .child(
                    actions(colors)
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(if name.is_empty() {
                                    t("tournaments.premade.noName")
                                } else {
                                    name.to_owned()
                                }),
                        )
                        .when(!name.is_empty(), |row| {
                            row.child(muted(format!("{count} / {size}"), colors))
                        }),
                )
                .when(name.is_empty(), |p| {
                    p.child(muted(t("tournaments.premade.noNameHint"), colors))
                })
                .when(!name.is_empty() && count > size, |p| {
                    p.child(div().text_color(colors.color("warn-text")).child(t_args(
                        "tournaments.premade.tooMany",
                        &[("size", &size.to_string())],
                    )))
                })
                .children(roster.into_iter().map(|p| {
                    let mine = event.viewer.signed_up_player_id.as_deref() == Some(&p.id);
                    actions(colors)
                        .id((
                            ElementId::from("premade-player"),
                            SharedString::from(p.id.clone()),
                        ))
                        .child(div().flex_1().child(p.name.clone()))
                        .when(organiser && !mine, |row| {
                            row.child(set_name(
                                Some(p.id.clone()),
                                "tournaments.premade.setTeam",
                                p.team_name.clone(),
                            ))
                            .when(!p.team_name.is_empty(), |row| {
                                row.child(write(
                                    "clear",
                                    "maps.view.clear",
                                    admin(
                                        &event.id,
                                        TourneyAdmin::SetTeamName {
                                            player_id: Some(p.id.clone()),
                                            team_name: String::new(),
                                        },
                                    ),
                                    busy,
                                    d.core,
                                ))
                            })
                        })
                }))
        }))
        .when(organiser, |p| {
            p.child(muted(t("tournaments.premade.emptySub"), colors))
        })
}

fn admin(id: &str, change: TourneyAdmin) -> TourneyWrite {
    TourneyWrite::Administer {
        tournament_id: id.to_owned(),
        change,
    }
}

fn text_button(
    key: &'static str,
    prompt: &'static str,
    value: String,
    event: &Tourney,
    busy: bool,
    d: &DetailContext<'_>,
    command: impl Fn(String, String) -> TourneyWrite + 'static,
) -> Button {
    let event = event.id.clone();
    let core = d.core.clone();
    let command = std::rc::Rc::new(command);
    button(key, t(key))
        .disabled(busy)
        .on_click(move |_, window, cx| {
            let id = event.clone();
            let core = core.clone();
            let command = command.clone();
            shared::ask_text(
                t(prompt),
                value.clone(),
                shared::TextOptions::default(),
                window,
                cx,
                move |name, _, cx| {
                    core.read(cx).dispatch(command(id.clone(), name));
                },
            );
        })
}

pub(super) fn choose_button(
    id: impl Into<ElementId>,
    key: &str,
    title: String,
    choices: Vec<(String, TourneyWrite)>,
    busy: bool,
    core: &Entity<Core>,
) -> Button {
    choose_button_with(id, key, title, None, choices, busy, core)
}

/// A choice dialog with a hint and a label over the list: what choosing does,
/// and what is being chosen.
pub(super) fn choose_button_with(
    id: impl Into<ElementId>,
    key: &str,
    title: String,
    hint: Option<(String, String, &str)>,
    choices: Vec<(String, TourneyWrite)>,
    busy: bool,
    core: &Entity<Core>,
) -> Button {
    let core = core.clone();
    let hint = hint.map(|(hint, label, action)| (hint, label, t(action)));
    button(id, t(key))
        .disabled(busy)
        .on_click(move |_, window, cx| {
            let title = title.clone();
            let core = core.clone();
            let choices = choices.clone();
            let hint = hint.clone();
            window.open_dialog(cx, move |dialog, window, cx| {
                let colors = crate::theme::tokens(cx);
                crate::controls::dialog_frame(dialog, cx)
                    .title(title.clone())
                    .width(px(460.).min(window.viewport_size().width - px(32.)))
                    .children(hint.as_ref().map(|(hint, label, _)| {
                        stack(colors)
                            .child(muted(hint.clone(), colors))
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(label.clone()))
                    }))
                    .child(
                        div()
                            .id("tourney-options")
                            .overflow_y_scrollbar()
                            .max_h(px(380.))
                            .child(stack(colors).children(choices.iter().enumerate().map(
                                |(i, (label, command))| {
                                    let core = core.clone();
                                    let command = command.clone();
                                    let title = hint
                                        .as_ref()
                                        .map(|(_, _, action)| format!("{action} · {label}"));
                                    button(
                                        ("tourney-option", i),
                                        title.unwrap_or_else(|| label.clone()),
                                    )
                                    .on_click(
                                        move |_, window, cx| {
                                            if core
                                                .read(cx)
                                                .read(|state| ready_write(&state.tourney))
                                            {
                                                core.read(cx).dispatch(command.clone());
                                                window.close_dialog(cx);
                                            }
                                        },
                                    )
                                },
                            ))),
                    )
            });
        })
}
