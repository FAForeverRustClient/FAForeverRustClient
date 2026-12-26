//! Mods service.
//!
//! Thin handler (like `services/maps.rs`): asks the [`crate::ports::
//! ModsPort`] to do the work, then emits the corresponding events. The
//! actual API calls, folder scan, zip extraction, and `game.prefs`
//! read/write live entirely behind the port: see `infra/mods.rs`.

use faf_domain::protocol::vault_query::ModVaultQuery;
use faf_domain::state::{ModListStatus, ModsCommand, ModsEvent};

use crate::runtime::{
    Cancellable, CancellationSlot, EventSink, HeldAnswer, LatestRequest, ServiceCtx,
};

mod catalogue;

/// The mod vault's request generation and the install in flight. Owned by
/// this service.
#[derive(Default)]
pub struct ModsContext {
    /// Only the newest vault search may land, for the same reason as the map
    /// vault's: a slow earlier query answering after a fast later one would
    /// otherwise replace its page with results for filters no longer on
    /// screen.
    search_generation: LatestRequest,
    /// How old the page on screen is, for `VisitVault`.
    held: HeldAnswer,
    catalogue: CancellationSlot,
    /// Held for the length of one load or check of the mod catalogue, so a
    /// check waits for a background load already running instead of racing it
    /// to the saved copy, and a load queued behind a check finds it done.
    catalogue_writer: tokio::sync::Mutex<()>,
    /// The install or update running, by uid, so `CancelInstall` can reach
    /// it. One at most: they are serial on `Key::ModFiles`.
    installs: Cancellable<String>,
}

/// Report a mod install's steps as `InstallProgressed` for `uid`.
fn install_progress(out: &EventSink, uid: &str) -> crate::ports::VaultInstallProgress {
    let (sink, uid) = (out.clone(), uid.to_string());
    crate::services::vault_install_progress(move |progress| {
        sink.emit(ModsEvent::InstallProgressed {
            uid: uid.clone(),
            progress,
        })
    })
}

impl ModsContext {
    /// The vault changed through this client: the next visit searches again.
    pub(crate) fn vault_changed(&self) {
        self.held.forget();
    }
}

async fn search_vault(query: ModVaultQuery, ctx: &ServiceCtx, out: &EventSink) {
    // Same newest-wins rule as `services::maps`: an older query that
    // answers late must not replace the newer one's page, totals or
    // error. Separate from the catalogue crawl, which is single-flight
    // and has no newer request to lose to.
    let generation = ctx.mods.search_generation.begin();
    let asked = ctx.mods.held.asking();
    let player = player_id(out);
    out.emit(ModsEvent::VaultSearching);
    let result = ctx.ports.mods.search_vault(query.clone()).await;
    if !ctx.mods.search_generation.is_current(generation) {
        return;
    }
    match result {
        Ok(page) => {
            out.emit(ModsEvent::VaultSearched {
                mods: page.mods,
                query,
                total_pages: page.total_pages,
                total_records: page.total_records,
            });
            ctx.mods.held.answered(asked, player);
        }
        Err(reason) => out.emit(ModsEvent::VaultSearchFailed { reason }),
    }
}

fn player_id(out: &EventSink) -> Option<i32> {
    out.with_state(|state| state.auth.player.as_ref().map(|player| player.id))
}

