use std::sync::atomic::{AtomicU64, Ordering};

use faf_domain::state::settings::NotificationPreferencesPatch;
use faf_domain::state::{
    ClientNotification, NotificationAction, NotificationCommand, NotificationEvent,
    NotificationKind, NotificationText, SettingsCommand,
};
use faf_domain::AppState;

use crate::runtime::{EventSink, ServiceCtx};

/// Short for the call sites: `notifications::Text::new("notifications.msg.x")`.
pub use faf_domain::state::NotificationText as Text;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub async fn handle(cmd: NotificationCommand, ctx: &ServiceCtx, out: &EventSink) {
    match cmd {
        NotificationCommand::MarkRead { id } => out.emit(NotificationEvent::Read { id }),
        NotificationCommand::MarkReadMany { ids } => {
            if !ids.is_empty() {
                out.emit(NotificationEvent::ReadMany { ids });
            }
        }
        NotificationCommand::Dismiss { id } => out.emit(NotificationEvent::Dismissed { id }),
        NotificationCommand::Clear => out.emit(NotificationEvent::Cleared),
        NotificationCommand::MuteQueueOpponent => mute_queue_opponent(ctx, out).await,
    }
}

async fn mute_queue_opponent(ctx: &ServiceCtx, out: &EventSink) {
    let patch = Box::new(NotificationPreferencesPatch {
        queue_opponent: Some(false),
        ..Default::default()
    });
    let switch_off = SettingsCommand::PatchNotifications { patch };
    crate::runtime::run_command(switch_off.into(), ctx, out).await;
    retire_search_offers(out, |_, _| true);
    add_text(
        out,
        NotificationKind::QueueOpponent,
        NotificationText::new("notifications.msg.queueOpponentOff"),
        "Alert switched off",
        "You can switch it on again in Settings → Notifications: “Opponent in your rating range”.",
        Some(NotificationAction::OpenSettings {
            section: Some("notifications".into()),
        }),
    );
}

/// Take back the notices offering to search in a queue that `is_over` picks by
/// its name.
pub(crate) fn retire_search_offers(out: &EventSink, is_over: impl Fn(&AppState, &str) -> bool) {
    let over = out.with_state(|state| {
        state
            .notifications
            .items
            .iter()
            .filter(|item| {
                matches!(
                    &item.action,
                    Some(NotificationAction::StartSearch { queue_name })
                        if is_over(state, queue_name)
                )
            })
            .map(|item| item.id.clone())
            .collect::<Vec<_>>()
    });
    for id in over {
        out.emit(NotificationEvent::Dismissed { id });
    }
}

/// Whether a notification already offers to watch this live game.
///
/// A friend's game is announced when its live replay can be watched, and a
/// "tell me when ready" the player asked for on the same game ends at the same
/// second, in either order. Whichever finishes second leaves it to the first.
pub(crate) fn announces_watch(state: &AppState, game_id: i32) -> bool {
    state.notifications.items.iter().any(|item| {
        matches!(
            &item.action,
            Some(NotificationAction::WatchLive { target }) if target.uid == game_id
        )
    })
}

pub fn add(
    out: &EventSink,
    kind: NotificationKind,
    title: impl Into<String>,
    body: impl Into<String>,
    action: Option<NotificationAction>,
) {
    if !out.with_state(|state| state.settings.notifications.enabled) {
        return;
    }
    emit(out, kind, None, title, body, action);
}

/// `add` with the catalog entry the UI translates it from (#458). `title`
/// and `body` are the same text in English.
pub fn add_text(
    out: &EventSink,
    kind: NotificationKind,
    text: NotificationText,
    title: impl Into<String>,
    body: impl Into<String>,
    action: Option<NotificationAction>,
) {
    if !out.with_state(|state| state.settings.notifications.enabled) {
        return;
    }
    emit(out, kind, Some(text), title, body, action);
}

/// A failure whose body is a reason the client itself produced: an OS error,
/// the HTTP client's English, a tool's complaint. Never the server's own
/// words, such as a kick or a ban.
///
/// The reason travels as the entry's `reason` parameter as well as the
/// English body. That parameter is what tells the UI the body is a failure
/// reason it may word plainly, keeping the original on hover; a body without
/// it is shown as sent. See `notificationText.ts`.
pub fn add_failure(
    out: &EventSink,
    text: NotificationText,
    title: impl Into<String>,
    reason: impl Into<String>,
) {
    let reason = reason.into();
    add_text(
        out,
        NotificationKind::Error,
        text.with("reason", &reason),
        title,
        reason,
        None,
    );
}

/// [`add_failure`] for a failure that must be read whatever the alert
/// settings say: a game, a replay or a search that did not start. Marked the
/// same way, so the UI words the reason plainly here too, and with the action
/// that leads back to what failed.
pub fn add_required_failure(
    out: &EventSink,
    text: NotificationText,
    title: impl Into<String>,
    reason: impl Into<String>,
    action: Option<NotificationAction>,
) {
    let reason = reason.into();
    add_required_text(
        out,
        NotificationKind::Error,
        text.with("reason", &reason),
        title,
        reason,
        action,
    );
}

/// Retain an operational message even when optional event alerts are disabled.
/// Server rejections and forced game termination must never disappear because
/// the user turned off match and chat notifications.
pub fn add_required(
    out: &EventSink,
    kind: NotificationKind,
    title: impl Into<String>,
    body: impl Into<String>,
    action: Option<NotificationAction>,
) {
    emit(out, kind, None, title, body, action);
}

/// `add_required` with the catalog entry the UI translates it from (#458).
pub fn add_required_text(
    out: &EventSink,
    kind: NotificationKind,
    text: NotificationText,
    title: impl Into<String>,
    body: impl Into<String>,
    action: Option<NotificationAction>,
) {
    emit(out, kind, Some(text), title, body, action);
}

fn emit(
    out: &EventSink,
    kind: NotificationKind,
    text: Option<NotificationText>,
    title: impl Into<String>,
    body: impl Into<String>,
    action: Option<NotificationAction>,
) {
    let sequence = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let created_at = chrono::Utc::now().to_rfc3339();
    out.emit(NotificationEvent::Added {
        notification: ClientNotification {
            id: format!("{created_at}-{sequence}"),
            kind,
            title: title.into(),
            body: body.into(),
            created_at,
            read: false,
            action,
            text,
        },
    });
}
