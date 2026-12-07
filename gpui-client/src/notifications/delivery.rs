//! Notification channel selection, admission filtering, and delivery runner.
//!
//! Ports `ui/src/features/notifications/notificationDelivery.ts` and
//! `ui/src/features/notifications/deliverNotifications.ts`.

use faf_domain::state::{
    AppState, ClientNotification, DesktopNotificationStyle, NotificationKind,
    NotificationPreferences, NotificationSound,
};

use super::gate::{happens_in_view, now_epoch_ms, RepeatCooldown};
use super::popup::PopupCard;
use super::presentation::{
    action_label, notification_artwork, notification_tone, NotificationArtwork,
};
use super::sound::{play_notification_sound, sound_for_kind};
use super::text::{notification_body, notification_title, strip_html_tags};

/// Effective delivery channels for one notification kind under current settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Delivery {
    pub sound: bool,
    pub popup: bool,
    pub desktop: bool,
}

impl Delivery {
    pub fn any(self) -> bool {
        self.sound || self.popup || self.desktop
    }
}

/// Per-event limits never override a disabled global switch.
pub fn delivery_for(kind: NotificationKind, preferences: &NotificationPreferences) -> Delivery {
    let ov = preferences.delivery.get(&kind);
    let enabled =
        preferences.enabled && (kind != NotificationKind::DraftTurn || preferences.draft_turn);
    Delivery {
        sound: enabled && preferences.sound && ov.and_then(|d| d.sound).unwrap_or(true),
        popup: enabled && preferences.popup && ov.and_then(|d| d.popup).unwrap_or(true),
        desktop: enabled
            && preferences.desktop
            && ov
                .and_then(|d| d.desktop)
                .unwrap_or_else(|| preferences.desktop_all_kinds || kind.raises_os_notification()),
    }
}

/// Urgent notifications jump to the front of both the in-client toast stack
/// and the desktop popup stack, preserving displaced cards in the pending queue.
pub fn is_urgent(kind: NotificationKind) -> bool {
    matches!(
        kind,
        NotificationKind::MatchFound
            | NotificationKind::DraftTurn
            | NotificationKind::GameFull
            | NotificationKind::PartyInvite
    )
}

/// Every delivery outcome reported to logs and the Settings test dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryOutcome {
    Disabled,
    EventDisabled,
    InView,
    Cooldown,
    ChannelsOff,
    GameFocused,
    SoundMuted,
    Sound,
    Client,
    Desktop,
    System,
    PermissionDenied,
    DesktopFailed,
    FocusSuppressed,
}

impl DeliveryOutcome {
    /// Whether this outcome explains why a live notification stayed in the
    /// bell without reaching the desktop (logged at `info` level).
    pub fn is_unannounced(self) -> bool {
        matches!(
            self,
            Self::Disabled
                | Self::Cooldown
                | Self::ChannelsOff
                | Self::GameFocused
                | Self::FocusSuppressed
                | Self::DesktopFailed
                | Self::PermissionDenied
        )
    }

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Disabled => "notifications.test.result.disabled",
            Self::EventDisabled => "notifications.test.result.eventDisabled",
            Self::InView => "notifications.test.result.inView",
            Self::Cooldown => "notifications.test.result.cooldown",
            Self::ChannelsOff => "notifications.test.result.channelsOff",
            Self::GameFocused => "notifications.test.result.gameFocused",
            Self::SoundMuted => "notifications.test.result.soundMuted",
            Self::Sound => "notifications.test.result.sound",
            Self::Client => "notifications.test.result.client",
            Self::Desktop => "notifications.test.result.desktop",
            Self::System => "notifications.test.result.system",
            Self::PermissionDenied => "notifications.test.result.permissionDenied",
            Self::DesktopFailed => "notifications.test.result.desktopFailed",
            Self::FocusSuppressed => "notifications.test.result.focusSuppressed",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DeliveryResult {
    pub id: String,
    pub outcome: DeliveryOutcome,
    pub detail: Option<String>,
}

/// Build the presentation card handed to the desktop popup window.
pub fn popup_card(item: &ClientNotification, artwork: Option<NotificationArtwork>) -> PopupCard {
    PopupCard {
        id: item.id.clone(),
        title: notification_title(item),
        body: strip_html_tags(&notification_body(item)),
        action_label: action_label(item.action.as_ref()),
        tone: notification_tone(item),
        artwork,
    }
}

/// Shared admission filter for both live notifications and local delivery tests.
pub fn admit_notifications(
    items: Vec<ClientNotification>,
    state: &AppState,
    cooldown: &mut RepeatCooldown,
    window_focused: bool,
    mut mark_read: impl FnMut(&str),
    mut report: impl FnMut(DeliveryResult),
) -> Vec<ClientNotification> {
    let now_ms = now_epoch_ms();
    let prefs = &state.settings.notifications;
    let mut admitted = Vec::new();
    for item in items {
        if !prefs.enabled {
            report(DeliveryResult {
                id: item.id,
                outcome: DeliveryOutcome::Disabled,
                detail: None,
            });
            continue;
        }
        if happens_in_view(
            &item,
            state.nav.active_tab,
            &state.chat.active_channel,
            window_focused,
        ) {
            mark_read(&item.id);
            report(DeliveryResult {
                id: item.id,
                outcome: DeliveryOutcome::InView,
                detail: None,
            });
            continue;
        }
        if !cooldown.admit(item.kind, now_ms, prefs.repeat_cooldown_seconds) {
            report(DeliveryResult {
                id: item.id,
                outcome: DeliveryOutcome::Cooldown,
                detail: None,
            });
            continue;
        }
        if !delivery_for(item.kind, prefs).any() {
            report(DeliveryResult {
                id: item.id,
                outcome: DeliveryOutcome::ChannelsOff,
                detail: None,
            });
            continue;
        }
        admitted.push(item);
    }
    admitted
}

/// Callbacks that wire [`deliver_notifications`] to live or test targets.
pub struct DeliveryHooks<'a> {
    pub window_focused: bool,
    pub game_focused: bool,
    pub preview: bool,
    pub artwork: &'a dyn Fn(&ClientNotification, &AppState) -> Option<NotificationArtwork>,
    pub flash_taskbar: &'a mut dyn FnMut(),
    pub show_inside: &'a mut dyn FnMut(Vec<ClientNotification>),
    pub show_desktop_popup: &'a mut dyn FnMut(Vec<PopupCard>, bool) -> Result<(), String>,
    pub send_system: &'a mut dyn FnMut(&str, &str) -> bool,
    pub report: &'a mut dyn FnMut(DeliveryResult),
}

