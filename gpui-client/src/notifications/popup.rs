//! Non-activating desktop notification popup window and bounded card queue.
//!
//! Ports `src-tauri/src/notification_popup.rs`,
//! `ui/src/features/notifications/NotificationPopup.tsx`, and
//! `ui/src/features/notifications/DesktopNotificationCard.tsx`.

use gpui_kit::component::scroll::ScrollableElement;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::time::{Duration, Instant};

use faf_domain::state::{
    AppState, DesktopNotificationStyle, NotificationKind, NotificationPreferences,
    NotificationState, ToastPosition,
};
use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::t;
use crate::theme::{tokens, Tokens};

use super::platform::{self, NotificationDisplay};
use super::presentation::{NotificationArtwork, NotificationTone, FAF_LOGO_SVG};

/// Maximum simultaneously visible cards in the desktop popup stack.
pub const VISIBLE_CARDS: usize = 3;
/// History holds 50 live entries; leave room for 3 previews too.
pub const MAX_CARDS: usize = 53;
/// Popup window width in logical pixels (matching `POPUP_WIDTH` in Tauri).
pub const POPUP_WIDTH: f64 = 440.0;

/// Presentation data for one desktop popup card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopupCard {
    pub id: String,
    pub title: String,
    pub body: String,
    pub action_label: Option<String>,
    /// The quieter button that switches the event off, on a card that has one.
    pub mute_label: Option<String>,
    pub tone: NotificationTone,
    pub artwork: Option<NotificationArtwork>,
}

/// Interaction emitted by a desktop card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupInteraction {
    Activate,
    /// Switch the event the card is about off.
    Mute,
    Dismiss,
    Expire,
}

/// Snapshot of the currently visible stack rendered by [`DesktopPopupView`].
#[derive(Debug, Clone, Default)]
pub struct PopupBatch {
    pub revision: u64,
    pub cards: Vec<PopupCard>,
    pub dismiss_label: String,
    pub duration_seconds: u16,
    pub held_preview_ids: Vec<String>,
}

/// Bounded preview id check matching `is_preview` in
/// `src-tauri/src/notification_popup.rs`.
pub fn is_preview(id: &str) -> bool {
    id == "preview"
        || id.strip_prefix("preview:").is_some_and(|suffix| {
            !suffix.is_empty()
                && suffix.len() <= 96
                && suffix
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b':'))
        })
}

struct QueuedCard {
    card: PopupCard,
    held: bool,
}

/// Bounded desktop popup queue mirroring `PopupQueue` in
/// `src-tauri/src/notification_popup.rs`.
#[derive(Default)]
pub struct PopupQueue {
    pub visible: PopupBatch,
    pending: VecDeque<QueuedCard>,
}

impl PopupQueue {
    /// Admit cards using the same snapshot as the delivery decision.
    pub fn admit(
        &mut self,
        preferences: &NotificationPreferences,
        notifications: &NotificationState,
        mut cards: Vec<PopupCard>,
        preview: bool,
        hold: bool,
        dismiss_label: String,
    ) -> Result<bool, String> {
        let eligible_ids = popup_notification_ids(notifications, preferences);
        if preview {
            cards.retain(|card| is_preview(&card.id));
            cards.truncate(VISIBLE_CARDS);
        } else {
            cards.retain(|card| {
                let ok = eligible_ids.contains(&card.id);
                if !ok {
                    log_popup_skip(
                        notifications,
                        &card.id,
                        popup_skip_reason(preferences, notifications, &card.id),
                    );
                }
                ok
            });
        }
        if cards.is_empty() {
            return Ok(false);
        }
        self.refresh(&eligible_ids, preferences.toast_duration_seconds);
        self.enqueue(cards, preview && hold)?;
        if !preview {
            let immediate: Vec<String> = notifications
                .items
                .iter()
                .filter(|item| {
                    matches!(
                        item.kind,
                        NotificationKind::MatchFound
                            | NotificationKind::DraftTurn
                            | NotificationKind::GameFull
                            | NotificationKind::PartyInvite
                    )
                })
                .map(|item| item.id.clone())
                .collect();
            self.prioritize(&immediate);
        }
        self.visible.dismiss_label = dismiss_label;
        self.visible.duration_seconds = preferences.toast_duration_seconds;
        self.visible.revision = self.visible.revision.wrapping_add(1);
        Ok(true)
    }

