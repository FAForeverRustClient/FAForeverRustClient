//! The one sentence under an event's name: whether the reader is in it, and
//! what they do next. Every stage of an event has an answer, so the line never
//! comes and goes; [`turn`] supplies the ones that wait on this account.

use faf_domain::state::tourney::{Formation, MatchStatus, Tourney, TourneyMatch, TourneyStatus};

use crate::i18n::{t, t_args, t_count};

use super::super::membership::takes_part;
use super::super::presentation as present;
use super::{sections, turn, Section};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tone {
    /// It waits on the reader.
    Act,
    /// The way forward is open to them.
    Go,
    /// They are in, and nothing is asked of them.
    In,
    Info,
}

pub(super) struct NextStep {
    pub(super) tone: Tone,
    pub(super) icon: &'static str,
    pub(super) title: String,
    pub(super) detail: String,
    /// Where it is done, and what the button that leads there says.
    pub(super) jump: Option<(&'static str, Section)>,
}

fn step(tone: Tone, icon: &'static str, title: String) -> NextStep {
    NextStep {
        tone,
        icon,
        title,
        detail: String::new(),
        jump: None,
    }
}

impl NextStep {
    fn detail(mut self, detail: String) -> Self {
        self.detail = detail;
        self
    }

    /// The same without the countdown to the start, for where the date is
    /// already in sight.
    pub(super) fn without_start(mut self, event: &Tourney, now: u32) -> Self {
        let starts = starts_in(event, now);
        self.detail = self
            .detail
            .split(" · ")
            .filter(|part| *part != starts)
            .collect::<Vec<_>>()
            .join(" · ");
        self
    }

