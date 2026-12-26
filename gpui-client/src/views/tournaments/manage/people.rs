use faf_domain::state::tourney::*;
use gpui_kit::component::{Disableable, Selectable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args};
use crate::theme::tokens;

use super::form::{load_status, Dialog, Field, Form, Values};
use super::{actions, admin, button, card, muted, row, stack, Manage};

pub(super) fn account_field() -> Field {
    Field::text("account-query", "tournaments.organisers.fafName", "")
}

pub(super) fn account(v: &Values) -> Option<(i32, String)> {
    (v.text("account-query").trim() == v.text("picked-query")).then_some(())?;
    Some((v.number("faf-id")?, v.text("faf-name").to_string()))
}

pub(super) fn account_picker(form: &Form, _: &mut Window, cx: &mut Context<Form>) -> Div {
    let core = form.core.clone();
    let colors = tokens(cx).clone();
    let query = form.values.text("account-query").trim().to_string();
    let result = core.read(cx).read(|state| {
        state
            .tourney
            .account_search
            .is_current(&query)
            .then(|| state.tourney.account_search.clone())
    });
    let busy = form.busy(cx);
    let loading = result
        .as_ref()
        .is_some_and(|search| matches!(search.status, TourneyLoadStatus::Loading));
    let mut body = stack(&colors).child(
        actions(&colors).child(
            button(
                "organiser-search-accounts",
                t("designSystem.searchPanel.search"),
            )
            .disabled(busy || query.chars().count() < 2 || loading)
            .on_click({
                let query = query.clone();
                move |_, _, cx| {
                    core.read(cx).dispatch(TourneyRead::SearchAccounts {
                        query: query.clone(),
                    })
                }
            }),
        ),
    );
    if let Some(result) = result {
        let selected = account(&form.values).map(|(id, _)| id);
        body = body
            .children(load_status(&result.status, &colors))
            .when(
                result.matches.is_empty() && matches!(result.status, TourneyLoadStatus::Ready),
                |body| body.child(muted(t("tournaments.admin.noAccountFound"), &colors)),
            )
            .children(result.matches.into_iter().map(|player| {
                let query = query.clone();
                button(
                    ("organiser-account", player.id as usize),
                    player.login.clone(),
                )
                .selected(selected == Some(player.id))
                .toggled(selected == Some(player.id))
                .disabled(busy)
                .on_click(cx.listener(move |form, _, _, cx| {
                    form.set("faf-id", player.id.to_string(), cx);
                    form.set("faf-name", player.login.clone(), cx);
                    form.set("picked-query", query.clone(), cx);
                }))
            }));
    }
    body
}

pub(super) fn organisers(panel: &Manage<'_>) -> Div {
    let event = panel.event;
    let colors = panel.colors;
    let id = &event.id;
    stack(colors)
        .child(
            card("tournaments.manage.organisers", colors)
                .children(event.organiser_accounts.iter().map(|person| {
                    let mine = Some(person.faf_id) == event.viewer.faf_id;
                    row(colors, person.name.clone())
                        .id(("manage-organiser", person.faf_id as usize))
                        .child(
                            panel
                                .write(
                                    "tournaments.organisers.hidden",
                                    TourneyWrite::SetOrganiserVisibility {
                                        tournament_id: id.clone(),
                                        faf_id: person.faf_id,
                                        hidden: !person.hidden,
                                    },
                                )
                                .selected(person.hidden)
                                .toggled(person.hidden),
                        )
                        .when(event.may_remove_organiser(person.faf_id), |row| {
                            row.child(panel.confirm(
                                if mine {
                                    "tournaments.organisers.leave"
                                } else {
                                    "tournaments.organisers.remove"
                                },
                                if mine {
                                    t("tournaments.organisers.leaveConfirm")
                                } else {
                                    t_args(
                                        "tournaments.organisers.removeConfirm",
                                        &[("name", &person.name)],
                                    )
                                },
                                panel.admin(TourneyAdmin::RemoveOrganiser {
                                    faf_id: person.faf_id,
                                }),
                                false,
                            ))
                        })
                }))
                .when(event.organiser_accounts.len() == 1, |node| {
                    node.child(muted(t("tournaments.organisers.lastOne"), colors))
                })
                .child(
                    actions(colors)
                        .children(
                            event
                                .viewer
                                .faf_id
                                .filter(|id| {
                                    !event
                                        .organiser_accounts
                                        .iter()
                                        .any(|person| person.faf_id == *id)
                                })
                                .map(|faf_id| {
                                    panel
                                        .write(
                                            "tournaments.organisers.addMyself",
                                            TourneyWrite::AddOrganiser {
                                                tournament_id: id.clone(),
                                                faf_id,
                                                name: event.viewer.faf_name.clone(),
                                            },
                                        )
                                        .tooltip(t("tournaments.organisers.addMyselfHint"))
                                }),
                        )
                        .child(add_staff(panel, false)),
                ),
        )
        .child(
            card("tournaments.casters.heading", colors)
                .child(muted(t("tournaments.casters.hint"), colors))
                .children(event.casters.iter().map(|caster| {
                    row(colors, caster.name.clone())
                        .id(("manage-caster", caster.faf_id as usize))
                        .child(panel.write(
                            "tournaments.casters.remove",
                            TourneyWrite::SetCaster {
                                tournament_id: id.clone(),
                                faf_id: caster.faf_id,
                                name: caster.name.clone(),
                                casting: false,
                            },
                        ))
                }))
                .child(actions(colors).child(add_staff(panel, true))),
        )
}

