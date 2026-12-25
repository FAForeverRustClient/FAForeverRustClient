//! Reporting a series game by game (#866): every game with its map, its
//! winner or a draw, and its replay, and the score counted from them. A port
//! of `bracket/gameReport.ts` (the rules) and `bracket/GameRows.tsx` (the
//! editor and the table).

use faf_domain::state::tourney::{BracketSide, TourneyGame, TourneyMatch};
use faf_domain::state::ReplayCommand;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::{Selectable, Sizable};
use std::rc::Rc;

use super::bracket::round_pool;
use super::*;
use crate::i18n::t_args;
use crate::menu::AccessibleMenu;

/// Who won one game, as the editor holds it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum GameWinner {
    #[default]
    Open,
    /// `team1` or `team2` of the match.
    Side(usize),
    Draw,
}

/// One row of the editor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct GameRow {
    /// A map id of the event, or nothing yet.
    pub map: String,
    pub winner: GameWinner,
    pub replay: String,
}

/// Where a series starts: the confirmed score, and how many games decided it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct GameStart {
    pub score: [i32; 2],
    pub played: i32,
}

/// The score and numbering a list of rows comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct GameTally {
    pub score: [i32; 2],
    /// Each row's game number: a draw keeps its number for the game after it.
    pub numbers: Vec<i32>,
    /// The number of the next game to be played.
    pub next: i32,
    /// Whether a side has the wins the series needs.
    pub over: bool,
}

/// What the rows still lack, and the game it is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GameProblem {
    Winner(i32),
    Map(i32),
    Replay(i32),
}

pub(super) fn needed(entry: &TourneyMatch) -> i32 {
    (entry.best_of.max(1) + 1) / 2
}

/// The head start a grand final's upper-bracket side has, as a score.
fn head_start(entry: &TourneyMatch) -> i32 {
    i32::from(entry.handicap > 0)
}

/// A player's report starts from the confirmed score.
pub(super) fn confirmed_start(entry: &TourneyMatch) -> GameStart {
    let head = head_start(entry);
    let one = entry.score1.filter(|score| *score >= 0).unwrap_or(head);
    let two = entry.score2.filter(|score| *score >= 0).unwrap_or(0);
    GameStart {
        score: [one, two],
        played: (one - head + two).max(0),
    }
}

/// An organiser's report is the whole series, from its head start.
pub(super) fn series_start(entry: &TourneyMatch) -> GameStart {
    GameStart {
        score: [head_start(entry), 0],
        played: 0,
    }
}

pub(super) fn tally(entry: &TourneyMatch, start: GameStart, rows: &[GameRow]) -> GameTally {
    let wins = needed(entry);
    let GameStart {
        mut score,
        mut played,
    } = start;
    let mut numbers = Vec::with_capacity(rows.len());
    for row in rows {
        numbers.push(played + 1);
        if let GameWinner::Side(side) = row.winner {
            score[side] += 1;
            played += 1;
        }
    }
    GameTally {
        score,
        numbers,
        next: played + 1,
        over: score.iter().any(|score| *score >= wins),
    }
}

/// Set `winner` on row `index` and drop every row after the game that decides
/// the series: a game after it cannot have been played.
pub(super) fn set_winner(
    entry: &TourneyMatch,
    start: GameStart,
    rows: &mut Vec<GameRow>,
    index: usize,
    winner: GameWinner,
) {
    if let Some(row) = rows.get_mut(index) {
        row.winner = winner;
    }
    if let Some(end) = (1..=rows.len()).find(|&end| tally(entry, start, &rows[..end]).over) {
        rows.truncate(end);
    }
}

/// A row for the next game: after a draw on the same map, else the planned
/// one.
pub(super) fn next_row(
    entry: &TourneyMatch,
    start: GameStart,
    planned: &[Option<String>],
    rows: &[GameRow],
) -> GameRow {
    let map = match rows.last() {
        Some(last) if last.winner == GameWinner::Draw => last.map.clone(),
        _ => usize::try_from(tally(entry, start, rows).next - 1)
            .ok()
            .and_then(|index| planned.get(index).cloned().flatten())
            .unwrap_or_default(),
    };
    GameRow {
        map,
        ..GameRow::default()
    }
}

