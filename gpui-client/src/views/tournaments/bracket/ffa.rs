use std::collections::BTreeMap;

use crate::checkbox::CheckboxText;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;

use super::*;

pub(super) fn render(event: &Tourney, state: &TourneyState, d: &DetailContext<'_>) -> Div {
    let colors = d.colors;
    let mut rounds = BTreeMap::<_, Vec<_>>::new();
    for entry in event
        .matches
        .iter()
        .filter(|entry| entry.bracket == BracketSide::FreeForAll)
    {
        rounds.entry(entry.round).or_default().push(entry);
    }
    let mut body = stack(colors)
        .id("ffa-rounds")
        .role(Role::Group)
        .aria_label(t("tournaments.bracket.freeForAll"));
    if rounds.is_empty() {
        return div().child(body.child(muted(t("tournaments.bracket.notDrawn"), colors)));
    }
    let matches: usize = rounds.values().map(Vec::len).sum();
    body = body.child(
        muted(
            format!(
                "{} · {}",
                t_count("tournaments.bracket.roundCount", rounds.len() as i64),
                t_count("tournaments.bracket.matchCount", matches as i64)
            ),
            colors,
        )
        .text_size(px(12.)),
    );
    let organiser = event.viewer.organiser && !d.display.player_view;
    let width = px(264.);
    div().child(
        body.child(
            div()
                .id("ffa-round-board")
                .w(width * rounds.len() as f32 + px(2.))
                .max_w_full()
                .rounded(colors.radius("lg"))
                .border_1()
                .border_color(colors.border)
                .bg(colors.bg)
                .overflow_x_scrollbar()
                .child(div().flex().children(rounds.into_iter().enumerate().map(
                    |(index, (round, mut lobbies))| {
                        lobbies.sort_by_key(|entry| entry.index);
                        let title = numbered("tournaments.bracket.round", "round", round);
                        let best_of = lobbies[0].best_of;
                        stack(colors)
                            .w(width)
                            .flex_none()
                            .when(index % 2 == 1, |column| {
                                column.bg(colors.surface_raised.opacity(0.40))
                            })
                            .child(
                                actions(colors)
                                    .min_h(px(44.))
                                    .px(px(14.))
                                    .border_b_1()
                                    .border_color(colors.border)
                                    .child(
                                        heading(
                                            ("ffa-round", round as usize),
                                            title.to_uppercase(),
                                        )
                                        .text_size(px(11.)),
                                    )
                                    .child(
                                        muted(
                                            numbered(
                                                "tournaments.matches.bestOf",
                                                "count",
                                                best_of,
                                            ),
                                            colors,
                                        )
                                        .text_size(px(11.)),
                                    )
                                    .child(pools::round_tools(
                                        event,
                                        (BracketSide::FreeForAll, round),
                                        &title,
                                        best_of,
                                        state,
                                        d,
                                        organiser,
                                    )),
                            )
                            .child(
                                stack(colors).px(px(14.)).pb(px(14.)).gap(px(22.)).children(
                                    lobbies
                                        .into_iter()
                                        .map(|entry| lobby(event, entry, state, d)),
                                ),
                            )
                    },
                ))),
        ),
    )
}

