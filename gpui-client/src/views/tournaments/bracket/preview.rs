use std::collections::BTreeMap;

use super::*;
use elimination::Card;
use presentation::{column_label, preview_count, seed_order};

type Node = (u8, usize, usize);
const WB: u8 = 0;
const LB: u8 = 1;
const GF: u8 = 2;

struct Column {
    side: BracketSide,
    round: i32,
    best_of: i32,
    list: PlanList,
    cards: Vec<Card>,
}

#[derive(Default)]
struct Projection {
    winners: Vec<Column>,
    losers: Vec<Column>,
    third: Option<(i32, Card)>,
}

impl Projection {
    fn new(event: &Tourney, teams: usize) -> Self {
        if teams < 2 {
            return Self::default();
        }
        let size = teams.next_power_of_two();
        let seeds = seed_order(size);
        let rounds = size.trailing_zeros() as usize;
        let double = event.bracket_kind == BracketKind::Double;
        let lower_rounds = if double { 2 * rounds - 2 } else { 0 };
        let grand = (GF, 1, 0);
        let seed_names: BTreeMap<_, _> = event
            .teams
            .iter()
            .filter(|team| team.seed > 0)
            .map(|team| (team.seed as usize, name_of(event, Some(&team.id))))
            .collect();
        let seed = |rank: usize| {
            (rank <= teams).then(|| {
                seed_names
                    .get(&rank)
                    .cloned()
                    .unwrap_or_else(|| numbered("tournaments.preview.seed", "seed", rank as i32))
            })
        };
        let plan = event
            .plan
            .filter(|plan| plan.kind() == event.bracket_kind)
            .unwrap_or_else(|| MatchPlan::default_for(event.bracket_kind));
        let mut feeds = BTreeMap::<Node, [Option<String>; 2]>::new();
        let mut held = Self::default();
        for round in 1..=rounds {
            let (list, fallback, overrides) = match plan {
                MatchPlan::Double { wb, wb_final, .. } => (
                    PlanList::Winners,
                    if round == rounds { wb_final } else { wb },
                    &event.plan_lists.winners,
                ),
                MatchPlan::Single {
                    early,
                    semi,
                    final_bo,
                    ..
                } => (
                    PlanList::Rounds,
                    if round == rounds {
                        final_bo
                    } else if round + 1 == rounds {
                        semi
                    } else {
                        early
                    },
                    &event.plan_lists.rounds,
                ),
                _ => (PlanList::Rounds, 3, &event.plan_lists.rounds),
            };
            let bo = listed(event, overrides, round, fallback);
            let cards = (0..size >> round)
                .map(|index| {
                    let key = (WB, round, index);
                    let slots = if round == 1 {
                        [seed(seeds[index * 2]), seed(seeds[index * 2 + 1])]
                    } else {
                        feeds.remove(&key).unwrap_or_default()
                    };
                    let winner_to = if round < rounds {
                        Some(((WB, round + 1, index / 2), index % 2))
                    } else if double {
                        Some((grand, 0))
                    } else {
                        None
                    };
                    let loser_to = if !double {
                        None
                    } else if rounds == 1 {
                        Some((grand, 1))
                    } else if round == 1 {
                        Some(((LB, 1, index / 2), index % 2))
                    } else {
                        let count = size >> round;
                        let at = if round % 2 == 0 {
                            count - 1 - index
                        } else {
                            index
                        };
                        Some(((LB, 2 * round - 2, at), 0))
                    };
                    project(
                        &mut feeds, key, slots, winner_to, loser_to, bo, double, false,
                    )
                })
                .collect();
            held.winners.push(Column {
                side: BracketSide::Winners,
                round: round as i32,
                list,
                best_of: bo,
                cards,
            });
        }
        if let MatchPlan::Double {
            lb, lb_final, gf, ..
        } = plan
        {
            for round in 1..=lower_rounds {
                let reduced = if round % 2 == 1 {
                    (round + 3) / 2
                } else {
                    (round + 2) / 2
                };
                let bo = listed(
                    event,
                    &event.plan_lists.losers,
                    round,
                    if round == lower_rounds { lb_final } else { lb },
                );
                let cards = (0..size >> reduced)
                    .map(|index| {
                        let key = (LB, round, index);
                        let slots = feeds.remove(&key).unwrap_or_default();
                        let target = if round == lower_rounds {
                            (grand, 1)
                        } else if round % 2 == 1 {
                            ((LB, round + 1, index), 1)
                        } else {
                            ((LB, round + 1, index / 2), index % 2)
                        };
                        project(&mut feeds, key, slots, Some(target), None, bo, true, false)
                    })
                    .collect();
                held.losers.push(Column {
                    side: BracketSide::Losers,
                    round: round as i32,
                    list: PlanList::Losers,
                    best_of: bo,
                    cards,
                });
            }
            let slots = feeds.remove(&grand).unwrap_or_default();
            let card = project(&mut feeds, grand, slots, None, None, gf, true, true);
            held.winners.push(Column {
                side: BracketSide::GrandFinal,
                round: 1,
                list: PlanList::GrandFinal,
                best_of: gf,
                cards: vec![card],
            });
        }
        if !double && teams >= 4 && event.divisions <= 1 && event.third_place_on() {
            let bo = held.winners[rounds - 2].best_of;
            let sides = [0, 1].map(|index| feed_label((WB, rounds - 1, index), false, false));
            held.third = Some((
                bo,
                Card::preview("preview-third-place".into(), sides, best_of(bo), None),
            ));
        }
        held
    }
}

