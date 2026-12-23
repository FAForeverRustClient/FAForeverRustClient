//! Party chat side panel for the matchmaker surface.

use faf_domain::state::{ChatCommand, ChatMessage, ChatMessageKind, ChatStatus};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::ContextMenuExt;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args};
use crate::theme::tokens;

use super::model::{party_channel_label, party_chat_channel};
use super::party::player_context_menu;
use super::MatchmakerView;

pub(super) struct PartyChatState {
    pub room_name: Option<String>,
    pub room_joined: bool,
    pub chat_connected: bool,
    pub messages: Vec<ChatMessage>,
    pub message_ids: Vec<String>,
    pub list: ListState,
    pub composer: Entity<InputState>,
    pub show_timestamps: bool,
    pub use_24h: bool,
    pub font_size: f32,
    pub _enter_sub: Subscription,
}

impl PartyChatState {
    pub fn new(window: &mut Window, cx: &mut Context<MatchmakerView>) -> Self {
        let placeholder = t_args(
            "chat.composer.placeholder",
            &[("channel", &t("lobby.matchmaker.partyChatChannel"))],
        );
        let composer = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let enter_sub = cx.subscribe_in(&composer, window, |this, input, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. })
                && input.update(cx, |state, cx| {
                    state.marked_text_range(window, cx).is_none()
                })
            {
                this.send_party_chat(window, cx);
            }
        });
        Self {
            room_name: None,
            room_joined: false,
            chat_connected: false,
            messages: Vec::new(),
            message_ids: Vec::new(),
            list: ListState::new(0, ListAlignment::Bottom, px(120.)),
            composer,
            show_timestamps: true,
            use_24h: true,
            font_size: 13.0,
            _enter_sub: enter_sub,
        }
    }

    pub fn sync_from_state(&mut self, state: &faf_domain::state::AppState, lobby_only: bool) {
        let room_name = party_chat_channel(
            &state.lobby.party,
            &state.social,
            state.auth.player.as_ref(),
        );
        let room_changed = self.room_name != room_name;
        if lobby_only && !room_changed {
            return;
        }
        self.room_name = room_name;
        self.chat_connected = state.chat.status == ChatStatus::Connected;
        self.show_timestamps = state.settings.chat.show_timestamps;
        self.use_24h = state.settings.chat.use_24_hour_time;
        self.font_size = f32::from(state.settings.chat.font_size).max(11.0);

        let room = self.room_name.as_deref().and_then(|name| {
            state
                .chat
                .channels
                .iter()
                .find(|channel| channel.name.eq_ignore_ascii_case(name))
        });
        self.room_joined = room.is_some();

        let show_joins = state.settings.chat.show_joins_parts;
        let hide_foes = state.settings.chat.hide_foe_messages;
        let muted = &state.settings.chat.muted_players;
        let visible: Vec<ChatMessage> = room
            .map(|channel| {
                channel
                    .messages
                    .iter()
                    .filter(|msg| {
                        if msg.kind == ChatMessageKind::Info && !show_joins {
                            return false;
                        }
                        if !msg.sender.is_empty() {
                            if muted
                                .iter()
                                .any(|name| name.eq_ignore_ascii_case(&msg.sender))
                            {
                                return false;
                            }
                            if hide_foes && state.social.is_foe(&msg.sender) {
                                return false;
                            }
                        }
                        true
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();

        let next_ids: Vec<String> = visible.iter().map(|m| m.id.clone()).collect();
        if room_changed {
            self.list.reset(next_ids.len());
            self.message_ids = next_ids;
            self.messages = visible;
            return;
        }
        if self.message_ids != next_ids {
            let shared = self.message_ids.len().min(next_ids.len());
            let mut prefix = 0;
            while prefix < shared && self.message_ids[prefix] == next_ids[prefix] {
                prefix += 1;
            }
            self.list
                .splice(prefix..self.message_ids.len(), next_ids.len() - prefix);
            self.message_ids = next_ids;
            self.messages = visible;
        }
    }
}

impl MatchmakerView {
    pub(super) fn send_party_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(channel) = self.party_chat.room_name.clone() else {
            return;
        };
        if !self.party_chat.chat_connected || !self.party_chat.room_joined {
            return;
        }
        let content = self.party_chat.composer.read(cx).value().trim().to_owned();
        if content.is_empty() {
            return;
        }
        self.party_chat
            .composer
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.send(
            ChatCommand::SendMessage {
                channel,
                content,
                reply_to: String::new(),
            },
            cx,
        );
    }

    pub(super) fn render_party_chat(
        &self,
        width: f32,
        stacked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let container = div()
            .id("matchmaker-party-chat")
            .role(Role::Complementary)
            .aria_label(t("lobby.matchmaker.partyChat"))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("md"))
            .flex()
            .flex_col()
            .overflow_hidden()
            .min_h_0()
            .when(stacked, |el| el.w_full().h(px(280.)).flex_none())
            .when(!stacked, |el| el.w(px(width)).h_full().flex_none());

        let Some(room_name) = self.party_chat.room_name.clone() else {
            let empty_key = if self.party.members.len() > 1 {
                "lobby.party.chat.awaitingOwner"
            } else {
                "lobby.party.chat.invite"
            };
            return container
                .child(
                    div()
                        .px(colors.space(3))
                        .py(colors.space(2))
                        .border_b_1()
                        .border_color(colors.border)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t("lobby.matchmaker.partyChat")),
                )
                .child(
                    div()
                        .flex_1()
                        .p(colors.space(3))
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(t(empty_key)),
                );
        };

        let can_send = self.party_chat.chat_connected && self.party_chat.room_joined;
        let room_label = party_channel_label(&room_name);
        let empty_label = t(if self.party_chat.room_joined {
            "lobby.party.noMessages"
        } else {
            "lobby.party.joiningChannel"
        });

        container
            .child(
                div()
                    .px(colors.space(3))
                    .py(colors.space(2))
                    .border_b_1()
                    .border_color(colors.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(colors.space(2))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("lobby.matchmaker.partyChat")),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(room_label),
                    ),
            )
            .child(div().flex_1().min_h_0().p(colors.space(2)).child(
                if self.party_chat.messages.is_empty() {
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(empty_label)
                        .into_any_element()
                } else {
                    crate::scrollbars::variable(
                        self.party_chat.list.clone(),
                        list(
                            self.party_chat.list.clone(),
                            cx.processor(Self::render_party_chat_row),
                        )
                        .size_full(),
                    )
                    .into_any_element()
                },
            ))
            .child(
                div()
                    .p(colors.space(2))
                    .border_t_1()
                    .border_color(colors.border)
                    .flex()
                    .items_center()
                    .gap(colors.space(2))
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.party_chat.composer)
                                .small()
                                .min_h(px(32.))
                                .bg(colors.bg)
                                .text_size(crate::text_scale::body())
                                .disabled(!can_send)
                                .aria_label(t_args(
                                    "chat.composer.aria",
                                    &[("channel", &party_channel_label(&room_name))],
                                )),
                        ),
                    )
                    .child({
                        use crate::controls::ControlLabel;
                        crate::controls::button("party-chat-send")
                            .primary()
                            .h(px(32.))
                            .px(px(12.))
                            .body_label(t("chat.send"))
                            .disabled(!can_send)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.send_party_chat(window, cx);
                            }))
                    }),
            )
    }

    fn render_party_chat_row(
        &mut self,
        ix: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(message) = self.party_chat.messages.get(ix) else {
            return div().into_any_element();
        };
        let colors = tokens(cx).clone();
        let time = format_chat_time(&message.timestamp, self.party_chat.use_24h);
        let sender = message.sender.clone();
        let is_info = matches!(
            message.kind,
            ChatMessageKind::Info | ChatMessageKind::Notice
        );
        let is_error = message.kind == ChatMessageKind::Error;
        let body = if message.kind == ChatMessageKind::Action {
            format!("* {} {}", message.sender, message.content)
        } else {
            message.content.clone()
        };
        let sender_color = if self.friends.contains(&sender.to_lowercase()) {
            colors.color("friend")
        } else if self.foes.contains(&sender.to_lowercase()) {
            colors.color("foe")
        } else {
            colors.text
        };
        let menu_core = self.core.clone();
        let menu_sender = sender.clone();

        let row = div()
            .id(SharedString::from(format!("party-chat-msg-{}", message.id)))
            .role(Role::ListItem)
            .py(px(3.))
            .px(px(4.))
            .flex()
            .items_start()
            .gap(px(6.))
            .text_size(px(self.party_chat.font_size))
            .when(self.party_chat.show_timestamps && !time.is_empty(), |el| {
                el.child(
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .text_color(colors.subtle)
                        .child(time),
                )
            })
            .when(
                !sender.is_empty() && message.kind == ChatMessageKind::Message,
                |el| {
                    el.child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(sender_color)
                            .child(format!("{sender}:")),
                    )
                },
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(if is_error {
                        colors.error
                    } else if is_info {
                        colors.muted
                    } else {
                        colors.text
                    })
                    .child(body),
            );
        if !sender.is_empty() {
            row.context_menu(move |menu, _, cx| {
                player_context_menu(menu, &menu_core, &menu_sender, None, cx)
            })
            .into_any_element()
        } else {
            row.into_any_element()
        }
    }
}

fn format_chat_time(iso: &str, use_24h: bool) -> String {
    let Some(t_pos) = iso.find(['T', 't', ' ']) else {
        return String::new();
    };
    let rest = &iso[t_pos + 1..];
    if rest.len() < 5 {
        return String::new();
    }
    let Ok(hour) = rest[0..2].parse::<u32>() else {
        return String::new();
    };
    let minute = &rest[3..5];
    if use_24h {
        format!("{hour:02}:{minute}")
    } else {
        let (h12, suffix) = match hour {
            0 => (12, "AM"),
            1..=11 => (hour, "AM"),
            12 => (12, "PM"),
            _ => (hour - 12, "PM"),
        };
        format!("{h12}:{minute} {suffix}")
    }
}