fn round_maps(event: &Tourney, bracket: BracketSide, round: i32) -> Vec<String> {
    let of = |side: BracketSide, round: i32| {
        let key = format!("{}:{round}", side.as_wire());
        event
            .round_maps
            .iter()
            .find(|held| held.round == key)
            .map(|held| held.map_ids.clone())
            .unwrap_or_default()
    };
    let own = of(bracket, round);
    if !own.is_empty() {
        return own;
    }
    match bracket {
        BracketSide::ThirdPlace => of(BracketSide::Winners, round - 1),
        BracketSide::Decider => event
            .matches
            .iter()
            .filter(|held| held.bracket == BracketSide::Swiss)
            .map(|held| held.round)
            .max()
            .map(|last| of(BracketSide::Swiss, last))
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// The map each game is meant to be played on, by game: the veto's picks and
/// its decider; without a veto, the maps pinned to the round.
pub(super) fn planned_game_maps(event: &Tourney, entry: &TourneyMatch) -> Vec<Option<String>> {
    if let Some(veto) = entry
        .veto
        .as_ref()
        .filter(|veto| !veto.picks.is_empty() || veto.decider.is_some())
    {
        let picks = veto
            .picks
            .iter()
            .filter_map(|pick| Some((pick.game?, pick.map.clone())));
        let decider = veto
            .decider
            .iter()
            .map(|decider| (decider.game, decider.map.clone()));
        let mut planned = Vec::new();
        for (game, map) in picks.chain(decider) {
            // The number comes from the service: no series is this long.
            let Some(index) = usize::try_from(game - 1).ok().filter(|index| *index < 64) else {
                continue;
            };
            if planned.len() <= index {
                planned.resize(index + 1, None);
            }
            planned[index] = Some(map);
        }
        return planned;
    }
    round_maps(event, entry.bracket, entry.round)
        .into_iter()
        .map(Some)
        .collect()
}

/// The maps a game can be reported on: the planned ones first, then the rest
/// of the match's pool; with neither, or for an organiser, every map of the
/// event. Never one the viewer may not see yet.
pub(super) fn game_map_choices(event: &Tourney, entry: &TourneyMatch) -> Vec<String> {
    let mut choices: Vec<String> = Vec::new();
    let mut add = |id: &String| {
        let open = event.map_db.iter().any(|map| map.id == *id && !map.masked);
        if open && !choices.contains(id) {
            choices.push(id.clone());
        }
    };
    planned_game_maps(event, entry)
        .iter()
        .flatten()
        .for_each(&mut add);
    if event.veto.enabled {
        if let Some((pool, _)) = round_pool(event, entry.bracket, entry.round, Some(&entry.id)) {
            pool.map_ids.iter().for_each(&mut add);
        }
    }
    if choices.is_empty() || event.viewer.organiser {
        for map in event.map_db.iter().filter(|map| !map.masked) {
            if !choices.contains(&map.id) {
                choices.push(map.id.clone());
            }
        }
    }
    choices
}

/// The first thing the rows lack. A player's report (`strict`) needs a map
/// wherever there are maps to choose from, and a replay for every game won; an
/// organiser's needs neither.
pub(super) fn game_problem(
    entry: &TourneyMatch,
    start: GameStart,
    rows: &[GameRow],
    maps_offered: bool,
    strict: bool,
) -> Option<GameProblem> {
    let numbers = tally(entry, start, rows).numbers;
    rows.iter().zip(numbers).find_map(|(row, game)| {
        if row.winner == GameWinner::Open {
            Some(GameProblem::Winner(game))
        } else if strict && maps_offered && row.map.is_empty() {
            Some(GameProblem::Map(game))
        } else if strict && row.winner != GameWinner::Draw && row.replay.is_empty() {
            Some(GameProblem::Replay(game))
        } else {
            None
        }
    })
}

/// The rows as the report sends them. The service numbers the games itself.
pub(super) fn games_of(
    entry: &TourneyMatch,
    start: GameStart,
    rows: &[GameRow],
) -> Vec<TourneyGame> {
    rows.iter()
        .zip(tally(entry, start, rows).numbers)
        .map(|(row, number)| TourneyGame {
            number,
            map: (!row.map.is_empty()).then(|| row.map.clone()),
            winner: match row.winner {
                GameWinner::Side(0) => entry.team1.clone(),
                GameWinner::Side(_) => entry.team2.clone(),
                GameWinner::Open | GameWinner::Draw => None,
            },
            replay: row.replay.clone(),
        })
        .collect()
}

/// Stored games as editor rows, for an organiser's correction.
pub(super) fn rows_of(entry: &TourneyMatch, games: &[TourneyGame]) -> Vec<GameRow> {
    games
        .iter()
        .map(|game| GameRow {
            map: game.map.clone().unwrap_or_default(),
            winner: match &game.winner {
                None => GameWinner::Draw,
                winner if *winner == entry.team1 => GameWinner::Side(0),
                winner if *winner == entry.team2 => GameWinner::Side(1),
                Some(_) => GameWinner::Open,
            },
            replay: game.replay.clone(),
        })
        .collect()
}

/// A replay id as the field holds it: digits only.
pub(super) fn replay_digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).take(24).collect()
}