/// Run the full delivery pipeline: taskbar flash, sound, in-client toasts,
/// desktop popup, OS system fallback, and in-client fallback on popup failure.
pub fn deliver_notifications(
    items: Vec<ClientNotification>,
    state: &AppState,
    hooks: &mut DeliveryHooks<'_>,
) {
    if items.is_empty() {
        return;
    }
    let prefs = &state.settings.notifications;
    let is_current = |item: &ClientNotification| -> bool {
        prefs.enabled
            && (hooks.preview
                || state
                    .notifications
                    .items
                    .iter()
                    .any(|n| n.id == item.id && !n.read))
    };

    let mut visible = Vec::new();
    for item in items {
        if item.kind == NotificationKind::GameFull && hooks.game_focused {
            (hooks.report)(DeliveryResult {
                id: item.id,
                outcome: DeliveryOutcome::GameFocused,
                detail: None,
            });
            continue;
        }
        if !is_current(&item) {
            (hooks.report)(DeliveryResult {
                id: item.id,
                outcome: DeliveryOutcome::Disabled,
                detail: None,
            });
            continue;
        }
        visible.push(item);
    }

    if visible.is_empty() {
        return;
    }

    if prefs.flash_taskbar && !hooks.window_focused && !hooks.game_focused {
        (hooks.flash_taskbar)();
    }

    // Sound delivery.
    for item in &visible {
        if delivery_for(item.kind, prefs).sound {
            let sound = sound_for_kind(item.kind, &prefs.sounds);
            if sound != NotificationSound::Silent && prefs.volume > 0 {
                play_notification_sound(&sound, prefs.volume);
                (hooks.report)(DeliveryResult {
                    id: item.id.clone(),
                    outcome: DeliveryOutcome::Sound,
                    detail: None,
                });
            } else {
                (hooks.report)(DeliveryResult {
                    id: item.id.clone(),
                    outcome: DeliveryOutcome::SoundMuted,
                    detail: None,
                });
            }
        }
    }

    // Desktop candidates.
    let mut desktop: Vec<ClientNotification> = Vec::new();
    let mut desktop_ids: Vec<String> = Vec::new();
    for item in &visible {
        if !delivery_for(item.kind, prefs).desktop {
            continue;
        }
        if hooks.window_focused && !prefs.notify_when_focused {
            (hooks.report)(DeliveryResult {
                id: item.id.clone(),
                outcome: DeliveryOutcome::FocusSuppressed,
                detail: None,
            });
            continue;
        }
        desktop_ids.push(item.id.clone());
        desktop.push(item.clone());
    }

    let popup_style = prefs.desktop_style == DesktopNotificationStyle::Popup;

    // Show inside the client any item that will not be shown in the desktop popup.
    let inside_candidates: Vec<ClientNotification> = visible
        .iter()
        .filter(|item| !(popup_style && desktop_ids.contains(&item.id)))
        .filter(|item| is_current(item) && delivery_for(item.kind, prefs).popup)
        .cloned()
        .collect();
    if !inside_candidates.is_empty() {
        for item in &inside_candidates {
            (hooks.report)(DeliveryResult {
                id: item.id.clone(),
                outcome: DeliveryOutcome::Client,
                detail: None,
            });
        }
        (hooks.show_inside)(inside_candidates);
    }

    let mut delivered = false;
    if !desktop.is_empty() && popup_style {
        let cards: Vec<PopupCard> = desktop
            .iter()
            .map(|item| popup_card(item, (hooks.artwork)(item, state)))
            .collect();
        match (hooks.show_desktop_popup)(cards, hooks.preview) {
            Ok(()) => {
                delivered = true;
                for item in &desktop {
                    (hooks.report)(DeliveryResult {
                        id: item.id.clone(),
                        outcome: DeliveryOutcome::Desktop,
                        detail: None,
                    });
                }
            }
            Err(reason) => {
                for item in &desktop {
                    (hooks.report)(DeliveryResult {
                        id: item.id.clone(),
                        outcome: DeliveryOutcome::DesktopFailed,
                        detail: Some(reason.clone()),
                    });
                }
            }
        }
    }

    // System OS notification when DesktopNotificationStyle::System is active or
    // when the desktop popup window failed to display.
    if !desktop.is_empty() && !delivered {
        let fallback: Vec<ClientNotification> = desktop
            .iter()
            .filter(|item| {
                is_current(item)
                    && delivery_for(item.kind, prefs).desktop
                    && (!hooks.window_focused || prefs.notify_when_focused)
            })
            .cloned()
            .collect();
        for item in fallback {
            let title = notification_title(&item);
            let body = strip_html_tags(&notification_body(&item));
            if (hooks.send_system)(&title, &body) {
                (hooks.report)(DeliveryResult {
                    id: item.id,
                    outcome: DeliveryOutcome::System,
                    detail: None,
                });
            } else {
                (hooks.report)(DeliveryResult {
                    id: item.id,
                    outcome: DeliveryOutcome::PermissionDenied,
                    detail: None,
                });
            }
        }
    }

    // If popup style failed, fall back to in-client toasts so the notification
    // is still visible inside the client.
    if popup_style && !delivered && !desktop.is_empty() {
        let fallback_inside: Vec<ClientNotification> = desktop
            .into_iter()
            .filter(|item| is_current(item) && delivery_for(item.kind, prefs).popup)
            .collect();
        if !fallback_inside.is_empty() {
            for item in &fallback_inside {
                (hooks.report)(DeliveryResult {
                    id: item.id.clone(),
                    outcome: DeliveryOutcome::Client,
                    detail: None,
                });
            }
            (hooks.show_inside)(fallback_inside);
        }
    }
}

