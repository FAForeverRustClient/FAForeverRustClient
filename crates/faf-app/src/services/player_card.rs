//! Player-card orchestration. The port aggregates profile tabs; history stays lazy and pageable.

use chrono::{DateTime, Utc};
use faf_domain::state::{
    AccountLookup, PlayerCardCommand, PlayerCardEvent, RatingHistoryPage, RatingHistoryPeriod,
    RatingHistoryPoint,
};

/// How many accounts the profile search suggests from the API. Ten was too
/// few for a common start: the player being looked for was routinely the
/// eleventh. The list scrolls, so fifty costs nothing on screen.
const ACCOUNT_LOOKUP_LIMIT: usize = 50;

use crate::runtime::{EventSink, LatestRequest, ServiceCtx};

/// The player card's request generations. Owned by this service.
///
/// Generations cancel stale player-card requests when users rapidly switch
/// players/queues: only the newest answer for each part of the card may land.
#[derive(Default)]
pub struct PlayerCardContext {
    /// The profile itself. Opening another player supersedes it, and closing
    /// the card invalidates it.
    profile_generation: LatestRequest,
    /// The matchmaker profile for the queue on screen.
    matchmaker_generation: LatestRequest,
    /// The per-map statistics.
    map_stats_generation: LatestRequest,
    /// The rating history, which loads page after page. Opening or closing a
    /// profile invalidates it, so pages for the previous player stop landing.
    history_generation: LatestRequest,
}

/// How many of a player's games a profile scans until asked for all of them
/// (#440): ten pages of the API, three round trips at four in flight.
const RECENT_HISTORY_GAMES: usize = 1_000;

