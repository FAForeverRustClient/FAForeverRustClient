//! Native GPUI notifications: center bell and history popover, timed in-client
//! toasts, non-activating desktop popup window, sound synthesis/playback,
//! taskbar flashing, game preview dialog, and Settings preview/delivery test.
//!
//! Ports `ui/src/features/notifications/` and `src-tauri/src/notification_popup.rs`
//! against `faf_domain::state::notifications`.

pub mod cards;
pub mod delivery;
pub mod game_dialog;
pub mod gate;
pub mod platform;
pub mod popup;
pub mod presentation;
pub mod samples;
pub mod sound;
pub mod test_dialog;
pub mod text;

use gpui_kit::component::scroll::ScrollableElement;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use faf_domain::state::{
    ChatCommand, ClientNotification, ClientUpdateCommand, ClientUpdateStatus, EventsCommand,
    LiveReplayTrackingAction, LobbyCommand, NavCommand, NotificationAction, NotificationCommand,
    NotificationKind, PlayMode, ReplayCommand, ReviewsCommand, SettingsSection, Tab,
};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_count};
use crate::theme::{icon, tokens, Tokens};

use cards::{recovery_details_text, render_notification_card, CardHandlers, CardRenderOptions};
use delivery::{
    admit_notifications, deliver_notifications, delivery_for, is_urgent, DeliveryHooks,
    DeliveryResult,
};
use gate::{expired_notifications, next_expiry, now_epoch_ms, RepeatCooldown};
use popup::{is_preview, CardTimerState, PopupCard, PopupInteraction, PopupQueue, PopupWindowHost};
use presentation::{notification_artwork, NotificationArtwork};
use text::is_safe_https_url;

/// Global handle to the shell's [`NotificationCenter`] so the Settings test
/// dialog can trigger and observe preview desktop popups through one host.
pub struct NotificationsGlobal {
    pub center: WeakEntity<NotificationCenter>,
}

impl Global for NotificationsGlobal {}

type PreviewListener = Rc<dyn Fn(String, PopupInteraction, &mut App)>;

/// Owns the notification bell state, in-client toast stack, delivery pipeline,
/// history auto-expiry timer, and desktop popup window host.
pub struct NotificationCenter {
    core: Entity<Core>,
    main_window: AnyWindowHandle,
    /// The rail's width, which the history panel and left-hand toasts sit
    /// beside; set by the shell as the rail is resized.
    rail_width: f32,
    bell_focus: FocusHandle,
    open: bool,
    /// Unread ids at the moment the bell opened; kept highlighted while open
    /// even though `MarkReadMany` clears the unread badge immediately.
    fresh: HashSet<String>,
    /// Notification ids already seen by the live arrival loop.
    processed: HashSet<String>,
    cooldown: RepeatCooldown,
    /// Ordered ids of in-client toasts (at most 3 visible, extras wait in order).
    toast_ids: Vec<String>,
    /// Per-visible-toast pause-on-hover countdown timers.
    toast_timers: HashMap<String, CardTimerState>,
    /// History id whose recovery "Copy details" button was most recently clicked.
    copied_id: Option<String>,
    copied_reset_task: Option<Task<()>>,
    /// One timer armed for the next history auto-expiry deadline.
    expiry_task: Option<Task<()>>,
    /// Desktop popup queue and window host.
    popup_queue: PopupQueue,
    popup_host: PopupWindowHost,
    next_preview_listener_id: u64,
    preview_listeners: HashMap<u64, PreviewListener>,
    /// Cached bell badge counts (`unread`, `has_error`, `has_warning`) so
    /// `render_bell` avoids locking `Core` on every frame.
    bell_summary: (usize, bool, bool),
    _subscription: Subscription,
}

impl NotificationCenter {
    /// Create the notification center and start live delivery from `Shell::new`.
    pub fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let main_window = window.window_handle();
        let weak_self = cx.entity().downgrade();
        let popup_host = PopupWindowHost::new(Rc::new(move |id, interaction, cx| {
            let _ = weak_self.update(cx, |this, cx| {
                this.on_popup_interaction(id, interaction, cx);
            });
        }));

        // Register globally so Settings -> Notifications test dialog can use the
        // same popup host and main-window focus/flash helpers.
        cx.set_global(NotificationsGlobal {
            center: cx.entity().downgrade(),
        });

        let subscription = cx.subscribe_in(
            &core,
            window,
            |this, _, event: &StateChanged, window, cx| {
                if event.touches(Slice::Notifications) || event.touches(Slice::Settings) {
                    this.on_state_changed(window, cx);
                }
            },
        );

        let mut center = Self {
            core,
            main_window,
            rail_width: 184.0,
            bell_focus: cx.focus_handle(),
            open: false,
            fresh: HashSet::new(),
            processed: HashSet::new(),
            cooldown: RepeatCooldown::default(),
            toast_ids: Vec::new(),
            toast_timers: HashMap::new(),
            copied_id: None,
            copied_reset_task: None,
            expiry_task: None,
            popup_queue: PopupQueue::default(),
            popup_host,
            next_preview_listener_id: 1,
            preview_listeners: HashMap::new(),
            bell_summary: (0, false, false),
            _subscription: subscription,
        };
        center.on_state_changed(window, cx);
        center
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Set by the shell when the rail changes width.
    pub fn set_rail_width(&mut self, width: f32, cx: &mut Context<Self>) {
        if self.rail_width != width {
            self.rail_width = width;
            cx.notify();
        }
    }

    pub fn close_panel(
        &mut self,
        restore_focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.open {
            return;
        }
        self.open = false;
        if restore_focus {
            self.bell_focus.focus(window, cx);
        }
        cx.notify();
    }

    pub fn toggle_panel(&mut self, cx: &mut Context<Self>) {
        if self.open {
            self.open = false;
            cx.notify();
            return;
        }
        let unread_ids: Vec<String> = self.core.read(cx).read(|state| {
            state
                .notifications
                .items
                .iter()
                .filter(|item| !item.read)
                .map(|item| item.id.clone())
                .collect()
        });
        self.fresh = unread_ids.iter().cloned().collect();
        if !unread_ids.is_empty() {
            self.core
                .read(cx)
                .dispatch(NotificationCommand::MarkReadMany { ids: unread_ids });
        }
        self.open = true;
        cx.notify();
    }

    pub fn main_window(&self) -> AnyWindowHandle {
        self.main_window
    }

    pub fn is_main_window_focused(&self, cx: &mut App) -> bool {
        self.main_window
            .update(cx, |_, window, _| window.is_window_active())
            .unwrap_or(false)
    }

