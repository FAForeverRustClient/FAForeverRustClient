//! Notifications settings panel and per-event delivery matrix.
//!
//! Ports `NotificationsSettingsSection.tsx` and `NotificationDeliverySettings.tsx`.

use crate::menu::AccessibleMenu;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;

use faf_domain::state::settings::{
    NotificationDeliveryPatch, NotificationDeliveryPatches, NotificationPreferencesPatch,
    NotificationSoundChoicesPatch, MAX_NOTIFICATION_HISTORY_LIFETIME_SECONDS,
    MAX_NOTIFICATION_REPEAT_COOLDOWN_SECONDS,
};
use faf_domain::state::{
    DesktopNotificationStyle, NotificationKind, NotificationPreferences, NotificationSound,
    SettingsCommand, ToastPosition,
};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::Core;
use crate::i18n::{t, t_args};
use crate::notifications::platform::{display_label, enumerate_displays, NotificationDisplay};
use crate::notifications::sound::{forget_custom_sounds, play_notification_sound};
use crate::notifications::test_dialog::open_test_dialog;
use crate::theme::{icon, Tokens};

use super::controls::{
    choice_menu, number_stepper, plain_error, setting_row, setting_switch, settings_group,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum AnnounceMode {
    SoundAndPopup,
    PopupOnly,
    SoundOnly,
}

impl AnnounceMode {
    fn from_prefs(prefs: &NotificationPreferences) -> Self {
        if !prefs.popup {
            Self::SoundOnly
        } else if prefs.sound {
            Self::SoundAndPopup
        } else {
            Self::PopupOnly
        }
    }

    fn label(self) -> String {
        match self {
            Self::SoundAndPopup => t("settings.notifications.announce.soundAndPopup"),
            Self::PopupOnly => t("settings.notifications.announce.popupOnly"),
            Self::SoundOnly => t("settings.notifications.announce.soundOnly"),
        }
    }

    fn patch(self) -> NotificationPreferencesPatch {
        let (sound, popup) = match self {
            Self::SoundAndPopup => (true, true),
            Self::PopupOnly => (false, true),
            Self::SoundOnly => (true, false),
        };
        NotificationPreferencesPatch {
            sound: Some(sound),
            popup: Some(popup),
            ..Default::default()
        }
    }
}

const TOAST_POSITIONS_IN_CLIENT: [ToastPosition; 4] = [
    ToastPosition::BottomLeft,
    ToastPosition::BottomRight,
    ToastPosition::TopLeft,
    ToastPosition::TopRight,
];

const TOAST_POSITIONS_DESKTOP: [ToastPosition; 4] = [
    ToastPosition::BottomRight,
    ToastPosition::BottomLeft,
    ToastPosition::TopRight,
    ToastPosition::TopLeft,
];

fn toast_position_label(pos: ToastPosition) -> String {
    match pos {
        ToastPosition::BottomLeft => t("settings.notifications.toastPosition.bottomLeft"),
        ToastPosition::BottomRight => t("settings.notifications.toastPosition.bottomRight"),
        ToastPosition::TopLeft => t("settings.notifications.toastPosition.topLeft"),
        ToastPosition::TopRight => t("settings.notifications.toastPosition.topRight"),
    }
}

fn desktop_style_label(style: DesktopNotificationStyle) -> String {
    match style {
        DesktopNotificationStyle::Popup => t("settings.notifications.desktopStyle.popup"),
        DesktopNotificationStyle::System => t("settings.notifications.desktopStyle.system"),
    }
}

fn shipped_sounds() -> Vec<(NotificationSound, String)> {
    vec![
        (
            NotificationSound::Silent,
            t("settings.notifications.sound.silent"),
        ),
        (
            NotificationSound::Soft,
            t("settings.notifications.sound.soft"),
        ),
        (
            NotificationSound::Chime,
            t("settings.notifications.sound.chime"),
        ),
        (
            NotificationSound::Ping,
            t("settings.notifications.sound.ping"),
        ),
        (
            NotificationSound::Alert,
            t("settings.notifications.sound.alert"),
        ),
        (
            NotificationSound::FafMatch,
            t("settings.notifications.sound.fafMatch"),
        ),
    ]
}

fn sound_label(sound: &NotificationSound, custom_sounds: &[String]) -> String {
    match sound {
        NotificationSound::Silent => t("settings.notifications.sound.silent"),
        NotificationSound::Soft => t("settings.notifications.sound.soft"),
        NotificationSound::Chime => t("settings.notifications.sound.chime"),
        NotificationSound::Ping => t("settings.notifications.sound.ping"),
        NotificationSound::Alert => t("settings.notifications.sound.alert"),
        NotificationSound::FafMatch => t("settings.notifications.sound.fafMatch"),
        NotificationSound::Custom(name) => {
            if custom_sounds.iter().any(|s| s == name) {
                name.clone()
            } else {
                t_args("settings.notifications.sound.missing", &[("name", name)])
            }
        }
    }
}

const DELIVERY_EVENTS: [(NotificationKind, &str); 14] = [
    (
        NotificationKind::MatchFound,
        "settings.notifications.matchFound",
    ),
    (
        NotificationKind::DraftTurn,
        "settings.notifications.draftTurn",
    ),
    (
        NotificationKind::PrivateMessage,
        "settings.notifications.privateMessages",
    ),
    (NotificationKind::Mention, "settings.notifications.mentions"),
    (
        NotificationKind::FriendOnline,
        "settings.notifications.friendOnline",
    ),
    (
        NotificationKind::FriendOffline,
        "settings.notifications.friendOffline",
    ),
    (
        NotificationKind::FriendPlaying,
        "settings.notifications.friendPlaying",
    ),
    (
        NotificationKind::FriendJoinedGame,
        "settings.notifications.friendJoinedGame",
    ),
    (
        NotificationKind::NewCustomGame,
        "settings.notifications.newGames",
    ),
    (
        NotificationKind::GameFull,
        "settings.notifications.gameFull",
    ),
    (
        NotificationKind::GameLaunched,
        "settings.notifications.gameLaunched",
    ),
    (
        NotificationKind::ReviewReminder,
        "settings.notifications.reviewReminder",
    ),
    (
        NotificationKind::PartyInvite,
        "settings.notifications.partyInvites",
    ),
    (
        NotificationKind::MapGenerated,
        "settings.notifications.mapGenerated",
    ),
];

/// Compute effective per-event delivery with all global switches on, matching
/// `EventDeliverySettings` in `NotificationDeliverySettings.tsx` and
/// `NotificationKind::raises_os_notification` in `faf-domain`.
pub fn effective_event_delivery(
    kind: NotificationKind,
    prefs: &NotificationPreferences,
) -> (bool, bool, bool) {
    let ov = prefs.delivery.get(&kind);
    let enabled = kind != NotificationKind::DraftTurn || prefs.draft_turn;
    let sound = enabled && ov.and_then(|d| d.sound).unwrap_or(true);
    let popup = enabled && ov.and_then(|d| d.popup).unwrap_or(true);
    let desktop = enabled
        && ov
            .and_then(|d| d.desktop)
            .unwrap_or(prefs.desktop_all_kinds || kind.raises_os_notification());
    (sound, popup, desktop)
}

pub struct NotificationsUiState {
    pub volume_slider: Entity<SliderState>,
    pub volume_draft: u8,
    pub custom_sounds: Vec<String>,
    pub sound_path_input: Entity<InputState>,
    pub sound_error: String,
    pub desktop_monitor_input: Entity<InputState>,
    pub displays: Vec<NotificationDisplay>,
    pub delivery_open: bool,
    pub _subscriptions: Vec<Subscription>,
}

impl NotificationsUiState {
    pub fn new(
        core: Entity<Core>,
        prefs: &NotificationPreferences,
        visible: bool,
        window: &mut Window,
        cx: &mut Context<super::SettingsView>,
    ) -> Self {
        let volume_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(100.0)
                .step(1.0)
                .default_value(f32::from(prefs.volume))
        });
        let sound_path_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("settings.notifications.sound.pickTitle"))
        });
        let desktop_monitor_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("settings.notifications.primaryMonitor"))
                .default_value(prefs.desktop_monitor.clone().unwrap_or_default())
        });

        let mut subs = Vec::new();
        let core_vol = core.clone();
        subs.push(cx.subscribe(
            &volume_slider,
            move |this, _, event: &SliderEvent, cx| match *event {
                SliderEvent::Change(val) => {
                    this.notifications_ui.volume_draft = val.end().round().clamp(0.0, 100.0) as u8;
                    cx.notify();
                }
                SliderEvent::Release(val) => {
                    let vol = val.end().round().clamp(0.0, 100.0) as u8;
                    this.notifications_ui.volume_draft = vol;
                    dispatch_notifications(
                        &core_vol,
                        NotificationPreferencesPatch {
                            volume: Some(vol),
                            ..Default::default()
                        },
                        cx,
                    );
                    play_notification_sound(&NotificationSound::Chime, vol);
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &sound_path_input,
            window,
            |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. }
                    if input.update(cx, |state, cx| {
                        state.marked_text_range(window, cx).is_none()
                    }) =>
                {
                    this.import_notification_sound_from_input(false, window, cx);
                }
                _ => {}
            },
        ));
        let core_mon = core.clone();
        subs.push(cx.subscribe_in(
            &desktop_monitor_input,
            window,
            move |_, input, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. })
                    && input.update(cx, |state, cx| {
                        state.marked_text_range(window, cx).is_none()
                    })
                {
                    let trimmed = input.read(cx).value().trim().to_string();
                    let next = (!trimmed.is_empty()).then_some(trimmed);
                    dispatch_notifications(
                        &core_mon,
                        NotificationPreferencesPatch {
                            desktop_monitor: Some(next),
                            ..Default::default()
                        },
                        cx,
                    );
                }
            },
        ));

        let (custom_sounds, displays) = if visible {
            (
                faf_app::infra::notification_sounds::list_sounds().unwrap_or_default(),
                enumerate_displays(),
            )
        } else {
            Default::default()
        };

        Self {
            volume_slider,
            volume_draft: prefs.volume,
            custom_sounds,
            sound_path_input,
            sound_error: String::new(),
            desktop_monitor_input,
            displays,
            delivery_open: false,
            _subscriptions: subs,
        }
    }

    pub fn reload_custom_sounds(&mut self) {
        forget_custom_sounds();
        self.custom_sounds = faf_app::infra::notification_sounds::list_sounds().unwrap_or_default();
        self.displays = enumerate_displays();
    }

    pub fn sync_from_state(
        &mut self,
        prefs: &NotificationPreferences,
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.volume_draft != prefs.volume {
            self.volume_draft = prefs.volume;
            self.volume_slider.update(cx, |slider, cx| {
                slider.set_value(f32::from(prefs.volume), window, cx)
            });
        }
        let persisted_mon = prefs.desktop_monitor.as_deref().unwrap_or("");
        if self.desktop_monitor_input.read(cx).value() != persisted_mon {
            let value = persisted_mon.to_string();
            self.desktop_monitor_input
                .update(cx, |input, cx| input.set_value(value, window, cx));
        }
    }

    pub fn refresh_placeholders(&self, window: &mut Window, cx: &mut App) {
        self.sound_path_input.update(cx, |input, cx| {
            input.set_placeholder(t("settings.notifications.sound.pickTitle"), window, cx);
        });
        self.desktop_monitor_input.update(cx, |input, cx| {
            input.set_placeholder(t("settings.notifications.primaryMonitor"), window, cx);
        });
    }
}

