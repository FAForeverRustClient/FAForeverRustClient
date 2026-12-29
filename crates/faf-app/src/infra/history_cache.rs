//! A player's scanned game history, kept between runs (issue 606).
//!
//! The full scan behind the profile's Maps, Results, Performance, and Activity
//! tabs walks a player's whole history, seventy-odd pages of the API for a
//! long one. Keeping the settled games on disk lets subsequent opens (both
//! full scans and default recent scans once a player's full history has been
//! loaded) fetch only the pages newer than what is already known and stop at
//! the first cached game id: `faftracker`'s `player-cache.js` uses the same
//! incremental strategy.
//!
//! Only settled games are kept. A game that ended in the last two days may
//! still change under the API: its rating journal is written after the game,
//! and validity can be corrected. Those are read again on every scan, which
//! costs one page and keeps the record from freezing a game in a state it was
//! about to leave. Rows are stored after the outcome rules have run, so a
//! change to those rules bumps [`SCHEMA`] and every cache starts over.
//!
//! Stored compressed under `responses/player-history/` via [`super::response_cache`],
//! with an LRU cap of [`MAX_CACHED_PLAYERS`] players so disk use stays bounded
//! and Settings -> Storage counts and clears it alongside other cached data.

use std::collections::HashSet;
#[cfg(test)]
use std::path::Path;

use chrono::{DateTime, Utc};
use faf_domain::protocol::game_outcome::Outcome;
use faf_domain::state::PlayedGame;
use serde::{Deserialize, Serialize};

/// Response-cache kind directory under `responses/`.
const CACHE_KIND: &str = "player-history";

/// Keep the most recently scanned players on disk; oldest go first.
const MAX_CACHED_PLAYERS: usize = 24;

/// Bumped whenever what a stored row means changes: the outcome rules in
/// `game_outcome`, how `parse_history_games` folds a game, or the stored shape.
const SCHEMA: u32 = 4;

/// How long after it was played a game is taken as settled.
const SETTLE_HOURS: i64 = 48;

/// A player's previously scanned full history read back from disk.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CachedHistory {
    pub games: Vec<PlayedGame>,
    /// Whether the stored scan itself hit the safety cap (`MAX_HISTORY_GAMES`
    /// or `MAX_HISTORY_PAGES`) and therefore remained truncated.
    pub truncated: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    schema: u32,
    player_id: i32,
    truncated: bool,
    games: Vec<StoredGame>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredGame {
    id: i32,
    map: String,
    folder: String,
    outcome: Outcome,
    rating_moved: bool,
    ladder: bool,
    played_at: String,
    queue: String,
    rating_delta: Option<f64>,
    started_at: String,
    minutes: i32,
    faction: Option<i32>,
    teammates: Vec<String>,
    opponents: Vec<String>,
}

impl From<&PlayedGame> for StoredGame {
    fn from(game: &PlayedGame) -> Self {
        Self {
            id: game.game_id,
            map: game.map.clone(),
            folder: game.map_folder.clone(),
            outcome: game.outcome,
            rating_moved: game.rating_moved,
            ladder: game.ladder,
            played_at: game.played_at.clone(),
            queue: game.queue.clone(),
            rating_delta: game.rating_delta,
            started_at: game.started_at.clone(),
            minutes: game.duration_minutes,
            faction: game.faction,
            teammates: game.teammates.clone(),
            opponents: game.opponents.clone(),
        }
    }
}

impl From<StoredGame> for PlayedGame {
    fn from(game: StoredGame) -> Self {
        Self {
            game_id: game.id,
            map: game.map,
            map_folder: game.folder,
            outcome: game.outcome,
            rating_moved: game.rating_moved,
            ladder: game.ladder,
            played_at: game.played_at,
            queue: game.queue,
            rating_delta: game.rating_delta,
            started_at: game.started_at,
            duration_minutes: game.minutes,
            faction: game.faction,
            teammates: game.teammates,
            opponents: game.opponents,
        }
    }
}

fn cache_key(player_id: i32) -> String {
    format!("player-{player_id}")
}