    pub fn enqueue(&mut self, cards: Vec<PopupCard>, hold: bool) -> Result<(), String> {
        let additional = cards
            .iter()
            .enumerate()
            .filter(|(index, card)| {
                !self.visible.cards.iter().any(|old| old.id == card.id)
                    && !self.pending.iter().any(|old| old.card.id == card.id)
                    && !cards[..*index].iter().any(|old| old.id == card.id)
            })
            .count();
        if self.visible.cards.len() + self.pending.len() + additional > MAX_CARDS {
            return Err("Desktop notification queue is full".into());
        }
        // An inspection preview never blocks a live notification indefinitely.
        if cards.iter().any(|card| !is_preview(&card.id)) {
            self.visible
                .cards
                .retain(|card| !self.visible.held_preview_ids.contains(&card.id));
            self.visible.held_preview_ids.clear();
            self.pending.retain(|queued| !queued.held);
        }
        for card in cards {
            let held = hold && is_preview(&card.id);
            if let Some(existing) = self.visible.cards.iter_mut().find(|old| old.id == card.id) {
                self.visible.held_preview_ids.retain(|id| *id != card.id);
                if held {
                    self.visible.held_preview_ids.push(card.id.clone());
                }
                *existing = card;
            } else if let Some(existing) =
                self.pending.iter_mut().find(|old| old.card.id == card.id)
            {
                *existing = QueuedCard { card, held };
            } else {
                self.pending.push_back(QueuedCard { card, held });
            }
        }
        self.promote();
        Ok(())
    }

    pub fn prioritize(&mut self, immediate: &[String]) {
        for id in immediate {
            let Some(index) = self.pending.iter().position(|q| q.card.id == *id) else {
                continue;
            };
            let Some(next) = self.pending.remove(index) else {
                continue;
            };
            if self.visible.cards.len() == VISIBLE_CARDS {
                if let Some(previous) = self.visible.cards.pop() {
                    self.pending.push_front(QueuedCard {
                        card: previous,
                        held: false,
                    });
                }
            }
            self.visible.cards.insert(0, next.card);
        }
    }

    fn promote(&mut self) {
        while self.visible.cards.len() < VISIBLE_CARDS {
            let Some(next) = self.pending.pop_front() else {
                break;
            };
            if next.held {
                self.visible.held_preview_ids.push(next.card.id.clone());
            }
            self.visible.cards.push(next.card);
        }
        self.visible
            .held_preview_ids
            .retain(|id| self.visible.cards.iter().any(|card| card.id == *id));
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let had = self.visible.cards.iter().any(|c| c.id == id)
            || self.pending.iter().any(|q| q.card.id == id);
        if !had {
            return false;
        }
        self.visible.cards.retain(|card| card.id != id);
        self.pending.retain(|queued| queued.card.id != id);
        self.promote();
        self.visible.revision = self.visible.revision.wrapping_add(1);
        true
    }

    pub fn retain(&mut self, keep: impl Fn(&PopupCard) -> bool) -> bool {
        let before: Vec<String> = self.visible.cards.iter().map(|c| c.id.clone()).collect();
        self.visible.cards.retain(&keep);
        self.pending.retain(|queued| keep(&queued.card));
        self.promote();
        let after: Vec<String> = self.visible.cards.iter().map(|c| c.id.clone()).collect();
        before != after
    }

    pub fn refresh(&mut self, eligible_ids: &[String], duration: u16) -> Option<PopupBatch> {
        let removed = self.retain(|card| is_preview(&card.id) || eligible_ids.contains(&card.id));
        let duration_changed = self.visible.duration_seconds != duration;
        self.visible.duration_seconds = duration;
        if !removed && !duration_changed {
            return None;
        }
        self.visible.revision = self.visible.revision.wrapping_add(1);
        Some(self.visible.clone())
    }

    pub fn reconcile(&mut self, state: &AppState) -> Option<PopupBatch> {
        self.refresh(
            &popup_notification_ids(&state.notifications, &state.settings.notifications),
            state.settings.notifications.toast_duration_seconds,
        )
    }
}

/// Which unread notifications are currently eligible for the desktop popup.
pub fn popup_notification_ids(
    notifications: &NotificationState,
    preferences: &NotificationPreferences,
) -> Vec<String> {
    if !preferences.enabled
        || !preferences.desktop
        || preferences.desktop_style != DesktopNotificationStyle::Popup
    {
        return Vec::new();
    }
    notifications
        .items
        .iter()
        .filter(|notification| {
            !notification.read
                && (notification.kind != NotificationKind::DraftTurn || preferences.draft_turn)
                && preferences
                    .delivery
                    .get(&notification.kind)
                    .and_then(|delivery| delivery.desktop)
                    .unwrap_or_else(|| {
                        preferences.desktop_all_kinds || notification.kind.raises_os_notification()
                    })
        })
        .map(|notification| notification.id.clone())
        .collect()
}

