//! Telling the player that Forged Alliance crashed, and why when the log shows
//! it.
//!
//! The launcher notices the crash (`infra::game`, behind the process port);
//! this words it as a notification that opens the game's log.

use std::sync::Arc;

use faf_domain::protocol::log_analysis::LogIssue;
use faf_domain::state::{NotificationAction, NotificationKind};

use crate::ports::GameCrash;
use crate::runtime::{EventSink, ServiceCtx};
use crate::services::notifications;

/// Windows could not find a library the game needs (`STATUS_DLL_NOT_FOUND`).
/// On a computer that never started the game before that is DirectX, which
/// Steam sets up at the first start.
const LIBRARY_MISSING: i32 = 0xC000_0135_u32 as i32;

const TITLE: &str = "Forged Alliance crashed";

/// Start the task that listens for crashes. Called once from the runtime loop;
/// it lives for the process.
pub fn spawn(ctx: Arc<ServiceCtx>, sink: EventSink) {
    tokio::spawn(async move {
        let mut crashes = ctx.ports.process.game_crashes().await;
        while let Some(crash) = crashes.recv().await {
            report(&sink, crash);
        }
    });
}

fn report(out: &EventSink, crash: GameCrash) {
    let code = exit_code_text(crash.exit_code);
    let (key, body) = explain(&crash, &code);
    // Required: a game that is gone is not an event alert, and turning those
    // off must not hide it.
    notifications::add_required_text(
        out,
        NotificationKind::Error,
        notifications::Text::new(key).with("code", &code),
        TITLE,
        body,
        crash
            .log_file
            .map(|file_name| NotificationAction::OpenGameLog { file_name }),
    );
}

/// The catalogue entry for the likeliest cause, and its body in English.
fn explain(crash: &GameCrash, code: &str) -> (&'static str, String) {
    if crash.exit_code == LIBRARY_MISSING {
        return (
            "notifications.msg.gameCrashedLibrary",
            "Windows could not find a library the game needs, most likely DirectX. \
             Start the game once from Steam so it can set itself up."
                .into(),
        );
    }
    // Sound first: a minimized game is in many logs of games that ran well.
    if crash.issues.contains(&LogIssue::SoundDriver) {
        return (
            "notifications.msg.gameCrashedSound",
            format!(
                "Its log shows sound errors, which sound settings or audio software can cause. \
                 Exit code {code}."
            ),
        );
    }
    if crash.issues.contains(&LogIssue::GameMinimized) {
        return (
            "notifications.msg.gameCrashedMinimized",
            format!(
                "It was minimized before, which can crash it in fullscreen. Windowed mode avoids \
                 this. Exit code {code}."
            ),
        );
    }
    (
        "notifications.msg.gameCrashed",
        format!("Its log may show why. Exit code {code}."),
    )
}

/// An exit code the way it is searched for: Windows' own error codes, which are
/// negative here, in hexadecimal, and everything else as a plain number.
fn exit_code_text(code: i32) -> String {
    if code < 0 {
        format!("0x{:08X}", code as u32)
    } else {
        code.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crash(exit_code: i32, issues: &[LogIssue]) -> GameCrash {
        GameCrash {
            exit_code,
            log_file: None,
            issues: issues.to_vec(),
        }
    }

    #[test]
    fn windows_error_codes_are_written_the_way_they_are_looked_up() {
        assert_eq!(exit_code_text(0xC000_0005_u32 as i32), "0xC0000005");
        assert_eq!(exit_code_text(LIBRARY_MISSING), "0xC0000135");
        assert_eq!(exit_code_text(1), "1");
        assert_eq!(exit_code_text(139), "139");
    }

    #[test]
    fn the_likeliest_cause_is_the_one_named() {
        let key = |crash: GameCrash| explain(&crash, "1").0;
        assert_eq!(key(crash(1, &[])), "notifications.msg.gameCrashed");
        assert_eq!(
            key(crash(1, &[LogIssue::GameMinimized])),
            "notifications.msg.gameCrashedMinimized"
        );
        assert_eq!(
            key(crash(1, &[LogIssue::GameMinimized, LogIssue::SoundDriver])),
            "notifications.msg.gameCrashedSound"
        );
        assert_eq!(
            key(crash(LIBRARY_MISSING, &[LogIssue::SoundDriver])),
            "notifications.msg.gameCrashedLibrary"
        );
    }
}