pub async fn handle(cmd: ModsCommand, ctx: &ServiceCtx, out: &EventSink) {
    match cmd {
        ModsCommand::CancelVaultLoad => ctx.mods.catalogue.cancel(),
        ModsCommand::LoadVault => catalogue::load(ctx, out, false).await,
        ModsCommand::ReloadVault => catalogue::load(ctx, out, true).await,
        ModsCommand::SearchVault { query } => {
            ctx.mods.held.forget();
            search_vault(query, ctx, out).await;
        }
        ModsCommand::VisitVault { query } => {
            let answered = out.with_state(|state| {
                state.mods.browse_status == ModListStatus::Ready && state.mods.browse_query == query
            });
            if !(answered && ctx.mods.held.is_recent(player_id(out))) {
                search_vault(query, ctx, out).await;
            }
        }
        ModsCommand::QueryDownloadSizes { targets } => {
            // No "loading" event: the dialog that asks is drawn and usable
            // before the answer arrives, and a spinner on a courtesy number
            // would be more noise than the number is worth.
            if targets.is_empty() {
                return;
            }
            let sizes = ctx.ports.mods.download_sizes(targets).await;
            out.emit(ModsEvent::DownloadSizesResolved { sizes });
        }
        ModsCommand::LoadInstalled => {
            // Same as `services::maps`: one scan at a time, repeated on demand.
            if out.with_state(|state| state.mods.installed_status == ModListStatus::Loading) {
                return;
            }
            out.emit(ModsEvent::InstalledLoading);
            match ctx.ports.mods.list_installed().await {
                Ok(mods) => out.emit(ModsEvent::InstalledLoaded { mods }),
                Err(reason) => out.emit(ModsEvent::InstalledLoadFailed { reason }),
            }
        }
        ModsCommand::InstallMod { uid, download_url } => {
            crate::runtime::expect_admitted(crate::runtime::Key::ModFiles);
            // The same as a map's: a second press waits for the first and
            // finds the mod installed, where it used to download it again
            // and then fail with "already installed".
            let installed = out.with_state(|state| {
                state
                    .mods
                    .installed
                    .iter()
                    .any(|installed| installed.uid.eq_ignore_ascii_case(&uid))
            });
            if installed {
                return;
            }
            // Reachable before it is on screen; see the map vault's install.
            let ticket = ctx.mods.installs.begin(uid.clone());
            out.emit(ModsEvent::Installing { uid: uid.clone() });
            // The port takes the token and its answer is the truth, as for a
            // map: see `ModsPort::install_mod_reporting`.
            let result = ctx
                .ports
                .mods
                .install_mod_reporting(
                    uid.clone(),
                    download_url,
                    install_progress(out, &uid),
                    ticket.called_off.clone(),
                )
                .await;
            ctx.mods.installs.end(&ticket);
            match result {
                Ok(None) => out.emit(ModsEvent::InstallCancelled { uid }),
                Ok(Some(installed)) => out.emit(ModsEvent::Installed { installed }),
                Err(reason) => out.emit(ModsEvent::InstallFailed { reason }),
            }
        }
        ModsCommand::UpdateMod {
            uid,
            folder_name,
            download_url,
        } => {
            crate::runtime::expect_admitted(crate::runtime::Key::ModFiles);
            let ticket = ctx.mods.installs.begin(uid.clone());
            // The same status an install shows: from the user's side this *is*
            // an install, and the row it belongs to is named by the new uid.
            out.emit(ModsEvent::Installing { uid: uid.clone() });
            // The port takes the token, as for an install, because only the
            // port knows when the old version starts going (see
            // `ModsPort::update_mod_reporting`). Its answer is the truth
            // either way, a call-off that came too late included.
            let result = ctx
                .ports
                .mods
                .update_mod_reporting(
                    uid.clone(),
                    folder_name,
                    download_url,
                    install_progress(out, &uid),
                    ticket.called_off.clone(),
                )
                .await;
            ctx.mods.installs.end(&ticket);
            match result {
                Ok(None) => out.emit(ModsEvent::InstallCancelled { uid }),
                Ok(Some(installed)) => out.emit(ModsEvent::Installed { installed }),
                Err(reason) => out.emit(ModsEvent::InstallFailed { reason }),
            }
        }
        ModsCommand::CancelInstall { uid } => {
            ctx.mods.installs.cancel(|running| *running == uid);
        }
        ModsCommand::UninstallMod { folder_name, uid } => {
            crate::runtime::expect_admitted(crate::runtime::Key::ModFiles);
            out.emit(ModsEvent::Installing { uid });
            match ctx.ports.mods.uninstall_mod(folder_name).await {
                Ok(installed) => out.emit(ModsEvent::Uninstalled { installed }),
                Err(reason) => out.emit(ModsEvent::UninstallFailed { reason }),
            }
        }
        ModsCommand::ToggleMod { uid, enabled } => {
            crate::runtime::expect_admitted(crate::runtime::Key::ModFiles);
            out.emit(ModsEvent::Toggling { uid: uid.clone() });
            match ctx.ports.mods.toggle_mod(uid, enabled).await {
                Ok(installed) => out.emit(ModsEvent::Toggled { installed }),
                Err(reason) => out.emit(ModsEvent::ToggleFailed { reason }),
            }
        }
        ModsCommand::SetActiveMods { uids } => {
            crate::runtime::expect_admitted(crate::runtime::Key::ModFiles);
            // No `Toggling` first: that status names a single uid, and this is
            // one short write rather than something worth showing progress for.
            match ctx.ports.mods.set_active_mods(uids).await {
                Ok(installed) => out.emit(ModsEvent::Toggled { installed }),
                Err(reason) => out.emit(ModsEvent::ToggleFailed { reason }),
            }
        }
    }
}
