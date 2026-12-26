//! Preview and delivery test dialog opened from Settings -> Notifications.
//!
//! Ports `ui/src/features/notifications/NotificationTestDialog.tsx`.

use crate::menu::AccessibleMenu;
use gpui_kit::component::scroll::ScrollableElement;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use faf_domain::state::NotificationKind;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::dialog::DialogEntrance;
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Selectable, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_args};
use crate::theme::{tokens, Tokens};

use super::cards::{render_notification_card, CardHandlers, CardRenderOptions};
use super::delivery::{
    admit_notifications, deliver_notifications, popup_card, DeliveryHooks, DeliveryOutcome,
    DeliveryResult,
};
use super::gate::{now_epoch_ms, RepeatCooldown};
use super::platform;
use super::popup::{render_desktop_card, CardTimerState, PopupInteraction};
use super::samples::{
    sample_event_enabled, sample_notification, SampleCard, TestScenario, ALL_NOTIFICATION_KINDS,
    ALL_SCENARIOS,
};
use super::sound::{play_notification_sound, sound_for_kind};
use super::{toast_stack, NotificationsGlobal};

static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TestMode {
    Appearance,
    Delivery,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GallerySurface {
    Desktop,
    Toast,
    History,
}

#[derive(Debug, Clone)]
enum ResultOutcome {
    Delivery(DeliveryOutcome),
    Activated,
    Muted,
    Dismissed,
    Expired,
    Error,
}

impl ResultOutcome {
    fn i18n_key(&self) -> &'static str {
        match self {
            Self::Delivery(d) => d.i18n_key(),
            Self::Activated => "notifications.test.result.activated",
            Self::Muted => "notifications.test.result.muted",
            Self::Dismissed => "notifications.test.result.dismissed",
            Self::Expired => "notifications.test.result.expired",
            Self::Error => "notifications.test.result.error",
        }
    }
}

#[derive(Debug, Clone)]
struct TestResultEntry {
    label: Option<String>,
    outcome: ResultOutcome,
    detail: Option<String>,
}

/// Open the Notification preview and delivery test modal.
pub fn open_test_dialog(core: Entity<Core>, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    let view = cx.new(|cx| NotificationTestDialogView::new(core, cx));
    let view_on_close = view.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        let colors = tokens(cx);
        let width = (window.viewport_size().width - px(32.)).clamp(px(0.), px(840.));
        let on_close_view = view_on_close.clone();
        let body = view.clone();
        dialog
            .centered()
            .entrance(DialogEntrance::None)
            .width(width)
            .p(px(24.))
            .bg(colors.surface)
            .border_color(colors.border)
            .rounded(colors.radius("xl"))
            .on_close(move |_, _, cx| {
                on_close_view.update(cx, |this, cx| this.dispose(cx));
            })
            .content(move |content, _, _| content.child(body.clone()))
    });
}

struct NotificationTestDialogView {
    core: Entity<Core>,
    mode: TestMode,
    kind: NotificationKind,
    scenario: TestScenario,
    surface: GallerySurface,
    hold: bool,
    delay_seconds: u64,
    remaining_seconds: Option<u64>,
    busy: bool,
    epoch: u64,
    hidden: HashSet<String>,
    read: HashSet<String>,
    results: Vec<TestResultEntry>,
    gallery_cards: Vec<SampleCard>,
    gallery_timers: HashMap<String, CardTimerState>,
    local_toasts: Vec<SampleCard>,
    local_toast_timers: HashMap<String, CardTimerState>,
    session: String,
    sequence: u64,
    generation: u64,
    owned_previews: HashSet<String>,
    labels: HashMap<String, String>,
    cooldown: RepeatCooldown,
    send_task: Option<Task<()>>,
    _subscription: Subscription,
    preview_listener_id: Option<u64>,
}

impl NotificationTestDialogView {
    fn new(core: Entity<Core>, cx: &mut Context<Self>) -> Self {
        let session_num = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
        let session = format!("preview:{}-{session_num}", now_epoch_ms().max(0));
        let subscription = cx.subscribe(&core, |this, _, event: &StateChanged, cx| {
            if event.touches(Slice::Settings) {
                this.sync_gallery_timers(cx);
                cx.notify();
            }
        });

        let weak = cx.entity().downgrade();
        let preview_listener_id = cx
            .try_global::<NotificationsGlobal>()
            .and_then(|g| g.center.upgrade())
            .map(|center| {
                center.update(cx, |c, _| {
                    c.register_preview_listener(Rc::new(move |id, interaction, cx| {
                        let _ = weak.update(cx, |dialog, cx| {
                            dialog.on_preview_popup_interaction(&id, interaction, cx);
                        });
                    }))
                })
            });

        let mut view = Self {
            core,
            mode: TestMode::Appearance,
            kind: NotificationKind::MatchFound,
            scenario: TestScenario::Normal,
            surface: GallerySurface::Desktop,
            hold: false,
            delay_seconds: 0,
            remaining_seconds: None,
            busy: false,
            epoch: 0,
            hidden: HashSet::new(),
            read: HashSet::new(),
            results: Vec::new(),
            gallery_cards: Vec::new(),
            gallery_timers: HashMap::new(),
            local_toasts: Vec::new(),
            local_toast_timers: HashMap::new(),
            session,
            sequence: 0,
            generation: 0,
            owned_previews: HashSet::new(),
            labels: HashMap::new(),
            cooldown: RepeatCooldown::default(),
            send_task: None,
            _subscription: subscription,
            preview_listener_id,
        };
        view.rebuild_gallery(cx);
        view
    }