fn listed(event: &Tourney, values: &[Option<i32>], round: usize, fallback: i32) -> i32 {
    if event.per_round_bo {
        values.get(round - 1).copied().flatten().unwrap_or(fallback)
    } else {
        fallback
    }
}

fn node_id((side, round, index): Node) -> String {
    format!("{side}:{round}:{index}")
}

fn feed_label((side, round, index): Node, winner: bool, double: bool) -> String {
    let label = if side == GF {
        t("tournaments.bracket.grandFinal")
    } else {
        let side = if side == LB {
            "LB "
        } else if double {
            "WB "
        } else {
            ""
        };
        format!("{side}R{round} M{}", index + 1)
    };
    t_args(
        if winner {
            "tournaments.matches.winnerOf"
        } else {
            "tournaments.matches.loserOf"
        },
        &[("match", &label)],
    )
}

fn best_of(bo: i32) -> String {
    numbered("tournaments.matches.bestOf", "count", bo)
}

#[allow(clippy::too_many_arguments)]
fn project(
    feeds: &mut BTreeMap<Node, [Option<String>; 2]>,
    key: Node,
    slots: [Option<String>; 2],
    winner_to: Option<(Node, usize)>,
    loser_to: Option<(Node, usize)>,
    bo: i32,
    double: bool,
    force: bool,
) -> Card {
    let played = slots.iter().all(Option::is_some);
    if let Some((target, slot)) = winner_to {
        let label = if played {
            Some(feed_label(key, true, double))
        } else {
            slots.iter().flatten().next().cloned()
        };
        feeds.entry(target).or_default()[slot] = label;
    }
    if let Some((target, slot)) = loser_to.filter(|_| played) {
        feeds.entry(target).or_default()[slot] = Some(feed_label(key, false, double));
    }
    let sides = slots.map(|name| name.unwrap_or_else(|| t("tournaments.bracket.tbd")));
    let mut card = Card::preview(
        node_id(key),
        sides,
        best_of(bo),
        winner_to.map(|(key, _)| node_id(key)),
    );
    card.hidden = !played && !force;
    card
}

