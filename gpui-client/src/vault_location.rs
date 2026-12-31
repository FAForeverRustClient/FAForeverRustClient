//! The warning about a vault the game cannot read, ported from
//! `ui/src/features/shell/VaultLocationDialog.tsx` and `vaultLocation.ts`.
//!
//! Two kinds of folder break the maps and mods the game mounts: one a sync
//! service owns (OneDrive above all, since Windows moves Documents into it),
//! which holds files or keeps only placeholders of them, and one whose path
//! has characters outside ASCII, which the engine cannot open. The warning
//! shows once per start of the client. Confirming moves both folders to the
//! fallback location; cancelling leaves everything where it is.

use std::rc::Rc;

use faf_domain::state::{InstallState, SettingsCommand};
use gpui_kit::component::{button::ButtonVariants, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_args};
use crate::theme::tokens;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Problem {
    SyncFolder,
    NonAscii,
}

/// Whether one path segment is a folder a sync service creates.
fn is_sync_folder(segment: &str) -> bool {
    let name = segment.trim().to_lowercase();
    matches!(
        name.as_str(),
        "onedrive"
            | "dropbox"
            | "google drive"
            | "googledrive"
            | "my drive"
            | "icloud drive"
            | "iclouddrive"
    ) || name
        .strip_prefix("onedrive - ")
        .is_some_and(|account| !account.is_empty())
        || name
            .strip_prefix("dropbox (")
            .and_then(|rest| rest.strip_suffix(')'))
            .is_some_and(|account| !account.is_empty())
}

/// The first problem with the maps or mods folder. An empty path is one not
/// resolved yet, and has no problem.
fn problem(maps_dir: &str, mods_dir: &str) -> Option<(Problem, String)> {
    [maps_dir, mods_dir].into_iter().find_map(|path| {
        let found = if path.split(['\\', '/']).any(is_sync_folder) {
            Problem::SyncFolder
        } else if !path.is_ascii() {
            Problem::NonAscii
        } else {
            return None;
        };
        Some((found, path.to_owned()))
    })
}

fn found(install: &InstallState) -> Option<(Problem, String)> {
    problem(&install.resolved.maps_dir, &install.resolved.mods_dir)
}

/// Asks once, as soon as the folders are known and What's new is out of the
/// way: two dialogs on top of each other answer neither.
pub struct VaultLocation {
    asked: bool,
    _subscription: Option<Subscription>,
}

impl VaultLocation {
    pub fn new(core: &Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The fallback is ProgramData; elsewhere the client picks the paths
        // the game runs under itself.
        if !cfg!(windows) {
            return Self {
                asked: true,
                _subscription: None,
            };
        }
        let subscription = cx.subscribe_in(
            core,
            window,
            |this, core, event: &StateChanged, window, cx| {
                if [Slice::Install, Slice::ClientUpdate, Slice::Auth]
                    .into_iter()
                    .any(|slice| event.touches(slice))
                {
                    this.ask(core, window, cx);
                }
            },
        );
        let held = core.clone();
        // Dialogs need the window's root, which is still being built.
        cx.defer_in(window, move |this, window, cx| this.ask(&held, window, cx));
        Self {
            asked: false,
            _subscription: Some(subscription),
        }
    }

    fn ask(&mut self, core: &Entity<Core>, window: &mut Window, cx: &mut Context<Self>) {
        // Another dialog on screen goes first: two on top of each other answer
        // neither, and the update gate closes itself as the topmost one.
        if self.asked || window.has_active_dialog(cx) {
            return;
        }
        let Some((problem, path)) = core.read(cx).read(|state| {
            (state.auth.player.is_some() && state.client_update.whats_new.is_none())
                .then(|| found(&state.install))
                .flatten()
        }) else {
            return;
        };
        self.asked = true;
        let core = core.clone();
        let body: SharedString = t_args(
            match problem {
                Problem::SyncFolder => "vaultLocation.syncFolder",
                Problem::NonAscii => "vaultLocation.nonAscii",
            },
            &[("path", &path)],
        )
        .into();
        let confirm = Rc::new(move |cx: &App| {
            core.read(cx).dispatch(SettingsCommand::MoveVaultToFallback);
        });
        window.open_dialog(cx, move |dialog, _, cx| {
            let colors = tokens(cx).clone();
            let confirm = confirm.clone();
            dialog.centered().title(t("vaultLocation.title")).child(
                div()
                    .flex()
                    .flex_col()
                    .gap(colors.space(3))
                    .text_size(px(13.))
                    .child(div().text_color(colors.muted).child(body.clone()))
                    .child(
                        div()
                            .text_color(colors.color("warn-text"))
                            .child(t("vaultLocation.move")),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(colors.space(2))
                            .child(
                                crate::controls::button("vault-location-cancel")
                                    .h(px(32.))
                                    .raised()
                                    .label(t("common.cancel"))
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                crate::controls::button("vault-location-move")
                                    .h(px(32.))
                                    .label(t("vaultLocation.confirm"))
                                    .primary()
                                    .on_click(move |_, window, cx| {
                                        confirm(cx);
                                        window.close_dialog(cx);
                                    }),
                            ),
                    ),
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    #[test]
    fn names_the_folder_the_game_cannot_read() {
        let kind = |maps: &str, mods: &str| problem(maps, mods).map(|(kind, _)| kind);
        assert_eq!(kind("", ""), None);
        assert_eq!(kind("C:\\Users\\Ada\\maps", "C:\\Users\\Ada\\mods"), None);
        for path in [
            "C:\\Users\\Ada\\OneDrive\\Documents\\maps",
            "C:/Users/Ada/OneDrive - School/maps",
            "D:\\Dropbox (Personal)\\maps",
            "G:\\My Drive\\maps",
            "C:\\Users\\Ada\\iCloudDrive\\maps",
        ] {
            assert_eq!(kind(path, ""), Some(Problem::SyncFolder), "{path}");
        }
        // Only whole segments count.
        assert_eq!(kind("C:\\OneDriveBackup\\maps", ""), None);
        assert_eq!(
            problem("C:\\maps", "C:\\Users\\\u{418}\u{432}\u{430}\u{43d}\\mods"),
            Some((
                Problem::NonAscii,
                "C:\\Users\\\u{418}\u{432}\u{430}\u{43d}\\mods".into()
            ))
        );
    }
}
