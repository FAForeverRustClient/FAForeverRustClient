use faf_domain::state::tourney::*;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::Disableable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args, t_count};

use super::form::{Dialog, Field, Values};
use super::{
    actions, admin, button, card, is_full_bracket, muted, stack, team_name, tile_column, tile_grid,
    Manage,
};

pub(super) fn render(panel: &Manage<'_>) -> Div {
    let event = panel.event;
    let colors = panel.colors;
    let id = &event.id;
    let progress = card("tournaments.manage.lifecycle", colors)
        .when(
            event.may_publish()
                && event.proposal.as_ref().is_none_or(|p| {
                    !matches!(
                        p.state,
                        Some(ProposalState::Draft | ProposalState::Proposed)
                    )
                }),
            |card| {
                card.border_color(colors.warn)
                    .child(muted(t("tournaments.manage.unpublishedHint"), colors))
                    .child(
                        actions(colors).child(
                            panel
                                .write(
                                    "tournaments.manage.publish",
                                    TourneyWrite::Publish {
                                        tournament_id: id.clone(),
                                    },
                                )
                                .primary(),
                        ),
                    )
            },
        )
        .child(
            actions(colors)
                .when(
                    event.formation != Formation::Draft
                        && TourneyPhase::FormTeams.is_legal_from(event.status),
                    |row| {
                        row.child(
                            panel
                                .write(
                                    "tournaments.manage.formTeams",
                                    advance(id, TourneyPhase::FormTeams, None),
                                )
                                .primary()
                                .tooltip(t("tournaments.manage.formTeamsHint")),
                        )
                    },
                )
                .when(
                    TourneyPhase::StartBracket.is_legal_from(event.status),
                    |row| {
                        let event = event.clone();
                        let core = panel.core.clone();
                        row.child(
                            panel
                                .dialog_button("tournaments.manage.startBracket", move || {
                                    setup(&core, &event)
                                })
                                .primary()
                                .tooltip(t("tournaments.manage.startBracketHint")),
                        )
                    },
                )
                .when(
                    event.team_count > 0 && TourneyPhase::ReopenSignups.is_legal_from(event.status),
                    |row| {
                        row.child(panel.confirm(
                            "tournaments.manage.reopenSignups",
                            t("tournaments.manage.reopenSignupsHint"),
                            advance(id, TourneyPhase::ReopenSignups, None),
                            false,
                        ))
                    },
                ),
        )
        .when(
            matches!(
                event.status,
                TourneyStatus::Running | TourneyStatus::Finished
            ),
            |card| {
                card.child(muted(
                    t(if event.status == TourneyStatus::Running {
                        "tournaments.manage.running"
                    } else {
                        "tournaments.manage.finished"
                    }),
                    colors,
                ))
            },
        );
    // The site the client reads from, or the public one before it has named it.
    let url = super::super::event_frame::event_link(&panel.state.asset_base, id)
        .or_else(|| super::super::event_frame::event_link(PUBLIC_SITE, id));
    let website = card("tournaments.manage.website", colors)
        .h_full()
        .child(muted(t("tournaments.manage.explanation"), colors))
        .child(
            actions(colors).child(
                button("manage-website", t("tournaments.manage.open"))
                    .disabled(url.is_none())
                    .on_click(move |_, _, cx| {
                        if let Some(url) = &url {
                            cx.open_url(url);
                        }
                    }),
            ),
        );
    let site_admin = panel.state.site.account.site_admin;
    let abandon = TourneyWrite::Abandon {
        tournament_id: id.clone(),
        abandoned: !event.abandoned,
    };
    let (archive, hint, question) = if site_admin {
        (
            "tournaments.manage.deleteForever",
            "tournaments.manage.deleteForeverHint",
            "tournaments.manage.deleteForeverConfirm",
        )
    } else {
        (
            "tournaments.manage.archive",
            "tournaments.manage.archiveHint",
            "tournaments.manage.archiveConfirm",
        )
    };
    let heading = |key| {
        div()
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(t(key))
    };
    let ending = card("tournaments.manage.ending", colors)
        .border_color(colors.warn)
        .child(heading("tournaments.manage.abandon"))
        .child(muted(t("tournaments.manage.abandonHint"), colors))
        .child(actions(colors).child(if event.abandoned {
            panel.write("tournaments.manage.unabandon", abandon)
        } else {
            panel.confirm(
                "tournaments.manage.abandon",
                t_args(
                    "tournaments.manage.abandonConfirm",
                    &[("name", &event.name)],
                ),
                abandon,
                true,
            )
        }))
        .when(site_admin && !event.imported, |card| {
            let (key, question, category) = if event.category == TourneyCategory::Official {
                (
                    "tournaments.manage.toCommunity",
                    "tournaments.manage.toCommunityConfirm",
                    TourneyCategory::Community,
                )
            } else {
                (
                    "tournaments.manage.toOfficial",
                    "tournaments.manage.toOfficialConfirm",
                    TourneyCategory::Official,
                )
            };
            card.child(heading("tournaments.manage.categoryTitle"))
                .child(muted(t("tournaments.manage.categoryHint"), colors))
                .child(actions(colors).child(panel.confirm(
                    key,
                    t(question),
                    panel.admin(TourneyAdmin::SetCategory { category }),
                    false,
                )))
        })
        .child(
            heading(archive)
                .pt(colors.space(4))
                .border_t_1()
                .border_color(colors.border),
        )
        .child(muted(t(hint), colors))
        .child(actions(colors).child(panel.confirm(
            archive,
            t_args(question, &[("name", &event.name)]),
            TourneyWrite::Archive {
                tournament_id: id.clone(),
            },
            site_admin,
        )));
    let playoffs = event
        .playoffs
        .as_ref()
        .filter(|_| event.status == TourneyStatus::Running)
        .map(|stage| playoffs(panel, stage));
    let early = ending_early(panel);
    let row = tile_grid(colors)
        .child(tile_column(progress.h_full()))
        .child(tile_column(website));
    if playoffs.is_none() && early.is_none() {
        return row.child(tile_column(ending)).child(tile_column(div()));
    }
    stack(colors)
        .child(row)
        .children(playoffs)
        .children(early)
        .child(
            tile_grid(colors)
                .child(tile_column(ending))
                .child(tile_column(div())),
        )
}