fn decode_stored(stored: Stored, player_id: i32) -> Option<CachedHistory> {
    if stored.schema != SCHEMA || stored.player_id != player_id || stored.games.is_empty() {
        return None;
    }
    Some(CachedHistory {
        games: stored.games.into_iter().map(PlayedGame::from).collect(),
        truncated: stored.truncated,
    })
}

fn build_stored(
    player_id: i32,
    games: &[PlayedGame],
    truncated: bool,
    now: DateTime<Utc>,
) -> Option<Stored> {
    // Pages are sorted by start time, but settlement uses score time. Stop
    // only at an unbroken suffix, or the next scan can skip a late score.
    let start = games
        .iter()
        .rposition(|game| !settled(game, now))
        .map_or(0, |i| i + 1);
    let settled_games: Vec<StoredGame> = games[start..].iter().map(StoredGame::from).collect();
    if settled_games.is_empty() {
        return None;
    }
    Some(Stored {
        schema: SCHEMA,
        player_id,
        truncated,
        games: settled_games,
    })
}

/// The settled games known for `player_id`, newest first; `None` when there is
/// no usable cached full history.
pub(crate) fn load(api_base: &str, player_id: i32) -> Option<CachedHistory> {
    let cached = super::response_cache::read_blocking::<Stored>(
        CACHE_KIND,
        &cache_key(player_id),
        api_base,
    )?;
    decode_stored(cached.value, player_id)
}

#[cfg(test)]
pub(crate) fn load_at(dir: &Path, api_base: &str, player_id: i32) -> Option<CachedHistory> {
    let cached = super::response_cache::read_at::<Stored>(dir, &cache_key(player_id), api_base)?;
    decode_stored(cached.value, player_id)
}

/// Keep the settled games of a finished full scan for subsequent opens. Runs
/// asynchronously on the ordered `response_cache` worker so the profile never
/// blocks on compression or disk I/O.
pub(crate) fn store(
    api_base: &str,
    player_id: i32,
    games: &[PlayedGame],
    truncated: bool,
    now: DateTime<Utc>,
) {
    let Some(stored) = build_stored(player_id, games, truncated, now) else {
        return;
    };
    super::response_cache::write(
        CACHE_KIND,
        cache_key(player_id),
        api_base,
        stored,
        MAX_CACHED_PLAYERS,
    );
}

#[cfg(test)]
pub(crate) fn store_at(
    dir: &Path,
    api_base: &str,
    player_id: i32,
    games: &[PlayedGame],
    truncated: bool,
    now: DateTime<Utc>,
    limit: usize,
) -> Result<(), String> {
    let Some(stored) = build_stored(player_id, games, truncated, now) else {
        return Ok(());
    };
    super::response_cache::write_at(
        dir,
        &cache_key(player_id),
        api_base,
        &stored,
        now.timestamp(),
        limit,
    )
}

/// Whether a game is old enough that the API will not change it any more. A
/// game with no readable date is never settled, so it is always read again.
fn settled(game: &PlayedGame, now: DateTime<Utc>) -> bool {
    DateTime::parse_from_rfc3339(&game.played_at).is_ok_and(|played| {
        now.signed_duration_since(played.with_timezone(&Utc))
            >= chrono::Duration::hours(SETTLE_HOURS)
    })
}

/// The ids of the cached games, for the scan to stop at.
pub(crate) fn ids(games: &[PlayedGame]) -> HashSet<i32> {
    games.iter().map(|game| game.game_id).collect()
}