/// Why a card dropped out of desktop popup admission.
pub fn popup_skip_reason(
    preferences: &NotificationPreferences,
    notifications: &NotificationState,
    id: &str,
) -> &'static str {
    let Some(notification) = notifications.items.iter().find(|item| item.id == id) else {
        return "no longer in the history";
    };
    if notification.read {
        "already read"
    } else if !preferences.enabled {
        "notifications are off"
    } else if !preferences.desktop {
        "desktop notifications are off"
    } else if preferences.desktop_style != DesktopNotificationStyle::Popup {
        "desktop style is not popup"
    } else {
        "desktop notifications are off for this kind"
    }
}

fn log_popup_skip(notifications: &NotificationState, id: &str, reason: &str) {
    let kind = notifications
        .items
        .iter()
        .find(|item| item.id == id)
        .map(|item| item.kind);
    tracing::info!(id, ?kind, reason, "desktop popup skipped");
}

/// Physical popup rectangle on a monitor's work area, matching `popup_bounds`
/// in `src-tauri/src/notification_popup.rs`.
pub fn popup_bounds(
    origin: (i32, i32),
    size: (u32, u32),
    scale: f64,
    position: ToastPosition,
    logical_height: f64,
) -> (i32, i32, u32, u32) {
    let width = ((POPUP_WIDTH * scale).round() as u32).min(size.0).max(1);
    let height = ((logical_height.clamp(80.0, 900.0) * scale).ceil() as u32)
        .min(size.1)
        .max(1);
    let right = matches!(
        position,
        ToastPosition::TopRight | ToastPosition::BottomRight
    );
    let bottom = matches!(
        position,
        ToastPosition::BottomRight | ToastPosition::BottomLeft
    );
    let x = origin.0
        + if right {
            size.0.saturating_sub(width) as i32
        } else {
            0
        };
    let y = origin.1
        + if bottom {
            size.1.saturating_sub(height) as i32
        } else {
            0
        };
    (x, y, width, height)
}

/// Estimate the logical height of a desktop popup stack so the window fits its
/// cards tightly with padding (`16 px` top, `22 px` bottom so the drop shadow's
/// full `3 * blur_radius` tail fades out before the window edge, `8 px` gap
/// between cards).
pub fn estimate_stack_height(cards: &[PopupCard]) -> f64 {
    if cards.is_empty() {
        return 80.0;
    }
    let mut total = 44.0; // top + bottom padding with room for drop shadow fade
    for (ix, card) in cards.iter().enumerate() {
        if ix > 0 {
            total += 8.0;
        }
        // Estimate line count for body width (~320 px without action, ~220 px with action).
        let chars_per_line = if card.action_label.is_some() { 34 } else { 48 };
        let explicit_lines = card.body.lines().count().max(1);
        let wrapped_lines = card
            .body
            .lines()
            .map(|line| (line.chars().count().max(1)).div_ceil(chars_per_line))
            .sum::<usize>()
            .max(explicit_lines)
            .min(6);
        let mute_extra = if card.mute_label.is_some() { 24.0 } else { 0.0 };
        // 28 px padding + 20 px title + lines * 19.5 px + optional mute link, min 76 px.
        let card_height = (28.0 + 20.0 + (wrapped_lines as f64) * 19.5).max(76.0) + mute_extra;
        total += card_height;
    }
    total.clamp(88.0, 720.0)
}

fn select_display(preferred_monitor: Option<&str>) -> Option<NotificationDisplay> {
    let displays = platform::enumerate_displays();
    preferred_monitor
        .and_then(|name| displays.iter().find(|d| d.name == name).cloned())
        .or_else(|| displays.iter().find(|d| d.primary).cloned())
        .or_else(|| displays.into_iter().next())
}

/// Callback invoked when the user clicks or a card expires in the desktop popup.
pub type PopupInteractHandler = Rc<dyn Fn(String, PopupInteraction, &mut App)>;

