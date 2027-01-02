use faf_domain::state::PlayerSummary;
use gpui_kit::component::scroll::ScrollableElement;

use super::*;

/// The least a name and a number need before the table scrolls sideways.
const NAME_WIDTH: f32 = 190.;
const METRIC_WIDTH: f32 = 66.;

struct Row {
    id: String,
    place: String,
    name: String,
    player: Option<(Option<i32>, Option<PlayerSummary>)>,
    champion: bool,
    numeric: Vec<String>,
    result: String,
}

pub(super) fn render(event: &Tourney, state: &TourneyState, d: &DetailContext<'_>) -> Div {
    let colors = d.colors;
    if d.display.streamer {
        return div().py(px(14.)).child(
            muted(t("tournaments.display.standingsHidden"), colors)
                .text_size(crate::text_scale::body()),
        );
    }
    if event.imported && (!event.imported_groups.is_empty() || !event.imported_standings.is_empty())
    {
        let mut body = stack(colors);
        for (index, group) in event.imported_groups.iter().enumerate() {
            let columns = [
                "tournaments.standings.winLoss",
                "tournaments.standings.games",
            ];
            let rows = group
                .rows
                .iter()
                .enumerate()
                .map(|(index, row)| Row {
                    id: index.to_string(),
                    place: (index + 1).to_string(),
                    name: row.name.clone(),
                    player: None,
                    champion: false,
                    numeric: vec![
                        format!("{}–{}", row.wins, row.losses),
                        format!("{}–{}", row.games_won, row.games_lost),
                    ],
                    result: String::new(),
                })
                .collect();
            body = body.child(table(
                ("imported-group", index),
                group.name.clone(),
                "tournaments.standings.player",
                &columns,
                None,
                rows,
                d,
            ));
        }
        if !event.imported_standings.is_empty() {
            let rows = event
                .imported_standings
                .iter()
                .enumerate()
                .map(|(index, row)| Row {
                    id: index.to_string(),
                    place: row.rank.to_string(),
                    name: row.name.clone(),
                    player: None,
                    champion: false,
                    numeric: Vec::new(),
                    result: String::new(),
                })
                .collect();
            body = body.child(
                table(
                    "imported-final",
                    t("tournaments.standings.finalPlacings"),
                    "tournaments.standings.player",
                    &[],
                    None,
                    rows,
                    d,
                )
                .child(muted(t("tournaments.standings.placingsNote"), colors)),
            );
        }
        return body;
    }

    let rows = event.standings();
    if event.standings_kind() == StandingsKind::None || rows.is_empty() {
        return page_panel(colors).child(muted(t("tournaments.standings.none"), colors));
    }
    if event.standings_kind() != StandingsKind::Swiss {
        return from_standings(
            "standings-main",
            t("tournaments.section.standings"),
            event,
            rows,
            state,
            d,
        );
    }

    let mut body = stack(colors);
    let divisions = presentation::swiss_divisions(event);
    if divisions > 0 {
        for number in 1..=divisions {
            let own = presentation::division_event(event, number);
            let rows = own.standings();
            if !rows.is_empty() {
                body = body.child(from_standings(
                    ("swiss-standings-division", number as usize),
                    division_label(number),
                    &own,
                    rows,
                    state,
                    d,
                ));
            }
        }
        return body;
    }
    if let Some(playoffs) = event
        .playoffs
        .as_ref()
        .filter(|p| p.built && !p.field.is_empty())
    {
        let mut view = event.clone();
        view.bracket_kind = if playoffs.double {
            BracketKind::Double
        } else {
            BracketKind::Single
        };
        view.teams.retain(|team| playoffs.field.contains(&team.id));
        view.matches
            .retain(|entry| entry.bracket != BracketSide::Swiss);
        let rows = view.standings();
        if !rows.is_empty() {
            body = body.child(from_standings(
                "playoff-standings",
                t("tournaments.standings.playoffTitle"),
                &view,
                rows,
                state,
                d,
            ));
        }
    }
    // What it takes to go through is in each row's status.
    body.child(from_standings(
        "swiss-standings",
        t("tournaments.standings.swissTitle"),
        event,
        rows,
        state,
        d,
    ))
}

