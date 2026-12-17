//! The missing-install banner at the top of the workspace, ported from
//! `ui/src/features/shell/InstallBanner.tsx`.
//!
//! The client is usable without a game (chat, vaults, leaderboard), so a
//! missing install is reported here rather than blocking startup. Two things
//! can be missing: FAF's own copy of the game, which the client downloads
//! itself, and the original Forged Alliance the player owns, which nothing can
//! download. The state is derived by the core, which checks the paths at
//! startup and after every change.

use faf_domain::state::settings::PathPreferencesPatch;
use faf_domain::state::{InstallState, NavCommand, SettingsCommand, Tab};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::Sizable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::file_picker::{self, Pick};
use crate::i18n::t;
use crate::theme::{icon, tokens};

/// Which banner the install state calls for, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Missing {
    /// FAF's install is there or on its way; the player's own game is not.
    OriginalGame,
    /// FAF's install is not there yet, but the client will download it.
    NotDownloadedYet,
    /// Only the replay install is configured.
    GameOnly,
    /// Neither install is found.
    Everything,
}

fn missing(install: &InstallState) -> Option<Missing> {
    // Before the first check nothing is known, and a warning flashed at every
    // start would teach people to ignore it.
    if !install.checked {
        return None;
    }
    let install_missing = !install.game_ready && !install.game_pending;
    if !install_missing && !install.resolved.original_game_found() {
        return Some(Missing::OriginalGame);
    }
    if install.game_ready {
        return None;
    }
    Some(if install.game_pending {
        Missing::NotDownloadedYet
    } else if install.replay_ready {
        Missing::GameOnly
    } else {
        Missing::Everything
    })
}

pub struct InstallBanner {
    core: Entity<Core>,
    missing: Option<Missing>,
    /// Closed for this session, as the web client's `dismissed` state.
    dismissed: bool,
    _subscription: Subscription,
}

impl InstallBanner {
    pub fn new(core: Entity<Core>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.subscribe(&core, |this, _, event: &StateChanged, cx| {
            if event.touches(Slice::Install) {
                this.refresh(cx);
            }
        });
        let mut banner = Self {
            core,
            missing: None,
            dismissed: false,
            _subscription: subscription,
        };
        banner.refresh(cx);
        banner
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let missing = self.core.read(cx).read(|state| missing(&state.install));
        if missing != self.missing {
            self.missing = missing;
            cx.notify();
        }
    }

    /// Both installs at once: the common case is one folder for both.
    fn pick_install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = Pick::file(t("shell.install.pickTitle")).filter("ForgedAlliance.exe", &["exe"]);
        file_picker::pick(pick, window, cx, |this, path, _, cx| {
            let path = path.to_string_lossy().into_owned();
            let core = this.core.read(cx);
            core.dispatch(SettingsCommand::SetGamePath { path: path.clone() });
            core.dispatch(SettingsCommand::SetReplayGamePath { path });
        });
    }

    /// The same folder dialog as the Forged Alliance row in Settings, Paths.
    fn pick_original_game(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = Pick::folder(t("settings.paths.originalGamePickTitle"));
        file_picker::pick(pick, window, cx, |this, path, _, cx| {
            let patch = PathPreferencesPatch {
                original_game_dir: Some(path.to_string_lossy().into_owned()),
                ..Default::default()
            };
            this.core
                .read(cx)
                .dispatch(SettingsCommand::PatchPaths { patch });
        });
    }
}

impl Render for InstallBanner {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(missing) = self.missing.filter(|_| !self.dismissed) else {
            return div().id("install-banner");
        };
        let colors = tokens(cx).clone();
        let (glyph, title, hint) = match missing {
            Missing::OriginalGame => (
                "alert",
                "shell.install.originalMissing",
                "shell.install.originalMissingHint",
            ),
            Missing::NotDownloadedYet => (
                "download",
                "shell.install.notDownloadedYet",
                "shell.install.notDownloadedYetHint",
            ),
            Missing::GameOnly => (
                "lock",
                "shell.install.noGameConfigured",
                "shell.install.replayOnlyHint",
            ),
            Missing::Everything => (
                "lock",
                "shell.install.notFound",
                "shell.install.missingHint",
            ),
        };
        let check_again = crate::controls::button("install-banner-check")
            .h(px(32.))
            .label(t("shell.install.checkAgain"))
            .tooltip(t("shell.install.checkAgainTitle"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.core.read(cx).dispatch(SettingsCommand::CheckInstalls);
            }));
        let close = crate::controls::button("install-banner-close")
            .ghost()
            .small()
            .size(px(26.))
            .icon(icon("close").size(px(14.)))
            .tooltip(t("shell.install.dismissTitle"))
            .accessibility_label(t("shell.install.dismiss"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.dismissed = true;
                cx.notify();
            }));
        let actions = div().flex().flex_none().items_center().gap(colors.space(2));
        let actions = if missing == Missing::OriginalGame {
            actions.child(
                crate::controls::button("install-banner-original")
                    .primary()
                    .h(px(32.))
                    .label(t("shell.install.chooseOriginal"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.pick_original_game(window, cx);
                    })),
            )
        } else {
            // Not the primary action when the client is about to download the
            // game itself: it is for somebody who keeps an install elsewhere.
            let locate = crate::controls::button("install-banner-locate")
                .h(px(32.))
                .label(t("shell.install.locate"))
                .on_click(cx.listener(|this, _, window, cx| this.pick_install(window, cx)));
            let locate = if missing == Missing::NotDownloadedYet {
                locate.ghost()
            } else {
                locate.primary()
            };
            actions.child(locate).child(
                crate::controls::button("install-banner-settings")
                    .h(px(32.))
                    .label(t("shell.install.settings"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.core
                            .read(cx)
                            .dispatch(NavCommand::Select { tab: Tab::Settings });
                    })),
            )
        };
        let narrow = window.viewport_size().width <= px(900.);
        div()
            .id("install-banner")
            .role(Role::Status)
            .aria_label(t(title))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(colors.space(3))
            .px(px(if narrow { 22. } else { 28. }))
            .py(px(10.))
            .bg(colors.surface_raised)
            .border_b_1()
            .border_color(colors.border_strong)
            // The status colour as a 3 px edge, as the web client's inset shadow.
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(px(3.))
                    .bg(colors.warn),
            )
            .relative()
            .child(
                div()
                    .flex_none()
                    .text_color(colors.color("warn-text"))
                    .child(icon(glyph).size(px(16.))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .flex_1()
                    .min_w(px(200.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::BOLD)
                            .child(t(title)),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(t(hint)),
                    ),
            )
            .child(actions.child(check_again).child(close))
    }
}

#[cfg(test)]
mod tests {
    use super::{missing, Missing};
    use faf_domain::state::InstallState;

    fn checked() -> InstallState {
        InstallState {
            checked: true,
            ..Default::default()
        }
    }

    #[test]
    fn banner_follows_the_install_state() {
        // Nothing is said before the first check.
        assert_eq!(missing(&InstallState::default()), None);

        let mut install = checked();
        assert_eq!(missing(&install), Some(Missing::Everything));

        install.replay_ready = true;
        assert_eq!(missing(&install), Some(Missing::GameOnly));

        // A fresh machine: FAF's install is on its way, so the player's own
        // game comes first when it is missing too.
        install.game_pending = true;
        assert_eq!(missing(&install), Some(Missing::OriginalGame));
        install.resolved.original_game_dir = "Forged Alliance".into();
        assert_eq!(missing(&install), Some(Missing::NotDownloadedYet));

        install.game_pending = false;
        install.game_ready = true;
        assert_eq!(missing(&install), None);
    }
}