const PUBLIC_SITE: &str = "https://tournaments.faforever.com";

fn advance(id: &str, phase: TourneyPhase, config: Option<BracketConfig>) -> TourneyWrite {
    TourneyWrite::Advance {
        tournament_id: id.into(),
        phase,
        config,
    }
}

pub(super) fn best_of(id: &str, label: String, value: i32, choices: &[i32]) -> Field {
    Field::select(
        id,
        label,
        value,
        choices
            .iter()
            .map(|n| {
                let count = n.to_string();
                (
                    count.clone(),
                    t_args("tournaments.setup.bestOf", &[("count", &count)]),
                )
            })
            .collect(),
    )
}

fn elimination_label(index: usize, len: usize) -> String {
    match len - index {
        1 => t("tournaments.pools.roundFinal"),
        2 => t("tournaments.pools.roundSemi"),
        3 => t("tournaments.pools.roundQuarter"),
        _ => t_args(
            "tournaments.bracket.round",
            &[("round", &(index + 1).to_string())],
        ),
    }
}

fn add_rounds(fields: &mut Vec<Field>, prefix: &str, rounds: &[i32], elimination: bool) {
    for (i, best) in rounds.iter().enumerate() {
        fields.push(best_of(
            &format!("{prefix}-{i}"),
            if elimination {
                elimination_label(i, rounds.len())
            } else {
                t_args(
                    "tournaments.bracket.round",
                    &[("round", &(i + 1).to_string())],
                )
            },
            *best,
            &BEST_OF_CHOICES,
        ));
    }
}

