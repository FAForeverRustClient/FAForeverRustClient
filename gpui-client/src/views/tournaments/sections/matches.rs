use crate::checkbox::Checkbox;
use faf_domain::state::tourney::{
    BracketSide, MatchReport, MatchStatus, MatchVeto, PoolAction, TourneyAdmin, TourneyFaction,
    TourneyMatch, TourneyStatus,
};
use faf_domain::state::{
    AppState, HostGameConfig, LobbyCommand, NavCommand, PlayMode, PlayerSummary, ReplayCommand, Tab,
};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{Selectable, Sizable, WindowExt};

use super::super::turn;
use super::games::{self, GameEdit, GameProblem, GameRow, GamesContext, GamesEditor};
use super::*;
use crate::core::{Slice, StateChanged};
use crate::i18n::{t_args, t_count};
use crate::theme::tokens;

pub(super) fn render(event: &Tourney, state: &TourneyState, d: &DetailContext<'_>) -> Div {
    let colors = d.colors;
    let mut rows = event
        .matches
        .iter()
        .filter(|m| {
            m.bracket != BracketSide::FreeForAll
                && m.status != MatchStatus::Bye
                && m.team1.as_deref() != Some("BYE")
                && m.team2.as_deref() != Some("BYE")
        })
        .collect::<Vec<_>>();
    if rows.is_empty() {
        return muted(t("tournaments.matches.none"), colors);
    }
    rows.sort_by_cached_key(|m| playing_order(event, m));
    let mine = event.viewer.member_team_id.as_deref();
    let own = rows
        .iter()
        .copied()
        .filter(|m| {
            mine.is_some_and(|id| {
                m.opponent_of(id).is_some()
                    || [m.team1.as_deref(), m.team2.as_deref()].contains(&Some(id))
            })
        })
        .collect::<Vec<_>>();
    let mut pending = Vec::new();
    let mut waiting = Vec::new();
    let mut done = Vec::new();
    for m in rows {
        if m.status == MatchStatus::Done {
            done.push(m);
        } else if m.team1.is_some() && m.team2.is_some() {
            pending.push(m);
        } else {
            waiting.push(m);
        }
    }
    sort_latest_first(event, &mut done);
    stack(colors).gap(colors.space(4)).children(
        [
            ("tournaments.matches.mine", own, None),
            (
                "tournaments.matches.upcoming",
                pending,
                Some("tournaments.matches.upcomingEmpty"),
            ),
            ("tournaments.matches.undecided", waiting, None),
            (
                "tournaments.matches.finished",
                done,
                Some("tournaments.matches.finishedEmpty"),
            ),
        ]
        .into_iter()
        .filter(|(_, rows, empty)| !rows.is_empty() || empty.is_some())
        .map(|(key, rows, empty)| match_group(key, rows, empty, event, state, d)),
    )
}

/// When the round of `m` is played: the part of the event it belongs to, its
/// turn in there, then the division and the match's place in the round. The
/// numbers of the rounds alone do not say it: the playoffs start at 1 again,
/// and the 3rd place match is played before the final of the same round.
fn playing_order(event: &Tourney, m: &TourneyMatch) -> (u8, i32, i32, i32) {
    let (part, turn) = match m.bracket {
        BracketSide::QualifierWinners => (0, winners_turn(m.round)),
        BracketSide::QualifierLosers => (0, losers_turn(m.round)),
        BracketSide::Decider => (1, m.round),
        BracketSide::Swiss | BracketSide::FreeForAll => (2, m.round),
        BracketSide::Winners => {
            let last = !event.matches.iter().any(|other| {
                (other.bracket == BracketSide::Winners
                    && other.division == m.division
                    && other.round > m.round)
                    || matches!(other.bracket, BracketSide::GrandFinal | BracketSide::Losers)
            });
            if last {
                (5, m.round)
            } else {
                (3, winners_turn(m.round))
            }
        }
        BracketSide::Losers => (3, losers_turn(m.round)),
        BracketSide::ThirdPlace => (4, m.round),
        BracketSide::GrandFinal => (6, m.round),
    };
    (part, turn, m.division, m.index)
}

/// A double elimination plays its two brackets in turns: the first round of the
/// losers after the first of the winners, and from then on two rounds of the
/// losers after each of the winners.
fn winners_turn(round: i32) -> i32 {
    round * 4
}

fn losers_turn(round: i32) -> i32 {
    (round / 2 + 1) * 4 + 1 + round % 2
}

/// The latest round first, its matches in their own order.
pub(super) fn sort_latest_first(event: &Tourney, rows: &mut [&TourneyMatch]) {
    rows.sort_by_cached_key(|m| {
        let (part, turn, division, index) = playing_order(event, m);
        (std::cmp::Reverse((part, turn)), division, index)
    });
}

/// Matches of one standing, each round under its name, all of them in the page.
fn match_group(
    key: &'static str,
    matches: Vec<&TourneyMatch>,
    empty: Option<&str>,
    event: &Tourney,
    state: &TourneyState,
    d: &DetailContext<'_>,
) -> Div {
    let colors = d.colors;
    let body = page_panel(colors).child(
        actions(colors)
            .child(panel_label((key, 3usize), t(key), colors))
            .child(super::super::super::chrome::count_chip(
                matches.len().to_string(),
                false,
                colors,
            )),
    );
    if matches.is_empty() {
        return body.children(empty.map(|key| muted(t(key), colors)));
    }
    let mut rounds: Vec<(String, Vec<&TourneyMatch>)> = Vec::new();
    for entry in matches {
        let mut round = overview::result_round_label(event, entry);
        if event.divisions > 1 && entry.division > 0 {
            round = present::join_facts([round, bracket::division_label(entry.division)]);
        }
        match rounds.iter_mut().find(|(title, _)| *title == round) {
            Some((_, held)) => held.push(entry),
            None => rounds.push((round, vec![entry])),
        }
    }
    body.child(bracket::rounds_list(
        key.to_owned(),
        rounds,
        event,
        state,
        d,
    ))
}

pub(super) fn vetoes(
    event: &Tourney,
    state: &AppState,
    d: &DetailContext<'_>,
    organiser: bool,
    cx: &Context<TournamentsView>,
) -> Div {
    let colors = d.colors;
    let all = event
        .matches
        .iter()
        .filter(|m| has_veto(event, m))
        .collect::<Vec<_>>();
    if all.is_empty() {
        return page_panel(colors).child(muted(t("tournaments.vetoes.empty"), colors));
    }
    let mine = event
        .viewer
        .member_team_id
        .as_deref()
        .filter(|_| !organiser && !event.viewer.caster);
    let own = all
        .iter()
        .copied()
        .filter(|m| mine.is_some() && (m.team1.as_deref() == mine || m.team2.as_deref() == mine))
        .collect::<Vec<_>>();
    let show_all = mine.is_none() || d.ui.read(cx).show_all_vetoes;
    let header = mine.map(|_| {
        actions(colors).child(crate::views::settings::segmented_control(
            "tourney-vetoes-shown",
            t("tournaments.section.vetoes"),
            [
                (false, "tournaments.vetoes.mine", own.len()),
                (true, "tournaments.vetoes.all", all.len()),
            ]
            .map(|(all, key, count)| (all, t_count(key, count as i64)))
            .into(),
            show_all,
            {
                let ui = d.ui.clone();
                move |all, _, cx: &mut App| {
                    ui.update(cx, |ui, cx| {
                        ui.show_all_vetoes = all;
                        App::notify(cx, ui.owner.entity_id());
                    })
                }
            },
            colors,
        ))
    });
    let total = all.len();
    let selected = if show_all { all } else { own };
    let (mut open, mut settled): (Vec<_>, Vec<_>) = selected
        .into_iter()
        .partition(|m| m.status != MatchStatus::Done && !veto_settled(event, m));
    for rows in [&mut open, &mut settled] {
        sort_latest_first(event, rows);
    }
    let mut main = stack(colors).gap(colors.space(4)).children(header);
    if open.is_empty() && settled.is_empty() {
        main = main.child(
            page_panel(colors)
                .child(muted(t("tournaments.vetoes.emptyMine"), colors))
                .when(!show_all && total > 0, |p| {
                    p.child(muted(
                        t_args(
                            "tournaments.vetoes.emptyMineOthers",
                            &[("count", &total.to_string())],
                        ),
                        colors,
                    ))
                }),
        );
    }
    if !open.is_empty() {
        main = main.child(
            page_panel(colors)
                .child(veto_title("tournaments.vetoes.pending", open.len(), colors))
                .child(veto_rows(&open, event, state, d, cx)),
        );
    }
    if !settled.is_empty() {
        let mut panel = page_panel(colors).child(veto_title(
            "tournaments.vetoes.settled",
            settled.len(),
            colors,
        ));
        // Sorted by round already, so each round is one run of rows. The
        // latest is open, the ones before it open on demand.
        let rounds = settled
            .chunk_by(|a, b| a.round == b.round && a.bracket == b.bracket)
            .collect::<Vec<_>>();
        let several = rounds.len() > 1;
        panel = panel.child(div().flex().flex_col().gap(px(6.)).children(
            rounds.into_iter().enumerate().map(|(index, rows)| {
                if !several {
                    return decided_rows(rows, event, state, d, cx);
                }
                let key = format!("veto:{}:{}", rows[0].bracket.as_wire(), rows[0].round);
                let open = d.toggled(&key, cx) != (index == 0);
                let hover = colors.text.opacity(0.14);
                // The round is a band, what was decided in it lies below on
                // the darker ground.
                div()
                    .rounded(colors.radius("md"))
                    .border_1()
                    .border_color(colors.border)
                    .overflow_hidden()
                    .bg(colors.bg)
                    .child(
                        div()
                            .id(SharedString::from(key.clone()))
                            .role(Role::Button)
                            .aria_expanded(open)
                            .flex()
                            .items_center()
                            .gap(colors.space(2))
                            .h(px(42.))
                            .px(px(12.))
                            .bg(colors.text.opacity(0.08))
                            .cursor_pointer()
                            .hover(move |style| style.bg(hover))
                            .text_size(px(14.))
                            .child(
                                crate::theme::icon(if open {
                                    "chevronDown"
                                } else {
                                    "chevronRight"
                                })
                                .size(px(14.))
                                .text_color(colors.muted),
                            )
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(event_match_label(event, rows[0])),
                            )
                            .child(muted(rows.len().to_string(), colors).text_size(px(12.)))
                            .on_click(d.toggle(&key)),
                    )
                    .when(open, |group| {
                        group.child(
                            decided_rows(rows, event, state, d, cx)
                                .px(px(8.))
                                .py(px(4.)),
                        )
                    })
            }),
        ));
        main = main.child(panel);
    }
    let figures = veto_statistics(event, state, d, cx);
    div()
        .flex()
        .items_start()
        .gap(colors.space(4))
        .when(d.narrow, |page| page.flex_col())
        .child(if d.narrow {
            main.w_full()
        } else {
            main.flex_1()
        })
        .children(figures.map(|figures| {
            if d.narrow {
                figures.w_full()
            } else {
                figures
                    .w(relative(0.34))
                    .min_w(px(260.))
                    .max_w(px(400.))
                    .flex_none()
            }
        }))
}

fn veto_title(key: &'static str, count: usize, colors: &Tokens) -> Div {
    div()
        .flex()
        .items_baseline()
        .gap(colors.space(2))
        .child(panel_label(key, t(key), colors))
        .child(muted(count.to_string(), colors))
}

/// What the vetoes of one round came to: the maps of each match in the order of
/// its games, in columns. Who played is on hover and in the details.
fn decided_rows(
    rows: &[&TourneyMatch],
    event: &Tourney,
    state: &AppState,
    d: &DetailContext<'_>,
    cx: &App,
) -> Div {
    let colors = d.colors;
    let decided = rows
        .iter()
        .map(|m| {
            // What is still hidden stays hidden here too.
            let run = m.veto.as_ref().filter(|_| !d.display.masked(m));
            run.map_or_else(Vec::new, |run| {
                run.picks
                    .iter()
                    .map(|pick| pick.map.as_str())
                    .chain(run.decider.iter().map(|pick| pick.map.as_str()))
                    .collect::<Vec<_>>()
            })
        })
        .collect::<Vec<_>>();
    let columns = decided.iter().map(Vec::len).max().unwrap_or(0).max(1);
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .children(
            rows.iter()
                .zip(decided)
                .enumerate()
                .map(|(index, (m, ids))| {
                    let hint = matchup(event, m, d.display);
                    let blank = columns - ids.len().max(1).min(columns);
                    div()
                        .id((ElementId::from("veto"), SharedString::from(m.id.clone())))
                        .aria_label(hint.clone())
                        .tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(hint.clone())
                                .build(window, cx)
                        })
                        .flex()
                        .items_center()
                        .gap(colors.space(3))
                        .min_h(px(56.))
                        .py(px(6.))
                        .px(px(6.))
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .when(index > 0, |row| {
                            row.border_t_1().border_color(colors.border)
                        })
                        .child(
                            muted((m.index + 1).to_string(), colors)
                                .w(px(20.))
                                .flex_none()
                                .text_right()
                                .text_size(px(12.)),
                        )
                        // A veto that was never finished says so in place of its maps.
                        .when(ids.is_empty(), |row| {
                            row.child(muted("\u{2013}".to_owned(), colors).flex_1().min_w_0())
                        })
                        .children(
                            ids.into_iter()
                                .map(|id| map_line(event, id, px(44.), state, d, cx).flex_1()),
                        )
                        .children((0..blank).map(|_| div().flex_1()))
                        .child(veto_details(event, m, d).ghost())
                }),
        )
}

