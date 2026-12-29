//! Paths and Client Folders settings panels.
//!
//! Ports `PathsSettingsSection.tsx`, `GamePathsSection.tsx`, and
//! `FoldersSettingsSection.tsx`. Every path is picked with the native dialog
//! (`file_picker.rs`) and saved at once, as in the web client, which offers
//! no field to type one into.

use std::rc::Rc;

use crate::controls::Button;
use faf_domain::state::settings::PathPreferencesPatch;
use faf_domain::state::{InstallState, SettingsCommand, SettingsState};
use gpui_kit::component::Disableable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::Core;
use crate::file_picker::{self, Pick};
use crate::i18n::t;
use crate::theme::Tokens;

use super::controls::{
    open_folder_in_file_manager, plain_error, setting_row, settings_group, status_notice,
    NoticeAction, NoticeTone,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PathField {
    GameExe,
    ReplayExe,
    OriginalGameDir,
    VaultDir,
    MapsDir,
    ModsDir,
    ReplaysDir,
    MapGeneratorDir,
    GamePrefsPath,
    JavaPath,
    WinePrefix,
}

const CONTENT_FIELDS: [PathField; 9] = [
    PathField::OriginalGameDir,
    PathField::VaultDir,
    PathField::MapsDir,
    PathField::ModsDir,
    PathField::ReplaysDir,
    PathField::MapGeneratorDir,
    PathField::GamePrefsPath,
    PathField::JavaPath,
    PathField::WinePrefix,
];

impl PathField {
    fn label_key(self) -> &'static str {
        match self {
            Self::GameExe => "settings.paths.gameInstall",
            Self::ReplayExe => "settings.paths.replayInstall",
            Self::OriginalGameDir => "settings.paths.originalGame",
            Self::VaultDir => "settings.paths.vault",
            Self::MapsDir => "settings.paths.maps",
            Self::ModsDir => "settings.paths.mods",
            Self::ReplaysDir => "settings.paths.replays",
            Self::MapGeneratorDir => "settings.paths.mapGenerator",
            Self::GamePrefsPath => "settings.paths.gamePrefs",
            Self::JavaPath => "settings.paths.java",
            Self::WinePrefix => "settings.paths.winePrefix",
        }
    }

    fn configured(self, settings: &SettingsState) -> &str {
        match self {
            Self::GameExe => &settings.game_path,
            Self::ReplayExe => &settings.replay_game_path,
            Self::OriginalGameDir => &settings.paths.original_game_dir,
            Self::VaultDir => &settings.paths.vault_dir,
            Self::MapsDir => &settings.paths.maps_dir,
            Self::ModsDir => &settings.paths.mods_dir,
            Self::ReplaysDir => &settings.paths.replays_dir,
            Self::MapGeneratorDir => &settings.paths.map_generator_dir,
            Self::GamePrefsPath => &settings.paths.game_prefs_path,
            Self::JavaPath => &settings.paths.java_path,
            Self::WinePrefix => &settings.paths.wine_prefix,
        }
    }

    fn resolved(self, install: &InstallState) -> &str {
        match self {
            Self::GameExe | Self::ReplayExe => "",
            Self::OriginalGameDir => &install.resolved.original_game_dir,
            Self::VaultDir => &install.resolved.vault_dir,
            Self::MapsDir => &install.resolved.maps_dir,
            Self::ModsDir => &install.resolved.mods_dir,
            Self::ReplaysDir => &install.resolved.replays_dir,
            Self::MapGeneratorDir => &install.resolved.map_generator_dir,
            Self::GamePrefsPath => &install.resolved.game_prefs_path,
            Self::JavaPath => &install.resolved.java_path,
            Self::WinePrefix => &install.resolved.wine_prefix,
        }
    }

    /// The dialog that picks this path, opening at `start`
    /// (`PathsSettingsSection.tsx`, `GamePathsSection.tsx`).
    fn pick(self, start: &str) -> Pick {
        let pick = match self {
            Self::GameExe | Self::ReplayExe => {
                Pick::file(t(self.label_key())).filter("ForgedAlliance.exe", &["exe"])
            }
            Self::GamePrefsPath => Pick::file(t(self.label_key())).filter("game.prefs", &["prefs"]),
            Self::JavaPath => Pick::file(t(self.label_key())),
            Self::OriginalGameDir => Pick::folder(t("settings.paths.originalGamePickTitle")),
            _ => Pick::folder(t(self.label_key())),
        };
        pick.starting_at(start)
    }

    fn dispatch(self, core: &Entity<Core>, value: String, cx: &App) {
        let cleaned = value.trim().trim_matches('"').trim().to_string();
        match self {
            Self::GameExe => {
                core.read(cx)
                    .dispatch(SettingsCommand::SetGamePath { path: cleaned });
            }
            Self::ReplayExe => {
                core.read(cx)
                    .dispatch(SettingsCommand::SetReplayGamePath { path: cleaned });
            }
            other => {
                let mut patch = PathPreferencesPatch::default();
                match other {
                    Self::OriginalGameDir => patch.original_game_dir = Some(cleaned),
                    Self::VaultDir => patch.vault_dir = Some(cleaned),
                    Self::MapsDir => patch.maps_dir = Some(cleaned),
                    Self::ModsDir => patch.mods_dir = Some(cleaned),
                    Self::ReplaysDir => patch.replays_dir = Some(cleaned),
                    Self::MapGeneratorDir => patch.map_generator_dir = Some(cleaned),
                    Self::GamePrefsPath => patch.game_prefs_path = Some(cleaned),
                    Self::JavaPath => patch.java_path = Some(cleaned),
                    Self::WinePrefix => patch.wine_prefix = Some(cleaned),
                    Self::GameExe | Self::ReplayExe => unreachable!(),
                }
                core.read(cx)
                    .dispatch(SettingsCommand::PatchPaths { patch });
            }
        }
    }
}