fn setup(core: &Entity<crate::core::Core>, event: &Tourney) -> Dialog {
    let config = setup_config(event);
    let teams = event.teams.len();
    let needs_full = event.pick_opponents
        && event.divisions == 0
        && event.bracket_kind != BracketKind::Swiss
        && event.competition != Competition::FreeForAll
        && !is_full_bracket(teams);
    let mut fields = Vec::new();
    if needs_full {
        fields.push(Field::note(t_args(
            "tournaments.setup.pickNeedsFull",
            &[("teams", &teams.to_string())],
        )));
    }
    match &config {
        BracketConfig::FreeForAll => fields.push(Field::note(t("tournaments.setup.ffa"))),
        BracketConfig::Single {
            rounds,
            third_place,
        } => {
            fields.push(Field::note(t_args(
                "tournaments.setup.single",
                &[
                    ("teams", &teams.to_string()),
                    ("rounds", &rounds.len().to_string()),
                ],
            )));
            add_rounds(&mut fields, "round", rounds, true);
            if teams >= 4 && event.divisions <= 1 {
                fields.push(Field::check(
                    "third",
                    "tournaments.form.planThirdPlace",
                    *third_place,
                ));
            }
        }
        BracketConfig::Double {
            wb,
            lb,
            gf,
            lb_handicap,
        } => {
            fields.push(Field::note(t_args(
                "tournaments.setup.double",
                &[
                    ("teams", &teams.to_string()),
                    ("winners", &wb.len().to_string()),
                    ("losers", &lb.len().to_string()),
                ],
            )));
            fields.push(Field::note(t("tournaments.setup.winners")));
            add_rounds(&mut fields, "wb", wb, true);
            if !lb.is_empty() {
                fields.push(Field::note(t("tournaments.setup.losers")));
                add_rounds(&mut fields, "lb", lb, false);
            }
            fields.push(best_of(
                "gf",
                t("tournaments.bracket.grandFinal"),
                *gf,
                &BEST_OF_CHOICES,
            ));
            fields.push(Field::check(
                "handicap",
                "tournaments.setup.handicap",
                *lb_handicap,
            ));
        }
        BracketConfig::Swiss {
            rounds,
            best_of: bo,
            final_match,
            final_best_of,
            fast,
        } => {
            let cuts = event.swiss_cuts;
            let cut_rounds = cuts.rounds();
            fields.push(Field::note(t_args(
                if cut_rounds.is_some() {
                    "tournaments.setup.swissCuts"
                } else {
                    "tournaments.setup.swiss"
                },
                &[("teams", &teams.to_string())],
            )));
            if let Some(count) = cut_rounds {
                fields.push(Field::heading("tournaments.setup.format"));
                fields.push(Field::note(t_args(
                    match (cuts.wins > 0, cuts.losses > 0) {
                        (true, true) => "tournaments.swiss.cutBoth",
                        (true, false) => "tournaments.swiss.cutWins",
                        _ => "tournaments.swiss.cutLosses",
                    },
                    &[
                        ("wins", &cuts.wins.to_string()),
                        ("losses", &cuts.losses.to_string()),
                    ],
                )));
                fields.push(Field::note(t_count(
                    "tournaments.setup.atMostRounds",
                    i64::from(count),
                )));
                if event.deciding_best_of > 0 {
                    fields.push(Field::note(t_args(
                        "tournaments.setup.decidingBo",
                        &[("bo", &event.deciding_best_of.to_string())],
                    )));
                }
                let comfy =
                    2_usize.saturating_pow(cuts.wins.max(cuts.losses).saturating_add(1) as u32);
                if teams < comfy {
                    fields.push(Field::note(t_args(
                        "tournaments.setup.smallField",
                        &[("teams", &teams.to_string()), ("comfy", &comfy.to_string())],
                    )));
                }
                if teams > 0 && !teams.is_power_of_two() {
                    fields.push(Field::note(t_args(
                        "tournaments.setup.notPowerOfTwo",
                        &[
                            ("teams", &teams.to_string()),
                            ("wins", &cuts.wins.to_string()),
                        ],
                    )));
                }
                fields.push(Field::note(t_args(
                    "tournaments.setup.roundsFromCuts",
                    &[
                        ("wins", &cuts.wins.to_string()),
                        ("losses", &cuts.losses.to_string()),
                    ],
                )));
            } else {
                fields.push(Field::text(
                    "rounds",
                    "tournaments.setup.rounds",
                    if event.swiss_rounds > 0 {
                        event.swiss_rounds
                    } else {
                        *rounds
                    },
                ));
            }
            fields.push(best_of(
                "bo",
                t("tournaments.setup.eachMatch"),
                *bo,
                &[1, 3],
            ));
            if event.stage_two_plan.is_none() {
                fields.push(Field::check(
                    "final",
                    "tournaments.setup.swissFinal",
                    *final_match,
                ));
                fields.push(
                    best_of(
                        "final-bo",
                        t("tournaments.bracket.grandFinal"),
                        *final_best_of,
                        &BEST_OF_CHOICES,
                    )
                    .when(|v| v.flag("final")),
                );
            }
            fields.push(Field::check("fast", "tournaments.setup.fast", *fast));
            if let Some(stage) = event.stage_two_plan {
                fields.push(Field::heading("tournaments.setup.secondStage"));
                fields.push(Field::note(t_args(
                    if stage.double {
                        "tournaments.setup.stageTwoDouble"
                    } else {
                        "tournaments.setup.stageTwoSingle"
                    },
                    &[("count", &stage.cut_to.to_string())],
                )));
                if !stage.double && stage.third_place {
                    fields.push(Field::note(t("tournaments.setup.withThird")));
                }
                fields.push(Field::note(t("tournaments.setup.stageTwoBuilt")));
                if stage.cut_to as usize >= teams {
                    fields.push(Field::note(t_args(
                        "tournaments.setup.cutTooBig",
                        &[
                            ("cut", &stage.cut_to.to_string()),
                            ("teams", &teams.to_string()),
                        ],
                    )));
                }
            }
        }
    }
    let title = if matches!(config, BracketConfig::Swiss { .. }) {
        "tournaments.setup.titleSwiss"
    } else {
        "tournaments.setup.title"
    };
    let id = event.id.clone();
    let cuts = event.swiss_cuts.rounds();
    let cut_too_big = event
        .stage_two_plan
        .is_some_and(|plan| plan.cut_to as usize >= teams);
    Dialog::new(
        core,
        title,
        "tournaments.setup.generate",
        fields,
        move |v| {
            if needs_full || cut_too_big {
                return None;
            }
            let list = |prefix: &str, len: usize| {
                (0..len)
                    .map(|i| v.number(&format!("{prefix}-{i}")))
                    .collect::<Option<Vec<_>>>()
            };
            let cfg = match &config {
                BracketConfig::FreeForAll => BracketConfig::FreeForAll,
                BracketConfig::Single { rounds, .. } => BracketConfig::Single {
                    rounds: list("round", rounds.len())?,
                    third_place: v.flag("third"),
                },
                BracketConfig::Double { wb, lb, .. } => BracketConfig::Double {
                    wb: list("wb", wb.len())?,
                    lb: list("lb", lb.len())?,
                    gf: v.number("gf")?,
                    lb_handicap: v.flag("handicap"),
                },
                BracketConfig::Swiss { final_best_of, .. } => BracketConfig::Swiss {
                    rounds: cuts.or_else(|| v.number("rounds"))?.clamp(1, 15),
                    best_of: v.number("bo")?,
                    final_match: v.flag("final"),
                    final_best_of: v.number("final-bo").unwrap_or(*final_best_of),
                    fast: v.flag("fast"),
                },
            };
            cfg.is_submittable(teams as i32)
                .then(|| advance(&id, TourneyPhase::StartBracket, Some(cfg)))
        },
    )
}