    fn dispose(&mut self, cx: &mut Context<Self>) {
        self.cancel(cx);
        if let Some(listener_id) = self.preview_listener_id.take() {
            if let Some(center) = cx
                .try_global::<NotificationsGlobal>()
                .and_then(|g| g.center.upgrade())
            {
                center.update(cx, |c, _| c.unregister_preview_listener(listener_id));
            }
        }
    }

    fn make_samples(&self, prefix: &str) -> Vec<SampleCard> {
        let kinds: Vec<NotificationKind> = match self.scenario {
            TestScenario::Burst => vec![
                self.kind,
                if self.kind == NotificationKind::PrivateMessage {
                    NotificationKind::NewCustomGame
                } else {
                    NotificationKind::PrivateMessage
                },
                NotificationKind::ServerWarning,
            ],
            TestScenario::Repeat => vec![self.kind, self.kind],
            _ => vec![self.kind],
        };
        kinds
            .into_iter()
            .enumerate()
            .map(|(ix, k)| sample_notification(k, format!("{prefix}:{ix}"), self.scenario))
            .collect()
    }

    fn rebuild_gallery(&mut self, cx: &mut Context<Self>) {
        self.epoch = self.epoch.wrapping_add(1);
        self.hidden.clear();
        self.read.clear();
        self.gallery_cards = self.make_samples(&format!("gallery-{}", self.epoch));
        self.gallery_timers.clear();
        self.sync_gallery_timers(cx);
    }

    fn sync_gallery_timers(&mut self, cx: &mut Context<Self>) {
        let duration_seconds = self
            .core
            .read(cx)
            .read(|s| s.settings.notifications.toast_duration_seconds);
        let held = self.hold || self.surface == GallerySurface::History;
        let ids: Vec<String> = self
            .gallery_cards
            .iter()
            .filter(|c| !self.hidden.contains(&c.item.id))
            .map(|c| c.item.id.clone())
            .collect();
        self.gallery_timers.retain(|id, _| ids.contains(id));
        for id in ids {
            let needs_reset = match self.gallery_timers.get(&id) {
                None => true,
                Some(timer) => timer.duration_seconds != duration_seconds || timer.held != held,
            };
            if needs_reset {
                let hovered = self.gallery_timers.get(&id).is_some_and(|t| t.hovered);
                let mut timer = CardTimerState::new(duration_seconds, held);
                timer.hovered = hovered;
                self.gallery_timers.insert(id.clone(), timer);
                self.arm_gallery_timer(&id, cx);
            }
        }
    }