fn from_standings(
    id: impl Into<ElementId>,
    title: String,
    event: &Tourney,
    rows: Vec<Standing>,
    state: &TourneyState,
    d: &DetailContext<'_>,
) -> Div {
    let kind = event.standings_kind();
    let beaten = kind == StandingsKind::Swiss && rows.iter().any(|row| row.beaten.is_some());
    let columns = match kind {
        StandingsKind::Swiss => {
            let mut keys = vec![
                "tournaments.standings.wins",
                "tournaments.standings.losses",
                "tournaments.standings.gameDiff",
            ];
            if beaten {
                keys.push("tournaments.standings.beaten");
            }
            keys
        }
        StandingsKind::Points => vec!["tournaments.standings.points"],
        _ => Vec::new(),
    };
    let cuts = event.swiss_cuts;
    // A team an organiser withdrew from the Swiss keeps its row and record and
    // says why it plays no more rounds, as the web's `StandingsTable`.
    let withdrawn_after = |team_id: &str| event.team(team_id).and_then(|team| team.withdrawn_after);
    let with_status = kind == StandingsKind::Swiss
        && (cuts.rounds().is_some()
            || rows
                .iter()
                .any(|row| withdrawn_after(&row.team_id).is_some()));
    let last_col = if with_status {
        Some("tournaments.standings.status")
    } else if matches!(kind, StandingsKind::Swiss | StandingsKind::Points) {
        None
    } else {
        Some("tournaments.standings.result")
    };
    let rows = rows
        .into_iter()
        .map(|row| {
            let mut numeric = Vec::new();
            if kind == StandingsKind::Swiss {
                numeric.extend([
                    row.wins.to_string(),
                    row.losses.to_string(),
                    if row.game_diff > 0 {
                        format!("+{}", row.game_diff)
                    } else {
                        row.game_diff.to_string()
                    },
                ]);
                if beaten {
                    numeric.push(row.beaten.unwrap_or(0).to_string());
                }
            } else if kind == StandingsKind::Points {
                numeric.push(row.wins.to_string());
            }
            let player = (event.team_size == 1)
                .then(|| event.team(&row.team_id))
                .flatten()
                .and_then(|team| team.player_ids.first())
                .and_then(|id| event.player(id));
            let name = player.map_or_else(
                || name_of(event, Some(&row.team_id)),
                |player| player.name.clone(),
            );
            let champion = row.outcome == StandingOutcome::Champion;
            let result = if let Some(round) = withdrawn_after(&row.team_id).filter(|_| with_status)
            {
                t_args(
                    "tournaments.standings.withdrawn",
                    &[("round", &round.to_string())],
                )
            } else if with_status {
                cut_status(cuts, &row)
            } else {
                outcome(&row.outcome)
            };
            Row {
                id: row.team_id,
                place: row
                    .place
                    .map_or_else(|| t("tournaments.standings.unplaced"), |n| n.to_string()),
                name,
                player: player.map(|player| (player.faf_id, state.profile_of(player).cloned())),
                champion,
                numeric,
                result,
            }
        })
        .collect();
    table(
        id,
        title,
        if event.team_size == 1 {
            "tournaments.standings.player"
        } else {
            "tournaments.standings.team"
        },
        &columns,
        last_col,
        rows,
        d,
    )
}

