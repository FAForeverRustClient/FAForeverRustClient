//! Why a game did not count, and so why it has no result to show: a port of
//! `ui/src/features/replays/replayValidity.ts`.
//!
//! `validity` is the server's verdict (`ValidityState`). The set grows on the
//! server, so an unknown value is reported as it came rather than hidden.

use faf_domain::state::replays::{OnlineLookup, ReplayTeam};

use crate::i18n::{t, t_args};

/// The server value that means the game counted.
pub const VALID: &str = "VALID";

/// The label for each reason, mirroring the Java client's `Validity` keys.
fn reason_key(validity: &str) -> Option<&'static str> {
    Some(match validity {
        "TOO_MANY_DESYNCS" => "replays.notRated.desync",
        "WRONG_VICTORY_CONDITION" => "replays.notRated.wrongCondition",
        "NO_FOG_OF_WAR" => "replays.notRated.fogOfWar",
        "CHEATS_ENABLED" => "replays.notRated.cheats",
        "PREBUILT_ENABLED" => "replays.notRated.prebuilt",
        "NORUSH_ENABLED" => "replays.notRated.noRush",
        "BAD_UNIT_RESTRICTIONS" => "replays.notRated.unitRestriction",
        "BAD_MAP" => "replays.notRated.unrankedMap",
        "TOO_SHORT" => "replays.notRated.short",
        "BAD_MOD" => "replays.notRated.unrankedMod",
        "COOP_NOT_RANKED" => "replays.notRated.coop",
        "MUTUAL_DRAW" => "replays.notRated.draw",
        "SINGLE_PLAYER" => "replays.notRated.singlePlayer",
        "FFA_NOT_RANKED" => "replays.notRated.ffa",
        "UNEVEN_TEAMS_NOT_RANKED" => "replays.notRated.unevenTeams",
        "UNKNOWN_RESULT" => "replays.notRated.unknown",
        "TEAMS_UNLOCKED" => "replays.notRated.teamsUnlocked",
        "MULTIPLE_TEAMS" => "replays.notRated.multipleTeams",
        "HAS_AI" => "replays.notRated.ai",
        "CIVILIANS_REVEALED" => "replays.notRated.civiliansRevealed",
        "WRONG_DIFFICULTY" => "replays.notRated.difficulty",
        "EXPANSION_DISABLED" => "replays.notRated.expansion",
        "SPAWN_NOT_FIXED" => "replays.notRated.spawn",
        "OTHER_UNRANK" => "replays.notRated.other",
        "UNRANKED_BY_HOST" => "replays.notRated.unrankedByHost",
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Victory,
    Defeat,
    Draw,
    None,
}

/// `parseOutcome` in `ui/src/shared/gameOutcome.ts`.
fn parse_outcome(outcome: &str) -> Outcome {
    match outcome.to_uppercase().as_str() {
        "VICTORY" => Outcome::Victory,
        "DEFEAT" => Outcome::Defeat,
        "DRAW" | "MUTUAL_DRAW" => Outcome::Draw,
        _ => Outcome::None,
    }
}

/// Whether there is a result to put on screen. A valid game has one once the
/// server recorded outcomes; an unrated game only when that result is
/// decisive, a victory on one side and a defeat on another.
pub fn has_game_result(validity: &str, teams: &[ReplayTeam]) -> bool {
    if validity == VALID {
        return teams
            .iter()
            .any(|team| team.players.iter().any(|p| !p.outcome.trim().is_empty()));
    }
    if validity.is_empty() {
        return false;
    }
    // Observers (negative teams) say nothing about the game.
    let outcomes: Vec<Outcome> = teams
        .iter()
        .filter(|team| team.team >= 0)
        .flat_map(|team| team.players.iter().map(|p| parse_outcome(&p.outcome)))
        .collect();
    outcomes.contains(&Outcome::Victory) && outcomes.contains(&Outcome::Defeat)
}

/// The note beside the result, or `None` for a valid game whose result is in.
/// An unrated game keeps its reason even when its result can be shown.
pub fn result_note(validity: &str, teams: &[ReplayTeam]) -> Option<String> {
    if validity == VALID && has_game_result(validity, teams) {
        None
    } else {
        Some(not_rated_reason(validity))
    }
}

/// The line that replaces the result for an unrated game. An empty validity,
/// or `VALID` without outcomes yet, is a game still waiting to be rated.
pub fn not_rated_reason(validity: &str) -> String {
    if validity.is_empty() || validity == VALID {
        return t("replays.notRated.pending");
    }
    let reason = reason_key(validity).map_or_else(|| validity.to_string(), t);
    t_args("replays.notRated.reason", &[("reason", &reason)])
}

/// The same line for a replay file on disk, which records no rating change:
/// what the vault says about its game id, or why there is nothing to say.
pub fn local_rating_note(uid: i32, lookup: Option<&OnlineLookup>) -> Option<String> {
    if uid <= 0 {
        return Some(t("replays.notRated.localNoGameId"));
    }
    match lookup {
        None | Some(OnlineLookup::Loading) => Some(t("replays.notRated.localPending")),
        // Judged exactly as the Online tab judges it.
        Some(OnlineLookup::Found(replay)) => result_note(&replay.validity, &replay.teams),
        Some(OnlineLookup::Missing) => Some(t("replays.notRated.localUnknownGame")),
        Some(OnlineLookup::Failed { .. }) => Some(t("replays.notRated.localLookupFailed")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::state::replays::{ReplayPlayer, VaultReplay};

    fn team(team: i32, players: &[(&str, &str)]) -> ReplayTeam {
        ReplayTeam {
            team,
            players: players
                .iter()
                .map(|(name, outcome)| ReplayPlayer {
                    name: (*name).into(),
                    avatar_url: None,
                    avatar_tooltip: None,
                    faction: Some(1),
                    rating: Some(1500),
                    rating_change: None,
                    outcome: (*outcome).into(),
                    score: None,
                    country: None,
                    start_spot: None,
                })
                .collect(),
        }
    }

    fn found(validity: &str, teams: Vec<ReplayTeam>) -> OnlineLookup {
        OnlineLookup::Found(Box::new(VaultReplay {
            uid: 51,
            title: String::new(),
            map: String::new(),
            map_thumbnail_url: String::new(),
            mod_name: "faf".into(),
            start_time: String::new(),
            end_time: String::new(),
            replay_available: true,
            duration_seconds: None,
            game_duration_seconds: None,
            teams,
            average_rating: None,
            quality: None,
            reviews_average: None,
            reviews_count: None,
            game_version: None,
            validity: validity.into(),
            victory_condition: String::new(),
            leaderboard: String::new(),
        }))
    }

    #[test]
    fn local_note_explains_a_file_rather_than_waiting_for_the_server() {
        let pending = not_rated_reason("");
        let no_id = local_rating_note(0, None).unwrap();
        assert_ne!(no_id, pending);
        assert_ne!(local_rating_note(51, None).unwrap(), pending);
        assert_ne!(
            local_rating_note(51, Some(&OnlineLookup::Loading)).unwrap(),
            pending
        );
        let rated = found("VALID", vec![team(1, &[("Nuggets", "VICTORY")])]);
        assert_eq!(local_rating_note(51, Some(&rated)), None);
        let refused = found("HAS_AI", vec![team(1, &[("Nuggets", "")])]);
        assert_eq!(
            local_rating_note(51, Some(&refused)),
            Some(not_rated_reason("HAS_AI"))
        );
        let missing = local_rating_note(51, Some(&OnlineLookup::Missing)).unwrap();
        let failed = local_rating_note(
            51,
            Some(&OnlineLookup::Failed {
                reason: "offline".into(),
            }),
        )
        .unwrap();
        assert_ne!(missing, failed);
        assert_ne!(missing, pending);
        assert_ne!(failed, pending);
    }

    #[test]
    fn game_result_needs_outcomes_or_a_decisive_unrated_game() {
        let outcomes = vec![team(1, &[("Nuggets", "VICTORY")])];
        let nothing = vec![team(1, &[("Nuggets", "")])];
        assert!(has_game_result("VALID", &outcomes));
        assert!(!has_game_result("VALID", &nothing));
        assert!(!has_game_result("HAS_AI", &outcomes));

        let decided = vec![
            team(1, &[("Taxaa", "VICTORY")]),
            team(2, &[("callasoiled", "DEFEAT")]),
        ];
        assert!(has_game_result("CHEATS_ENABLED", &decided));
        assert_eq!(
            result_note("CHEATS_ENABLED", &decided),
            Some(not_rated_reason("CHEATS_ENABLED"))
        );

        let nobody_won = vec![team(1, &[("A", "DEFEAT")]), team(2, &[("B", "DEFEAT")])];
        assert!(!has_game_result("OTHER_UNRANK", &nobody_won));
    }

    #[test]
    fn valid_is_never_given_as_the_reason() {
        assert_eq!(not_rated_reason("VALID"), not_rated_reason(""));
        assert!(!not_rated_reason("VALID").contains("VALID"));
        assert!(not_rated_reason("SOME_NEW_STATE").contains("SOME_NEW_STATE"));
    }
}