fn setup_config(event: &Tourney) -> BracketConfig {
    let mut config = BracketConfig::of(event);
    let plan = event
        .plan
        .unwrap_or_else(|| MatchPlan::default_for(event.bracket_kind));
    let override_rounds = |rounds: &mut [i32], saved: &[Option<i32>], bases: &[i32]| {
        let count = rounds.len();
        for (index, round) in rounds.iter_mut().enumerate() {
            *round = saved
                .get(index)
                .copied()
                .flatten()
                .unwrap_or(bases[(count - index - 1).min(bases.len() - 1)]);
        }
    };
    match (&mut config, plan) {
        (
            BracketConfig::Single { rounds, .. },
            MatchPlan::Single {
                early,
                semi,
                final_bo,
                ..
            },
        ) => {
            override_rounds(rounds, &event.plan_lists.rounds, &[final_bo, semi, early]);
        }
        (
            BracketConfig::Double {
                wb,
                lb,
                gf,
                lb_handicap,
            },
            MatchPlan::Double {
                wb: winners,
                wb_final,
                lb: losers,
                lb_final,
                gf: grand_final,
                lb_handicap: handicap,
            },
        ) => {
            override_rounds(wb, &event.plan_lists.winners, &[wb_final, winners]);
            override_rounds(lb, &event.plan_lists.losers, &[lb_final, losers]);
            *gf = grand_final;
            *lb_handicap = handicap;
        }
        (
            BracketConfig::Swiss {
                best_of,
                final_match,
                final_best_of,
                fast,
                ..
            },
            MatchPlan::Swiss {
                best_of: held_best,
                final_match: held_final,
                final_best_of: held_final_best,
                fast: held_fast,
            },
        ) => {
            *best_of = held_best;
            *final_match = held_final;
            *final_best_of = held_final_best;
            *fast = held_fast;
        }
        _ => {}
    }
    config
}

