use faf_domain::state::PlayerSummary;
use gpui_kit::component::scroll::ScrollableElement;

use super::*;

/// The picture and its gap before a player's name.
const AVATAR_WIDTH: f32 = 64.;
const PLACE_WIDTH: f32 = 46.;
/// The least a narrow window leaves a name, its picture included.
const LEAST_NAME: f32 = 116.;
/// What a panel's padding and border take on both sides together.
const PANEL_EDGES: f32 = 42.;

/// The room a text takes, near enough to size a column by.
fn text_width(text: &str) -> f32 {
    text.chars().count() as f32 * 7.5 + 10.
}

struct Row {
    id: String,
    place: String,
    name: String,
    player: Option<(Option<i32>, Option<PlayerSummary>)>,
    champion: bool,
    numeric: Vec<String>,
    result: String,
}

/// One table of the page, before its columns have their widths.
struct Table {
    id: ElementId,
    title: String,
    name_key: &'static str,
    metrics: Vec<&'static str>,
    result_key: Option<&'static str>,
    rows: Vec<Row>,
    note: Option<String>,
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
        let mut list = Vec::new();
        for (index, group) in event.imported_groups.iter().enumerate() {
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
            list.push(Table {
                id: ("imported-group", index).into(),
                title: group.name.clone(),
                name_key: "tournaments.standings.player",
                metrics: vec![
                    "tournaments.standings.winLoss",
                    "tournaments.standings.games",
                ],
                result_key: None,
                rows,
                note: None,
            });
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
            list.push(Table {
                id: "imported-final".into(),
                title: t("tournaments.standings.finalPlacings"),
                name_key: "tournaments.standings.player",
                metrics: Vec::new(),
                result_key: None,
                rows,
                note: Some(t("tournaments.standings.placingsNote")),
            });
        }
        return tables(list, d);
    }

    let rows = event.standings();
    if event.standings_kind() == StandingsKind::None || rows.is_empty() {
        return page_panel(colors).child(muted(t("tournaments.standings.none"), colors));
    }
    if event.standings_kind() != StandingsKind::Swiss {
        let main = from_standings(
            "standings-main",
            t("tournaments.section.standings"),
            event,
            rows,
            state,
        );
        return tables(vec![main], d);
    }

    let mut list = Vec::new();
    let divisions = presentation::swiss_divisions(event);
    if divisions > 0 {
        for number in 1..=divisions {
            let own = presentation::division_event(event, number);
            let rows = own.standings();
            if !rows.is_empty() {
                list.push(from_standings(
                    ("swiss-standings-division", number as usize),
                    division_label(number),
                    &own,
                    rows,
                    state,
                ));
            }
        }
        return tables(list, d);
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
            list.push(from_standings(
                "playoff-standings",
                t("tournaments.standings.playoffTitle"),
                &view,
                rows,
                state,
            ));
        }
    }
    // What it takes to go through is in each row's status.
    list.push(from_standings(
        "swiss-standings",
        t("tournaments.standings.swissTitle"),
        event,
        rows,
        state,
    ));
    tables(list, d)
}

