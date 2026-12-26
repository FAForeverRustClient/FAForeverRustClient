//! Maps service.
//!
//! Thin handler (like `services/replays.rs`): asks the [`MapsPort`] to do the
//! work, then emits the corresponding events. The actual API calls, folder
//! scan and zip extraction live entirely behind the port: see `infra/maps.rs`.

use faf_domain::protocol::vault_query::MapVaultQuery;
use faf_domain::state::{MapListStatus, MapsCommand, MapsEvent};

use crate::ports::MapsPort;
use crate::runtime::{
    Cancellable, CancellationSlot, EventSink, HeldAnswer, LatestRequest, ServiceCtx,
};

mod catalogue;

/// The map vault's request generation and the install in flight. Owned by
/// this service.
#[derive(Default)]
pub struct MapsContext {
    /// Only the newest vault search may land. A slow earlier query answering
    /// after a fast later one would otherwise replace its page, its totals or
    /// its error with results for filters no longer on screen.
    search_generation: LatestRequest,
    /// How old the page on screen is, for `VisitVault`.
    held: HeldAnswer,
    catalogue: CancellationSlot,
    /// The install running, by folder, so `CancelInstall` can reach it. One
    /// at most: installs are serial on `Key::MapFiles`.
    installs: Cancellable<String>,
}

impl MapsContext {
    /// The vault changed through this client: the next visit searches again,
    /// and any saved public map pages are cleared so hidden or edited maps do
    /// not flash back on screen while the live search runs.
    pub(crate) fn vault_changed(&self, maps: &dyn MapsPort) {
        self.held.forget();
        maps.clear_cached_public_pages();
    }
}

async fn search_vault(query: MapVaultQuery, ctx: &ServiceCtx, out: &EventSink) {
    // No guard and no dedupe beyond the generation check: this is a
    // user-driven search, and asking again is exactly what the search
    // button means. Commands run concurrently, so a slow earlier query
    // can answer after a fast later one; whichever started last owns
    // the results, the totals and the error line, and anything older
    // is dropped whether it succeeded or failed.
    let generation = ctx.maps.search_generation.begin();
    let asked = ctx.maps.held.asking();
    let player = player_id(out);
    out.emit(MapsEvent::VaultSearching);
    let result = ctx.ports.maps.search_vault(query.clone()).await;
    if !ctx.maps.search_generation.is_current(generation) {
        return;
    }
    match result {
        Ok(page) => {
            out.emit(MapsEvent::VaultSearched {
                maps: page.maps,
                query,
                total_pages: page.total_pages,
                total_records: page.total_records,
            });
            ctx.maps.held.answered(asked, player);
        }
        Err(reason) => out.emit(MapsEvent::VaultSearchFailed { reason }),
    }
}

fn player_id(out: &EventSink) -> Option<i32> {
    out.with_state(|state| state.auth.player.as_ref().map(|player| player.id))
}