/// Import the sound whose path is in the field, and play it once added, as
/// the web client does after a pick.
fn add_typed_sound(
    this: &mut super::SettingsView,
    window: &mut Window,
    cx: &mut Context<super::SettingsView>,
) {
    this.import_notification_sound_from_input(true, window, cx);
}

pub fn import_custom_sound_path(path: &str) -> Result<String, String> {
    let trimmed = path.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return Err("no file path entered".to_string());
    }
    faf_app::infra::notification_sounds::import_sound(Path::new(trimmed))
}

fn dispatch_notifications(core: &Entity<Core>, patch: NotificationPreferencesPatch, cx: &App) {
    core.read(cx).dispatch(SettingsCommand::PatchNotifications {
        patch: Box::new(patch),
    });
}

#[allow(clippy::too_many_arguments)]
fn sound_choice(
    id: &'static str,
    value: &NotificationSound,
    volume: u8,
    disabled: bool,
    what: String,
    custom_sounds: &[String],
    on_change: impl Fn(NotificationSound, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let mut choices = shipped_sounds();
    if let NotificationSound::Custom(chosen) = value {
        if !custom_sounds.iter().any(|s| s == chosen) {
            choices.push((
                value.clone(),
                t_args("settings.notifications.sound.missing", &[("name", chosen)]),
            ));
        }
    }
    for name in custom_sounds {
        choices.push((NotificationSound::Custom(name.clone()), name.clone()));
    }
    let current = sound_label(value, custom_sounds);
    let aria = t_args("settings.notifications.soundFor", &[("what", &what)]);
    let on_change = Rc::new(on_change);
    let selected = value.clone();
    crate::controls::button(id)
        .min_w(px(148.))
        .max_w(px(220.))
        .h(px(32.))
        .icon(icon("volume").size(px(14.)))
        .label(current)
        .accessibility_label(aria)
        .disabled(disabled)
        .dropdown_caret(true)
        .font_weight(FontWeight::NORMAL)
        .accessible_menu(move |menu, _, _| {
            choices.iter().fold(menu, |menu, (choice, text)| {
                let select = on_change.clone();
                let choice = choice.clone();
                let is_selected = choice == selected;
                menu.item(
                    PopupMenuItem::new(text.clone())
                        .checked(is_selected)
                        .on_click(move |_, window, cx| {
                            select(choice.clone(), window, cx);
                            play_notification_sound(&choice, volume);
                        }),
                )
            })
        })
}

fn multi_queue_picker(
    id: &'static str,
    label: String,
    options: Vec<(String, String)>,
    selected: Vec<String>,
    disabled: bool,
    on_toggle: impl Fn(String, bool, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let summary = if selected.is_empty() {
        t("settings.notifications.queueOpponentOff")
    } else if options.iter().all(|(value, _)| selected.contains(value)) {
        t("settings.notifications.queueOpponentAll")
    } else {
        options
            .iter()
            .filter(|(v, _)| selected.contains(v))
            .map(|(_, l)| l.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let on_toggle = Rc::new(on_toggle);
    crate::controls::button(id)
        .min_w(px(220.))
        .h(px(32.))
        .label(summary.clone())
        .accessibility_label(format!("{label}: {summary}"))
        .disabled(disabled)
        .dropdown_caret(true)
        .font_weight(FontWeight::NORMAL)
        .accessible_menu(move |menu, _, _| {
            options.iter().fold(menu, |menu, (val, text)| {
                let checked = selected.contains(val);
                let toggle = on_toggle.clone();
                let val = val.clone();
                menu.item(
                    PopupMenuItem::new(text.clone())
                        .checked(checked)
                        .on_click(move |_, window, cx| toggle(val.clone(), !checked, window, cx)),
                )
            })
        })
}

#[allow(clippy::too_many_arguments)]
fn sound_and_switch_row(
    id_prefix: &'static str,
    label: String,
    hint: Option<String>,
    checked: bool,
    enabled_global: bool,
    mute: bool,
    volume: u8,
    sound: &NotificationSound,
    custom_sounds: &[String],
    on_sound: impl Fn(NotificationSound, &mut Window, &mut App) + 'static,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
    colors: &Tokens,
) -> AnyElement {
    let controls = div()
        .flex()
        .items_center()
        .gap(colors.space(2))
        .child(sound_choice(
            id_prefix,
            sound,
            volume,
            mute || !checked,
            label.clone(),
            custom_sounds,
            on_sound,
        ))
        .child(setting_switch(
            SharedString::from(format!("{id_prefix}-sw")),
            checked,
            !enabled_global,
            label.clone(),
            on_toggle,
        ));
    setting_row(label, hint, None, None, controls, colors).into_any_element()
}

pub fn render_notifications_panels(
    view: &super::SettingsView,
    colors: &Tokens,
    cx: &mut Context<super::SettingsView>,
) -> Vec<AnyElement> {
    let core = &view.core;
    let prefs = &view.settings.notifications;
    let custom_sounds = &view.notifications_ui.custom_sounds;
    let mute = !prefs.enabled || !prefs.sound;

    // Group 1: Global controls
    let mut group1: Vec<AnyElement> = Vec::new();
    let core_en = core.clone();
    group1.push(
        setting_row(
            t("settings.notifications.enabled"),
            None,
            None,
            None,
            setting_switch(
                "settings-notif-enabled",
                prefs.enabled,
                false,
                t("settings.notifications.enabled"),
                move |enabled, _, cx| {
                    dispatch_notifications(
                        &core_en,
                        NotificationPreferencesPatch {
                            enabled: Some(enabled),
                            ..Default::default()
                        },
                        cx,
                    );
                },
            ),
            colors,
        )
        .into_any_element(),
    );

    let mode = AnnounceMode::from_prefs(prefs);
    let core_an = core.clone();
    group1.push(
        setting_row(
            t("settings.notifications.announce"),
            Some(t("settings.notifications.announceHint")),
            None,
            None,
            choice_menu(
                "settings-notif-announce",
                mode.label(),
                t("settings.notifications.announce"),
                vec![
                    (
                        AnnounceMode::SoundAndPopup,
                        AnnounceMode::SoundAndPopup.label(),
                    ),
                    (AnnounceMode::PopupOnly, AnnounceMode::PopupOnly.label()),
                    (AnnounceMode::SoundOnly, AnnounceMode::SoundOnly.label()),
                ],
                mode,
                !prefs.enabled,
                220.,
                move |next, _, cx| dispatch_notifications(&core_an, next.patch(), cx),
            ),
            colors,
        )
        .into_any_element(),
    );

    let core_dur = core.clone();
    group1.push(
        setting_row(
            t("settings.notifications.duration"),
            Some(t("settings.notifications.durationHint")),
            None,
            None,
            number_stepper(
                "settings-notif-duration",
                u32::from(prefs.toast_duration_seconds),
                2,
                60,
                1,
                !prefs.enabled,
                t("settings.notifications.duration"),
                move |seconds, _, cx| {
                    dispatch_notifications(
                        &core_dur,
                        NotificationPreferencesPatch {
                            toast_duration_seconds: Some(seconds.clamp(2, 60) as u16),
                            ..Default::default()
                        },
                        cx,
                    );
                },
                colors,
            ),
            colors,
        )
        .into_any_element(),
    );

    let core_cd = core.clone();
    group1.push(
        setting_row(
            t("settings.notifications.repeatCooldown"),
            Some(t("settings.notifications.repeatCooldownHint")),
            None,
            None,
            number_stepper(
                "settings-notif-cooldown",
                u32::from(prefs.repeat_cooldown_seconds),
                0,
                u32::from(MAX_NOTIFICATION_REPEAT_COOLDOWN_SECONDS),
                1,
                !prefs.enabled,
                t("settings.notifications.repeatCooldown"),
                move |seconds, _, cx| {
                    dispatch_notifications(
                        &core_cd,
                        NotificationPreferencesPatch {
                            repeat_cooldown_seconds: Some(
                                seconds.min(u32::from(MAX_NOTIFICATION_REPEAT_COOLDOWN_SECONDS))
                                    as u16,
                            ),
                            ..Default::default()
                        },
                        cx,
                    );
                },
                colors,
            ),
            colors,
        )
        .into_any_element(),
    );

    let core_hl = core.clone();
    group1.push(
        setting_row(
            t("settings.notifications.historyLifetime"),
            Some(t("settings.notifications.historyLifetimeHint")),
            None,
            None,
            number_stepper(
                "settings-notif-history-lifetime",
                prefs.history_lifetime_seconds,
                0,
                MAX_NOTIFICATION_HISTORY_LIFETIME_SECONDS,
                60,
                !prefs.enabled,
                t("settings.notifications.historyLifetime"),
                move |seconds, _, cx| {
                    dispatch_notifications(
                        &core_hl,
                        NotificationPreferencesPatch {
                            history_lifetime_seconds: Some(
                                seconds.min(MAX_NOTIFICATION_HISTORY_LIFETIME_SECONDS),
                            ),
                            ..Default::default()
                        },
                        cx,
                    );
                },
                colors,
            ),
            colors,
        )
        .into_any_element(),
    );

    // Group 2: Sound
    let mut group2: Vec<AnyElement> = Vec::new();
    if !view.notifications_ui.sound_error.is_empty() {
        let reason = plain_error(&view.notifications_ui.sound_error);
        group2.push(
            div()
                .id("settings-notif-sound-error")
                .role(Role::Alert)
                .py(colors.space(2))
                .text_size(px(12.))
                .text_color(colors.color("error-text"))
                .child(t_args(
                    "settings.notifications.sound.importFailed",
                    &[("reason", &reason)],
                ))
                .into_any_element(),
        );
    }

    let vol_control = div()
        .flex()
        .items_center()
        .gap(colors.space(3))
        .child(
            div().w(px(140.)).child(
                crate::views::replays::slider::ReplaySlider::single(
                    view.notifications_ui.volume_slider.clone(),
                    t("settings.notifications.volumeAria"),
                )
                .disabled(mute),
            ),
        )
        .child(
            div()
                .min_w(px(40.))
                .text_right()
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(format!("{}%", view.notifications_ui.volume_draft)),
        );
    group2.push(
        setting_row(
            t("settings.notifications.volume"),
            None,
            None,
            None,
            vol_control,
            colors,
        )
        .into_any_element(),
    );

    // Custom sounds: the list and "Add a sound file", which opens the native
    // dialog, as the web row. The picked path goes through the same import as
    // a typed one.
    let volume = prefs.volume;
    let mut sound_list = div().flex().flex_col().gap(px(6.)).min_w(px(260.));
    for (ix, name) in custom_sounds.iter().enumerate() {
        let rm_name = name.clone();
        let preview_name = name.clone();
        sound_list = sound_list.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(colors.space(2))
                .px(colors.space(2))
                .py(px(3.))
                .bg(colors.surface_raised)
                .border_1()
                .border_color(colors.border)
                .rounded(colors.radius("sm"))
                .child(
                    crate::controls::button(("settings-sound-play", ix))
                        .ghost()
                        .h(px(26.))
                        .flex_1()
                        .min_w_0()
                        .label(name.clone())
                        .accessibility_label(t_args(
                            "settings.notifications.sound.preview",
                            &[("name", name)],
                        ))
                        .on_click(move |_, _, _| {
                            play_notification_sound(
                                &NotificationSound::Custom(preview_name.clone()),
                                volume,
                            );
                        }),
                )
                .child(
                    crate::controls::button(("settings-sound-rm", ix))
                        .ghost()
                        .small()
                        .size(px(24.))
                        .icon(icon("close").size(px(13.)))
                        .accessibility_label(t_args(
                            "settings.notifications.sound.remove",
                            &[("name", name)],
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            forget_custom_sounds();
                            this.remove_notification_sound(rm_name.clone(), cx);
                        })),
                ),
        );
    }
    sound_list = sound_list.child(
        div().flex().justify_end().child(
            crate::controls::button("settings-sound-browse")
                .h(px(34.))
                .label(t("settings.notifications.sound.add"))
                .on_click(cx.listener(|_, _, window, cx| {
                    let pick =
                        crate::file_picker::Pick::file(t("settings.notifications.sound.pickTitle"))
                            .filter(
                                t("settings.notifications.sound.pickFilter"),
                                &["wav", "mp3", "ogg", "flac", "m4a"],
                            );
                    crate::file_picker::pick(pick, window, cx, |this, path, window, cx| {
                        let path = path.to_string_lossy().into_owned();
                        this.notifications_ui
                            .sound_path_input
                            .update(cx, |input, cx| input.set_value(path, window, cx));
                        add_typed_sound(this, window, cx);
                    });
                })),
        ),
    );
    group2.push(
        setting_row(
            t("settings.notifications.sound.yours"),
            Some(t("settings.notifications.sound.yoursHint")),
            None,
            None,
            sound_list,
            colors,
        )
        .into_any_element(),
    );

    let core_other = core.clone();
    group2.push(
        setting_row(
            t("settings.notifications.otherSounds"),
            Some(t("settings.notifications.otherSoundsHint")),
            None,
            None,
            sound_choice(
                "settings-sound-other",
                &prefs.sounds.other,
                prefs.volume,
                mute,
                t("settings.notifications.otherSounds"),
                custom_sounds,
                move |other, _, cx| {
                    dispatch_notifications(
                        &core_other,
                        NotificationPreferencesPatch {
                            sounds: Some(NotificationSoundChoicesPatch {
                                other: Some(other),
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                        cx,
                    );
                },
            ),
            colors,
        )
        .into_any_element(),
    );

    // Group 3: Desktop notifications
    let mut group3: Vec<AnyElement> = Vec::new();
    let desktop_off = !prefs.enabled || !prefs.desktop;
    let core_dk = core.clone();
    group3.push(
        setting_row(
            t("settings.notifications.desktop"),
            None,
            None,
            None,
            setting_switch(
                "settings-notif-desktop",
                prefs.desktop,
                !prefs.enabled,
                t("settings.notifications.desktop"),
                move |desktop, _, cx| {
                    dispatch_notifications(
                        &core_dk,
                        NotificationPreferencesPatch {
                            desktop: Some(desktop),
                            ..Default::default()
                        },
                        cx,
                    );
                },
            ),
            colors,
        )
        .into_any_element(),
    );

    let core_da = core.clone();
    group3.push(
        setting_row(
            t("settings.notifications.desktopAllKinds"),
            Some(t("settings.notifications.desktopAllKindsHint")),
            None,
            None,
            setting_switch(
                "settings-notif-desktop-all",
                prefs.desktop_all_kinds,
                desktop_off,
                t("settings.notifications.desktopAllKinds"),
                move |desktop_all_kinds, _, cx| {
                    dispatch_notifications(
                        &core_da,
                        NotificationPreferencesPatch {
                            desktop_all_kinds: Some(desktop_all_kinds),
                            ..Default::default()
                        },
                        cx,
                    );
                },
            ),
            colors,
        )
        .into_any_element(),
    );

    let core_ds = core.clone();
    let core_test = core.clone();
    group3.push(
        setting_row(
            t("settings.notifications.desktopStyle"),
            Some(t("settings.notifications.desktopStyleHint")),
            None,
            None,
            div()
                .flex()
                .items_center()
                .gap(colors.space(2))
                .child(choice_menu(
                    "settings-notif-desktop-style",
                    desktop_style_label(prefs.desktop_style),
                    t("settings.notifications.desktopStyle"),
                    vec![
                        (
                            DesktopNotificationStyle::Popup,
                            desktop_style_label(DesktopNotificationStyle::Popup),
                        ),
                        (
                            DesktopNotificationStyle::System,
                            desktop_style_label(DesktopNotificationStyle::System),
                        ),
                    ],
                    prefs.desktop_style,
                    desktop_off,
                    220.,
                    move |desktop_style, _, cx| {
                        dispatch_notifications(
                            &core_ds,
                            NotificationPreferencesPatch {
                                desktop_style: Some(desktop_style),
                                ..Default::default()
                            },
                            cx,
                        );
                    },
                ))
                .child(
                    crate::controls::button("settings-notif-test")
                        .ghost()
                        .h(px(32.))
                        .label(t("notifications.test.open"))
                        .on_click(move |_, window, cx| {
                            open_test_dialog(core_test.clone(), window, cx);
                        }),
                ),
            colors,
        )
        .into_any_element(),
    );

    if prefs.desktop_style == DesktopNotificationStyle::Popup {
        let displays = &view.notifications_ui.displays;
        let monitor_control: AnyElement = if displays.is_empty() {
            div()
                .w(px(220.))
                .child(
                    Input::new(&view.notifications_ui.desktop_monitor_input)
                        .small()
                        .min_h(px(32.))
                        .bg(colors.bg)
                        .text_size(crate::text_scale::body())
                        .disabled(desktop_off)
                        .aria_label(t("settings.notifications.desktopMonitor")),
                )
                .into_any_element()
        } else {
            let primary_label = t("settings.notifications.primaryMonitor");
            let mut choices: Vec<(Option<String>, String)> = vec![(None, primary_label.clone())];
            if let Some(saved) = prefs.desktop_monitor.as_ref() {
                if !displays.iter().any(|d| &d.name == saved) {
                    choices.push((Some(saved.clone()), display_label(saved)));
                }
            }
            for display in displays {
                let mut label = display_label(&display.name);
                if display.primary {
                    label = format!("{label} ({primary_label})");
                }
                choices.push((Some(display.name.clone()), label));
            }
            let current_label = match prefs.desktop_monitor.as_ref() {
                None => primary_label,
                Some(name) => choices
                    .iter()
                    .find(|(val, _)| val.as_deref() == Some(name.as_str()))
                    .map(|(_, label)| label.clone())
                    .unwrap_or_else(|| display_label(name)),
            };
            let core_dm = core.clone();
            choice_menu(
                "settings-notif-desktop-monitor",
                current_label,
                t("settings.notifications.desktopMonitor"),
                choices,
                prefs.desktop_monitor.clone(),
                desktop_off,
                220.,
                move |desktop_monitor, _, cx| {
                    dispatch_notifications(
                        &core_dm,
                        NotificationPreferencesPatch {
                            desktop_monitor: Some(desktop_monitor),
                            ..Default::default()
                        },
                        cx,
                    );
                },
            )
            .into_any_element()
        };
        group3.push(
            setting_row(
                t("settings.notifications.desktopMonitor"),
                None,
                None,
                None,
                monitor_control,
                colors,
            )
            .into_any_element(),
        );

        let core_dp = core.clone();
        group3.push(
            setting_row(
                t("settings.notifications.desktopPosition"),
                None,
                None,
                None,
                choice_menu(
                    "settings-notif-desktop-pos",
                    toast_position_label(prefs.desktop_position),
                    t("settings.notifications.desktopPosition"),
                    TOAST_POSITIONS_DESKTOP
                        .into_iter()
                        .map(|p| (p, toast_position_label(p)))
                        .collect(),
                    prefs.desktop_position,
                    desktop_off,
                    220.,
                    move |desktop_position, _, cx| {
                        dispatch_notifications(
                            &core_dp,
                            NotificationPreferencesPatch {
                                desktop_position: Some(desktop_position),
                                ..Default::default()
                            },
                            cx,
                        );
                    },
                ),
                colors,
            )
            .into_any_element(),
        );
    }

    let core_nf = core.clone();
    group3.push(
        setting_row(
            t("settings.notifications.whenFocused"),
            None,
            None,
            None,
            setting_switch(
                "settings-notif-when-focused",
                prefs.notify_when_focused,
                desktop_off,
                t("settings.notifications.whenFocused"),
                move |notify_when_focused, _, cx| {
                    dispatch_notifications(
                        &core_nf,
                        NotificationPreferencesPatch {
                            notify_when_focused: Some(notify_when_focused),
                            ..Default::default()
                        },
                        cx,
                    );
                },
            ),
            colors,
        )
        .into_any_element(),
    );

    let core_ft = core.clone();
    group3.push(
        setting_row(
            t("settings.notifications.flashTaskbar"),
            Some(t("settings.notifications.flashTaskbarHint")),
            None,
            None,
            setting_switch(
                "settings-notif-flash-taskbar",
                prefs.flash_taskbar,
                !prefs.enabled,
                t("settings.notifications.flashTaskbar"),
                move |flash_taskbar, _, cx| {
                    dispatch_notifications(
                        &core_ft,
                        NotificationPreferencesPatch {
                            flash_taskbar: Some(flash_taskbar),
                            ..Default::default()
                        },
                        cx,
                    );
                },
            ),
            colors,
        )
        .into_any_element(),
    );

    // Group 4: In the client
    let core_tp = core.clone();
    let group4 = vec![setting_row(
        t("settings.notifications.toastPositionLabel"),
        None,
        None,
        None,
        choice_menu(
            "settings-notif-toast-pos",
            toast_position_label(prefs.toast_position),
            t("settings.notifications.toastPositionLabel"),
            TOAST_POSITIONS_IN_CLIENT
                .into_iter()
                .map(|p| (p, toast_position_label(p)))
                .collect(),
            prefs.toast_position,
            !prefs.enabled,
            220.,
            move |toast_position, _, cx| {
                dispatch_notifications(
                    &core_tp,
                    NotificationPreferencesPatch {
                        toast_position: Some(toast_position),
                        ..Default::default()
                    },
                    cx,
                );
            },
        ),
        colors,
    )
    .into_any_element()];

    // Group 5: Games
    let mut group5: Vec<AnyElement> = Vec::new();
    let c1 = core.clone();
    let c2 = core.clone();
    group5.push(sound_and_switch_row(
        "settings-notif-match-found",
        t("settings.notifications.matchFound"),
        None,
        prefs.match_found,
        prefs.enabled,
        mute,
        prefs.volume,
        &prefs.sounds.match_found,
        custom_sounds,
        move |match_found, _, cx| {
            dispatch_notifications(
                &c1,
                NotificationPreferencesPatch {
                    sounds: Some(NotificationSoundChoicesPatch {
                        match_found: Some(match_found),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
            );
        },
        move |match_found, _, cx| {
            dispatch_notifications(
                &c2,
                NotificationPreferencesPatch {
                    match_found: Some(match_found),
                    ..Default::default()
                },
                cx,
            );
        },
        colors,
    ));

    let c1 = core.clone();
    let c2 = core.clone();
    group5.push(sound_and_switch_row(
        "settings-notif-party",
        t("settings.notifications.partyInvites"),
        None,
        prefs.party_invites,
        prefs.enabled,
        mute,
        prefs.volume,
        &prefs.sounds.party_invite,
        custom_sounds,
        move |party_invite, _, cx| {
            dispatch_notifications(
                &c1,
                NotificationPreferencesPatch {
                    sounds: Some(NotificationSoundChoicesPatch {
                        party_invite: Some(party_invite),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
            );
        },
        move |party_invites, _, cx| {
            dispatch_notifications(
                &c2,
                NotificationPreferencesPatch {
                    party_invites: Some(party_invites),
                    ..Default::default()
                },
                cx,
            );
        },
        colors,
    ));

    // Queue opponent alerts multi-select
    let mut opp_options: Vec<(String, String)> = view
        .matchmaker_queues
        .iter()
        .map(|q| {
            (
                q.queue_name.clone(),
                format!("{} vs {}", q.team_size, q.team_size),
            )
        })
        .collect();
    for name in &prefs.queue_opponent_queues {
        if !opp_options.iter().any(|(v, _)| v == name) {
            opp_options.push((name.clone(), name.clone()));
        }
    }
    let core_qo = core.clone();
    let core_qs = core.clone();
    // Nothing stored is every queue, so all of them are ticked.
    let all_opp: Vec<String> = opp_options.iter().map(|(name, _)| name.clone()).collect();
    let current_opp = if prefs.queue_opponent_queues.is_empty() {
        all_opp.clone()
    } else {
        prefs.queue_opponent_queues.clone()
    };
    group5.push(
        setting_row(
            t("settings.notifications.queueOpponent"),
            Some(t("settings.notifications.queueOpponentHint")),
            None,
            None,
            div()
                .flex()
                .items_center()
                .gap(colors.space(2))
                .child(multi_queue_picker(
                    "settings-notif-queue-opponent",
                    t("settings.notifications.queueOpponent"),
                    opp_options,
                    current_opp.clone(),
                    !prefs.enabled || !prefs.queue_opponent,
                    move |queue_name, add, _, cx| {
                        let mut next = current_opp.clone();
                        if add {
                            if !next.contains(&queue_name) {
                                next.push(queue_name);
                            }
                        } else {
                            next.retain(|q| q != &queue_name);
                        }
                        // Unticking the last queue switches the event off; all of
                        // them are stored as none, so a later one is included.
                        let patch = if next.is_empty() {
                            NotificationPreferencesPatch {
                                queue_opponent: Some(false),
                                ..Default::default()
                            }
                        } else {
                            if all_opp.iter().all(|name| next.contains(name)) {
                                next.clear();
                            }
                            NotificationPreferencesPatch {
                                queue_opponent_queues: Some(next),
                                ..Default::default()
                            }
                        };
                        dispatch_notifications(&core_qo, patch, cx);
                    },
                ))
                .child(setting_switch(
                    "settings-notif-queue-opponent-sw",
                    prefs.queue_opponent,
                    !prefs.enabled,
                    t("settings.notifications.queueOpponent"),
                    move |queue_opponent, _, cx| {
                        dispatch_notifications(
                            &core_qs,
                            NotificationPreferencesPatch {
                                queue_opponent: Some(queue_opponent),
                                ..Default::default()
                            },
                            cx,
                        );
                    },
                )),
            colors,
        )
        .into_any_element(),
    );

    // Map pool alerts multi-select (stores muted queues)
    let mut mp_options: Vec<(String, String)> = view
        .matchmaker_queues
        .iter()
        .map(|q| {
            (
                q.queue_name.clone(),
                format!("{} vs {}", q.team_size, q.team_size),
            )
        })
        .collect();
    for name in &prefs.map_pool_muted_queues {
        if !mp_options.iter().any(|(v, _)| v == name) {
            mp_options.push((name.clone(), name.clone()));
        }
    }
    let announced_mp: Vec<String> = mp_options
        .iter()
        .map(|(v, _)| v.clone())
        .filter(|name| !prefs.map_pool_muted_queues.contains(name))
        .collect();
    let current_muted = prefs.map_pool_muted_queues.clone();
    let core_mp = core.clone();
    group5.push(
        setting_row(
            t("settings.notifications.mapPool"),
            None,
            None,
            None,
            multi_queue_picker(
                "settings-notif-map-pool",
                t("settings.notifications.mapPool"),
                mp_options,
                announced_mp,
                !prefs.enabled,
                move |queue_name, announce, _, cx| {
                    let mut muted = current_muted.clone();
                    if announce {
                        muted.retain(|q| q != &queue_name);
                    } else if !muted.contains(&queue_name) {
                        muted.push(queue_name);
                    }
                    dispatch_notifications(
                        &core_mp,
                        NotificationPreferencesPatch {
                            map_pool_muted_queues: Some(muted),
                            ..Default::default()
                        },
                        cx,
                    );
                },
            ),
            colors,
        )
        .into_any_element(),
    );

    let c1 = core.clone();
    let c2 = core.clone();
    group5.push(sound_and_switch_row(
        "settings-notif-draft-turn",
        t("settings.notifications.draftTurn"),
        Some(t("settings.notifications.draftTurnHint")),
        prefs.draft_turn,
        prefs.enabled,
        mute,
        prefs.volume,
        &prefs.sounds.draft_turn,
        custom_sounds,
        move |draft_turn, _, cx| {
            dispatch_notifications(
                &c1,
                NotificationPreferencesPatch {
                    sounds: Some(NotificationSoundChoicesPatch {
                        draft_turn: Some(draft_turn),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
            );
        },
        move |draft_turn, _, cx| {
            dispatch_notifications(
                &c2,
                NotificationPreferencesPatch {
                    draft_turn: Some(draft_turn),
                    ..Default::default()
                },
                cx,
            );
        },
        colors,
    ));

    let c1 = core.clone();
    let c2 = core.clone();
    group5.push(sound_and_switch_row(
        "settings-notif-game-full",
        t("settings.notifications.gameFull"),
        None,
        prefs.game_full,
        prefs.enabled,
        mute,
        prefs.volume,
        &prefs.sounds.game_full,
        custom_sounds,
        move |game_full, _, cx| {
            dispatch_notifications(
                &c1,
                NotificationPreferencesPatch {
                    sounds: Some(NotificationSoundChoicesPatch {
                        game_full: Some(game_full),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
            );
        },
        move |game_full, _, cx| {
            dispatch_notifications(
                &c2,
                NotificationPreferencesPatch {
                    game_full: Some(game_full),
                    ..Default::default()
                },
                cx,
            );
        },
        colors,
    ));

    let core_gfr = core.clone();
    group5.push(
        setting_row(
            t("settings.notifications.gameFullRepeats"),
            Some(t("settings.notifications.gameFullRepeatsHint")),
            None,
            None,
            setting_switch(
                "settings-notif-game-full-repeats",
                prefs.game_full_repeats,
                !prefs.enabled || !prefs.game_full,
                t("settings.notifications.gameFullRepeats"),
                move |game_full_repeats, _, cx| {
                    dispatch_notifications(
                        &core_gfr,
                        NotificationPreferencesPatch {
                            game_full_repeats: Some(game_full_repeats),
                            ..Default::default()
                        },
                        cx,
                    );
                },
            ),
            colors,
        )
        .into_any_element(),
    );

    let c1 = core.clone();
    let c2 = core.clone();
    group5.push(sound_and_switch_row(
        "settings-notif-game-launched",
        t("settings.notifications.gameLaunched"),
        None,
        prefs.game_launched,
        prefs.enabled,
        mute,
        prefs.volume,
        &prefs.sounds.game_launched,
        custom_sounds,
        move |game_launched, _, cx| {
            dispatch_notifications(
                &c1,
                NotificationPreferencesPatch {
                    sounds: Some(NotificationSoundChoicesPatch {
                        game_launched: Some(game_launched),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
            );
        },
        move |game_launched, _, cx| {
            dispatch_notifications(
                &c2,
                NotificationPreferencesPatch {
                    game_launched: Some(game_launched),
                    ..Default::default()
                },
                cx,
            );
        },
        colors,
    ));

    let c1 = core.clone();
    let c2 = core.clone();
    group5.push(sound_and_switch_row(
        "settings-notif-review",
        t("settings.notifications.reviewReminder"),
        Some(t("settings.notifications.reviewReminderHint")),
        prefs.review_reminder,
        prefs.enabled,
        mute,
        prefs.volume,
        &prefs.sounds.review_reminder,
        custom_sounds,
        move |review_reminder, _, cx| {
            dispatch_notifications(
                &c1,
                NotificationPreferencesPatch {
                    sounds: Some(NotificationSoundChoicesPatch {
                        review_reminder: Some(review_reminder),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
            );
        },
        move |review_reminder, _, cx| {
            dispatch_notifications(
                &c2,
                NotificationPreferencesPatch {
                    review_reminder: Some(review_reminder),
                    ..Default::default()
                },
                cx,
            );
        },
        colors,
    ));

    let c1 = core.clone();
    let c2 = core.clone();
    group5.push(sound_and_switch_row(
        "settings-notif-new-games",
        t("settings.notifications.newGames"),
        Some(t("settings.notifications.newGamesHint")),
        prefs.new_custom_games,
        prefs.enabled,
        mute,
        prefs.volume,
        &prefs.sounds.new_custom_game,
        custom_sounds,
        move |new_custom_game, _, cx| {
            dispatch_notifications(
                &c1,
                NotificationPreferencesPatch {
                    sounds: Some(NotificationSoundChoicesPatch {
                        new_custom_game: Some(new_custom_game),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
            );
        },
        move |new_custom_games, _, cx| {
            dispatch_notifications(
                &c2,
                NotificationPreferencesPatch {
                    new_custom_games: Some(new_custom_games),
                    ..Default::default()
                },
                cx,
            );
        },
        colors,
    ));

    let core_fgo = core.clone();
    group5.push(
        setting_row(
            t("settings.notifications.friendsGamesOnly"),
            Some(t("settings.notifications.friendsGamesOnlyHint")),
            None,
            None,
            setting_switch(
                "settings-notif-friends-games-only",
                prefs.new_custom_games_friends_only,
                !prefs.enabled || !prefs.new_custom_games,
                t("settings.notifications.friendsGamesOnly"),
                move |new_custom_games_friends_only, _, cx| {
                    dispatch_notifications(
                        &core_fgo,
                        NotificationPreferencesPatch {
                            new_custom_games_friends_only: Some(new_custom_games_friends_only),
                            ..Default::default()
                        },
                        cx,
                    );
                },
            ),
            colors,
        )
        .into_any_element(),
    );

    let core_mg = core.clone();
    group5.push(
        setting_row(
            t("settings.notifications.mapGenerated"),
            None,
            None,
            None,
            setting_switch(
                "settings-notif-map-generated",
                prefs.map_generated,
                !prefs.enabled,
                t("settings.notifications.mapGenerated"),
                move |map_generated, _, cx| {
                    dispatch_notifications(
                        &core_mg,
                        NotificationPreferencesPatch {
                            map_generated: Some(map_generated),
                            ..Default::default()
                        },
                        cx,
                    );
                },
            ),
            colors,
        )
        .into_any_element(),
    );

    // Group 6: Chat notifications
    let mut group6: Vec<AnyElement> = Vec::new();
    let c1 = core.clone();
    let c2 = core.clone();
    group6.push(sound_and_switch_row(
        "settings-notif-pm",
        t("settings.notifications.privateMessages"),
        None,
        prefs.private_messages,
        prefs.enabled,
        mute,
        prefs.volume,
        &prefs.sounds.private_message,
        custom_sounds,
        move |private_message, _, cx| {
            dispatch_notifications(
                &c1,
                NotificationPreferencesPatch {
                    sounds: Some(NotificationSoundChoicesPatch {
                        private_message: Some(private_message),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
            );
        },
        move |private_messages, _, cx| {
            dispatch_notifications(
                &c2,
                NotificationPreferencesPatch {
                    private_messages: Some(private_messages),
                    ..Default::default()
                },
                cx,
            );
        },
        colors,
    ));

    let c1 = core.clone();
    let c2 = core.clone();
    group6.push(sound_and_switch_row(
        "settings-notif-mentions",
        t("settings.notifications.mentions"),
        None,
        prefs.mentions,
        prefs.enabled,
        mute,
        prefs.volume,
        &prefs.sounds.mention,
        custom_sounds,
        move |mention, _, cx| {
            dispatch_notifications(
                &c1,
                NotificationPreferencesPatch {
                    sounds: Some(NotificationSoundChoicesPatch {
                        mention: Some(mention),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
            );
        },
        move |mentions, _, cx| {
            dispatch_notifications(
                &c2,
                NotificationPreferencesPatch {
                    mentions: Some(mentions),
                    ..Default::default()
                },
                cx,
            );
        },
        colors,
    ));

    let core_at = core.clone();
    group6.push(
        setting_row(
            t("settings.notifications.requireAt"),
            Some(t("settings.notifications.requireAtHint")),
            None,
            None,
            setting_switch(
                "settings-notif-require-at",
                prefs.mentions_require_at,
                !prefs.enabled || !prefs.mentions,
                t("settings.notifications.requireAt"),
                move |mentions_require_at, _, cx| {
                    dispatch_notifications(
                        &core_at,
                        NotificationPreferencesPatch {
                            mentions_require_at: Some(mentions_require_at),
                            ..Default::default()
                        },
                        cx,
                    );
                },
            ),
            colors,
        )
        .into_any_element(),
    );

    // Group 7: Community
    let mut group7: Vec<AnyElement> = Vec::new();
    let c1 = core.clone();
    let c2 = core.clone();
    group7.push(sound_and_switch_row(
        "settings-notif-friend-on",
        t("settings.notifications.friendOnline"),
        None,
        prefs.friend_online,
        prefs.enabled,
        mute,
        prefs.volume,
        &prefs.sounds.friend_online,
        custom_sounds,
        move |friend_online, _, cx| {
            dispatch_notifications(
                &c1,
                NotificationPreferencesPatch {
                    sounds: Some(NotificationSoundChoicesPatch {
                        friend_online: Some(friend_online),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
            );
        },
        move |friend_online, _, cx| {
            dispatch_notifications(
                &c2,
                NotificationPreferencesPatch {
                    friend_online: Some(friend_online),
                    ..Default::default()
                },
                cx,
            );
        },
        colors,
    ));

    let c1 = core.clone();
    let c2 = core.clone();
    group7.push(sound_and_switch_row(
        "settings-notif-friend-off",
        t("settings.notifications.friendOffline"),
        None,
        prefs.friend_offline,
        prefs.enabled,
        mute,
        prefs.volume,
        &prefs.sounds.friend_offline,
        custom_sounds,
        move |friend_offline, _, cx| {
            dispatch_notifications(
                &c1,
                NotificationPreferencesPatch {
                    sounds: Some(NotificationSoundChoicesPatch {
                        friend_offline: Some(friend_offline),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
            );
        },
        move |friend_offline, _, cx| {
            dispatch_notifications(
                &c2,
                NotificationPreferencesPatch {
                    friend_offline: Some(friend_offline),
                    ..Default::default()
                },
                cx,
            );
        },
        colors,
    ));

    let c1 = core.clone();
    let c2 = core.clone();
    group7.push(sound_and_switch_row(
        "settings-notif-friend-play",
        t("settings.notifications.friendPlaying"),
        None,
        prefs.friend_playing,
        prefs.enabled,
        mute,
        prefs.volume,
        &prefs.sounds.friend_playing,
        custom_sounds,
        move |friend_playing, _, cx| {
            dispatch_notifications(
                &c1,
                NotificationPreferencesPatch {
                    sounds: Some(NotificationSoundChoicesPatch {
                        friend_playing: Some(friend_playing),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
            );
        },
        move |friend_playing, _, cx| {
            dispatch_notifications(
                &c2,
                NotificationPreferencesPatch {
                    friend_playing: Some(friend_playing),
                    ..Default::default()
                },
                cx,
            );
        },
        colors,
    ));

    let core_fr = core.clone();
    group7.push(
        setting_row(
            t("settings.notifications.friendReplayReady"),
            None,
            None,
            None,
            setting_switch(
                "settings-notif-friend-replay",
                prefs.friend_replay_ready,
                !prefs.enabled,
                t("settings.notifications.friendReplayReady"),
                move |friend_replay_ready, _, cx| {
                    dispatch_notifications(
                        &core_fr,
                        NotificationPreferencesPatch {
                            friend_replay_ready: Some(friend_replay_ready),
                            ..Default::default()
                        },
                        cx,
                    );
                },
            ),
            colors,
        )
        .into_any_element(),
    );

    let c1 = core.clone();
    let c2 = core.clone();
    group7.push(sound_and_switch_row(
        "settings-notif-friend-joined",
        t("settings.notifications.friendJoinedGame"),
        None,
        prefs.friend_joined_game,
        prefs.enabled,
        mute,
        prefs.volume,
        &prefs.sounds.friend_joined_game,
        custom_sounds,
        move |friend_joined_game, _, cx| {
            dispatch_notifications(
                &c1,
                NotificationPreferencesPatch {
                    sounds: Some(NotificationSoundChoicesPatch {
                        friend_joined_game: Some(friend_joined_game),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
            );
        },
        move |friend_joined_game, _, cx| {
            dispatch_notifications(
                &c2,
                NotificationPreferencesPatch {
                    friend_joined_game: Some(friend_joined_game),
                    ..Default::default()
                },
                cx,
            );
        },
        colors,
    ));

    if view.streams_available {
        let core_sl = core.clone();
        group7.push(
            setting_row(
                t("settings.notifications.streamLive"),
                None,
                None,
                None,
                setting_switch(
                    "settings-notif-stream-live",
                    prefs.stream_live,
                    !prefs.enabled,
                    t("settings.notifications.streamLive"),
                    move |stream_live, _, cx| {
                        dispatch_notifications(
                            &core_sl,
                            NotificationPreferencesPatch {
                                stream_live: Some(stream_live),
                                ..Default::default()
                            },
                            cx,
                        );
                    },
                ),
                colors,
            )
            .into_any_element(),
        );
    }

    // Group 8: Collapsible Per-event delivery table
    let delivery_group = render_delivery_group(view, colors, cx);

    vec![
        settings_group("settings-group-notif-general", None, group1, colors).into_any_element(),
        settings_group(
            "settings-group-notif-sound",
            Some(t("settings.notifications.group.sound")),
            group2,
            colors,
        )
        .into_any_element(),
        settings_group(
            "settings-group-notif-desktop",
            Some(t("settings.notifications.group.desktop")),
            group3,
            colors,
        )
        .into_any_element(),
        settings_group(
            "settings-group-notif-inclient",
            Some(t("settings.notifications.group.inClient")),
            group4,
            colors,
        )
        .into_any_element(),
        settings_group(
            "settings-group-notif-games",
            Some(t("settings.notifications.group.games")),
            group5,
            colors,
        )
        .into_any_element(),
        settings_group(
            "settings-group-notif-chat",
            Some(t("settings.notifications.group.chat")),
            group6,
            colors,
        )
        .into_any_element(),
        settings_group(
            "settings-group-notif-community",
            Some(t("settings.notifications.group.community")),
            group7,
            colors,
        )
        .into_any_element(),
        delivery_group.into_any_element(),
    ]
}

fn render_delivery_group(
    view: &super::SettingsView,
    colors: &Tokens,
    cx: &mut Context<super::SettingsView>,
) -> Stateful<Div> {
    let core = &view.core;
    let prefs = &view.settings.notifications;
    let open = view.notifications_ui.delivery_open;

    let summary = div()
        .id("settings-notif-delivery-toggle")
        .role(Role::Button)
        .aria_label(t("settings.notifications.delivery"))
        .tab_index(0)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(24.))
        .min_h(px(56.))
        .py(px(12.))
        .cursor_pointer()
        .on_click(cx.listener(|this, _, _, cx| {
            this.notifications_ui.delivery_open = !this.notifications_ui.delivery_open;
            cx.notify();
        }))
        .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                this.notifications_ui.delivery_open = !this.notifications_ui.delivery_open;
                cx.notify();
                cx.stop_propagation();
            }
        }))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(colors.space(1))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.text)
                        .child(t("settings.notifications.delivery")),
                )
                .child(
                    div()
                        .max_w(px(520.))
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(t("settings.notifications.deliveryHint")),
                ),
        )
        .child(
            div()
                .text_color(colors.muted)
                .child(icon(if open { "chevronUp" } else { "chevronDown" }).size(px(16.))),
        );

    let mut content = div().flex().flex_col().child(summary);
    if open {
        let header = div()
            .flex()
            .items_center()
            .h(px(32.))
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.muted)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(t("settings.notifications.delivery.event")),
            )
            .child(
                div()
                    .w(px(88.))
                    .text_center()
                    .child(t("settings.notifications.delivery.sound")),
            )
            .child(
                div()
                    .w(px(88.))
                    .text_center()
                    .child(t("settings.notifications.delivery.popup")),
            )
            .child(
                div()
                    .w(px(88.))
                    .text_center()
                    .child(t("settings.notifications.delivery.desktop")),
            )
            .child(div().w(px(72.)));

        let mut table = div().flex().flex_col().pb(colors.space(3)).child(header);
        for (ix, (kind, label_key)) in DELIVERY_EVENTS.into_iter().enumerate() {
            let label = t(label_key);
            let has_override = prefs.delivery.contains_key(&kind);
            let (eff_sound, eff_popup, eff_desktop) = effective_event_delivery(kind, prefs);

            let core_s = core.clone();
            let core_p = core.clone();
            let core_d = core.clone();
            let core_r = core.clone();

            let row = div()
                .flex()
                .items_center()
                .h(px(44.))
                .border_t_1()
                .border_color(colors.border)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(13.))
                        .text_color(colors.text)
                        .child(label.clone()),
                )
                .child(
                    div()
                        .w(px(88.))
                        .flex()
                        .justify_center()
                        .child(setting_switch(
                            ("settings-deliv-s", ix),
                            eff_sound,
                            !prefs.enabled,
                            format!("{label}: {}", t("settings.notifications.delivery.sound")),
                            move |checked, _, cx| {
                                let mut events = BTreeMap::new();
                                events.insert(
                                    kind,
                                    Some(NotificationDeliveryPatch {
                                        sound: Some(Some(checked)),
                                        ..Default::default()
                                    }),
                                );
                                dispatch_notifications(
                                    &core_s,
                                    NotificationPreferencesPatch {
                                        delivery: Some(NotificationDeliveryPatches {
                                            replace: None,
                                            events,
                                        }),
                                        ..Default::default()
                                    },
                                    cx,
                                );
                            },
                        )),
                )
                .child(
                    div()
                        .w(px(88.))
                        .flex()
                        .justify_center()
                        .child(setting_switch(
                            ("settings-deliv-p", ix),
                            eff_popup,
                            !prefs.enabled,
                            format!("{label}: {}", t("settings.notifications.delivery.popup")),
                            move |checked, _, cx| {
                                let mut events = BTreeMap::new();
                                events.insert(
                                    kind,
                                    Some(NotificationDeliveryPatch {
                                        popup: Some(Some(checked)),
                                        ..Default::default()
                                    }),
                                );
                                dispatch_notifications(
                                    &core_p,
                                    NotificationPreferencesPatch {
                                        delivery: Some(NotificationDeliveryPatches {
                                            replace: None,
                                            events,
                                        }),
                                        ..Default::default()
                                    },
                                    cx,
                                );
                            },
                        )),
                )
                .child(
                    div()
                        .w(px(88.))
                        .flex()
                        .justify_center()
                        .child(setting_switch(
                            ("settings-deliv-d", ix),
                            eff_desktop,
                            !prefs.enabled,
                            format!("{label}: {}", t("settings.notifications.delivery.desktop")),
                            move |checked, _, cx| {
                                let mut events = BTreeMap::new();
                                events.insert(
                                    kind,
                                    Some(NotificationDeliveryPatch {
                                        desktop: Some(Some(checked)),
                                        ..Default::default()
                                    }),
                                );
                                dispatch_notifications(
                                    &core_d,
                                    NotificationPreferencesPatch {
                                        delivery: Some(NotificationDeliveryPatches {
                                            replace: None,
                                            events,
                                        }),
                                        ..Default::default()
                                    },
                                    cx,
                                );
                            },
                        )),
                )
                .child(
                    div()
                        .w(px(72.))
                        .flex()
                        .justify_end()
                        .when(has_override, |d| {
                            d.child(
                                crate::controls::button(("settings-deliv-reset", ix))
                                    .ghost()
                                    .small()
                                    .label(t("settings.notifications.inherit"))
                                    .on_click(move |_, _, cx| {
                                        let mut events = BTreeMap::new();
                                        events.insert(kind, None);
                                        dispatch_notifications(
                                            &core_r,
                                            NotificationPreferencesPatch {
                                                delivery: Some(NotificationDeliveryPatches {
                                                    replace: None,
                                                    events,
                                                }),
                                                ..Default::default()
                                            },
                                            cx,
                                        );
                                    }),
                            )
                        }),
                );
            table = table.child(row);
        }
        content = content.child(table);
    }

    settings_group(
        "settings-group-notif-delivery",
        None,
        vec![content.into_any_element()],
        colors,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::rust_2021::test;

    #[test]
    fn effective_delivery_respects_os_rules_and_overrides() {
        let mut prefs = NotificationPreferences::default();
        assert_eq!(
            effective_event_delivery(NotificationKind::MatchFound, &prefs),
            (true, true, true)
        );
        assert_eq!(
            effective_event_delivery(NotificationKind::FriendOnline, &prefs),
            (true, true, false)
        );
        // Draft turn defaults off, so effective delivery is all false until enabled.
        assert_eq!(
            effective_event_delivery(NotificationKind::DraftTurn, &prefs),
            (false, false, false)
        );
        prefs.draft_turn = true;
        assert_eq!(
            effective_event_delivery(NotificationKind::DraftTurn, &prefs),
            (true, true, true)
        );
        prefs.desktop_all_kinds = true;
        assert_eq!(
            effective_event_delivery(NotificationKind::FriendOnline, &prefs),
            (true, true, true)
        );
    }
}
