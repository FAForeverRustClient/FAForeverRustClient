//! Leaderboard orchestration.

use chrono::{DateTime, Utc};
use faf_domain::state::{LeaderboardCommand, LeaderboardEvent, LeaderboardStatus, LeagueSeason};

use crate::runtime::{EventSink, LatestRequest, ServiceCtx};

/// Hours after a season's end date before its final standings are treated as
/// immutable and served directly from cache without re-fetching.
const SEASON_SETTLE_HOURS: i64 = 48;

fn is_settled_season(season: &LeagueSeason, saved_at: DateTime<Utc>) -> bool {
    !season.active
        && DateTime::parse_from_rfc3339(&season.end_date).is_ok_and(|ended| {
            saved_at.signed_duration_since(ended.with_timezone(&Utc))
                >= chrono::Duration::hours(SEASON_SETTLE_HOURS)
        })
}

/// The leaderboard's request generations. Owned by this service.
///
/// Generations discard replies from superseded leaderboard requests. The
/// runtime intentionally executes commands concurrently, so request order is
/// not response order.
#[derive(Default)]
pub struct LeaderboardContext {
    /// The catalogue of rating leaderboards and leagues.
    catalog: tokio::sync::Mutex<()>,
    /// One page of a rating leaderboard, and the other boards' ratings loaded
    /// after it.
    ratings_generation: LatestRequest,
    /// Rating distribution histogram for one rating board.
    distribution_generation: LatestRequest,
    /// A league's seasons. Selecting another league also invalidates the
    /// season board, which belongs to the league left behind.
    seasons_generation: LatestRequest,
    /// One season's board.
    season_generation: LatestRequest,
}

enum BoardPreview {
    Unread,
    Missing,
    Shown(u32),
}

async fn preview_board(
    season_id: i32,
    generation: u64,
    ctx: &ServiceCtx,
    out: &EventSink,
) -> BoardPreview {
    if let Some((timestamp, leaderboard)) = ctx
        .ports
        .leaderboard
        .cached_season_leaderboard(season_id)
        .await
    {
        if ctx.leaderboard.season_generation.is_current(generation) {
            out.emit(LeaderboardEvent::SeasonLoaded {
                season_id,
                leaderboard,
            });
            return BoardPreview::Shown(timestamp);
        }
    }
    BoardPreview::Missing
}

async fn load_season(
    season_id: i32,
    generation: u64,
    preview: BoardPreview,
    ctx: &ServiceCtx,
    out: &EventSink,
) {
    let preview = match preview {
        BoardPreview::Unread => preview_board(season_id, generation, ctx, out).await,
        other => other,
    };
    if !ctx.leaderboard.season_generation.is_current(generation) {
        return;
    }
    let shown = if let BoardPreview::Shown(timestamp) = preview {
        // A snapshot taken during the season never becomes final just by aging.
        let settled = DateTime::from_timestamp(i64::from(timestamp), 0).is_some_and(|saved_at| {
            saved_at <= Utc::now()
                && out.with_state(|state| {
                    state
                        .leaderboard
                        .seasons
                        .iter()
                        .find(|season| season.id == season_id)
                        .is_some_and(|season| is_settled_season(season, saved_at))
                })
        });
        if settled {
            return;
        }
        true
    } else {
        out.emit(LeaderboardEvent::SeasonLoading { season_id });
        false
    };
    let result = ctx
        .ports
        .leaderboard
        .list_season_leaderboard(season_id)
        .await;
    if !ctx.leaderboard.season_generation.is_current(generation) {
        return;
    }
    match result {
        Ok(leaderboard) => {
            ctx.ports
                .leaderboard
                .store_season_leaderboard(season_id, &leaderboard)
                .await;
            if !ctx.leaderboard.season_generation.is_current(generation) {
                return;
            }
            out.emit(LeaderboardEvent::SeasonLoaded {
                season_id,
                leaderboard,
            });
        }
        Err(reason) if shown => {
            tracing::debug!(
                %reason,
                season_id,
                "season leaderboard refresh failed; the stored board stays"
            );
        }
        Err(reason) => out.emit(LeaderboardEvent::SeasonLoadFailed { reason }),
    }
}

