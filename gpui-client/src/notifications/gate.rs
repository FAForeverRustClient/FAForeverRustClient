//! Pure notification gating rules: in-view suppression, per-kind repeat
//! cooldown, and history auto-expiry.
//!
//! Ports `ui/src/features/notifications/notificationGate.ts`.

use std::collections::BTreeMap;

use faf_domain::state::{ClientNotification, NotificationAction, NotificationKind, Tab};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// Whether `item` is a chat message in the conversation currently visible in a
/// focused client window.
pub fn happens_in_view(
    item: &ClientNotification,
    active_tab: Tab,
    active_channel: &str,
    window_focused: bool,
) -> bool {
    if !window_focused || active_tab != Tab::Chat {
        return false;
    }
    if !matches!(
        item.kind,
        NotificationKind::PrivateMessage | NotificationKind::Mention
    ) {
        return false;
    }
    match &item.action {
        Some(NotificationAction::OpenChat { channel }) => {
            channel.eq_ignore_ascii_case(active_channel)
        }
        _ => false,
    }
}

/// Remembers when each kind was last announced, suppressing rapid repeats of
/// the same kind while leaving them in the history.
#[derive(Default, Debug)]
pub struct RepeatCooldown {
    last: BTreeMap<NotificationKind, i64>,
}

impl RepeatCooldown {
    /// Returns `true` when `kind` may be announced at `now_ms`, recording that
    /// it was admitted.
    pub fn admit(&mut self, kind: NotificationKind, now_ms: i64, cooldown_seconds: u16) -> bool {
        if let Some(&previous) = self.last.get(&kind) {
            let window_ms = i64::from(cooldown_seconds) * 1000;
            if now_ms.saturating_sub(previous) < window_ms {
                return false;
            }
        }
        self.last.insert(kind, now_ms);
        true
    }

    pub fn clear(&mut self) {
        self.last.clear();
    }
}

/// Parse an RFC 3339 timestamp into Unix epoch milliseconds.
pub fn parse_timestamp_ms(timestamp: &str) -> Option<i64> {
    let dt = OffsetDateTime::parse(timestamp.trim(), &Rfc3339).ok()?;
    let nanos = dt.unix_timestamp_nanos();
    i64::try_from(nanos / 1_000_000).ok()
}

/// Current wall-clock time in Unix epoch milliseconds.
pub fn now_epoch_ms() -> i64 {
    let nanos = OffsetDateTime::now_utc().unix_timestamp_nanos();
    i64::try_from(nanos / 1_000_000).unwrap_or(0)
}

/// When `item` is due to leave the history, in epoch milliseconds, or `None`
/// when it stays (zero lifetime or unreadable timestamp).
fn expires_at(item: &ClientNotification, lifetime_seconds: u32) -> Option<i64> {
    if lifetime_seconds == 0 {
        return None;
    }
    let created = parse_timestamp_ms(&item.created_at)?;
    Some(created.saturating_add(i64::from(lifetime_seconds) * 1000))
}

/// Notifications whose time in the history is up at `now_ms`.
pub fn expired_notifications(
    items: &[ClientNotification],
    lifetime_seconds: u32,
    now_ms: i64,
) -> Vec<String> {
    items
        .iter()
        .filter(|item| expires_at(item, lifetime_seconds).is_some_and(|due| due <= now_ms))
        .map(|item| item.id.clone())
        .collect()
}

/// Epoch milliseconds when the next notification is due to leave the history.
pub fn next_expiry(items: &[ClientNotification], lifetime_seconds: u32) -> Option<i64> {
    items
        .iter()
        .filter_map(|item| expires_at(item, lifetime_seconds))
        .min()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(kind: NotificationKind, channel: &str) -> ClientNotification {
        ClientNotification {
            id: "1".into(),
            kind,
            title: "Message from Someone".into(),
            body: "hi".into(),
            created_at: "2026-10-01T12:00:00Z".into(),
            read: false,
            action: Some(NotificationAction::OpenChat {
                channel: channel.into(),
            }),
            text: None,
        }
    }

    #[test]
    fn message_in_visible_conversation_is_suppressed_only_when_focused() {
        assert!(happens_in_view(
            &message(NotificationKind::PrivateMessage, "Someone"),
            Tab::Chat,
            "someone",
            true,
        ));
        assert!(happens_in_view(
            &message(NotificationKind::Mention, "#aeolus"),
            Tab::Chat,
            "#aeolus",
            true,
        ));
        assert!(!happens_in_view(
            &message(NotificationKind::Mention, "#aeolus"),
            Tab::Chat,
            "#german",
            true,
        ));
        assert!(!happens_in_view(
            &message(NotificationKind::Mention, "#aeolus"),
            Tab::Play,
            "#aeolus",
            true,
        ));
        assert!(!happens_in_view(
            &message(NotificationKind::Mention, "#aeolus"),
            Tab::Chat,
            "#aeolus",
            false,
        ));
    }

    #[test]
    fn repeat_cooldown_keeps_kinds_apart_and_allows_everything_at_zero() {
        let mut gate = RepeatCooldown::default();
        assert!(gate.admit(NotificationKind::Mention, 0, 2));
        assert!(!gate.admit(NotificationKind::Mention, 1500, 2));
        assert!(gate.admit(NotificationKind::PartyInvite, 1500, 2));
        assert!(gate.admit(NotificationKind::Mention, 2000, 2));

        let mut zero = RepeatCooldown::default();
        assert!(zero.admit(NotificationKind::Mention, 0, 0));
        assert!(zero.admit(NotificationKind::Mention, 0, 0));
    }

    #[test]
    fn history_expiry_respects_lifetime_and_ignores_invalid_timestamps() {
        let at = |id: &str, created_at: &str| ClientNotification {
            id: id.into(),
            created_at: created_at.into(),
            ..message(NotificationKind::FriendPlaying, "")
        };
        let items = vec![
            at("old", "2026-10-01T12:00:00Z"),
            at("new", "2026-10-01T12:04:00Z"),
        ];
        let now = parse_timestamp_ms("2026-10-01T12:05:00Z").unwrap();

        assert_eq!(expired_notifications(&items, 300, now), vec!["old"]);
        assert_eq!(next_expiry(&items, 300), Some(now));

        assert!(expired_notifications(&items, 0, now).is_empty());
        assert_eq!(next_expiry(&items, 0), None);

        assert!(expired_notifications(&[at("odd", "yesterday")], 1, now).is_empty());
    }
}
