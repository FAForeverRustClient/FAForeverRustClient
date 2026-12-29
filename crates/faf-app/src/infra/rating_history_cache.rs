//! Compressed disk cache for per-player, per-board rating history journals.
//!
//! Stored under `responses/leaderboard/` via [`super::response_cache`] so it
//! is zstd-compressed, atomically written, bounded alongside other leaderboard
//! snapshots, and counted and cleared by Settings -> Storage (Public data
//! cache).
//!
//! Only settled points (older than [`SETTLE_HOURS`]) are written to disk so
//! recent games whose rating journal may still settle are always re-read from
//! the API on the next open.

use chrono::{DateTime, Utc};
use faf_domain::state::RatingHistoryPoint;
use serde::{Deserialize, Serialize};

const CACHE_KIND: &str = "leaderboard";
const CACHE_LIMIT: usize = 96;
const SCHEMA: u32 = 1;
const SETTLE_HOURS: i64 = 48;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredRatingHistory {
    schema: u32,
    player_id: i32,
    leaderboard_id: i32,
    points: Vec<RatingHistoryPoint>,
    maximum: Option<RatingHistoryPoint>,
}

fn cache_key(player_id: i32, leaderboard_id: i32) -> String {
    format!("rating-history-v{SCHEMA} {player_id} {leaderboard_id}")
}

fn settled(point: &RatingHistoryPoint, now: DateTime<Utc>) -> bool {
    DateTime::parse_from_rfc3339(&point.timestamp).is_ok_and(|at| {
        now.signed_duration_since(at.with_timezone(&Utc)) >= chrono::Duration::hours(SETTLE_HOURS)
    })
}

fn build_stored(
    player_id: i32,
    leaderboard_id: i32,
    points: &[RatingHistoryPoint],
    maximum: Option<&RatingHistoryPoint>,
    now: DateTime<Utc>,
) -> Option<StoredRatingHistory> {
    let mut kept: Vec<RatingHistoryPoint> = points
        .iter()
        .filter(|point| settled(point, now))
        .cloned()
        .collect();
    if kept.is_empty() {
        return None;
    }
    kept.sort_by(|left, right| left.timestamp.cmp(&right.timestamp));
    Some(StoredRatingHistory {
        schema: SCHEMA,
        player_id,
        leaderboard_id,
        points: kept,
        maximum: maximum.filter(|point| settled(point, now)).cloned(),
    })
}

pub(crate) async fn load(
    api_base: &str,
    player_id: i32,
    leaderboard_id: i32,
) -> Option<(Vec<RatingHistoryPoint>, Option<RatingHistoryPoint>)> {
    let cached = super::response_cache::read::<StoredRatingHistory>(
        CACHE_KIND,
        cache_key(player_id, leaderboard_id),
        api_base,
    )
    .await?;
    let stored = cached.value;
    if stored.schema != SCHEMA
        || stored.player_id != player_id
        || stored.leaderboard_id != leaderboard_id
        || stored.points.is_empty()
    {
        return None;
    }
    Some((stored.points, stored.maximum))
}

pub(crate) fn store(
    api_base: &str,
    player_id: i32,
    leaderboard_id: i32,
    points: &[RatingHistoryPoint],
    maximum: Option<&RatingHistoryPoint>,
    now: DateTime<Utc>,
) {
    let Some(stored) = build_stored(player_id, leaderboard_id, points, maximum, now) else {
        return;
    };
    super::response_cache::write(
        CACHE_KIND,
        cache_key(player_id, leaderboard_id),
        api_base,
        stored,
        CACHE_LIMIT,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(ts: &str, rating: f64) -> RatingHistoryPoint {
        RatingHistoryPoint {
            timestamp: ts.into(),
            rating,
            mean: rating + 300.0,
            deviation: 100.0,
        }
    }

    #[test]
    fn keeps_only_settled_points_sorted_ascending() {
        let now = DateTime::parse_from_rfc3339("2026-10-27T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let points = [
            point("2026-10-26T20:00:00Z", 1550.0),
            point("2026-10-20T10:00:00Z", 1500.0),
            point("2026-10-18T10:00:00Z", 1400.0),
            point("", 1300.0),
        ];
        let peak = point("2026-10-20T10:00:00Z", 1500.0);
        let stored = build_stored(7, 1, &points, Some(&peak), now).expect("settled points kept");
        assert_eq!(
            stored
                .points
                .iter()
                .map(|p| p.timestamp.as_str())
                .collect::<Vec<_>>(),
            ["2026-10-18T10:00:00Z", "2026-10-20T10:00:00Z"]
        );
        assert_eq!(stored.maximum, Some(peak));
        let recent_peak = build_stored(7, 1, &points, Some(&points[0]), now).unwrap();
        assert!(recent_peak.maximum.is_none());
    }

    #[test]
    fn skips_empty_or_unsettled_only_journals() {
        let now = DateTime::parse_from_rfc3339("2026-10-27T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let recent = [point("2026-10-27T10:00:00Z", 1500.0)];
        assert!(build_stored(7, 1, &recent, None, now).is_none());
        assert!(build_stored(7, 1, &[], None, now).is_none());
    }
}