    fn jump(mut self, label: &'static str, section: Section) -> Self {
        self.jump = Some((label, section));
        self
    }
}

pub(super) fn for_event(
    event: &Tourney,
    organiser: bool,
    streamer: bool,
    now: u32,
) -> Option<NextStep> {
    if event.abandoned {
        return Some(step(Tone::Info, "info", t("tournaments.list.abandoned")));
    }
    // A missed check-in costs the place; nothing else an event asks for in
    // this stage does.
    if event.may_check_in(now) {
        return Some(
            step(Tone::Act, "alert", t("tournaments.pending.checkin")).detail(
                match present::countdown_short(event.check_in_deadline, now) {
                    Some(time) => t_args("tournaments.next.checkInCloses", &[("time", &time)]),
                    None => starts_in(event, now),
                },
            ),
        );
    }
    if let Some(turn) = turn::for_event(event, organiser) {
        return Some(step(Tone::Act, "alert", turn.text).jump(turn.cta, turn.section));
    }
    match event.status {
        TourneyStatus::Signup => signup(event, now),
        TourneyStatus::Draft | TourneyStatus::Drafted => Some(forming(event)),
        TourneyStatus::Running => Some(if takes_part(event) {
            playing(event)
        } else {
            watching(event)
        }),
        TourneyStatus::Finished => finished(event, streamer),
        TourneyStatus::Unknown => None,
    }
}

/// The line beside the entry button of an event that is not public yet.
pub(super) fn draft(event: &Tourney, now: u32) -> NextStep {
    let starts = starts_in(event, now);
    if starts.is_empty() {
        step(Tone::Info, "info", t("tournaments.list.draftBadge"))
    } else {
        step(Tone::Info, "clock", starts)
    }
}

fn starts_in(event: &Tourney, now: u32) -> String {
    present::countdown_short(event.event_date, now).map_or_else(String::new, |time| {
        t_args("tournaments.list.startsIn", &[("time", &time)])
    })
}

fn closes_in(event: &Tourney, now: u32) -> String {
    present::countdown_short(event.signup_closes_at, now).map_or_else(String::new, |time| {
        t_args("tournaments.list.closesIn", &[("time", &time)])
    })
}

fn signup(event: &Tourney, now: u32) -> Option<NextStep> {
    let starts = starts_in(event, now);
    if !takes_part(event) {
        // The notice below the tabs says why, and until when.
        if event.my_ban.is_some() {
            return None;
        }
        if event.may_decline_invite() {
            return Some(
                step(Tone::Act, "alert", t("tournaments.pending.invite"))
                    .detail(closes_in(event, now)),
            );
        }
        if event.signup_opens_at.is_some_and(|opens| opens > now) {
            return Some(
                step(Tone::Info, "clock", t("tournaments.status.notOpenYet")).detail(t_args(
                    "tournaments.header.opensAt",
                    &[("when", &present::moment(event.signup_opens_at, now))],
                )),
            );
        }
        if event.signup_closes_at.is_some_and(|closes| closes <= now) {
            return Some(
                step(Tone::Info, "clock", t("tournaments.next.signupClosed")).detail(starts),
            );
        }
        return Some(
            step(Tone::Go, "plus", t("tournaments.status.signup"))
                .detail(present::join_facts([closes_in(event, now), starts])),
        );
    }
    let entrant = event
        .viewer
        .signed_up_player_id
        .as_deref()
        .and_then(|id| event.player(id));
    if entrant.is_some_and(|player| player.pending) {
        return Some(step(Tone::Info, "hourglass", t("tournaments.next.approval")).detail(starts));
    }
    let inside = || t("tournaments.next.in");
    if !event.teams_are_open() {
        return Some(step(Tone::In, "check", inside()).detail(starts));
    }
    Some(match event.my_team() {
        None => step(Tone::Act, "users", t("tournaments.next.needTeam"))
            .detail(closes_in(event, now))
            .jump("tournaments.next.findTeam", Section::Teams),
        Some(team) if !event.team_is_full(team) => {
            let missing = i64::from(event.team_size) - team.player_ids.len() as i64;
            step(
                Tone::Act,
                "users",
                t_count("tournaments.next.teamShort", missing),
            )
            .detail(closes_in(event, now))
            .jump("tournaments.next.openTeam", Section::Teams)
        }
        Some(team) if team.checked_in => {
            step(Tone::In, "check", t("tournaments.next.checkedIn")).detail(starts)
        }
        Some(_) => step(Tone::In, "check", inside()).detail(present::join_facts([
            event.check_in_opens_at.map_or_else(String::new, |opens| {
                t_args(
                    "tournaments.next.checkInOpens",
                    &[("when", &present::moment(Some(opens), now))],
                )
            }),
            starts,
        ])),
    })
}

fn forming(event: &Tourney) -> NextStep {
    let drafting = event.status == TourneyStatus::Draft;
    let what = t(if drafting {
        "tournaments.next.drafting"
    } else {
        "tournaments.next.bracketNext"
    });
    let step = if takes_part(event) {
        step(Tone::In, "check", t("tournaments.next.in")).detail(what)
    } else {
        step(Tone::Info, "hourglass", what)
    };
    if drafting && event.formation == Formation::Draft {
        step.jump("tournaments.next.watchDraft", Section::Teams)
    } else {
        step
    }
}

/// The match this team plays now or next: one under way before one that could
/// begin, and either before one still waiting for its other side.
pub(super) fn own_match(event: &Tourney) -> Option<&TourneyMatch> {
    let mine = event.viewer.member_team_id.as_deref()?;
    event
        .matches
        .iter()
        .filter(|entry| {
            entry.team1.as_deref() == Some(mine)
                || entry.team2.as_deref() == Some(mine)
                || entry.entrants.iter().any(|id| id == mine)
        })
        .filter_map(|entry| {
            let rank = match entry.status {
                MatchStatus::Live => 0,
                MatchStatus::Ready => 1,
                MatchStatus::Waiting => 2,
                MatchStatus::Bye | MatchStatus::Done => return None,
            };
            Some(((rank, entry.round), entry))
        })
        .min_by_key(|(order, _)| *order)
        .map(|(_, entry)| entry)
}

fn playing(event: &Tourney) -> NextStep {
    if let Some(entry) = own_match(event) {
        let length = (entry.best_of > 0).then(|| {
            t_args(
                "tournaments.setup.bestOf",
                &[("count", &entry.best_of.to_string())],
            )
        });
        let detail = present::join_facts([
            sections::result_round_label(event, entry),
            length.unwrap_or_default(),
        ]);
        let mine = event.viewer.member_team_id.as_deref().unwrap_or_default();
        let opponent = entry.opponent_of(mine).filter(|id| *id != "BYE");
        let title = match (opponent, entry.status) {
            (Some(id), _) => t_args(
                "tournaments.next.match",
                &[("team", &present::team_name(event, id))],
            ),
            (None, MatchStatus::Waiting) => {
                return step(Tone::In, "hourglass", t("tournaments.next.waitOpponent"))
                    .detail(detail)
                    .jump("tournaments.next.openBracket", Section::Bracket);
            }
            // A free-for-all lobby has no one opponent to name.
            (None, _) => t("tournaments.next.lobby"),
        };
        return step(Tone::Go, "play", title)
            .detail(detail)
            .jump("tournaments.next.openMatch", Section::Bracket);
    }
    let out = event.my_team().is_some_and(|team| team.eliminated);
    let (tone, icon, key) = if out {
        (Tone::Info, "flag", "tournaments.next.out")
    } else {
        (Tone::In, "hourglass", "tournaments.next.waitRound")
    };
    step(tone, icon, t(key))
        .detail(own_place(event))
        .jump("tournaments.next.openBracket", Section::Bracket)
}

fn own_place(event: &Tourney) -> String {
    event
        .my_team()
        .and_then(|team| team.final_rank)
        .map_or_else(String::new, |place| {
            t_args("tournaments.next.place", &[("place", &place.to_string())])
        })
}

fn watching(event: &Tourney) -> NextStep {
    let total = event
        .matches
        .iter()
        .filter(|entry| entry.status != MatchStatus::Bye)
        .count();
    let done = event
        .matches
        .iter()
        .filter(|entry| entry.status == MatchStatus::Done)
        .count();
    let live = event
        .matches
        .iter()
        .filter(|entry| entry.status == MatchStatus::Live)
        .count();
    let title = if live > 0 {
        t_count("tournaments.next.live", live as i64)
    } else {
        t("tournaments.status.running")
    };
    let detail = if total > 0 {
        t_args(
            "tournaments.next.progress",
            &[("done", &done.to_string()), ("total", &total.to_string())],
        )
    } else {
        String::new()
    };
    step(Tone::Info, "activity", title)
        .detail(detail)
        .jump("tournaments.next.openBracket", Section::Bracket)
}

fn finished(event: &Tourney, streamer: bool) -> Option<NextStep> {
    let champion = event.champion_team_id.as_deref().filter(|_| !streamer)?;
    let won = event.viewer.member_team_id.as_deref() == Some(champion);
    let step = if won {
        step(Tone::In, "trophy", t("tournaments.next.won"))
    } else {
        step(
            Tone::Info,
            "trophy",
            t_args(
                "tournaments.next.champion",
                &[("team", &present::team_name(event, champion))],
            ),
        )
        .detail(own_place(event))
    };
    Some(step.jump("tournaments.next.openResults", Section::Standings))
}

#[cfg(test)]
mod tests {
    use faf_domain::state::tourney::{
        BracketSide, Formation, MatchStatus, Tourney, TourneyMatch, TourneyStatus, TourneyTeam,
    };