    fn arm_gallery_timer(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(timer) = self.gallery_timers.get_mut(id) else {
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
        timer.started = Some(std::time::Instant::now());
        let card_id = id.to_string();
        timer.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(remaining).await;
            let _ = this.update(cx, |view, cx| {
                view.gallery_timers.remove(&card_id);
                view.gallery_interact(&card_id, PopupInteraction::Expire, cx);
            });
        }));
    }

    fn set_gallery_hovered(&mut self, id: &str, hovered: bool, cx: &mut Context<Self>) {
        if let Some(timer) = self.gallery_timers.get_mut(id) {
            if timer.hovered == hovered {
                return;
            }
            timer.hovered = hovered;
            if hovered {
                timer.pause();
            } else {
                self.arm_gallery_timer(id, cx);
            }
        }
    }

    fn gallery_interact(
        &mut self,
        id: &str,
        interaction: PopupInteraction,
        cx: &mut Context<Self>,
    ) {
        let label = self
            .gallery_cards
            .iter()
            .find(|c| c.item.id == id)
            .map(|c| c.item.title.clone());
        let outcome = match interaction {
            PopupInteraction::Activate => {
                self.read.insert(id.to_string());
                ResultOutcome::Activated
            }
            PopupInteraction::Mute => {
                self.hidden.insert(id.to_string());
                self.gallery_timers.remove(id);
                ResultOutcome::Muted
            }
            PopupInteraction::Dismiss => {
                self.hidden.insert(id.to_string());
                self.gallery_timers.remove(id);
                ResultOutcome::Dismissed
            }
            PopupInteraction::Expire => {
                self.hidden.insert(id.to_string());
                self.gallery_timers.remove(id);
                ResultOutcome::Expired
            }
        };
        self.push_result(TestResultEntry {
            label,
            outcome,
            detail: None,
        });
        cx.notify();
    }

    fn on_preview_popup_interaction(
        &mut self,
        id: &str,
        interaction: PopupInteraction,
        cx: &mut Context<Self>,
    ) {
        if !self.owned_previews.contains(id) {
            return;
        }
        let outcome = match interaction {
            PopupInteraction::Activate => ResultOutcome::Activated,
            PopupInteraction::Mute => ResultOutcome::Muted,
            PopupInteraction::Dismiss => ResultOutcome::Dismissed,
            PopupInteraction::Expire => ResultOutcome::Expired,
        };
        self.push_result(TestResultEntry {
            label: self.labels.get(id).cloned(),
            outcome,
            detail: None,
        });
        cx.notify();
    }

    fn push_result(&mut self, entry: TestResultEntry) {
        self.results.push(entry);
        if self.results.len() > 60 {
            let overflow = self.results.len() - 60;
            self.results.drain(..overflow);
        }
    }

    fn expire_owned_previews(&mut self, cx: &mut Context<Self>) {
        if self.owned_previews.is_empty() {
            return;
        }
        let owned: Vec<String> = self.owned_previews.drain().collect();
        self.labels.clear();
        if let Some(center) = cx
            .try_global::<NotificationsGlobal>()
            .and_then(|g| g.center.upgrade())
        {
            center.update(cx, |c, cx| {
                for id in owned {
                    c.expire_preview_popup(&id, cx);
                }
            });
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        self.send_task = None;
        self.expire_owned_previews(cx);
        self.busy = false;
        self.remaining_seconds = None;
        self.local_toasts.clear();
        self.local_toast_timers.clear();
        cx.notify();
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        self.cancel(cx);
        let run = self.generation;
        self.sequence += 1;
        let samples = self.make_samples(&format!("{}:{}", self.session, self.sequence));
        self.busy = true;
        if self.delay_seconds == 0 {
            self.execute_send(run, samples, cx);
            return;
        }
        let delay = self.delay_seconds;
        self.remaining_seconds = Some(delay);
        cx.notify();
        self.send_task = Some(cx.spawn(async move |this, cx| {
            for remaining in (1..=delay).rev() {
                let keep = this
                    .update(cx, |view, cx| {
                        if view.generation != run {
                            return false;
                        }
                        view.remaining_seconds = Some(remaining);
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep {
                    return;
                }
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
            let _ = this.update(cx, |view, cx| {
                if view.generation != run {
                    return;
                }
                view.remaining_seconds = None;
                view.execute_send(run, samples, cx);
            });
        }));
    }

    fn execute_send(&mut self, run: u64, samples: Vec<SampleCard>, cx: &mut Context<Self>) {
        if self.generation != run {
            return;
        }
        for sample in &samples {
            self.owned_previews.insert(sample.item.id.clone());
            self.labels
                .insert(sample.item.id.clone(), sample.item.title.clone());
        }

        let center = cx
            .try_global::<NotificationsGlobal>()
            .and_then(|g| g.center.upgrade());

        match self.mode {
            TestMode::Appearance => {
                let cards: Vec<_> = samples
                    .iter()
                    .map(|s| popup_card(&s.item, s.artwork.clone()))
                    .collect();
                let res = match center {
                    Some(center) => {
                        center.update(cx, |c, cx| c.show_preview_popup(cards, self.hold, cx))
                    }
                    None => Err("Notification center unavailable".into()),
                };
                match res {
                    Ok(()) => {
                        for sample in &samples {
                            self.push_result(TestResultEntry {
                                label: Some(sample.item.title.clone()),
                                outcome: ResultOutcome::Delivery(DeliveryOutcome::Desktop),
                                detail: None,
                            });
                        }
                    }
                    Err(reason) => {
                        self.push_result(TestResultEntry {
                            label: samples.first().map(|s| s.item.title.clone()),
                            outcome: ResultOutcome::Error,
                            detail: Some(reason),
                        });
                    }
                }
            }
            TestMode::Delivery => {
                let core = self.core.clone();
                let main_window = center.as_ref().map(|c| c.read(cx).main_window());
                let window_focused = main_window
                    .and_then(|handle| handle.update(cx, |_, w, _| w.is_window_active()).ok())
                    .unwrap_or(true);
                let mut collected_results: Vec<DeliveryResult> = Vec::new();
                let (prefs, notifications, admitted) = core.read(cx).read(|state| {
                    let prefs = &state.settings.notifications;
                    let mut enabled_items = Vec::new();
                    for sample in &samples {
                        if prefs.enabled && !sample_event_enabled(sample.item.kind, prefs) {
                            self.push_result(TestResultEntry {
                                label: Some(sample.item.title.clone()),
                                outcome: ResultOutcome::Delivery(DeliveryOutcome::EventDisabled),
                                detail: None,
                            });
                        } else {
                            enabled_items.push(sample.item.clone());
                        }
                    }

                    let admitted = admit_notifications(
                        enabled_items,
                        state,
                        &mut self.cooldown,
                        window_focused,
                        |_| {},
                        |r| collected_results.push(r),
                    );

                    (prefs.clone(), state.notifications.clone(), admitted)
                });
                let mut added_toasts: Vec<SampleCard> = Vec::new();
                let mut should_flash = false;
                let mut popup_cards: Option<Vec<_>> = None;
                let artwork_lookup = |item: &faf_domain::state::ClientNotification| {
                    samples
                        .iter()
                        .find(|s| s.item.id == item.id)
                        .and_then(|s| s.artwork.clone())
                };

                let mut flash_taskbar = || should_flash = true;
                let mut show_inside = |inside: Vec<faf_domain::state::ClientNotification>| {
                    for item in inside {
                        let art = samples
                            .iter()
                            .find(|s| s.item.id == item.id)
                            .and_then(|s| s.artwork.clone());
                        added_toasts.push(SampleCard { item, artwork: art });
                    }
                };
                let mut show_desktop_popup =
                    |cards: Vec<_>, _preview: bool| -> Result<(), String> {
                        if center.is_none() {
                            return Err("Notification center unavailable".into());
                        }
                        popup_cards = Some(cards);
                        Ok(())
                    };
                let mut send_system =
                    |title: &str, body: &str| platform::send_system_notification(title, body);
                let mut report = |r: DeliveryResult| collected_results.push(r);

                deliver_notifications(
                    admitted,
                    &prefs,
                    &notifications,
                    &mut DeliveryHooks {
                        window_focused,
                        game_focused: false,
                        preview: true,
                        artwork: &artwork_lookup,
                        flash_taskbar: &mut flash_taskbar,
                        show_inside: &mut show_inside,
                        show_desktop_popup: &mut show_desktop_popup,
                        send_system: &mut send_system,
                        report: &mut report,
                    },
                );

                if should_flash {
                    if let Some(handle) = main_window {
                        let _ = handle.update(cx, |_, window, _| {
                            platform::flash_taskbar(window);
                        });
                    }
                }

                if let (Some(cards), Some(c)) = (popup_cards, center.as_ref()) {
                    if let Err(reason) =
                        c.update(cx, |c, cx| c.show_preview_popup(cards, self.hold, cx))
                    {
                        collected_results.push(DeliveryResult {
                            id: samples
                                .first()
                                .map(|s| s.item.id.clone())
                                .unwrap_or_default(),
                            outcome: DeliveryOutcome::DesktopFailed,
                            detail: Some(reason),
                        });
                    }
                }

                for r in collected_results {
                    self.push_result(TestResultEntry {
                        label: self.labels.get(&r.id).cloned(),
                        outcome: ResultOutcome::Delivery(r.outcome),
                        detail: r.detail,
                    });
                }

                if !added_toasts.is_empty() {
                    let duration_seconds = prefs.toast_duration_seconds;
                    for toast in added_toasts.into_iter().rev() {
                        let id = toast.item.id.clone();
                        self.local_toasts.retain(|t| t.item.id != id);
                        self.local_toasts.insert(0, toast);
                        self.local_toast_timers
                            .insert(id.clone(), CardTimerState::new(duration_seconds, false));
                        self.arm_local_toast_timer(&id, cx);
                    }
                    self.local_toasts.truncate(3);
                }
            }
        }

        self.busy = false;
        cx.notify();
    }

    fn arm_local_toast_timer(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(timer) = self.local_toast_timers.get_mut(id) else {
            return;
        };
        if timer.duration_seconds == 0 || timer.hovered || timer.task.is_some() {
            return;
        }
        let remaining = timer.remaining;
        timer.started = Some(std::time::Instant::now());
        let card_id = id.to_string();
        timer.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(remaining).await;
            let _ = this.update(cx, |view, cx| {
                view.local_toast_timers.remove(&card_id);
                view.local_toasts.retain(|t| t.item.id != card_id);
                view.push_result(TestResultEntry {
                    label: view.labels.get(&card_id).cloned(),
                    outcome: ResultOutcome::Expired,
                    detail: None,
                });
                cx.notify();
            });
        }));
    }

    fn set_local_toast_hovered(&mut self, id: &str, hovered: bool, cx: &mut Context<Self>) {
        if let Some(timer) = self.local_toast_timers.get_mut(id) {
            if timer.hovered == hovered {
                return;
            }
            timer.hovered = hovered;
            if hovered {
                timer.pause();
            } else {
                self.arm_local_toast_timer(id, cx);
            }
        }
    }

    fn render_gallery(&self, colors: &Tokens, cx: &mut Context<Self>) -> Stateful<Div> {
        let use_24_hour = self
            .core
            .read(cx)
            .read(|s| s.settings.chat.use_24_hour_time);
        let width = match self.surface {
            GallerySurface::Desktop => px(408.),
            GallerySurface::Toast => px(380.),
            GallerySurface::History => px(420.),
        };
        let dismiss_label = t("notifications.popup.dismiss");
        let visible: Vec<&SampleCard> = self
            .gallery_cards
            .iter()
            .filter(|c| !self.hidden.contains(&c.item.id))
            .collect();
        let single = visible.len() == 1;

        let mut stack = div()
            .id("notification-test-gallery")
            .w(width)
            .max_w_full()
            .min_h(px(100.))
            .mx_auto()
            .my(colors.space(4))
            .flex()
            .flex_col()
            .gap(colors.space(2));

        for (ix, sample) in visible.into_iter().enumerate() {
            let id = sample.item.id.clone();
            match self.surface {
                GallerySurface::Desktop => {
                    let card = popup_card(&sample.item, sample.artwork.clone());
                    let id_hover = id.clone();
                    let id_click = id.clone();
                    let weak_h = cx.entity().downgrade();
                    let weak_c = cx.entity().downgrade();
                    let card = render_desktop_card(
                        ("test-gallery-desktop", ix),
                        &card,
                        &dismiss_label,
                        None,
                        colors,
                        move |hovered, cx| {
                            let _ = weak_h.update(cx, |v, cx| {
                                v.set_gallery_hovered(&id_hover, hovered, cx);
                            });
                        },
                        move |interaction, cx| {
                            let _ = weak_c.update(cx, |v, cx| {
                                v.gallery_interact(&id_click, interaction, cx);
                            });
                        },
                    );
                    stack = stack.child(card.when(single, |card| card.min_h(px(100.))));
                }
                GallerySurface::Toast | GallerySurface::History => {
                    let history = self.surface == GallerySurface::History;
                    let is_read = self.read.contains(&id);
                    let id_act = id.clone();
                    let id_dis = id.clone();
                    let id_mute = id.clone();
                    let weak_m = cx.entity().downgrade();
                    let id_hov = id.clone();
                    let weak_a = cx.entity().downgrade();
                    let weak_d = cx.entity().downgrade();
                    let weak_h = cx.entity().downgrade();
                    let mut item = sample.item.clone();
                    item.read = is_read;
                    let card_el = render_notification_card(
                        ("test-gallery-card", ix),
                        &item,
                        sample.artwork.as_ref(),
                        &CardRenderOptions {
                            history,
                            show_unread_dot: !history || !is_read,
                            dimmed_read: history && is_read,
                            use_24_hour_time: use_24_hour,
                            copied_details: false,
                            recovery_preview_only: true,
                        },
                        CardHandlers {
                            on_activate: Rc::new(move |_, cx| {
                                let _ = weak_a.update(cx, |v, cx| {
                                    v.gallery_interact(&id_act, PopupInteraction::Activate, cx);
                                });
                            }),
                            on_dismiss: Rc::new(move |_, cx| {
                                let _ = weak_d.update(cx, |v, cx| {
                                    v.gallery_interact(&id_dis, PopupInteraction::Dismiss, cx);
                                });
                            }),
                            on_mute: Rc::new(move |cx| {
                                let _ = weak_m.update(cx, |v, cx| {
                                    v.gallery_interact(&id_mute, PopupInteraction::Mute, cx);
                                });
                            }),
                            on_hover: (!history).then(|| {
                                Rc::new(move |hovered: bool, cx: &mut App| {
                                    let _ = weak_h.update(cx, |v, cx| {
                                        v.set_gallery_hovered(&id_hov, hovered, cx);
                                    });
                                }) as Rc<dyn Fn(bool, &mut App)>
                            }),
                            on_copy_details: None,
                            on_open_logs: None,
                        },
                        colors,
                    )
                    .when(single, |card| {
                        card.min_h(px(if history { 98. } else { 100. }))
                    });
                    if history {
                        stack = stack.child(
                            div()
                                .bg(colors.surface_raised)
                                .border_1()
                                .border_color(colors.border)
                                .rounded(colors.radius("md"))
                                .overflow_hidden()
                                .child(card_el),
                        );
                    } else {
                        stack = stack.child(card_el);
                    }
                }
            }
        }
        stack
    }

    fn render_local_toasts(
        &self,
        colors: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.local_toasts.is_empty() {
            return None;
        }
        let pos = self
            .core
            .read(cx)
            .read(|s| s.settings.notifications.toast_position);
        let left = cx
            .try_global::<NotificationsGlobal>()
            .and_then(|global| global.center.upgrade())
            .map_or(px(12.), |center| center.read(cx).overlay_left(window));
        let (mut stack, anchor, point) =
            toast_stack("notification-test-local-toasts", pos, left, window, colors);
        for (ix, sample) in self.local_toasts.iter().enumerate() {
            let id = sample.item.id.clone();
            let id_act = id.clone();
            let id_dis = id.clone();
            let id_mute = id.clone();
            let weak_m = cx.entity().downgrade();
            let id_hov = id.clone();
            let weak_a = cx.entity().downgrade();
            let weak_d = cx.entity().downgrade();
            let weak_h = cx.entity().downgrade();
            stack = stack.child(render_notification_card(
                ("test-local-toast", ix),
                &sample.item,
                sample.artwork.as_ref(),
                &CardRenderOptions {
                    history: false,
                    show_unread_dot: true,
                    dimmed_read: false,
                    use_24_hour_time: true,
                    copied_details: false,
                    recovery_preview_only: true,
                },
                CardHandlers {
                    on_activate: Rc::new(move |_, cx| {
                        let _ = weak_a.update(cx, |v, cx| {
                            v.push_result(TestResultEntry {
                                label: v.labels.get(&id_act).cloned(),
                                outcome: ResultOutcome::Activated,
                                detail: None,
                            });
                            cx.notify();
                        });
                    }),
                    on_dismiss: Rc::new(move |_, cx| {
                        let _ = weak_d.update(cx, |v, cx| {
                            v.local_toast_timers.remove(&id_dis);
                            v.local_toasts.retain(|t| t.item.id != id_dis);
                            v.push_result(TestResultEntry {
                                label: v.labels.get(&id_dis).cloned(),
                                outcome: ResultOutcome::Dismissed,
                                detail: None,
                            });
                            cx.notify();
                        });
                    }),
                    on_mute: Rc::new(move |cx| {
                        let _ = weak_m.update(cx, |v, cx| {
                            v.local_toast_timers.remove(&id_mute);
                            v.local_toasts.retain(|t| t.item.id != id_mute);
                            v.push_result(TestResultEntry {
                                label: v.labels.get(&id_mute).cloned(),
                                outcome: ResultOutcome::Muted,
                                detail: None,
                            });
                            cx.notify();
                        });
                    }),
                    on_hover: Some(Rc::new(move |hovered, cx| {
                        let _ = weak_h.update(cx, |v, cx| {
                            v.set_local_toast_hovered(&id_hov, hovered, cx);
                        });
                    })),
                    on_copy_details: None,
                    on_open_logs: None,
                },
                colors,
            ));
        }
        Some(
            deferred(
                base::Positioner::corner(anchor, point)
                    .margin(px(0.))
                    .child(stack),
            )
            .priority(3)
            .into_any_element(),
        )
    }
}