/// A map in a line: its picture beside its name.
fn map_line(
    event: &Tourney,
    id: &str,
    side: Pixels,
    state: &AppState,
    d: &DetailContext<'_>,
    cx: &App,
) -> Div {
    div()
        .flex()
        .items_center()
        .min_w_0()
        .gap(d.colors.space(2))
        .child(maps::thumbnail(event, id, state, d, cx).size(side))
        .child(div().min_w_0().truncate().child(maps::map_name(event, id)))
}

fn veto_details(event: &Tourney, m: &TourneyMatch, d: &DetailContext<'_>) -> Button {
    let owed = owed(event, m);
    let (core, ui) = (d.core.clone(), d.ui.clone());
    let (event_id, id) = (event.id.clone(), m.id.clone());
    let title = event_match_label(event, m);
    button(
        "details",
        if owed > 0 {
            t_count("tournaments.matches.yourVeto", i64::from(owed))
        } else {
            t("tournaments.matches.details")
        },
    )
    .h(px(28.))
    .flex_none()
    .on_click(move |_, window, cx| {
        open_details(
            core.clone(),
            ui.clone(),
            event_id.clone(),
            id.clone(),
            title.clone(),
            window,
            cx,
        );
    })
}

/// One line per veto under way: its round, who plays, the maps so far, where it
/// stands, and the way to all of it.
fn veto_rows(
    rows: &[&TourneyMatch],
    event: &Tourney,
    state: &AppState,
    d: &DetailContext<'_>,
    cx: &App,
) -> Div {
    let colors = d.colors;
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .children(rows.iter().enumerate().map(|(index, m)| {
            let owed = owed(event, m);
            let round = event_match_label(event, m);
            let decided = m
                .veto
                .as_ref()
                .filter(|_| !d.display.masked(m))
                .map(|run| {
                    run.picks
                        .iter()
                        .map(|pick| pick.map.as_str())
                        .chain(run.decider.iter().map(|pick| pick.map.as_str()))
                        .collect::<Vec<_>>()
                })
                .filter(|ids| !ids.is_empty());
            div()
                .id((ElementId::from("veto"), SharedString::from(m.id.clone())))
                .flex()
                .items_center()
                .gap(colors.space(3))
                .min_h(px(52.))
                .py(px(8.))
                .px(px(6.))
                .text_size(px(13.))
                .line_height(px(18.))
                .when(index > 0, |row| {
                    row.border_t_1().border_color(colors.border)
                })
                .child(
                    muted(round, colors)
                        .w(px(96.))
                        .flex_none()
                        .truncate()
                        .text_size(px(12.)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(matchup(event, m, d.display)),
                        )
                        .children(decided.map(|ids| {
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_x(colors.space(3))
                                .gap_y(px(4.))
                                .pt(px(6.))
                                .text_size(px(12.))
                                .text_color(colors.muted)
                                .children(
                                    ids.into_iter()
                                        .map(|id| map_line(event, id, px(36.), state, d, cx)),
                                )
                        })),
                )
                .child(
                    muted(status(event, m, d.display), colors)
                        .flex_none()
                        .text_size(px(12.)),
                )
                .child(veto_details(event, m, d).map(|button| {
                    if owed > 0 {
                        button.primary()
                    } else {
                        button.ghost()
                    }
                }))
        }))
}

/// One part of the match details under its own title.
fn detail_section(id: &'static str, title: String, colors: &Tokens) -> Div {
    page_panel(colors).p(px(16.)).child(
        panel_label(id, title, colors)
            .text_size(px(14.))
            .line_height(px(20.)),
    )
}

/// The team on one side, unless who it is would give a hidden result away.
fn shown_team<'a>(
    event: &'a Tourney,
    m: &TourneyMatch,
    d: &DetailContext<'_>,
    slot: i32,
) -> Option<&'a faf_domain::state::tourney::TourneyTeam> {
    let id = if slot == 1 { &m.team1 } else { &m.team2 };
    let hidden = feeder(event, m, slot).is_some_and(|(source, _)| d.display.masked(source))
        && !d.display.matchup_shown(&event.id, m);
    id.as_deref()
        .filter(|_| !hidden)
        .and_then(|id| event.team(id))
}

/// The account of the one player a team of a 1v1 is made of.
fn solo_profile<'a>(
    event: &Tourney,
    team: &faf_domain::state::tourney::TourneyTeam,
    state: &'a TourneyState,
) -> Option<&'a PlayerSummary> {
    state.profile_of(event.player(team.player_ids.first()?)?)
}

/// The match at a glance: both sides, the score between them, and below it
/// where the match stands.
fn scoreboard(
    event: &Tourney,
    m: &TourneyMatch,
    state: &TourneyState,
    d: &DetailContext<'_>,
) -> Div {
    let colors = d.colors;
    let decided = m.status == MatchStatus::Done && !d.display.masked(m) && m.winner.is_some();
    let side = |slot: i32, id: Option<&str>| {
        let won = decided && id.is_some() && m.winner.as_deref() == id;
        // One player is a team of their own: the rating says more than that
        // they are its captain.
        let note = shown_team(event, m, d, slot).and_then(|team| {
            if event.team_size == 1 {
                let rating = solo_profile(event, team, state)?.headline_rating()?;
                return Some(rating.to_string());
            }
            let captain = event.player(team.captain_id.as_deref()?)?;
            Some(format!(
                "{} · {}",
                t("tournaments.matches.captain"),
                captain.name
            ))
        });
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .map(|side| {
                if slot == 1 {
                    side.items_end().text_right()
                } else {
                    side.items_start()
                }
            })
            .child(
                // The names stand next to the score, the avatars outside them.
                div()
                    .max_w_full()
                    .flex()
                    .when(slot == 2, |line| line.flex_row_reverse())
                    .items_center()
                    .gap(px(10.))
                    .children(
                        shown_team(event, m, d, slot)
                            .filter(|_| event.team_size == 1)
                            .and_then(|team| solo_profile(event, team, state))
                            .filter(|profile| !profile.avatar_url.is_empty())
                            .map(|profile| {
                                shared::avatar_slot(Some(profile), colors)
                                    .w(px(48.))
                                    .h(px(24.))
                            }),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(20.))
                            .line_height(px(28.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(decided && !won, |name| name.text_color(colors.muted))
                            .child(match_slot(event, m, d.display, slot, id)),
                    ),
            )
            .children(note.map(|note| {
                muted(note, colors)
                    .max_w_full()
                    .truncate()
                    .text_size(px(12.))
                    .line_height(px(18.))
            }))
    };
    let score = match_score(m, d.display);
    let facts = present::join_facts([
        status(event, m, d.display),
        t_args(
            "tournaments.matches.bestOf",
            &[("count", &m.best_of.to_string())],
        ),
    ]);
    page_panel(colors)
        .flex_row()
        .items_start()
        .gap(px(24.))
        .child(side(1, m.team1.as_deref()))
        .child(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .line_height(px(28.))
                        .font_weight(FontWeight::BOLD)
                        .map(|cell| match score {
                            Some(score) => cell.text_size(px(24.)).child(score),
                            None => cell
                                .text_size(px(16.))
                                .text_color(colors.muted)
                                .child(t("tournaments.swiss.vs")),
                        }),
                )
                .child(muted(facts, colors).text_size(px(12.)).line_height(px(18.))),
        )
        .child(side(2, m.team2.as_deref()))
}

/// Everything about one match: who plays and how it stands, what can be done
/// now, then the vetoes, the games and the players, each in a part of its own.
/// What only an organiser changes comes last.
fn detail(
    event: &Tourney,
    m: &TourneyMatch,
    state: &AppState,
    d: &DetailContext<'_>,
    organiser: bool,
    (armed, cx): (Option<&ArmedVeto>, &Context<MatchDetails>),
) -> Div {
    let colors = d.colors;
    let masked = d.display.masked(m);
    let busy = match_busy(&state.tourney, m);
    let steps = next_steps(event, m, &state.tourney, d, organiser, cx);
    // The vetoes come first over the whole width, below them the games beside
    // who played them.
    let vetoes = has_veto(event, m).then(|| {
        if masked {
            muted(t("tournaments.display.vetoHidden"), colors)
        } else {
            veto_panel(event, m, state, d, organiser, armed, cx)
        }
    });
    let played = [
        games_section(event, m, state, d, cx),
        players_section(event, m, &state.tourney, d, cx),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    stack(colors)
        .gap(px(16.))
        .child(scoreboard(event, m, &state.tourney, d))
        .when(!steps.is_empty(), |body| {
            body.child(actions(colors).children(steps))
        })
        .children(pending_report(event, m, d, busy))
        .children(vetoes)
        .when(!played.is_empty(), |body| {
            body.child(side_by_side(d).children(played.into_iter().map(|part| part.flex_1())))
        })
        .when(organiser, |body| {
            body.children(organiser_section(event, m, d, busy))
        })
}

/// What the reader can do with the match, the likeliest first.
fn next_steps(
    event: &Tourney,
    m: &TourneyMatch,
    state: &TourneyState,
    d: &DetailContext<'_>,
    organiser: bool,
    cx: &App,
) -> Vec<AnyElement> {
    let owner = d.ui.read(cx).owner.clone();
    let busy = match_busy(state, m);
    let mut steps = Vec::new();
    let report_as_organiser = organiser && event.may_report(m);
    let submit_as_player = event.may_submit(m) && (!event.viewer.organiser || organiser);
    if !d.display.masked(m) && (report_as_organiser || submit_as_player) {
        let core = d.core.clone();
        let entry = m.clone();
        let event_id = event.id.clone();
        // Correcting a finished match is not the next step; reporting is.
        let correct = report_as_organiser && m.status == MatchStatus::Done;
        steps.push(
            button(
                "report-match",
                t(if busy {
                    "tournaments.match.reporting"
                } else if !report_as_organiser {
                    "tournaments.match.submitScore"
                } else if correct {
                    "tournaments.match.correct"
                } else {
                    "tournaments.match.report"
                }),
            )
            .when(!correct, |button| button.primary())
            .disabled(busy)
            .on_click(move |_, window, cx| {
                open_report(
                    core.clone(),
                    event_id.clone(),
                    entry.clone(),
                    report_as_organiser,
                    window,
                    cx,
                );
            })
            .into_any_element(),
        );
    }
    if may_host(event, m, organiser) {
        let title = host_title(event, m);
        let core = d.core.clone();
        steps.push(
            button("host-match", t("tournaments.match.host"))
                .tooltip(crate::i18n::label("tournaments.match.hostHint"))
                .on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    host_match(&core, title.clone(), cx);
                })
                .into_any_element(),
        );
    }
    if may_open_chat(event, m, organiser) {
        let owner = owner.clone();
        let event_id = event.id.clone();
        let match_id = m.id.clone();
        steps.push(
            button("chat-match", t("tournaments.chat.matchChat"))
                .on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    open_match_chat(&owner, &event_id, &match_id, cx);
                })
                .into_any_element(),
        );
    }
    if d.display.streamer
        && (1..=2)
            .any(|slot| feeder(event, m, slot).is_some_and(|(source, _)| d.display.masked(source)))
    {
        let event_id = event.id.clone();
        let id = m.id.clone();
        steps.push(
            button(
                "tourney-reveal-matchup",
                t(if d.display.matchup_shown(&event.id, m) {
                    "tournaments.display.hideMatchup"
                } else {
                    "tournaments.display.showMatchup"
                }),
            )
            .on_click(move |_, _, cx| {
                let _ = owner.update(cx, |view, cx| {
                    view.display.toggle_matchup(&event_id, &id, cx);
                    cx.notify();
                });
            })
            .into_any_element(),
        );
    }
    steps
}