    pub fn register_preview_listener(&mut self, listener: PreviewListener) -> u64 {
        let id = self.next_preview_listener_id;
        self.next_preview_listener_id = self.next_preview_listener_id.wrapping_add(1);
        self.preview_listeners.insert(id, listener);
        id
    }

    pub fn unregister_preview_listener(&mut self, id: u64) {
        self.preview_listeners.remove(&id);
    }

    /// Show preview cards in the desktop popup window (used by the Settings
    /// test dialog).
    pub fn show_preview_popup(
        &mut self,
        cards: Vec<PopupCard>,
        hold: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let dismiss = t("notifications.popup.dismiss");
        let (admitted, monitor, position) = self.core.read(cx).read(|state| {
            let admitted = self.popup_queue.admit(
                &state.settings.notifications,
                &state.notifications,
                cards,
                true,
                hold,
                dismiss,
            );
            let prefs = &state.settings.notifications;
            (
                admitted,
                prefs.desktop_monitor.clone(),
                prefs.desktop_position,
            )
        });
        if admitted? {
            self.popup_host.sync(
                self.popup_queue.visible.clone(),
                monitor.as_deref(),
                position,
                cx,
            )?;
        }
        Ok(())
    }

    /// Expire one preview card owned by the Settings test dialog.
    pub fn expire_preview_popup(&mut self, id: &str, cx: &mut Context<Self>) {
        if !is_preview(id) {
            return;
        }
        if self.popup_queue.remove(id) {
            let prefs = self
                .core
                .read(cx)
                .read(|s| s.settings.notifications.clone());
            let _ = self.popup_host.sync(
                self.popup_queue.visible.clone(),
                prefs.desktop_monitor.as_deref(),
                prefs.desktop_position,
                cx,
            );
        }
    }

    fn on_state_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let window_focused = window.is_window_active();
        let mut mark_read_ids: Vec<String> = Vec::new();
        let mut skip_logs: Vec<(String, Option<NotificationKind>, DeliveryResult)> = Vec::new();

        // Phase 1: read-only reconcile, bell summary, and arrival admission under
        // `Core::read` without cloning `AppState`.
        let (
            reconcile_batch,
            desktop_monitor,
            desktop_position,
            flash_taskbar_pref,
            notify_when_focused,
            toast_duration_seconds,
            history_lifetime_seconds,
            expiry_items,
            announcing,
            arrived_kinds,
        ) = self.core.read(cx).read(|state| {
            let prefs = &state.settings.notifications;

            // Bell badge summary (cached so `render_bell` does not lock `Core` every frame).
            let mut unread = 0usize;
            let mut has_error = false;
            let mut has_warning = false;
            for item in &state.notifications.items {
                if !item.read {
                    unread += 1;
                    if item.kind == NotificationKind::Error {
                        has_error = true;
                    } else if matches!(
                        item.kind,
                        NotificationKind::ServerWarning | NotificationKind::GameCacheAlert
                    ) {
                        has_warning = true;
                    }
                }
            }
            self.bell_summary = (unread, has_error, has_warning);

            // 1. Reconcile visible/pending in-client toasts with settings & read state.
            if !prefs.enabled || !prefs.popup {
                self.toast_ids.clear();
                self.toast_timers.clear();
            } else {
                let valid_toast_ids: HashSet<&str> = state
                    .notifications
                    .items
                    .iter()
                    .filter(|item| !item.read && delivery_for(item.kind, prefs).popup)
                    .map(|item| item.id.as_str())
                    .collect();
                self.toast_ids
                    .retain(|id| valid_toast_ids.contains(id.as_str()));
            }

            // 2. Reconcile desktop popup queue with read/dismiss/clear and preferences.
            let reconcile_batch = self.popup_queue.reconcile(state);

            // 3. Detect newly arrived unread notifications.
            let current_ids: HashSet<&str> = state
                .notifications
                .items
                .iter()
                .map(|item| item.id.as_str())
                .collect();
            self.processed
                .retain(|id| current_ids.contains(id.as_str()));

            let arrived: Vec<ClientNotification> = state
                .notifications
                .items
                .iter()
                .filter(|item| !item.read && !self.processed.contains(&item.id))
                .cloned()
                .collect();

            let mut arrived_kinds = HashMap::new();
            let announcing = if !arrived.is_empty() {
                for item in &arrived {
                    self.processed.insert(item.id.clone());
                    arrived_kinds.insert(item.id.clone(), item.kind);
                }
                admit_notifications(
                    arrived,
                    state,
                    &mut self.cooldown,
                    window_focused,
                    |id| mark_read_ids.push(id.to_string()),
                    |result| {
                        if result.outcome.is_unannounced() {
                            let kind = arrived_kinds.get(&result.id).copied();
                            skip_logs.push((result.id.clone(), kind, result));
                        }
                    },
                )
            } else {
                Vec::new()
            };

            let expiry_items =
                if prefs.history_lifetime_seconds > 0 && !state.notifications.items.is_empty() {
                    state.notifications.items.clone()
                } else {
                    Vec::new()
                };

            (
                reconcile_batch,
                prefs.desktop_monitor.clone(),
                prefs.desktop_position,
                prefs.flash_taskbar,
                prefs.notify_when_focused,
                prefs.toast_duration_seconds,
                prefs.history_lifetime_seconds,
                expiry_items,
                announcing,
                arrived_kinds,
            )
        });

        for id in mark_read_ids {
            self.core
                .read(cx)
                .dispatch(NotificationCommand::MarkRead { id });
        }

