//! Rebuilt engine (`faf-re`) slice: installation status, available release,
//! and progress for GitHub-based `faf-re` updates.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::settings::{RebuiltEngineArch, RebuiltEngineChannel};

/// Status of the local `faf-re` installation and update checks.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(
    tag = "type",
    content = "payload",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RebuiltEngineStatus {
    #[default]
    Idle,
    Checking,
    Downloading {
        downloaded_bytes: u32,
        total_bytes: Option<u32>,
    },
    Extracting,
    Ready,
    Error {
        message: String,
    },
}

/// Information about the currently installed `faf-re` build on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InstalledRebuiltEngine {
    pub tag: String,
    pub arch: RebuiltEngineArch,
    pub channel: RebuiltEngineChannel,
    pub tested_game_versions: Vec<i32>,
    pub oldest_game_version: Option<i32>,
    pub latest_game_version: Option<i32>,
}

/// State slice for `faf-re` management.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RebuiltEngineState {
    pub status: RebuiltEngineStatus,
    pub installed: Option<InstalledRebuiltEngine>,
    pub latest_tag: Option<String>,
    pub can_rollback: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "type",
    content = "payload",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RebuiltEngineCommand {
    RefreshInstalled,
    CheckForUpdates,
    Enable {
        arch: RebuiltEngineArch,
        channel: RebuiltEngineChannel,
    },
    InstallOrUpdate,
    Cancel,
    Rollback,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "type",
    content = "payload",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RebuiltEngineEvent {
    InstalledLoaded {
        installed: Option<InstalledRebuiltEngine>,
        can_rollback: bool,
    },
    CheckStarted,
    CheckFinished {
        latest_tag: Option<String>,
    },
    DownloadStarted {
        total_bytes: Option<u32>,
    },
    DownloadProgress {
        downloaded_bytes: u32,
        total_bytes: Option<u32>,
    },
    ExtractingStarted,
    Installed {
        installed: InstalledRebuiltEngine,
        latest_tag: Option<String>,
        can_rollback: bool,
    },
    Cancelled,
    Failed {
        message: String,
    },
}

pub fn reduce(state: &mut RebuiltEngineState, event: &RebuiltEngineEvent) {
    match event {
        RebuiltEngineEvent::InstalledLoaded {
            installed,
            can_rollback,
        } => {
            state.installed = installed.clone();
            state.can_rollback = *can_rollback;
            if installed.is_some() && matches!(state.status, RebuiltEngineStatus::Idle) {
                state.status = RebuiltEngineStatus::Ready;
            }
        }
        RebuiltEngineEvent::CheckStarted => {
            state.status = RebuiltEngineStatus::Checking;
        }
        RebuiltEngineEvent::CheckFinished { latest_tag } => {
            state.latest_tag = latest_tag.clone();
            state.status = if state.installed.is_some() {
                RebuiltEngineStatus::Ready
            } else {
                RebuiltEngineStatus::Idle
            };
        }
        RebuiltEngineEvent::DownloadStarted { total_bytes } => {
            state.status = RebuiltEngineStatus::Downloading {
                downloaded_bytes: 0,
                total_bytes: *total_bytes,
            };
        }
        RebuiltEngineEvent::DownloadProgress {
            downloaded_bytes,
            total_bytes,
        } => {
            state.status = RebuiltEngineStatus::Downloading {
                downloaded_bytes: *downloaded_bytes,
                total_bytes: *total_bytes,
            };
        }
        RebuiltEngineEvent::ExtractingStarted => {
            state.status = RebuiltEngineStatus::Extracting;
        }
        RebuiltEngineEvent::Installed {
            installed,
            latest_tag,
            can_rollback,
        } => {
            state.installed = Some(installed.clone());
            if let Some(tag) = latest_tag {
                state.latest_tag = Some(tag.clone());
            }
            state.can_rollback = *can_rollback;
            state.status = RebuiltEngineStatus::Ready;
        }
        RebuiltEngineEvent::Cancelled => {
            state.status = if state.installed.is_some() {
                RebuiltEngineStatus::Ready
            } else {
                RebuiltEngineStatus::Idle
            };
        }
        RebuiltEngineEvent::Failed { message } => {
            state.status = RebuiltEngineStatus::Error {
                message: message.clone(),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transitions_through_check_download_and_install() {
        let mut state = RebuiltEngineState::default();
        reduce(&mut state, &RebuiltEngineEvent::CheckStarted);
        assert_eq!(state.status, RebuiltEngineStatus::Checking);

        reduce(
            &mut state,
            &RebuiltEngineEvent::CheckFinished {
                latest_tag: Some("2026.12.001".into()),
            },
        );
        assert_eq!(state.latest_tag.as_deref(), Some("2026.12.001"));
        assert_eq!(state.status, RebuiltEngineStatus::Idle);

        let installed = InstalledRebuiltEngine {
            tag: "2026.12.001".into(),
            arch: RebuiltEngineArch::X64,
            channel: RebuiltEngineChannel::Release,
            tested_game_versions: vec![3835, 3840],
            oldest_game_version: Some(3800),
            latest_game_version: Some(3840),
        };
        reduce(
            &mut state,
            &RebuiltEngineEvent::Installed {
                installed: installed.clone(),
                latest_tag: Some("2026.12.001".into()),
                can_rollback: false,
            },
        );
        assert_eq!(state.status, RebuiltEngineStatus::Ready);
        assert_eq!(state.installed, Some(installed));
        assert!(!state.can_rollback);
    }
}