/// A score one side entered and the other has still to confirm.
fn pending_report(
    event: &Tourney,
    m: &TourneyMatch,
    d: &DetailContext<'_>,
    busy: bool,
) -> Option<Div> {
    let colors = d.colors;
    // Each game's winner is the result, so this waits for the result to be
    // shown (#866).
    let report = m.pending_report.as_ref().filter(|_| !d.display.masked(m))?;
    let who = if report.by_name.is_empty() {
        &report.by_team
    } else {
        &report.by_name
    };
    let score = format!("{}–{}", report.score1, report.score2);
    let text = t_args(
        "tournaments.match.awaiting",
        &[("who", who), ("score", &score)],
    );
    let may_answer = event.may_confirm(m) && (!d.display.player_view || !event.viewer.organiser);
    Some(
        page_panel(colors)
            .p(px(16.))
            .border_color(colors.warn.opacity(0.5))
            .child(
                actions(colors)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(text.clone()),
                    )
                    .when(may_answer, |row| {
                        row.children(
                            [
                                (true, "tournaments.match.confirm"),
                                (false, "tournaments.match.reject"),
                            ]
                            .map(|(accept, key)| {
                                confirm(
                                    key,
                                    key,
                                    text.clone(),
                                    TourneyWrite::AnswerReport {
                                        tournament_id: event.id.clone(),
                                        match_id: m.id.clone(),
                                        accept,
                                    },
                                    busy,
                                    d.core,
                                )
                            }),
                        )
                    }),
            )
            .when(!report.games.is_empty(), |section| {
                section.child(games::games_table(
                    "pending-games",
                    &games::game_lines(event, &report.games),
                    Some(d.core),
                    colors,
                ))
            }),
    )
}

/// Parts of the details next to each other, or below each other in a window too
/// narrow for that.
fn side_by_side(d: &DetailContext<'_>) -> Div {
    div()
        .flex()
        .gap(px(16.))
        .when(d.narrow, |parts| parts.flex_col())
}

/// The games played, and the replays no game in the table has already: a line
/// each, their buttons under each other.
fn games_section(
    event: &Tourney,
    m: &TourneyMatch,
    state: &AppState,
    d: &DetailContext<'_>,
    cx: &App,
) -> Option<Div> {
    let colors = d.colors;
    if d.display.masked(m) {
        return None;
    }
    let uids = |ids: &[String]| {
        ids.iter()
            .filter(|id| !m.games.iter().any(|game| game.replay == **id))
            .filter_map(|id| {
                id.chars()
                    .filter(char::is_ascii_digit)
                    .collect::<String>()
                    .parse::<i32>()
                    .ok()
                    .filter(|&uid| uid > 0)
            })
            .collect::<Vec<_>>()
    };
    let (decided, draws) = (uids(&m.replay_ids), uids(&m.draw_replay_ids));
    if m.games.is_empty() && decided.is_empty() && draws.is_empty() {
        return None;
    }
    // One replay for each point scored: they are the games in their order, and
    // each was played on the map the veto gave it.
    let scored = m.score1.unwrap_or(0).max(0) + m.score2.unwrap_or(0).max(0);
    let run = (m.veto.as_ref())
        .filter(|_| event.veto.enabled && m.games.is_empty() && decided.len() as i32 == scored);
    let numbered = m.games.is_empty();
    let lines = decided
        .into_iter()
        .enumerate()
        .map(|(index, uid)| {
            let number = index as i32 + 1;
            let label = if numbered {
                t_args("tournaments.veto.game", &[("game", &number.to_string())])
            } else {
                t("tournaments.games.replay")
            };
            let map = run
                .and_then(|run| game_map(event, run, number))
                .map(|(id, _)| id);
            (label, map, uid)
        })
        .chain(
            draws
                .into_iter()
                .map(|uid| (t("tournaments.games.draw"), None, uid)),
        )
        .collect::<Vec<_>>();
    Some(
        detail_section(
            "match-games-heading",
            t("tournaments.matches.replays"),
            colors,
        )
        .when(!m.games.is_empty(), |section| {
            section.child(games::games_table(
                "match-games",
                &games::game_lines(event, &m.games),
                Some(d.core),
                colors,
            ))
        })
        .when(!lines.is_empty(), |section| {
            section.child(
                div()
                    .flex()
                    .flex_col()
                    .children(
                        lines
                            .into_iter()
                            .enumerate()
                            .map(|(index, (label, map, uid))| {
                                let core = d.core.clone();
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(16.))
                                    .h(px(48.))
                                    .text_size(px(13.))
                                    .when(index > 0, |line| {
                                        line.border_t_1().border_color(colors.border)
                                    })
                                    .child(
                                        div()
                                            .w(px(80.))
                                            .flex_none()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(label),
                                    )
                                    .child(div().flex_1().min_w_0().children(
                                        map.map(|id| map_line(event, id, px(36.), state, d, cx)),
                                    ))
                                    .child(
                                        button(("watch-replay", index), uid.to_string())
                                            .w(px(140.))
                                            .flex_none()
                                            .icon(crate::theme::icon("play").size(px(13.)))
                                            .accessibility_label(crate::i18n::label(
                                                "tournaments.matches.watchReplay",
                                            ))
                                            .on_click(move |_, _, cx| {
                                                core.read(cx)
                                                    .dispatch(ReplayCommand::WatchVault { uid })
                                            }),
                                    )
                            }),
                    ),
            )
        }),
    )
}

/// Who plays for the two teams, side by side. In a 1v1 the scoreboard has said
/// it all.
fn players_section(
    event: &Tourney,
    m: &TourneyMatch,
    state: &TourneyState,
    d: &DetailContext<'_>,
    cx: &App,
) -> Option<Div> {
    if event.team_size == 1 {
        return None;
    }
    let colors = d.colors;
    let teams = [1, 2].map(|slot| shown_team(event, m, d, slot));
    if teams.iter().all(Option::is_none) {
        return None;
    }
    Some(
        detail_section(
            "match-players-heading",
            t("tournaments.section.players"),
            colors,
        )
        .child(div().flex().items_start().gap(px(24.)).children(
            teams.into_iter().enumerate().map(|(side, team)| {
                let players = team.map(|team| event.members(team)).unwrap_or_default();
                let empty = team.is_some() && players.is_empty();
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .children(team.map(|team| {
                        div()
                            .truncate()
                            .pb(px(6.))
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(team.display_name(&event.players))
                    }))
                    .when(empty, |list| {
                        list.child(muted(t("tournaments.matches.noPlayers"), colors))
                    })
                    .children(players.into_iter().enumerate().map(|(index, player)| {
                        let profile = state.profile_of(player);
                        let captain = team.is_some_and(|team| {
                            team.captain_id.as_deref() == Some(player.id.as_str())
                        });
                        div()
                            .flex()
                            .items_center()
                            .gap(colors.space(2))
                            .h(px(34.))
                            .border_t_1()
                            .border_color(colors.border)
                            .text_size(px(13.))
                            .child(div().flex_1().min_w_0().child(shared::entrant_name_unrated(
                                ("match-player", side * 100 + index),
                                &player.name,
                                player.faf_id,
                                profile,
                                d.core,
                                cx,
                            )))
                            .when(captain, |row| {
                                row.child(
                                    muted(t("tournaments.matches.captain"), colors)
                                        .flex_none()
                                        .text_size(px(11.)),
                                )
                            })
                            .child(shared::rating_cell(profile, colors))
                    }))
            }),
        )),
    )
}

/// What an organiser can change about the match. `None` when nothing is left
/// to change.
fn organiser_section(
    event: &Tourney,
    m: &TourneyMatch,
    d: &DetailContext<'_>,
    busy: bool,
) -> Option<Div> {
    let colors = d.colors;
    let mut buttons = Vec::new();
    let mut notes = Vec::new();
    if event.may_set_match_best_of(m) {
        let choices = [1, 3, 5, 7]
            .into_iter()
            .map(|best_of| {
                (
                    t_args(
                        "tournaments.matches.bestOf",
                        &[("count", &best_of.to_string())],
                    ),
                    admin(
                        event,
                        TourneyAdmin::MatchBestOf {
                            match_id: m.id.clone(),
                            best_of,
                        },
                    ),
                )
            })
            .collect();
        buttons.push(
            teams::choose_button(
                "best-of",
                "tournaments.matches.setBestOf",
                t("tournaments.matches.setBestOf"),
                choices,
                busy,
                d.core,
            )
            .tooltip(crate::i18n::label("tournaments.matches.setBestOfHint")),
        );
    }
    if m.is_playable()
        && m.status != MatchStatus::Done
        && event.veto.enabled
        && !event.map_pools.is_empty()
    {
        let pool_of = |key: &str| {
            event
                .pool_assign
                .iter()
                .find(|assigned| assigned.round == key)
                .and_then(|assigned| {
                    event
                        .map_pools
                        .iter()
                        .find(|pool| pool.id == assigned.pool_id)
                })
        };
        let round_pool = pool_of(&format!("{}:{}", m.bracket.as_wire(), m.round))
            .map_or_else(|| "-".to_owned(), |pool| pool.name.clone());
        let own_pool = pool_of(&format!("match:{}", m.id));
        let choices = std::iter::once((
            t_args("tournaments.matches.poolOfRound", &[("pool", &round_pool)]),
            String::new(),
        ))
        .chain(event.map_pools.iter().map(|pool| {
            (
                t_args(
                    "tournaments.matches.poolOption",
                    &[
                        ("name", &pool.name),
                        ("bo", &pool.best_of.unwrap_or(1).to_string()),
                        ("count", &pool.map_ids.len().to_string()),
                    ],
                ),
                pool.id.clone(),
            )
        }))
        .map(|(label, pool_id)| {
            (
                label,
                TourneyWrite::AssignPool {
                    tournament_id: event.id.clone(),
                    round_key: format!("match:{}", m.id),
                    pool_id,
                },
            )
        })
        .collect();
        buttons.push(teams::choose_button(
            "match-pool",
            "tournaments.matches.poolLabel",
            t("tournaments.matches.poolLabel"),
            choices,
            busy,
            d.core,
        ));
        if own_pool.is_some_and(|pool| pool.best_of.unwrap_or(1) != m.best_of) {
            notes.push(div().text_color(colors.color("warn-text")).child(t_args(
                "tournaments.matches.poolLengthDiffers",
                &[("bo", &m.best_of.to_string())],
            )));
        }
        if m.veto.as_ref().is_some_and(|run| run.step_index > 0) {
            notes.push(muted(t("tournaments.matches.poolVetoStarted"), colors));
        }
    }
    let slots = (!d.display.masked(m)
        && matches!(m.status, MatchStatus::Waiting | MatchStatus::Ready)
        && !m.has_games())
    .then(|| slot_controls(event, m, d, busy));
    if buttons.is_empty() && slots.is_none() {
        return None;
    }
    Some(
        detail_section(
            "match-manage-heading",
            t("tournaments.section.manage"),
            colors,
        )
        .when(!buttons.is_empty(), |section| {
            section.child(actions(colors).children(buttons))
        })
        .children(notes.into_iter().map(|note| note.text_size(px(12.))))
        .children(slots),
    )
}

/// Open the Play tab's host form prefilled for a bracket match.
pub(super) fn host_match(core: &Entity<Core>, title: String, cx: &mut App) {
    let core = core.read(cx);
    let mode = core.dispatch_and_wait(LobbyCommand::SetPlayMode {
        mode: PlayMode::Custom,
    });
    let navigate = core.dispatch_and_wait(NavCommand::Select { tab: Tab::Play });
    let prefill = core.dispatch_and_wait(LobbyCommand::PrepareHost { title });
    cx.spawn(async move |_| {
        if mode.await.is_ok() && navigate.await.is_ok() {
            let _ = prefill.await;
        }
    })
    .detach();
}

/// Switch the event to its Chat section with this match's room open.
pub(super) fn open_match_chat(
    owner: &WeakEntity<TournamentsView>,
    event_id: &str,
    match_id: &str,
    cx: &mut App,
) {
    let read = TourneyRead::OpenRoom {
        tournament_id: event_id.to_owned(),
        room_id: format!("match:{match_id}"),
    };
    let _ = owner.update(cx, |view, cx| {
        view.frame.open_section(Section::Chat);
        view.dispatch(read, cx);
        cx.notify();
    });
}

/// Who may host this match: its two sides and whoever runs the event.
pub(super) fn may_host(event: &Tourney, m: &TourneyMatch, organiser: bool) -> bool {
    m.is_playable() && event.status == TourneyStatus::Running && (own_match(event, m) || organiser)
}

/// Who may open this match's chat room.
pub(super) fn may_open_chat(event: &Tourney, m: &TourneyMatch, organiser: bool) -> bool {
    event.viewer.logged_in
        && (own_match(event, m) || organiser || event.viewer.caster)
        && m.team1.is_some()
        && m.team2.is_some()
}

fn own_match(event: &Tourney, m: &TourneyMatch) -> bool {
    event
        .viewer
        .member_team_id
        .as_deref()
        .is_some_and(|id| [m.team1.as_deref(), m.team2.as_deref()].contains(&Some(id)))
}