fn outcome(outcome: &StandingOutcome) -> String {
    t(match outcome {
        StandingOutcome::Champion => "tournaments.standings.champion",
        StandingOutcome::StillIn => "tournaments.standings.stillIn",
        StandingOutcome::LostFinal => "tournaments.standings.lostFinal",
        StandingOutcome::WonThirdPlace => "tournaments.standings.wonThirdPlace",
        StandingOutcome::LostThirdPlace => "tournaments.standings.lostThirdPlace",
        StandingOutcome::Placed => "tournaments.standings.placed",
        StandingOutcome::Swiss => return String::new(),
        StandingOutcome::OutIn { bracket, round } => {
            let key = match bracket {
                BracketSide::Winners => "tournaments.bracket.winners",
                BracketSide::Losers => "tournaments.bracket.losers",
                BracketSide::GrandFinal => "tournaments.bracket.grandFinal",
                BracketSide::ThirdPlace => "tournaments.bracket.thirdPlace",
                BracketSide::Swiss => "tournaments.bracket.swiss",
                BracketSide::FreeForAll => "tournaments.bracket.freeForAll",
                BracketSide::Decider => "tournaments.bracket.decider",
                BracketSide::QualifierWinners => "tournaments.bracket.qualifierWinners",
                BracketSide::QualifierLosers => "tournaments.bracket.qualifierLosers",
            };
            return t_args(
                "tournaments.standings.outIn",
                &[("round", &t(key)), ("number", &round.to_string())],
            );
        }
    })
}

