use std::sync::Arc;

use async_trait::async_trait;
use faf_app::infra::fake_ports;
use faf_app::ports::{
    RebuiltEnginePort, RebuiltInstallOutcome, RebuiltInstallProgress, RebuiltReleaseInfo,
};
use faf_domain::state::settings::{EngineKind, RebuiltEngineArch, RebuiltEngineChannel};
use faf_domain::state::{
    InstalledRebuiltEngine, RebuiltEngineCommand, RebuiltEngineStatus, SettingsCommand,
};
use tokio::sync::{mpsc, Notify};
use tokio_util::sync::CancellationToken;

use crate::support::{start, until};

struct StubRebuiltEngine {
    outcome: Result<(), String>,
    wait_for_cancel: Option<Arc<Notify>>,
}

#[async_trait]
impl RebuiltEnginePort for StubRebuiltEngine {
    fn installed_info(&self) -> (Option<InstalledRebuiltEngine>, bool) {
        (None, false)
    }

    async fn check_latest(
        &self,
        _channel: RebuiltEngineChannel,
        _arch: RebuiltEngineArch,
        _force: bool,
    ) -> Result<Option<RebuiltReleaseInfo>, String> {
        Ok(None)
    }

    fn install_or_update(
        &self,
        channel: RebuiltEngineChannel,
        arch: RebuiltEngineArch,
        _force_check: bool,
        called_off: CancellationToken,
    ) -> mpsc::Receiver<RebuiltInstallProgress> {
        let (tx, rx) = mpsc::channel(8);
        let outcome = self.outcome.clone();
        let wait_for_cancel = self.wait_for_cancel.clone();
        tokio::spawn(async move {
            let _ = tx.send(RebuiltInstallProgress::Checking).await;
            if let Some(notify) = wait_for_cancel {
                notify.notify_waiters();
                called_off.cancelled().await;
                let _ = tx
                    .send(RebuiltInstallProgress::Finished(Err("cancelled".into())))
                    .await;
                return;
            }
            match outcome {
                Ok(()) => {
                    let _ = tx
                        .send(RebuiltInstallProgress::Finished(Ok(
                            RebuiltInstallOutcome {
                                installed: InstalledRebuiltEngine {
                                    tag: "2026.12.001".into(),
                                    arch,
                                    channel,
                                    tested_game_versions: vec![3840],
                                    oldest_game_version: Some(3800),
                                    latest_game_version: Some(3840),
                                },
                                latest_tag: Some("2026.12.001".into()),
                                can_rollback: false,
                            },
                        )))
                        .await;
                }
                Err(msg) => {
                    let _ = tx.send(RebuiltInstallProgress::Finished(Err(msg))).await;
                }
            }
        });
        rx
    }

    async fn rollback(&self) -> Result<RebuiltInstallOutcome, String> {
        Err("none".into())
    }

    fn executable_path(&self, _arch: RebuiltEngineArch) -> Option<std::path::PathBuf> {
        None
    }
}

#[tokio::test]
async fn enable_failure_keeps_classic_engine_and_surfaces_error() {
    let mut ports = fake_ports();
    ports.rebuilt_engine = Arc::new(StubRebuiltEngine {
        outcome: Err("GitHub is unreachable".into()),
        wait_for_cancel: None,
    });
    let app = start(ports);
    app.dispatch(SettingsCommand::Load.into()).await.unwrap();

    app.dispatch(
        RebuiltEngineCommand::Enable {
            arch: RebuiltEngineArch::X64,
            channel: RebuiltEngineChannel::Release,
        }
        .into(),
    )
    .await
    .unwrap();

    until(&app, "rebuilt engine error", |s| {
        matches!(s.rebuilt_engine.status, RebuiltEngineStatus::Error { .. })
    })
    .await;
    let state = app.snapshot();
    assert_eq!(state.settings.game.engine_kind, EngineKind::Classic);
}

#[tokio::test]
async fn enable_success_installs_and_switches_to_rebuilt() {
    let mut ports = fake_ports();
    ports.rebuilt_engine = Arc::new(StubRebuiltEngine {
        outcome: Ok(()),
        wait_for_cancel: None,
    });
    let app = start(ports);
    app.dispatch(SettingsCommand::Load.into()).await.unwrap();

    app.dispatch(
        RebuiltEngineCommand::Enable {
            arch: RebuiltEngineArch::X86,
            channel: RebuiltEngineChannel::Nightly,
        }
        .into(),
    )
    .await
    .unwrap();

    until(&app, "rebuilt engine enabled", |s| {
        s.settings.game.engine_kind == EngineKind::Rebuilt
            && s.rebuilt_engine.status == RebuiltEngineStatus::Ready
    })
    .await;
    let state = app.snapshot();
    assert_eq!(
        state.settings.game.rebuilt_engine_arch,
        RebuiltEngineArch::X86
    );
    assert_eq!(
        state.settings.game.rebuilt_engine_channel,
        RebuiltEngineChannel::Nightly
    );
    assert_eq!(
        state
            .rebuilt_engine
            .installed
            .as_ref()
            .map(|i| i.tag.as_str()),
        Some("2026.12.001")
    );
}

#[tokio::test]
async fn cancel_aborts_enable_without_error_or_enabling_rebuilt() {
    let notify = Arc::new(Notify::new());
    let mut ports = fake_ports();
    ports.rebuilt_engine = Arc::new(StubRebuiltEngine {
        outcome: Ok(()),
        wait_for_cancel: Some(notify.clone()),
    });
    let app = start(ports);
    app.dispatch(SettingsCommand::Load.into()).await.unwrap();

    let checking = notify.notified();
    app.dispatch(
        RebuiltEngineCommand::Enable {
            arch: RebuiltEngineArch::X64,
            channel: RebuiltEngineChannel::Release,
        }
        .into(),
    )
    .await
    .unwrap();
    checking.await;

    app.dispatch(RebuiltEngineCommand::Cancel.into())
        .await
        .unwrap();

    until(&app, "rebuilt engine cancelled", |s| {
        s.rebuilt_engine.status == RebuiltEngineStatus::Idle
    })
    .await;
    let state = app.snapshot();
    assert_eq!(state.settings.game.engine_kind, EngineKind::Classic);
}