pub async fn handle(command: PlayerCardCommand, ctx: &ServiceCtx, out: &EventSink) {
    match command {
        PlayerCardCommand::LookUpAccounts { query } => {
            // No generation guard: the answer names the query it answers, and
            // the search box shows only the one for what is typed now.
            let matches = match ctx
                .ports
                .player_card
                .lookup_accounts(&query, ACCOUNT_LOOKUP_LIMIT)
                .await
            {
                Ok(matches) => matches,
                Err(error) => {
                    tracing::debug!(%error, %query, "account lookup failed");
                    Vec::new()
                }
            };
            out.emit(PlayerCardEvent::AccountsFound {
                lookup: AccountLookup { query, matches },
            });
        }
        PlayerCardCommand::Open { player_id, login } => {
            let generation = ctx.player_card.profile_generation.begin();
            ctx.player_card.history_generation.invalidate();
            out.emit(PlayerCardEvent::Loading {
                login: login.clone(),
            });
            let result = ctx.ports.player_card.load_profile(player_id, &login).await;
            if !ctx.player_card.profile_generation.is_current(generation) {
                return;
            }
            match result {
                Ok(profile) => out.emit(PlayerCardEvent::Loaded {
                    profile: Box::new(profile),
                }),
                Err(reason) => out.emit(PlayerCardEvent::LoadFailed { reason }),
            }
        }
        PlayerCardCommand::Close => {
            ctx.player_card.profile_generation.invalidate();
            ctx.player_card.history_generation.invalidate();
            out.emit(PlayerCardEvent::Closed);
        }
        PlayerCardCommand::LoadHistory { mut query } => {
            let generation = ctx.player_card.history_generation.begin();
            query.page = query.page.max(1);
            query.latest_games = query.latest_games.filter(|count| *count > 0);
            // The newest N games are the first pages, newest first, in pages of
            // the API's own size: a larger page asked for 10,000 rows to keep
            // 100 (#709), and a page the server shortens to 100 would leave the
            // page numbers counting in steps it never takes.
            query.page_size = match query.latest_games {
                Some(_) => 100,
                None => query.page_size.clamp(100, 10_000),
            };

            // If we already hold this player's settled all-time rating journal
            // for this board, fetch only entries since the newest settled point
            // and slice the merged journal for the requested period / count.
            if let Some((cached_points, cached_max)) = ctx
                .ports
                .player_card
                .cached_rating_history(query.player_id, query.leaderboard_id)
                .await
            {
                if !ctx.player_card.history_generation.is_current(generation) {
                    return;
                }
                if let Some(since) = cached_points.last().map(|p| p.timestamp.as_str()) {
                    out.emit(PlayerCardEvent::HistoryLoading {
                        query: query.clone(),
                        append: false,
                    });
                    let delta = ctx
                        .ports
                        .player_card
                        .load_rating_history_since(query.player_id, query.leaderboard_id, since)
                        .await;
                    if !ctx.player_card.history_generation.is_current(generation) {
                        return;
                    }
                    match delta {
                        Ok(fresh) => {
                            // An inclusive refresh often returns only the cached
                            // anchor. Avoid rewriting the entire journal in that case.
                            let unchanged = fresh.is_empty()
                                || (fresh.len() == 1 && fresh.last() == cached_points.last());
                            let cached_len = cached_points.len();
                            let (merged, maximum) =
                                merge_rating_points(cached_points, fresh, cached_max);
                            if !unchanged || merged.len() != cached_len {
                                ctx.ports
                                    .player_card
                                    .store_rating_history(
                                        query.player_id,
                                        query.leaderboard_id,
                                        &merged,
                                        maximum.as_ref(),
                                    )
                                    .await;
                                if !ctx.player_card.history_generation.is_current(generation) {
                                    return;
                                }
                            }
                            let points = slice_rating_points(
                                &merged,
                                query.period,
                                query.latest_games,
                                Utc::now(),
                            );
                            out.emit(PlayerCardEvent::HistoryLoaded {
                                query,
                                page: RatingHistoryPage {
                                    points,
                                    maximum,
                                    page: 1,
                                    total_pages: 1,
                                },
                                append: false,
                            });
                            return;
                        }
                        Err(reason) => {
                            tracing::debug!(%reason, "retrying rating history without the cache")
                        }
                    }
                }
            }

            let mut loaded = 0usize;
            let collect_all = query.page == 1 && query.period == RatingHistoryPeriod::All;
            let mut all_points: Vec<RatingHistoryPoint> = Vec::new();
            let mut maximum: Option<RatingHistoryPoint> = None;
            // Every page of the period, in order, or as many as hold the newest
            // `latest_games`. `append` is the page number rather than a flag
            // from the caller: the first page replaces whatever the last period
            // left behind, and the rest add to it.
            loop {
                if !ctx.player_card.history_generation.is_current(generation) {
                    return;
                }
                let append = query.page > 1;
                out.emit(PlayerCardEvent::HistoryLoading {
                    query: query.clone(),
                    append,
                });
                let result = ctx.ports.player_card.load_rating_history(&query).await;
                if !ctx.player_card.history_generation.is_current(generation) {
                    return;
                }
                match result {
                    Ok(page) => {
                        let last_page = page.total_pages.max(1);
                        loaded += page.points.len();
                        if collect_all {
                            if page.maximum.is_some() {
                                maximum = page.maximum.clone();
                            }
                            all_points.extend(page.points.iter().cloned());
                        }
                        out.emit(PlayerCardEvent::HistoryLoaded {
                            query: query.clone(),
                            page,
                            append,
                        });
                        let reached_end = query.page >= last_page;
                        let enough = query
                            .latest_games
                            .is_some_and(|count| loaded >= count as usize);
                        if reached_end {
                            if collect_all && !all_points.is_empty() {
                                let (merged, peak) =
                                    merge_rating_points(all_points, Vec::new(), maximum);
                                ctx.ports
                                    .player_card
                                    .store_rating_history(
                                        query.player_id,
                                        query.leaderboard_id,
                                        &merged,
                                        peak.as_ref(),
                                    )
                                    .await;
                            }
                            break;
                        }
                        if enough {
                            break;
                        }
                        query.page += 1;
                    }
                    Err(reason) => {
                        out.emit(PlayerCardEvent::HistoryLoadFailed { reason });
                        break;
                    }
                }
            }
        }
        PlayerCardCommand::LoadMatchmakerProfile { player_id, login } => {
            let generation = ctx.player_card.matchmaker_generation.begin();
            out.emit(PlayerCardEvent::MatchmakerProfileLoading { player_id });
            let result = ctx
                .ports
                .player_card
                .load_matchmaker_profile(player_id, &login)
                .await;
            if !ctx.player_card.matchmaker_generation.is_current(generation) {
                return;
            }
            match result {
                Ok(profile) => out.emit(PlayerCardEvent::MatchmakerProfileLoaded {
                    profile: Box::new(profile),
                }),
                Err(reason) => {
                    out.emit(PlayerCardEvent::MatchmakerProfileLoadFailed { player_id, reason })
                }
            }
        }
        PlayerCardCommand::LoadMapStats { player_id, full } => {
            // Guarded by its own generation: opening one profile after another
            // must not let the slower first scan land under the second name.
            let generation = ctx.player_card.map_stats_generation.begin();
            out.emit(PlayerCardEvent::MapStatsLoading { player_id });
            let result = if full {
                ctx.ports.player_card.load_map_stats(player_id).await
            } else {
                ctx.ports
                    .player_card
                    .load_recent_map_stats(player_id, RECENT_HISTORY_GAMES)
                    .await
            };
            if !ctx.player_card.map_stats_generation.is_current(generation) {
                return;
            }
            match result {
                Ok(stats) => out.emit(PlayerCardEvent::MapStatsLoaded {
                    stats: Box::new(stats),
                }),
                Err(reason) => out.emit(PlayerCardEvent::MapStatsLoadFailed { reason }),
            }
        }
        PlayerCardCommand::LoadPartyPlacements { player_ids } => {
            crate::runtime::expect_admitted(crate::runtime::Key::PartyPlacements);
            // Serial in the command policy (`Key::PartyPlacements`), across the
            // read of what is known and the fetch, so a second party change
            // arriving mid-lookup waits and then finds the ids it shares
            // already recorded.
            let mut wanted: Vec<i32> = out.with_state(|state| {
                player_ids
                    .iter()
                    .copied()
                    .filter(|id| !state.player_card.party_placements.contains_key(id))
                    .collect()
            });
            wanted.sort_unstable();
            wanted.dedup();
            if wanted.is_empty() {
                return;
            }
            match ctx.ports.player_card.load_league_placements(&wanted).await {
                Ok(mut placements) => {
                    // Record the unplaced too, or the panel would ask about
                    // them again on the next party change.
                    for id in &wanted {
                        placements.entry(*id).or_default();
                    }
                    out.emit(PlayerCardEvent::PartyPlacementsLoaded { placements });
                }
                // Decorative: a seat without an emblem is Java's fallback as
                // well (`leagueImageView` stays hidden), and the next party
                // change asks again. Not worth a failure state of its own.
                Err(error) => {
                    tracing::warn!(%error, "could not load the party's league placements")
                }
            }
        }
    }
}

