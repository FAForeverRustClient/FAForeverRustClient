//! Account & Support, Discord, Web Link, and Steam settings panels.
//!
//! Ports `AccountSupportSettingsSection.tsx`, `DiscordSettingsSection.tsx`,
//! `WebLinkSettingsSection.tsx`, and `SteamSettingsSection.tsx`.

use crate::controls::Button;
use faf_domain::state::settings::{
    DiscordPreferencesPatch, GamePreferencesPatch, WebLinkPreferencesPatch,
};
use faf_domain::state::{
    AuthCommand, AuthMode, AuthState, DiscordPreferences, GamePreferences, SettingsCommand,
    WebLinkPreferences,
};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::WindowExt;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::Core;
use crate::i18n::{t, t_args};
use crate::theme::{icon, Tokens};

use super::controls::{open_https_url, setting_block, setting_row, setting_switch, settings_group};

const LINK_RENAME: &str = "https://user.faforever.com/ucp/username";
const LINK_RECOVER: &str = "https://user.faforever.com/recover-account";
const LINK_STEAM: &str = "https://user.faforever.com/ucp/linking";
const LINK_SUPPORT: &str =
    "https://forum.faforever.com/category/9/faf-support-client-and-account-issues";
const LINK_HELP: &str = "https://forum.faforever.com/category/4/i-need-help";
const LINK_RULES: &str = "https://faforever.com/rules";

fn external_link_button(id: &'static str, label: String, href: &'static str) -> Button {
    // The external-link mark follows the label, as the web Account buttons.
    crate::controls::button(id)
        .h(px(34.))
        .px(px(10.))
        .raised()
        .accessibility_label(label.clone())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(label)
                .child(icon("external").size(px(14.))),
        )
        .on_click(move |_, _, cx| open_https_url(href, cx))
}

pub fn render_account_panel(
    core: &Entity<Core>,
    auth: &AuthState,
    colors: &Tokens,
) -> Stateful<Div> {
    let session_hint = if let Some(player) = &auth.player {
        let id_str = player.id.to_string();
        t_args(
            "settings.account.signedInAs",
            &[("name", &player.name), ("id", &id_str)],
        )
    } else if auth.mode == AuthMode::Offline {
        t("settings.account.offlineHint")
    } else {
        t("settings.account.sessionHint")
    };

    let logout_label = if auth.mode == AuthMode::Offline {
        t("settings.account.leaveOffline")
    } else {
        t("settings.account.logOut")
    };
    let is_account = auth.mode == AuthMode::Account;
    let core_out = core.clone();
    let logout_btn = crate::controls::button("settings-account-logout")
        .h(px(32.))
        .icon(icon("logout").size(px(14.)))
        .label(logout_label)
        .on_click(move |_, _, cx| {
            let cmd = if is_account {
                AuthCommand::Logout
            } else {
                AuthCommand::LogoutTest
            };
            core_out.read(cx).dispatch(cmd);
        });

    let faf_links = div()
        .flex()
        .flex_wrap()
        .justify_end()
        .gap(colors.space(2))
        .max_w(px(440.))
        .child(external_link_button(
            "settings-link-rename",
            t("settings.account.changeUsername"),
            LINK_RENAME,
        ))
        .child(external_link_button(
            "settings-link-recover",
            t("settings.account.resetPassword"),
            LINK_RECOVER,
        ))
        .child(external_link_button(
            "settings-link-steam",
            t("settings.account.linkSteam"),
            LINK_STEAM,
        ));

    let help_links = div()
        .flex()
        .flex_wrap()
        .justify_end()
        .gap(colors.space(2))
        .max_w(px(440.))
        .child(external_link_button(
            "settings-link-support",
            t("settings.account.support"),
            LINK_SUPPORT,
        ))
        .child(external_link_button(
            "settings-link-help",
            t("settings.account.technicalHelp"),
            LINK_HELP,
        ))
        .child(external_link_button(
            "settings-link-rules",
            t("settings.account.rules"),
            LINK_RULES,
        ));

    settings_group(
        "settings-group-account",
        None,
        vec![
            setting_row(
                t("settings.account.session"),
                Some(session_hint),
                None,
                None,
                logout_btn,
                colors,
            )
            .into_any_element(),
            setting_row(
                t("settings.account.fafAccount"),
                None,
                None,
                None,
                faf_links,
                colors,
            )
            .into_any_element(),
            setting_row(
                t("settings.account.helpCommunityRules"),
                None,
                None,
                None,
                help_links,
                colors,
            )
            .into_any_element(),
        ],
        colors,
    )
}