/// Owns the GPUI desktop popup window handle and view entity.
///
/// The window exists only while at least one card is visible; when the last
/// card dismisses or expires, the window is closed (`remove_window`) so it
/// consumes zero idle GPU memory and cannot be revealed empty by `exit::restore`.
/// Place the popup window once the current update is over: moving a window
/// inside one makes GPUI's own move and resize handling find the application
/// already borrowed (see [`platform::place_popup_window`]).
fn place_later(native: Option<isize>, placement: Option<(i32, i32, u32, u32, f64)>, cx: &App) {
    let (Some(hwnd), Some((x, y, w, h, _))) = (native, placement) else {
        return;
    };
    cx.spawn(async move |_| platform::place_popup_window(hwnd, x, y, w, h))
        .detach();
}

pub struct PopupWindowHost {
    window: Option<AnyWindowHandle>,
    view: Option<Entity<DesktopPopupView>>,
    on_interact: PopupInteractHandler,
}

impl PopupWindowHost {
    pub fn new(on_interact: PopupInteractHandler) -> Self {
        Self {
            window: None,
            view: None,
            on_interact,
        }
    }

    /// Synchronise the desktop popup window with `batch` and current placement
    /// preferences. Closes the window when `batch.cards` is empty.
    pub fn sync(
        &mut self,
        batch: PopupBatch,
        preferred_monitor: Option<&str>,
        position: ToastPosition,
        cx: &mut App,
    ) -> Result<(), String> {
        if batch.cards.is_empty() {
            self.close(cx);
            return Ok(());
        }

        let logical_height = estimate_stack_height(&batch.cards);
        let placement = select_display(preferred_monitor).map(|display| {
            let (x, y, w, h) = popup_bounds(
                display.work_origin,
                display.work_size,
                display.scale,
                position,
                logical_height,
            );
            (x, y, w, h, display.scale)
        });

        // Update existing popup window if still alive.
        if let (Some(handle), Some(view)) = (self.window, self.view.clone()) {
            let updated = handle.update(cx, |_, window, cx| {
                view.update(cx, |this, cx| {
                    this.set_batch(batch.clone(), window, cx);
                });
                platform::native_handle(window)
            });
            if let Ok(native) = updated {
                place_later(native, placement, cx);
                return Ok(());
            }
            if cx.windows().contains(&handle) {
                // The popup window is still alive and currently mid-update;
                // defer the batch update rather than leaking it and opening a
                // second window on top of it.
                cx.defer(move |cx| {
                    if let Ok(native) = handle.update(cx, |_, window, cx| {
                        view.update(cx, |this, cx| {
                            this.set_batch(batch, window, cx);
                        });
                        platform::native_handle(window)
                    }) {
                        place_later(native, placement, cx);
                    }
                });
                return Ok(());
            }
            // The window was closed externally; drop stale handles and recreate.
            self.window = None;
            self.view = None;
        }

        let (logical_origin, logical_size) = match placement {
            Some((x, y, w, h, scale)) => (
                point(px((x as f64 / scale) as f32), px((y as f64 / scale) as f32)),
                size(px((w as f64 / scale) as f32), px((h as f64 / scale) as f32)),
            ),
            None => (
                point(px(24.0), px(24.0)),
                size(px(POPUP_WIDTH as f32), px(logical_height as f32)),
            ),
        };

        let on_interact = self.on_interact.clone();
        let opened = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    logical_origin,
                    logical_size,
                ))),
                titlebar: None,
                focus: false,
                show: true,
                kind: WindowKind::PopUp,
                is_movable: false,
                is_resizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            },
            cx,
            move |window, cx| cx.new(|cx| DesktopPopupView::new(batch, on_interact, window, cx)),
        )
        .map_err(|err| format!("Could not open desktop notification window: {err}"))?;

        // GPUI Kit wraps the view in a Base Root, and GPUI Component's root
        // style paints the theme background over the whole window. The Root's
        // own style is applied after it, so clearing the background there lets
        // the transparent window show through around the cards.
        let _ = opened.0.update(cx, |_, window, cx| {
            gpui_kit::base::Root::update(window, cx, |root, _, cx| {
                root.style().background = Some(hsla(0.0, 0.0, 0.0, 0.0).into());
                cx.notify();
            });
        });
        let native = opened
            .0
            .update(cx, |_, window, _| platform::native_handle(window))
            .ok()
            .flatten();
        place_later(native, placement, cx);
        self.window = Some(opened.0);
        self.view = Some(opened.1);
        Ok(())
    }

    pub fn set_card_failure(&self, id: String, message: String, cx: &mut App) {
        if let (Some(handle), Some(view)) = (self.window, self.view.clone()) {
            let _ = handle.update(cx, |_, _, cx| {
                view.update(cx, |this, cx| {
                    this.failure = Some((id, message));
                    cx.notify();
                });
            });
        }
    }

    pub fn close(&mut self, cx: &mut App) {
        self.view = None;
        if let Some(handle) = self.window.take() {
            if handle
                .update(cx, |_, window, _| {
                    window.remove_window();
                })
                .is_err()
            {
                // If the popup window is currently mid-update (for example,
                // during an input callback), defer removal so the window is
                // never orphaned on screen.
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, _| {
                        window.remove_window();
                    });
                });
            }
        }
    }
}