fn cut_status(cuts: SwissCuts, row: &Standing) -> String {
    if cuts.wins > 0 && row.wins >= cuts.wins {
        return t("tournaments.standings.qualified");
    }
    if cuts.losses > 0 && row.losses >= cuts.losses {
        return t("tournaments.standings.eliminated");
    }
    [
        (cuts.wins > 0).then(|| {
            t_count(
                "tournaments.standings.moreWins",
                i64::from(cuts.wins - row.wins),
            )
        }),
        (cuts.losses > 0).then(|| {
            t_count(
                "tournaments.standings.lossesLeft",
                i64::from(cuts.losses - row.losses),
            )
        }),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

fn table(
    id: impl Into<ElementId>,
    title: String,
    name_key: &str,
    metrics: &[&str],
    result_key: Option<&'static str>,
    rows: Vec<Row>,
    d: &DetailContext<'_>,
) -> Div {
    let colors = d.colors;
    let core = d.core.clone();
    let len = rows.len();
    let result_width = result_key.map_or(0., |_| {
        let longest = rows
            .iter()
            .map(|row| row.result.chars().count())
            .max()
            .unwrap_or(0);
        (longest as f32 * 7.5 + 12.).clamp(148., 300.)
    });
    let rated = rows.iter().any(|row| {
        (row.player.as_ref())
            .and_then(|(_, profile)| profile.as_ref()?.headline_rating())
            .is_some()
    });
    let width = 54.
        + NAME_WIDTH
        + metrics.len() as f32 * (METRIC_WIDTH + 8.)
        + result_width
        + if rated { METRIC_WIDTH + 8. } else { 0. }
        + 32.
        + f32::from(crate::scrollbars::GUTTER);
    let palette = colors.clone();
    // Every column takes the same share, so they stand equally far apart; only
    // where the room is short does one keep the least it needs.
    let share = |least: f32| div().flex_1().min_w(px(least)).truncate();
    let cell = move |text: String, least: f32| share(least).child(text);
    let labels = div()
        .flex()
        .items_center()
        .gap(colors.space(2))
        .h(px(32.))
        .px(colors.space(2))
        .pr(colors.space(2) + crate::scrollbars::GUTTER)
        .bg(colors.surface_raised)
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.muted)
        .child(
            div()
                .w(px(54.))
                .flex_none()
                .truncate()
                .child(t("tournaments.standings.place")),
        )
        .child(cell(t(name_key), NAME_WIDTH))
        .when(rated, |labels| {
            labels.child(cell(t("tournaments.entrants.ratingColumn"), METRIC_WIDTH))
        })
        .children(metrics.iter().map(|key| {
            cell(t(key), METRIC_WIDTH)
                .id(SharedString::from((*key).to_owned()))
                .role(Role::ColumnHeader)
                .aria_label(t(key))
                .when(*key == "tournaments.standings.beaten", |cell| {
                    cell.tooltip(|window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(t(
                            "tournaments.standings.beatenHint",
                        ))
                        .build(window, cx)
                    })
                })
        }))
        .children(result_key.map(|key| cell(t(key), result_width)));
    page_panel(colors).child(
        div()
            .id(id)
            .role(Role::Table)
            .aria_label(title.clone())
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(panel_label("standings-heading", title, colors))
            .child(
                div()
                    .min_w_0()
                    .child(
                        div()
                            .min_w(px(width))
                            .flex()
                            .flex_col()
                            .child(labels)
                            .child(
                                crate::scrollbars::uniform(
                                    uniform_list("standings-rows", len, move |range, _, cx| {
                                        range
                                            .map(|index| {
                                                let row = &rows[index];
                                                let medal = match row.place.as_str() {
                                                    "1" => Some(palette.color("league-gold")),
                                                    "2" => Some(palette.color("league-silver")),
                                                    "3" => Some(palette.color("league-bronze")),
                                                    _ => None,
                                                };
                                                div()
                                                    .id((
                                                        ElementId::from("standing"),
                                                        SharedString::from(row.id.clone()),
                                                    ))
                                                    .role(Role::Row)
                                                    .aria_label(
                                                        [row.place.as_str(), row.name.as_str()]
                                                            .into_iter()
                                                            .chain(
                                                                row.numeric
                                                                    .iter()
                                                                    .map(String::as_str),
                                                            )
                                                            .chain(std::iter::once(
                                                                row.result.as_str(),
                                                            ))
                                                            .filter(|value| !value.is_empty())
                                                            .collect::<Vec<_>>()
                                                            .join(" · "),
                                                    )
                                                    .flex()
                                                    .items_center()
                                                    .w_full()
                                                    .h(px(38.))
                                                    .px(palette.space(2))
                                                    .gap(palette.space(2))
                                                    .border_t_1()
                                                    .border_color(palette.border)
                                                    .hover(|row| row.bg(palette.surface_hover))
                                                    .child(
                                                        div().w(px(54.)).flex_none().child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .w(px(24.))
                                                                .h(px(22.))
                                                                .rounded(palette.radius("sm"))
                                                                .text_color(palette.muted)
                                                                .when_some(medal, |rank, tone| {
                                                                    rank.text_color(tone)
                                                                        .bg(tone.opacity(0.12))
                                                                        .font_weight(
                                                                            FontWeight::SEMIBOLD,
                                                                        )
                                                                })
                                                                .child(row.place.clone()),
                                                        ),
                                                    )
                                                    .child(
                                                        share(NAME_WIDTH)
                                                            .when(row.champion, |cell| {
                                                                cell.font_weight(
                                                                    FontWeight::SEMIBOLD,
                                                                )
                                                            })
                                                            .child(
                                                                if let Some((faf_id, profile)) =
                                                                    &row.player
                                                                {
                                                                    shared::entrant_name_unrated(
                                                                        "standing-player",
                                                                        &row.name,
                                                                        *faf_id,
                                                                        profile.as_ref(),
                                                                        &core,
                                                                        cx,
                                                                    )
                                                                } else {
                                                                    div()
                                                                        .truncate()
                                                                        .child(row.name.clone())
                                                                        .into_any_element()
                                                                },
                                                            ),
                                                    )
                                                    .when(rated, |line| {
                                                        let profile = row.player.as_ref().and_then(
                                                            |(_, profile)| profile.as_ref(),
                                                        );
                                                        line.child(
                                                            shared::rating_cell(profile, &palette)
                                                                .flex_1()
                                                                .min_w(px(METRIC_WIDTH))
                                                                .text_left()
                                                                .text_size(px(12.)),
                                                        )
                                                    })
                                                    .children(row.numeric.iter().map(|value| {
                                                        cell(value.clone(), METRIC_WIDTH)
                                                    }))
                                                    .children(result_key.map(|_| {
                                                        cell(row.result.clone(), result_width)
                                                    }))
                                            })
                                            .collect::<Vec<_>>()
                                    })
                                    .h(px((len as f32 * 38.).min(456.))),
                                    None,
                                )
                                .with_gutter(),
                            ),
                    )
                    .overflow_x_scrollbar()
                    .id("standings-scroll"),
            ),
    )
}
