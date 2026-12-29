//! Leaderboard orchestration.

use faf_domain::state::{LeaderboardCommand, LeaderboardEvent, LeaderboardStatus};

use crate::runtime::{EventSink, LatestRequest, ServiceCtx};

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

async fn load_season(season_id: i32, ctx: &ServiceCtx, out: &EventSink) {
    let generation = ctx.leaderboard.season_generation.begin();
    out.emit(LeaderboardEvent::SeasonLoading { season_id });
    let result = ctx
        .ports
        .leaderboard
        .list_season_leaderboard(season_id)
        .await;
    if !ctx.leaderboard.season_generation.is_current(generation) {
        return;
    }
    match result {
        Ok(leaderboard) => out.emit(LeaderboardEvent::SeasonLoaded {
            season_id,
            leaderboard,
        }),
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
            ctx.leaderboard.season_generation.invalidate();
            out.emit(LeaderboardEvent::SeasonsLoading { league_id });
            let result = ctx.ports.leaderboard.list_seasons(league_id).await;
            if !ctx.leaderboard.seasons_generation.is_current(generation) {
                return;
            }
            match result {
                Ok(seasons) => {
                    let first_season = seasons.first().map(|season| season.id);
                    out.emit(LeaderboardEvent::SeasonsLoaded { league_id, seasons });
                    if let Some(season_id) = first_season {
                        load_season(season_id, ctx, out).await;
                    }
                }
                Err(reason) => out.emit(LeaderboardEvent::SeasonsLoadFailed { reason }),
            }
        }
        LeaderboardCommand::SelectSeason { season_id } => {
            load_season(season_id, ctx, out).await;
        }
    }
}