pub(super) fn open_details(
    core: Entity<Core>,
    ui: Entity<DetailUi>,
    event_id: String,
    match_id: String,
    title: String,
    window: &mut Window,
    cx: &mut App,
) {
    open_match_dialog(core, ui, event_id, match_id, (title, false), window, cx);
}

pub(super) fn open_match_dialog(
    core: Entity<Core>,
    ui: Entity<DetailUi>,
    event_id: String,
    match_id: String,
    (title, veto_only): (String, bool),
    window: &mut Window,
    cx: &mut App,
) {
    let owner = ui.read(cx).owner.clone();
    let view = cx.new(|cx| {
        let core_updates = cx.subscribe(&core, |_, _, event: &StateChanged, cx| {
            // The maps bring the pictures in the veto.
            if event.touches(Slice::Tourney)
                || event.touches(Slice::Maps)
                || event.touches(Slice::MapGenerator)
            {
                cx.notify();
            }
        });
        let display_updates = owner
            .upgrade()
            .map(|owner| cx.observe(&owner, |_, _, cx| cx.notify()));
        MatchDetails {
            core,
            ui,
            owner,
            event_id,
            match_id,
            armed: None,
            veto_only,
            _core_updates: core_updates,
            _display_updates: display_updates,
        }
    });
    window.open_dialog(cx, move |dialog, window, cx| {
        crate::controls::dialog_frame(dialog, cx)
            .title(title.clone())
            .width(px(1200.).min(window.viewport_size().width - px(32.)))
            .child(view.clone())
    });
}

fn slot_controls(event: &Tourney, entry: &TourneyMatch, d: &DetailContext<'_>, busy: bool) -> Div {
    let colors = d.colors;
    panel(colors)
        .child(heading(
            "tourney-match-slot-heading",
            t("tournaments.matches.slotsSummary"),
        ))
        .child(muted(t("tournaments.matches.slotsHint"), colors))
        .children(
            [(1, entry.team1.as_deref()), (2, entry.team2.as_deref())].map(|(slot, current)| {
                let label = t_args(
                    "tournaments.matches.slotLabel",
                    &[("number", &slot.to_string())],
                );
                let change = |team_id: Option<String>| {
                    admin(
                        event,
                        TourneyAdmin::SetMatchTeam {
                            match_id: entry.id.clone(),
                            slot,
                            team_id,
                        },
                    )
                };
                let choices = std::iter::once((t("tournaments.matches.slotEmpty"), None))
                    .chain(
                        event
                            .teams
                            .iter()
                            .filter(|team| entry.division == 0 || team.division == entry.division)
                            .map(|team| (name_of(event, Some(&team.id)), Some(team.id.clone()))),
                    )
                    .filter(|(_, id)| id.as_deref() != current)
                    .map(|(name, id)| (name, change(id)))
                    .collect::<Vec<_>>();
                actions(colors)
                    .id(("match-slot", slot as usize))
                    .child(
                        div()
                            .flex_1()
                            .child(format!("{label} · {}", name_of(event, current))),
                    )
                    .child(teams::choose_button(
                        "replace-slot",
                        "tournaments.matches.slotsSummary",
                        label,
                        choices,
                        busy,
                        d.core,
                    ))
                    .child(confirm(
                        "slot-bye",
                        "tournaments.matches.slotBye",
                        t("tournaments.matches.slotByeConfirm"),
                        change(Some("BYE".into())),
                        busy,
                        d.core,
                    ))
            }),
        )
}

struct MatchDetails {
    core: Entity<Core>,
    ui: Entity<DetailUi>,
    owner: WeakEntity<TournamentsView>,
    event_id: String,
    match_id: String,
    armed: Option<ArmedVeto>,
    veto_only: bool,
    _core_updates: Subscription,
    _display_updates: Option<Subscription>,
}

#[derive(Clone, PartialEq, Eq)]
enum ArmedVeto {
    Map(i32, PoolAction, String, String),
    Faction(i32, i32, TourneyFaction),
}

fn arm_or_confirm(armed: &mut Option<ArmedVeto>, choice: &ArmedVeto) -> bool {
    if armed.as_ref() == Some(choice) {
        *armed = None;
        true
    } else {
        *armed = Some(choice.clone());
        false
    }
}

impl MatchDetails {
    fn arm_veto(&mut self, choice: &ArmedVeto, command: &TourneyWrite, cx: &mut Context<Self>) {
        let display = self.owner.upgrade().map(|owner| &owner.read(cx).display);
        let valid = self.core.read(cx).read(|state| {
            let state = &state.tourney;
            let Some(event) = state.open_event().filter(|event| event.id == self.event_id) else {
                return false;
            };
            let Some(entry) = event.matches.iter().find(|entry| entry.id == self.match_id) else {
                return false;
            };
            let Some(display) = display else { return false };
            if match_busy(state, entry)
                || event.status != TourneyStatus::Running
                || entry.status == MatchStatus::Done
                || display.masked(entry)
            {
                return false;
            }
            let organiser = event.viewer.organiser && !display.player_view;
            match choice {
                ArmedVeto::Map(step, action, team, map) => {
                    event.veto.enabled
                        && event.may_veto(entry)
                        && (organiser || turn::map_turn(event, entry).is_some())
                        && entry.veto.as_ref().is_some_and(|run| {
                            run.step_index == *step
                                && run.remaining.contains(map)
                                && run.current_turn().is_some_and(|turn| {
                                    turn.team_id == *team && turn.action == *action
                                })
                        })
                }
                ArmedVeto::Faction(number, index, faction) => {
                    event.faction_veto_on()
                        && entry.faction_veto.as_ref().is_some_and(|run| {
                            run.games.iter().any(|game| {
                                game.game == *number
                                    && game.result.is_none()
                                    && game.next.is_some_and(|next| next.index == *index)
                                    && game.mine.as_ref().is_none_or(|mine| {
                                        !mine.bans.contains(faction)
                                            && !mine.picks.contains(faction)
                                    })
                            })
                        })
                }
            }
        });
        if !valid {
            self.armed = None;
            cx.notify();
            return;
        }
        if arm_or_confirm(&mut self.armed, choice) {
            self.core.read(cx).dispatch(command.clone());
        }
        cx.notify();
    }
}

impl Render for MatchDetails {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx);
        let body = self.owner.upgrade().and_then(|owner| {
            let display = &owner.read(cx).display;
            self.core.read(cx).read(|state| {
                let s = &state.tourney;
                let event = s.open_event().filter(|event| event.id == self.event_id)?;
                let m = event.matches.iter().find(|m| m.id == self.match_id)?;
                let d = DetailContext {
                    core: &self.core,
                    display,
                    ui: &self.ui,
                    width: px(1152.),
                    narrow: window.viewport_size().width < px(1060.),
                    narrow_rules: false,
                    colors,
                };
                let organiser = event.viewer.organiser && !display.player_view;
                if self.veto_only {
                    return Some(if display.masked(m) {
                        muted(t("tournaments.display.vetoHidden"), colors)
                    } else {
                        veto_panel(event, m, state, &d, organiser, self.armed.as_ref(), cx)
                    });
                }
                Some(detail(
                    event,
                    m,
                    state,
                    &d,
                    organiser,
                    (self.armed.as_ref(), cx),
                ))
            })
        });
        div()
            .id("tourney-match-dialog-scroll")
            .pr(crate::scrollbars::GUTTER)
            .overflow_y_scrollbar()
            .max_h((window.viewport_size().height - px(180.)).max(px(160.)))
            .child(body.unwrap_or_else(|| muted(t("tournaments.matches.none"), colors)))
    }
}

pub(super) fn host_title(event: &Tourney, m: &TourneyMatch) -> String {
    let tag = match m.bracket {
        BracketSide::Losers => format!("LR{}", m.round),
        BracketSide::Swiss => format!("SR{}", m.round),
        BracketSide::GrandFinal => "GF".into(),
        BracketSide::ThirdPlace => "3rd".into(),
        _ => format!("R{}", m.round),
    };
    let tag = if event.bracket_kind == faf_domain::state::tourney::BracketKind::Swiss
        && (event.playoffs.is_some() || event.stage_two_plan.is_some())
        && matches!(m.bracket, BracketSide::Winners | BracketSide::Losers)
    {
        format!("PO {tag}")
    } else {
        tag
    };
    let side = |id: Option<&str>| {
        id.and_then(|id| event.team(id))
            .map(|team| team.display_name(&event.players))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| t("tournaments.match.undecided"))
    };
    let pairing = format!(
        "{tag}: {} vs {}",
        side(m.team1.as_deref()),
        side(m.team2.as_deref())
    );
    let title = format!("{} {pairing}", event.name.trim())
        .trim_start()
        .to_owned();
    let limit = HostGameConfig::MAX_TITLE_CHARS;
    if title.chars().count() <= limit {
        title
    } else {
        pairing.chars().take(limit).collect()
    }
}

pub(super) fn event_match_label(event: &Tourney, entry: &TourneyMatch) -> String {
    use faf_domain::state::tourney::BracketKind;
    let two_stage = event.bracket_kind == BracketKind::Swiss
        && (event.playoffs.is_some() || event.stage_two_plan.is_some());
    if !two_stage {
        return round_label(entry);
    }
    let double = event
        .playoffs
        .as_ref()
        .map(|p| p.double)
        .or_else(|| event.stage_two_plan.as_ref().map(|p| p.double))
        .unwrap_or_default();
    match entry.bracket {
        BracketSide::ThirdPlace => t("tournaments.playoffs.thirdLabel"),
        BracketSide::GrandFinal if !double => t("tournaments.swiss.final"),
        BracketSide::Winners
            if !double
                && !event.matches.iter().any(|other| {
                    other.bracket == BracketSide::Winners && other.round > entry.round
                }) =>
        {
            t("tournaments.playoffs.finalLabel")
        }
        BracketSide::Winners | BracketSide::Losers => {
            format!(
                "{} · {}",
                t("tournaments.swiss.playoffs"),
                round_label(entry)
            )
        }
        _ => round_label(entry),
    }
}

pub(super) fn round_label(m: &TourneyMatch) -> String {
    match m.bracket {
        BracketSide::GrandFinal => t("tournaments.bracket.grandFinal"),
        BracketSide::ThirdPlace => t("tournaments.bracket.thirdPlace"),
        BracketSide::Decider => t("tournaments.bracket.decider"),
        side @ (BracketSide::QualifierWinners | BracketSide::QualifierLosers) => {
            crate::views::tournaments::shared::qualifier_round(side, m.round)
        }
        _ => t_args(
            "tournaments.bracket.round",
            &[("round", &m.round.to_string())],
        ),
    }
}

pub(super) fn feeder<'a>(
    event: &'a Tourney,
    m: &TourneyMatch,
    slot: i32,
) -> Option<(&'a TourneyMatch, &'static str)> {
    event.matches.iter().find_map(|source| {
        [
            (&source.winner_to, "tournaments.matches.winnerOf"),
            (&source.loser_to, "tournaments.matches.loserOf"),
        ]
        .into_iter()
        .find(|(link, _)| {
            link.as_ref()
                .is_some_and(|link| link.match_id == m.id && link.slot == slot)
        })
        .map(|(_, key)| (source, key))
    })
}

pub(super) fn matchup(event: &Tourney, m: &TourneyMatch, display: &TourneyDisplay) -> String {
    let name = |id: Option<&str>| {
        (display
            .show_players
            .then(|| shared::display::players_label(event, id))
            .flatten())
        .unwrap_or_else(|| name_of(event, id))
    };
    if m.bracket == BracketSide::FreeForAll {
        return m
            .entrants
            .iter()
            .map(|id| name(Some(id.as_str())))
            .collect::<Vec<_>>()
            .join(" · ");
    }
    let score = match_score(m, display).unwrap_or_else(|| t("tournaments.swiss.vs"));
    format!(
        "{}  {score}  {}",
        match_slot(event, m, display, 1, m.team1.as_deref()),
        match_slot(event, m, display, 2, m.team2.as_deref()),
    )
}

pub(super) fn match_slot(
    event: &Tourney,
    entry: &TourneyMatch,
    display: &TourneyDisplay,
    slot: i32,
    id: Option<&str>,
) -> String {
    // The search goes through every match of the event, and a known team is
    // hidden in streamer mode only.
    let source = (id.is_none() || display.streamer)
        .then(|| feeder(event, entry, slot))
        .flatten();
    if let Some((source, key)) = source {
        if id.is_none() || (display.masked(source) && !display.matchup_shown(&event.id, entry)) {
            return t_args(key, &[("match", &match_table_label(event, source))]);
        }
    }
    (display
        .show_players
        .then(|| shared::display::players_label(event, id))
        .flatten())
    .unwrap_or_else(|| name_of(event, id))
}

