//! Leaderboard orchestration.

use std::sync::atomic::{AtomicBool, Ordering};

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
    catalog_generation: LatestRequest,
    /// One page of a rating leaderboard, and the other boards' ratings loaded
    /// after it.
    ratings_generation: LatestRequest,
    /// A league's seasons. Selecting another league also invalidates the
    /// season board, which belongs to the league left behind.
    seasons_generation: LatestRequest,
    /// One season's board.
    season_generation: LatestRequest,
    /// The board list on screen came from the network, not only from the
    /// copy stored on an earlier run. A refresh that failed behind a stored
    /// copy leaves this off, so the next mount asks again.
    catalog_fresh: AtomicBool,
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
            // Asked for on every mount of the leaderboard and the replay
            // vault, so the check that it is needed lives here. A failure is
            // retried; "in flight" and "loaded from the network" are the
            // reasons to do nothing. A list shown only from the stored copy
            // is asked for again.
            let fresh = ctx.leaderboard.catalog_fresh.load(Ordering::Acquire);
            if out.with_state(|state| match state.leaderboard.catalog_status {
                LeaderboardStatus::Loading => true,
                LeaderboardStatus::Ready => fresh,
                _ => false,
            }) {
                return;
            }
            let generation = ctx.leaderboard.catalog_generation.begin();
            let shown = out.with_state(|state| {
                matches!(state.leaderboard.catalog_status, LeaderboardStatus::Ready)
            });
            // The copy from an earlier run first, so the board list is there
            // at once; the network answer replaces it below.
            let shown = shown
                || match ctx.ports.leaderboard.cached_catalog().await {
                    Some((rating_leaderboards, leagues))
                        if ctx.leaderboard.catalog_generation.is_current(generation) =>
                    {
                        out.emit(LeaderboardEvent::CatalogLoaded {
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
            if !ctx.leaderboard.catalog_generation.is_current(generation) {
                return;
            }
            match (rating_leaderboards, leagues) {
                (Ok(rating_leaderboards), Ok(leagues)) => {
                    ctx.leaderboard.catalog_fresh.store(true, Ordering::Release);
                    ctx.ports
                        .leaderboard
                        .store_catalog(&rating_leaderboards, &leagues)
                        .await;
                    out.emit(LeaderboardEvent::CatalogLoaded {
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
            out.emit(LeaderboardEvent::RatingsLoading {
                query: query.clone(),
            });
            // A page browsed on an earlier run, shown while this one loads.
            let shown = match ctx.ports.leaderboard.cached_ratings(&query).await {
                Some(page) if ctx.leaderboard.ratings_generation.is_current(generation) => {
                    out.emit(LeaderboardEvent::RatingsLoaded {
                        query: query.clone(),
                        page,
                    });
                    true
                }
                _ => false,
            };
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
