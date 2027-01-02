mod draft;
mod elimination;
mod ffa;
mod picks;
mod pools;
mod presentation;
mod preview;
mod standings;
mod swiss;
#[cfg(test)]
mod tests;

use faf_domain::state::tourney::*;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{Selectable, WindowExt};
use std::cell::RefCell;
use std::collections::BTreeMap;

use super::*;
use crate::i18n::{t_args, t_count};
pub(super) use pools::choice;
use presentation::never_played;
pub(super) use presentation::{bye, division_event, record_of, records_before, swiss_divisions};
pub(super) use presentation::{division_label, round_pool};

pub(in crate::views::tournaments::event_frame) use draft::shows_draft;

pub(super) struct Ui {
    division: Option<i32>,
    swiss_round: Option<swiss::Round>,
    clock: Entity<picks::PickClock>,
    lists: RefCell<BTreeMap<String, ListState>>,
}

impl Ui {
    pub(super) fn new(
        core: Entity<Core>,
        owner: WeakEntity<TournamentsView>,
        id: String,
        cx: &mut Context<DetailUi>,
    ) -> Self {
        Self {
            division: None,
            swiss_round: None,
            clock: cx.new(|cx| picks::PickClock::new(core, owner, id, cx)),
            lists: RefCell::new(BTreeMap::new()),
        }
    }

    fn list(&self, key: &str, count: usize) -> ListState {
        let mut lists = self.lists.borrow_mut();
        let list = lists
            .entry(key.to_owned())
            .or_insert_with(|| ListState::new(count, ListAlignment::Top, px(160.)));
        if list.item_count() != count {
            let old = list.item_count();
            list.splice(old.min(count)..old, count.saturating_sub(old));
        }
        list.clone()
    }
}

pub(super) fn render(
    event: &Tourney,
    state: &TourneyState,
    d: &DetailContext<'_>,
    organiser: bool,
    cx: &App,
) -> Div {
    if event.imported && event.standings_only {
        let format = event.imported_type.trim();
        let format = if format.is_empty() {
            t("tournaments.bracket.nonBracketFormat")
        } else {
            format.into()
        };
        let line = t_args(
            "tournaments.bracket.importedNoBracket",
            &[("type", &format)],
        );
        let owner = d.ui.read(cx).owner.clone();
        return panel(d.colors).child(shared::rich_line(
            "imported-standings-link",
            &line,
            d.colors,
            Some(std::rc::Rc::new(move |_, _, cx| {
                let _ = owner.update(cx, |view, cx| view.open_section(Section::Standings, cx));
            })),
        ));
    }
    if let Some(picks) = event
        .picks
        .as_ref()
        .filter(|picks| picks.open && !picks.stage_two)
    {
        return picks::render(event, picks, state, d, organiser, cx);
    }

    let mut body = stack(d.colors)
        .gap(d.colors.space(4))
        .children(stop_notice(event, d.colors))
        .children(own_match(event, state, d, cx));
    if event.competition == Competition::FreeForAll {
        return body.child(ffa::render(event, state, d));
    }
    if event.bracket_kind != BracketKind::Swiss {
        return body.child(if event.matches.is_empty() {
            preview::render(event, state, d, organiser, cx)
        } else {
            elimination::render(event, &event.matches, None, state, d, organiser, cx)
        });
    }

    let divisions = presentation::swiss_divisions(event);
    let mut division = None;
    if divisions > 0 {
        let allowed = |value: &i32| (1..=divisions).contains(value);
        let active =
            d.ui.read(cx)
                .bracket
                .division
                .filter(allowed)
                .or_else(|| event.my_team().map(|team| team.division).filter(allowed))
                .unwrap_or(1);
        body = body.child(
            actions(d.colors)
                .id("swiss-division-nav")
                .role(Role::Navigation)
                .aria_label(t("tournaments.swiss.divisionNav"))
                .child(muted(t("tournaments.swiss.divisionNav"), d.colors))
                .child(crate::views::settings::segmented_control(
                    "swiss-division",
                    t("tournaments.swiss.divisionNav"),
                    (1..=divisions)
                        .map(|number| (number, division_label(number)))
                        .collect(),
                    active,
                    {
                        let ui = d.ui.clone();
                        move |number, _, cx: &mut App| {
                            ui.update(cx, |ui, cx| {
                                ui.bracket.division = Some(number);
                                ui.bracket.swiss_round = None;
                                App::notify(cx, ui.owner.entity_id());
                            })
                        }
                    },
                    d.colors,
                )),
        );
        division = Some(active);
    }
    if organiser && (event.status == TourneyStatus::Drafted || event.round_one_open) {
        body = body.child(swiss::round_one_button(event, state, d));
    }
    if let Some(picks) = event
        .picks
        .as_ref()
        .filter(|picks| picks.open && picks.stage_two)
    {
        body = body.child(picks::render(event, picks, state, d, organiser, cx));
    }
    let scoped = division.map(|number| presentation::division_event(event, number));
    let own = scoped.as_ref().unwrap_or(event);
    let has_playoffs = own
        .matches
        .iter()
        .any(|entry| matches!(entry.bracket, BracketSide::Winners | BracketSide::Losers));
    if has_playoffs {
        let elimination_matches: Vec<_> = own
            .matches
            .iter()
            // Deciders are listed under their own Swiss tab, not drawn as a tree.
            .filter(|entry| !matches!(entry.bracket, BracketSide::Swiss | BracketSide::Decider))
            .cloned()
            .collect();
        body = body
            .child(heading(
                "swiss-playoff-heading",
                match event.playoffs.as_ref().filter(|playoffs| playoffs.built) {
                    Some(playoffs) => t_args(
                        if playoffs.double {
                            "tournaments.playoffs.headDouble"
                        } else {
                            "tournaments.playoffs.headSingle"
                        },
                        &[("count", &playoffs.cut_to.to_string())],
                    ),
                    None => t("tournaments.swiss.playoffs"),
                },
            ))
            .child(muted(picks::origin(event), d.colors))
            .child(elimination::render(
                event,
                &elimination_matches,
                division,
                state,
                d,
                organiser,
                cx,
            ));
    }
    // Without a tree no wider than two names and a score need.
    let width = elimination::tree_width(&own.matches, organiser, d.width).unwrap_or(1100.);
    body.child(swiss::render(
        own,
        state,
        d,
        organiser,
        has_playoffs,
        width,
        cx,
    ))
}

