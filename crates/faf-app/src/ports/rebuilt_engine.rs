//! Rebuilt engine (`faf-re`) boundary: checking GitHub releases, installing
//! into `<faf_data_dir>/fafre/`, and rolling back to the previous version.

use std::path::PathBuf;

use async_trait::async_trait;
use faf_domain::state::settings::{RebuiltEngineArch, RebuiltEngineChannel};
use faf_domain::state::InstalledRebuiltEngine;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Metadata for a verified `faf-re` release asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebuiltReleaseInfo {
    pub tag: String,
    pub arch: RebuiltEngineArch,
    pub channel: RebuiltEngineChannel,
    pub file_name: String,
    pub download_url: String,
    pub sha256: String,
    pub size: Option<u64>,
    pub tested_game_versions: Vec<i32>,
    pub oldest_game_version: Option<i32>,
    pub latest_game_version: Option<i32>,
}

/// Outcome of installing or rolling back `faf-re`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebuiltInstallOutcome {
    pub installed: InstalledRebuiltEngine,
    pub latest_tag: Option<String>,
    pub can_rollback: bool,
}

/// Progress updates emitted during `RebuiltEnginePort::install_or_update`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RebuiltInstallProgress {
    Checking,
    DownloadStarted {
        total_bytes: Option<u32>,
    },
    DownloadProgress {
        downloaded_bytes: u32,
        total_bytes: Option<u32>,
    },
    Extracting,
    Finished(Result<RebuiltInstallOutcome, String>),
}

#[async_trait]
pub trait RebuiltEnginePort: Send + Sync {
    /// Read the currently installed `faf-re` manifest and whether a rollback
    /// snapshot exists.
    fn installed_info(&self) -> (Option<InstalledRebuiltEngine>, bool);

    /// Check GitHub Releases for the latest verified `faf-re` release.
    async fn check_latest(
        &self,
        channel: RebuiltEngineChannel,
        arch: RebuiltEngineArch,
        force: bool,
    ) -> Result<Option<RebuiltReleaseInfo>, String>;

    /// Ensure `faf-re` is installed and up to date for `(channel, arch)`.
    fn install_or_update(
        &self,
        channel: RebuiltEngineChannel,
        arch: RebuiltEngineArch,
        force_check: bool,
        called_off: CancellationToken,
    ) -> mpsc::Receiver<RebuiltInstallProgress>;

    /// Restore the previous `faf-re` installation from `.previous/`.
    async fn rollback(&self) -> Result<RebuiltInstallOutcome, String>;

    /// Path to the `faf-re` executable for `arch` if installed on disk.
    fn executable_path(&self, arch: RebuiltEngineArch) -> Option<PathBuf>;
}

/// Inert `RebuiltEnginePort` for offline mode and tests.
#[derive(Debug, Clone, Default)]
pub struct FakeRebuiltEngine;

#[async_trait]
impl RebuiltEnginePort for FakeRebuiltEngine {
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
        _channel: RebuiltEngineChannel,
        _arch: RebuiltEngineArch,
        _force_check: bool,
        _called_off: CancellationToken,
    ) -> mpsc::Receiver<RebuiltInstallProgress> {
        let (tx, rx) = mpsc::channel(1);
        let _ = tx.try_send(RebuiltInstallProgress::Finished(Err(
            "rebuilt engine downloads are disabled in offline mode".into(),
        )));
        rx
    }

    async fn rollback(&self) -> Result<RebuiltInstallOutcome, String> {
        Err("no previous rebuilt engine installation to roll back to".into())
    }

    fn executable_path(&self, _arch: RebuiltEngineArch) -> Option<PathBuf> {
        None
    }
}