fn match_table_label(event: &Tourney, entry: &TourneyMatch) -> String {
    use faf_domain::state::tourney::BracketKind;
    if matches!(
        entry.bracket,
        BracketSide::GrandFinal | BracketSide::ThirdPlace
    ) || (event.bracket_kind == BracketKind::Swiss
        && (event.playoffs.is_some() || event.stage_two_plan.is_some()))
    {
        return event_match_label(event, entry);
    }
    let round_match = format!("R{} M{}", entry.round, entry.index + 1);
    let division = if entry.division > 0 {
        format!("D{} ", entry.division)
    } else {
        String::new()
    };
    let side = match entry.bracket {
        BracketSide::Losers => "LB ",
        BracketSide::Winners if event.bracket_kind == BracketKind::Double => "WB ",
        _ => "",
    };
    format!("{division}{side}{round_match}")
}

pub(super) fn match_score(m: &TourneyMatch, display: &TourneyDisplay) -> Option<String> {
    let display_score = |value: Option<i32>| {
        value.map_or_else(
            || "0".into(),
            |v| {
                if v < 0 {
                    t("tournaments.match.forfeitShort")
                } else {
                    v.to_string()
                }
            },
        )
    };
    if display.masked(m) {
        Some(t("tournaments.display.hidden"))
    } else if m.score1.is_none() && m.score2.is_none() {
        None
    } else {
        Some(format!(
            "{}–{}",
            display_score(m.score1),
            display_score(m.score2)
        ))
    }
}

pub(super) fn status(event: &Tourney, m: &TourneyMatch, display: &TourneyDisplay) -> String {
    t(status_key(event, m, display))
}

fn status_key(event: &Tourney, m: &TourneyMatch, display: &TourneyDisplay) -> &'static str {
    if display.masked(m) {
        "tournaments.display.played"
    } else if event.status == TourneyStatus::Finished && m.status != MatchStatus::Done {
        "tournaments.matches.stateNotPlayed"
    } else if m.status == MatchStatus::Done {
        "tournaments.matches.stateDone"
    } else if m.team1.is_none() || m.team2.is_none() {
        "tournaments.matches.stateWaiting"
    } else if has_veto(event, m) && !veto_settled(event, m) {
        "tournaments.matches.stateVetoes"
    } else if m.status == MatchStatus::Live {
        "tournaments.matches.stateLive"
    } else {
        "tournaments.matches.stateReady"
    }
}

pub(super) fn has_veto(event: &Tourney, m: &TourneyMatch) -> bool {
    (event.veto.enabled && m.veto.is_some())
        || (event.faction_veto_on() && m.faction_veto.is_some())
}

pub(super) fn match_busy(state: &TourneyState, m: &TourneyMatch) -> bool {
    state.is_busy_with(&m.id) || (state.pending.is_some() && state.busy_match_id().is_none())
}

fn veto_settled(event: &Tourney, m: &TourneyMatch) -> bool {
    (!event.veto.enabled || m.veto.as_ref().is_none_or(|run| run.done))
        && (!event.faction_veto_on() || m.faction_veto.as_ref().is_none_or(|run| run.is_settled()))
}

/// A turn the reader is waiting on: the other captain's pick, the next draft step.
const TURN_REFRESH: std::time::Duration = std::time::Duration::from_secs(5);
/// A veto somebody else is running, which a spectator may be following.
const WATCH_REFRESH: std::time::Duration = std::time::Duration::from_secs(30);

/// How often the open event is read again, or `None` for not at all: the
/// web's `tourneyRefreshDelay`. The service has no push stream, so a captain
/// saw the other side's ban or pick only after a restart. The draft and a
/// veto the reader takes part in (or runs as an organiser) are read every
/// 5 s, one between two other teams every 30 s.
pub(in crate::views::tournaments) fn refresh_delay(event: &Tourney) -> Option<std::time::Duration> {
    if event.status == TourneyStatus::Draft {
        return Some(TURN_REFRESH);
    }
    // Both sides known: a later round's veto exists before anybody can act on it.
    let mut running = event.matches.iter().filter(|m| {
        m.team1.is_some() && m.team2.is_some() && has_veto(event, m) && !veto_finished(event, m)
    });
    let team = event.viewer.member_team_id.as_deref();
    let first = running.next()?;
    let plays = |m: &TourneyMatch| {
        team.is_some_and(|team| {
            m.team1.as_deref() == Some(team) || m.team2.as_deref() == Some(team)
        })
    };
    let involved = event.viewer.organiser || plays(first) || running.any(plays);
    Some(if involved {
        TURN_REFRESH
    } else {
        WATCH_REFRESH
    })
}

/// The web's `vetoSettled`: a finished match, or every run it has over.
fn veto_finished(event: &Tourney, m: &TourneyMatch) -> bool {
    m.status == MatchStatus::Done || veto_settled(event, m)
}

pub(super) fn owed(event: &Tourney, m: &TourneyMatch) -> i32 {
    if m.status == MatchStatus::Done {
        return 0;
    }
    i32::from(turn::map_turn(event, m).is_some())
        + m.faction_veto
            .as_ref()
            .filter(|_| event.faction_veto_on())
            .map_or(0, |run| run.games_owed())
}

fn admin(event: &Tourney, change: TourneyAdmin) -> TourneyWrite {
    TourneyWrite::Administer {
        tournament_id: event.id.clone(),
        change,
    }
}

/// How a map came into the series or out of it.
fn veto_act(action: PoolAction) -> String {
    t(if action == PoolAction::Ban {
        "tournaments.veto.logBan"
    } else {
        "tournaments.veto.logPick"
    })
}

/// The map veto of a match: whose turn it is, the maps still to choose from, the
/// maps of the series game by game, and the ones that are out.
fn map_veto(
    event: &Tourney,
    m: &TourneyMatch,
    run: &MatchVeto,
    state: &AppState,
    d: &DetailContext<'_>,
    (organiser, armed): (bool, Option<&ArmedVeto>),
    cx: &Context<MatchDetails>,
) -> Div {
    let colors = d.colors;
    let busy = match_busy(&state.tourney, m);
    let closed = m.status == MatchStatus::Done || event.status != TourneyStatus::Running;
    let current = run.current_turn().filter(|_| !run.done && !closed);
    let can_act = !closed && event.may_veto(m) && (organiser || turn::map_turn(event, m).is_some());
    let sides = organiser && event.may_set_veto_sides(m);
    // With the faction veto beside it, half the width is left.
    let halved = !d.narrow && event.faction_veto_on() && m.faction_veto.is_some();
    // A finished veto speaks through its maps.
    let note = if run.done || current.is_some() {
        None
    } else if closed {
        Some(t("tournaments.veto.closed"))
    } else {
        Some(t("tournaments.veto.waitingForSides"))
    };
    detail_section("tourney-veto-maps", t("tournaments.veto.maps"), colors)
        .children(
            super::bracket::match_pool_name(event, m, organiser)
                .map(|name| muted(name, colors).text_size(px(12.)).mt(px(-10.))),
        )
        .children(note.map(|note| muted(note, colors).text_size(px(13.))))
        .children(
            current
                .as_ref()
                .map(|next| veto_turn(event, run, next, can_act, colors)),
        )
        .when(sides, |section| {
            section
                .when(run.team_a.is_none(), |section| {
                    section.child(muted(t("tournaments.veto.chooseSides"), colors))
                })
                .child(
                    actions(colors).children(
                        [m.team1.as_deref(), m.team2.as_deref()]
                            .into_iter()
                            .flatten()
                            .enumerate()
                            .map(|(i, team_id)| {
                                let core = d.core.clone();
                                let command = TourneyWrite::VetoSetSides {
                                    tournament_id: event.id.clone(),
                                    match_id: m.id.clone(),
                                    team_a: team_id.to_owned(),
                                };
                                button(
                                    ("veto-side", i),
                                    t_args(
                                        "tournaments.veto.makeTeamA",
                                        &[("team", &name_of(event, Some(team_id)))],
                                    ),
                                )
                                .disabled(busy)
                                .on_click(move |_, _, cx| core.read(cx).dispatch(command.clone()))
                            }),
                    ),
                )
        })
        .when(!run.remaining.is_empty() && !run.done, |section| {
            section
                .child(veto_part("tournaments.veto.remaining", colors))
                .child(
                    div()
                        .grid()
                        .grid_cols(even_columns(
                            run.remaining.len(),
                            if halved { 4 } else { 6 },
                        ))
                        .gap(px(12.))
                        .children(run.remaining.iter().enumerate().map(|(i, map_id)| {
                            let name = maps::map_name(event, map_id);
                            let choose = current.as_ref().filter(|_| can_act).map(|turn| {
                                let command = TourneyWrite::VetoAct {
                                    tournament_id: event.id.clone(),
                                    match_id: m.id.clone(),
                                    map_id: map_id.clone(),
                                };
                                let key = ArmedVeto::Map(
                                    run.step_index,
                                    turn.action,
                                    turn.team_id.clone(),
                                    map_id.clone(),
                                );
                                let selected = armed == Some(&key);
                                let label = if selected {
                                    t(if turn.action == PoolAction::Ban {
                                        "tournaments.veto.confirmBan"
                                    } else {
                                        "tournaments.veto.confirmPick"
                                    })
                                } else {
                                    veto_act(turn.action)
                                };
                                button(("veto-map", i), label.clone())
                                    .accessibility_label(format!("{label}: {name}"))
                                    .h(px(28.))
                                    .px(px(6.))
                                    .w_full()
                                    .max_w(px(MAP_CARD))
                                    .text_size(px(12.))
                                    .selected(selected)
                                    .disabled(busy)
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.arm_veto(&key, &command, cx)
                                    }))
                            });
                            veto_card(event, map_id, state, d, cx)
                                .child(map_card_name(name))
                                .children(choose)
                        })),
                )
        })
        .children(veto_games(event, m, run, state, d, cx))
        .when(!run.banned.is_empty(), |section| {
            section
                .child(veto_part("tournaments.veto.banned", colors))
                .child(
                    div()
                        .grid()
                        .grid_cols(even_columns(run.banned.len(), if halved { 3 } else { 4 }))
                        .gap(px(12.))
                        .text_size(px(13.))
                        .children(run.banned.iter().map(|choice| {
                            div()
                                .flex()
                                .items_center()
                                .min_w_0()
                                .gap(px(10.))
                                .child(
                                    maps::thumbnail(event, &choice.map, state, d, cx)
                                        .size(px(44.))
                                        .opacity(0.6),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .line_height(px(18.))
                                        .child(
                                            div()
                                                .truncate()
                                                .child(maps::map_name(event, &choice.map)),
                                        )
                                        .child(
                                            muted(name_of(event, Some(&choice.by)), colors)
                                                .truncate()
                                                .text_size(px(12.)),
                                        ),
                                )
                        })),
                )
        })
        .when(organiser && !closed && run.step_index > 0, |section| {
            section.child(actions(colors).child(confirm(
                "veto-undo",
                "tournaments.veto.undo",
                t("tournaments.veto.undo"),
                TourneyWrite::VetoUndo {
                    tournament_id: event.id.clone(),
                    match_id: m.id.clone(),
                },
                busy,
                d.core,
            )))
        })
}

/// Whose turn it is, and for who can take it, what to do.
fn veto_turn(
    event: &Tourney,
    run: &MatchVeto,
    next: &faf_domain::state::tourney::VetoTurn,
    can_act: bool,
    colors: &Tokens,
) -> Div {
    let ban = next.action == PoolAction::Ban;
    let team = name_of(event, Some(&next.team_id));
    let line = if !can_act {
        t_args(
            if ban {
                "tournaments.veto.turnBan"
            } else {
                "tournaments.veto.turnPick"
            },
            &[("team", &team)],
        )
    } else if event.viewer.member_team_id.as_deref() == Some(next.team_id.as_str()) {
        t("tournaments.veto.yours")
    } else {
        t_args("tournaments.veto.actingFor", &[("team", &team)])
    };
    let what = can_act.then(|| {
        t(if ban {
            "tournaments.veto.chooseBan"
        } else {
            "tournaments.veto.choosePick"
        })
    });
    div()
        .flex()
        .items_center()
        .gap(colors.space(3))
        .px(px(12.))
        .py(px(8.))
        .rounded(colors.radius("md"))
        .bg(if can_act {
            colors.accent.opacity(0.16)
        } else {
            colors.text.opacity(0.07)
        })
        .text_size(px(13.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(line))
                .children(what.map(|what| muted(what, colors).text_size(px(12.)))),
        )
        .child(
            muted(
                t_args(
                    "tournaments.veto.step",
                    &[
                        ("step", &(run.step_index + 1).to_string()),
                        ("total", &run.sequence.len().to_string()),
                    ],
                ),
                colors,
            )
            .flex_none()
            .text_size(px(12.)),
        )
}