fn playoffs(panel: &Manage<'_>, stage: &Playoffs) -> Div {
    let event = panel.event;
    let colors = panel.colors;
    let mut body = card("tournaments.playoffs.title", colors).child(muted(
        t(if stage.locked {
            "tournaments.playoffs.stateLocked"
        } else if stage.built {
            "tournaments.playoffs.stateBuilt"
        } else if stage.made {
            "tournaments.playoffs.statePicking"
        } else {
            "tournaments.playoffs.stateSwiss"
        }),
        colors,
    ));
    body = body.child(
        stack(colors)
            .gap(colors.space(1))
            .p(colors.space(3))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("md"))
            .child(
                muted(t("tournaments.playoffs.setUpAs").to_uppercase(), colors)
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(pick_option_text(stage.pick, event.swiss_cuts))
            .child(muted(tiebreak_text(event.swiss_tiebreak), colors)),
    );
    if !stage.locked {
        let core = panel.core.clone();
        let id = event.id.clone();
        let minutes = event.pick_minutes;
        let tiebreak = event.swiss_tiebreak;
        let (pick, made, count) = (stage.pick, stage.made, stage.cut_to);
        let cuts = event.swiss_cuts;
        body = body.child(actions(colors).child(panel.dialog_button(
            "tournaments.playoffs.title",
            move || {
                let choices = [
                    None,
                    Some(PickMode::Half),
                    Some(PickMode::Unbeaten),
                    Some(PickMode::Bottom),
                ]
                .into_iter()
                .map(|mode| {
                    (
                        mode.map_or("off", PickMode::as_wire).to_string(),
                        pick_option_text(mode, cuts),
                    )
                })
                .collect();
                let fields = vec![
                    Field::select(
                        "pick",
                        t("tournaments.playoffs.whenSwissEnds"),
                        pick.map_or("off", PickMode::as_wire),
                        choices,
                    ),
                    Field::options(
                        "tiebreak",
                        "tournaments.playoffs.tiebreak",
                        tiebreak.as_wire(),
                        TIEBREAKS,
                    )
                    .selected_with(|v| {
                        if v.text("pick") == "bottom" {
                            "beaten".into()
                        } else {
                            v.text("tiebreak").into()
                        }
                    })
                    .disable_when(|v| v.text("pick") == "bottom"),
                    Field::note(t("tournaments.playoffs.tiebreakHint")),
                    Field::text("minutes", "tournaments.playoffs.minutes", minutes)
                        .when(|v| v.text("pick") != "off"),
                    Field::note(t("tournaments.playoffs.minutesHint"))
                        .when(|v| v.text("pick") != "off"),
                    Field::note(String::new())
                        .label_with(move |v| pick_help_text(playoff_choices(v).0, count, cuts)),
                ];
                let id = id.clone();
                Dialog::new(
                    &core,
                    "tournaments.playoffs.title",
                    if made {
                        "tournaments.playoffs.saveRedo"
                    } else {
                        "tournaments.playoffs.save"
                    },
                    fields,
                    move |v| {
                        let (mode, break_tie) = playoff_choices(v);
                        let minutes = if mode.is_some() {
                            v.number("minutes").filter(|n| (0..=120).contains(n))?
                        } else {
                            0
                        };
                        let redo = made && (mode != pick || break_tie != tiebreak);
                        Some(admin(
                            id.clone(),
                            TourneyAdmin::PlayoffSetup {
                                pick: mode,
                                minutes,
                                tiebreak: break_tie,
                                redo,
                            },
                        ))
                    },
                )
                .confirm(move |v| {
                    let (mode, break_tie) = playoff_choices(v);
                    (made && (mode != pick || break_tie != tiebreak)).then(|| redo_question(mode))
                })
            },
        )));
        if stage.made {
            let change = TourneyAdmin::PlayoffSetup {
                pick: stage.pick,
                minutes: event.pick_minutes,
                tiebreak: event.swiss_tiebreak,
                redo: true,
            };
            body = body.child(actions(colors).child(panel.confirm(
                "tournaments.playoffs.redo",
                redo_question(stage.pick),
                panel.admin(change),
                false,
            )));
        }
        if let Some(last) = event
            .picks
            .as_ref()
            .filter(|p| p.stage_two)
            .and_then(|p| p.log.last())
        {
            body = body.child(actions(colors).child(panel.confirm(
                "tournaments.picks.undo",
                t_args(
                    "tournaments.playoffs.undoConfirm",
                    &[
                        ("by", &team_name(event, &last.by)),
                        ("target", &team_name(event, &last.target)),
                    ],
                ),
                panel.admin(TourneyAdmin::UndoPickOpponent),
                false,
            )));
        }
    }
    if !stage.double && stage.cut_to >= 4 {
        let third = event.third_place_match();
        let played = third.is_some_and(TourneyMatch::has_started);
        let enabled = stage.third_place || third.is_some();
        let note = if played {
            "tournaments.playoffs.thirdStarted"
        } else if third.is_some() {
            "tournaments.playoffs.thirdOnBracket"
        } else if stage.built {
            "tournaments.playoffs.thirdAddNow"
        } else {
            "tournaments.playoffs.thirdWhenBuilt"
        };
        body = body
            .child(
                actions(colors).child(
                    panel
                        .write(
                            "tournaments.playoffs.third",
                            panel.admin(TourneyAdmin::ThirdPlace { on: !enabled }),
                        )
                        .toggled(enabled)
                        .disabled(panel.busy() || played),
                ),
            )
            .child(muted(t(note), colors));
    }
    body
}

