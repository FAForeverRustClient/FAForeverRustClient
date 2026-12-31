//! What a moderator tool asks before it does anything, and the dialog for a
//! channel's topic: the web's `ModeratorDialog.tsx` and `TextDialog.tsx`.
//!
//! The lobby server carries out what a moderator asks at once and answers
//! nothing, neither that it was done nor that it was refused, so the question
//! comes first and says so.

use std::cell::Cell;

use faf_domain::state::chat::TOPIC_CHARACTER_LIMIT;
use faf_domain::state::{ChatCommand, LobbyCommand, ModeratorAction};
use gpui_kit::component::button::{ButtonVariant, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{Disableable, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::Core;
use crate::i18n::{t, t_args};
use crate::theme::tokens;

/// What a moderator can close for a player.
#[derive(Clone, Copy)]
pub(in crate::views) enum Kick {
    Game,
    Lobby,
}

/// Ask whether to close the player's game or connection, then have the server
/// do it.
pub(in crate::views) fn confirm_kick(
    core: &Entity<Core>,
    kick: Kick,
    player_id: i32,
    name: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let (title, body, confirm, action) = match kick {
        Kick::Game => (
            "moderation.kickGame.title",
            "moderation.kickGame.body",
            "chat.menu.kickFromGame",
            ModeratorAction::CloseGame { player_id },
        ),
        Kick::Lobby => (
            "moderation.kickFaf.title",
            "moderation.kickFaf.body",
            "chat.menu.kickFromFaf",
            ModeratorAction::Disconnect { player_id },
        ),
    };
    let core = core.clone();
    let name = name.to_owned();
    let enter = cx.focus_handle();
    let first = Cell::new(true);
    window.open_alert_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            enter.focus(window, cx);
        }
        let (core, action) = (core.clone(), action.clone());
        dialog
            .centered()
            .confirm()
            .child(crate::dialog_keys::confirms_on_enter(&enter))
            .title(t_args(title, &[("name", &name)]))
            .description(t_args(body, &[("name", &name)]))
            .cancel_text(t("common.cancel"))
            .ok_text(t(confirm))
            .ok_variant(ButtonVariant::Danger)
            .width(px(420.).min(window.viewport_size().width - px(32.)))
            .on_ok(move |_, _, cx| {
                core.read(cx).dispatch(LobbyCommand::Moderate {
                    action: action.clone(),
                });
                true
            })
    });
}

/// Write a message to everybody connected to FAF.
pub(in crate::views) fn open_broadcast(core: &Entity<Core>, window: &mut Window, cx: &mut App) {
    let form = cx.new(|cx| {
        let input = cx.new(|cx| TextareaState::new(window, cx).rows(5));
        let _changes = cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        BroadcastForm {
            core: core.clone(),
            input,
            _changes,
        }
    });
    let first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            let input = form.read(cx).input.clone();
            input.update(cx, |input, cx| input.focus(window, cx));
        }
        crate::controls::dialog_frame(dialog, cx)
            .title(t("chat.menu.broadcast"))
            .width(px(520.).min(window.viewport_size().width - px(32.)))
            .child(form.clone())
    });
}

struct BroadcastForm {
    core: Entity<Core>,
    input: Entity<TextareaState>,
    _changes: Subscription,
}

impl BroadcastForm {
    fn message(&self, cx: &App) -> String {
        self.input.read(cx).value().trim().to_owned()
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let message = self.message(cx);
        if message.is_empty() {
            return;
        }
        self.core.read(cx).dispatch(LobbyCommand::Moderate {
            action: ModeratorAction::Broadcast { message },
        });
        window.close_dialog(cx);
    }
}

impl Render for BroadcastForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let label = t("moderation.broadcast.label");
        let empty = self.message(cx).is_empty();
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(
                div()
                    .mb(colors.space(2))
                    .text_color(colors.muted)
                    .child(t("moderation.broadcast.hint")),
            )
            .child(div().font_weight(FontWeight::SEMIBOLD).child(label.clone()))
            .child(
                Textarea::new(&self.input)
                    .min_h(px(96.))
                    .bg(colors.surface)
                    .border_color(colors.border_strong)
                    .rounded(colors.radius("sm"))
                    .aria_label(label),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(colors.space(2))
                    .child(
                        crate::controls::button("broadcast-cancel")
                            .label(t("common.cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        crate::controls::button("broadcast-send")
                            .primary()
                            .disabled(empty)
                            .label(t("moderation.broadcast.send"))
                            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                    ),
            )
    }
}

/// Edit the topic of a channel its operators may change.
pub(in crate::views) fn open_topic(
    core: &Entity<Core>,
    channel: String,
    topic: String,
    window: &mut Window,
    cx: &mut App,
) {
    let form = cx.new(|cx| {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(topic));
        let _changes = cx.subscribe_in(
            &input,
            window,
            |this: &mut TopicForm, input, event: &InputEvent, window, cx| match event {
                InputEvent::Change => cx.notify(),
                // Enter that ends an input method's composition is no answer.
                InputEvent::PressEnter { .. }
                    if input.update(cx, |input, cx| {
                        input.marked_text_range(window, cx).is_none()
                    }) =>
                {
                    this.save(window, cx);
                }
                _ => {}
            },
        );
        TopicForm {
            core: core.clone(),
            channel,
            input,
            saved: false,
            _changes,
        }
    });
    let first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            let input = form.read(cx).input.clone();
            input.update(cx, |input, cx| input.focus(window, cx));
        }
        crate::controls::dialog_frame(dialog, cx)
            .title(t("chat.topic.edit"))
            .width(px(520.).min(window.viewport_size().width - px(32.)))
            .child(form.clone())
    });
}

struct TopicForm {
    core: Entity<Core>,
    channel: String,
    input: Entity<InputState>,
    /// Enter and the button can both arrive before the dialog is gone.
    saved: bool,
    _changes: Subscription,
}

impl TopicForm {
    fn topic(&self, cx: &App) -> String {
        self.input.read(cx).value().trim().to_owned()
    }

    /// An empty topic is an answer: it takes the old one away.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let topic = self.topic(cx);
        if self.saved || topic.chars().count() > TOPIC_CHARACTER_LIMIT {
            return;
        }
        self.saved = true;
        self.core.read(cx).dispatch(ChatCommand::SetTopic {
            channel: self.channel.clone(),
            topic,
        });
        window.close_dialog(cx);
    }
}

impl Render for TopicForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let label = t_args("chat.topic.label", &[("channel", &self.channel)]);
        let length = self.topic(cx).chars().count();
        let over = length > TOPIC_CHARACTER_LIMIT;
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(label.clone()))
            .child(
                Input::new(&self.input)
                    .bg(colors.surface)
                    .border_color(colors.border_strong)
                    .rounded(colors.radius("sm"))
                    .aria_label(label),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(colors.space(2))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(if over {
                                colors.color("error-text")
                            } else {
                                colors.muted
                            })
                            .child(format!("{length} / {TOPIC_CHARACTER_LIMIT}")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(colors.space(2))
                            .child(
                                crate::controls::button("topic-cancel")
                                    .label(t("common.cancel"))
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                crate::controls::button("topic-save")
                                    .primary()
                                    .disabled(over)
                                    .label(t("chat.topic.save"))
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.save(window, cx)),
                                    ),
                            ),
                    ),
            )
    }
}