pub async fn handle(cmd: MapsCommand, ctx: &ServiceCtx, out: &EventSink) {
    match cmd {
        MapsCommand::CancelVaultLoad => ctx.maps.catalogue.cancel(),
        MapsCommand::LoadVault => catalogue::load(ctx, out).await,
        MapsCommand::SearchVault { query } => {
            ctx.maps.held.forget();
            search_vault(query, ctx, out).await;
        }
        MapsCommand::VisitVault { query } => {
            let answered = out.with_state(|state| {
                state.maps.browse_status == MapListStatus::Ready && state.maps.browse_query == query
            });
            if !(answered && ctx.maps.held.is_recent(player_id(out))) {
                search_vault(query, ctx, out).await;
            }
        }
        MapsCommand::LoadInstalled => {
            // Every view that shows installed maps asks on mount, and the
            // host dialog asks on open, so two scans of the same folders can
            // be requested within a frame. One at a time; the result of the
            // one in flight is the answer both wanted. A finished scan is
            // repeated on purpose: the folder changes under the client.
            if out.with_state(|state| state.maps.installed_status == MapListStatus::Loading) {
                return;
            }
            out.emit(MapsEvent::InstalledLoading);
            match ctx.ports.maps.list_installed().await {
                // No previews here any more. Every generated map's picture
                // used to go out with every scan, the whole folder in one
                // event: see `MapGeneratorCommand::LoadPreviews`, which a tile
                // now sends for the map it shows (#402).
                Ok(maps) => out.emit(MapsEvent::InstalledLoaded { maps }),
                Err(reason) => out.emit(MapsEvent::InstalledLoadFailed { reason }),
            }
        }
        MapsCommand::ResolveVaultFolders { folder_names } => {
            // Only what the index still lacks: a sibling tile may have asked
            // for the same folder and been answered in the meantime.
            let wanted: Vec<String> = out.with_state(|state| {
                folder_names
                    .iter()
                    .filter(|name| {
                        let base = faf_domain::state::maps::base_folder_name(name);
                        !state.maps.vault.iter().any(|map| {
                            faf_domain::state::maps::base_folder_name(&map.folder_name) == base
                        })
                    })
                    .cloned()
                    .collect()
            });
            if wanted.is_empty() {
                return;
            }
            match ctx.ports.maps.find_vault_maps_by_folder(&wanted).await {
                Ok(maps) if !maps.is_empty() => {
                    out.emit(MapsEvent::VaultFoldersResolved {
                        maps: maps.into_iter().map(Into::into).collect(),
                    });
                }
                Ok(_) => tracing::debug!(?wanted, "no vault record for these map folders"),
                // Quiet on purpose: the tile already shows its placeholder, and
                // this lookup is a nicety on top of a lobby that works anyway.
                Err(reason) => {
                    tracing::debug!(%reason, ?wanted, "could not look map folders up");
                }
            }
        }
        MapsCommand::ResolveVaultNames { display_names } => {
            // Only what the index still lacks, compared the way a tournament
            // map is matched to its record (`match_vault_map`).
            let wanted: Vec<String> = out.with_state(|state| {
                display_names
                    .iter()
                    .filter(|name| {
                        let key = faf_domain::state::map_key(name);
                        !key.is_empty()
                            && !state
                                .maps
                                .vault
                                .iter()
                                .any(|map| faf_domain::state::map_key(&map.display_name) == key)
                    })
                    .cloned()
                    .collect()
            });
            if wanted.is_empty() {
                return;
            }
            match ctx
                .ports
                .maps
                .find_vault_maps_by_display_name(&wanted)
                .await
            {
                Ok(maps) if !maps.is_empty() => {
                    out.emit(MapsEvent::VaultFoldersResolved {
                        maps: maps.into_iter().map(Into::into).collect(),
                    });
                }
                Ok(_) => tracing::debug!(?wanted, "no vault record under these map names"),
                // Quiet, as for folders: a missing size is what the page
                // showed before the lookup, not an error to report.
                Err(reason) => {
                    tracing::debug!(%reason, ?wanted, "could not look map names up");
                }
            }
        }
        MapsCommand::LoadLocalPreviews { folder_names } => {
            // Only what has not been looked at yet. The event records an empty
            // result too, so a map whose folder holds no art is asked about
            // once and never again, which matters because the UI asks from
            // an image's error handler, and that fires on every render.
            let mut wanted: Vec<String> = out.with_state(|state| {
                folder_names
                    .iter()
                    .take(64)
                    .filter(|name| {
                        !state
                            .maps
                            .local_previews
                            .contains_key(&faf_domain::state::maps::base_folder_name(name))
                    })
                    .cloned()
                    .collect()
            });
            if wanted.is_empty() {
                return;
            }
            while !wanted.is_empty() {
                let previews = ctx.ports.maps.local_previews(&wanted).await;
                if previews.is_empty() {
                    break;
                }
                let before = wanted.len();
                wanted.retain(|name| {
                    !previews.contains_key(&faf_domain::state::maps::base_folder_name(name))
                });
                out.emit(MapsEvent::LocalPreviewsLoaded { previews });
                if wanted.len() == before {
                    break;
                }
                tokio::task::yield_now().await;
            }
        }
        MapsCommand::LoadMatchmakerPools { queue_name } => {
            out.emit(MapsEvent::MatchmakerPoolsLoading);
            match ctx
                .ports
                .maps
                .list_matchmaker_pools(queue_name.clone())
                .await
            {
                Ok(pools) => out.emit(MapsEvent::MatchmakerPoolsLoaded { queue_name, pools }),
                Err(reason) => out.emit(MapsEvent::MatchmakerPoolsLoadFailed { reason }),
            }
        }
        MapsCommand::InstallMap {
            folder_name,
            download_url,
        } => {
            crate::runtime::expect_admitted(crate::runtime::Key::MapFiles);
            // Installs run one at a time, so a second press on Install waits
            // for the first and arrives once the map is already on disk. It
            // used to download the whole archive again and then fail with
            // "already installed", an error straight after a success.
            let installed = out.with_state(|state| {
                state
                    .maps
                    .installed
                    .iter()
                    .any(|map| map.folder_name.eq_ignore_ascii_case(&folder_name))
            });
            if installed {
                return;
            }
            // Reachable before it is on screen, so the cancel the status bar
            // offers for it can never arrive before there is anything to stop.
            let ticket = ctx.maps.installs.begin(folder_name.clone());
            out.emit(MapsEvent::Installing {
                folder_name: folder_name.clone(),
            });
            let progress = {
                let (sink, folder_name) = (out.clone(), folder_name.clone());
                crate::services::vault_install_progress(move |progress| {
                    sink.emit(MapsEvent::InstallProgressed {
                        folder_name: folder_name.clone(),
                        progress,
                    })
                })
            };
            // Not raced against the token: the port takes it, because only
            // the port knows whether the map is already in place when the
            // call-off comes (see `MapsPort::install_map_reporting`). Its
            // answer is the truth either way, a call-off that came too late
            // included.
            let result = ctx
                .ports
                .maps
                .install_map_reporting(
                    folder_name.clone(),
                    download_url,
                    progress,
                    ticket.called_off.clone(),
                )
                .await;
            ctx.maps.installs.end(&ticket);
            match result {
                // Not a failure: the user stopped it, and nothing is on disk.
                Ok(None) => out.emit(MapsEvent::InstallCancelled { folder_name }),
                Ok(Some(installed)) => out.emit(MapsEvent::Installed { installed }),
                Err(reason) => out.emit(MapsEvent::InstallFailed { reason }),
            }
        }
        MapsCommand::CancelInstall { folder_name } => {
            // A map folder is the same map in any letter case.
            ctx.maps
                .installs
                .cancel(|running| running.eq_ignore_ascii_case(&folder_name));
        }
        MapsCommand::UninstallMap { folder_name } => {
            crate::runtime::expect_admitted(crate::runtime::Key::MapFiles);
            out.emit(MapsEvent::Installing {
                folder_name: folder_name.clone(),
            });
            match ctx.ports.maps.uninstall_map(folder_name).await {
                Ok(installed) => out.emit(MapsEvent::Uninstalled { installed }),
                Err(reason) => out.emit(MapsEvent::UninstallFailed { reason }),
            }
        }
        MapsCommand::SetMapVersionHidden { version_id, hidden } => {
            // One at a time: a second click while the first `PATCH` is in
            // flight would race the reducer's in-place correction, and the two
            // could settle on opposite flags.
            if out.with_state(|state| state.maps.visibility_status.working_on().is_some()) {
                return;
            }
            out.emit(MapsEvent::MapVisibilityChanging { version_id });
            match ctx
                .ports
                .maps
                .set_map_version_hidden(version_id, hidden)
                .await
            {
                Ok(()) => {
                    ctx.maps.vault_changed(ctx.ports.maps.as_ref());
                    out.emit(MapsEvent::MapVisibilityChanged { version_id, hidden });
                }
                Err(reason) => out.emit(MapsEvent::MapVisibilityFailed { reason }),
            }
        }
    }
}