        if reconcile_batch.is_some() {
            let monitor = desktop_monitor.clone();
            let weak = cx.entity().downgrade();
            cx.defer(move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    let _ = this.popup_host.sync(
                        this.popup_queue.visible.clone(),
                        monitor.as_deref(),
                        desktop_position,
                        cx,
                    );
                });
            });
        }

        if !announcing.is_empty() {
            // A filled lobby is held back while the game is in front, and
            // flashes the game's own taskbar entry otherwise
            // (`deliverNotifications.ts`, `game_notification_attention`).
            let game_focused = announcing
                .iter()
                .any(|item| item.kind == NotificationKind::GameFull)
                && {
                    let core = self.core.read(cx);
                    let focused = core.game_is_focused();
                    if !focused && flash_taskbar_pref {
                        core.request_game_attention();
                    }
                    focused
                };

            let mut inside_to_add: Vec<ClientNotification> = Vec::new();
            let mut popup_cards_to_show: Option<Vec<PopupCard>> = None;
            let mut should_flash = false;

            // Keep the OS calls outside the state lock. Only desktop popups
            // need artwork, and the rest of the client can be arbitrarily large.
            let (prefs, notifications, artwork) = self.core.read(cx).read(|state| {
                let prefs = &state.settings.notifications;
                let mut artwork = HashMap::new();
                if prefs.desktop_style == faf_domain::state::DesktopNotificationStyle::Popup
                    && (!window_focused || prefs.notify_when_focused)
                {
                    for item in &announcing {
                        if delivery_for(item.kind, prefs).desktop {
                            if let Some(art) = notification_artwork(item, state) {
                                artwork.insert(item.id.clone(), art);
                            }
                        }
                    }
                }
                (prefs.clone(), state.notifications.clone(), artwork)
            });
            deliver_notifications(
                announcing,
                &prefs,
                &notifications,
                &mut DeliveryHooks {
                    window_focused,
                    game_focused,
                    preview: false,
                    artwork: &|item| artwork.get(&item.id).cloned(),
                    flash_taskbar: &mut || should_flash = true,
                    show_inside: &mut |cards| inside_to_add.extend(cards),
                    show_desktop_popup: &mut |cards, _preview| {
                        popup_cards_to_show = Some(cards);
                        Ok(())
                    },
                    send_system: &mut |title, body| platform::send_system_notification(title, body),
                    report: &mut |result| {
                        if result.outcome.is_unannounced() {
                            let kind = arrived_kinds.get(&result.id).copied();
                            skip_logs.push((result.id.clone(), kind, result));
                        }
                    },
                },
            );
            let popup_admit = popup_cards_to_show.as_ref().map(|cards| {
                self.popup_queue.admit(
                    &prefs,
                    &notifications,
                    cards.clone(),
                    false,
                    false,
                    t("notifications.popup.dismiss"),
                )
            });

            if should_flash {
                platform::flash_taskbar(window);
            }

            if let (Some(cards), Some(admitted)) = (popup_cards_to_show, popup_admit) {
                match admitted {
                    Ok(true) => {
                        // Defer `PopupWindowHost::sync` past `main_window`'s
                        // subscription callback so creating/updating the popup
                        // HWND cannot synchronously re-enter a borrowed `App`.
                        let monitor = desktop_monitor.clone();
                        let weak = cx.entity().downgrade();
                        cx.defer(move |cx| {
                            let _ = weak.update(cx, |this, cx| {
                                if let Err(reason) = this.popup_host.sync(
                                    this.popup_queue.visible.clone(),
                                    monitor.as_deref(),
                                    desktop_position,
                                    cx,
                                ) {
                                    tracing::warn!(%reason, "desktop popup failed; falling back to system/in-client");
                                    let fallback_items: Vec<ClientNotification> = cards
                                        .iter()
                                        .filter_map(|card| {
                                            notifications
                                                .items
                                                .iter()
                                                .find(|i| i.id == card.id && !i.read)
                                                .filter(|item| {
                                                    delivery_for(item.kind, &prefs).popup
                                                })
                                                .cloned()
                                        })
                                        .collect();
                                    for card in &cards {
                                        this.popup_queue.remove(&card.id);
                                        if !window_focused || notify_when_focused {
                                            let _ = platform::send_system_notification(
                                                &card.title,
                                                &card.body,
                                            );
                                        }
                                    }
                                    if !fallback_items.is_empty() {
                                        this.push_in_client_toasts(fallback_items);
                                        this.sync_toast_timers(toast_duration_seconds, cx);
                                        cx.notify();
                                    }
                                }
                            });
                        });
                    }
                    Ok(false) => {}
                    Err(reason) => {
                        tracing::warn!(%reason, "desktop popup failed; falling back to system/in-client");
                        let fallback_items: Vec<ClientNotification> = cards
                            .iter()
                            .filter_map(|card| {
                                notifications
                                    .items
                                    .iter()
                                    .find(|i| i.id == card.id && !i.read)
                                    .filter(|item| delivery_for(item.kind, &prefs).popup)
                                    .cloned()
                            })
                            .collect();
                        for card in &cards {
                            self.popup_queue.remove(&card.id);
                            if !window_focused || notify_when_focused {
                                let _ = platform::send_system_notification(&card.title, &card.body);
                            }
                        }
                        inside_to_add.extend(fallback_items);
                    }
                }
            }

            if !inside_to_add.is_empty() {
                self.push_in_client_toasts(inside_to_add);
            }
        }

        for (id, kind, result) in skip_logs {
            tracing::info!(
                %id,
                ?kind,
                outcome = ?result.outcome,
                detail = result.detail.as_deref().unwrap_or(""),
                "notification skipped"
            );
        }

        // 4. Sync timers for the currently visible top-3 in-client toasts.
        self.sync_toast_timers(toast_duration_seconds, cx);

        // 5. Enforce history auto-expiry (#644).
        self.schedule_history_expiry(&expiry_items, history_lifetime_seconds, cx);

        cx.notify();
    }

    fn push_in_client_toasts(&mut self, inside: Vec<ClientNotification>) {
        let immediate: Vec<String> = inside
            .iter()
            .filter(|item| is_urgent(item.kind))
            .map(|item| item.id.clone())
            .collect();
        let all_new: Vec<String> = inside.into_iter().map(|item| item.id).collect();
        let mut combined: Vec<String> =
            Vec::with_capacity(immediate.len() + self.toast_ids.len() + all_new.len());
        for id in immediate
            .into_iter()
            .chain(self.toast_ids.drain(..))
            .chain(all_new)
        {
            if !combined.contains(&id) {
                combined.push(id);
            }
        }
        self.toast_ids = combined;
    }

    fn sync_toast_timers(&mut self, duration_seconds: u16, cx: &mut Context<Self>) {
        // Only the top 3 visible toasts run timers; queued toasts receive their
        // full duration once promoted into a visible slot.
        let visible_ids: Vec<String> = self.toast_ids.iter().take(3).cloned().collect();
        self.toast_timers.retain(|id, _| visible_ids.contains(id));
        for id in visible_ids {
            let needs_reset = match self.toast_timers.get(&id) {
                None => true,
                Some(timer) => timer.duration_seconds != duration_seconds,
            };
            if needs_reset {
                let hovered = self.toast_timers.get(&id).is_some_and(|t| t.hovered);
                let mut timer = CardTimerState::new(duration_seconds, false);
                timer.hovered = hovered;
                self.toast_timers.insert(id.clone(), timer);
                self.arm_toast_timer(&id, cx);
            }
        }
    }

    fn arm_toast_timer(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(timer) = self.toast_timers.get_mut(id) else {
            return;
        };
        if timer.duration_seconds == 0 || timer.hovered || timer.task.is_some() {
            return;
        }
        let remaining = timer.remaining;
        timer.started = Some(Instant::now());
        let toast_id = id.to_string();
        timer.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(remaining).await;
            let _ = this.update(cx, |center, cx| {
                center.auto_dismiss_toast(&toast_id, cx);
            });
        }));
    }

    fn set_toast_hovered(&mut self, id: &str, hovered: bool, cx: &mut Context<Self>) {
        if let Some(timer) = self.toast_timers.get_mut(id) {
            if timer.hovered == hovered {
                return;
            }
            timer.hovered = hovered;
            if hovered {
                timer.pause();
            } else {
                self.arm_toast_timer(id, cx);
            }
        }
    }

    fn hide_toast(&mut self, id: &str, cx: &mut Context<Self>) {
        self.toast_ids.retain(|candidate| candidate != id);
        self.toast_timers.remove(id);
        let duration_seconds = self
            .core
            .read(cx)
            .read(|s| s.settings.notifications.toast_duration_seconds);
        self.sync_toast_timers(duration_seconds, cx);
        cx.notify();
    }

    fn auto_dismiss_toast(&mut self, id: &str, cx: &mut Context<Self>) {
        self.hide_toast(id, cx);
        // Mark read only while the window has focus: a toast that expired in
        // the background stays unread so the bell still counts it (#455).
        if self.is_main_window_focused(cx) {
            self.core
                .read(cx)
                .dispatch(NotificationCommand::MarkRead { id: id.to_string() });
        }
    }

    fn dismiss_notification(&mut self, id: &str, cx: &mut Context<Self>) {
        self.hide_toast(id, cx);
        self.core
            .read(cx)
            .dispatch(NotificationCommand::Dismiss { id: id.to_string() });
    }

    fn clear_all(&mut self, cx: &mut Context<Self>) {
        self.toast_ids.clear();
        self.toast_timers.clear();
        self.core.read(cx).dispatch(NotificationCommand::Clear);
        cx.notify();
    }

    fn schedule_history_expiry(
        &mut self,
        items: &[ClientNotification],
        lifetime_seconds: u32,
        cx: &mut Context<Self>,
    ) {
        self.expiry_task = None;
        if lifetime_seconds == 0 || items.is_empty() {
            return;
        }
        let now = now_epoch_ms();
        let expired = expired_notifications(items, lifetime_seconds, now);
        if !expired.is_empty() {
            for id in &expired {
                self.toast_ids.retain(|c| c != id);
                self.toast_timers.remove(id);
                self.core
                    .read(cx)
                    .dispatch(NotificationCommand::Dismiss { id: id.clone() });
            }
        }
        let remaining: Vec<ClientNotification> = items
            .iter()
            .filter(|i| !expired.contains(&i.id))
            .cloned()
            .collect();
        let Some(due) = next_expiry(&remaining, lifetime_seconds) else {
            return;
        };
        let wait_ms = due.saturating_sub(now_epoch_ms()).max(0) as u64 + 50;
        self.expiry_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(wait_ms))
                .await;
            let _ = this.update(cx, |center, cx| {
                let (items, lifetime) = center.core.read(cx).read(|s| {
                    (
                        s.notifications.items.clone(),
                        s.settings.notifications.history_lifetime_seconds,
                    )
                });
                center.schedule_history_expiry(&items, lifetime, cx);
            });
        }));
    }

    fn on_popup_interaction(
        &mut self,
        id: String,
        interaction: PopupInteraction,
        cx: &mut Context<Self>,
    ) {
        let preview = is_preview(&id);
        let prefs = self
            .core
            .read(cx)
            .read(|s| s.settings.notifications.clone());

        if preview {
            self.popup_queue.remove(&id);
            let _ = self.popup_host.sync(
                self.popup_queue.visible.clone(),
                prefs.desktop_monitor.as_deref(),
                prefs.desktop_position,
                cx,
            );
            let listeners: Vec<PreviewListener> =
                self.preview_listeners.values().cloned().collect();
            for listener in listeners {
                listener(id.clone(), interaction, cx);
            }
            return;
        }

        let item = self
            .core
            .read(cx)
            .read(|s| s.notifications.items.iter().find(|n| n.id == id).cloned());

        match (interaction, item) {
            (PopupInteraction::Activate, Some(item)) => {
                self.popup_queue.remove(&id);
                let _ = self.popup_host.sync(
                    self.popup_queue.visible.clone(),
                    prefs.desktop_monitor.as_deref(),
                    prefs.desktop_position,
                    cx,
                );
                self.hide_toast(&id, cx);
                let is_focus_game = matches!(item.action, Some(NotificationAction::FocusGame));
                if !is_focus_game {
                    crate::exit::restore(cx);
                }
                let main_window = self.main_window;
                let core = self.core.clone();
                let item_id = item.id.clone();
                let res = main_window.update(cx, |_, window, cx| {
                    if !is_focus_game {
                        window.activate_window();
                    }
                    run_action(&core, &item, window, cx)
                });
                if let Ok(Err(msg)) = res {
                    self.popup_host.set_card_failure(item_id, msg, cx);
                }
            }
            // Leaves the client where it is: what confirms this is a
            // notification itself.
            (PopupInteraction::Mute, _) => {
                self.popup_queue.remove(&id);
                let _ = self.popup_host.sync(
                    self.popup_queue.visible.clone(),
                    prefs.desktop_monitor.as_deref(),
                    prefs.desktop_position,
                    cx,
                );
                self.core
                    .read(cx)
                    .dispatch(NotificationCommand::MuteQueueOpponent);
            }
            (PopupInteraction::Dismiss, _) => {
                // Dismissing a desktop popup marks it read without deleting it
                // from the bell history.
                self.popup_queue.remove(&id);
                let _ = self.popup_host.sync(
                    self.popup_queue.visible.clone(),
                    prefs.desktop_monitor.as_deref(),
                    prefs.desktop_position,
                    cx,
                );
                self.core
                    .read(cx)
                    .dispatch(NotificationCommand::MarkRead { id });
            }
            (PopupInteraction::Expire, _) | (PopupInteraction::Activate, None) => {
                self.popup_queue.remove(&id);
                let _ = self.popup_host.sync(
                    self.popup_queue.visible.clone(),
                    prefs.desktop_monitor.as_deref(),
                    prefs.desktop_position,
                    cx,
                );
            }
        }
    }

    fn handle_in_client_action(
        &mut self,
        item: ClientNotification,
        from_history: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hide_toast(&item.id, cx);
        if item.action.is_some() && self.open {
            self.open = false;
            if from_history {
                self.bell_focus.focus(window, cx);
            }
        }
        let _ = run_action(&self.core, &item, window, cx);
        cx.notify();
    }

    fn copy_error_details(&mut self, item: &ClientNotification, cx: &mut Context<Self>) {
        let text = recovery_details_text(item);
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied_id = Some(item.id.clone());
        let id = item.id.clone();
        self.copied_reset_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, |center, cx| {
                if center.copied_id.as_deref() == Some(&id) {
                    center.copied_id = None;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    /// Render the bell trigger button for the navigation rail footer.
    pub fn render_bell(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let (unread, has_error, has_warning) = self.bell_summary;

        let label = if unread > 0 {
            t_count("notifications.unread", unread as i64)
        } else {
            t("notifications.title")
        };
        let badge_text = if unread > 99 {
            "99+".to_string()
        } else {
            unread.to_string()
        };
        let keyboard = window.last_input_was_keyboard();
        let ring = keyboard && self.bell_focus.is_focused(window);

        let weak_a11y = cx.entity().downgrade();
        let bell_btn = base::Button::new("notification-bell")
            .track_focus(&self.bell_focus)
            .accessibility_label(label)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_panel(cx)))
            .on_a11y_action(
                AccessibleAction::Click,
                move |_: Option<&accesskit::ActionData>, _: &mut Window, cx: &mut App| {
                    let _ = weak_a11y.update(cx, |this, cx| this.toggle_panel(cx));
                },
            )
            // A 30 px icon button beside the profile, as `.notification-bell`.
            .relative()
            .flex_row()
            .items_center()
            .justify_center()
            .size(px(30.))
            .rounded(colors.radius("md"))
            .border_1()
            .border_color(gpui_kit::transparent_black())
            .cursor_pointer()
            .text_color(if self.open { colors.text } else { colors.muted })
            .when(self.open, |b| {
                b.bg(colors.surface_hover).border_color(colors.border)
            })
            .hover(|b| {
                b.bg(colors.surface_hover)
                    .border_color(colors.border)
                    .text_color(colors.text)
            })
            .child(icon("bell").size(px(16.)))
            .when(unread > 0, |b| {
                let (bg, fg, border) = if has_error {
                    (
                        colors.surface,
                        colors.color("error-text"),
                        Some(colors.error),
                    )
                } else if has_warning {
                    (colors.surface, colors.color("warn-text"), Some(colors.warn))
                } else {
                    (colors.accent, colors.accent_contrast, None)
                };
                b.child(
                    div()
                        .absolute()
                        .top(px(-3.))
                        .right(px(-4.))
                        .min_w(px(16.))
                        .h(px(16.))
                        .px(px(4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(colors.radius("pill"))
                        .bg(bg)
                        .text_color(fg)
                        .when_some(border, |d, color| d.border_1().border_color(color))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .child(badge_text),
                )
            })
            .when(ring, |entry| {
                entry.child(
                    div()
                        .absolute()
                        .top(px(-4.))
                        .bottom(px(-4.))
                        .left(px(-4.))
                        .right(px(-4.))
                        .rounded(colors.radius("md") + px(4.))
                        .border_2()
                        .border_color(colors.accent),
                )
            });

        div().flex_none().child(bell_btn)
    }

    /// Render the floating notification history panel when open.
    pub fn render_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.open {
            return None;
        }
        let colors = tokens(cx).clone();
        let (items, use_24_hour, artworks) = self.core.read(cx).read(|state| {
            let items = state.notifications.items.clone();
            let artworks: Vec<Option<NotificationArtwork>> = items
                .iter()
                .map(|item| notification_artwork(item, state))
                .collect();
            (items, state.settings.chat.use_24_hour_time, artworks)
        });

        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .min_h(px(42.))
            .px(px(14.))
            .border_b_1()
            .border_color(colors.border)
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.text)
                    .child(t("notifications.title")),
            )
            .when(!items.is_empty(), |row| {
                row.child(
                    base::Button::new("notification-clear-all")
                        .px(colors.space(2))
                        .py(colors.space(1))
                        .rounded(colors.radius("sm"))
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .cursor_pointer()
                        .hover(|button| button.bg(colors.surface_hover).text_color(colors.text))
                        .accessibility_label(t("notifications.clearAll"))
                        .child(t("notifications.clearAll"))
                        .on_click(cx.listener(|this, _, _, cx| this.clear_all(cx))),
                )
            });

        let list_max_h = (window.viewport_size().height - px(120.)).clamp(px(120.), px(510.));
        let mut list = div()
            .id("notification-history-list")
            .flex()
            .flex_col()
            .min_h_0()
            .max_h(list_max_h)
            .overflow_y_scrollbar();

        if items.is_empty() {
            list = list.child(
                div()
                    .px(colors.space(3))
                    .py(px(30.))
                    .text_center()
                    .text_size(colors.font_size)
                    .line_height(relative(1.45))
                    .text_color(colors.muted)
                    .child(t("notifications.empty")),
            );
        } else {
            let count = items.len();
            for (ix, (item, artwork)) in items.into_iter().zip(artworks).enumerate() {
                let is_fresh = self.fresh.contains(&item.id);
                let show_unread_dot = is_fresh || !item.read;
                let dimmed_read = !show_unread_dot;
                let copied = self.copied_id.as_deref() == Some(&item.id);
                let item_act = item.clone();
                let item_copy = item.clone();
                let item_logs = item.clone();
                let id_dis = item.id.clone();
                let weak_a = cx.entity().downgrade();
                let weak_d = cx.entity().downgrade();
                let weak_c = cx.entity().downgrade();
                let card = render_notification_card(
                    ("notif-history", ix),
                    &item,
                    artwork.as_ref(),
                    &CardRenderOptions {
                        history: true,
                        show_unread_dot,
                        dimmed_read,
                        use_24_hour_time: use_24_hour,
                        copied_details: copied,
                        recovery_preview_only: false,
                    },
                    CardHandlers {
                        on_activate: Rc::new(move |window, cx| {
                            let _ = weak_a.update(cx, |center, cx| {
                                center.handle_in_client_action(item_act.clone(), true, window, cx);
                            });
                        }),
                        on_dismiss: Rc::new(move |_, cx| {
                            let _ = weak_d.update(cx, |center, cx| {
                                center.dismiss_notification(&id_dis, cx);
                            });
                        }),
                        on_mute: mute_queue_opponent(&self.core),
                        on_hover: None,
                        on_copy_details: Some(Rc::new(move |cx| {
                            let _ = weak_c.update(cx, |center, cx| {
                                center.copy_error_details(&item_copy, cx);
                            });
                        })),
                        on_open_logs: Some(Rc::new(move |_| {
                            if let Ok(dir) = log_folder_for(&item_logs) {
                                open_folder(&dir);
                            }
                        })),
                    },
                    &colors,
                );
                list = list.child(card.when(ix + 1 != count, |row| {
                    row.border_b_1().border_color(colors.border)
                }));
            }
        }

        // Transparent backdrop to dismiss on outside click, plus the panel itself.
        let panel = div()
            .id("notification-panel")
            .aria_label(t("notifications.title"))
            .absolute()
            .bottom(px(46.))
            .left(self.overlay_left(window))
            .w((window.viewport_size().width - px(80.)).clamp(px(0.), px(420.)))
            .max_h((window.viewport_size().height - px(70.)).clamp(px(0.), px(560.)))
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border_strong)
            .rounded(colors.radius("lg"))
            .shadow(colors.popover_shadow())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(header)
            .child(list);

        Some(
            div()
                .id("notification-panel-backdrop")
                .absolute()
                .inset_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.close_panel(false, window, cx);
                    }),
                )
                .child(panel)
                .into_any_element(),
        )
    }

    fn overlay_left(&self, window: &Window) -> Pixels {
        if window.viewport_size().width <= px(900.) {
            px(58.)
        } else {
            px(self.rail_width - 10.).max(px(12.))
        }
    }

    /// Render the floating in-client toast stack in the configured corner.
    pub fn render_toasts(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let visible_ids: Vec<String> = self.toast_ids.iter().take(3).cloned().collect();
        if visible_ids.is_empty() {
            return None;
        }
        let colors = tokens(cx).clone();
        let (position, entries) = self.core.read(cx).read(|state| {
            let entries: Vec<(ClientNotification, Option<NotificationArtwork>)> = visible_ids
                .iter()
                .filter_map(|id| {
                    let item = state.notifications.items.iter().find(|n| &n.id == id)?;
                    Some((item.clone(), notification_artwork(item, state)))
                })
                .collect();
            (state.settings.notifications.toast_position, entries)
        });
        if entries.is_empty() {
            return None;
        }

        let (mut container, anchor, point) = toast_stack(
            "notification-toasts",
            position,
            self.overlay_left(window),
            window,
            &colors,
        );
        container = match anchor {
            Anchor::TopLeft => container.absolute().top(point.y).left(point.x),
            Anchor::TopRight => container.absolute().top(point.y).right(colors.space(3)),
            Anchor::BottomLeft => container.absolute().bottom(px(46.)).left(point.x),
            Anchor::BottomRight => container.absolute().bottom(px(46.)).right(colors.space(3)),
            _ => unreachable!("toasts use window corners"),
        };

        for (item, artwork) in entries {
            let item_act = item.clone();
            let id_dis = item.id.clone();
            let id_hov = item.id.clone();
            let weak_a = cx.entity().downgrade();
            let weak_d = cx.entity().downgrade();
            let weak_h = cx.entity().downgrade();
            let toast_el_id = SharedString::from(format!("notif-toast-{}", item.id));
            container = container.child(render_notification_card(
                toast_el_id,
                &item,
                artwork.as_ref(),
                &CardRenderOptions {
                    history: false,
                    show_unread_dot: true,
                    dimmed_read: false,
                    use_24_hour_time: true,
                    copied_details: false,
                    recovery_preview_only: false,
                },
                CardHandlers {
                    on_activate: Rc::new(move |window, cx| {
                        let _ = weak_a.update(cx, |center, cx| {
                            center.handle_in_client_action(item_act.clone(), false, window, cx);
                        });
                    }),
                    on_dismiss: Rc::new(move |_, cx| {
                        let _ = weak_d.update(cx, |center, cx| {
                            center.dismiss_notification(&id_dis, cx);
                        });
                    }),
                    on_mute: mute_queue_opponent(&self.core),
                    on_hover: Some(Rc::new(move |hovered, cx| {
                        let _ = weak_h.update(cx, |center, cx| {
                            center.set_toast_hovered(&id_hov, hovered, cx);
                        });
                    })),
                    on_copy_details: None,
                    on_open_logs: None,
                },
                &colors,
            ));
        }

        Some(container.into_any_element())
    }
}