fn lobby(
    event: &Tourney,
    entry: &TourneyMatch,
    state: &TourneyState,
    d: &DetailContext<'_>,
) -> Stateful<Div> {
    let colors = d.colors;
    let title = t_args(
        "tournaments.ffa.lobby",
        &[
            ("round", &entry.round.to_string()),
            ("index", &(entry.index + 1).to_string()),
        ],
    );
    let masked = d.display.masked(entry);
    let mut body = panel(colors)
        .id((
            ElementId::from("ffa-lobby"),
            SharedString::from(entry.id.clone()),
        ))
        .child(
            actions(colors)
                .justify_between()
                .child(muted(title.clone(), colors).text_size(px(12.)))
                .when(entry.is_final, |row| {
                    row.child(muted(t("tournaments.ffa.final"), colors))
                }),
        );
    for id in &entry.entrants {
        // The web's `nameOf`: a solo entrant with a loaded FAF profile is the
        // player chip, rating included.
        let solo = (event.team_size == 1)
            .then(|| event.team(id))
            .flatten()
            .and_then(|team| event.members(team).into_iter().next());
        let name: AnyElement = match solo {
            Some(player) => match state.profile_of(player) {
                Some(profile) => {
                    shared::player_chip(profile, Some(&player.name), colors).into_any_element()
                }
                None => player.name.clone().into_any_element(),
            },
            None => name_of(event, Some(id)).into_any_element(),
        };
        let points = (!masked)
            .then(|| entry.points.iter().find(|points| points.team_id == *id))
            .flatten();
        let advanced = !masked && entry.winners.contains(id);
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap(colors.space(2))
                .text_size(colors.font_size)
                .child(
                    div()
                        .flex_1()
                        .when(advanced, |cell| cell.font_weight(FontWeight::SEMIBOLD))
                        .child(name),
                )
                .children(points.map(|points| div().child(points.points.to_string())))
                .when(advanced, |row| {
                    row.child(muted(t("tournaments.ffa.through"), colors))
                }),
        );
    }
    if let Some(replay) = (!masked)
        .then(|| {
            let ids = entry
                .replay_ids
                .iter()
                .chain(&entry.draw_replay_ids)
                .enumerate()
                .filter_map(|(i, id)| elimination::replay_uid(id).map(|uid| (i + 1, uid)))
                .collect::<Vec<_>>();
            elimination::replay_menu(&ids, d.display.streamer, d.core)
        })
        .flatten()
    {
        body = body.child(actions(colors).child(replay));
    }
    if !masked && !d.display.player_view && event.may_report_ffa(entry) {
        let core = d.core.clone();
        let event_id = event.id.clone();
        let entry = entry.clone();
        body = body.child(
            actions(colors).child(
                button(
                    "ffa-report",
                    t(if entry.status == MatchStatus::Done {
                        "tournaments.ffa.correct"
                    } else {
                        "tournaments.ffa.report"
                    }),
                )
                .w_full()
                .disabled(!ready_write(state))
                .on_click(move |_, window, cx| {
                    open_report(
                        core.clone(),
                        event_id.clone(),
                        entry.id.clone(),
                        title.clone(),
                        window,
                        cx,
                    )
                }),
            ),
        );
    }
    body
}

fn open_report(
    core: Entity<Core>,
    event_id: String,
    match_id: String,
    title: String,
    window: &mut Window,
    cx: &mut App,
) {
    let data = core.read(cx).read(|state| {
        let event = state
            .tourney
            .open_event()
            .filter(|event| event.id == event_id)?;
        let entry = event
            .matches
            .iter()
            .find(|entry| entry.id == match_id && event.may_report_ffa(entry))?;
        let entrants = entry
            .entrants
            .iter()
            .map(|id| {
                (
                    id.clone(),
                    name_of(event, Some(id)),
                    entry
                        .points
                        .iter()
                        .find(|p| p.team_id == *id)
                        .map(|p| p.points),
                )
            })
            .collect::<Vec<_>>();
        Some((entrants, event.ffa_is_scored(entry), entry.winners.clone()))
    });
    let Some((entrants, scored, winners)) = data else {
        return;
    };
    let form = cx.new(|cx| {
        let mut subscriptions =
            vec![
                cx.subscribe(&core, |_, _, change: &crate::core::StateChanged, cx| {
                    if change.touches(crate::core::Slice::Tourney) {
                        cx.notify();
                    }
                }),
            ];
        let entrants = entrants
            .into_iter()
            .map(|(id, name, points)| {
                let input = scored.then(|| {
                    let input = cx.new(|cx| {
                        InputState::new(window, cx)
                            .default_value(points.map_or_else(String::new, |n| n.to_string()))
                    });
                    subscriptions
                        .push(cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()));
                    input
                });
                (id, name, input)
            })
            .collect();
        FfaEditor {
            core,
            event_id,
            match_id,
            entrants,
            scored,
            winners,
            _subscriptions: subscriptions,
        }
    });
    window.open_dialog(cx, move |dialog, window, _| {
        dialog
            .title(title.clone())
            .width(px(500.).min(window.viewport_size().width - px(32.)))
            .child(form.clone())
    });
}