fn merge_rating_points(
    mut merged: Vec<RatingHistoryPoint>,
    fresh: Vec<RatingHistoryPoint>,
    existing: Option<RatingHistoryPoint>,
) -> (Vec<RatingHistoryPoint>, Option<RatingHistoryPoint>) {
    merged.extend(fresh);
    merged.sort_by(|left, right| left.timestamp.cmp(&right.timestamp));
    // Keep the peak across all rows, then match the player card reducer's
    // timestamp identity before applying a latest-games limit.
    let maximum = existing
        .iter()
        .chain(&merged)
        .max_by(|left, right| left.rating.total_cmp(&right.rating))
        .cloned();
    merged.dedup_by(|left, right| left.timestamp == right.timestamp);
    (merged, maximum)
}

fn slice_rating_points(
    points: &[RatingHistoryPoint],
    period: RatingHistoryPeriod,
    latest_games: Option<i32>,
    now: DateTime<Utc>,
) -> Vec<RatingHistoryPoint> {
    let cutoff = match period {
        RatingHistoryPeriod::Day => Some(now - chrono::Duration::days(1)),
        RatingHistoryPeriod::Week => Some(now - chrono::Duration::weeks(1)),
        RatingHistoryPeriod::Month => Some(now - chrono::Duration::days(30)),
        RatingHistoryPeriod::Year => Some(now - chrono::Duration::days(365)),
        RatingHistoryPeriod::All => None,
    };
    let keep = latest_games
        .filter(|&n| n > 0)
        .map_or(points.len(), |n| n as usize);
    let Some(cutoff) = cutoff else {
        return points[points.len().saturating_sub(keep)..].to_vec();
    };
    // Work backwards so a small game limit never copies the entire journal.
    let mut filtered: Vec<_> = points
        .iter()
        .rev()
        .filter(|point| {
            DateTime::parse_from_rfc3339(&point.timestamp)
                .is_ok_and(|at| at.with_timezone(&Utc) >= cutoff)
        })
        .take(keep)
        .cloned()
        .collect();
    filtered.reverse();
    filtered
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
    fn merges_deduplicates_and_tracks_peak_across_cached_and_fresh_points() {
        let cached = vec![
            point("2026-09-01T00:00:00Z", 1400.0),
            point("2026-10-20T00:00:00Z", 1600.0),
        ];
        let fresh = vec![
            point("2026-10-20T00:00:00Z", 1600.0),
            point("2026-10-27T10:00:00Z", 1550.0),
        ];
        let (merged, higher) = merge_rating_points(cached, fresh, None);
        assert_eq!(merged.len(), 3);
        assert_eq!(
            merged
                .iter()
                .map(|p| p.timestamp.as_str())
                .collect::<Vec<_>>(),
            [
                "2026-09-01T00:00:00Z",
                "2026-10-20T00:00:00Z",
                "2026-10-27T10:00:00Z",
            ]
        );
        assert_eq!(higher.unwrap().rating, 1600.0);
        let (_, peak) =
            merge_rating_points(merged, vec![], Some(point("2025-01-01T00:00:00Z", 1700.0)));
        assert_eq!(peak.unwrap().rating, 1700.0);
    }

    #[test]
    fn overlapping_rating_timestamps_do_not_grow_the_journal_or_hide_the_peak() {
        let ts = "2026-10-20T00:00:00Z";
        let overlap = vec![point(ts, 1500.0), point(ts, 1600.0)];
        let (merged, peak) = merge_rating_points(overlap.clone(), overlap, None);
        assert_eq!(merged, [point(ts, 1500.0)]);
        assert_eq!(peak, Some(point(ts, 1600.0)));
    }

    #[test]
    fn slices_by_period_and_latest_games() {
        let now = DateTime::parse_from_rfc3339("2026-10-27T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let points = vec![
            point("2025-01-01T00:00:00Z", 1200.0),
            point("2026-10-10T00:00:00Z", 1300.0),
            point("2026-10-25T00:00:00Z", 1400.0),
            point("2026-10-27T10:00:00Z", 1500.0),
        ];
        let month = slice_rating_points(&points, RatingHistoryPeriod::Month, None, now);
        assert_eq!(month.len(), 3);
        let day = slice_rating_points(&points, RatingHistoryPeriod::Day, None, now);
        assert_eq!(day.len(), 1);
        assert_eq!(day[0].rating, 1500.0);
        let latest = slice_rating_points(&points, RatingHistoryPeriod::All, Some(2), now);
        assert_eq!(latest.len(), 2);
        assert_eq!(latest[0].rating, 1400.0);
        assert_eq!(latest[1].rating, 1500.0);
        assert_eq!(
            slice_rating_points(&points, RatingHistoryPeriod::Month, Some(2), now),
            latest
        );
        assert_eq!(
            slice_rating_points(&points, RatingHistoryPeriod::All, Some(100), now),
            points
        );
    }
}