fn from_standings(
    id: impl Into<ElementId>,
    title: String,
    event: &Tourney,
    rows: Vec<Standing>,
    state: &TourneyState,
) -> Table {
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
    Table {
        id: id.into(),
        title,
        name_key: if event.team_size == 1 {
            "tournaments.standings.player"
        } else {
            "tournaments.standings.team"
        },
        metrics: columns,
        result_key: last_col,
        rows,
        note: None,
    }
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

/// The widths of a table's columns.
struct Widths {
    place: f32,
    name: f32,
    rating: Option<f32>,
    metrics: Vec<f32>,
    result: Option<f32>,
}

impl Widths {
    /// Each column is as wide as what stands in it and the table as wide as its
    /// columns: a short line is followed from the name to its numbers at a glance.
    fn new(table: &Table) -> Self {
        let rows = &table.rows;
        let widest = |texts: &mut dyn Iterator<Item = f32>| texts.fold(0., f32::max);
        let rated = rows.iter().any(|row| {
            (row.player.as_ref())
                .and_then(|(_, profile)| profile.as_ref()?.headline_rating())
                .is_some()
        });
        Self {
            place: text_width(&t("tournaments.standings.place")).max(PLACE_WIDTH),
            name: widest(&mut rows.iter().map(|row| {
                text_width(&row.name)
                    + if row.player.is_some() {
                        AVATAR_WIDTH
                    } else {
                        0.
                    }
            }))
            .clamp(140., 300.),
            rating: rated.then(|| text_width(&t("tournaments.entrants.ratingColumn"))),
            metrics: (table.metrics.iter().enumerate())
                .map(|(index, key)| {
                    widest(
                        &mut rows
                            .iter()
                            .filter_map(|row| row.numeric.get(index))
                            .map(|value| text_width(value)),
                    )
                    .max(text_width(&t(key)))
                })
                .collect(),
            result: table.result_key.map(|key| {
                widest(&mut rows.iter().map(|row| text_width(&row.result)))
                    .max(text_width(&t(key)))
                    .min(300.)
            }),
        }
    }

    fn total(&self, colors: &Tokens) -> f32 {
        let columns = [self.place, self.name]
            .into_iter()
            .chain(self.rating)
            .chain(self.metrics.iter().copied())
            .chain(self.result)
            .collect::<Vec<_>>();
        columns.iter().sum::<f32>()
            + (columns.len() - 1) as f32 * f32::from(colors.space(3))
            + f32::from(colors.space(2)) * 2.
            + f32::from(crate::scrollbars::GUTTER)
    }
}

/// The tables of the page under each other, all as wide as the widest needs to
/// be and with their names in one column.
fn tables(list: Vec<Table>, d: &DetailContext<'_>) -> Div {
    let mut widths = list.iter().map(Widths::new).collect::<Vec<_>>();
    let name = widths.iter().map(|widths| widths.name).fold(0., f32::max);
    for widths in &mut widths {
        widths.name = name;
    }
    let widest = |widths: &[Widths]| {
        (widths.iter())
            .map(|widths| widths.total(d.colors))
            .fold(0., f32::max)
    };
    // In a narrow window long names are cut before the table scrolls sideways.
    let over = widest(&widths) + PANEL_EDGES - f32::from(d.width);
    if over > 0. {
        for widths in &mut widths {
            widths.name = (name - over).max(LEAST_NAME.min(name));
        }
    }
    let width = widest(&widths);
    stack(d.colors).children(
        list.into_iter()
            .zip(widths)
            .map(|(entry, widths)| table(entry, widths, width, d)),
    )
}

fn table(table: Table, widths: Widths, width: f32, d: &DetailContext<'_>) -> Div {
    let Table {
        id,
        title,
        name_key,
        metrics,
        result_key,
        rows,
        note,
    } = table;
    let Widths {
        place: place_width,
        name: name_width,
        rating: rating_width,
        metrics: metric_widths,
        result: result_width,
    } = widths;
    let colors = d.colors;
    let core = d.core.clone();
    let len = rows.len();
    let scrolls = width + PANEL_EDGES > f32::from(d.width);
    let gap = f32::from(colors.space(3));
    let palette = colors.clone();
    let cell = |text: String, width| div().w(px(width)).flex_none().truncate().child(text);
    let labels = div()
        .flex()
        .items_center()
        .gap(px(gap))
        .h(px(32.))
        .px(colors.space(2))
        .pr(colors.space(2) + crate::scrollbars::GUTTER)
        .bg(colors.surface_raised)
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.muted)
        .child(cell(t("tournaments.standings.place"), place_width))
        .child(cell(t(name_key), name_width))
        .children(rating_width.map(|width| cell(t("tournaments.entrants.ratingColumn"), width)))
        .children(metrics.iter().zip(&metric_widths).map(|(key, width)| {
            cell(t(key), *width)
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
        .children((result_key.zip(result_width)).map(|(key, width)| cell(t(key), width)));
    // The panel's own padding and border around the table.
    page_panel(colors)
        .max_w(px(width + PANEL_EDGES))
        .child(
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
                                // The bar lies over the foot of what it scrolls.
                                .when(scrolls, |table| table.pb(crate::scrollbars::GUTTER))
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
                                                    .gap(px(gap))
                                                    .border_t_1()
                                                    .border_color(palette.border)
                                                    .hover(|row| row.bg(palette.surface_hover))
                                                    .child(
                                                        div().w(px(place_width)).flex_none().child(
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
                                                        div()
                                                            .w(px(name_width))
                                                            .flex_none()
                                                            .truncate()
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
                                                    .when_some(rating_width, |line, rating_width| {
                                                        let profile = row.player.as_ref().and_then(
                                                            |(_, profile)| profile.as_ref(),
                                                        );
                                                        line.child(
                                                            shared::rating_cell(profile, &palette)
                                                                .w(px(rating_width))
                                                                .text_left()
                                                                .text_size(px(12.)),
                                                        )
                                                    })
                                                    .children(
                                                        row.numeric.iter().zip(&metric_widths).map(
                                                            |(value, width)| {
                                                                cell(value.clone(), *width)
                                                            },
                                                        ),
                                                    )
                                                    .children(result_width.map(|result_width| {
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
        .children(note.map(|note| muted(note, colors)))
}