pub(crate) const CLIENT_FOLDERS: [(&str, &str); 7] = [
    ("maps", "settings.folders.maps"),
    ("mods", "settings.folders.mods"),
    ("replays", "settings.folders.replays"),
    ("vault", "settings.folders.vault"),
    ("gameCache", "settings.folders.gameCache"),
    ("gamePrefs", "settings.folders.gamePrefs"),
    ("gamePrefsBackups", "settings.folders.gamePrefsBackups"),
];

#[derive(Default)]
pub struct PathsUiState {
    pub folder_failure: Option<(&'static str, String)>,
}

pub fn open_client_folder_by_id(id: &'static str) -> Result<(), String> {
    let path = faf_app::infra::client_folder(id)?;
    open_folder_in_file_manager(&path, id == "gamePrefs")
}

pub fn render_paths_panels(
    view: &super::SettingsView,
    colors: &Tokens,
    cx: &mut Context<super::SettingsView>,
) -> Vec<AnyElement> {
    let core = &view.core;
    let settings = &view.settings;
    let install = &view.install;

    let mut path_rows: Vec<AnyElement> = Vec::new();

    // Game and Replay executable paths
    path_rows.push(
        render_exe_path_row(
            PathField::GameExe,
            &settings.game_path,
            install.game_ready,
            install.game_pending,
            colors,
            cx,
        )
        .into_any_element(),
    );
    path_rows.push(
        render_exe_path_row(
            PathField::ReplayExe,
            &settings.replay_game_path,
            install.replay_ready,
            install.replay_pending,
            colors,
            cx,
        )
        .into_any_element(),
    );

    // Content & support paths
    for field in CONTENT_FIELDS {
        if field == PathField::WinePrefix && cfg!(target_os = "windows") {
            continue;
        }
        path_rows
            .push(render_content_path_row(view, field, install, colors, cx).into_any_element());
    }

    // Group 2: Client folders
    let mut folder_items: Vec<AnyElement> = Vec::new();
    let folder_buttons = div()
        .flex()
        .flex_wrap()
        .justify_end()
        .gap(colors.space(2))
        .children(CLIENT_FOLDERS.into_iter().map(|(id, label_key)| {
            crate::controls::button(SharedString::from(format!("settings-folder-{id}")))
                .h(px(32.))
                .label(t(label_key))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_client_folder(id, cx);
                }))
        }));

    folder_items.push(
        setting_row(
            t("settings.folders.label"),
            None,
            None,
            None,
            folder_buttons,
            colors,
        )
        .into_any_element(),
    );

    if let Some((failed_id, reason)) = &view.paths_ui.folder_failure {
        let retry_id = *failed_id;
        let weak = cx.entity().downgrade();
        let retry_cb: NoticeAction = Rc::new(move |_, cx| {
            let _ = weak.update(cx, |this, cx| this.open_client_folder(retry_id, cx));
        });
        folder_items.push(
            div()
                .py(colors.space(2))
                .child(status_notice(
                    "settings-folder-error",
                    NoticeTone::Error,
                    plain_error(reason),
                    Some((t("common.retry"), retry_cb)),
                ))
                .into_any_element(),
        );
    }

    let _ = core;
    vec![
        settings_group("settings-group-paths", None, path_rows, colors).into_any_element(),
        settings_group(
            "settings-group-folders",
            Some(t("settings.section.folders.title")),
            folder_items,
            colors,
        )
        .into_any_element(),
    ]
}