/// The small title over one group of maps.
fn veto_part(key: &str, colors: &Tokens) -> Div {
    muted(t(key), colors)
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
}

/// A map as a card: its picture, for the caller to write under.
fn veto_card(event: &Tourney, id: &str, state: &AppState, d: &DetailContext<'_>, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .text_center()
        .min_w_0()
        .gap(px(8.))
        .child(
            // The limit stands around the picture: on the picture itself the
            // card stays as tall as one without a limit would be.
            div().w_full().max_w(px(MAP_CARD)).child(
                maps::thumbnail(event, id, state, d, cx)
                    .w_full()
                    .aspect_ratio(1.)
                    .rounded(d.colors.radius("md")),
            ),
        )
}

/// The widest a map's picture gets on its card.
const MAP_CARD: f32 = 220.;

/// Columns that spread `count` things over the whole width, in rows of much the
/// same length when they do not fit in one of `most`.
fn even_columns(count: usize, most: usize) -> u16 {
    let rows = count.max(1).div_ceil(most);
    count.max(1).div_ceil(rows) as u16
}

/// The map of one game of the series, and who picked it or that it is the
/// decider.
fn game_map<'a>(event: &Tourney, run: &'a MatchVeto, game: i32) -> Option<(&'a str, String)> {
    run.picks
        .iter()
        .enumerate()
        .find(|(index, choice)| choice.game.unwrap_or(*index as i32 + 1) == game)
        .map(|(_, choice)| (choice.map.as_str(), name_of(event, Some(&choice.by))))
        .or_else(|| {
            run.decider
                .as_ref()
                .filter(|decider| decider.game == game)
                .map(|decider| (decider.map.as_str(), t("tournaments.veto.logDecider")))
        })
}

fn map_card_name(name: String) -> Div {
    div()
        .max_w_full()
        .truncate()
        .text_size(px(13.))
        .line_height(px(18.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(name)
}

/// The series game by game: its map and who picked it, "Map not picked yet", or
/// the decider. Without a faction veto only the games that have a map are
/// listed.
fn veto_games(
    event: &Tourney,
    m: &TourneyMatch,
    run: &MatchVeto,
    state: &AppState,
    d: &DetailContext<'_>,
    cx: &App,
) -> Option<Div> {
    let colors = d.colors;
    let map_of = |game: i32| game_map(event, run, game);
    let factions = m.faction_veto.as_ref().filter(|_| event.faction_veto_on());
    let count = m
        .best_of
        .max(run.picks.len() as i32 + i32::from(run.decider.is_some()))
        .max(factions.map_or(0, |run| run.games.len() as i32));
    let games = (1..=count)
        .filter(|game| map_of(*game).is_some() || factions.is_some())
        .collect::<Vec<_>>();
    if games.is_empty() {
        return None;
    }
    let columns = even_columns(games.len(), 5);
    Some(
        stack(colors)
            .child(veto_part("tournaments.veto.picked", colors))
            .child(
                div()
                    .grid()
                    .grid_cols(columns)
                    .gap(px(12.))
                    .children(games.into_iter().map(|game| {
                        let label = t_args("tournaments.veto.game", &[("game", &game.to_string())]);
                        let (card, name, by) = match map_of(game) {
                            Some((map, by)) => (
                                veto_card(event, map, state, d, cx),
                                maps::map_name(event, map),
                                Some(by),
                            ),
                            None => (
                                veto_card(event, "", state, d, cx),
                                t("tournaments.veto.notPickedYet"),
                                None,
                            ),
                        };
                        let facts = present::join_facts([label, by.unwrap_or_default()]);
                        card.child(
                            div().w_full().min_w_0().child(map_card_name(name)).child(
                                muted(facts, colors)
                                    .truncate()
                                    .text_size(px(12.))
                                    .line_height(px(17.)),
                            ),
                        )
                    })),
            ),
    )
}

fn veto_panel(
    event: &Tourney,
    m: &TourneyMatch,
    state: &AppState,
    d: &DetailContext<'_>,
    organiser: bool,
    armed: Option<&ArmedVeto>,
    cx: &Context<MatchDetails>,
) -> Div {
    let colors = d.colors;
    let busy = match_busy(&state.tourney, m);
    let closed = m.status == MatchStatus::Done || event.status != TourneyStatus::Running;
    let mut body = side_by_side(d);
    if let Some(run) = m.veto.as_ref().filter(|_| event.veto.enabled) {
        body = body.child(map_veto(event, m, run, state, d, (organiser, armed), cx).flex_1());
    }
    if let Some(run) = m.faction_veto.as_ref().filter(|_| event.faction_veto_on()) {
        let factions_only = m.veto.is_none() || !event.veto.enabled;
        let own_slot = event.viewer.member_team_id.as_deref().and_then(|mine| {
            if m.team1.as_deref() == Some(mine) {
                Some(1)
            } else if m.team2.as_deref() == Some(mine) {
                Some(2)
            } else {
                None
            }
        });
        body = body.child(
            detail_section(
                "tourney-faction-veto",
                t("tournaments.faction.adminTitle"),
                colors,
            )
            .flex_1()
            .when(factions_only, |p| {
                p.child(muted(t("tournaments.faction.onlyTitle"), colors))
            })
            .children(run.games.iter().enumerate().map(|(index, game)| {
                let mut line = stack(colors)
                    .id(("faction-veto-game", game.game as usize))
                    // A rule across and air on both sides of it: the next game.
                    .when(index > 0, |line| {
                        line.mt(px(4.))
                            .pt(px(16.))
                            .border_t_1()
                            .border_color(colors.border_strong)
                    })
                    .child(faction_game(event, m, game, own_slot, state, d, cx));
                if game.result.is_some() {
                    // The icons beside the players say it.
                } else if closed {
                    line = line.child(muted(t("tournaments.faction.closed"), colors));
                } else if let Some(step) = game.next {
                    let key = if step.action == PoolAction::Ban {
                        "tournaments.faction.ban"
                    } else {
                        "tournaments.faction.pick"
                    };
                    line = line
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(crate::i18n::label("tournaments.faction.yourTurn")),
                        )
                        .child(muted(
                            format!(
                                "{} {}",
                                t(key),
                                t_args(
                                    "tournaments.faction.ordinal",
                                    &[
                                        ("index", &step.index.to_string()),
                                        ("of", &step.of.to_string()),
                                    ]
                                )
                            ),
                            colors,
                        ))
                        .child(actions(colors).children(TourneyFaction::ALL.map(|faction| {
                            let used = game.mine.as_ref().is_some_and(|mine| {
                                mine.bans.contains(&faction) || mine.picks.contains(&faction)
                            });
                            let command = TourneyWrite::FactionVeto {
                                tournament_id: event.id.clone(),
                                match_id: m.id.clone(),
                                game: game.game,
                                faction,
                            };
                            let name = faction_name(faction);
                            let key = ArmedVeto::Faction(game.game, step.index, faction);
                            let selected = armed == Some(&key);
                            let prompt = selected.then(|| {
                                t_args("tournaments.faction.confirm", &[("faction", &name)])
                            });
                            crate::controls::button(faction.as_wire())
                                .h(px(40.))
                                .min_w(px(48.))
                                .px(px(10.))
                                .accessibility_label(prompt.clone().unwrap_or(name.clone()))
                                .tooltip(name)
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(colors.space(2))
                                        .child(faction_mark(faction, 22., cx))
                                        .children(prompt),
                                )
                                .selected(selected)
                                .disabled(busy || used)
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.arm_veto(&key, &command, cx)
                                }))
                        })))
                        .child(muted(
                            format!(
                                "{} {}",
                                t(if step.action == PoolAction::Ban {
                                    "tournaments.faction.noteBan"
                                } else {
                                    "tournaments.faction.notePick"
                                }),
                                t("tournaments.faction.secret")
                            ),
                            colors,
                        ));
                } else if own_slot.is_some_and(|slot| {
                    (if slot == 1 {
                        game.team1_done
                    } else {
                        game.team2_done
                    }) && !(game.team1_done && game.team2_done)
                }) {
                    line = line.child(muted(t("tournaments.faction.youreDone"), colors));
                } else {
                    let waiting = [
                        (game.team1_done, m.team1.as_deref()),
                        (game.team2_done, m.team2.as_deref()),
                    ]
                    .into_iter()
                    .filter(|(done, _)| !*done)
                    .map(|(_, id)| name_of(event, id))
                    .collect::<Vec<_>>();
                    line = line.child(muted(
                        if waiting.is_empty() {
                            t("tournaments.faction.resolving")
                        } else {
                            t_args(
                                "tournaments.faction.waitingOn",
                                &[("teams", &waiting.join(", "))],
                            )
                        },
                        colors,
                    ));
                }
                if organiser && !closed && (game.team1_done || game.team2_done) {
                    let reset = |slot: Option<i32>, team: &str| {
                        (
                            admin(
                                event,
                                TourneyAdmin::FactionReset {
                                    match_id: m.id.clone(),
                                    game: game.game,
                                    slot,
                                },
                            ),
                            t_args(
                                "tournaments.faction.resetConfirm",
                                &[("team", team), ("game", &game.game.to_string())],
                            ),
                        )
                    };
                    let sides = [
                        (1, game.team1_done, m.team1.as_deref()),
                        (2, game.team2_done, m.team2.as_deref()),
                    ];
                    line = line.child(
                        actions(colors)
                            .children(sides.into_iter().filter(|(_, done, _)| *done).map(
                                |(slot, _, id)| {
                                    let team = name_of(event, id);
                                    let (command, question) = reset(Some(slot), &team);
                                    let core = d.core.clone();
                                    button(
                                        ("reset-faction-side", slot as usize),
                                        t_args("tournaments.faction.reset", &[("team", &team)]),
                                    )
                                    .disabled(busy)
                                    .on_click(
                                        move |_, window, cx| {
                                            let core = core.clone();
                                            let command = command.clone();
                                            shared::ask_confirm(
                                                question.clone(),
                                                false,
                                                window,
                                                cx,
                                                move |_, cx| {
                                                    core.read(cx).dispatch(command.clone())
                                                },
                                            );
                                        },
                                    )
                                },
                            ))
                            .child({
                                let (command, question) =
                                    reset(None, &t("tournaments.faction.bothSides"));
                                confirm(
                                    "reset-factions",
                                    "tournaments.faction.resetBoth",
                                    question,
                                    command,
                                    busy,
                                    d.core,
                                )
                            }),
                    );
                }
                line
            })),
        );
    }
    body
}

/// One game of a faction veto: its map, and a line for each player with what
/// they play. What the reader chose so far is theirs alone to see.
fn faction_game(
    event: &Tourney,
    m: &TourneyMatch,
    game: &faf_domain::state::tourney::FactionVetoGame,
    own_slot: Option<i32>,
    state: &AppState,
    d: &DetailContext<'_>,
    cx: &App,
) -> Div {
    let colors = d.colors;
    let number = game.game.to_string();
    let map = m
        .veto
        .as_ref()
        .filter(|_| event.veto.enabled)
        .and_then(|run| game_map(event, run, game.game))
        .map(|(id, _)| id);
    let side = |slot: i32| {
        let team = shown_team(event, m, d, slot);
        let player = team
            .and_then(|team| team.player_ids.first())
            .and_then(|id| event.player(id));
        let id = if slot == 1 { &m.team1 } else { &m.team2 };
        let done = if slot == 1 {
            game.team1_done
        } else {
            game.team2_done
        };
        let played = game.result.map(|result| {
            if slot == 1 {
                result.team1
            } else {
                result.team2
            }
        });
        let mine = game.mine.as_ref().filter(|_| own_slot == Some(slot));
        let named = |key: &str, factions: &[TourneyFaction]| {
            (!factions.is_empty()).then(|| {
                div()
                    .id(SharedString::from(key.to_owned()))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(muted(t(key), colors).text_size(px(12.)))
                    .children(
                        factions
                            .iter()
                            .map(|faction| faction_mark(*faction, 18., cx)),
                    )
            })
        };
        div()
            .id(("faction-side", slot as usize))
            .flex()
            .items_center()
            .gap(px(16.))
            .h(px(32.))
            .text_size(px(13.))
            .child(
                div().flex_1().min_w_0().child(match player {
                    Some(player) => shared::entrant_name_unrated(
                        ("faction-player", (game.game * 2 + slot) as usize),
                        &player.name,
                        player.faf_id,
                        state.tourney.profile_of(player),
                        d.core,
                        cx,
                    ),
                    None => div()
                        .truncate()
                        .child(match_slot(event, m, d.display, slot, id.as_deref()))
                        .into_any_element(),
                }),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .children(mine.and_then(|mine| named("tournaments.veto.logBan", &mine.bans)))
                    .children(mine.and_then(|mine| named("tournaments.veto.logPick", &mine.picks)))
                    // Last, so that the factions played stand under each other.
                    .children(played.map(|faction| faction_mark(faction, 24., cx)))
                    .when(played.is_none() && mine.is_none(), |cell| {
                        cell.child(
                            crate::theme::icon(if done { "check" } else { "hourglass" })
                                .size(px(16.))
                                .text_color(if done {
                                    colors.color("ok-text")
                                } else {
                                    colors.muted
                                }),
                        )
                    }),
            )
    };
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .child(
            maps::thumbnail(event, map.unwrap_or_default(), state, d, cx)
                .size(px(64.))
                .rounded(colors.radius("md")),
        )
        .child(
            div()
                .w(px(110.))
                .flex_none()
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t_args("tournaments.veto.game", &[("game", &number)])),
                )
                .child(
                    muted(
                        map.map_or_else(
                            || t_args("tournaments.faction.nthMap", &[("game", &number)]),
                            |id| maps::map_name(event, id),
                        ),
                        colors,
                    )
                    .truncate()
                    .text_size(px(12.))
                    .line_height(px(17.)),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(side(1))
                .child(side(2).border_t_1().border_color(colors.border)),
        )
}