/// Per-card expiry timer state supporting pause on hover and live duration
/// updates (mirroring `TimedToast.tsx`).
pub struct CardTimerState {
    pub remaining: Duration,
    pub started: Option<Instant>,
    pub hovered: bool,
    pub duration_seconds: u16,
    pub held: bool,
    pub task: Option<Task<()>>,
}

impl CardTimerState {
    pub fn new(duration_seconds: u16, held: bool) -> Self {
        Self {
            remaining: Duration::from_secs(u64::from(duration_seconds)),
            started: None,
            hovered: false,
            duration_seconds,
            held,
            task: None,
        }
    }

    pub fn pause(&mut self) {
        self.task = None;
        if let Some(started) = self.started.take() {
            self.remaining = self.remaining.saturating_sub(started.elapsed());
        }
    }
}

/// Root view of the transparent desktop popup window.
pub struct DesktopPopupView {
    batch: PopupBatch,
    timers: HashMap<String, CardTimerState>,
    failure: Option<(String, String)>,
    on_interact: PopupInteractHandler,
}

impl DesktopPopupView {
    fn new(
        batch: PopupBatch,
        on_interact: PopupInteractHandler,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            batch: PopupBatch::default(),
            timers: HashMap::new(),
            failure: None,
            on_interact,
        };
        view.set_batch(batch, window, cx);
        view
    }

    fn set_batch(&mut self, next: PopupBatch, _window: &mut Window, cx: &mut Context<Self>) {
        if self.batch.revision > next.revision {
            return;
        }
        self.batch = next;
        let ids: Vec<String> = self.batch.cards.iter().map(|c| c.id.clone()).collect();
        self.timers.retain(|id, _| ids.contains(id));
        if let Some((ref fid, _)) = self.failure {
            if !ids.contains(fid) {
                self.failure = None;
            }
        }
        let duration_seconds = self.batch.duration_seconds;
        let held_ids = self.batch.held_preview_ids.clone();
        for id in ids {
            let held = held_ids.contains(&id);
            let needs_reset = match self.timers.get(&id) {
                None => true,
                Some(timer) => timer.duration_seconds != duration_seconds || timer.held != held,
            };
            if needs_reset {
                let hovered = self.timers.get(&id).is_some_and(|t| t.hovered);
                let mut timer = CardTimerState::new(duration_seconds, held);
                timer.hovered = hovered;
                self.timers.insert(id.clone(), timer);
                self.arm_timer(&id, cx);
            }
        }
        cx.notify();
    }

    fn arm_timer(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(timer) = self.timers.get_mut(id) else {
            return;
        };
        if timer.held || timer.duration_seconds == 0 || timer.hovered {
            timer.pause();
            return;
        }
        if timer.task.is_some() {
            return;
        }
        let remaining = timer.remaining;
        timer.started = Some(Instant::now());
        let card_id = id.to_string();
        let on_interact = self.on_interact.clone();
        timer.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(remaining).await;
            // Release `DesktopPopupView` before invoking `on_interact` so
            // `PopupWindowHost::sync` / `close` never re-enters an already
            // borrowed view or window.
            let expired = this
                .update(cx, |view, _| {
                    let Some(t) = view.timers.get_mut(&card_id) else {
                        return false;
                    };
                    if t.hovered || t.held {
                        return false;
                    }
                    t.task = None;
                    t.started = None;
                    t.remaining = Duration::ZERO;
                    true
                })
                .unwrap_or(false);
            if expired {
                cx.update(|cx| {
                    on_interact(card_id, PopupInteraction::Expire, cx);
                });
            }
        }));
    }

    fn set_hovered(&mut self, id: &str, hovered: bool, cx: &mut Context<Self>) {
        if let Some(timer) = self.timers.get_mut(id) {
            if timer.hovered == hovered {
                return;
            }
            timer.hovered = hovered;
            if hovered {
                timer.pause();
            } else {
                self.arm_timer(id, cx);
            }
        }
    }
}