/// One line of the games table, with its names looked up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct GameLine {
    number: i32,
    map: Option<String>,
    winner: Option<String>,
    replay: String,
}

pub(super) fn game_lines(event: &Tourney, games: &[TourneyGame]) -> Vec<GameLine> {
    games
        .iter()
        .map(|game| GameLine {
            number: game.number,
            map: game.map.as_deref().map(|id| maps::map_name(event, id)),
            winner: game.winner.as_deref().map(|id| {
                event
                    .team(id)
                    .map(|team| team.display_name(&event.players))
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| t("tournaments.bracket.tbd"))
            }),
            replay: game.replay.clone(),
        })
        .collect()
}

/// A series' games as reported: number, map, winner or a draw, replay. With
/// `watch`, a replay plays in the client.
pub(super) fn games_table(
    id: &'static str,
    lines: &[GameLine],
    watch: Option<&Entity<Core>>,
    colors: &Tokens,
) -> Stateful<Div> {
    let has_map = lines.iter().any(|line| line.map.is_some());
    let row = || {
        div()
            .flex()
            .items_center()
            .gap(colors.space(3))
            .px(colors.space(2))
            .py(px(5.))
    };
    let number = || div().flex_none().w(px(48.));
    let replay = || div().flex_none().w(px(96.));
    div()
        .id(id)
        .role(Role::Table)
        .aria_label(t("tournaments.games.game"))
        .rounded(colors.radius("sm"))
        .border_1()
        .border_color(colors.border)
        .text_size(px(12.5))
        .child(
            row()
                .text_size(px(11.5))
                .text_color(colors.muted)
                .border_b_1()
                .border_color(colors.border)
                .child(number().child(t("tournaments.games.game")))
                .when(has_map, |row| {
                    row.child(div().flex_1().min_w_0().child(t("tournaments.games.map")))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(t("tournaments.games.winner")),
                )
                .child(replay().child(t("tournaments.games.replay"))),
        )
        .children(lines.iter().enumerate().map(|(index, line)| {
            let uid = line.replay.parse::<i32>().ok().filter(|uid| *uid > 0);
            row()
                .child(number().child(line.number.to_string()))
                .when(has_map, |row| {
                    row.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .children(line.map.clone()),
                    )
                })
                .child(match &line.winner {
                    Some(name) => div().flex_1().min_w_0().truncate().child(name.clone()),
                    None => div()
                        .flex_1()
                        .min_w_0()
                        .text_color(colors.muted)
                        .child(t("tournaments.games.draw")),
                })
                .child(replay().child(match (watch, uid) {
                    (Some(core), Some(uid)) => {
                        let core = core.clone();
                        button(("watch-game", index), uid.to_string())
                            .small()
                            .accessibility_label(crate::i18n::label(
                                "tournaments.matches.watchReplay",
                            ))
                            .on_click(move |_, _, cx| {
                                core.read(cx).dispatch(ReplayCommand::WatchVault { uid })
                            })
                            .into_any_element()
                    }
                    _ => line.replay.clone().into_any_element(),
                }))
        }))
}