pub fn render_discord_panel(
    core: &Entity<Core>,
    discord: &DiscordPreferences,
    colors: &Tokens,
) -> Stateful<Div> {
    let core_en = core.clone();
    let core_dj = core.clone();
    settings_group(
        "settings-group-discord",
        Some(t("settings.section.discord.title")),
        vec![
            setting_row(
                t("settings.discord.richPresence"),
                Some(t("settings.discord.richPresenceHint")),
                None,
                None,
                setting_switch(
                    "settings-discord-enabled",
                    discord.enabled,
                    false,
                    t("settings.discord.richPresence"),
                    move |enabled, _, cx| {
                        core_en.read(cx).dispatch(SettingsCommand::PatchDiscord {
                            patch: DiscordPreferencesPatch {
                                enabled: Some(enabled),
                                ..Default::default()
                            },
                        });
                    },
                ),
                colors,
            )
            .into_any_element(),
            setting_row(
                t("settings.discord.disallowJoinsVia"),
                Some(t("settings.discord.disallowJoinsViaHint")),
                None,
                None,
                setting_switch(
                    "settings-discord-disallow-joins",
                    discord.disallow_joins,
                    !discord.enabled,
                    t("settings.discord.disallowJoinsVia"),
                    move |disallow_joins, _, cx| {
                        core_dj.read(cx).dispatch(SettingsCommand::PatchDiscord {
                            patch: DiscordPreferencesPatch {
                                disallow_joins: Some(disallow_joins),
                                ..Default::default()
                            },
                        });
                    },
                ),
                colors,
            )
            .into_any_element(),
        ],
        colors,
    )
}

pub fn render_web_link_panel(
    core: &Entity<Core>,
    web_link: &WebLinkPreferences,
    colors: &Tokens,
) -> Stateful<Div> {
    let core_wl = core.clone();
    settings_group(
        "settings-group-web-link",
        Some(t("settings.section.webLink.title")),
        vec![setting_row(
            t("settings.webLink.enabled"),
            Some(t("settings.webLink.enabledHint")),
            None,
            None,
            setting_switch(
                "settings-web-link-enabled",
                web_link.enabled,
                false,
                t("settings.webLink.enabled"),
                move |enabled, _, cx| {
                    core_wl.read(cx).dispatch(SettingsCommand::PatchWebLink {
                        patch: WebLinkPreferencesPatch {
                            enabled: Some(enabled),
                        },
                    });
                },
            ),
            colors,
        )
        .into_any_element()],
        colors,
    )
}

/// Steam status presence is supported on Windows and Linux.
pub fn steam_status_supported() -> bool {
    cfg!(any(target_os = "windows", target_os = "linux"))
}

pub fn render_steam_panel(
    core: &Entity<Core>,
    game: &GamePreferences,
    colors: &Tokens,
) -> Option<Stateful<Div>> {
    if !steam_status_supported() {
        return None;
    }

    let core_sw = core.clone();
    let switch = setting_switch(
        "settings-steam-presence",
        game.steam_presence,
        false,
        t("settings.steam.presence"),
        move |enable, window, cx| {
            if enable {
                open_steam_confirm_dialog(core_sw.clone(), window, cx);
            } else {
                core_sw.read(cx).dispatch(SettingsCommand::PatchGame {
                    patch: Box::new(GamePreferencesPatch {
                        steam_presence: Some(false),
                        ..Default::default()
                    }),
                });
            }
        },
    );

    // Row + trust note together as one child without a hairline between them.
    let combined = div()
        .flex()
        .flex_col()
        .child(setting_row(
            t("settings.steam.presence"),
            Some(t("settings.steam.summary")),
            None,
            Some(t("settings.game.experimentalBadge")),
            switch,
            colors,
        ))
        .child(SteamTrustNote)
        .into_any_element();

    Some(settings_group(
        "settings-group-steam",
        Some(t("settings.section.steam.title")),
        vec![combined],
        colors,
    ))
}