pub(super) fn render(
    event: &Tourney,
    state: &TourneyState,
    d: &DetailContext<'_>,
    organiser: bool,
    cx: &App,
) -> Div {
    let colors = d.colors;
    if event.imported {
        return page_panel(colors).child(muted(t("tournaments.bracket.notDrawn"), colors));
    }
    let count = preview_count(event);
    let Projection {
        winners,
        losers,
        third,
    } = Projection::new(event, count);
    let cap = if event.max_teams > 0 {
        numbered("tournaments.preview.capped", "count", event.max_teams)
    } else {
        t("tournaments.preview.uncapped")
    };
    let mut body = stack(colors).child(
        page_panel(colors)
            .child(panel_label(
                "bracket-preview",
                t("tournaments.preview.title"),
                colors,
            ))
            .child(muted(
                t_args("tournaments.preview.note", &[("cap", &cap)]),
                colors,
            )),
    );
    if winners.is_empty() {
        body = body.child(muted(t("tournaments.preview.notEnough"), colors));
    }
    let column_width =
        elimination::column_width(organiser, winners.len().max(losers.len()), d.width);
    let third = third.map(|(bo, card)| {
        let title = t("tournaments.bracket.colThirdPlace");
        stack(colors)
            .gap(colors.space(1))
            .child(
                actions(colors)
                    .w(px(elimination::card_width(column_width, 1)))
                    .flex_nowrap()
                    .child(
                        heading("preview-third", title.clone())
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_size(px(13.)),
                    )
                    .child(pools::round_tools(
                        event,
                        (BracketSide::ThirdPlace, winners.len() as i32),
                        &title,
                        bo,
                        state,
                        d,
                        organiser,
                    )),
            )
            .child(card.render(elimination::card_width(column_width, 1), colors, cx))
    });
    let double = event.bracket_kind == BracketKind::Double;
    for (index, (mut side, extra)) in [(winners, third), (losers, None)].into_iter().enumerate() {
        if side.is_empty() {
            continue;
        }
        let heading_key = if index == 0 {
            "tournaments.bracket.winners"
        } else {
            "tournaments.bracket.losers"
        };
        let deepest = side
            .iter()
            .filter(|col| col.side != BracketSide::GrandFinal)
            .map(|col| col.round)
            .max()
            .unwrap_or(1);
        side.retain(|column| column.cards.iter().any(|card| !card.hidden));
        if side.is_empty() {
            continue;
        }
        let mut headers = Vec::new();
        let mut cards = Vec::new();
        let first = side[0].cards.len() as f32;
        let mut pitch = Vec::new();
        for column in side {
            let label = column_label(event, column.side, column.round, deepest);
            let list = column.list;
            let plan_index = column.round - 1;
            let mut header = actions(colors)
                .w_full()
                .flex_nowrap()
                .gap(colors.space(1))
                .child(
                    heading("preview-column", label.clone())
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .text_size(px(13.)),
                );
            if organiser && event.per_round_bo {
                header = header.child(pools::best_of(
                    event,
                    column.best_of,
                    |best_of| TourneyAdmin::PlanRoundBestOf {
                        list,
                        index: plan_index,
                        best_of,
                    },
                    !ready_write(state),
                    d,
                ));
            } else {
                header = header.child(
                    muted(best_of(column.best_of), colors)
                        .flex_none()
                        .text_size(px(11.)),
                );
            }
            headers.push(header.child(pools::round_tools(
                event,
                (column.side, column.round),
                &label,
                column.best_of,
                state,
                d,
                organiser,
            )));
            pitch.push((first / column.cards.len() as f32).max(1.));
            cards.push(column.cards);
        }
        body = body
            .children(double.then(|| heading(heading_key, t(heading_key)).text_size(px(16.))))
            .child(elimination::board(
                format!("preview-{index}"),
                column_width,
                headers,
                cards,
                pitch,
                extra,
                d,
                cx,
            ));
    }
    body
}

#[cfg(test)]
pub(super) fn sample(event: &Tourney, count: usize) -> (Vec<Vec<Card>>, Vec<Vec<Card>>) {
    let projected = Projection::new(event, count);
    (
        projected.winners.into_iter().map(|col| col.cards).collect(),
        projected.losers.into_iter().map(|col| col.cards).collect(),
    )
}