/// What the editor needs of the event, taken when the dialog opens.
pub(super) struct GamesContext {
    pub start: GameStart,
    pub planned: Vec<Option<String>>,
    /// Map ids with their names.
    pub choices: Vec<(String, String)>,
    /// The games confirmed so far, and those waiting for an answer.
    pub confirmed: Vec<GameLine>,
    pub pending: Vec<GameLine>,
}

impl GamesContext {
    pub(super) fn new(event: &Tourney, entry: &TourneyMatch, organiser: bool) -> Self {
        Self {
            start: if organiser {
                series_start(entry)
            } else {
                confirmed_start(entry)
            },
            planned: planned_game_maps(event, entry),
            choices: game_map_choices(event, entry)
                .into_iter()
                .map(|id| {
                    let name = maps::map_name(event, &id);
                    (id, name)
                })
                .collect(),
            confirmed: game_lines(event, &entry.games),
            pending: entry
                .pending_report
                .as_ref()
                .map(|report| game_lines(event, &report.games))
                .unwrap_or_default(),
        }
    }
}

/// What a row or its buttons ask the editor to do.
#[derive(Clone, Debug)]
pub(super) enum GameEdit {
    Map(usize, String),
    Winner(usize, GameWinner),
    Add,
    RemoveLast,
}

type OnEdit = Rc<dyn Fn(GameEdit, &mut Window, &mut App)>;

pub(super) struct GamesEditor<'a> {
    pub entry: &'a TourneyMatch,
    pub context: &'a GamesContext,
    pub names: &'a [String; 2],
    pub rows: &'a [GameRow],
    /// The replay field of each row.
    pub fields: &'a [Entity<InputState>],
    /// An organiser's rows: no replay or map required, and none at all is a
    /// result without games.
    pub organiser: bool,
    pub problem: Option<GameProblem>,
    pub on_edit: OnEdit,
}