fn toast_stack(
    id: &'static str,
    position: faf_domain::state::ToastPosition,
    left: Pixels,
    window: &Window,
    colors: &Tokens,
) -> (Stateful<Div>, Anchor, Point<Pixels>) {
    use faf_domain::state::ToastPosition::*;

    let viewport = window.viewport_size();
    let right = viewport.width - colors.space(3);
    let top = colors.space(3);
    let bottom = viewport.height - px(46.);
    let (anchor, point) = match position {
        TopLeft => (Anchor::TopLeft, point(left, top)),
        TopRight => (Anchor::TopRight, point(right, top)),
        BottomLeft => (Anchor::BottomLeft, point(left, bottom)),
        BottomRight => (Anchor::BottomRight, point(right, bottom)),
    };
    let stack = div()
        .id(id)
        .w((viewport.width - px(80.)).clamp(px(0.), px(380.)))
        .flex()
        .gap(colors.space(2))
        .when(matches!(position, TopLeft | TopRight), |stack| {
            stack.flex_col()
        })
        .when(matches!(position, BottomLeft | BottomRight), |stack| {
            stack.flex_col_reverse()
        });
    (stack, anchor, point)
}

/// Map a `NotificationAction::OpenSettings { section }` name onto a
/// [`SettingsSection`], matching `sectionForNotification` in `settingsNavigation.ts`.
pub fn settings_section_for_notification(section: &str) -> Option<SettingsSection> {
    match section {
        "paths" | "folders" => Some(SettingsSection::Paths),
        "gameCache" | "cache" => Some(SettingsSection::Cache),
        "updates" => Some(SettingsSection::Updates),
        "general" => Some(SettingsSection::General),
        "appearance" => Some(SettingsSection::Appearance),
        "chat" => Some(SettingsSection::Chat),
        "notifications" => Some(SettingsSection::Notifications),
        "account" | "discord" => Some(SettingsSection::Account),
        "game" => Some(SettingsSection::Game),
        "connectivity" => Some(SettingsSection::Connectivity),
        "diagnostics" | "debugWindows" => Some(SettingsSection::Diagnostics),
        _ => None,
    }
}