impl Render for NotificationTestDialogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::http::pictures::begin_frame(window, cx);
        let colors = tokens(cx).clone();
        let prefs = self
            .core
            .read(cx)
            .read(|s| s.settings.notifications.clone());

        let mode_label = match self.mode {
            TestMode::Appearance => t("notifications.test.appearance"),
            TestMode::Delivery => t("notifications.test.delivery"),
        };
        let event_label = sample_notification(self.kind, "label", TestScenario::Normal)
            .item
            .title;
        let scenario_label = self.scenario.label();
        let delay_label = if self.delay_seconds == 0 {
            t("notifications.test.now")
        } else {
            let s = self.delay_seconds.to_string();
            t_args("notifications.test.seconds", &[("seconds", &s)])
        };
        let picker = |id| {
            crate::controls::button(id)
                .w_full()
                .h(px(34.))
                .px(px(10.))
                .bg(colors.surface_raised)
                .border_color(colors.border_strong)
                .rounded(colors.radius("sm"))
                .disabled(self.busy)
                .dropdown_caret(true)
                .font_weight(FontWeight::NORMAL)
        };

        let weak_mode = cx.entity().downgrade();
        let current_mode = self.mode;
        let mode_picker = picker("notif-test-mode")
            .label(mode_label)
            .accessibility_label(t("notifications.test.mode"))
            .accessible_menu(move |menu, _, _| {
                [
                    (TestMode::Appearance, t("notifications.test.appearance")),
                    (TestMode::Delivery, t("notifications.test.delivery")),
                ]
                .into_iter()
                .fold(menu, |menu, (value, label)| {
                    let weak = weak_mode.clone();
                    menu.item(
                        PopupMenuItem::new(label)
                            .checked(value == current_mode)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |v, cx| {
                                    v.mode = value;
                                    cx.notify();
                                });
                            }),
                    )
                })
            });

        let weak_event = cx.entity().downgrade();
        let current_kind = self.kind;
        let event_picker = picker("notif-test-event")
            .label(event_label)
            .accessibility_label(t("notifications.test.event"))
            .accessible_menu(move |menu, _, _| {
                ALL_NOTIFICATION_KINDS
                    .into_iter()
                    .fold(menu, |menu, candidate| {
                        let weak = weak_event.clone();
                        let label = sample_notification(candidate, "label", TestScenario::Normal)
                            .item
                            .title;
                        menu.item(
                            PopupMenuItem::new(label)
                                .checked(candidate == current_kind)
                                .on_click(move |_, _, cx| {
                                    let _ = weak.update(cx, |v, cx| {
                                        v.kind = candidate;
                                        v.rebuild_gallery(cx);
                                        cx.notify();
                                    });
                                }),
                        )
                    })
            });

        let weak_scenario = cx.entity().downgrade();
        let current_scenario = self.scenario;
        let scenario_picker = picker("notif-test-scenario")
            .label(scenario_label)
            .accessibility_label(t("notifications.test.scenario"))
            .accessible_menu(move |menu, _, _| {
                ALL_SCENARIOS.into_iter().fold(menu, |menu, candidate| {
                    let weak = weak_scenario.clone();
                    menu.item(
                        PopupMenuItem::new(candidate.label())
                            .checked(candidate == current_scenario)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |v, cx| {
                                    v.scenario = candidate;
                                    v.rebuild_gallery(cx);
                                    cx.notify();
                                });
                            }),
                    )
                })
            });

        let weak_delay = cx.entity().downgrade();
        let current_delay = self.delay_seconds;
        let delay_picker = picker("notif-test-delay")
            .label(delay_label)
            .accessibility_label(t("notifications.test.delay"))
            .accessible_menu(move |menu, _, _| {
                [0_u64, 5, 10].into_iter().fold(menu, |menu, secs| {
                    let weak = weak_delay.clone();
                    let label = if secs == 0 {
                        t("notifications.test.now")
                    } else {
                        let s = secs.to_string();
                        t_args("notifications.test.seconds", &[("seconds", &s)])
                    };
                    menu.item(
                        PopupMenuItem::new(label)
                            .checked(secs == current_delay)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |v, cx| {
                                    v.delay_seconds = secs;
                                    cx.notify();
                                });
                            }),
                    )
                })
            });

        let field = |label: String, control: AnyElement| {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(colors.space(2))
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(relative(1.45))
                        .text_color(colors.text)
                        .child(label),
                )
                .child(control)
        };

        let narrow = window.viewport_size().width <= px(600.);
        let fields = || {
            div()
                .flex()
                .gap(colors.space(3))
                .when(narrow, |row| row.flex_col())
        };
        let controls = div()
            .flex()
            .flex_col()
            .my(colors.space(4))
            .gap(colors.space(3))
            .child(
                fields()
                    .child(field(
                        t("notifications.test.mode"),
                        mode_picker.into_any_element(),
                    ))
                    .child(field(
                        t("notifications.test.event"),
                        event_picker.into_any_element(),
                    )),
            )
            .child(
                fields()
                    .child(field(
                        t("notifications.test.scenario"),
                        scenario_picker.into_any_element(),
                    ))
                    .child(field(
                        t("notifications.test.delay"),
                        delay_picker.into_any_element(),
                    )),
            );

        let ghost = |id| {
            crate::controls::button(id)
                .ghost()
                .h(px(32.))
                .px(colors.space(3))
                .border_1()
                .border_color(colors.border)
                .rounded(colors.radius("md"))
                .font_weight(FontWeight::MEDIUM)
        };
        let sound_for_selected = sound_for_kind(self.kind, &prefs.sounds);
        let volume = prefs.volume;
        let toolbar_1 = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(colors.space(2))
            .child(
                Switch::new("notif-test-hold")
                    .checked(self.hold)
                    .cursor_pointer()
                    .accessibility_label(t("notifications.test.hold"))
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.hold = *checked;
                        this.rebuild_gallery(cx);
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(colors.text)
                    .child(t("notifications.test.hold")),
            )
            .child(
                ghost("notif-test-replay")
                    .label(t("notifications.test.replay"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.rebuild_gallery(cx);
                        cx.notify();
                    })),
            )
            .child(
                ghost("notif-test-sound")
                    .label(t("notifications.test.sound"))
                    .on_click(move |_, _, _| {
                        play_notification_sound(&sound_for_selected, volume);
                    }),
            );

        let send_label = match self.mode {
            TestMode::Appearance => t("notifications.test.showDesktop"),
            TestMode::Delivery => t("notifications.test.send"),
        };
        let toolbar_2 = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(colors.space(2))
            .my(colors.space(3))
            .child(
                crate::controls::button("notif-test-send")
                    .primary()
                    .h(px(26.))
                    .px(colors.space(2))
                    .rounded(px(2.))
                    .bg(colors.surface_raised.blend(colors.text.opacity(0.33)))
                    .text_color(colors.text)
                    .disabled(self.busy)
                    .accessibility_label(send_label.clone())
                    .child(div().text_size(colors.font_size).child(send_label))
                    .on_click(cx.listener(|this, _, _, cx| this.send(cx))),
            )
            .when(self.busy, |row| {
                row.child(
                    ghost("notif-test-cancel")
                        .label(t("common.cancel"))
                        .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                )
            })
            .when_some(self.remaining_seconds, |row, secs| {
                let s = secs.to_string();
                row.child(
                    div()
                        .id("notif-test-countdown")
                        .role(Role::Status)
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(t_args("notifications.test.countdown", &[("seconds", &s)])),
                )
            });

        let surfaces = div()
            .id("notif-test-surfaces")
            .role(Role::Group)
            .aria_label(t("notifications.test.gallery"))
            .flex()
            .flex_wrap()
            .gap(colors.space(2))
            .py(colors.space(3))
            .border_b_1()
            .border_color(colors.border)
            .children(
                [
                    (
                        GallerySurface::Desktop,
                        "notifications.test.surface.desktop",
                    ),
                    (GallerySurface::Toast, "notifications.test.surface.toast"),
                    (
                        GallerySurface::History,
                        "notifications.test.surface.history",
                    ),
                ]
                .into_iter()
                .enumerate()
                .map(|(ix, (surf, key))| {
                    let active = self.surface == surf;
                    crate::controls::button(("notif-test-surf", ix))
                        .ghost()
                        .h(px(32.))
                        .px(colors.space(3))
                        .border_1()
                        .border_color(if active {
                            colors.border_strong
                        } else {
                            colors.border
                        })
                        .when(active, |button| button.bg(colors.surface_raised))
                        .selected(active)
                        .toggled(active)
                        .label(t(key))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.surface = surf;
                            this.sync_gallery_timers(cx);
                            cx.notify();
                        }))
                }),
            );

        let results_head = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(colors.space(2))
            .pt(colors.space(3))
            .border_t_1()
            .border_color(colors.border)
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(colors.text)
                    .child(t("notifications.test.results")),
            )
            .child(
                ghost("notif-test-reset")
                    .label(t("notifications.test.reset"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.cancel(cx);
                        this.results.clear();
                        this.cooldown.clear();
                        this.rebuild_gallery(cx);
                        cx.notify();
                    })),
            );

        let mut results_list = div()
            .id("notif-test-results")
            .role(Role::Log)
            .aria_label(t("notifications.test.results"))
            .flex()
            .flex_col()
            .my(px(13.))
            .max_h(px(160.))
            .text_size(px(13.))
            .line_height(relative(1.45))
            .overflow_y_scrollbar();
        let result_row = |text_color| {
            div()
                .flex()
                .items_start()
                .gap(colors.space(2))
                .py(px(3.))
                .text_color(text_color)
                .child(div().w(colors.space(2)).flex_none().child("•"))
        };

        if self.results.is_empty() {
            results_list =
                results_list.child(result_row(colors.muted).child(t("notifications.test.waiting")));
        } else {
            for entry in &self.results {
                let mut line = String::new();
                if let Some(ref label) = entry.label {
                    line.push_str(label);
                    line.push_str(": ");
                }
                let label_end = line.len();
                line.push_str(&t(entry.outcome.i18n_key()));
                if let Some(ref detail) = entry.detail {
                    line.push(' ');
                    line.push_str(detail);
                }
                let text = StyledText::new(line).with_highlights((label_end > 0).then_some((
                    0..label_end,
                    HighlightStyle {
                        font_weight: Some(FontWeight::BOLD),
                        ..Default::default()
                    },
                )));
                results_list = results_list
                    .child(result_row(colors.text).child(div().flex_1().min_w_0().child(text)));
            }
        }

        div()
            .id("notification-test-dialog-body")
            .flex()
            .flex_col()
            .max_h((window.viewport_size().height * 0.85 - px(50.)).max(px(0.)))
            .overflow_y_scrollbar()
            .child(
                div()
                    .id("notification-test-heading")
                    .role(Role::Heading)
                    .aria_level(2)
                    .aria_label(t("notifications.test.title"))
                    .pr(px(32.))
                    .mb(colors.space(2))
                    .text_size(px(18.))
                    .line_height(relative(1.45))
                    .font_weight(FontWeight::BOLD)
                    .child(t("notifications.test.title")),
            )
            .child(
                div()
                    .text_size(colors.font_size)
                    .line_height(relative(1.45))
                    .text_color(colors.muted)
                    .child(t("notifications.test.help")),
            )
            .child(controls)
            .child(toolbar_1)
            .child(toolbar_2)
            .child(surfaces)
            .child(self.render_gallery(&colors, cx))
            .child(results_head)
            .child(results_list)
            .children(self.render_local_toasts(&colors, window, cx))
    }
}