impl GamesEditor<'_> {
    pub(super) fn render(&self, colors: &Tokens) -> Div {
        let counted = tally(self.entry, self.context.start, self.rows);
        let edit = |edit: GameEdit| {
            let on_edit = self.on_edit.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                on_edit(edit.clone(), window, cx)
            }
        };
        stack(colors)
            .gap(colors.space(3))
            .when(self.rows.is_empty(), |editor| {
                editor.child(muted(t("tournaments.games.none"), colors))
            })
            .children(
                self.rows
                    .iter()
                    .zip(&counted.numbers)
                    .zip(self.fields)
                    .enumerate()
                    .map(|(index, ((row, number), field))| {
                        self.row(index, row, *number, field, colors)
                    }),
            )
            .child(
                actions(colors)
                    .child(
                        button("add-game", t("tournaments.games.add"))
                            .disabled(counted.over)
                            .on_click(edit(GameEdit::Add)),
                    )
                    .when(self.rows.len() > usize::from(!self.organiser), |buttons| {
                        buttons.child(
                            button("remove-game", t("tournaments.games.removeLast"))
                                .on_click(edit(GameEdit::RemoveLast)),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(colors.space(2))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(t_args(
                        "tournaments.games.score",
                        &[
                            ("team1", &self.names[0]),
                            ("team2", &self.names[1]),
                            (
                                "score",
                                &format!("{}–{}", counted.score[0], counted.score[1]),
                            ),
                        ],
                    )))
                    .when(counted.over, |line| {
                        line.child(muted(t("tournaments.games.decided"), colors))
                    }),
            )
            .children(self.problem.map(|problem| {
                let (key, game) = match problem {
                    GameProblem::Winner(game) => ("tournaments.games.problemWinner", game),
                    GameProblem::Map(game) => ("tournaments.games.problemMap", game),
                    GameProblem::Replay(game) => ("tournaments.games.problemReplay", game),
                };
                muted(t_args(key, &[("game", &game.to_string())]), colors)
            }))
    }

    fn row(
        &self,
        index: usize,
        row: &GameRow,
        number: i32,
        field: &Entity<InputState>,
        colors: &Tokens,
    ) -> Div {
        let again = index > 0 && self.rows[index - 1].winner == GameWinner::Draw;
        let label = t_args(
            "tournaments.mapblock.gameLabel",
            &[("number", &number.to_string())],
        );
        let winners = [
            (GameWinner::Side(0), self.names[0].clone()),
            (GameWinner::Side(1), self.names[1].clone()),
            (GameWinner::Draw, t("tournaments.games.draw")),
        ];
        let optional = self.organiser || row.winner == GameWinner::Draw;
        field_placeholder(
            stack(colors)
                .gap(colors.space(2))
                .p(colors.space(2))
                .rounded(colors.radius("sm"))
                .border_1()
                .border_color(colors.border)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(colors.space(2))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .gap(colors.space(1))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(label.clone())
                                .when(again, |line| {
                                    line.child(
                                        muted(t("tournaments.games.again"), colors)
                                            .font_weight(FontWeight::NORMAL),
                                    )
                                }),
                        )
                        .when(!self.context.choices.is_empty(), |line| {
                            line.child(self.map_menu(index, row, &label))
                        }),
                )
                .child(
                    actions(colors)
                        .id(("game-winner", index))
                        .role(Role::Group)
                        .aria_label(format!("{label}: {}", t("tournaments.games.winner")))
                        .children(winners.into_iter().enumerate().map(
                            |(choice, (winner, name))| {
                                let on_edit = self.on_edit.clone();
                                let picked = row.winner == winner;
                                button(("game-winner-choice", index * 3 + choice), name)
                                    .when(picked, |button| button.primary())
                                    .selected(picked)
                                    .on_click(move |_, window, cx| {
                                        on_edit(GameEdit::Winner(index, winner), window, cx)
                                    })
                            },
                        )),
                ),
            field,
            &format!("{label}: {}", t("tournaments.games.replayId")),
            optional,
            colors,
        )
    }

    fn map_menu(&self, index: usize, row: &GameRow, label: &str) -> impl IntoElement {
        let mut options = self.context.choices.clone();
        if self.organiser {
            options.insert(0, (String::new(), t("tournaments.games.noMap")));
        }
        let picked = options
            .iter()
            .find(|(id, _)| *id == row.map && !id.is_empty())
            .map_or_else(
                || t("tournaments.games.chooseMap"),
                |(_, name)| name.clone(),
            );
        let current = row.map.clone();
        let on_edit = self.on_edit.clone();
        button(("game-map", index), picked.clone())
            .accessibility_label(format!("{label}: {}: {picked}", t("tournaments.games.map")))
            .dropdown_caret(true)
            .accessible_menu(move |menu, _, _| {
                options
                    .iter()
                    .fold(menu.scrollable(true).max_h(px(320.)), |menu, (id, name)| {
                        let on_edit = on_edit.clone();
                        let id = id.clone();
                        menu.item(
                            PopupMenuItem::new(name.clone())
                                .checked(id == current)
                                .on_click(move |_, window, cx| {
                                    on_edit(GameEdit::Map(index, id.clone()), window, cx)
                                }),
                        )
                    })
            })
    }
}