fn playoff_choices(v: &Values) -> (Option<PickMode>, SwissTiebreak) {
    let pick = (v.text("pick") != "off").then(|| PickMode::from_wire(v.text("pick")));
    let tiebreak = if pick == Some(PickMode::Bottom) {
        SwissTiebreak::Beaten
    } else {
        SwissTiebreak::from_wire(v.text("tiebreak"))
    };
    (pick, tiebreak)
}

fn redo_question(pick: Option<PickMode>) -> String {
    let what = t(match pick {
        None => "tournaments.playoffs.redoSeeded",
        Some(PickMode::Unbeaten) => "tournaments.playoffs.redoPicksDrawn",
        Some(_) => "tournaments.playoffs.redoPicks",
    });
    t_args("tournaments.playoffs.redoConfirm", &[("what", &what)])
}

pub(super) const TIEBREAKS: &[(&str, &str)] = &[
    ("gd", "tournaments.playoffs.tiebreakGdOption"),
    ("beaten", "tournaments.playoffs.tiebreakBeatenOption"),
];

fn tiebreak_text(tiebreak: SwissTiebreak) -> String {
    t(if tiebreak == SwissTiebreak::Beaten {
        "tournaments.playoffs.tiebreakBeaten"
    } else {
        "tournaments.playoffs.tiebreakGd"
    })
}

