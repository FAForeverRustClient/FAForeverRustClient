use faf_domain::state::tourney::{
    MatchStatus, PoolAction, Tourney, TourneyMatch, TourneyStatus, VetoTeamA, VetoTurn,
};

use crate::i18n::{t, t_args, t_count, t_plural};

use super::Section;

pub(super) struct Turn {
    pub(super) text: String,
    pub(super) cta: &'static str,
    pub(super) section: Section,
}

fn turn(text: String, cta: &'static str, section: Section) -> Option<Turn> {
    Some(Turn { text, cta, section })
}

pub(super) fn for_event(event: &Tourney, organiser: bool) -> Option<Turn> {
    let viewer = &event.viewer;
    let mine = viewer.member_team_id.as_deref();
    if let Some(report) = event
        .matches
        .iter()
        .find(|entry| event.may_confirm(entry))
        .and_then(|entry| entry.pending_report.as_ref())
    {
        let score = format!("{}–{}", report.score1, report.score2);
        return turn(
            t_args("tournaments.turn.confirmScore", &[("score", &score)]),
            "tournaments.turn.reviewScore",
            Section::Bracket,
        );
    }
    if event.status == TourneyStatus::Signup {
        if organiser {
            let count = event.pending_signups().len();
            if count > 0 {
                return turn(
                    t_count("tournaments.turn.signupRequests", count as i64),
                    "tournaments.turn.reviewRequests",
                    Section::Players,
                );
            }
        }
        if let Some(team) = event
            .my_team()
            .filter(|team| event.is_captain_of(team) && !team.join_requests.is_empty())
        {
            return turn(
                t_count(
                    "tournaments.turn.joinRequests",
                    team.join_requests.len() as i64,
                ),
                "tournaments.turn.reviewRequests",
                Section::Teams,
            );
        }
    }
    if let Some(picks) = event.picks.as_ref().filter(|picks| picks.open) {
        if let Some(team) = picks.turn.as_deref() {
            if picks.my_turn {
                let mut text = t("tournaments.turn.pickOpponent");
                if let Some(seconds) = picks.seconds_left {
                    let minutes = (i64::from(seconds).saturating_add(30) / 60).max(1);
                    text.push(' ');
                    text.push_str(&t_count("tournaments.turn.pickMinutesLeft", minutes));
                }
                return turn(text, "tournaments.turn.pickOpponentCta", Section::Bracket);
            }
            if organiser {
                return turn(
                    t_args(
                        "tournaments.turn.waitingOnPick",
                        &[("team", team_name(event, team))],
                    ),
                    "tournaments.turn.viewPicks",
                    Section::Bracket,
                );
            }
        }
    }
    if !organiser
        && event
            .draft_turn()
            .and_then(|id| event.team(id))
            .is_some_and(|team| event.is_captain_of(team))
    {
        return turn(
            t("tournaments.turn.draftPick"),
            "tournaments.turn.goToDraft",
            Section::Teams,
        );
    }
    if viewer.logged_in && event.my_mention_count > 0 {
        return turn(
            t_count(
                "tournaments.turn.mentioned",
                i64::from(event.my_mention_count),
            ),
            "tournaments.turn.openChat",
            Section::Chat,
        );
    }
    if organiser && event.chat_ping_count > 0 {
        return turn(
            t_count("tournaments.turn.pinged", i64::from(event.chat_ping_count)),
            "tournaments.turn.openChat",
            Section::Chat,
        );
    }
    if organiser && event.veto.team_a == VetoTeamA::Manual {
        let unset = event
            .matches
            .iter()
            .filter(|entry| event.may_set_veto_sides(entry))
            .count();
        if unset > 0 {
            return turn(
                t_count("tournaments.turn.setSides", unset as i64),
                "tournaments.turn.setThemNow",
                Section::Vetoes,
            );
        }
    }
    let mine = mine?;
    let opponent = |entry: &TourneyMatch| {
        entry
            .opponent_of(mine)
            .map_or("", |opponent| team_name(event, opponent))
    };
    if let Some((entry, next)) = event
        .matches
        .iter()
        .find_map(|entry| map_turn(event, entry).map(|next| (entry, next)))
    {
        let key = if next.action == PoolAction::Ban {
            "tournaments.turn.mapBan"
        } else {
            "tournaments.turn.mapPick"
        };
        return turn(
            t_args(key, &[("team", opponent(entry))]),
            "tournaments.turn.goToVeto",
            Section::Vetoes,
        );
    }
    if !event.faction_veto_on() {
        return None;
    }
    let mut owed = event
        .matches
        .iter()
        .filter(|entry| entry.status != MatchStatus::Done)
        .filter_map(|entry| {
            let run = entry.faction_veto.as_ref()?;
            (run.games_owed() > 0).then_some((entry, run))
        });
    let (entry, run) = owed.next()?;
    let first_games = run.games_owed();
    let games = owed.fold(first_games, |total, (_, run)| total + run.games_owed());
    let text = if games == 1 {
        let ban = run
            .games
            .iter()
            .find_map(|game| game.next)
            .is_some_and(|step| step.action == PoolAction::Ban);
        t_args(
            if ban {
                "tournaments.turn.factionBan"
            } else {
                "tournaments.turn.factionPick"
            },
            &[("team", opponent(entry))],
        )
    } else if games == first_games {
        t_plural(
            "tournaments.turn.factionGamesVs",
            i64::from(games),
            &[("team", opponent(entry))],
        )
    } else {
        t_count("tournaments.turn.factionGames", i64::from(games))
    };
    turn(text, "tournaments.turn.goToFactionVeto", Section::Vetoes)
}

pub(super) fn map_turn(event: &Tourney, entry: &TourneyMatch) -> Option<VetoTurn> {
    if !event.may_veto(entry) {
        return None;
    }
    let turn = entry.veto.as_ref()?.current_turn()?;
    event
        .team(&turn.team_id)
        .filter(|team| event.is_captain_of(team))?;
    Some(turn)
}

fn team_name<'a>(event: &'a Tourney, id: &str) -> &'a str {
    event.team(id).map_or("", |team| team.name.as_str())
}
