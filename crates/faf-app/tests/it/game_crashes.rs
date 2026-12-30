//! A crash the launcher reports becomes a notification that names the exit
//! code and opens the game's log, whatever the player does with event alerts.
//!
//! Noticing the crash and reading the log is the launcher's business and
//! tested beside it (`infra::game`, `infra::game_logs`).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use faf_app::infra::fake_ports;
use faf_app::ports::{GameCrash, GameLaunchParams, InstallPresence, ProcessPort};
use faf_app::Ports;
use faf_domain::protocol::log_analysis::LogIssue;
use faf_domain::state::{NotificationAction, NotificationKind};
use tokio::sync::mpsc;

use crate::support;

/// A launcher that starts nothing and hands its crash channel to whoever
/// listens.
struct CrashingProcess(Mutex<Option<mpsc::UnboundedReceiver<GameCrash>>>);

#[async_trait]
impl ProcessPort for CrashingProcess {
    fn supports_live_launch(&self) -> bool {
        false
    }
    async fn launch_game(&self, _params: GameLaunchParams) -> Result<(), String> {
        Err("not used in this test".into())
    }
    async fn launch_offline(&self, _featured_mod: String, _map: String) -> Result<(), String> {
        Err("not used in this test".into())
    }
    async fn launch_replay(&self, _args: Vec<String>) -> Result<(), String> {
        Err("not used in this test".into())
    }
    fn kill(&self) {}
    fn set_paths(&self, _game_path: String, _replay_game_path: String) {}
    fn set_additional_arguments(&self, _arguments: Vec<String>) {}
    fn game_install_dir(&self) -> Option<PathBuf> {
        None
    }
    fn replay_install_dir(&self) -> Option<PathBuf> {
        None
    }
    fn installs_present(&self) -> InstallPresence {
        InstallPresence::default()
    }

    async fn game_crashes(&self) -> mpsc::UnboundedReceiver<GameCrash> {
        self.0
            .lock()
            .unwrap()
            .take()
            .expect("the crashes are asked for once")
    }
}

#[tokio::test]
async fn a_crash_raises_a_notification_that_opens_the_log() {
    let (crashes, receiver) = mpsc::unbounded_channel();
    let app = support::start(Ports {
        process: Arc::new(CrashingProcess(Mutex::new(Some(receiver)))),
        ..fake_ports()
    });

    crashes
        .send(GameCrash {
            exit_code: 0xC000_0005_u32 as i32,
            log_file: Some("game-42-1-1.log".into()),
            issues: vec![LogIssue::SoundDriver],
        })
        .unwrap();
    // One without a log has nothing to open.
    crashes
        .send(GameCrash {
            exit_code: 1,
            log_file: None,
            issues: Vec::new(),
        })
        .unwrap();

    let crash_notices = |state: &faf_domain::AppState| {
        state
            .notifications
            .items
            .iter()
            .filter(|item| {
                item.text
                    .as_ref()
                    .is_some_and(|text| text.key.starts_with("notifications.msg.gameCrashed"))
            })
            .cloned()
            .collect::<Vec<_>>()
    };
    assert!(
        support::reaches(&app, support::PATIENCE, |state| {
            crash_notices(state).len() == 2
        })
        .await,
        "both crashes are told"
    );

    let notices = crash_notices(&app.snapshot());
    let with_code = |code: &str| {
        notices
            .iter()
            .find(|item| {
                item.text
                    .as_ref()
                    .and_then(|text| text.params.get("code"))
                    .is_some_and(|shown| shown == code)
            })
            .unwrap_or_else(|| panic!("no notice names {code}"))
    };

    let explained = with_code("0xC0000005");
    assert_eq!(explained.kind, NotificationKind::Error);
    assert_eq!(
        explained.text.as_ref().unwrap().key,
        "notifications.msg.gameCrashedSound"
    );
    assert!(explained.body.contains("0xC0000005"));
    assert_eq!(
        explained.action,
        Some(NotificationAction::OpenGameLog {
            file_name: "game-42-1-1.log".into()
        })
    );

    let unexplained = with_code("1");
    assert_eq!(
        unexplained.text.as_ref().unwrap().key,
        "notifications.msg.gameCrashed"
    );
    assert_eq!(unexplained.action, None);
}