/// Default artwork resolver for live notifications.
pub fn default_artwork(item: &ClientNotification, state: &AppState) -> Option<NotificationArtwork> {
    notification_artwork(item, state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::state::NotificationDelivery;

    #[test]
    fn per_event_delivery_respects_draft_opt_in_and_global_switches() {
        let mut prefs = NotificationPreferences {
            draft_turn: false,
            ..Default::default()
        };
        prefs.delivery.insert(
            NotificationKind::DraftTurn,
            NotificationDelivery {
                sound: Some(true),
                popup: Some(true),
                desktop: Some(true),
            },
        );
        assert_eq!(
            delivery_for(NotificationKind::DraftTurn, &prefs),
            Delivery {
                sound: false,
                popup: false,
                desktop: false
            }
        );

        prefs.draft_turn = true;
        assert_eq!(
            delivery_for(NotificationKind::DraftTurn, &prefs),
            Delivery {
                sound: true,
                popup: true,
                desktop: true
            }
        );

        let default_prefs = NotificationPreferences::default();
        assert!(delivery_for(NotificationKind::MatchFound, &default_prefs).desktop);
        assert!(!delivery_for(NotificationKind::FriendOnline, &default_prefs).desktop);

        let mut global_off = NotificationPreferences {
            sound: false,
            popup: false,
            desktop: false,
            ..Default::default()
        };
        global_off.delivery.insert(
            NotificationKind::MatchFound,
            NotificationDelivery {
                sound: Some(true),
                popup: Some(true),
                desktop: Some(true),
            },
        );
        assert_eq!(
            delivery_for(NotificationKind::MatchFound, &global_off),
            Delivery {
                sound: false,
                popup: false,
                desktop: false
            }
        );
    }

    #[test]
    fn deliver_routes_background_to_desktop_and_falls_back_on_popup_failure() {
        let mut state = AppState::default();
        state.settings.notifications.sound = false;
        let item = ClientNotification {
            id: "m1".into(),
            kind: NotificationKind::MatchFound,
            title: "Match found".into(),
            body: "Ready".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            read: false,
            action: None,
            text: None,
        };
        state.notifications.items.push(item.clone());

        let mut flashed = false;
        let mut inside_count = 0;
        let mut system_count = 0;
        let mut results = Vec::new();

        deliver_notifications(
            vec![item.clone()],
            &state,
            &mut DeliveryHooks {
                window_focused: false,
                game_focused: false,
                preview: false,
                artwork: &default_artwork,
                flash_taskbar: &mut || flashed = true,
                show_inside: &mut |cards| inside_count += cards.len(),
                show_desktop_popup: &mut |_, _| Err("unavailable".into()),
                send_system: &mut |_, _| {
                    system_count += 1;
                    true
                },
                report: &mut |r| results.push(r.outcome),
            },
        );

        assert!(flashed);
        assert_eq!(system_count, 1);
        assert_eq!(inside_count, 1);
        assert_eq!(
            results,
            vec![
                DeliveryOutcome::DesktopFailed,
                DeliveryOutcome::System,
                DeliveryOutcome::Client,
            ]
        );
    }
}
