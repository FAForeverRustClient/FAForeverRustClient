use faf_domain::state::tourney::{
    BanScope, RatingCheck, RatingKind, TourneyLoadStatus, TourneyStatus,
};

use super::super::super::chrome::failure_text;
use super::*;
use crate::i18n::{t_args, t_count};

pub(super) fn notices(event: &Tourney, state: &TourneyState, d: &DetailContext<'_>) -> Option<Div> {
    let colors = d.colors;
    let ban = event
        .my_ban
        .as_ref()
        .filter(|_| !event.viewer.is_signed_up());
    let invited = event.may_decline_invite();
    if ban.is_none() && !invited {
        return None;
    }
    Some(
        stack(colors)
            .children(ban.map(|ban| {
                let scope = match ban.scope {
                    BanScope::Official => "tournaments.entry.banOfficial",
                    BanScope::Series => "tournaments.entry.banSeries",
                    BanScope::Tournament => "tournaments.entry.banTournament",
                };
                panel(colors)
                    .child(
                        heading("tourney-entry-ban", t("tournaments.entry.banned"))
                            .text_color(colors.color("error-text")),
                    )
                    .child(div().child(t(scope)))
                    .when(!ban.reason.is_empty(), |p| {
                        p.child(muted(
                            t_args("tournaments.entry.banReason", &[("reason", &ban.reason)]),
                            colors,
                        ))
                    })
                    .child(muted(
                        ban.expires.map_or_else(
                            || t("tournaments.entry.banNoExpiry"),
                            |at| {
                                t_args(
                                    "tournaments.entry.banUntil",
                                    &[("day", &present::date(Some(at), false))],
                                )
                            },
                        ),
                        colors,
                    ))
                    .child(muted(
                        t(if ban.scope == BanScope::Official {
                            "tournaments.entry.banContactTd"
                        } else {
                            "tournaments.entry.banContactOrganisers"
                        }),
                        colors,
                    ))
            }))
            .when(invited, |p| {
                p.child(
                    panel(colors)
                        .child(heading(
                            "tourney-entry-invite",
                            t("tournaments.entry.invited"),
                        ))
                        .child(muted(t("tournaments.entry.invitedHint"), colors))
                        .child(actions(colors).child(confirm(
                            "tourney-decline-invite",
                            "tournaments.entry.decline",
                            t("tournaments.entry.decline"),
                            TourneyWrite::DeclineInvite {
                                tournament_id: event.id.clone(),
                            },
                            !ready_write(state),
                            d.core,
                        ))),
                )
            }),
    )
}

