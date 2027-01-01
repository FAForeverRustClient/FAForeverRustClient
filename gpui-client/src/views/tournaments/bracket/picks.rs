use std::time::{Duration, Instant};

use super::*;
use crate::core::{Slice, StateChanged};
use crate::theme::tokens;

pub(super) struct PickClock {
    core: Entity<Core>,
    owner: WeakEntity<TournamentsView>,
    id: String,
    reading: Option<PickPhase>,
    received: Instant,
    poll: Option<Task<()>>,
    _updates: Subscription,
}

impl PickClock {
    pub(super) fn new(
        core: Entity<Core>,
        owner: WeakEntity<TournamentsView>,
        id: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let reading = current(&core, &id, cx);
        let watched_id = id.clone();
        let updates = cx.subscribe(&core, move |clock, core, change: &StateChanged, cx| {
            if change.touches(Slice::Tourney) && clock.observe(current(&core, &watched_id, cx), cx)
            {
                cx.notify();
            }
        });
        let mut clock = Self {
            core,
            owner,
            id,
            reading,
            received: Instant::now(),
            poll: None,
            _updates: updates,
        };
        clock.sync_poll(cx);
        clock
    }

    fn sync_poll(&mut self, cx: &mut Context<Self>) {
        let open = self.reading.as_ref().is_some_and(|picks| picks.open);
        if !open {
            self.poll = None;
            return;
        }
        if self.poll.is_some() {
            return;
        }
        let core = self.core.clone();
        let owner = self.owner.clone();
        let id = self.id.clone();
        self.poll = Some(cx.spawn(async move |this, cx| {
            let mut next = Instant::now() + Duration::from_secs(5);
            let mut expiry_refreshed = false;
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let future = cx.update(|cx| {
                    let owner = owner.upgrade()?;
                    let owner = owner.read(cx);
                    if !owner.showing(cx)
                        || owner.page != SitePage::Events
                        || owner.frame.section != Section::Bracket
                        || (owner.stacked == Some(true) && owner.list_visible)
                        || owner.frame.selected.as_deref() != Some(&id)
                    {
                        return None;
                    }
                    let busy = core.read(cx).read(|state| {
                        if chat::paused(state) {
                            return true;
                        }
                        let state = &state.tourney;
                        state.pending.is_some()
                    });
                    let expired = this
                        .update(cx, |clock, cx| {
                            let picks = clock.reading.as_ref().filter(|picks| picks.open)?;
                            let left = clock.left(picks);
                            if left.is_some() {
                                cx.notify();
                            }
                            Some(left == Some(0))
                        })
                        .ok()
                        .flatten()?;
                    if !expired {
                        expiry_refreshed = false;
                    }
                    if busy || (Instant::now() < next && (!expired || expiry_refreshed)) {
                        return None;
                    }
                    next = Instant::now() + Duration::from_secs(5);
                    expiry_refreshed = expired;
                    Some(core.read(cx).dispatch_and_wait(TourneyRead::RefreshDetail {
                        tournament_id: id.clone(),
                    }))
                });
                if let Some(future) = future {
                    let _ = future.await;
                }
            }
        }));
    }

    fn observe(&mut self, picks: Option<PickPhase>, cx: &mut Context<Self>) -> bool {
        if self.reading == picks {
            return false;
        }
        self.reading = picks;
        self.received = Instant::now();
        self.sync_poll(cx);
        true
    }

    fn left(&self, picks: &PickPhase) -> Option<u64> {
        let seconds = picks.seconds_left?.max(0) as u64;
        let elapsed = if self.reading.as_ref() == Some(picks) {
            self.received.elapsed().as_secs()
        } else {
            0
        };
        Some(seconds.saturating_sub(elapsed))
    }
}

fn current(core: &Entity<Core>, id: &str, cx: &App) -> Option<PickPhase> {
    core.read(cx).read(|state| {
        state
            .tourney
            .open_event()
            .filter(|event| event.id == id)
            .and_then(|event| event.picks.clone())
    })
}