pub async fn handle(cmd: LeaderboardCommand, ctx: &ServiceCtx, out: &EventSink) {
    match cmd {
        LeaderboardCommand::SetMode { mode } => {
            out.emit(LeaderboardEvent::ModeChanged { mode });
        }
        LeaderboardCommand::LoadCatalog => {
            // Both the replay vault and leaderboard request this. Claim the
            // whole operation before the first await, including the disk read.
            let Ok(_flight) = ctx.leaderboard.catalog.try_lock() else {
                return;
            };
            let (shown, stored) = out.with_state(|state| {
                (
                    matches!(state.leaderboard.catalog_status, LeaderboardStatus::Ready),
                    state.leaderboard.catalog_cached_at.is_some(),
                )
            });
            if shown && !stored {
                return;
            }
            // The copy from an earlier run first, so the board list is there
            // at once; the network answer replaces it below.
            let shown = shown
                || match ctx.ports.leaderboard.cached_catalog().await {
                    Some((at, (rating_leaderboards, leagues))) => {
                        out.emit(LeaderboardEvent::CatalogLoaded {
                            cached_at: Some(at),
                            rating_leaderboards,
                            leagues,
                        });
                        true
                    }
                    _ => false,
                };
            if !shown {
                out.emit(LeaderboardEvent::CatalogLoading);
            }
            let (rating_leaderboards, leagues) = tokio::join!(
                ctx.ports.leaderboard.list_rating_leaderboards(),
                ctx.ports.leaderboard.list_leagues(),
            );
            match (rating_leaderboards, leagues) {
                (Ok(rating_leaderboards), Ok(leagues)) => {
                    ctx.ports
                        .leaderboard
                        .store_catalog(&rating_leaderboards, &leagues)
                        .await;
                    out.emit(LeaderboardEvent::CatalogLoaded {
                        cached_at: None,
                        rating_leaderboards,
                        leagues,
                    });
                }
                // The stored list stays on screen; an error banner over a
                // working list would cost more than it tells.
                (Err(reason), _) | (_, Err(reason)) if shown => {
                    tracing::debug!(%reason, "leaderboard list refresh failed; the stored list stays");
                }
                (Err(reason), _) | (_, Err(reason)) => {
                    out.emit(LeaderboardEvent::CatalogLoadFailed { reason });
                }
            }
        }
        LeaderboardCommand::LoadRatings { mut query } => {
            let generation = ctx.leaderboard.ratings_generation.begin();
            query.page = query.page.max(1);
            query.page_size = query.page_size.clamp(25, 1_000);
            // A retry can reuse the visible copy, even if Settings has since
            // cleared its disk file. A different query must never inherit it.
            let mut shown = out.with_state(|state| {
                state.leaderboard.ratings_cached_at.is_some()
                    && state.leaderboard.rating_query == query
            });
            if !shown {
                out.emit(LeaderboardEvent::RatingsLoading {
                    query: query.clone(),
                });
                let cached = ctx.ports.leaderboard.cached_ratings(&query).await;
                if !ctx.leaderboard.ratings_generation.is_current(generation) {
                    return;
                }
                if let Some((at, page)) = cached {
                    out.emit(LeaderboardEvent::RatingsLoaded {
                        cached_at: Some(at),
                        query: query.clone(),
                        page,
                    });
                    shown = true;
                }
            }
            let result = ctx.ports.leaderboard.list_ratings(&query).await;
            if !ctx.leaderboard.ratings_generation.is_current(generation) {
                return;
            }
            let page = match result {
                Ok(page) => page,
                Err(reason) if shown => {
                    tracing::debug!(%reason, "rating page refresh failed; the stored page stays");
                    return;
                }
                Err(reason) => {
                    out.emit(LeaderboardEvent::RatingsLoadFailed { reason });
                    return;
                }
            };
            ctx.ports.leaderboard.store_ratings(&query, &page).await;
            if !ctx.leaderboard.ratings_generation.is_current(generation) {
                return;
            }
            let player_ids: Vec<i32> = page.entries.iter().map(|entry| entry.player_id).collect();
            out.emit(LeaderboardEvent::RatingsLoaded {
                cached_at: None,
                query: query.clone(),
                page,
            });

            // The other boards, after the page rather than with it. They are
            // five more requests against the same endpoint, and the ranked
            // column is what the reader is waiting for: holding the whole page
            // back for the columns beside it would make every page turn as
            // slow as the slowest of six requests.
            if player_ids.is_empty() {
                return;
            }
            let ratings = ctx.ports.leaderboard.list_player_ratings(&player_ids).await;
            if !ctx.leaderboard.ratings_generation.is_current(generation) {
                return;
            }
            // A failure here is silence, not an error banner: the page is on
            // screen and correct, and the columns beside the ranked one are
            // worth less than the message would cost.
            if let Ok(ratings) = ratings {
                out.emit(LeaderboardEvent::CrossRatingsLoaded { query, ratings });
            }
        }
        LeaderboardCommand::LoadDistribution { query } => {
            let generation = ctx.leaderboard.distribution_generation.begin();
            let (own_player_id, has_preview) = out.with_state(|state| {
                let id = state.auth.player.as_ref().map(|p| p.id);
                let current = state.leaderboard.distribution.as_ref().is_some_and(|data| {
                    data.leaderboard == query.leaderboard && data.active_only == query.active_only
                });
                (id, current)
            });
            out.emit(LeaderboardEvent::DistributionLoading {
                query: query.clone(),
            });
            // Keep the current chart (and personal rank) visible on refresh.
            // Only a new selection needs the account-free disk preview.
            if !has_preview {
                let cached = ctx.ports.leaderboard.cached_distribution(&query).await;
                if !ctx
                    .leaderboard
                    .distribution_generation
                    .is_current(generation)
                {
                    return;
                }
                if let Some((at, distribution)) = cached {
                    out.emit(LeaderboardEvent::DistributionLoaded {
                        cached_at: Some(at),
                        distribution,
                    });
                }
            }
            let result = ctx
                .ports
                .leaderboard
                .load_rating_distribution(&query, own_player_id)
                .await;
            if !ctx
                .leaderboard
                .distribution_generation
                .is_current(generation)
            {
                return;
            }
            match result {
                Ok(distribution) => {
                    ctx.ports
                        .leaderboard
                        .store_distribution(&query, &distribution)
                        .await;
                    if !ctx
                        .leaderboard
                        .distribution_generation
                        .is_current(generation)
                    {
                        return;
                    }
                    out.emit(LeaderboardEvent::DistributionLoaded {
                        cached_at: None,
                        distribution,
                    });
                }
                Err(reason) => {
                    out.emit(LeaderboardEvent::DistributionLoadFailed { reason });
                }
            }
        }
        LeaderboardCommand::SelectLeague { league_id } => {
            let generation = ctx.leaderboard.seasons_generation.begin();
            // A board from the previously selected league is no longer relevant.
            let season_token = ctx.leaderboard.season_generation.begin();
            out.emit(LeaderboardEvent::SeasonsLoading { league_id });

            let cached = ctx.ports.leaderboard.cached_seasons(league_id).await;
            if !ctx.leaderboard.seasons_generation.is_current(generation) {
                return;
            }
            let mut preview = BoardPreview::Unread;
            let cached_first = cached
                .as_ref()
                .and_then(|list| list.first())
                .map(|season| season.id);
            if let (Some(seasons), Some(first_id)) = (cached, cached_first) {
                out.emit(LeaderboardEvent::SeasonsLoaded { league_id, seasons });
                preview = preview_board(first_id, season_token, ctx, out).await;
                if !ctx.leaderboard.seasons_generation.is_current(generation) {
                    return;
                }
            }

            let result = ctx.ports.leaderboard.list_seasons(league_id).await;
            if !ctx.leaderboard.seasons_generation.is_current(generation) {
                return;
            }
            let first_season = match result {
                Ok(seasons) => {
                    ctx.ports
                        .leaderboard
                        .store_seasons(league_id, &seasons)
                        .await;
                    if !ctx.leaderboard.seasons_generation.is_current(generation) {
                        return;
                    }
                    let first_season = seasons.first().map(|season| season.id);
                    if first_season.is_none() && cached_first.is_some() {
                        // The service confirmed there is no board, including any
                        // season selected manually while the preview was visible.
                        ctx.leaderboard.season_generation.invalidate();
                        out.emit(LeaderboardEvent::SeasonsLoading { league_id });
                    }
                    out.emit(LeaderboardEvent::SeasonsLoaded { league_id, seasons });
                    first_season
                }
                Err(reason) if cached_first.is_some() => {
                    tracing::debug!(
                        %reason,
                        league_id,
                        "league seasons refresh failed; the stored list stays"
                    );
                    if matches!(preview, BoardPreview::Shown(_)) {
                        return;
                    }
                    cached_first
                }
                Err(reason) => {
                    out.emit(LeaderboardEvent::SeasonsLoadFailed { reason });
                    return;
                }
            };
            // A manual selection made during the refresh owns the board now.
            if !ctx.leaderboard.season_generation.is_current(season_token) {
                return;
            }
            if let Some(season_id) = first_season {
                if cached_first != first_season {
                    preview = BoardPreview::Unread;
                }
                load_season(season_id, season_token, preview, ctx, out).await;
            }
        }
        LeaderboardCommand::SelectSeason { season_id } => {
            let generation = ctx.leaderboard.season_generation.begin();
            load_season(season_id, generation, BoardPreview::Unread, ctx, out).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn season(active: bool, end_date: &str) -> LeagueSeason {
        LeagueSeason {
            id: 1,
            league_id: 1,
            leaderboard_id: 1,
            season_number: 1,
            start_date: "2026-01-01T00:00:00Z".into(),
            end_date: end_date.into(),
            placement_games: 10,
            placement_games_returning_player: 3,
            active,
        }
    }

    #[test]
    fn settled_season_requires_snapshot_after_settle_window() {
        let now = DateTime::parse_from_rfc3339("2026-10-27T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert!(!is_settled_season(
            &season(true, "2026-10-01T00:00:00Z"),
            now
        ));
        assert!(!is_settled_season(
            &season(false, "2026-10-26T12:00:00Z"),
            now
        ));
        assert!(!is_settled_season(&season(false, ""), now));
        let finished = season(false, "2026-10-25T12:00:00Z");
        assert!(!is_settled_season(
            &finished,
            now - chrono::Duration::days(3)
        ));
        assert!(is_settled_season(
            &season(false, "2026-10-25T12:00:00Z"),
            now
        ));
    }
}