/// "Don't tell me again" on a card about somebody else's search.
fn mute_queue_opponent(core: &Entity<Core>) -> cards::AppAction {
    let core = core.clone();
    Rc::new(move |cx| {
        core.read(cx)
            .dispatch(NotificationCommand::MuteQueueOpponent)
    })
}

/// Execute a notification's action and mark it read (except `AcceptPartyInvite`,
/// which the backend marks read upon admission).
fn run_action(
    core: &Entity<Core>,
    item: &ClientNotification,
    window: &mut Window,
    cx: &mut App,
) -> Result<(), String> {
    if let Some(action) = &item.action {
        match action {
            NotificationAction::OpenChat { channel } => {
                core.read(cx)
                    .dispatch(NavCommand::Select { tab: Tab::Chat });
                core.read(cx).dispatch(ChatCommand::JoinChannel {
                    channel: channel.clone(),
                });
                core.read(cx).dispatch(ChatCommand::SelectChannel {
                    channel: channel.clone(),
                });
            }
            NotificationAction::OpenGame { game_id } => {
                game_dialog::open_game_dialog(core.clone(), *game_id, window, cx);
            }
            NotificationAction::OpenReview { target } => {
                core.read(cx).dispatch(ReviewsCommand::Open {
                    target: target.clone(),
                });
            }
            NotificationAction::FocusGame => {
                core.read(cx).focus_game()?;
            }
            NotificationAction::OpenMatchmaking | NotificationAction::StartSearch { .. } => {
                core.read(cx)
                    .dispatch(NavCommand::Select { tab: Tab::Play });
                core.read(cx).dispatch(LobbyCommand::SetPlayMode {
                    mode: PlayMode::Matchmaking,
                });
                // The Start button's own command, for this one queue: the
                // core prepares the game and the maps, and says so when it
                // cannot search.
                if let NotificationAction::StartSearch { queue_name } = action {
                    core.read(cx).dispatch(LobbyCommand::StartSearch {
                        queue_names: vec![queue_name.clone()],
                    });
                }
            }
            NotificationAction::OpenCustomGames => {
                core.read(cx)
                    .dispatch(NavCommand::Select { tab: Tab::Play });
                core.read(cx).dispatch(LobbyCommand::SetPlayMode {
                    mode: PlayMode::Custom,
                });
            }
            NotificationAction::AcceptPartyInvite { player_id } => {
                core.read(cx).dispatch(LobbyCommand::AcceptPartyInvite {
                    player_id: *player_id,
                    notification_id: Some(item.id.clone()),
                });
                return Ok(());
            }
            NotificationAction::WatchLive { target } => {
                core.read(cx)
                    .dispatch(NavCommand::Select { tab: Tab::Replays });
                core.read(cx)
                    .dispatch(ReplayCommand::WatchLive(target.clone()));
            }
            NotificationAction::WatchLiveWhenReady { target } => {
                core.read(cx).dispatch(ReplayCommand::TrackLive {
                    target: target.clone(),
                    action: LiveReplayTrackingAction::Watch,
                });
            }
            NotificationAction::OpenSettings { section } => {
                let target = section
                    .as_deref()
                    .and_then(settings_section_for_notification);
                open_settings(core, target, cx);
            }
            NotificationAction::OpenGameLog { file_name } => {
                open_game_log(core, file_name.clone(), window, cx);
            }
            NotificationAction::OpenEvent { occurrence_id } => {
                core.read(cx)
                    .dispatch(NavCommand::Select { tab: Tab::Events });
                core.read(cx).dispatch(EventsCommand::Select {
                    occurrence_id: Some(occurrence_id.clone()),
                });
            }
            NotificationAction::OpenTournamentDraft { tournament_id } => {
                // The Tournaments view follows the core's selection; opening
                // the draft's own section is not opened from here yet.
                let core = core.read(cx);
                core.dispatch(faf_domain::state::tourney::TourneyRead::Select {
                    tournament_id: tournament_id.clone(),
                });
                core.dispatch(NavCommand::Select {
                    tab: Tab::Tournaments,
                });
            }
            NotificationAction::OpenStream { url } => {
                if is_safe_https_url(url) {
                    cx.open_url(url.trim());
                }
            }
            NotificationAction::UpdateClient => {
                let ready = core.read(cx).read(|state| {
                    matches!(state.client_update.status, ClientUpdateStatus::Ready { .. })
                });
                if ready {
                    core.read(cx).dispatch(ClientUpdateCommand::Install);
                } else {
                    core.read(cx).dispatch(ClientUpdateCommand::Download);
                }
            }
        }
    }
    core.read(cx).dispatch(NotificationCommand::MarkRead {
        id: item.id.clone(),
    });
    Ok(())
}