/// A faction's sign in its colour, its name on hover.
fn faction_mark(faction: TourneyFaction, size: f32, cx: &App) -> Stateful<Div> {
    let id = match faction {
        TourneyFaction::Uef => 1,
        TourneyFaction::Aeon => 2,
        TourneyFaction::Cybran => 3,
        TourneyFaction::Seraphim => 4,
    };
    let name = faction_name(faction);
    div()
        .id(faction.as_wire())
        .flex_none()
        .aria_label(name.clone())
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(name.clone()).build(window, cx)
        })
        .child(crate::views::leaderboard::player_card::faction_mark(
            id, size, cx,
        ))
}

fn faction_name(faction: TourneyFaction) -> String {
    t(match faction {
        TourneyFaction::Uef => "tournaments.faction.uef",
        TourneyFaction::Aeon => "tournaments.faction.aeon",
        TourneyFaction::Cybran => "tournaments.faction.cybran",
        TourneyFaction::Seraphim => "tournaments.faction.seraphim",
    })
}

fn veto_statistics(
    event: &Tourney,
    state: &AppState,
    d: &DetailContext<'_>,
    cx: &App,
) -> Option<Div> {
    if d.display.streamer {
        return None;
    }
    let mut bans = std::collections::BTreeMap::new();
    let mut picks = std::collections::BTreeMap::new();
    for run in event.matches.iter().filter_map(|m| m.veto.as_ref()) {
        for choice in &run.banned {
            *bans.entry(choice.map.as_str()).or_insert(0usize) += 1;
        }
        for id in run
            .picks
            .iter()
            .map(|p| p.map.as_str())
            .chain(run.decider.iter().map(|p| p.map.as_str()))
        {
            *picks.entry(id).or_insert(0usize) += 1;
        }
    }
    if bans.is_empty() && picks.is_empty() {
        return None;
    }
    let lists = usize::from(!bans.is_empty()) + usize::from(!picks.is_empty());
    Some(
        stack(d.colors).gap(d.colors.space(4)).children(
            [
                ("tournaments.vetoes.mostBanned", bans),
                ("tournaments.vetoes.mostPlayed", picks),
            ]
            .into_iter()
            .filter(|(_, rows)| !rows.is_empty())
            .map(|(key, rows)| {
                let mut rows = rows
                    .into_iter()
                    .map(|(id, count)| {
                        let picture = maps::thumbnail(event, id, state, d, cx);
                        (Some(picture), maps::map_name(event, id), count)
                    })
                    .collect::<Vec<_>>();
                rows.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.1.cmp(&b.1)));
                page_panel(d.colors)
                    .child(panel_label(key, t(key), d.colors))
                    .child(bar_rows(key, rows, d.rows(MAP_ROW, 112., lists, cx), d, cx))
            }),
        ),
    )
}

/// Opens the score dialog: the organiser's `report`, which takes a forfeit, a
/// named winner and replay ids without demanding one per game, or the player's
/// `report_submit`, a running total with one replay id per new game that
/// counts once the other side confirms it. The web client's
/// `MatchReportDialog` and `ScoreSubmitDialog`.
pub(super) fn open_report(
    core: Entity<Core>,
    event_id: String,
    entry: TourneyMatch,
    organiser: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let (names, mine, context) = core.read(cx).read(|state| {
        let event = state
            .tourney
            .open_event()
            .filter(|event| event.id == event_id);
        let name = |id: &Option<String>| {
            event
                .zip(id.as_deref())
                .and_then(|(event, id)| event.team(id).map(|team| (event, team)))
                .map(|(event, team)| team.display_name(&event.players))
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| t("tournaments.bracket.tbd"))
        };
        (
            [name(&entry.team1), name(&entry.team2)],
            event.and_then(|event| event.viewer.member_team_id.clone()),
            event
                .filter(|event| event.game_results)
                .map(|event| GamesContext::new(event, &entry, organiser)),
        )
    });
    let floors = if organiser {
        [0, 0]
    } else {
        [
            entry
                .score1
                .unwrap_or(if entry.handicap > 0 { 1 } else { 0 }),
            entry.score2.unwrap_or(0),
        ]
    };
    let by_games = context.is_some();
    let rows = match &context {
        // An organiser corrects the whole series, a player adds to it.
        Some(_) if organiser => games::rows_of(&entry, &entry.games),
        Some(context) => vec![games::next_row(
            &entry,
            context.start,
            &context.planned,
            &[],
        )],
        None => Vec::new(),
    };
    let editor = cx.new(|cx| {
        let values = if organiser {
            [
                entry.score1.unwrap_or_default().max(0).to_string(),
                entry.score2.unwrap_or_default().max(0).to_string(),
                entry.replay_ids.join(", "),
                entry.draw_replay_ids.join(", "),
            ]
        } else {
            [
                floors[0].to_string(),
                floors[1].to_string(),
                String::new(),
                String::new(),
            ]
        };
        let placeholders = ["", "", "21534001, 21534050", "21534010"];
        let fields = [0, 1, 2, 3].map(|i| {
            let value = values[i].clone();
            let placeholder = placeholders[i];
            cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(value)
                    .placeholder(placeholder)
            })
        });
        let subscriptions = fields
            .iter()
            .map(|field| cx.subscribe(field, |_, _, _: &InputEvent, cx| cx.notify()))
            .collect();
        let mut editor = ReportEditor {
            core,
            event_id,
            entry,
            organiser,
            names,
            mine,
            floors,
            fields,
            games: Vec::new(),
            context,
            rows: Vec::new(),
            drawn: false,
            winner: None,
            forfeit: None,
            submitted: false,
            _subscriptions: subscriptions,
        };
        for row in rows {
            editor.push_row(row, window, cx);
        }
        editor
    });
    let title = t(if organiser {
        "tournaments.match.report"
    } else if by_games {
        "tournaments.submit.gamesTitle"
    } else {
        "tournaments.submit.title"
    });
    window.open_dialog(cx, move |dialog, window, cx| {
        crate::controls::dialog_frame(dialog, cx)
            .title(title.clone())
            .width(
                px(if by_games { 640. } else { 480. }).min(window.viewport_size().width - px(32.)),
            )
            .child(editor.clone())
    });
}

struct ReportEditor {
    core: Entity<Core>,
    event_id: String,
    entry: TourneyMatch,
    organiser: bool,
    /// The two sides' names, for the score fields and the team buttons.
    names: [String; 2],
    /// The viewer's team, to tell their own unanswered submission apart.
    mine: Option<String>,
    /// The lowest score each side may give: the confirmed one for a player.
    floors: [i32; 2],
    /// Scores, the organiser's replay ids and drawn replay ids.
    fields: [Entity<InputState>; 4],
    /// The player's replay id fields, one per new game, kept by index so
    /// lowering a score does not throw away what was pasted.
    /// Where the event reports game by game: the replay id of each row.
    games: Vec<Entity<InputState>>,
    /// Set where the event reports game by game (#866).
    context: Option<GamesContext>,
    rows: Vec<GameRow>,
    /// Whether the player attaches replays of drawn games.
    drawn: bool,
    winner: Option<usize>,
    forfeit: Option<usize>,
    submitted: bool,
    _subscriptions: Vec<Subscription>,
}

/// Replay ids out of free text: runs of digits, split at commas, spaces and
/// line breaks.
fn replay_ids_of(text: &str) -> Vec<String> {
    text.split([',', ' ', '\n'])
        .filter_map(|value| {
            let digits = value
                .chars()
                .filter(char::is_ascii_digit)
                .collect::<String>();
            (!digits.is_empty()).then_some(digits)
        })
        .collect()
}

impl ReportEditor {
    fn score(&self, i: usize, cx: &App) -> Option<i32> {
        self.fields[i].read(cx).value().trim().parse::<i32>().ok()
    }

    /// How many new games the player's score adds, bounded by the series so a
    /// typed 1000 does not build a thousand fields.
    fn fresh(&self, cx: &App) -> usize {
        let added = self.score(0, cx).unwrap_or(self.floors[0])
            + self.score(1, cx).unwrap_or(self.floors[1])
            - self.floors[0]
            - self.floors[1];
        added.clamp(0, self.entry.best_of.max(0)) as usize
    }

    fn push_row(&mut self, row: GameRow, window: &mut Window, cx: &mut Context<Self>) {
        let replay = row.replay.clone();
        let field = cx.new(|cx| InputState::new(window, cx).default_value(replay));
        self._subscriptions
            .push(cx.subscribe(&field, |_, _, _: &InputEvent, cx| cx.notify()));
        self.games.push(field);
        self.rows.push(row);
    }

    /// The rows with the replay ids their fields hold.
    fn game_rows(&self, cx: &App) -> Vec<GameRow> {
        self.rows
            .iter()
            .zip(&self.games)
            .map(|(row, field)| GameRow {
                replay: games::replay_digits(&field.read(cx).value()),
                ..row.clone()
            })
            .collect()
    }

    fn edit_games(&mut self, edit: GameEdit, window: &mut Window, cx: &mut Context<Self>) {
        let Some(context) = &self.context else {
            return;
        };
        let start = context.start;
        match edit {
            GameEdit::Map(index, map) => {
                if let Some(row) = self.rows.get_mut(index) {
                    row.map = map;
                }
            }
            GameEdit::Winner(index, winner) => {
                games::set_winner(&self.entry, start, &mut self.rows, index, winner);
            }
            GameEdit::Add => {
                let row = games::next_row(&self.entry, start, &context.planned, &self.rows);
                self.push_row(row, window, cx);
            }
            GameEdit::RemoveLast => {
                self.rows.pop();
            }
        }
        self.games.truncate(self.rows.len());
        // Games that decide the series take the declared winner with them.
        let score = games::tally(&self.entry, start, &self.rows).score;
        let won = score
            .iter()
            .position(|score| *score >= games::needed(&self.entry));
        if won.is_some() && self.winner.is_some() {
            self.winner = won;
        }
        cx.notify();
    }

    fn game_problem(&self, context: &GamesContext, rows: &[GameRow]) -> Option<GameProblem> {
        games::game_problem(
            &self.entry,
            context.start,
            rows,
            !context.choices.is_empty(),
            !self.organiser,
        )
    }

    /// The whole report, where the event takes the games: the score is counted
    /// from them.
    fn games_report(&self, context: &GamesContext, cx: &App) -> Option<MatchReport> {
        let rows = self.game_rows(cx);
        if self.game_problem(context, &rows).is_some() {
            return None;
        }
        // A forfeit with no games is sent with no score, which is how the
        // service tells the shorthand apart.
        let bare =
            self.organiser && rows.is_empty() && self.forfeit.is_some() && self.winner.is_none();
        if rows.is_empty() && !bare && (!self.organiser || self.winner.is_none()) {
            return None;
        }
        let score = if bare {
            [0, 0]
        } else {
            games::tally(&self.entry, context.start, &rows).score
        };
        let teams = [&self.entry.team1, &self.entry.team2];
        let named = |side: Option<usize>| {
            side.filter(|_| self.organiser)
                .and_then(|side| teams[side].clone())
        };
        Some(MatchReport {
            match_id: self.entry.id.clone(),
            score1: score[0],
            score2: score[1],
            replay_ids: Vec::new(),
            draw_replay_ids: Vec::new(),
            winner: named(self.winner),
            forfeit: named(self.forfeit),
            games: Some(games::games_of(&self.entry, context.start, &rows)),
        })
    }