impl Render for DesktopPopupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::http::pictures::begin_frame(window, cx);
        if !window.is_window_hovered() {
            let stuck: Vec<String> = self
                .timers
                .iter()
                .filter(|(_, timer)| timer.hovered)
                .map(|(id, _)| id.clone())
                .collect();
            for id in stuck {
                self.set_hovered(&id, false, cx);
            }
        }
        let colors = tokens(cx).clone();
        let dismiss_label = if self.batch.dismiss_label.is_empty() {
            t("notifications.popup.dismiss")
        } else {
            self.batch.dismiss_label.clone()
        };
        let on_interact = self.on_interact.clone();
        let failure = self.failure.clone();

        div()
            .id("desktop-notification-stack")
            .size_full()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .pt(px(16.))
            .px(px(18.))
            .pb(px(22.))
            .bg(hsla(0.0, 0.0, 0.0, 0.0))
            .children(self.batch.cards.iter().map(|card| {
                let id_for_hover = card.id.clone();
                let id_for_click = card.id.clone();
                let interact_cb = on_interact.clone();
                let card_failure = failure
                    .as_ref()
                    .filter(|(fid, _)| fid == &card.id)
                    .map(|(_, msg)| msg.as_str());
                let entity = cx.entity().downgrade();
                let card_el_id = SharedString::from(format!("desktop-popup-card-{}", card.id));
                render_desktop_card(
                    card_el_id,
                    card,
                    &dismiss_label,
                    card_failure,
                    &colors,
                    move |hovered, cx| {
                        let _ = entity.update(cx, |view, cx| {
                            view.set_hovered(&id_for_hover, hovered, cx);
                        });
                    },
                    move |interaction, cx| {
                        // Defer past the popup window's input dispatch so
                        // `PopupWindowHost::sync` / `close` never re-enters an
                        // already borrowed `Window` or `App`.
                        let interact_cb = interact_cb.clone();
                        let id = id_for_click.clone();
                        cx.defer(move |cx| {
                            interact_cb(id, interaction, cx);
                        });
                    },
                )
            }))
    }
}

