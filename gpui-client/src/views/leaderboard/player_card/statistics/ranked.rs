//! The header figures of the Performance tab, as faftracker.xyz computes them:
//! a port of `ui/src/features/player-card/rankedRecord.ts`.
//!
//! The record itself is the backend's (`aggregate_map_stats`). What is left
//! here is the last step of the tracker's `overview`, which needs something
//! the scan does not have: the player's leaderboard entries, which live on the
//! profile. The tracker prints the ranked games the leaderboards report and
//! books the difference to what its scan read as draws, so the three columns
//! add up to FAF's own total. That approximation is what players compare this
//! client against for a complete history. A partial scan has its own scope.

use faf_domain::state::{PlayerMapStats, PlayerRatingSummary};

/// The five leaderboards the tracker counts as ranked. A retired queue is not
/// in the list, so its games are not in the total either.
const RANKED_LEADERBOARDS: [&str; 5] = [
    "global",
    "ladder_1v1",
    "tmm_2v2",
    "tmm_3v3",
    "tmm_4v4_full_share",
];

/// Spellings the API has used for the same leaderboard, folded together.
fn leaderboard_key(technical_name: &str) -> String {
    let raw = technical_name.trim().to_lowercase();
    match raw.as_str() {
        "ladder1v1" => "ladder_1v1".into(),
        "tmm2v2" => "tmm_2v2".into(),
        "tmm3v3" => "tmm_3v3".into(),
        "tmm4v4" | "tmm_4v4" => "tmm_4v4_full_share".into(),
        _ => raw,
    }
}

/// How many ranked games FAF's own leaderboards say this player has. `None`
/// without a profile, which is not zero: it is "ask the scan instead".
pub(super) fn leaderboard_total_games(ratings: Option<&[PlayerRatingSummary]>) -> Option<i32> {
    ratings.map(|ratings| {
        ratings
            .iter()
            .filter(|rating| {
                RANKED_LEADERBOARDS.contains(&leaderboard_key(&rating.technical_name).as_str())
            })
            .map(|rating| rating.games_played)
            .sum()
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct RankedRecord {
    /// What the leaderboards say, falling back to what the scan read.
    pub ranked_games: i32,
    pub unranked_games: i32,
    pub wins: i32,
    pub losses: i32,
    /// The scan's draws plus every ranked game the leaderboards count and the
    /// history did not return.
    pub draws: i32,
    /// Percent, draws left out. `None` when nothing has been decided.
    pub win_rate: Option<f64>,
}

/// The header figures, from the scan and the leaderboards together.
pub(super) fn ranked_record(
    stats: &PlayerMapStats,
    leaderboard_total: Option<i32>,
) -> RankedRecord {
    // Games outside the selected history window are not draws.
    let leaderboard_total = leaderboard_total.filter(|_| !stats.truncated);
    // Never negative: a scan that read more ranked games than the
    // leaderboards count is not a shortfall.
    let missing = leaderboard_total.map_or(0, |total| (total - stats.ranked_games).max(0));
    let decided = stats.wins + stats.losses;
    RankedRecord {
        ranked_games: leaderboard_total.unwrap_or(stats.ranked_games),
        unranked_games: stats.unranked,
        wins: stats.wins,
        losses: stats.losses,
        draws: stats.undecided + missing,
        win_rate: (decided > 0).then(|| f64::from(stats.wins) / f64::from(decided) * 100.),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    fn rating(technical_name: &str, games_played: i32) -> PlayerRatingSummary {
        PlayerRatingSummary {
            leaderboard_id: 1,
            technical_name: technical_name.into(),
            rating: 1_500,
            mean: 1_500.,
            deviation: 100.,
            games_played,
            won_games: 0,
            update_time: String::new(),
        }
    }

    fn stats() -> PlayerMapStats {
        PlayerMapStats {
            total_games: 7_432,
            ranked_games: 5_189,
            wins: 2_708,
            losses: 2_453,
            undecided: 28,
            unranked: 2_243,
            ..Default::default()
        }
    }

    #[test]
    fn adds_up_the_five_ranked_leaderboards_and_their_spellings() {
        let ratings = [
            rating("global", 4_000),
            rating("ladder_1v1", 1_000),
            rating("tmm_2v2", 200),
            rating("tmm_3v3", 50),
            rating("tmm_4v4_full_share", 8),
            rating("tmm_4v4_share_until_death", 999),
        ];
        assert_eq!(leaderboard_total_games(Some(&ratings)), Some(5_258));
        let spelt = [rating("ladder1v1", 7), rating("tmm4v4", 3)];
        assert_eq!(leaderboard_total_games(Some(&spelt)), Some(10));
        assert_eq!(leaderboard_total_games(None), None);
    }

    #[test]
    fn partial_history_excludes_games_outside_the_scan() {
        let partial = PlayerMapStats {
            truncated: true,
            total_games: 1_000,
            unranked: 274,
            ranked_games: 726,
            wins: 388,
            losses: 317,
            undecided: 21,
            ..Default::default()
        };
        let record = ranked_record(&partial, Some(3_045));
        assert_eq!(
            record.ranked_games + record.unranked_games,
            partial.total_games
        );
        assert_eq!(record.draws, partial.undecided);
        assert_eq!(record, ranked_record(&partial, None));
    }

    #[test]
    fn books_the_unseen_ranked_games_as_draws() {
        let record = ranked_record(&stats(), Some(5_258));
        assert_eq!(record.ranked_games, 5_258);
        assert_eq!(record.draws, 97);
        assert_eq!(record.wins + record.losses + record.draws, 5_258);
        assert_eq!(ranked_record(&stats(), Some(5_000)).draws, 28);
        let scan_only = ranked_record(&stats(), None);
        assert_eq!(scan_only.ranked_games, 5_189);
        assert!((record.win_rate.unwrap() - 52.47).abs() < 0.01);
        let undecided = PlayerMapStats {
            wins: 0,
            losses: 0,
            ..stats()
        };
        assert_eq!(ranked_record(&undecided, None).win_rate, None);
    }
}