/// The reader's own match above the tree: who it is against, and everything they
/// can do in it by name. Nobody should have to search a bracket of 64 for it.
fn own_match(
    event: &Tourney,
    state: &TourneyState,
    d: &DetailContext<'_>,
    cx: &App,
) -> Option<Div> {
    let colors = d.colors;
    let entry = super::super::next_step::own_match(event)
        .filter(|entry| event.status == TourneyStatus::Running && entry.entrants.is_empty())?;
    let (card, tools) = elimination::Card::for_match(event, entry, state, d).split_actions();
    let about = present::join_facts([
        overview::result_round_label(event, entry),
        numbered("tournaments.setup.bestOf", "count", entry.best_of),
    ]);
    Some(
        page_panel(colors)
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(colors.space(4))
            .border_color(colors.border_strong)
            .child(
                stack(colors)
                    .gap(px(2.))
                    .flex_1()
                    .min_w(px(180.))
                    .child(panel_label(
                        "tourney-own-match",
                        t("tournaments.bracket.yourMatch"),
                        colors,
                    ))
                    .child(muted(about, colors).text_size(px(12.)))
                    .children(tools.map(|tools| tools.mt(colors.space(2)))),
            )
            .child(card.render(300., colors, cx).flex_none().bg(colors.surface)),
    )
}

/// Matches from any part of the event, each round under its name, in the lines a
/// round has in the bracket.
pub(super) fn rounds_list(
    key: String,
    rounds: Vec<(String, Vec<&TourneyMatch>)>,
    event: &Tourney,
    state: &TourneyState,
    d: &DetailContext<'_>,
) -> Div {
    swiss::rounds_list(key, rounds, event, state, d)
}

pub(super) fn standings(event: &Tourney, state: &TourneyState, d: &DetailContext<'_>) -> Div {
    standings::render(event, state, d)
}

pub(super) fn match_pool_name(
    event: &Tourney,
    entry: &TourneyMatch,
    organiser: bool,
) -> Option<String> {
    presentation::round_pool(event, entry.bracket, entry.round, Some(&entry.id))
        .filter(|(pool, _)| organiser || pool.published)
        .map(|(pool, _)| pool.name.clone())
}

pub(super) fn draft(
    event: &Tourney,
    state: &faf_domain::AppState,
    d: &DetailContext<'_>,
    organiser: bool,
    cx: &App,
) -> Div {
    draft::render(event, state, d, organiser, cx)
}

fn admin(event: &Tourney, change: TourneyAdmin) -> TourneyWrite {
    TourneyWrite::Administer {
        tournament_id: event.id.clone(),
        change,
    }
}

fn numbered(key: &str, name: &str, value: i32) -> String {
    t_args(key, &[(name, &value.to_string())])
}

fn stop_notice(event: &Tourney, colors: &Tokens) -> Option<Div> {
    if let Some(finish) = &event.early_finish {
        let alive = finish.alive.to_string();
        let names = finish.names.join(", ");
        let who = if finish.by.is_empty() {
            t("tournaments.stop.anOrganiser")
        } else {
            finish.by.clone()
        };
        let message = if finish.automatic {
            t_args(
                "tournaments.stop.stoppedAuto",
                &[("count", &alive), ("names", &names)],
            )
        } else {
            t_args(
                "tournaments.stop.stoppedBy",
                &[("who", &who), ("count", &alive), ("names", &names)],
            )
        };
        return Some(
            page_panel(colors)
                .child(panel_label(
                    "bracket-ended",
                    t("tournaments.stop.ended"),
                    colors,
                ))
                .child(message)
                .when(finish.target > 0 && finish.alive < finish.target, |p| {
                    p.child(muted(
                        numbered("tournaments.stop.overshot", "target", finish.target),
                        colors,
                    ))
                })
                .child(muted(t("tournaments.stop.greyed"), colors)),
        );
    }
    (event.stop_at_alive > 0).then(|| {
        let remaining = event
            .survivors
            .as_ref()
            .filter(|_| event.status == TourneyStatus::Running)
            .map(|survivors| (survivors.alive() - event.stop_at_alive).max(0));
        page_panel(colors)
            .child(panel_label(
                "bracket-ends-early",
                t("tournaments.stop.endsEarly"),
                colors,
            ))
            .child(t_count(
                "tournaments.overview.stopAtLine",
                i64::from(event.stop_at_alive),
            ))
            .children(remaining.map(|count| {
                if count == 0 {
                    t("tournaments.stop.nextEnds")
                } else {
                    t_count("tournaments.overview.stopAtToGo", i64::from(count))
                }
            }))
    })
}