/// Shared desktop notification card component used by both the native desktop
/// popup window and the Settings test dialog gallery.
#[allow(clippy::too_many_arguments)]
pub fn render_desktop_card(
    id: impl Into<ElementId>,
    card: &PopupCard,
    dismiss_label: &str,
    failure: Option<&str>,
    colors: &Tokens,
    on_hover: impl Fn(bool, &mut App) + 'static,
    on_interact: impl Fn(PopupInteraction, &mut App) + 'static,
) -> Stateful<Div> {
    let has_action = card.action_label.is_some();
    let art_source = card
        .artwork
        .as_ref()
        .and_then(NotificationArtwork::image_source);
    let logo_color = match card.tone {
        NotificationTone::Server => colors.ok,
        NotificationTone::Warning => colors.warn,
        NotificationTone::Error => colors.error,
        NotificationTone::Default => colors.muted,
    };
    let on_interact = Rc::new(on_interact);
    let main_interact = on_interact.clone();
    let right_click_dismiss = on_interact.clone();
    let action_interact = on_interact.clone();
    let mute_interact = on_interact;

    let main_interaction = if has_action {
        PopupInteraction::Dismiss
    } else {
        PopupInteraction::Activate
    };
    let main_aria = if has_action {
        format!("{}. {dismiss_label}", card.title)
    } else {
        card.title.clone()
    };

    let mut text_col = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(colors.space(1))
        .child(
            div()
                .flex()
                .items_start()
                .gap(colors.space(2))
                .min_w_0()
                .when(art_source.is_none(), |row| {
                    row.child(
                        div()
                            .flex_none()
                            .mt(px(4.))
                            .text_color(logo_color)
                            .child(Icon::default().data(FAF_LOGO_SVG).w(px(21.)).h(px(11.))),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(14.))
                        .line_height(relative(1.35))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.text)
                        .child(card.title.clone()),
                ),
        )
        .child(
            div()
                .id("desktop-notification-message")
                .min_w_0()
                .max_h(px(97.5))
                .overflow_y_scrollbar()
                .text_size(px(13.))
                .line_height(relative(1.45))
                .text_color(colors.text)
                .child(card.body.clone()),
        );

    if let Some(error_msg) = failure {
        text_col = text_col.child(
            div()
                .text_size(px(12.))
                .text_color(colors.color("error-text"))
                .child(error_msg.to_string()),
        );
    }

    let id: ElementId = id.into();
    let main_id = SharedString::from(format!("{id:?}-main"));
    let action_id = SharedString::from(format!("{id:?}-action"));
    let mute_id = SharedString::from(format!("{id:?}-mute"));

    let main_area = div()
        .id(main_id)
        .role(Role::Button)
        .aria_label(main_aria)
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(colors.space(3))
        .p(colors.space(3))
        .when(has_action, |d| d.pr(colors.space(2)))
        .cursor_pointer()
        .on_click(move |_, _, cx| main_interact(main_interaction, cx))
        .on_mouse_down(MouseButton::Right, move |_, _, cx| {
            right_click_dismiss(PopupInteraction::Dismiss, cx);
        })
        .when_some(art_source, |row, source| {
            row.child(
                crate::http::pictures::img(source)
                    .flex_none()
                    .w(px(40.))
                    .max_h(px(40.))
                    .object_fit(ObjectFit::Cover)
                    .with_fallback(|| div().into_any_element()),
            )
        })
        .child(text_col);

    div()
        .id(id)
        .flex()
        .items_center()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border_strong)
        .rounded(colors.radius("lg"))
        // GPUI's shadow shader uses `blur_radius` as Gaussian sigma and dilates
        // by `3 * blur_radius` (twice CSS's blur-radius convention). Keep sigma
        // at 6 px (matching CSS `--shadow-md` ~12-16 px blur) so the 18 px tail
        // fades to zero inside the transparent window's padding without ever
        // clipping into a rectangular halo.
        .shadow(vec![BoxShadow {
            color: hsla(0., 0., 0., 0.36),
            offset: point(px(0.), px(3.)),
            blur_radius: px(6.),
            spread_radius: px(0.),
            inset: false,
        }])
        .hover(|d| d.bg(colors.surface_hover))
        .on_hover(move |hovered, _, cx| on_hover(*hovered, cx))
        .child(main_area)
        .when_some(card.action_label.clone(), |row, label| {
            let action = div()
                .id(action_id)
                .role(Role::Button)
                .aria_label(label.clone())
                .flex_none()
                .max_w(px(128.))
                .min_h(px(28.))
                .px(px(9.))
                .py(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .bg(colors.surface_raised)
                .border_1()
                .border_color(colors.border_strong)
                .rounded(colors.radius("sm"))
                .text_size(px(12.))
                .line_height(relative(1.25))
                .text_center()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.text)
                .cursor_pointer()
                .hover(|b| b.border_color(colors.muted))
                .on_click(move |_, _, cx| action_interact(PopupInteraction::Activate, cx))
                .child(label);
            // Switching the event off sits under the action, as plain text:
            // it is the way out, not the thing the card offers.
            let mute = card.mute_label.clone().map(|label| {
                div()
                    .id(mute_id)
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .max_w(px(128.))
                    .px(px(9.))
                    .py(px(4.))
                    .rounded(colors.radius("sm"))
                    .text_size(px(11.))
                    .line_height(relative(1.25))
                    .text_center()
                    .text_color(colors.muted)
                    .cursor_pointer()
                    .hover(|button| button.text_color(colors.text))
                    .on_click(move |_, _, cx| mute_interact(PopupInteraction::Mute, cx))
                    .child(label)
            });
            row.child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_center()
                    .mr(colors.space(3))
                    .child(action)
                    .children(mute),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::state::{ClientNotification, NotificationDelivery};
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    fn card(id: &str) -> PopupCard {
        PopupCard {
            id: id.into(),
            title: "Example".into(),
            body: "Example".into(),
            action_label: None,
            mute_label: None,
            tone: NotificationTone::Default,
            artwork: None,
        }
    }

    fn notice(id: &str, kind: NotificationKind) -> ClientNotification {
        ClientNotification {
            id: id.into(),
            kind,
            title: "Example".into(),
            body: "Example".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            read: false,
            action: None,
            text: None,
        }
    }

    fn ids(queue: &PopupQueue) -> Vec<&str> {
        queue.visible.cards.iter().map(|c| c.id.as_str()).collect()
    }

    #[test]
    fn preview_ids_and_popup_bounds_match_tauri_rules() {
        assert!(is_preview("preview"));
        assert!(is_preview("preview:run-1:2"));
        for invalid in [
            "preview:",
            "preview-real",
            "notification-1",
            "preview:<script>",
        ] {
            assert!(!is_preview(invalid));
        }
        assert!(!is_preview(&format!("preview:{}", "x".repeat(97))));

        assert_eq!(
            popup_bounds(
                (-2560, 0),
                (2560, 1440),
                2.0,
                ToastPosition::BottomRight,
                160.0
            ),
            (-880, 1120, 880, 320)
        );
        assert_eq!(
            popup_bounds((0, 30), (1920, 1010), 1.0, ToastPosition::TopLeft, 160.0),
            (0, 30, 440, 160)
        );
        let (x, y, w, h) = popup_bounds((0, 0), (320, 240), 2.0, ToastPosition::BottomRight, 900.0);
        assert!(x >= 0 && y >= 0 && x as u32 + w <= 320 && y as u32 + h <= 240);

        let plain = card("plain");
        let with_mute = PopupCard {
            action_label: Some("Join the search".into()),
            mute_label: Some("Don't tell me again".into()),
            ..plain.clone()
        };
        assert!(estimate_stack_height(&[with_mute]) > estimate_stack_height(&[plain]));
    }

    #[test]
    fn queue_bursts_prioritization_and_held_previews() {
        let mut queue = PopupQueue::default();
        queue
            .enqueue((0..5).map(|n| card(&n.to_string())).collect(), false)
            .unwrap();
        assert_eq!(ids(&queue), ["0", "1", "2"]);
        queue.enqueue(vec![card("match")], false).unwrap();
        queue.prioritize(&["match".into()]);
        assert_eq!(ids(&queue), ["match", "0", "1"]);
        queue.remove("match");
        assert_eq!(ids(&queue), ["0", "1", "2"]);

        let mut held_q = PopupQueue::default();
        held_q
            .enqueue(vec![card("preview:a"), card("preview:b")], true)
            .unwrap();
        assert_eq!(held_q.visible.held_preview_ids.len(), 2);
        held_q.enqueue(vec![card("real-1")], false).unwrap();
        assert_eq!(ids(&held_q), ["real-1"]);
        assert!(held_q.visible.held_preview_ids.is_empty());
    }

    #[test]
    fn narrowing_desktop_delivery_prunes_ineligible_cards_and_keeps_previews() {
        let state = NotificationState {
            items: vec![
                notice("friend", NotificationKind::FriendOnline),
                notice("match", NotificationKind::MatchFound),
                notice("opted", NotificationKind::FriendJoinedGame),
            ],
        };
        let mut prefs = NotificationPreferences {
            desktop_all_kinds: true,
            ..Default::default()
        };
        let mut queue = PopupQueue::default();
        queue
            .enqueue(
                popup_notification_ids(&state, &prefs)
                    .iter()
                    .map(|id| card(id))
                    .collect(),
                false,
            )
            .unwrap();
        prefs.desktop_all_kinds = false;
        prefs.delivery.insert(
            NotificationKind::FriendJoinedGame,
            NotificationDelivery {
                desktop: Some(true),
                ..Default::default()
            },
        );
        assert!(queue
            .refresh(
                &popup_notification_ids(&state, &prefs),
                prefs.toast_duration_seconds
            )
            .is_some());
        assert_eq!(ids(&queue), ["match", "opted"]);
    }

    #[test]
    fn skip_reasons_name_the_blocking_check() {
        let mut state = AppState::default();
        state.notifications.items = vec![
            notice("unread", NotificationKind::FriendOnline),
            ClientNotification {
                read: true,
                ..notice("read", NotificationKind::MatchFound)
            },
        ];
        assert_eq!(
            popup_skip_reason(&state.settings.notifications, &state.notifications, "gone"),
            "no longer in the history"
        );
        assert_eq!(
            popup_skip_reason(&state.settings.notifications, &state.notifications, "read"),
            "already read"
        );
        assert_eq!(
            popup_skip_reason(
                &state.settings.notifications,
                &state.notifications,
                "unread"
            ),
            "desktop notifications are off for this kind"
        );
        state.settings.notifications.desktop_style = DesktopNotificationStyle::System;
        assert_eq!(
            popup_skip_reason(
                &state.settings.notifications,
                &state.notifications,
                "unread"
            ),
            "desktop style is not popup"
        );
        state.settings.notifications.desktop = false;
        assert_eq!(
            popup_skip_reason(
                &state.settings.notifications,
                &state.notifications,
                "unread"
            ),
            "desktop notifications are off"
        );
        state.settings.notifications.enabled = false;
        assert_eq!(
            popup_skip_reason(
                &state.settings.notifications,
                &state.notifications,
                "unread"
            ),
            "notifications are off"
        );
    }
}