pub(super) fn render(
    event: &Tourney,
    state: &TourneyState,
    d: &DetailContext<'_>,
    organiser: bool,
    cx: &App,
) -> Div {
    let colors = d.colors;
    let has_teams = event.team_size > 1;
    let standing = event
        .teams
        .iter()
        .any(|team| team.seed > 0 || team.checked_in || team.final_rank.is_some());
    let solo =
        !has_teams || event.competition == faf_domain::state::tourney::Competition::FreeForAll;
    let count = if solo {
        event.player_count
    } else {
        event
            .teams
            .iter()
            .filter(|team| event.team_is_full(team))
            .count() as i32
    };
    let mut ratings = event
        .players
        .iter()
        .filter_map(|player| player.rating)
        .collect::<Vec<_>>();
    ratings.sort_unstable();
    let mut aside = stack(colors).gap(colors.space(4)).child(
        page_panel(colors)
            .child(panel_label(
                "tourney-field",
                t("tournaments.entrants.field"),
                colors,
            ))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(30.))
                            .line_height(px(30.))
                            .font_weight(FontWeight::BOLD)
                            .child(count.to_string()),
                    )
                    .when(event.max_teams > 0, |row| {
                        row.child(muted(format!("/ {}", event.max_teams), colors))
                    })
                    .child(
                        muted(
                            t(if solo {
                                "tournaments.section.players"
                            } else {
                                "tournaments.section.teams"
                            })
                            .to_uppercase(),
                            colors,
                        )
                        .text_size(px(11.))
                        .font_weight(FontWeight(650.))
                        .text_color(colors.subtle)
                        .pl(px(4.)),
                    ),
            )
            .when(event.max_teams > 0, |p| {
                let filled = (count as f32 / event.max_teams as f32).clamp(0., 1.);
                let marker = event.min_teams as f32 / event.max_teams as f32;
                p.child(
                    div()
                        .relative()
                        .h(colors.space(2))
                        .rounded(colors.radius("sm"))
                        .bg(colors.bg)
                        .child(
                            div()
                                .h_full()
                                .w(relative(filled))
                                .rounded(colors.radius("sm"))
                                .bg(if count >= event.min_teams {
                                    colors.ok
                                } else {
                                    colors.accent
                                }),
                        )
                        .when(marker > 0. && marker < 1., |bar| {
                            bar.child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .left(relative(marker))
                                    .border_l_1()
                                    .border_color(colors.text),
                            )
                        }),
                )
            })
            .when(event.min_teams > 0, |p| {
                p.child(muted(
                    t_count("tournaments.entrants.minTarget", i64::from(event.min_teams)),
                    colors,
                ))
            }),
    );
    if ratings.len() >= 2 {
        let average = (ratings.iter().map(|&r| f64::from(r)).sum::<f64>() / ratings.len() as f64
            + 0.5)
            .floor() as i32;
        aside = aside.child(
            page_panel(colors)
                .child(panel_label(
                    "tourney-field-ratings",
                    t("tournaments.entrants.fieldRatings"),
                    colors,
                ))
                .child(
                    div().flex().children(
                        [
                            ("tournaments.entrants.highest", ratings[ratings.len() - 1]),
                            ("tournaments.entrants.average", average),
                            ("tournaments.entrants.lowest", ratings[0]),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(index, (key, value))| {
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(colors.space(1))
                                .when(index > 0, |stat| {
                                    stat.pl(colors.space(3))
                                        .border_l_1()
                                        .border_color(colors.border)
                                })
                                .child(
                                    muted(t(key).to_uppercase(), colors)
                                        .text_size(px(11.))
                                        .font_weight(FontWeight(650.))
                                        .text_color(colors.subtle),
                                )
                                .child(
                                    div()
                                        .text_size(px(18.))
                                        .font_weight(FontWeight::BOLD)
                                        .child(value.to_string()),
                                )
                        }),
                    ),
                ),
        );
    }
    aside = aside.children(requirements(event, state, d, organiser));
    let main = stack(colors)
        .gap(colors.space(4))
        .children(organiser.then(|| requests(event, state, d)).flatten())
        .child(page_panel(colors).child(if event.players.is_empty() {
            muted(t("tournaments.entrants.none"), colors).into_any_element()
        } else {
            shared::PlayerTable {
                event,
                state,
                players: event.players.iter().collect(),
                show_team: has_teams,
                show_standing: standing,
                action: None,
            }
            .render("tourney-entry-table", px(530.), d.core, cx)
        }));
    div()
        .flex()
        .gap(colors.space(4))
        .items_start()
        .when(d.narrow, |p| p.flex_col())
        .child(if d.narrow {
            main.w_full()
        } else {
            main.flex_1()
        })
        .child(
            aside
                .when(!d.narrow, |p| {
                    p.w(relative(0.34)).min_w(px(260.)).flex_none()
                })
                .when(d.narrow, |p| p.w_full()),
        )
}

fn requests(event: &Tourney, state: &TourneyState, d: &DetailContext<'_>) -> Option<Div> {
    let pending = event.pending_signups();
    if pending.is_empty() {
        return None;
    }
    Some(
        panel(d.colors)
            .child(heading(
                "tourney-entry-requests",
                t_count("tournaments.turn.signupRequests", pending.len() as i64),
            ))
            .children(pending.into_iter().map(|player| {
                let response = |accept| TourneyWrite::RespondSignup {
                    tournament_id: event.id.clone(),
                    player_id: player.id.clone(),
                    accept,
                };
                div()
                    .id((
                        ElementId::from("tourney-entry-request"),
                        SharedString::from(player.id.clone()),
                    ))
                    .flex()
                    .gap(d.colors.space(2))
                    .items_center()
                    .child(div().flex_1().child(player.name.clone()))
                    .child(write(
                        "accept",
                        "tournaments.teams.accept",
                        response(true),
                        !ready_write(state),
                        d.core,
                    ))
                    .child(write(
                        "decline",
                        "tournaments.teams.decline",
                        response(false),
                        !ready_write(state),
                        d.core,
                    ))
            })),
    )
}

