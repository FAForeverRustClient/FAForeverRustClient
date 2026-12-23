//! Chat settings panel.
//!
//! Ports `ui/src/features/settings/ChatSettingsSection.tsx`.

use faf_domain::state::settings::{ChatPreferencesPatch, PreferenceList};
use faf_domain::state::{ChatPreferences, SettingsCommand};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::Core;
use crate::i18n::{t, t_args};
use crate::theme::{icon, Tokens};

use super::controls::{choice_menu, setting_block, setting_row, setting_switch, settings_group};

const VISIBLE_HISTORY_OPTIONS: [u16; 3] = [100, 250, 500];

pub struct ChatUiState {
    pub font_size_slider: Entity<SliderState>,
    pub sender_width_slider: Entity<SliderState>,
    pub font_size_draft: u16,
    pub sender_width_draft: u16,
    pub channel_input: Entity<InputState>,
    pub _subscriptions: Vec<Subscription>,
}

impl ChatUiState {
    pub fn new(
        core: Entity<Core>,
        chat: &ChatPreferences,
        window: &mut Window,
        cx: &mut Context<super::SettingsView>,
    ) -> Self {
        let font_size = if chat.font_size == 0 {
            13
        } else {
            chat.font_size.clamp(11, 22)
        };
        let sender_width = if chat.sender_width == 0 {
            116
        } else {
            chat.sender_width.clamp(64, 260)
        };

        let font_size_slider = cx.new(|_| {
            SliderState::new()
                .min(11.0)
                .max(22.0)
                .step(1.0)
                .default_value(f32::from(font_size))
        });
        let sender_width_slider = cx.new(|_| {
            SliderState::new()
                .min(64.0)
                .max(260.0)
                .step(4.0)
                .default_value(f32::from(sender_width))
        });
        let channel_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("settings.chat.channel")));

        let mut subs = Vec::new();
        let core_fs = core.clone();
        subs.push(cx.subscribe(
            &font_size_slider,
            move |this, _, event: &SliderEvent, cx| match *event {
                SliderEvent::Change(val) => {
                    this.chat_ui.font_size_draft = val.end().round().clamp(11.0, 22.0) as u16;
                    cx.notify();
                }
                SliderEvent::Release(val) => {
                    let size = val.end().round().clamp(11.0, 22.0) as u16;
                    this.chat_ui.font_size_draft = size;
                    core_fs.read(cx).dispatch(SettingsCommand::PatchChat {
                        patch: Box::new(ChatPreferencesPatch {
                            font_size: Some(size),
                            ..Default::default()
                        }),
                    });
                    cx.notify();
                }
            },
        ));

        let core_sw = core.clone();
        subs.push(cx.subscribe(
            &sender_width_slider,
            move |this, _, event: &SliderEvent, cx| match *event {
                SliderEvent::Change(val) => {
                    this.chat_ui.sender_width_draft = val.end().round().clamp(64.0, 260.0) as u16;
                    cx.notify();
                }
                SliderEvent::Release(val) => {
                    let width = val.end().round().clamp(64.0, 260.0) as u16;
                    this.chat_ui.sender_width_draft = width;
                    core_sw.read(cx).dispatch(SettingsCommand::PatchChat {
                        patch: Box::new(ChatPreferencesPatch {
                            sender_width: Some(width),
                            ..Default::default()
                        }),
                    });
                    cx.notify();
                }
            },
        ));

        subs.push(cx.subscribe_in(
            &channel_input,
            window,
            |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. }
                    if input.update(cx, |state, cx| {
                        state.marked_text_range(window, cx).is_none()
                    }) =>
                {
                    this.add_auto_join_channel(window, cx);
                }
                _ => {}
            },
        ));

        Self {
            font_size_slider,
            sender_width_slider,
            font_size_draft: font_size,
            sender_width_draft: sender_width,
            channel_input,
            _subscriptions: subs,
        }
    }

    pub fn sync_from_state(&mut self, chat: &ChatPreferences, window: &mut Window, cx: &mut App) {
        let fs = if chat.font_size == 0 {
            13
        } else {
            chat.font_size.clamp(11, 22)
        };
        if self.font_size_draft != fs {
            self.font_size_draft = fs;
            self.font_size_slider
                .update(cx, |slider, cx| slider.set_value(f32::from(fs), window, cx));
        }
        let sw = if chat.sender_width == 0 {
            116
        } else {
            chat.sender_width.clamp(64, 260)
        };
        if self.sender_width_draft != sw {
            self.sender_width_draft = sw;
            self.sender_width_slider
                .update(cx, |slider, cx| slider.set_value(f32::from(sw), window, cx));
        }
    }

    pub fn refresh_placeholders(&self, window: &mut Window, cx: &mut App) {
        self.channel_input.update(cx, |input, cx| {
            input.set_placeholder(t("settings.chat.channel"), window, cx);
        });
    }
}

