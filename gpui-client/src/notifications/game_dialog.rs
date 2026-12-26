//! Game preview and join dialog opened by `NotificationAction::OpenGame`.
//!
//! Uses the Play tab's shared preview.

use std::cell::Cell;
use std::rc::Rc;

use faf_domain::state::{Game, LobbyCommand};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::dialog::{Dialog, DialogEntrance};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::Core;
use crate::i18n::{t, t_args};
use crate::theme::{icon, tokens, Tokens};

fn game_modal(dialog: Dialog, window: &Window, colors: &Tokens) -> Dialog {
    dialog
        .centered()
        .entrance(DialogEntrance::None)
        .width((window.viewport_size().width * 0.9).min(px(900.)))
        .p(px(24.))
        .bg(colors.surface)
        .border_color(colors.border)
        .rounded(colors.radius("xl"))
}

/// Open the game preview modal for `game_id`, or show an unavailable notice if
/// the lobby no longer exists.
pub fn open_game_dialog(core: Entity<Core>, game_id: i32, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    let join_core = core.clone();
    if crate::views::play::preview::open(core, game_id, window, cx, move |window, cx| {
        let game = join_core.read(cx).read(|state| {
            state
                .lobby
                .games
                .iter()
                .find(|game| game.id == game_id)
                .cloned()
        });
        let Some(game) = game else {
            return;
        };
        if game.password_protected {
            open_password_dialog(join_core.clone(), game, window, cx);
        } else {
            crate::views::play::join_progress::remember_join_request(game_id);
            join_core.read(cx).dispatch(LobbyCommand::Join {
                id: game_id,
                password: None,
                replace_mods: false,
            });
        }
    }) {
        return;
    }
    window.open_dialog(cx, |dialog, window, cx| {
        let colors = tokens(cx);
        game_modal(dialog, window, colors).child(
            div()
                .id("notif-game-unavailable")
                .role(Role::Status)
                .aria_label(t("chat.gameLink.unavailable"))
                .aria_description(t("notifications.action.openGame"))
                .my(px(14.))
                .line_height(relative(1.45))
                .text_color(colors.text)
                .child(t("chat.gameLink.unavailable")),
        )
    });
}

fn open_password_dialog(core: Entity<Core>, game: Game, window: &mut Window, cx: &mut App) {
    let id = game.id;
    let prompt = t_args("lobby.private.prompt", &[("title", &game.title)]);
    let secret = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(t("lobby.private.placeholder"))
            .masked(true)
    });
    let submitted = Rc::new(Cell::new(false));
    let core_enter = core.clone();
    let submitted_enter = submitted.clone();
    let window_handle = window.window_handle();
    cx.subscribe(&secret, move |input, event, cx| {
        if !matches!(event, InputEvent::PressEnter { .. }) {
            return;
        }
        let not_composing = window_handle
            .update(cx, |_, window, cx| {
                input.update(cx, |state, cx| {
                    state.marked_text_range(window, cx).is_none()
                })
            })
            .unwrap_or(true);
        if !not_composing || submitted_enter.replace(true) {
            return;
        }
        let password = Some(input.read(cx).value().to_string());
        let _ = window_handle.update(cx, |_, window, cx| window.close_dialog(cx));
        crate::views::play::join_progress::remember_join_request(id);
        core_enter.read(cx).dispatch(LobbyCommand::Join {
            id,
            password,
            replace_mods: false,
        });
    })
    .detach();

    let first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            secret.focus_handle(cx).focus(window, cx);
        }
        let colors = tokens(cx).clone();
        let value = secret.clone();
        let core_submit = core.clone();
        let submitted_btn = submitted.clone();
        game_modal(dialog, window, &colors).child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .text_center()
                .child(
                    div()
                        .mb(colors.space(3))
                        .size(px(44.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(colors.surface_raised)
                        .rounded(colors.radius("md"))
                        .text_color(colors.muted)
                        .child(icon("lock").size(px(18.))),
                )
                .child(
                    div()
                        .id("notif-private-title")
                        .role(Role::Heading)
                        .aria_level(2)
                        .aria_label(t("lobby.private.title"))
                        .text_size(px(19.))
                        .line_height(relative(1.45))
                        .font_weight(FontWeight::BOLD)
                        .child(t("lobby.private.title")),
                )
                .child(
                    div()
                        .mt(px(5.))
                        .mb(colors.space(4))
                        .max_w(px(400.))
                        .text_size(px(11.))
                        .line_height(relative(1.45))
                        .text_color(colors.muted)
                        .child(prompt.clone()),
                )
                .child(
                    div().w(px(360.)).max_w_full().child(
                        Input::new(&secret)
                            .small()
                            .min_h(px(34.))
                            .px(px(10.))
                            .bg(colors.surface)
                            .border_color(colors.border)
                            .rounded(colors.radius("md"))
                            .aria_label(t("lobby.private.placeholder")),
                    ),
                )
                .child(
                    div()
                        .w_full()
                        .mt(colors.space(4))
                        .flex()
                        .justify_end()
                        .gap(colors.space(2))
                        .child(
                            crate::controls::button("notif-private-cancel")
                                .bg(colors.surface_raised)
                                .border_color(colors.border_strong)
                                .h(px(32.))
                                .label(t("lobby.private.cancel"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            crate::controls::button("notif-private-submit")
                                .primary()
                                .h(px(32.))
                                .label(t("lobby.private.join"))
                                .on_click(move |_, window, cx| {
                                    if submitted_btn.replace(true) {
                                        return;
                                    }
                                    let password = Some(value.read(cx).value().to_string());
                                    window.close_dialog(cx);
                                    crate::views::play::join_progress::remember_join_request(id);
                                    core_submit.read(cx).dispatch(LobbyCommand::Join {
                                        id,
                                        password,
                                        replace_mods: false,
                                    });
                                }),
                        ),
                ),
        )
    });
}