fn add_staff(panel: &Manage<'_>, caster: bool) -> crate::controls::Button {
    let key = if caster {
        "tournaments.casters.add"
    } else {
        "tournaments.organisers.add"
    };
    let core = panel.core.clone();
    let tournament_id = panel.event.id.clone();
    panel.dialog_button(key, move || {
        let tournament_id = tournament_id.clone();
        Dialog::new(&core, key, key, vec![account_field()], move |v| {
            let (faf_id, name) = account(v)?;
            Some(if caster {
                TourneyWrite::SetCaster {
                    tournament_id: tournament_id.clone(),
                    faf_id,
                    name,
                    casting: true,
                }
            } else {
                TourneyWrite::AddOrganiser {
                    tournament_id: tournament_id.clone(),
                    faf_id,
                    name,
                }
            })
        })
        .extra_below("account-query", account_picker)
    })
}

pub(super) fn bans(panel: &Manage<'_>) -> Div {
    let colors = panel.colors;
    let tournament_id = panel.event.id.clone();
    let core = panel.core.clone();
    card("tournaments.manage.bans", colors)
        .child(muted(t("tournaments.bans.hint"), colors))
        .when(panel.event.bans.is_empty(), |card| {
            card.child(muted(t("tournaments.bans.none"), colors))
        })
        .children(panel.event.bans.iter().map(|ban| {
            let until = if ban.expired {
                t("tournaments.bans.expired")
            } else {
                ban.expires.map_or_else(
                    || t("tournaments.bans.noExpiry"),
                    |at| {
                        t_args(
                            "tournaments.bans.until",
                            &[("day", &crate::datetime::date(i64::from(at)))],
                        )
                    },
                )
            };
            div()
                .id(("organiser-ban", ban.faf_id as usize))
                .child(
                    row(colors, ban.name.clone())
                        .child(muted(until, colors))
                        .child(panel.write(
                            "tournaments.bans.lift",
                            panel.admin(TourneyAdmin::Unban { faf_id: ban.faf_id }),
                        )),
                )
                .when(!ban.reason.is_empty(), |node| {
                    node.child(muted(ban.reason.clone(), colors))
                })
                .when(!ban.by.is_empty(), |node| {
                    node.child(muted(
                        t_args("tournaments.bans.by", &[("name", &ban.by)]),
                        colors,
                    ))
                })
        }))
        .child(
            actions(colors).child(panel.dialog_button("tournaments.bans.add", move || {
                let id = tournament_id.clone();
                Dialog::new(
                    &core,
                    "tournaments.bans.add",
                    "tournaments.bans.banOnly",
                    vec![
                        account_field(),
                        Field::text("reason", "tournaments.bans.reason", ""),
                        Field::day("expires", "tournaments.bans.expires"),
                        Field::note(t("tournaments.bans.expiresHint")),
                    ],
                    move |v| {
                        let (faf_id, name) = account(v)?;
                        let reason = ban_reason(v)?;
                        Some(admin(
                            id.clone(),
                            TourneyAdmin::Ban {
                                faf_id,
                                name,
                                reason,
                                expires: v.day("expires")?,
                            },
                        ))
                    },
                )
                .saving_label("tournaments.bans.banning")
                .extra_below("account-query", account_picker)
            })),
        )
}

pub(super) fn ban_reason(v: &Values) -> Option<String> {
    let reason = v.text("reason").trim();
    (reason.encode_utf16().count() <= 300).then(|| reason.to_string())
}