    use super::{for_event, own_match, Tone};
    use crate::views::tournaments::event_frame::Section;

    const NOW: u32 = 1_000_000;

    fn event(status: TourneyStatus) -> Tourney {
        let mut event = Tourney {
            id: "cup".into(),
            status,
            published: true,
            team_size: 1,
            ..Default::default()
        };
        event.viewer.logged_in = true;
        event
    }

    fn enter(event: &mut Tourney) {
        event.viewer.signed_up_player_id = Some("p1".into());
        event.viewer.member_team_id = Some("t1".into());
        event.teams = ["t1", "t2"]
            .map(|id| TourneyTeam {
                id: id.into(),
                name: format!("Team {id}"),
                seed: 0,
                captain_id: None,
                player_ids: vec![id.replace('t', "p")],
                division: 0,
                checked_in: false,
                eliminated: false,
                out: None,
                final_rank: None,
                captain_renamed: false,
                join_requests: Vec::new(),
                invites: Vec::new(),
                withdrawn_after: None,
            })
            .into();
    }

    fn game(id: &str, round: i32, status: MatchStatus, sides: [Option<&str>; 2]) -> TourneyMatch {
        TourneyMatch {
            id: id.into(),
            bracket: BracketSide::Winners,
            round,
            index: 0,
            best_of: 3,
            handicap: 0,
            division: 0,
            team1: sides[0].map(str::to_owned),
            team2: sides[1].map(str::to_owned),
            score1: None,
            score2: None,
            status,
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

    fn tone(event: &Tourney) -> Option<Tone> {
        for_event(event, false, false, NOW).map(|step| step.tone)
    }

    #[test]
    fn an_open_signup_invites_and_an_entry_confirms() {
        let mut cup = event(TourneyStatus::Signup);
        assert_eq!(tone(&cup), Some(Tone::Go));
        cup.signup_opens_at = Some(NOW + 60);
        assert_eq!(tone(&cup), Some(Tone::Info));
        cup.signup_opens_at = None;
        cup.signup_closes_at = Some(NOW);
        assert_eq!(tone(&cup), Some(Tone::Info));
        enter(&mut cup);
        assert_eq!(tone(&cup), Some(Tone::In));
    }

    #[test]
    fn a_team_event_asks_for_a_team_then_for_the_check_in() {
        let mut cup = event(TourneyStatus::Signup);
        cup.formation = Formation::Open;
        cup.team_size = 2;
        cup.viewer.signed_up_player_id = Some("p1".into());
        let step = for_event(&cup, false, false, NOW).unwrap();
        assert_eq!(step.tone, Tone::Act);
        assert_eq!(step.jump.unwrap().1, Section::Teams);

        enter(&mut cup);
        cup.teams[0].player_ids.push("p3".into());
        let step = for_event(&cup, false, false, NOW).unwrap();
        assert_eq!(step.tone, Tone::Act, "a full team checks in");
        assert!(step.jump.is_none(), "the header's own button does it");
        cup.teams[0].checked_in = true;
        assert_eq!(tone(&cup), Some(Tone::In));
    }

    #[test]
    fn a_player_sees_the_match_that_can_be_played_first() {
        let mut cup = event(TourneyStatus::Running);
        enter(&mut cup);
        cup.matches = vec![
            game("done", 1, MatchStatus::Done, [Some("t1"), Some("t2")]),
            game("later", 3, MatchStatus::Waiting, [Some("t1"), None]),
            game("next", 2, MatchStatus::Ready, [Some("t2"), Some("t1")]),
            game("other", 2, MatchStatus::Live, [Some("t3"), Some("t4")]),
        ];
        assert_eq!(own_match(&cup).unwrap().id, "next");
        assert_eq!(tone(&cup), Some(Tone::Go));
        cup.matches.remove(2);
        assert_eq!(tone(&cup), Some(Tone::In));
        cup.matches.clear();
        cup.teams[0].eliminated = true;
        assert_eq!(tone(&cup), Some(Tone::Info));
    }

    #[test]
    fn streamer_mode_does_not_give_the_winner_away() {
        let mut cup = event(TourneyStatus::Finished);
        enter(&mut cup);
        cup.champion_team_id = Some("t2".into());
        assert!(for_event(&cup, false, false, NOW).is_some());
        assert!(for_event(&cup, false, true, NOW).is_none());
    }
}