fn open_settings(core: &Entity<Core>, section: Option<SettingsSection>, cx: &App) {
    let core = core.read(cx);
    core.dispatch(NavCommand::Select { tab: Tab::Settings });
    if let Some(section) = section {
        core.dispatch(NavCommand::SelectSettingsSection { section });
    }
}

/// Show a crashed game's log, with the known problems it holds above it. Only
/// the newest logs are kept, so a notice from the history can name one that is
/// gone: the page with those still there opens then.
fn open_game_log(core: &Entity<Core>, file_name: String, window: &mut Window, cx: &mut App) {
    let read =
        cx.background_spawn(async move { crate::views::settings::read_game_log(&file_name) });
    let core = core.clone();
    window
        .spawn(cx, async move |cx| {
            let preview = read.await;
            let _ = cx.update(|window, cx| match preview {
                Some(preview) => {
                    crate::views::settings::open_log_preview_dialog(preview, window, cx);
                }
                None => open_settings(&core, Some(SettingsSection::Diagnostics), cx),
            });
        })
        .detach();
}

/// The folder "Open logs" shows for an error: the game's logs when it is about
/// a crashed game, the client's own otherwise.
fn log_folder_for(item: &ClientNotification) -> Result<std::path::PathBuf, String> {
    match item.action {
        Some(NotificationAction::OpenGameLog { .. }) => faf_app::infra::game_logs::directory(),
        _ => crate::diagnostics::log_directory(),
    }
}