/// The pages just read, newest first, then every cached game they did not
/// read again. A game in both is the fresh read's.
pub(crate) fn merge(fresh: Vec<PlayedGame>, cached: Vec<PlayedGame>) -> Vec<PlayedGame> {
    let seen = ids(&fresh);
    let mut games = fresh;
    games.extend(
        cached
            .into_iter()
            .filter(|game| !seen.contains(&game.game_id)),
    );
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(id: i32, played_at: &str) -> PlayedGame {
        PlayedGame {
            game_id: id,
            map: "Seton's Clutch".into(),
            map_folder: "scmp_009.v0003".into(),
            outcome: Outcome::Win,
            rating_moved: true,
            ladder: false,
            played_at: played_at.into(),
            queue: "global".into(),
            rating_delta: Some(12.5),
            started_at: played_at.into(),
            duration_minutes: 21,
            faction: Some(3),
            teammates: vec!["Ally".into()],
            opponents: vec!["Foe".into()],
        }
    }

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-10-27T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn keeps_only_the_settled_games_and_reads_them_back() {
        let dir = tempfile::tempdir().unwrap();
        let games = [
            // Yesterday: its rating journal may still be on its way.
            game(5, "2026-10-26T20:00:00Z"),
            game(4, "2026-10-24T20:00:00Z"),
            // An earlier game finished later, so game 4 cannot stop a scan.
            game(3, "2026-10-26T19:00:00Z"),
            game(2, "2026-10-20T20:00:00Z"),
            // No date at all: never taken as settled.
            game(1, ""),
        ];
        assert!(build_stored(7, &games, false, now()).is_none());
        store_at(dir.path(), "https://api", 7, &games[..4], false, now(), 8).unwrap();
        let cached = load_at(dir.path(), "https://api", 7).expect("settled game cached");
        assert!(!cached.truncated);
        let read: Vec<i32> = cached.games.iter().map(|game| game.game_id).collect();
        assert_eq!(read, [2]);
        assert_eq!(cached.games[0], games[3]);
    }

    #[test]
    fn preserves_the_truncated_flag_and_skips_empty_unsettled_writes() {
        let dir = tempfile::tempdir().unwrap();
        // Only unsettled games: nothing written.
        store_at(
            dir.path(),
            "https://api",
            7,
            &[game(3, "2026-10-26T20:00:00Z")],
            false,
            now(),
            8,
        )
        .unwrap();
        assert!(load_at(dir.path(), "https://api", 7).is_none());

        store_at(
            dir.path(),
            "https://api",
            7,
            &[game(2, "2026-10-20T20:00:00Z")],
            true,
            now(),
            8,
        )
        .unwrap();
        let cached = load_at(dir.path(), "https://api", 7).expect("truncated scan cached");
        assert!(cached.truncated);
    }

    #[test]
    fn a_cache_for_another_api_or_player_is_not_used() {
        let dir = tempfile::tempdir().unwrap();
        store_at(
            dir.path(),
            "https://api",
            7,
            &[game(2, "2026-10-01T00:00:00Z")],
            false,
            now(),
            8,
        )
        .unwrap();
        assert!(load_at(dir.path(), "https://test-api", 7).is_none());
        assert!(load_at(dir.path(), "https://api", 8).is_none());
    }

    #[test]
    fn prunes_oldest_players_past_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        for id in 1..=4 {
            store_at(
                dir.path(),
                "https://api",
                id,
                &[game(id * 10, "2026-10-01T00:00:00Z")],
                false,
                now(),
                2,
            )
            .unwrap();
            // Ensure distinct filesystem modification timestamps when pruning.
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        let present: Vec<i32> = (1..=4)
            .filter(|&id| load_at(dir.path(), "https://api", id).is_some())
            .collect();
        assert_eq!(present.len(), 2);
        assert!(present.contains(&4));
    }

    #[test]
    fn a_fresh_read_wins_over_the_cached_copy() {
        let fresh = vec![
            game(5, "2026-10-27T10:00:00Z"),
            game(4, "2026-10-26T10:00:00Z"),
        ];
        let mut stale = game(4, "2026-10-26T10:00:00Z");
        stale.outcome = Outcome::Unknown;
        let cached = vec![stale, game(3, "2026-10-20T10:00:00Z")];
        let merged = merge(fresh, cached);
        let ids: Vec<i32> = merged.iter().map(|game| game.game_id).collect();
        assert_eq!(ids, [5, 4, 3]);
        assert_eq!(merged[1].outcome, Outcome::Win);
    }
}