pub(super) fn chat(panel: &Manage<'_>) -> Div {
    let colors = panel.colors;
    card("tournaments.manage.mutes", colors).children(panel.event.chat_mutes.iter().map(|user| {
        row(colors, user.name.clone())
            .id(("organiser-mute", user.faf_id as usize))
            .child(panel.write(
                "tournaments.manage.unmute",
                TourneyWrite::MuteChat {
                    tournament_id: panel.event.id.clone(),
                    faf_id: user.faf_id,
                    name: user.name.clone(),
                    muted: false,
                },
            ))
    }))
}

pub(super) fn series(panel: &Manage<'_>) -> Div {
    let event = panel.event;
    let colors = panel.colors;
    let core = panel.core.clone();
    let id = event.id.clone();
    let mut series = super::settings::series_choices(&panel.state.series);
    series[0].1 = t("tournaments.series.none");
    let current = event.series_id.clone().unwrap_or_default();
    let base = card("tournaments.series.heading", colors)
        .child(muted(t("tournaments.series.hint"), colors))
        .child(muted(
            if event.series_name.is_empty() {
                t("tournaments.series.none")
            } else {
                event.series_name.clone()
            },
            colors,
        ))
        .children(load_status(&panel.state.series_status, colors))
        .when(event.may_edit_series(), |body| {
            body.child(
                actions(colors)
                    .child(panel.dialog_button("tournaments.form.series", move || {
                        let id = id.clone();
                        Dialog::new(
                            &core,
                            "tournaments.form.series",
                            "tournaments.form.save",
                            vec![Field::select(
                                "series",
                                t("tournaments.series.pick"),
                                &current,
                                series.clone(),
                            )],
                            move |v| {
                                let series_id = (!v.text("series").is_empty())
                                    .then(|| v.text("series").to_owned());
                                Some(TourneyWrite::SetSeries {
                                    tournament_id: id.clone(),
                                    series_id,
                                })
                            },
                        )
                    }))
                    .child(panel.dialog_button("tournaments.series.create", {
                        let core = panel.core.clone();
                        move || {
                            Dialog::new(
                                &core,
                                "tournaments.series.create",
                                "tournaments.series.save",
                                vec![
                                    Field::text("name", "tournaments.series.name", "")
                                        .placeholder("tournaments.series.namePlaceholder"),
                                    Field::text(
                                        "description",
                                        "tournaments.series.description",
                                        "",
                                    ),
                                    Field::select(
                                        "colour",
                                        t("tournaments.series.colour"),
                                        "amber",
                                        SeriesColour::ALL
                                            .into_iter()
                                            .map(|colour| {
                                                let value = colour.as_wire();
                                                (
                                                    value.to_string(),
                                                    t(&format!(
                                                        "tournaments.series.colour.{value}"
                                                    )),
                                                )
                                            })
                                            .collect(),
                                    ),
                                ],
                                move |v| {
                                    let draft = SeriesDraft {
                                        name: v.text("name").trim().to_string(),
                                        description: v.text("description").to_string(),
                                        colour: SeriesColour::from_wire(v.text("colour")),
                                        ..Default::default()
                                    };
                                    draft
                                        .is_submittable()
                                        .then_some(TourneyWrite::SaveSeries { draft })
                                },
                            )
                            .cancel_label("tournaments.series.cancel")
                        }
                    })),
            )
        });
    let qualifiers = card("tournaments.qualifiers.heading", colors)
        .child(muted(t("tournaments.qualifiers.hint"), colors))
        .children(event.qualifiers.iter().map(|qualifier| {
            let rule = match qualifier.rule.kind {
                QualifierKind::Top => "tournaments.qualifiers.ruleTop",
                QualifierKind::Points => "tournaments.qualifiers.rulePoints",
            };
            let details = t_args(
                rule,
                &[
                    ("n", &qualifier.rule.n.to_string()),
                    ("count", &qualifier.rule.n.to_string()),
                ],
            );
            let applied = if let Some(at) = qualifier.applied {
                t_args(
                    "tournaments.qualifiers.applied",
                    &[
                        ("when", &crate::datetime::date(i64::from(at))),
                        (
                            "who",
                            &if qualifier.qualified.is_empty() {
                                t("tournaments.qualifiers.nobody")
                            } else {
                                qualifier.qualified.join(", ")
                            },
                        ),
                    ],
                )
            } else {
                t("tournaments.qualifiers.waiting")
            };
            let id = event.id.clone();
            let core = panel.core.clone();
            let held = qualifier.clone();
            div()
                .id(SharedString::from(format!("qualifier-{}", qualifier.id)))
                .child(
                    row(colors, qualifier.name.clone())
                        .child(muted(details, colors))
                        .child(
                            panel.dialog_button("tournaments.qualifiers.seedFrom", move || {
                                let id = id.clone();
                                let link_id = held.id.clone();
                                Dialog::new(
                                    &core,
                                    "tournaments.qualifiers.seedFrom",
                                    "tournaments.qualifiers.seedSave",
                                    vec![
                                        Field::text(
                                            "seed",
                                            "tournaments.qualifiers.seedBlock",
                                            held.seed_from,
                                        ),
                                        Field::note(t("tournaments.qualifiers.seedNormal")),
                                    ],
                                    move |v| {
                                        let seed_from = v.number("seed").filter(|value| {
                                            (0..=128).contains(value) && *value != held.seed_from
                                        })?;
                                        Some(admin(
                                            id.clone(),
                                            TourneyAdmin::QualifierSeed {
                                                link_id: link_id.clone(),
                                                seed_from,
                                            },
                                        ))
                                    },
                                )
                            }),
                        )
                        .child(panel.write(
                            "tournaments.qualifiers.remove",
                            TourneyWrite::RemoveQualifier {
                                tournament_id: event.id.clone(),
                                link_id: qualifier.id.clone(),
                            },
                        )),
                )
                .child(muted(applied, colors))
                .when(!qualifier.unreachable.is_empty(), |entry| {
                    entry.child(muted(
                        t_args(
                            "tournaments.qualifiers.unreachable",
                            &[("who", &qualifier.unreachable.join(", "))],
                        ),
                        colors,
                    ))
                })
        }));
    let candidates: Vec<_> = panel
        .state
        .events
        .iter()
        .filter(|candidate| {
            event
                .qualifier_rejection(candidate, QualifierRule::default())
                .is_none()
        })
        .map(|candidate| {
            (
                candidate.id.clone(),
                candidate.name.clone(),
                QualifierKind::Points.suits(candidate.competition, candidate.bracket_kind),
            )
        })
        .collect();
    let qualifiers = qualifiers.when(!candidates.is_empty() && event.may_edit_series(), |body| {
        let id = event.id.clone();
        let core = panel.core.clone();
        body.child(actions(colors).child(panel.dialog_button(
            "tournaments.qualifiers.add",
            move || {
                let id = id.clone();
                let available = candidates.clone();
                let show_points = candidates.clone();
                let choices = std::iter::once((String::new(), t("tournaments.qualifiers.pick")))
                    .chain(
                        candidates
                            .iter()
                            .map(|(id, name, _)| (id.clone(), name.clone())),
                    )
                    .collect();
                Dialog::new(
                    &core,
                    "tournaments.qualifiers.heading",
                    "tournaments.qualifiers.add",
                    vec![
                        Field::select("event", t("tournaments.qualifiers.event"), "", choices),
                        Field::options(
                            "rule",
                            "tournaments.qualifiers.rule",
                            "top",
                            &[
                                ("top", "tournaments.qualifiers.kindTop"),
                                ("points", "tournaments.qualifiers.kindPoints"),
                            ],
                        )
                        .when(move |v| {
                            show_points
                                .iter()
                                .any(|(id, _, points)| id == v.text("event") && *points)
                        }),
                        Field::text("cutoff", "tournaments.qualifiers.cutoff", 4),
                    ],
                    move |v| {
                        let (qualifier_id, _, points) =
                            available.iter().find(|(id, _, _)| id == v.text("event"))?;
                        let n = v.number("cutoff").filter(|n| *n > 0)?;
                        let kind = if *points {
                            QualifierKind::from_wire(v.text("rule"))
                        } else {
                            QualifierKind::Top
                        };
                        Some(TourneyWrite::AddQualifier {
                            tournament_id: id.clone(),
                            qualifier_id: qualifier_id.clone(),
                            rule: QualifierRule { kind, n },
                        })
                    },
                )
                .extra(|form, _, cx| {
                    let refused = form.values.number("cutoff").is_some_and(|n| n < 1);
                    div().when(refused, |note| {
                        note.text_color(tokens(cx).color("error-text"))
                            .child(t("tournaments.qualifiers.rejection.cutoffTooLow"))
                    })
                })
            },
        )))
    });
    stack(colors).child(base).child(qualifiers)
}