fn open_folder(path: &std::path::Path) {
    let _ = std::fs::create_dir_all(path);
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::rust_2021::test;

    #[test]
    fn maps_notification_settings_sections() {
        assert_eq!(
            settings_section_for_notification("gameCache"),
            Some(SettingsSection::Cache)
        );
        assert_eq!(
            settings_section_for_notification("updates"),
            Some(SettingsSection::Updates)
        );
        assert_eq!(
            settings_section_for_notification("notifications"),
            Some(SettingsSection::Notifications)
        );
        assert_eq!(settings_section_for_notification("unknown"), None);
    }

    #[test]
    fn all_notification_ui_keys_resolve_in_english() {
        let _guard = crate::i18n::lock_language();
        crate::i18n::set_language("en");
        for key in [
            "notifications.title",
            "notifications.clearAll",
            "notifications.empty",
            "notifications.unread",
            "notifications.dismiss",
            "notifications.openLogs",
            "notifications.copyDetails",
            "notifications.copiedDetails",
            "notifications.popup.dismiss",
            "notifications.action.acceptPartyInvite",
            "notifications.action.watchLive",
            "notifications.action.watchLiveWhenReady",
            "notifications.action.openStream",
            "notifications.action.focusGame",
            "notifications.action.openGame",
            "notifications.action.openReview",
            "notifications.action.updateClient",
            "notifications.action.openGameLog",
            "notifications.msg.gameCrashed.title",
            "notifications.msg.gameCrashed.body",
            "notifications.msg.gameCrashedSound.title",
            "notifications.msg.gameCrashedSound.body",
            "notifications.msg.gameCrashedMinimized.title",
            "notifications.msg.gameCrashedMinimized.body",
            "notifications.msg.gameCrashedLibrary.title",
            "notifications.msg.gameCrashedLibrary.body",
            "notifications.action.openDraft",
            "notifications.test.open",
            "notifications.test.title",
            "notifications.test.help",
            "notifications.test.mode",
            "notifications.test.appearance",
            "notifications.test.delivery",
            "notifications.test.event",
            "notifications.test.scenario",
            "notifications.test.scenario.normal",
            "notifications.test.scenario.burst",
            "notifications.test.scenario.long",
            "notifications.test.scenario.missingArt",
            "notifications.test.scenario.repeat",
            "notifications.test.delay",
            "notifications.test.now",
            "notifications.test.seconds",
            "notifications.test.hold",
            "notifications.test.replay",
            "notifications.test.sound",
            "notifications.test.showDesktop",
            "notifications.test.send",
            "notifications.test.countdown",
            "notifications.test.gallery",
            "notifications.test.surface.desktop",
            "notifications.test.surface.toast",
            "notifications.test.surface.history",
            "notifications.test.results",
            "notifications.test.reset",
            "notifications.test.waiting",
            "notifications.test.badge",
            "notifications.test.player",
            "notifications.test.game",
            "notifications.test.message",
            "notifications.test.eventReminder",
            "notifications.test.result.disabled",
            "notifications.test.result.eventDisabled",
            "notifications.test.result.inView",
            "notifications.test.result.cooldown",
            "notifications.test.result.channelsOff",
            "notifications.test.result.gameFocused",
            "notifications.test.result.soundMuted",
            "notifications.test.result.sound",
            "notifications.test.result.client",
            "notifications.test.result.desktop",
            "notifications.test.result.system",
            "notifications.test.result.permissionDenied",
            "notifications.test.result.desktopFailed",
            "notifications.test.result.focusSuppressed",
            "notifications.test.result.activated",
            "notifications.test.result.dismissed",
            "notifications.test.result.expired",
            "notifications.test.result.error",
            "settings.notifications.displayNumber",
            "settings.notifications.sound.preview",
            "chat.gameLink.unavailable",
        ] {
            let value = t(key);
            assert!(
                !value.is_empty() && value != key,
                "missing English catalog key: {key}"
            );
        }
    }

    /// Exercises `Shell::new` with `NotificationCenter`, desktop popup window
    /// creation and dismissal, bell toggle, sound playback, display
    /// enumeration, taskbar flash, and the Settings test dialog offline.
    ///
    /// Run manually with:
    /// `FAF_FAKE_AUTH=1 cargo test -j 1 -- --ignored live_notifications_end_to_end`
    #[test]
    #[ignore = "opens real desktop windows and plays a short chime to verify notifications offline"]
    fn live_notifications_end_to_end() {
        use std::time::Duration;

        use faf_domain::state::{ConnectionStatus, NavCommand, NotificationSound, SettingsSection};

        use crate::core;
        use crate::shell::Shell;
        use crate::theme::Tokens;

        std::env::set_var("FAF_FAKE_AUTH", "1");

        gpui_kit::application()
            .with_assets(gpui_kit::assets::Assets)
            .run(|cx| {
                gpui_kit::init(cx);
                Tokens::load("forgeDark").install(cx);
                let (core, runtime) = core::start(cx);
                let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
                let (main_window, _shell) = gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        ..Default::default()
                    },
                    cx,
                    |window, cx| cx.new(|cx| Shell::new(core.clone(), window, cx)),
                )
                .expect("open main shell window");

                cx.spawn(async move |cx| {
                    let _keep_runtime = runtime;

                    // Wait for offline startup to settle.
                    for _ in 0..150 {
                        let connected = cx.update(|cx| {
                            core.read(cx)
                                .read(|s| s.session.status == ConnectionStatus::Connected)
                        });
                        if connected {
                            break;
                        }
                        cx.background_executor()
                            .timer(Duration::from_millis(20))
                            .await;
                    }

                    // 1. Navigate to Settings -> Notifications and open the test dialog.
                    cx.update(|cx| {
                        core.read(cx)
                            .dispatch(NavCommand::Select { tab: Tab::Settings });
                        core.read(cx).dispatch(NavCommand::SelectSettingsSection {
                            section: SettingsSection::Notifications,
                        });
                        let _ = main_window.update(cx, |_, window, cx| {
                            test_dialog::open_test_dialog(core.clone(), window, cx);
                        });
                    });
                    cx.background_executor()
                        .timer(Duration::from_millis(200))
                        .await;

                    // 2. Open a preview desktop popup window, verify displays & window count,
                    //    flash taskbar, play a short chime, then expire the preview cleanly.
                    cx.update(|cx| {
                        let displays = platform::enumerate_displays();
                        #[cfg(windows)]
                        assert!(
                            !displays.is_empty(),
                            "Windows should enumerate at least one display"
                        );
                        let _ = displays;

                        let sample = samples::sample_notification(
                            NotificationKind::MatchFound,
                            "preview:live-check:0",
                            samples::TestScenario::Normal,
                        );
                        let card = delivery::popup_card(&sample.item, sample.artwork);
                        let center = cx
                            .global::<NotificationsGlobal>()
                            .center
                            .upgrade()
                            .expect("NotificationCenter global registered");
                        center
                            .update(cx, |c, cx| c.show_preview_popup(vec![card], true, cx))
                            .expect("desktop popup opens cleanly");
                        assert!(
                            cx.windows().len() >= 2,
                            "expected main + desktop popup window"
                        );

                        // Toggle the bell panel open and closed.
                        center.update(cx, |c, cx| c.toggle_panel(cx));
                        assert!(center.read(cx).is_open());
                        let _ = main_window.update(cx, |_, window, cx| {
                            platform::flash_taskbar(window);
                            center.update(cx, |c, cx| c.close_panel(false, window, cx));
                        });
                        assert!(!center.read(cx).is_open());

                        sound::play_notification_sound(&NotificationSound::Chime, 40);
                    });

                    cx.background_executor()
                        .timer(Duration::from_millis(450))
                        .await;

                    // 3. Expire the preview and confirm the popup window closes cleanly.
                    cx.update(|cx| {
                        let center = cx
                            .global::<NotificationsGlobal>()
                            .center
                            .upgrade()
                            .expect("NotificationCenter global registered");
                        center.update(cx, |c, cx| {
                            c.expire_preview_popup("preview:live-check:0", cx);
                        });
                        assert_eq!(
                            cx.windows().len(),
                            1,
                            "popup window should close once empty"
                        );
                        cx.quit();
                    });
                })
                .detach();
            });
    }
}
