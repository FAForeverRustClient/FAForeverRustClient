//! Co-op orchestration.
//!
//! Loading the catalog also loads the first mission's board, and changing
//! either the mission or the player-count filter reloads it: the leaderboard
//! is never something the user has to ask for separately, matching the Java
//! client's `CoopController`, where both combo boxes are subscribed to
//! `loadLeaderboard`.

use faf_domain::state::{rank_results, CoopCommand, CoopEvent, CoopStatus};

use crate::runtime::{EventSink, LatestRequest, ServiceCtx};

/// Co-op's request generations. Owned by this service.
///
/// Generations discard replies from superseded co-op requests. The runtime
/// intentionally executes commands concurrently, so request order is not
/// response order.
#[derive(Default)]
pub struct CoopContext {
    /// The mission catalogue.
    catalog_generation: LatestRequest,
    /// The leaderboard for the selected mission and player count.
    leaderboard_generation: LatestRequest,
}

pub async fn handle(cmd: CoopCommand, ctx: &ServiceCtx, out: &EventSink) {
    match cmd {
        CoopCommand::LoadCatalog => {
            // The panel, the host dialog and the replay tab all ask on mount,
            // so the check that this is needed lives here, where a new caller
            // cannot forget it. A failure is retried; only "loaded" and "in
            // flight" are reasons to do nothing. `RefreshCatalog` is the one
            // that asks again regardless.
            if out.with_state(|state| {
                matches!(
                    state.coop.catalog_status,
                    CoopStatus::Loading | CoopStatus::Ready
                )
            }) {
                return;
            }
            load_catalog(ctx, out).await;
        }
        CoopCommand::RefreshCatalog => load_catalog(ctx, out).await,
        CoopCommand::SelectMission { mission_id } => {
            out.emit(CoopEvent::MissionSelected { mission_id });
            load_leaderboard(ctx, out).await;
        }
        CoopCommand::SetPlayerCount { player_count } => {
            out.emit(CoopEvent::PlayerCountChanged { player_count });
            load_leaderboard(ctx, out).await;
        }
    }
}

/// Fetch the board for whatever is currently selected.
///
/// Reads the selection back out of state instead of taking it as an argument,
/// so the mission and player count sent to the API are always the pair the
/// reducer settled on: the same pair echoed back in `LeaderboardLoaded`,
/// which is how a stale reply is recognised.
/// Fetch the catalogue and, once it is in, the leaderboard for the mission
/// the reducer opened on. Latest-wins: a slower earlier fetch never lands
/// over a newer one.
async fn load_catalog(ctx: &ServiceCtx, out: &EventSink) {
    let generation = ctx.coop.catalog_generation.begin();
    let cached = ctx.ports.coop.cached_catalog().await;
    if !ctx.coop.catalog_generation.is_current(generation) {
        return;
    }
    let shown = if let Some((scenarios, missions)) = cached {
        if !missions.is_empty() || !scenarios.is_empty() {
            out.emit(CoopEvent::CatalogLoaded {
                scenarios,
                missions,
            });
            preview_cached_leaderboard(ctx, out).await;
            true
        } else {
            out.emit(CoopEvent::CatalogLoading);
            false
        }
    } else {
        out.emit(CoopEvent::CatalogLoading);
        false
    };
    let result = ctx.ports.coop.list_catalog().await;
    if !ctx.coop.catalog_generation.is_current(generation) {
        return;
    }
    match result {
        Ok((scenarios, missions)) => {
            ctx.ports.coop.store_catalog(&scenarios, &missions).await;
            out.emit(CoopEvent::CatalogLoaded {
                scenarios,
                missions,
            });
            // The reducer picks the opening mission; read it back
            // rather than re-deriving the same rule here.
            load_leaderboard(ctx, out).await;
        }
        Err(error) if shown => {
            tracing::debug!(%error, "co-op catalogue refresh failed; the stored list stays");
        }
        Err(error) => out.emit(CoopEvent::CatalogLoadFailed {
            reason: error.to_string(),
            kind: error.kind(),
        }),
    }
}

async fn preview_cached_leaderboard(ctx: &ServiceCtx, out: &EventSink) {
    let (mission_id, player_count) =
        out.with_state(|state| (state.coop.selected_mission_id, state.coop.player_count));
    let Some(mission_id) = mission_id else {
        return;
    };
    let generation = ctx.coop.leaderboard_generation.begin();
    let cached = ctx
        .ports
        .coop
        .cached_leaderboard(mission_id, player_count)
        .await;
    if !ctx.coop.leaderboard_generation.is_current(generation) {
        return;
    }
    if let Some(results) = cached {
        out.emit(CoopEvent::LeaderboardLoaded {
            mission_id,
            player_count,
            results: rank_results(results),
        });
    }
}

async fn load_leaderboard(ctx: &ServiceCtx, out: &EventSink) {
    let (mission_id, player_count) =
        out.with_state(|state| (state.coop.selected_mission_id, state.coop.player_count));
    let Some(mission_id) = mission_id else {
        return; // Nothing selected: an empty catalog, or a failed load.
    };
    let generation = ctx.coop.leaderboard_generation.begin();

    let cached = ctx
        .ports
        .coop
        .cached_leaderboard(mission_id, player_count)
        .await;
    if !ctx.coop.leaderboard_generation.is_current(generation) {
        return;
    }
    let shown = if let Some(results) = cached {
        out.emit(CoopEvent::LeaderboardLoaded {
            mission_id,
            player_count,
            results: rank_results(results),
        });
        true
    } else {
        out.emit(CoopEvent::LeaderboardLoading);
        false
    };
    let result = ctx
        .ports
        .coop
        .list_leaderboard(mission_id, player_count)
        .await;
    if !ctx.coop.leaderboard_generation.is_current(generation) {
        return;
    }
    match result {
        // Collapsing repeat runs and numbering them is a domain rule, not a
        // transport one: the server returns every completion.
        Ok(results) => {
            ctx.ports
                .coop
                .store_leaderboard(mission_id, player_count, &results)
                .await;
            out.emit(CoopEvent::LeaderboardLoaded {
                mission_id,
                player_count,
                results: rank_results(results),
            });
        }
        Err(error) if shown => {
            tracing::debug!(%error, mission_id, "co-op board refresh failed; the stored board stays");
        }
        Err(error) => out.emit(CoopEvent::LeaderboardLoadFailed {
            reason: error.to_string(),
            kind: error.kind(),
        }),
    }
}