impl Render for PickClock {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx);
        let left = self.reading.as_ref().and_then(|picks| self.left(picks));
        let label = left.map(presentation::clock).unwrap_or_default();
        div()
            .id("pick-countdown")
            .role(Role::Timer)
            .aria_label(label.clone())
            .text_color(if left.is_some_and(|left| left <= 10) {
                colors.warn
            } else {
                colors.text
            })
            .font_weight(FontWeight::SEMIBOLD)
            .child(label)
    }
}

fn seed_line(picks: &PickPhase, id: &str) -> String {
    let seed = picks
        .field
        .iter()
        .position(|team| team == id)
        .map(|index| numbered("tournaments.picks.seed", "seed", index as i32 + 1));
    let record = picks
        .records
        .iter()
        .find(|row| row.team_id == id)
        .map(|row| row.record.clone());
    seed.into_iter()
        .chain(record)
        .collect::<Vec<_>>()
        .join(" · ")
}

pub(super) fn render(
    event: &Tourney,
    picks: &PickPhase,
    state: &TourneyState,
    d: &DetailContext<'_>,
    organiser: bool,
    cx: &App,
) -> Div {
    let colors = d.colors;
    let name = |id: &str| name_of(event, Some(id));
    let busy = !ready_write(state);
    let heading_key = if picks.open {
        "tournaments.picks.choosing"
    } else {
        "tournaments.picks.chosen"
    };
    let from = if picks.pool_bottom {
        picks
            .pool
            .first()
            .and_then(|id| picks.records.iter().find(|row| &row.team_id == id))
            .map(|row| t_args("tournaments.picks.from", &[("record", &row.record)]))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let hint = if picks.unbeaten {
        t_args(
            if picks.order.len() == 1 {
                "tournaments.picks.unbeatenOne"
            } else {
                "tournaments.picks.unbeatenMany"
            },
            &[("count", &picks.order.len().to_string()), ("from", &from)],
        )
    } else {
        numbered("tournaments.picks.half", "count", picks.half)
    };
    let clock = d.ui.read(cx).bracket.clock.clone();
    let mut body = page_panel(colors)
        .child(panel_label("opponent-picks", t(heading_key), colors))
        .child(muted(hint, colors))
        .when(picks.unbeaten, |body| {
            body.child(muted(
                t(if picks.rest_seeded {
                    "tournaments.picks.restSeeded"
                } else {
                    "tournaments.picks.restDrawn"
                }),
                colors,
            ))
        })
        .when(picks.pool_bottom, |body| {
            body.child(muted(t("tournaments.picks.seedsFrom"), colors))
        });
    if let Some(turn) = picks.turn.as_deref() {
        body =
            body.child(
                stack(colors)
                    .gap(px(2.))
                    .px(colors.space(3))
                    .py(colors.space(2))
                    .border_1()
                    .border_color(colors.warn)
                    .rounded(colors.radius("md"))
                    .child(
                        actions(colors)
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(
                                if picks.my_turn {
                                    t("tournaments.picks.yourPick")
                                } else {
                                    format!("{} · {}", t("tournaments.picks.waitingOn"), name(turn))
                                },
                            ))
                            .when(picks.seconds_left.is_some(), |row| row.child(clock.clone()))
                            .when(picks.my_turn, |row| {
                                row.child(t("tournaments.picks.chooseBelow"))
                            }),
                    )
                    .child(muted(
                        t(if picks.seconds_left.is_some() {
                            "tournaments.picks.clock"
                        } else {
                            "tournaments.picks.noClock"
                        }),
                        colors,
                    )),
            );
    }
    body = body.children(picks.order.iter().map(|picker| {
        let target = picks.picks.iter().find(|pick| &pick.picker == picker);
        let result = target
            .map(|pick| {
                let auto = picks
                    .log
                    .iter()
                    .any(|log| log.by == pick.picker && log.target == pick.target && log.auto);
                let label = name(&pick.target);
                if auto {
                    format!("{label} ({})", t("tournaments.picks.auto"))
                } else {
                    label
                }
            })
            .unwrap_or_else(|| {
                if picks.turn.as_ref() == Some(picker) {
                    t("tournaments.picks.choosingDots")
                } else {
                    t("tournaments.bracket.tbd")
                }
            });
        actions(colors)
            .px(colors.space(2))
            .py(colors.space(1))
            .when(picks.turn.as_ref() == Some(picker), |row| {
                row.bg(colors.surface_raised)
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .child(div().flex_1().child(name(picker)))
            .child(muted(seed_line(picks, picker), colors))
            .child(muted(t("tournaments.swiss.vs"), colors))
            .child(div().flex_1().child(result))
    }));
    if picks.open && (picks.my_turn || organiser) {
        if let Some(turn) = picks.turn.as_deref() {
            body = body
                .child(heading(
                    "opponent-pick-choices",
                    if picks.my_turn {
                        t("tournaments.picks.pickYours")
                    } else {
                        t_args("tournaments.picks.pickFor", &[("name", &name(turn))])
                    },
                ))
                .child(actions(colors).children(picks.available.iter().map(|team| {
                    let label = [name(team), seed_line(picks, team)]
                        .into_iter()
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let clock = clock.clone();
                    let core = d.core.clone();
                    let id = event.id.clone();
                    let target = team.clone();
                    let turn = turn.to_owned();
                    button(
                        (
                            ElementId::from("pick-opponent"),
                            SharedString::from(team.clone()),
                        ),
                        label,
                    )
                    .disabled(busy)
                    .on_click(move |_, _, cx| {
                        let valid = core.read(cx).read(|state| {
                            state.tourney.pending.is_none()
                                && state
                                    .tourney
                                    .open_event()
                                    .filter(|event| event.id == id)
                                    .and_then(|event| event.picks.as_ref())
                                    .is_some_and(|phase| {
                                        phase.open
                                            && (phase.my_turn || organiser)
                                            && phase.turn.as_ref() == Some(&turn)
                                            && phase.available.contains(&target)
                                            && clock.read(cx).left(phase) != Some(0)
                                    })
                        });
                        if valid {
                            core.read(cx).dispatch(TourneyWrite::Administer {
                                tournament_id: id.clone(),
                                change: TourneyAdmin::PickOpponent {
                                    team_id: target.clone(),
                                },
                            });
                        }
                    })
                })));
        }
    }
    body.when(organiser && picks.open && !picks.log.is_empty(), |body| {
        body.child(actions(colors).child(write(
            "undo-opponent",
            "tournaments.picks.undo",
            admin(event, TourneyAdmin::UndoPickOpponent),
            busy,
            d.core,
        )))
    })
    .when(picks.log.iter().any(|entry| entry.auto), |body| {
        body.child(muted(t("tournaments.picks.autoNote"), colors))
    })
}

pub(super) fn origin(event: &Tourney) -> String {
    let Some(picks) = event.picks.as_ref().filter(|picks| picks.stage_two) else {
        return t("tournaments.playoffs.originSeeded");
    };
    let pair = |a: &str, b: &str| {
        format!(
            "{} {} {}",
            name_of(event, Some(a)),
            t("tournaments.swiss.vs"),
            name_of(event, Some(b))
        )
    };
    let chosen = picks
        .picks
        .iter()
        .map(|pick| pair(&pick.picker, &pick.target))
        .collect::<Vec<_>>()
        .join(" · ");
    if !picks.unbeaten {
        return t_args("tournaments.playoffs.originHalf", &[("pairs", &chosen)]);
    }
    let mut text = if chosen.is_empty() {
        t("tournaments.playoffs.originNobody")
    } else {
        t_args("tournaments.playoffs.originUnbeaten", &[("pairs", &chosen)])
    };
    if !picks.drawn.is_empty() {
        let rest = picks
            .drawn
            .iter()
            .map(|(a, b)| pair(a, b))
            .collect::<Vec<_>>()
            .join(" · ");
        text.push(' ');
        text.push_str(&t_args(
            if picks.rest_seeded {
                "tournaments.playoffs.originRestSeeded"
            } else {
                "tournaments.playoffs.originRestDrawn"
            },
            &[("pairs", &rest)],
        ));
    }
    text
}