/// "Browse…": pick the path in the native dialog and save it at once.
fn browse_button(field: PathField, start: String, cx: &mut Context<super::SettingsView>) -> Button {
    crate::controls::button(SharedString::from(format!(
        "settings-path-browse-{}",
        field.label_key()
    )))
    .h(px(34.))
    .label(t("settings.paths.browse"))
    .on_click(cx.listener(move |_, _, window, cx| {
        file_picker::pick(field.pick(&start), window, cx, move |this, path, _, cx| {
            field.dispatch(&this.core, path.to_string_lossy().into_owned(), cx);
        });
    }))
}

/// One path as the web `settings-path-row`: the label, the path in the
/// monospace face and its status under it, the actions at the end.
fn path_row(
    label: String,
    value: String,
    status: (String, Hsla),
    actions: Div,
    colors: &Tokens,
) -> Div {
    let (hit, anchor) = super::controls::match_search(&[&label, &value]);
    div()
        .relative()
        .when_some(anchor, |row, anchor| {
            row.child(
                div()
                    .absolute()
                    .id("settings-search-hit")
                    .anchor_scroll(Some(anchor)),
            )
        })
        .when(hit, |d| {
            d.bg(colors.surface_raised)
                .border_l_2()
                .border_color(colors.accent)
                .pl(px(8.))
        })
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x(colors.space(3))
        .gap_y(colors.space(2))
        .py(px(14.))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_grow(1.)
                .flex_basis(px(220.))
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(crate::text_scale::body())
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.text)
                        .child(label),
                )
                .child(
                    div()
                        .truncate()
                        .font_family(colors.mono_font_family.clone())
                        .text_size(px(12.))
                        .text_color(colors.text)
                        .child(value),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(status.1)
                        .child(status.0),
                ),
        )
        .child(
            actions
                .flex_none()
                .flex()
                .items_center()
                .gap(colors.space(2)),
        )
}

fn render_exe_path_row(
    field: PathField,
    path: &str,
    ready: bool,
    pending: bool,
    colors: &Tokens,
    cx: &mut Context<super::SettingsView>,
) -> Div {
    let status = if path.is_empty() {
        (t("settings.paths.unset"), colors.subtle)
    } else if ready {
        (t("settings.paths.ok"), colors.color("ok-text"))
    } else if pending {
        (t("settings.paths.pending"), colors.color("warn-text"))
    } else {
        (t("settings.paths.missing"), colors.color("error-text"))
    };
    let value = if path.is_empty() {
        t("settings.paths.unset")
    } else {
        path.to_string()
    };
    path_row(
        t(field.label_key()),
        value,
        status,
        div().child(browse_button(field, path.to_string(), cx)),
        colors,
    )
}

fn render_content_path_row(
    view: &super::SettingsView,
    field: PathField,
    install: &InstallState,
    colors: &Tokens,
    cx: &mut Context<super::SettingsView>,
) -> Div {
    let configured = field.configured(&view.settings);
    let resolved = field.resolved(install);
    // Only the original game resolves to nothing: every other location has a
    // fallback.
    let status = if resolved.is_empty() && field == PathField::OriginalGameDir {
        (t("settings.paths.notFound"), colors.color("error-text"))
    } else if !configured.is_empty() {
        (t("settings.paths.custom"), colors.color("ok-text"))
    } else {
        (t("settings.paths.automatic"), colors.subtle)
    };
    // The resolved location, always: when it was not set here it is the only
    // way to see where the fallback landed.
    let value = if resolved.is_empty() {
        t("settings.paths.unset")
    } else {
        resolved.to_string()
    };
    let core_reset = view.core.clone();
    let start = if configured.is_empty() {
        resolved.to_string()
    } else {
        configured.to_string()
    };
    path_row(
        t(field.label_key()),
        value,
        status,
        div().child(browse_button(field, start, cx)).child(
            crate::controls::button(SharedString::from(format!(
                "settings-path-reset-{}",
                field.label_key()
            )))
            .h(px(34.))
            .disabled(configured.is_empty())
            .label(t("settings.paths.reset"))
            .tooltip(t("settings.paths.resetHint"))
            .on_click(move |_, _, cx| {
                field.dispatch(&core_reset, String::new(), cx);
            }),
        ),
        colors,
    )
}