fn pick_option_text(mode: Option<PickMode>, cuts: SwissCuts) -> String {
    let record = if cuts.wins > 0 {
        format!("{}-0", cuts.wins)
    } else {
        t("tournaments.playoffs.noLosses")
    };
    match mode {
        None => t("tournaments.playoffs.pickOff"),
        Some(PickMode::Half) => t("tournaments.playoffs.pickHalf"),
        Some(PickMode::Unbeaten) => {
            t_args("tournaments.playoffs.pickUnbeaten", &[("record", &record)])
        }
        Some(PickMode::Bottom) => t_args(
            "tournaments.playoffs.pickBottom",
            &[("record", &record), ("lowest", &lowest_through(cuts))],
        ),
    }
}

fn lowest_through(cuts: SwissCuts) -> String {
    if cuts.wins > 0 && cuts.losses > 0 {
        format!("{}-{}", cuts.wins, cuts.losses - 1)
    } else {
        t("tournaments.playoffs.lowestThrough")
    }
}

fn pick_help_text(mode: Option<PickMode>, count: i32, cuts: SwissCuts) -> String {
    let mut help = match mode {
        None => t("tournaments.playoffs.helpOff"),
        Some(PickMode::Half) => t_args(
            "tournaments.playoffs.helpHalf",
            &[
                ("top", &(count / 2).to_string()),
                ("from", &(count / 2 + 1).to_string()),
                ("to", &count.to_string()),
            ],
        ),
        Some(PickMode::Unbeaten) => t("tournaments.playoffs.helpUnbeaten"),
        Some(PickMode::Bottom) => t_args(
            "tournaments.playoffs.helpBottom",
            &[("lowest", &lowest_through(cuts))],
        ),
    };
    if mode.is_some() && !is_full_bracket(count.max(0) as usize) {
        help.push(' ');
        help.push_str(&t_args(
            "tournaments.playoffs.notFull",
            &[("count", &count.to_string())],
        ));
    }
    help
}