/// The replay id under a row, with the hint that says when it may be left out.
fn field_placeholder(
    row: Div,
    field: &Entity<InputState>,
    label: &str,
    optional: bool,
    colors: &Tokens,
) -> Div {
    let hint = if optional {
        "tournaments.games.replayOptional"
    } else {
        "tournaments.games.replayId"
    };
    row.child(
        div()
            .flex()
            .items_center()
            .gap(colors.space(2))
            .child(muted(t(hint), colors).flex_none())
            .child(
                div().flex_1().child(
                    Input::new(field)
                        .small()
                        .min_h(px(32.))
                        .bg(colors.bg)
                        .text_size(crate::text_scale::body())
                        .aria_label(label.to_owned()),
                ),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::state::tourney::MatchStatus;
    use std::prelude::rust_2021::test;

    fn entry(best_of: i32) -> TourneyMatch {
        TourneyMatch {
            id: "m1".into(),
            bracket: BracketSide::Winners,
            round: 1,
            index: 0,
            best_of,
            handicap: 0,
            division: 0,
            team1: Some("a".into()),
            team2: Some("b".into()),
            score1: None,
            score2: None,
            status: MatchStatus::Ready,
            winner: None,
            loser: None,
            winner_to: None,
            loser_to: None,
            pending_report: None,
            veto: None,
            faction_veto: None,
            entrants: Vec::new(),
            winners: Vec::new(),
            points: Vec::new(),
            is_final: false,
            replay_ids: Vec::new(),
            draw_replay_ids: Vec::new(),
            forfeit: None,
            games: Vec::new(),
        }
    }

    fn row(winner: GameWinner) -> GameRow {
        GameRow {
            map: "m".into(),
            winner,
            replay: "1".into(),
        }
    }

    #[test]
    fn a_draw_keeps_its_number_and_scores_nothing() {
        let entry = entry(3);
        let rows = [
            row(GameWinner::Side(0)),
            row(GameWinner::Draw),
            row(GameWinner::Side(1)),
        ];
        let counted = tally(&entry, series_start(&entry), &rows);
        assert_eq!(counted.score, [1, 1]);
        assert_eq!(counted.numbers, [1, 2, 2]);
        assert_eq!((counted.next, counted.over), (3, false));
    }

    #[test]
    fn games_after_the_deciding_one_are_dropped() {
        let entry = entry(3);
        let start = series_start(&entry);
        let mut rows = vec![
            row(GameWinner::Side(0)),
            row(GameWinner::Side(1)),
            row(GameWinner::Side(0)),
        ];
        set_winner(&entry, start, &mut rows, 1, GameWinner::Side(0));
        assert_eq!(rows.len(), 2);
        assert!(tally(&entry, start, &rows).over);
    }

    #[test]
    fn a_handicap_starts_the_series_at_one() {
        let mut entry = entry(5);
        entry.handicap = 1;
        assert_eq!(series_start(&entry).score, [1, 0]);
        entry.score1 = Some(2);
        entry.score2 = Some(1);
        let start = confirmed_start(&entry);
        assert_eq!((start.score, start.played), ([2, 1], 2));
    }

    #[test]
    fn the_next_game_takes_the_planned_map_and_a_draw_repeats_its_own() {
        let entry = entry(3);
        let start = series_start(&entry);
        let planned = [Some("a".to_owned()), None, Some("c".to_owned())];
        assert_eq!(next_row(&entry, start, &planned, &[]).map, "a");
        let drawn = [row(GameWinner::Draw)];
        assert_eq!(next_row(&entry, start, &planned, &drawn).map, "m");
        let one = [row(GameWinner::Side(0))];
        assert_eq!(next_row(&entry, start, &planned, &one).map, "");
    }

    #[test]
    fn a_player_needs_a_map_and_a_replay_and_an_organiser_neither() {
        let entry = entry(3);
        let start = series_start(&entry);
        let mut game = GameRow::default();
        let problem = |game: &GameRow, strict| {
            game_problem(&entry, start, std::slice::from_ref(game), true, strict)
        };
        assert_eq!(problem(&game, false), Some(GameProblem::Winner(1)));
        game.winner = GameWinner::Side(0);
        assert_eq!(problem(&game, false), None);
        assert_eq!(problem(&game, true), Some(GameProblem::Map(1)));
        game.map = "m".into();
        assert_eq!(problem(&game, true), Some(GameProblem::Replay(1)));
        game.winner = GameWinner::Draw;
        assert_eq!(problem(&game, true), None);
    }

    #[test]
    fn stored_games_survive_the_editor() {
        let entry = entry(3);
        let rows = [
            row(GameWinner::Side(0)),
            row(GameWinner::Draw),
            row(GameWinner::Side(1)),
        ];
        let games = games_of(&entry, series_start(&entry), &rows);
        assert_eq!(games[1].winner, None);
        assert_eq!(games[2].winner.as_deref(), Some("b"));
        assert_eq!(rows_of(&entry, &games), rows);
        assert_eq!(replay_digits("#21 534x"), "21534");
    }
}
