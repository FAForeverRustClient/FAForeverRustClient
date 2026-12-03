//! Rebuilt engine (`faf-re`) service: handles preflight checks, transactional
//! enablement, updates, rollbacks, and reading installed `faf-re` metadata.

use faf_domain::state::settings::{EngineKind, RebuiltEngineArch, RebuiltEngineChannel};
use faf_domain::state::{RebuiltEngineCommand, RebuiltEngineEvent, SettingsEvent};

use crate::ports::RebuiltInstallProgress;
use crate::runtime::{CancellationSlot, EventSink, ServiceCtx};

#[derive(Default)]
pub struct RebuiltEngineContext {
    install: CancellationSlot,
}

pub async fn handle(cmd: RebuiltEngineCommand, ctx: &ServiceCtx, out: &EventSink) {
    match cmd {
        RebuiltEngineCommand::RefreshInstalled => {
            let (installed, can_rollback) = ctx.ports.rebuilt_engine.installed_info();
            out.emit(RebuiltEngineEvent::InstalledLoaded {
                installed,
                can_rollback,
            });
        }
        RebuiltEngineCommand::CheckForUpdates => {
            let (channel, arch) = out.with_state(|state| {
                (
                    state.settings.game.rebuilt_engine_channel,
                    state.settings.game.rebuilt_engine_arch,
                )
            });
            out.emit(RebuiltEngineEvent::CheckStarted);
            match ctx
                .ports
                .rebuilt_engine
                .check_latest(channel, arch, true)
                .await
            {
                Ok(info) => {
                    out.emit(RebuiltEngineEvent::CheckFinished {
                        latest_tag: info.map(|release| release.tag),
                    });
                }
                Err(message) => {
                    out.emit(RebuiltEngineEvent::Failed { message });
                }
            }
        }
        RebuiltEngineCommand::Enable { arch, channel } => {
            run_install(ctx, out, channel, arch, true).await;
        }
        RebuiltEngineCommand::InstallOrUpdate => {
            let (channel, arch) = out.with_state(|state| {
                (
                    state.settings.game.rebuilt_engine_channel,
                    state.settings.game.rebuilt_engine_arch,
                )
            });
            run_install(ctx, out, channel, arch, false).await;
        }
        RebuiltEngineCommand::Cancel => {
            ctx.rebuilt_engine.install.cancel();
        }
        RebuiltEngineCommand::Rollback => match ctx.ports.rebuilt_engine.rollback().await {
            Ok(outcome) => {
                out.emit(RebuiltEngineEvent::Installed {
                    installed: outcome.installed,
                    latest_tag: outcome.latest_tag,
                    can_rollback: outcome.can_rollback,
                });
            }
            Err(message) => {
                out.emit(RebuiltEngineEvent::Failed { message });
            }
        },
    }
}

async fn run_install(
    ctx: &ServiceCtx,
    out: &EventSink,
    channel: RebuiltEngineChannel,
    arch: RebuiltEngineArch,
    enable_on_success: bool,
) {
    let token = ctx.rebuilt_engine.install.begin();
    let mut rx = ctx
        .ports
        .rebuilt_engine
        .install_or_update(channel, arch, true, token.clone());
    let mut finished = false;
    while let Some(progress) = rx.recv().await {
        match progress {
            RebuiltInstallProgress::Checking => {
                out.emit(RebuiltEngineEvent::CheckStarted);
            }
            RebuiltInstallProgress::DownloadStarted { total_bytes } => {
                out.emit(RebuiltEngineEvent::DownloadStarted { total_bytes });
            }
            RebuiltInstallProgress::DownloadProgress {
                downloaded_bytes,
                total_bytes,
            } => {
                out.emit(RebuiltEngineEvent::DownloadProgress {
                    downloaded_bytes,
                    total_bytes,
                });
            }
            RebuiltInstallProgress::Extracting => {
                out.emit(RebuiltEngineEvent::ExtractingStarted);
            }
            RebuiltInstallProgress::Finished(Ok(outcome)) => {
                finished = true;
                out.emit(RebuiltEngineEvent::Installed {
                    installed: outcome.installed,
                    latest_tag: outcome.latest_tag,
                    can_rollback: outcome.can_rollback,
                });
                if enable_on_success {
                    ctx.settings.merge_and_emit(out, |settings| {
                        let mut next = settings.clone();
                        next.game.engine_kind = EngineKind::Rebuilt;
                        next.game.rebuilt_engine_arch = arch;
                        next.game.rebuilt_engine_channel = channel;
                        let next_game = next.normalized().game;
                        (
                            SettingsEvent::GameChanged {
                                preferences: next_game,
                            },
                            (),
                        )
                    });
                    crate::services::settings::persist(ctx, out).await;
                    ctx.ports
                        .process
                        .set_engine_selection(EngineKind::Rebuilt, arch, channel);
                }
            }
            RebuiltInstallProgress::Finished(Err(message)) => {
                finished = true;
                if token.is_cancelled() {
                    out.emit(RebuiltEngineEvent::Cancelled);
                } else {
                    out.emit(RebuiltEngineEvent::Failed { message });
                }
            }
        }
    }
    if !finished {
        if token.is_cancelled() {
            out.emit(RebuiltEngineEvent::Cancelled);
        } else {
            out.emit(RebuiltEngineEvent::Failed {
                message: "rebuilt engine installer stopped unexpectedly".into(),
            });
        }
    }
}