fn ending_early(panel: &Manage<'_>) -> Option<Div> {
    let event = panel.event;
    let colors = panel.colors;
    if event.may_reopen_early() {
        let ended = event.early_finish.as_ref()?;
        return Some(
            card("tournaments.endEarly.endedTitle", colors)
                .child(muted(
                    t_args(
                        if ended.automatic {
                            "tournaments.endEarly.stoppedAuto"
                        } else {
                            "tournaments.endEarly.stoppedBy"
                        },
                        &[
                            ("count", &ended.alive.to_string()),
                            ("names", &ended.names.join(", ")),
                            ("name", &ended.by),
                        ],
                    ),
                    colors,
                ))
                .child(actions(colors).child(panel.confirm(
                    "tournaments.endEarly.reopen",
                    t("tournaments.endEarly.reopenConfirm"),
                    panel.admin(TourneyAdmin::ReopenEarly),
                    false,
                ))),
        );
    }
    if !event.may_end_early() {
        return None;
    }
    let survivors = event.survivors.as_ref()?;
    let count = survivors.alive();
    let teams = event.teams.len() as i32;
    let live = event
        .matches
        .iter()
        .filter(|m| m.status == MatchStatus::Live)
        .count() as i32;
    let mut finish = t_args(
        "tournaments.endEarly.finishConfirm",
        &[("name", &event.name), ("count", &count.to_string())],
    );
    if live > 0 {
        finish.push_str(&format!(
            "\n\n{}",
            t_count("tournaments.endEarly.finishLive", i64::from(live))
        ));
    }
    let id = event.id.clone();
    let core = panel.core.clone();
    let stop = event.stop_at_alive;
    let names = |ids: &[String]| {
        if ids.is_empty() {
            t("tournaments.endEarly.nobody")
        } else {
            ids.iter()
                .map(|id| team_name(event, id))
                .collect::<Vec<_>>()
                .join(", ")
        }
    };
    Some(
        card("tournaments.endEarly.title", colors)
            .child(muted(t("tournaments.endEarly.hint"), colors))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t_count("tournaments.endEarly.standing", i64::from(count))),
            )
            .child(muted(
                t_args(
                    "tournaments.endEarly.winnersSide",
                    &[("names", &names(&survivors.winners))],
                ),
                colors,
            ))
            .when(event.bracket_kind == BracketKind::Double, |body| {
                body.child(muted(
                    t_args(
                        "tournaments.endEarly.losersSide",
                        &[("names", &names(&survivors.losers))],
                    ),
                    colors,
                ))
            })
            .when(stop > 0, |body| {
                body.child(muted(
                    t_args(
                        "tournaments.endEarly.declared",
                        &[
                            ("count", &stop.to_string()),
                            ("left", &(count - stop).max(0).to_string()),
                        ],
                    ),
                    colors,
                ))
            })
            .child(
                actions(colors)
                    .child(panel.dialog_button(
                        if stop > 0 {
                            "tournaments.endEarly.update"
                        } else {
                            "tournaments.endEarly.set"
                        },
                        move || {
                            let id = id.clone();
                            Dialog::new(
                                &core,
                                "tournaments.endEarly.auto",
                                "tournaments.form.save",
                                vec![
                                    Field::text(
                                        "alive",
                                        "tournaments.endEarly.stopWhen",
                                        if stop > 0 {
                                            stop
                                        } else {
                                            (teams - 1).clamp(2, 4)
                                        },
                                    ),
                                    Field::note(t_args(
                                        "tournaments.endEarly.range",
                                        &[("teams", &teams.to_string())],
                                    )),
                                ],
                                move |v| {
                                    let alive =
                                        v.number("alive").filter(|n| *n >= 2 && *n < teams)?;
                                    Some(admin(id.clone(), TourneyAdmin::StopAt { alive }))
                                },
                            )
                            .confirm(move |v: &Values| {
                                v.number("alive").filter(|alive| *alive >= count).map(|_| {
                                    t_count("tournaments.endEarly.endsNow", i64::from(count))
                                })
                            })
                        },
                    ))
                    .when(stop > 0, |row| {
                        row.child(panel.confirm(
                            "tournaments.endEarly.clear",
                            t("tournaments.endEarly.clearConfirm"),
                            panel.admin(TourneyAdmin::StopAt { alive: 0 }),
                            false,
                        ))
                    })
                    .child(panel.confirm(
                        "tournaments.endEarly.finish",
                        finish,
                        panel.admin(TourneyAdmin::FinishEarly),
                        true,
                    )),
            ),
    )
}