/// What the Steam switch means, folded under its title: two paragraphs
/// under every visit made the row read as a page of text. The title stays
/// in view, so what it sends is one click away and the confirmation before
/// turning it on still says it.
#[derive(IntoElement)]
struct SteamTrustNote;

impl RenderOnce for SteamTrustNote {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = crate::theme::tokens(cx).clone();
        let open = window.use_keyed_state("settings-steam-trust", cx, |_, _| false);
        let expanded = *open.read(cx);
        let toggle = move |cx: &mut App| {
            open.update(cx, |open, cx| {
                *open = !*open;
                cx.notify();
            });
        };
        let paragraph = |key: &str| {
            div()
                .max_w(px(520.))
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(colors.muted)
                .child(t(key))
        };
        setting_block(&colors)
            .pt(px(0.))
            .child(
                div()
                    .id("settings-steam-trust-toggle")
                    .role(Role::Button)
                    .aria_label(t("settings.steam.trustTitle"))
                    .aria_expanded(expanded)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.muted)
                    .hover(|title| title.text_color(colors.text))
                    .child(
                        crate::theme::icon(if expanded {
                            "chevronDown"
                        } else {
                            "chevronRight"
                        })
                        .size(px(14.)),
                    )
                    .child(t("settings.steam.trustTitle"))
                    .focus_visible(|style| style.text_color(colors.text).underline())
                    .on_click({
                        let toggle = toggle.clone();
                        move |_, _, cx| toggle(cx)
                    })
                    .on_a11y_action(AccessibleAction::Click, {
                        let toggle = toggle.clone();
                        move |_, _, cx| toggle(cx)
                    })
                    .on_key_down(move |event: &KeyDownEvent, _, cx| {
                        if !event.keystroke.modifiers.modified()
                            && matches!(event.keystroke.key.as_str(), "enter" | "space")
                        {
                            toggle(cx);
                            cx.stop_propagation();
                        }
                    }),
            )
            .when(expanded, |note| {
                note.child(paragraph("settings.steam.presenceHint"))
                    .child(paragraph("settings.steam.trustCalls"))
                    .child(paragraph("settings.steam.trustClosed"))
            })
    }
}

fn open_steam_confirm_dialog(core: Entity<Core>, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    window.open_dialog(cx, move |dialog, _, cx| {
        let colors = crate::theme::tokens(cx).clone();
        let confirm_core = core.clone();
        dialog
            .centered()
            .title(t("settings.steam.confirmTitle"))
            .width(px(480.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(colors.space(4))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(colors.muted)
                            .child(t("settings.steam.confirmBody")),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(colors.space(2))
                            .child(
                                crate::controls::button("settings-steam-cancel")
                                    .h(px(32.))
                                    .label(t("common.cancel"))
                                    .on_click(|_, window, cx| {
                                        window.close_dialog(cx);
                                    }),
                            )
                            .child(
                                crate::controls::button("settings-steam-confirm")
                                    .h(px(32.))
                                    .primary()
                                    .label(t("settings.steam.confirmButton"))
                                    .on_click(move |_, window, cx| {
                                        confirm_core.read(cx).dispatch(
                                            SettingsCommand::PatchGame {
                                                patch: Box::new(GamePreferencesPatch {
                                                    steam_presence: Some(true),
                                                    ..Default::default()
                                                }),
                                            },
                                        );
                                        window.close_dialog(cx);
                                    }),
                            ),
                    ),
            )
    });
}
