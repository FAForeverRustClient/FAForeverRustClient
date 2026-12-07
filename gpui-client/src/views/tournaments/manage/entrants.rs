use faf_domain::state::tourney::*;
use gpui_kit::component::Disableable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args, t_count};
use crate::theme::tokens;

use super::form::{load_status, Dialog, Field};
use super::people::{account, account_field, account_picker, ban_reason};
use super::{actions, admin, button, card, muted, row, stack, team_name, Manage};

pub(super) fn render(panel: &Manage<'_>) -> Div {
    let event = panel.event;
    let colors = panel.colors;
    let id = &event.id;
    let pending = event.players.iter().filter(|player| player.pending);
    let mut body = stack(colors);
    if pending.clone().next().is_some() {
        body = body.child(
            card("tournaments.admin.pending", colors).children(pending.map(|player| {
                row(colors, player.name.clone())
                    .id(SharedString::from(format!("pending-{}", player.id)))
                    .children([true, false].map(|accept| {
                        panel.write(
                            if accept {
                                "tournaments.admin.approve"
                            } else {
                                "tournaments.admin.decline"
                            },
                            TourneyWrite::RespondSignup {
                                tournament_id: id.clone(),
                                player_id: player.id.clone(),
                                accept,
                            },
                        )
                    }))
            })),
        );
    }
    body = body
        .child(
            card("tournaments.admin.addHeading", colors)
                .when(event.status == TourneyStatus::Signup, |card| {
                    card.children(
                        panel
                            .lists
                            .and_then(|lists| lists.forms.add.clone())
                            .map(|form| div().id("entrant-add-form").max_w(px(528.)).child(form)),
                    )
                })
                .when(event.status != TourneyStatus::Signup, |card| {
                    card.child(muted(t("tournaments.admin.addClosed"), colors))
                }),
        )
        .child(
            card("tournaments.admin.inviteHeading", colors)
                .children(
                    panel
                        .lists
                        .and_then(|lists| lists.forms.invite.clone())
                        .map(|form| div().id("entrant-invite-form").max_w(px(528.)).child(form)),
                )
                .children(event.invites.iter().map(|invite| {
                    let status = match invite.status {
                        InviteStatus::Pending => "tournaments.admin.invite.pending",
                        InviteStatus::Accepted => "tournaments.admin.invite.accepted",
                        InviteStatus::Declined => "tournaments.admin.invite.declined",
                    };
                    row(colors, invite.name.clone())
                        .id(("manage-invite", invite.faf_id as usize))
                        .child(muted(t(status), colors))
                        .child(panel.write(
                            "tournaments.admin.uninvite",
                            TourneyWrite::Uninvite {
                                tournament_id: id.clone(),
                                faf_id: invite.faf_id,
                            },
                        ))
                })),
        );
    let ids: Vec<_> = event
        .players
        .iter()
        .filter(|player| !player.pending)
        .map(|player| player.id.clone())
        .collect();
    body.child(
        card("tournaments.admin.entrants", colors)
            .when(ids.is_empty(), |card| {
                card.child(muted(t("tournaments.entrants.none"), colors))
            })
            .child(panel.rows("entrants", ids, |panel, id| {
                let player = panel.event.players.iter().find(|player| player.id == id)?;
                Some(entrant_row(panel, player).into_any_element())
            })),
    )
    .children(event.may_reseed().then(|| seeding(panel)))
    .child(renames(panel))
}