fn requirements(
    event: &Tourney,
    state: &TourneyState,
    d: &DetailContext<'_>,
    organiser: bool,
) -> Option<Div> {
    let colors = d.colors;
    let pulled = event.rating_kind != RatingKind::None;
    let exempt = organiser && (event.rating.min.is_some() || event.rating.max.is_some());
    if !pulled && !exempt && event.rating.cap.is_none() {
        return None;
    }
    let kind = t(board(event.rating_kind));
    let source = event.rating_date.map_or_else(
        || {
            t_args(
                "tournaments.overview.ratingSourceAtSignup",
                &[("kind", &kind)],
            )
        },
        |at| {
            t_args(
                "tournaments.overview.ratingSourceAsOf",
                &[("kind", &kind), ("date", &present::date(Some(at), false))],
            )
        },
    );
    let checking = matches!(state.rating_check_status, TourneyLoadStatus::Loading);
    let check = TourneyRead::CheckRating {
        tournament_id: event.id.clone(),
    };
    let core = d.core.clone();
    Some(
        page_panel(colors)
            .child(panel_label(
                "tourney-rating-requirements",
                t("tournaments.overview.ratingRequirements"),
                colors,
            ))
            .when(pulled, |p| {
                p.child(shared::rich_line(
                    "tourney-rating-requirement-source",
                    &format!("{source}{}", t("tournaments.overview.ratingSourcePulled")),
                    colors,
                    None,
                ))
            })
            .children(event.rating.cap.map(|cap| {
                div().child(t_args(
                    "tournaments.overview.ratingClamp",
                    &[("cap", &cap.to_string())],
                ))
            }))
            .when(exempt, |p| {
                p.child(muted(t("tournaments.overview.organiserExempt"), colors))
            })
            .when(
                event.status == TourneyStatus::Signup && event.may_check_rating(),
                |p| {
                    p.child(
                        actions(colors).child(
                            button(
                                "tourney-check-rating",
                                t(if checking {
                                    "tournaments.entry.checking"
                                } else {
                                    "tournaments.entry.checkRating"
                                }),
                            )
                            .disabled(checking || !ready_write(state))
                            .on_click(move |_, _, cx| core.read(cx).dispatch(check.clone())),
                        ),
                    )
                    .when_some(
                        match &state.rating_check_status {
                            TourneyLoadStatus::Failed { reason, kind } => {
                                Some(failure_text(reason, *kind))
                            }
                            _ => None,
                        },
                        |p, failure| {
                            p.child(div().text_color(colors.color("error-text")).child(failure))
                        },
                    )
                    .children(
                        state
                            .rating_check
                            .as_ref()
                            .map(|check| verdict(check, colors)),
                    )
                },
            ),
    )
}

fn verdict(check: &RatingCheck, colors: &Tokens) -> Div {
    if !check.rated || check.rating.is_none() {
        let label = if check.message.is_empty() {
            t(if check.rated {
                "tournaments.entry.noRating"
            } else {
                "tournaments.entry.notRated"
            })
        } else {
            check.message.clone()
        };
        return div()
            .text_color(if check.rated {
                colors.warn
            } else {
                colors.muted
            })
            .child(label);
    }
    let range = match (check.min, check.max) {
        (Some(min), Some(max)) => Some(format!("{min}–{max}")),
        (Some(min), None) => Some(t_args(
            "tournaments.entry.rangeFrom",
            &[("min", &min.to_string())],
        )),
        (None, Some(max)) => Some(t_args(
            "tournaments.entry.rangeUpTo",
            &[("max", &max.to_string())],
        )),
        _ => None,
    };
    let (label, tone) = if let Some(ban) = &check.banned {
        (ban.clone(), colors.error)
    } else if check.eligible == Some(false) {
        (check.message.clone(), colors.error)
    } else {
        (
            t(if check.already_in {
                "tournaments.entry.qualifyAlreadyIn"
            } else if check.exempt && range.is_some() {
                "tournaments.entry.exempt"
            } else if range.is_some() {
                "tournaments.entry.qualify"
            } else {
                "tournaments.entry.nothingStops"
            }),
            colors.ok,
        )
    };
    stack(colors)
        .child(
            div()
                .text_color(tone)
                .font_weight(FontWeight::SEMIBOLD)
                .child(label),
        )
        .child(div().child(t_args(
            if check.as_of.is_some() {
                "tournaments.entry.yourRating"
            } else {
                "tournaments.entry.yourRatingNow"
            },
            &[
                ("board", &t(board(check.rating_kind))),
                ("rating", &check.rating.unwrap_or_default().to_string()),
                ("day", &present::date(check.as_of, false)),
            ],
        )))
        .children(check.capped.map(|cap| {
            muted(
                t_args("tournaments.entry.capped", &[("capped", &cap.to_string())]),
                colors,
            )
        }))
        .children(range.map(|range| {
            muted(
                t_args("tournaments.entry.range", &[("range", &range)]),
                colors,
            )
        }))
}

pub(super) fn board(kind: RatingKind) -> &'static str {
    match kind {
        RatingKind::Global => "tournaments.rating.global",
        RatingKind::Ladder1v1 => "tournaments.rating.ladder",
        RatingKind::Team2v2 => "tournaments.rating.team2v2",
        RatingKind::Team3v3 => "tournaments.rating.team3v3",
        RatingKind::Team4v4 => "tournaments.rating.team4v4",
        RatingKind::Combined => "tournaments.rating.combined",
        RatingKind::None => "tournaments.rating.none",
    }
}