fn dispatch_chat(core: &Entity<Core>, patch: ChatPreferencesPatch, cx: &App) {
    core.read(cx).dispatch(SettingsCommand::PatchChat {
        patch: Box::new(patch),
    });
}

pub fn render_chat_panels(
    view: &super::SettingsView,
    colors: &Tokens,
    cx: &mut Context<super::SettingsView>,
) -> Vec<AnyElement> {
    let core = &view.core;
    let prefs = &view.settings.chat;

    let mut group1: Vec<AnyElement> = Vec::new();

    // Font size slider
    let fs_control = div()
        .flex()
        .items_center()
        .gap(colors.space(3))
        .child(
            div()
                .w(px(140.))
                .child(crate::views::replays::slider::ReplaySlider::single(
                    view.chat_ui.font_size_slider.clone(),
                    t("settings.chat.fontSize"),
                )),
        )
        .child(
            div()
                .min_w(px(48.))
                .text_right()
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(format!("{} px", view.chat_ui.font_size_draft)),
        );
    group1.push(
        setting_row(
            t("settings.chat.fontSize"),
            None,
            None,
            None,
            fs_control,
            colors,
        )
        .into_any_element(),
    );

    // Sender width slider
    let sw_control = div()
        .flex()
        .items_center()
        .gap(colors.space(3))
        .child(
            div()
                .w(px(140.))
                .child(crate::views::replays::slider::ReplaySlider::single(
                    view.chat_ui.sender_width_slider.clone(),
                    t("settings.chat.senderWidth"),
                )),
        )
        .child(
            div()
                .min_w(px(48.))
                .text_right()
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(format!("{} px", view.chat_ui.sender_width_draft)),
        );
    group1.push(
        setting_row(
            t("settings.chat.senderWidth"),
            Some(t("settings.chat.senderWidthHint")),
            None,
            None,
            sw_control,
            colors,
        )
        .into_any_element(),
    );

    // Message timestamps
    let core_ts = core.clone();
    group1.push(
        setting_row(
            t("settings.chat.messageTimestamps"),
            None,
            None,
            None,
            setting_switch(
                "settings-chat-timestamps",
                prefs.show_timestamps,
                false,
                t("settings.chat.messageTimestamps"),
                move |show_timestamps, _, cx| {
                    dispatch_chat(
                        &core_ts,
                        ChatPreferencesPatch {
                            show_timestamps: Some(show_timestamps),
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

    // 24-hour time
    let core_24 = core.clone();
    group1.push(
        setting_row(
            t("settings.chat.24HourTime"),
            None,
            None,
            None,
            setting_switch(
                "settings-chat-24h",
                prefs.use_24_hour_time,
                !prefs.show_timestamps,
                t("settings.chat.24HourTime"),
                move |use_24_hour_time, _, cx| {
                    dispatch_chat(
                        &core_24,
                        ChatPreferencesPatch {
                            use_24_hour_time: Some(use_24_hour_time),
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

    // Show joins and parts
    let core_jp = core.clone();
    group1.push(
        setting_row(
            t("settings.chat.showJoinsParts"),
            None,
            None,
            None,
            setting_switch(
                "settings-chat-joins-parts",
                prefs.show_joins_parts,
                false,
                t("settings.chat.showJoinsParts"),
                move |show_joins_parts, _, cx| {
                    dispatch_chat(
                        &core_jp,
                        ChatPreferencesPatch {
                            show_joins_parts: Some(show_joins_parts),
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

    // Hide foe messages
    let core_foe = core.clone();
    group1.push(
        setting_row(
            t("settings.chat.hideFoeMessages"),
            None,
            None,
            None,
            setting_switch(
                "settings-chat-hide-foes",
                prefs.hide_foe_messages,
                false,
                t("settings.chat.hideFoeMessages"),
                move |hide_foe_messages, _, cx| {
                    dispatch_chat(
                        &core_foe,
                        ChatPreferencesPatch {
                            hide_foe_messages: Some(hide_foe_messages),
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

    // Muted players (only shown when non-empty)
    if !prefs.muted_players.is_empty() {
        let chips = div()
            .id("settings-chat-muted-list")
            .role(Role::List)
            .aria_label(t("settings.chat.mutedPlayers"))
            .flex()
            .flex_wrap()
            .gap(colors.space(2))
            .pt(colors.space(1))
            .children(prefs.muted_players.iter().enumerate().map(|(ix, player)| {
                let name = player.clone();
                let core_unmute = core.clone();
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_h(px(28.))
                    .pl(px(10.))
                    .pr(px(5.))
                    .bg(colors.surface_raised)
                    .rounded(colors.radius("pill"))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.text)
                            .child(name.clone()),
                    )
                    .child(
                        crate::controls::button(("settings-unmute", ix))
                            .ghost()
                            .xsmall()
                            .size(px(20.))
                            .icon(icon("close").size(px(12.)))
                            .accessibility_label(t_args(
                                "settings.chat.unmutePlayer",
                                &[("name", &name)],
                            ))
                            .on_click(move |_, _, cx| {
                                core_unmute
                                    .read(cx)
                                    .dispatch(SettingsCommand::SetListMember {
                                        list: PreferenceList::MutedPlayers,
                                        value: name.clone(),
                                        member: false,
                                    });
                            }),
                    )
            }));
        group1.push(
            setting_block(colors)
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.text)
                        .child(t("settings.chat.mutedLabel")),
                )
                .child(
                    div()
                        .max_w(px(520.))
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(t("settings.chat.mutedHint")),
                )
                .child(chips)
                .into_any_element(),
        );
    }

    // Visible history limit
    let core_vh = core.clone();
    let history_label = |count: u16| {
        let s = count.to_string();
        t_args("settings.chat.visibleHistoryOption", &[("count", &s)])
    };
    let history_choices: Vec<(u16, String)> = VISIBLE_HISTORY_OPTIONS
        .into_iter()
        .map(|c| (c, history_label(c)))
        .collect();
    group1.push(
        setting_row(
            t("settings.chat.visibleHistory"),
            Some(t("settings.chat.visibleHistoryHint")),
            None,
            None,
            choice_menu(
                "settings-chat-history",
                history_label(prefs.visible_message_limit),
                t("settings.chat.visibleChatHistory"),
                history_choices,
                prefs.visible_message_limit,
                false,
                220.,
                move |visible_message_limit, _, cx| {
                    dispatch_chat(
                        &core_vh,
                        ChatPreferencesPatch {
                            visible_message_limit: Some(visible_message_limit),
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

    // Group 2: Channels
    let mut group2: Vec<AnyElement> = Vec::new();
    let core_lang = core.clone();
    group2.push(
        setting_row(
            t("settings.chat.joinMyLanguage"),
            None,
            None,
            None,
            setting_switch(
                "settings-chat-lang-channel",
                prefs.auto_join_language_channel,
                false,
                t("settings.chat.joinMyLanguage"),
                move |auto_join_language_channel, _, cx| {
                    dispatch_chat(
                        &core_lang,
                        ChatPreferencesPatch {
                            auto_join_language_channel: Some(auto_join_language_channel),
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

    let core_nb = core.clone();
    group2.push(
        setting_row(
            t("settings.chat.autoJoinNewbie"),
            None,
            None,
            None,
            setting_switch(
                "settings-chat-newbie-channel",
                prefs.auto_join_newbie_channel,
                false,
                t("settings.chat.autoJoinNewbie"),
                move |auto_join_newbie_channel, _, cx| {
                    dispatch_chat(
                        &core_nb,
                        ChatPreferencesPatch {
                            auto_join_newbie_channel: Some(auto_join_newbie_channel),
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

    // Auto-join channels form + chips
    let channel_empty = view
        .chat_ui
        .channel_input
        .read(cx)
        .value()
        .trim()
        .is_empty();
    let form = div()
        .flex()
        .items_center()
        .gap(colors.space(2))
        .max_w(px(430.))
        .child(
            div().flex_1().min_w_0().child(
                Input::new(&view.chat_ui.channel_input)
                    .small()
                    .min_h(px(34.))
                    .bg(colors.bg)
                    .text_size(crate::text_scale::body())
                    .aria_label(t("settings.chat.channelAutoJoin")),
            ),
        )
        .child(
            crate::controls::button("settings-chat-channel-add")
                .h(px(34.))
                .disabled(channel_empty)
                .label(t("settings.chat.add"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.add_auto_join_channel(window, cx);
                })),
        );

    let channels_list: AnyElement = if prefs.auto_join_channels.is_empty() {
        div()
            .pt(colors.space(1))
            .text_size(px(12.))
            .text_color(colors.muted)
            .child(t("settings.chat.autoJoinEmpty"))
            .into_any_element()
    } else {
        div()
            .id("settings-chat-autojoin-list")
            .role(Role::List)
            .aria_label(t("settings.chat.autoJoinChannels"))
            .flex()
            .flex_wrap()
            .gap(colors.space(2))
            .pt(colors.space(2))
            .children(
                prefs
                    .auto_join_channels
                    .iter()
                    .enumerate()
                    .map(|(ix, chan)| {
                        let item = chan.clone();
                        let core_rm = core.clone();
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .min_h(px(28.))
                            .pl(px(10.))
                            .pr(px(5.))
                            .bg(colors.surface_raised)
                            .rounded(colors.radius("pill"))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(colors.text)
                                    .child(item.clone()),
                            )
                            .child(
                                crate::controls::button(("settings-remove-channel", ix))
                                    .ghost()
                                    .xsmall()
                                    .size(px(20.))
                                    .icon(icon("close").size(px(12.)))
                                    .accessibility_label(t_args(
                                        "settings.chat.removeChannel",
                                        &[("name", &item)],
                                    ))
                                    .on_click(move |_, _, cx| {
                                        core_rm.read(cx).dispatch(SettingsCommand::SetListMember {
                                            list: PreferenceList::AutoJoinChannels,
                                            value: item.clone(),
                                            member: false,
                                        });
                                    }),
                            )
                    }),
            )
            .into_any_element()
    };

    group2.push(
        setting_block(colors)
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.text)
                    .child(t("settings.chat.autoJoinLabel")),
            )
            .child(form)
            .child(channels_list)
            .into_any_element(),
    );

    vec![
        settings_group("settings-group-chat-main", None, group1, colors).into_any_element(),
        settings_group(
            "settings-group-chat-channels",
            Some(t("settings.chat.group.channels")),
            group2,
            colors,
        )
        .into_any_element(),
    ]
}