    fn report(&self, cx: &App) -> Option<MatchReport> {
        if self.submitted {
            return None;
        }
        let report = match &self.context {
            Some(context) => self.games_report(context, cx)?,
            None => self.score_report(cx)?,
        };
        self.core.read(cx).read(|state| {
            let event = state
                .tourney
                .open_event()
                .filter(|event| event.id == self.event_id)?;
            let entry = event
                .matches
                .iter()
                .find(|entry| entry.id == self.entry.id)?;
            (ready_write(&state.tourney)
                && if self.organiser {
                    event.may_report(entry) && report.is_submittable(entry)
                } else {
                    // The replays of a game-by-game report are in its games.
                    event.may_submit(entry)
                        && (report.games.is_some() || report.is_player_submittable(entry))
                })
            .then_some(report)
        })
    }

    fn score_report(&self, cx: &App) -> Option<MatchReport> {
        let text = |i: usize| self.fields[i].read(cx).value().to_string();
        let teams = [&self.entry.team1, &self.entry.team2];
        let (replay_ids, draw_replay_ids) = if self.organiser {
            (replay_ids_of(&text(2)), replay_ids_of(&text(3)))
        } else {
            let games = self
                .games
                .iter()
                .take(self.fresh(cx))
                .map(|field| {
                    field
                        .read(cx)
                        .value()
                        .chars()
                        .filter(char::is_ascii_digit)
                        .take(24)
                        .collect::<String>()
                })
                .collect::<Vec<_>>();
            let drawn = if self.drawn {
                replay_ids_of(&text(3)).into_iter().take(10).collect()
            } else {
                Vec::new()
            };
            (games, drawn)
        };
        Some(MatchReport {
            match_id: self.entry.id.clone(),
            score1: self.score(0, cx)?,
            score2: self.score(1, cx)?,
            replay_ids,
            draw_replay_ids,
            winner: self.winner.and_then(|i| teams[i].clone()),
            forfeit: self.forfeit.and_then(|i| teams[i].clone()),
            games: None,
        })
    }

    fn busy(&self, cx: &App) -> bool {
        self.core
            .read(cx)
            .read(|state| !ready_write(&state.tourney))
    }

    fn field(
        &self,
        key: &str,
        input: &Entity<InputState>,
        hint: Option<&str>,
        colors: &Tokens,
    ) -> Div {
        stack(colors)
            .child(div().child(t(key)))
            .child(
                Input::new(input)
                    .small()
                    .min_h(px(32.))
                    .bg(colors.bg)
                    .text_size(crate::text_scale::body())
                    .aria_label(t(key)),
            )
            .children(hint.map(|hint| muted(t(hint), colors)))
    }

    fn team_choice(&self, winner: bool, cx: &Context<Self>) -> Stateful<Div> {
        let colors = tokens(cx);
        let (key, selected) = if winner {
            ("tournaments.report.winner", self.winner)
        } else {
            ("tournaments.report.forfeit", self.forfeit)
        };
        actions(colors).id(key).child(muted(t(key), colors)).child(
            crate::views::settings::segmented_control(
                if winner {
                    "report-winner"
                } else {
                    "report-forfeit"
                },
                t(key),
                self.names
                    .iter()
                    .enumerate()
                    .map(|(i, name)| (Some(i), name.clone()))
                    .collect(),
                selected,
                {
                    let this = cx.weak_entity();
                    // The side in force, pressed again, is taken back.
                    move |side: Option<usize>, _, cx: &mut App| {
                        let _ = this.update(cx, |this, cx| {
                            let field = if winner {
                                &mut this.winner
                            } else {
                                &mut this.forfeit
                            };
                            *field = if *field == side { None } else { side };
                            cx.notify();
                        });
                    }
                },
                colors,
            ),
        )
    }
}

impl Render for ReportEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let by_games = self.context.is_some();
        let fresh = if self.organiser || by_games {
            0
        } else {
            self.fresh(cx)
        };
        while self.games.len() < fresh {
            let game = self.floors[0] + self.floors[1] + self.games.len() as i32 + 1;
            let placeholder = t_args(
                "tournaments.submit.replayFor",
                &[("game", &game.to_string())],
            );
            let field = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            self._subscriptions
                .push(cx.subscribe(&field, |_, _, _: &InputEvent, cx| cx.notify()));
            self.games.push(field);
        }
        let enabled = self.report(cx).is_some();
        let busy = self.busy(cx);
        let pending = self.entry.pending_report.clone();
        let score = |a: i32, b: i32| format!("{a}–{b}");
        let mut body = stack(&colors).child(muted(
            t_args(
                if by_games && !self.organiser {
                    "tournaments.report.bestOfGames"
                } else {
                    "tournaments.report.bestOf"
                },
                &[("count", &self.entry.best_of.to_string())],
            ),
            &colors,
        ));
        if self.organiser {
            if let Some(report) = pending {
                let who = if report.by_name.is_empty() {
                    if self.entry.team1.as_deref() == Some(report.by_team.as_str()) {
                        self.names[0].clone()
                    } else {
                        self.names[1].clone()
                    }
                } else {
                    report.by_name.clone()
                };
                body = body.child(
                    actions(&colors)
                        .child(div().flex_1().child(t_args(
                            "tournaments.report.pending",
                            &[
                                ("score", &score(report.score1, report.score2)),
                                ("who", &who),
                            ],
                        )))
                        .children(
                            [
                                (true, "tournaments.report.acceptPending"),
                                (false, "tournaments.report.rejectPending"),
                            ]
                            .map(|(accept, key)| {
                                let button = button(key, t(key)).disabled(busy).on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        this.submitted = true;
                                        this.core.read(cx).dispatch(TourneyWrite::AnswerReport {
                                            tournament_id: this.event_id.clone(),
                                            match_id: this.entry.id.clone(),
                                            accept,
                                        });
                                        window.close_dialog(cx);
                                    }),
                                );
                                if accept {
                                    button.primary()
                                } else {
                                    button
                                }
                            }),
                        ),
                );
                if let Some(context) = self.context.as_ref().filter(|c| !c.pending.is_empty()) {
                    body = body.child(games::games_table(
                        "report-pending-games",
                        &context.pending,
                        None,
                        &colors,
                    ));
                }
            }
        } else {
            body = body.child(muted(
                format!(
                    "{} {}",
                    t_args(
                        "tournaments.submit.confirmed",
                        &[("score", &score(self.floors[0], self.floors[1]))],
                    ),
                    t(if by_games {
                        "tournaments.games.submitIntro"
                    } else {
                        "tournaments.submit.intro"
                    })
                ),
                &colors,
            ));
            if let Some(report) =
                pending.filter(|report| self.mine.as_deref() == Some(report.by_team.as_str()))
            {
                body = body.child(div().text_color(colors.color("warn-text")).child(t_args(
                    "tournaments.submit.yoursPending",
                    &[("score", &score(report.score1, report.score2))],
                )));
            }
        }
        if let Some(context) = &self.context {
            if self.organiser {
                body = body.child(muted(t("tournaments.games.reportIntro"), &colors));
                // A series stored as a score before it was reported game by
                // game.
                let stored = [
                    self.entry.score1.unwrap_or(0),
                    self.entry.score2.unwrap_or(0),
                ];
                if context.confirmed.is_empty()
                    && (stored[0] > context.start.score[0] || stored[1] > 0)
                {
                    body = body.child(muted(
                        t_args(
                            "tournaments.games.noGamesYet",
                            &[("score", &score(stored[0], stored[1]))],
                        ),
                        &colors,
                    ));
                }
            } else if !context.confirmed.is_empty() {
                body = body
                    .child(muted(t("tournaments.games.confirmed"), &colors))
                    .child(games::games_table(
                        "report-confirmed-games",
                        &context.confirmed,
                        None,
                        &colors,
                    ));
            }
            let rows = self.game_rows(cx);
            let editor = cx.entity().downgrade();
            body = body.child(
                GamesEditor {
                    entry: &self.entry,
                    context,
                    names: &self.names,
                    rows: &rows,
                    fields: &self.games,
                    organiser: self.organiser,
                    problem: self.game_problem(context, &rows),
                    on_edit: std::rc::Rc::new(move |edit, window, cx| {
                        let _ = editor.update(cx, |this, cx| this.edit_games(edit, window, cx));
                    }),
                }
                .render(&colors),
            );
        }
        body = body.when(!by_games, |body| {
            body.child(div().flex().gap(colors.space(2)).children((0..2).map(|i| {
                stack(&colors)
                    .flex_1()
                    .child(div().truncate().child(self.names[i].clone()))
                    .child(
                        Input::new(&self.fields[i])
                            .small()
                            .min_h(px(32.))
                            .bg(colors.bg)
                            .text_size(crate::text_scale::body())
                            .aria_label(format!(
                                "{}: {}",
                                t(["tournaments.matches.team1", "tournaments.matches.team2"][i]),
                                self.names[i]
                            )),
                    )
            })))
        });
        if self.organiser {
            let bare_forfeit = self.forfeit.is_some()
                && self.winner.is_none()
                && if by_games {
                    self.rows.is_empty()
                } else {
                    self.score(0, cx) == Some(0) && self.score(1, cx) == Some(0)
                };
            body = body
                .child(self.team_choice(false, cx))
                .when(bare_forfeit, |p| {
                    p.child(muted(t("tournaments.report.forfeitHint"), &colors))
                })
                .child(self.team_choice(true, cx))
                .child(muted(t("tournaments.report.winnerHint"), &colors));
            if !by_games {
                body = body
                    .child(self.field(
                        "tournaments.report.replayIds",
                        &self.fields[2],
                        Some("tournaments.report.replayIdsHint"),
                        &colors,
                    ))
                    .child(self.field(
                        "tournaments.report.drawReplayIds",
                        &self.fields[3],
                        Some("tournaments.report.drawReplayIdsHint"),
                        &colors,
                    ));
            }
        } else if !by_games {
            body = if fresh == 0 {
                body.child(muted(t("tournaments.submit.raise"), &colors))
            } else {
                body.child(
                    stack(&colors)
                        .child(div().child(crate::i18n::label("tournaments.report.replayIds")))
                        .children(self.games.iter().take(fresh).enumerate().map(|(i, field)| {
                            let game = self.floors[0] + self.floors[1] + i as i32 + 1;
                            Input::new(field)
                                .small()
                                .min_h(px(32.))
                                .bg(colors.bg)
                                .text_size(crate::text_scale::body())
                                .aria_label(t_args(
                                    "tournaments.submit.replayFor",
                                    &[("game", &game.to_string())],
                                ))
                        }))
                        .child(muted(t("tournaments.submit.replayHint"), &colors)),
                )
            };
            body = body
                .child(
                    Checkbox::new("report-drawn")
                        .text_label(cx, t("tournaments.submit.draw"))
                        .checked(self.drawn)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.drawn = *checked;
                            cx.notify();
                        })),
                )
                .when(self.drawn, |p| {
                    p.child(self.field(
                        "tournaments.report.drawReplayIds",
                        &self.fields[3],
                        Some("tournaments.report.drawReplayIdsHint"),
                        &colors,
                    ))
                });
        }
        let send = t(if busy {
            "tournaments.match.reporting"
        } else if self.organiser {
            "tournaments.match.submit"
        } else {
            "tournaments.submit.go"
        });
        body.child(
            actions(&colors)
                .justify_end()
                .child(
                    button("cancel-match-report", t("common.cancel"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .child(
                    button("send-match-report", send)
                        .primary()
                        .disabled(!enabled)
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some(report) = this.report(cx) {
                                this.submitted = true;
                                let tournament_id = this.event_id.clone();
                                this.core.read(cx).dispatch(if this.organiser {
                                    TourneyWrite::DecideReport {
                                        tournament_id,
                                        report,
                                    }
                                } else {
                                    TourneyWrite::SubmitReport {
                                        tournament_id,
                                        report,
                                    }
                                });
                                window.close_dialog(cx);
                            }
                        })),
                ),
        )
    }
}

#[cfg(test)]
mod remainder_tests {
    use super::*;
    use std::prelude::rust_2021::test;

    #[test]
    fn tournament_veto_requires_the_same_choice_at_the_same_step() {
        let map = |step, id: &str| ArmedVeto::Map(step, PoolAction::Ban, "team".into(), id.into());
        let mut armed = None;
        assert!(!arm_or_confirm(&mut armed, &map(0, "a")));
        assert!(!arm_or_confirm(&mut armed, &map(0, "b")));
        assert!(!arm_or_confirm(&mut armed, &map(1, "b")));
        assert!(arm_or_confirm(&mut armed, &map(1, "b")));
        assert!(armed.is_none());
    }
}

#[cfg(test)]
mod report_tests {
    use super::replay_ids_of;
    use std::prelude::rust_2021::test;

    #[test]
    fn replay_ids_are_runs_of_digits() {
        assert_eq!(
            replay_ids_of("21534001, 21534050\n#21534060 x"),
            ["21534001", "21534050", "21534060"]
        );
        assert!(replay_ids_of(" , ").is_empty());
    }
}