struct FfaEditor {
    core: Entity<Core>,
    event_id: String,
    match_id: String,
    entrants: Vec<(String, String, Option<Entity<InputState>>)>,
    scored: bool,
    winners: Vec<String>,
    _subscriptions: Vec<Subscription>,
}

impl FfaEditor {
    fn report(&self, cx: &App) -> (i32, Option<FfaReport>) {
        let points = self
            .entrants
            .iter()
            .filter_map(|(id, _, input)| {
                let points = input.as_ref()?.read(cx).value().trim().parse().ok()?;
                Some(TeamPoints {
                    team_id: id.clone(),
                    points,
                })
            })
            .collect();
        let report = FfaReport {
            match_id: self.match_id.clone(),
            winners: if self.scored {
                Vec::new()
            } else {
                self.winners.clone()
            },
            points,
        };
        self.core.read(cx).read(|state| {
            let s = &state.tourney;
            let Some(event) = s.open_event().filter(|event| event.id == self.event_id) else {
                return (0, None);
            };
            let Some(entry) = event.matches.iter().find(|entry| entry.id == self.match_id) else {
                return (0, None);
            };
            let needed = event.ffa_winners_needed(entry);
            let valid = ready_write(s)
                && event.may_report_ffa(entry)
                && event.ffa_is_scored(entry) == self.scored
                && report.is_submittable(entry, self.scored, needed);
            (needed, valid.then_some(report))
        })
    }
}

impl Render for FfaEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = crate::theme::tokens(cx);
        let (needed, report) = self.report(cx);
        let entity = cx.entity();
        let rows = stack(colors).children(self.entrants.iter().enumerate().map(
            |(index, (id, name, input))| {
                actions(colors)
                    .when_some(input.as_ref(), |row, input| {
                        row.child(div().flex_1().child(name.clone())).child(
                            div()
                                .w(px(96.))
                                .child(Input::new(input).bg(colors.bg).aria_label(name.clone())),
                        )
                    })
                    .when(input.is_none(), |row| {
                        let id = id.clone();
                        let form = entity.clone();
                        row.child(
                            Checkbox::new(("ffa-winner", index))
                                .text_label(cx, name.clone())
                                .checked(self.winners.contains(&id))
                                .on_click(move |checked: &bool, _, cx| {
                                    form.update(cx, |form, cx| {
                                        form.winners.retain(|other| other != &id);
                                        if *checked {
                                            form.winners.push(id.clone());
                                        }
                                        cx.notify();
                                    })
                                }),
                        )
                    })
            },
        ));
        stack(colors)
            .child(muted(
                if self.scored {
                    t("tournaments.ffa.pointsHint")
                } else {
                    numbered("tournaments.ffa.winnersHint", "count", needed)
                },
                colors,
            ))
            .child(
                div()
                    .id("ffa-entrants")
                    .overflow_y_scrollbar()
                    .max_h((window.viewport_size().height - px(250.)).max(px(120.)))
                    .child(rows),
            )
            .child(
                actions(colors)
                    .child(
                        button("ffa-save", t("tournaments.ffa.save"))
                            .primary()
                            .disabled(report.is_none())
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let (_, Some(report)) = this.report(cx) {
                                    this.core.read(cx).dispatch(TourneyWrite::ReportFfa {
                                        tournament_id: this.event_id.clone(),
                                        report,
                                    });
                                    window.close_dialog(cx);
                                }
                            })),
                    )
                    .child(
                        button("ffa-cancel", t("tournaments.ffa.cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
            )
    }
}
