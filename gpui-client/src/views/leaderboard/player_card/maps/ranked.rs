//! The header figures of the map record as faftracker.xyz computes them, a
//! port of `ui/src/features/player-card/rankedRecord.ts`.
//!
//! The record itself is the backend's (`aggregate_map_stats`). What is left
//! is the last step of the tracker's overview, which needs the player's
//! leaderboard entries from the profile: the tracker prints the ranked games
//! the leaderboards report, not the ones its scan read, and books the
//! difference as draws so the three columns add up to FAF's own total.

use faf_domain::state::{PlayerMapStats, PlayerRatingSummary};

/// The five leaderboards the tracker counts as ranked. A retired queue is not
/// among them, so its games are not in the total either.
const RANKED_LEADERBOARDS: [&str; 5] = [
    "global",
    "ladder_1v1",
    "tmm_2v2",
    "tmm_3v3",
    "tmm_4v4_full_share",
];

/// Spellings the API has used for the same leaderboard.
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

/// How many ranked games FAF's own leaderboards say this player has.
pub fn leaderboard_total_games(ratings: &[PlayerRatingSummary]) -> i32 {
    ratings
        .iter()
        .filter(|rating| {
            RANKED_LEADERBOARDS.contains(&leaderboard_key(&rating.technical_name).as_str())
        })
        .map(|rating| rating.games_played)
        .sum()
}

/// Win rate in percent over the decided games, draws left out; `None` when
/// nothing has been decided. Unrounded, as the tracker's figure is.
pub fn win_rate(wins: i32, losses: i32) -> Option<f64> {
    let decided = wins + losses;
    (decided > 0).then(|| f64::from(wins) / f64::from(decided) * 100.0)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RankedRecord {
    /// What the leaderboards say, falling back to what the scan read.
    pub ranked_games: i32,
    pub unranked_games: i32,
    pub wins: i32,
    pub losses: i32,
    /// The scan's draws plus every ranked game the leaderboards count and the
    /// history endpoint did not return.
    pub draws: i32,
    pub win_rate: Option<f64>,
}

/// The header figures, from the scan and the leaderboards together.
/// `leaderboard_total` is `None` when there is no profile to ask.
pub fn ranked_record(stats: &PlayerMapStats, leaderboard_total: Option<i32>) -> RankedRecord {
    // Never negative: a scan that read more ranked games than the
    // leaderboards count is not a shortfall.
    let missing = leaderboard_total.map_or(0, |total| (total - stats.ranked_games).max(0));
    RankedRecord {
        ranked_games: leaderboard_total.unwrap_or(stats.ranked_games),
        unranked_games: stats.unranked,
        wins: stats.wins,
        losses: stats.losses,
        draws: stats.undecided + missing,
        win_rate: win_rate(stats.wins, stats.losses),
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
            rating: 1500,
            mean: 1500.0,
            deviation: 100.0,
            games_played,
            won_games: 0,
            update_time: String::new(),
        }
    }

    fn stats() -> PlayerMapStats {
        PlayerMapStats {
            total_games: 7432,
            ranked_games: 5189,
            wins: 2708,
            losses: 2453,
            undecided: 28,
            unranked: 2243,
            ..Default::default()
        }
    }

    #[test]
    fn ranked_record_counts_the_five_ranked_leaderboards_and_their_spellings() {
        let ratings = [
            rating("global", 4000),
            rating("ladder_1v1", 1000),
            rating("tmm_2v2", 200),
            rating("tmm_3v3", 50),
            rating("tmm_4v4_full_share", 8),
            rating("tmm_4v4_share_until_death", 999),
        ];
        assert_eq!(leaderboard_total_games(&ratings), 5258);
        assert_eq!(
            leaderboard_total_games(&[rating("ladder1v1", 7), rating("tmm4v4", 3)]),
            10
        );
    }

    #[test]
    fn ranked_record_books_missing_ranked_games_as_draws() {
        let record = ranked_record(&stats(), Some(5258));
        assert_eq!(record.ranked_games, 5258);
        assert_eq!(record.draws, 97);
        assert_eq!(record.wins + record.losses + record.draws, 5258);
        assert!((record.win_rate.unwrap() - 52.47).abs() < 0.01);

        let over = ranked_record(&stats(), Some(5000));
        assert_eq!((over.draws, over.ranked_games), (28, 5000));

        let without_profile = ranked_record(&stats(), None);
        assert_eq!(
            (without_profile.ranked_games, without_profile.draws),
            (5189, 28)
        );

        let undecided = PlayerMapStats {
            wins: 0,
            losses: 0,
            ..stats()
        };
        assert_eq!(ranked_record(&undecided, None).win_rate, None);
    }
}