pub(super) fn entry_dialog(panel: &Manage<'_>, invite: bool) -> impl Fn() -> Dialog + 'static {
    let core = panel.core.clone();
    let tournament_id = panel.event.id.clone();
    let unrated = panel.event.may_set_rating();
    let key = if invite {
        "tournaments.admin.invite"
    } else {
        "tournaments.admin.add"
    };
    move || {
        let id = tournament_id.clone();
        let mut fields = vec![
            Field::text("account-query", "tournaments.admin.fafName", "")
                .placeholder("tournaments.admin.fafNamePlaceholder"),
        ];
        if unrated && !invite {
            fields.push(Field::number("rating", "tournaments.ratings.rating", None));
        }
        Dialog::new(&core, key, key, fields, move |v| {
            let query = v.text("account-query").trim();
            let name = if let Some((_, name)) = account(v) {
                name
            } else if !query.is_empty() && v.text("typed-account") == query {
                query.to_owned()
            } else {
                return None;
            };
            Some(if invite {
                TourneyWrite::InvitePlayer {
                    tournament_id: id.clone(),
                    name,
                }
            } else {
                let rating = if unrated {
                    Some(v.number("rating")?)
                } else {
                    None
                };
                TourneyWrite::AddPlayer {
                    tournament_id: id.clone(),
                    name,
                    rating,
                }
            })
        })
        .clear_on_save()
        .extra_below("account-query", |form, window, cx| {
            let query = form.values.text("account-query").trim().to_owned();
            let no_match = form.core.read(cx).read(|state| {
                let search = &state.tourney.account_search;
                search.is_current(&query)
                    && matches!(search.status, TourneyLoadStatus::Ready)
                    && search.matches.is_empty()
            });
            let accepted = form.values.text("typed-account") == query;
            account_picker(form, window, cx).when(!query.is_empty() && no_match, |body| {
                body.child(
                    button(
                        "manage-account-typed",
                        t_args("tournaments.admin.addAnyway", &[("name", &query)]),
                    )
                    .toggled(accepted)
                    .disabled(form.busy(cx) || accepted)
                    .on_click(cx.listener(move |form, _, _, cx| {
                        form.set("typed-account", query.clone(), cx);
                    })),
                )
            })
        })
    }
}

fn removable(event: &Tourney, entrant: &TourneyPlayer) -> bool {
    event.status == TourneyStatus::Signup
        || (matches!(event.status, TourneyStatus::Draft | TourneyStatus::Drafted)
            && entrant.team_id.is_none())
}

fn entrant_row(panel: &Manage<'_>, player: &TourneyPlayer) -> Stateful<Div> {
    let event = panel.event;
    let colors = panel.colors;
    actions(colors)
        .py(colors.space(2))
        .border_b_1()
        .border_color(colors.border)
        .id(SharedString::from(format!("entrant-{}", player.id)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(super::super::shared::entrant_name(
                    "manage-entrant-profile",
                    &player.name,
                    player.faf_id,
                    panel.state.profile_of(player),
                    panel.core,
                    panel.cx,
                )),
        )
        .children(
            player
                .rating
                .map(|rating| muted(rating.to_string(), colors)),
        )
        .when(player.late, |row| {
            row.child(muted(t("tournaments.entrants.late"), colors))
        })
        .when(!player.note.is_empty(), |row| {
            row.child(muted(player.note.clone(), colors))
        })
        .when(!player.discord.is_empty(), |row| {
            row.child(muted(
                format!("{} · {}", t("tournaments.entrants.discord"), player.discord),
                colors,
            ))
        })
        .when(player.faf_id.is_some(), |row| {
            row.child(ratings_button(panel, player))
        })
        .when(removable(event, player), |row| {
            row.child(panel.write(
                "tournaments.admin.remove",
                TourneyWrite::RemovePlayer {
                    tournament_id: event.id.clone(),
                    player_id: player.id.clone(),
                },
            ))
        })
        .children(
            player
                .faf_id
                .map(|faf_id| ban_button(panel, player, faf_id)),
        )
        .when(
            event.status != TourneyStatus::Finished && player.team_id.is_some(),
            |row| row.child(replace_button(panel, player)),
        )
}

fn ratings_button(
    panel: &Manage<'_>,
    player: &TourneyPlayer,
) -> gpui_kit::component::button::Button {
    let core = panel.core.clone();
    let id = panel.event.id.clone();
    let name = player.name.clone();
    let player_id = player.id.clone();
    panel.open("tournaments.admin.ratings", move |window, cx| {
        let read = |refresh| TourneyRead::LoadPlayerRatings {
            tournament_id: id.clone(),
            player_id: player_id.clone(),
            refresh,
        };
        core.read(cx).dispatch(read(false));
        let refresh = read(true);
        let player_id = player_id.clone();
        Dialog::new(&core, "tournaments.ratings.title", "", Vec::new(), |_| None)
            .title(t_args("tournaments.ratings.title", &[("name", &name)]))
            .extra(move |form, _, cx| {
                let colors = tokens(cx);
                let (status, ratings) = form.core.read(cx).read(|state| {
                    (
                        state.tourney.player_ratings_status.clone(),
                        state
                            .tourney
                            .player_ratings
                            .as_ref()
                            .filter(|rates| rates.player_id == player_id)
                            .cloned(),
                    )
                });
                let core = form.core.clone();
                let refresh = refresh.clone();
                stack(colors)
                    .when(matches!(status, TourneyLoadStatus::Loading), |body| {
                        body.child(muted(t("tournaments.ratings.asking"), colors))
                    })
                    .children(
                        load_status(&status, colors)
                            .filter(|_| !matches!(status, TourneyLoadStatus::Loading)),
                    )
                    .children(
                        ratings
                            .filter(|_| !matches!(status, TourneyLoadStatus::Loading))
                            .map(|ratings| {
                                let rating = |value: Option<i32>| {
                                    value.map_or_else(
                                        || t("tournaments.ratings.none"),
                                        |n| n.to_string(),
                                    )
                                };
                                let as_of = ratings.rating_date.map_or_else(
                                    || t("tournaments.ratings.atSignup"),
                                    |at| crate::datetime::date(i64::from(at)),
                                );
                                if ratings.boards.is_empty() {
                                    return muted(
                                        if ratings.reason.is_empty() {
                                            t("tournaments.ratings.none")
                                        } else {
                                            ratings.reason
                                        },
                                        colors,
                                    );
                                }
                                let columns = |label: Div, rating: String, games: String| {
                                    actions(colors)
                                        .py(colors.space(1))
                                        .border_b_1()
                                        .border_color(colors.border)
                                        .child(label.flex_1().min_w_0())
                                        .child(div().w(colors.space(4) * 5.).child(rating))
                                        .child(div().w(colors.space(4) * 5.).child(games))
                                };
                                stack(colors)
                                    .child(muted(
                                        t_args(
                                            "tournaments.ratings.onlyCounts",
                                            &[
                                                ("day", &as_of),
                                                ("board", &t(rating_key(ratings.counts))),
                                            ],
                                        ),
                                        colors,
                                    ))
                                    .child(columns(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(t("tournaments.ratings.board")),
                                        t("tournaments.ratings.rating"),
                                        t("tournaments.ratings.games"),
                                    ))
                                    .children(ratings.boards.into_iter().map(|board| {
                                        let name = actions(colors)
                                            .child(t(board_key(board.board)))
                                            .when(board.board == ratings.counts, |label| {
                                                label.child(muted(
                                                    t("tournaments.ratings.counts"),
                                                    colors,
                                                ))
                                            });
                                        columns(name, rating(board.rating), rating(board.games))
                                    }))
                                    .when(ratings.counts == RatingKind::Combined, |body| {
                                        body.child(muted(
                                            t("tournaments.ratings.combinedHint"),
                                            colors,
                                        ))
                                    })
                                    .children(ratings.capped.zip(ratings.counts_rating).map(
                                        |(cap, value)| {
                                            muted(
                                                t_args(
                                                    "tournaments.ratings.cappedHint",
                                                    &[
                                                        ("capped", &cap.to_string()),
                                                        ("rating", &value.to_string()),
                                                    ],
                                                ),
                                                colors,
                                            )
                                        },
                                    ))
                            }),
                    )
                    .child(
                        actions(colors).child(
                            button("manage-refresh-ratings", t("tournaments.ratings.refresh"))
                                .disabled(matches!(status, TourneyLoadStatus::Loading))
                                .on_click(move |_, _, cx| core.read(cx).dispatch(refresh.clone())),
                        ),
                    )
            })
            .open(window, cx);
    })
}

fn rating_key(kind: RatingKind) -> &'static str {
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

fn board_key(kind: RatingKind) -> &'static str {
    match kind {
        RatingKind::Global => "tournaments.ratings.boardGlobal",
        RatingKind::Ladder1v1 => "tournaments.ratings.boardLadder",
        RatingKind::Team2v2 => "tournaments.ratings.board2v2",
        RatingKind::Team3v3 => "tournaments.ratings.board3v3",
        RatingKind::Team4v4 => "tournaments.ratings.board4v4",
        _ => rating_key(kind),
    }
}

fn ban_button(
    panel: &Manage<'_>,
    player: &TourneyPlayer,
    faf_id: i32,
) -> gpui_kit::component::button::Button {
    let core = panel.core.clone();
    let id = panel.event.id.clone();
    let entrant = player.clone();
    let event_name = panel.event.name.clone();
    let remove = removable(panel.event, player);
    panel.dialog_button("tournaments.admin.ban", move || {
        let id = id.clone();
        let player_id = entrant.id.clone();
        let name = entrant.name.clone();
        let title = t_args("tournaments.bans.playerTitle", &[("name", &name)]);
        Dialog::new(
            &core,
            "tournaments.manage.bans",
            if remove {
                "tournaments.bans.banAndRemove"
            } else {
                "tournaments.bans.banOnly"
            },
            vec![
                Field::note(t_args(
                    "tournaments.bans.playerHint",
                    &[("event", &event_name)],
                )),
                Field::text("reason", "tournaments.bans.reason", ""),
                Field::day("expires", "tournaments.bans.expires"),
                Field::note(t("tournaments.bans.expiresHint")),
                Field::note(t(if remove {
                    "tournaments.bans.alsoRemoves"
                } else {
                    "tournaments.bans.staysIn"
                })),
            ],
            move |v| {
                Some(TourneyWrite::BanPlayer {
                    tournament_id: id.clone(),
                    player_id: player_id.clone(),
                    faf_id,
                    name: name.clone(),
                    reason: ban_reason(v)?,
                    expires: v.day("expires")?,
                    remove,
                })
            },
        )
        .title(title)
    })
}

fn replace_button(
    panel: &Manage<'_>,
    player: &TourneyPlayer,
) -> gpui_kit::component::button::Button {
    let core = panel.core.clone();
    let id = panel.event.id.clone();
    let player_id = player.id.clone();
    let name = player.name.clone();
    let unrated = panel.event.may_set_rating();
    let standbys: Vec<_> = panel
        .event
        .unteamed()
        .into_iter()
        .filter(|p| !p.pending && p.id != player.id)
        .map(|player| (player.id.clone(), player.name.clone()))
        .collect();
    panel.dialog_button("tournaments.replace.replace", move || {
        let id = id.clone();
        let player_id = player_id.clone();
        let no_standby = standbys.is_empty();
        let mut fields = vec![
            Field::note(t_args("tournaments.replace.hint", &[("name", &name)])),
            Field::options(
                "from",
                "tournaments.replace.replace",
                if no_standby { "faf" } else { "standby" },
                &[
                    ("standby", "tournaments.replace.fromStandby"),
                    ("faf", "tournaments.replace.fromFaf"),
                ],
            )
            .when(move |_| !no_standby),
        ];
        if !no_standby {
            fields.push(
                Field::select(
                    "standby",
                    t("tournaments.replace.fromStandby"),
                    "",
                    standbys.clone(),
                )
                .when(|v| v.text("from") == "standby"),
            );
        }
        if no_standby {
            fields.push(Field::note(t("tournaments.replace.noStandby")));
        }
        fields.push(account_field().when(|v| v.text("from") == "faf"));
        fields.push(
            Field::number("rating", "tournaments.replace.rating", None)
                .when(|v| v.text("from") == "faf"),
        );
        fields.push(
            Field::note(t(if unrated {
                "tournaments.replace.ratingNeeded"
            } else {
                "tournaments.replace.ratingIfNone"
            }))
            .when(|v| v.text("from") == "faf"),
        );
        Dialog::new(
            &core,
            "tournaments.replace.title",
            "tournaments.replace.replace",
            fields,
            move |v| {
                let with = if v.text("from") == "standby" {
                    if v.text("standby").is_empty() {
                        return None;
                    }
                    Replacement::Standby {
                        player_id: v.text("standby").into(),
                    }
                } else {
                    let (faf_id, _) = account(v)?;
                    let rating = v.optional_number("rating")?;
                    if unrated && rating.is_none() {
                        return None;
                    }
                    Replacement::Account { faf_id, rating }
                };
                Some(admin(
                    id.clone(),
                    TourneyAdmin::ReplacePlayer {
                        player_id: player_id.clone(),
                        with,
                    },
                ))
            },
        )
        .title(t_args("tournaments.replace.title", &[("name", &name)]))
        .extra_below("account-query", |form, window, cx| {
            if form.values.text("from") == "faf" {
                account_picker(form, window, cx)
            } else {
                div()
            }
        })
    })
}

fn seeding(panel: &Manage<'_>) -> Div {
    let event = panel.event;
    let colors = panel.colors;
    let tournament_id = event.id.clone();
    let core = panel.core.clone();
    let teams = event.teams.clone();
    let division = event.divisions;
    let mut sorted = teams.iter().collect::<Vec<_>>();
    sorted.sort_by_key(|team| team.seed);
    let choices: Vec<_> = sorted
        .iter()
        .map(|team| (team.id.clone(), team_name(event, &team.id)))
        .collect();
    let stored_order: Vec<_> = choices.iter().map(|(id, _)| id.clone()).collect();
    let mut by_rating = event.teams.iter().collect::<Vec<_>>();
    by_rating.sort_by_cached_key(|team| {
        let rated = event
            .members(team)
            .iter()
            .any(|player| player.rating.is_some());
        (
            std::cmp::Reverse(rated),
            std::cmp::Reverse(event.team_rating(team)),
            team.seed,
        )
    });
    let accepted = event
        .invites
        .iter()
        .filter(|invite| invite.status == InviteStatus::Accepted)
        .count() as i64;
    card("tournaments.admin.seeding", colors).child(
        actions(colors)
            .child(panel.write(
                "tournaments.admin.randomise",
                TourneyWrite::Reseed {
                    tournament_id: tournament_id.clone(),
                    order: SeedOrder::Randomise,
                },
            ))
            .child(panel.write(
                "tournaments.admin.seedByRating",
                TourneyWrite::Reseed {
                    tournament_id: tournament_id.clone(),
                    order: SeedOrder::Explicit {
                        team_ids: by_rating.iter().map(|team| team.id.clone()).collect(),
                    },
                },
            ))
            .when(accepted > 0, |row| {
                row.child(
                    panel
                        .write(
                            "tournaments.admin.seedByInvite",
                            TourneyWrite::Reseed {
                                tournament_id: tournament_id.clone(),
                                order: SeedOrder::InviteOrder,
                            },
                        )
                        .tooltip(t_count("tournaments.admin.seedByInviteHint", accepted)),
                )
            })
            .child(panel.dialog_button("tournaments.form.seedManual", {
                let id = tournament_id.clone();
                let core = core.clone();
                move || {
                    let id = id.clone();
                    let teams = teams.clone();
                    let stored_order = stored_order.clone();
                    let baseline = stored_order.clone();
                    Dialog::new(
                        &core,
                        "tournaments.admin.seeding",
                        "tournaments.admin.seedSave",
                        vec![
                            Field::order("seeds", "tournaments.admin.seeding", choices.clone()),
                            Field::note(t("tournaments.admin.seedUnsaved"))
                                .when(move |v| v.list("seeds") != baseline),
                        ],
                        move |v| {
                            if v.list("seeds") == stored_order {
                                return None;
                            }
                            let order = SeedOrder::Explicit {
                                team_ids: v.list("seeds").to_vec(),
                            };
                            order.is_complete(&teams).then(|| TourneyWrite::Reseed {
                                tournament_id: id.clone(),
                                order,
                            })
                        },
                    )
                }
            }))
            .child(panel.dialog_button("tournaments.admin.divisions", move || {
                let id = tournament_id.clone();
                Dialog::new(
                    &core,
                    "tournaments.admin.divisions",
                    "tournaments.form.save",
                    vec![Field::select(
                        "count",
                        t("tournaments.admin.divisions"),
                        division.max(1),
                        std::iter::once(("1".into(), t("tournaments.admin.oneField")))
                            .chain((2..=8).map(|n| (n.to_string(), n.to_string())))
                            .collect(),
                    )],
                    move |v| {
                        Some(TourneyWrite::SplitDivisions {
                            tournament_id: id.clone(),
                            divisions: v.number("count").filter(|n| (1..=8).contains(n))?,
                        })
                    },
                )
            })),
    )
}

fn renames(panel: &Manage<'_>) -> Div {
    let core = panel.core.clone();
    let id = panel.event.id.clone();
    let colors = panel.colors;
    let status = &panel.state.renames_status;
    let check = panel.state.renames.as_ref();
    let mut body = card("tournaments.renames.title", colors)
        .child(muted(t("tournaments.renames.hint"), colors))
        .child(
            actions(colors).child(
                button(
                    "organiser-check-renames",
                    t(if matches!(status, TourneyLoadStatus::Loading) {
                        "tournaments.renames.checking"
                    } else {
                        "tournaments.renames.check"
                    }),
                )
                .disabled(panel.busy() || matches!(status, TourneyLoadStatus::Loading))
                .on_click(move |_, _, cx| {
                    core.read(cx).dispatch(TourneyRead::CheckRenames {
                        tournament_id: id.clone(),
                    })
                }),
            ),
        )
        .children(
            load_status(status, colors).filter(|_| !matches!(status, TourneyLoadStatus::Loading)),
        );
    if let Some(check) = check.filter(|_| matches!(status, TourneyLoadStatus::Ready)) {
        body = body
            .when(check.failed > 0, |body| {
                body.child(muted(
                    t_count("tournaments.renames.failed", i64::from(check.failed)),
                    colors,
                ))
            })
            .when(check.manual > 0, |body| {
                body.child(muted(
                    t_count("tournaments.renames.manual", i64::from(check.manual)),
                    colors,
                ))
            });
        if check.changed.is_empty() {
            body = body.child(muted(
                if check.checked == 0 {
                    t("tournaments.renames.nobody")
                } else {
                    t_count("tournaments.renames.allCurrent", i64::from(check.checked))
                },
                colors,
            ));
        } else {
            let core = panel.core.clone();
            let id = panel.event.id.clone();
            let choices: Vec<_> = check
                .changed
                .iter()
                .map(|rename| {
                    (
                        rename.player_id.clone(),
                        rename.team.as_ref().map_or_else(
                            || format!("{} → {}", rename.from, rename.to),
                            |name| {
                                format!(
                                    "{} → {} ({})",
                                    rename.from,
                                    rename.to,
                                    t_args("tournaments.renames.team", &[("team", name)])
                                )
                            },
                        ),
                    )
                })
                .collect();
            body = body.child(actions(colors).child(panel.dialog_button(
                "tournaments.renames.apply",
                move || {
                    let id = id.clone();
                    let all = choices.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>();
                    Dialog::new(
                        &core,
                        "tournaments.renames.title",
                        "tournaments.renames.apply",
                        vec![Field::multi(
                            "renames",
                            "tournaments.renames.changed",
                            choices.clone(),
                            choices.iter().map(|(id, _)| id.clone()).collect(),
                        )],
                        move |v| {
                            (!v.list("renames").is_empty()).then(|| {
                                admin(
                                    id.clone(),
                                    TourneyAdmin::ApplyRenames {
                                        player_ids: v.list("renames").to_vec(),
                                    },
                                )
                            })
                        },
                    )
                    .top(move |form, _, cx| {
                        let all = all.clone();
                        let disabled =
                            form.values.list("renames").len() == all.len() || form.busy(cx);
                        let colors = tokens(cx).clone();
                        actions(&colors).child(
                            button("select-all-renames", t("tournaments.renames.selectAll"))
                                .disabled(disabled)
                                .on_click(cx.listener(move |form, _, _, cx| {
                                    form.set_selection("renames", all.clone(), cx);
                                })),
                        )
                    })
                },
            )));
        }
    }
    body
}

pub(super) fn teams(panel: &Manage<'_>) -> Div {
    let event = panel.event;
    let colors = panel.colors;
    let mut body = stack(colors).child(
        card("tournaments.manage.teams", colors)
            .child(muted(t("tournaments.teamAdmin.hint"), colors)),
    );
    for team in &event.teams {
        let name = team_name(event, &team.id);
        let group_id = SharedString::from(format!("organiser-team-{}", team.id));
        let mut group = super::surface(colors).child(
            div()
                .id(group_id)
                .role(Role::Heading)
                .aria_level(4)
                .aria_label(name.clone())
                .font_weight(FontWeight::SEMIBOLD)
                .child(name),
        );
        if event.divisions > 1 {
            let core = panel.core.clone();
            let id = event.id.clone();
            let team = team.clone();
            let divisions = event.divisions;
            group = group.child(actions(colors).child(panel.dialog_button(
                "tournaments.teamAdmin.division",
                move || {
                    let id = id.clone();
                    let team_id = team.id.clone();
                    Dialog::new(
                        &core,
                        "tournaments.teamAdmin.division",
                        "tournaments.form.save",
                        vec![Field::text(
                            "division",
                            "tournaments.teamAdmin.division",
                            team.division,
                        )],
                        move |v| {
                            Some(TourneyWrite::SetDivision {
                                tournament_id: id.clone(),
                                team_id: team_id.clone(),
                                division: v
                                    .number("division")
                                    .filter(|n| (1..=divisions).contains(n))?,
                            })
                        },
                    )
                },
            )));
        }
        body = body.child(
            group.children(
                event
                    .members(team)
                    .into_iter()
                    .map(|player| team_member(panel, player, Some(team))),
            ),
        );
    }
    let standbys = event.unteamed();
    body.when(!standbys.is_empty(), |body| {
        body.child(
            card("tournaments.teamAdmin.unteamed", colors).children(
                standbys
                    .into_iter()
                    .map(|player| team_member(panel, player, None)),
            ),
        )
    })
}

fn team_member(
    panel: &Manage<'_>,
    player: &TourneyPlayer,
    team: Option<&TourneyTeam>,
) -> Stateful<Div> {
    let event = panel.event;
    let core = panel.core.clone();
    let id = event.id.clone();
    let entrant = player.clone();
    let unrated = event.may_set_rating();
    let current_team = team.map(|t| t.id.clone());
    let captain = team.is_some_and(|team| team.captain_id.as_ref() == Some(&player.id));
    let mut choices = vec![(String::new(), t("tournaments.teamAdmin.park"))];
    choices.extend(
        event
            .teams
            .iter()
            .map(|team| (team.id.clone(), team_name(event, &team.id))),
    );
    row(panel.colors, player.name.clone())
        .id(SharedString::from(format!(
            "manage-team-member-{}",
            player.id
        )))
        .when(captain, |row| {
            row.child(muted(t("tournaments.teams.captain"), panel.colors))
        })
        .children(team.filter(|_| !captain).map(|team| {
            panel.write(
                "tournaments.teamAdmin.makeCaptain",
                TourneyWrite::SetCaptain {
                    tournament_id: id.clone(),
                    team_id: team.id.clone(),
                    player_id: player.id.clone(),
                },
            )
        }))
        .child(panel.dialog_button("tournaments.teamAdmin.editNote", {
            let id = id.clone();
            let core = core.clone();
            let player = entrant.clone();
            move || {
                let id = id.clone();
                let player_id = player.id.clone();
                let mut fields =
                    vec![
                        Field::text("note", "tournaments.teamAdmin.note", &player.note)
                            .placeholder("tournaments.teamAdmin.notePlaceholder"),
                    ];
                if unrated {
                    fields.push(Field::number(
                        "rating",
                        "tournaments.teamAdmin.setRating",
                        player.rating,
                    ));
                    fields.push(Field::note(t("tournaments.teamAdmin.ratingPrompt")));
                }
                Dialog::new(
                    &core,
                    "tournaments.teamAdmin.editNote",
                    "tournaments.teamAdmin.saveNote",
                    fields,
                    move |v| {
                        let rating = if unrated {
                            let rating = v.optional_number("rating")?;
                            if rating.is_some_and(|n| !(0..=4000).contains(&n)) {
                                return None;
                            }
                            rating
                        } else {
                            None
                        };
                        Some(TourneyWrite::EditPlayer {
                            tournament_id: id.clone(),
                            player_id: player_id.clone(),
                            rating,
                            note: v.text("note").to_string(),
                        })
                    },
                )
            }
        }))
        .child(
            panel.dialog_button("tournaments.teamAdmin.moveTo", move || {
                let id = id.clone();
                let player_id = entrant.id.clone();
                Dialog::new(
                    &core,
                    "tournaments.teamAdmin.moveTo",
                    "tournaments.form.save",
                    vec![Field::select(
                        "team",
                        t("tournaments.teamAdmin.moveTo"),
                        current_team.as_deref().unwrap_or_default(),
                        choices.clone(),
                    )],
                    move |v| {
                        Some(TourneyWrite::MovePlayer {
                            tournament_id: id.clone(),
                            player_id: player_id.clone(),
                            team_id: (!v.text("team").is_empty())
                                .then(|| v.text("team").to_owned()),
                        })
                    },
                )
            }),
        )
}
