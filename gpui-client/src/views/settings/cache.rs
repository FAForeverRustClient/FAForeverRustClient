//! Game Cache settings panel and cached version release date lookup.
//!
//! Ports `GameCacheSettingsSection.tsx` and `cachedVersionRelease.ts`.

use faf_domain::protocol::changelog::ChangelogRelease;
use faf_domain::state::settings::{GamePreferencesPatch, MAX_KEPT_GENERATED_MAPS};
use faf_domain::state::{CachedGameVersion, GameCacheInfo, GamePreferences, SettingsCommand};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable, Sizable, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::Core;
use crate::i18n::{t, t_args, t_count};
use crate::theme::{icon, Tokens};

use super::controls::{
    format_bytes, number_field, open_folder_in_file_manager, open_https_url, setting_block,
    setting_row, setting_switch, settings_group, settings_select,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CachedVersionRelease {
    Dated(String),
    Development,
    Unknown,
}

fn is_development_version(version: &CachedGameVersion) -> bool {
    let lower_name = version.name.to_ascii_lowercase();
    let name_is_dev = lower_name == "faf develop"
        || lower_name.starts_with("faf develop ")
        || lower_name == "faf beta"
        || lower_name.starts_with("faf beta ");
    let url_is_dev = version.url.as_deref().is_some_and(|url| {
        let lower = url.to_ascii_lowercase();
        lower.starts_with("https://github.com/faforever/fa/commit/")
            || lower.starts_with("https://github.com/faforever/fa/commits/")
            || lower.starts_with("https://github.com/faforever/fa/tree/")
    });
    name_is_dev || url_is_dev
}

pub fn cached_version_release_id(version: &CachedGameVersion) -> Option<String> {
    if !is_development_version(version) && version.version > 0 {
        Some(version.version.to_string())
    } else {
        None
    }
}

/// Exact release date lookup against `changelog.releases`, mirroring
/// `cachedVersionRelease.ts`. Never invents dates or uses legacy notes.
pub fn cached_version_release(
    version: &CachedGameVersion,
    releases: &[ChangelogRelease],
) -> CachedVersionRelease {
    if is_development_version(version) {
        return CachedVersionRelease::Development;
    }
    let Some(id) = cached_version_release_id(version) else {
        return CachedVersionRelease::Unknown;
    };
    let Some(release) = releases.iter().find(|candidate| candidate.id == id) else {
        return CachedVersionRelease::Unknown;
    };
    if release.kind == "Legacy notes" || !is_valid_iso_date(&release.date) {
        return CachedVersionRelease::Unknown;
    }
    CachedVersionRelease::Dated(release.date.clone())
}

fn is_valid_iso_date(date: &str) -> bool {
    let bytes = date.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        date[0..4].parse::<i32>(),
        date[5..7].parse::<u32>(),
        date[8..10].parse::<u32>(),
    ) else {
        return false;
    };
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
            if leap {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    day <= max_day
}

fn lifetime_label(days: u32) -> String {
    match days {
        30 => t("settings.game.cacheLifetime.default"),
        0 => t("settings.game.cacheLifetime.disabled"),
        other => {
            let s = other.to_string();
            t_args("settings.game.cacheLifetime.days", &[("days", &s)])
        }
    }
}

fn size_alert_label(gb: u32) -> String {
    match gb {
        10 => t("settings.game.cacheSizeAlert.default"),
        0 => t("settings.game.cacheSizeAlert.disabled"),
        other => {
            let s = other.to_string();
            t_args("settings.game.cacheSizeAlert.gb", &[("gb", &s)])
        }
    }
}

fn dispatch_game(core: &Entity<Core>, patch: GamePreferencesPatch, cx: &App) {
    core.read(cx).dispatch(SettingsCommand::PatchGame {
        patch: Box::new(patch),
    });
}

fn open_cache_folder() {
    if let Ok(path) = faf_app::infra::client_folder("gameCache") {
        let _ = open_folder_in_file_manager(&path, false);
    }
}

fn open_version_folder(name: &str) {
    if let Ok(cache_root) = faf_app::infra::cache_dir() {
        let sanitized = faf_app::infra::sanitize_folder_name(name);
        let version_dir = cache_root.join("versions").join(&sanitized);
        let target = if version_dir.is_dir() {
            version_dir
        } else {
            cache_root.join("game_files")
        };
        let _ = open_folder_in_file_manager(&target, false);
    }
}

// The panel lives only while the Cache page is mounted. A fresh visit
// measures the directory again, while ordinary redraws reuse the result.
#[derive(Clone, Copy, PartialEq)]
enum CachePanel {
    Pictures,
    Responses,
    Replays,
    News,
}

/// Keep the measurements and total in sync without rescanning on paint.
pub(super) struct Storage {
    panels: Vec<Entity<CacheUsage>>,
    maps: UsageState,
    _measurement: Task<()>,
}

impl Storage {
    pub(super) fn new(maps_dir: String, cx: &mut Context<super::SettingsView>) -> Self {
        let panels = [
            CachePanel::Pictures,
            CachePanel::Responses,
            CachePanel::Replays,
            CachePanel::News,
        ]
        .into_iter()
        .map(|kind| {
            let panel = cx.new(|cx| CacheUsage::request(kind, false, cx));
            cx.observe(&panel, |_, _, cx| cx.notify()).detach();
            panel
        })
        .collect();
        Self {
            panels,
            maps: UsageState::Pending,
            _measurement: Self::measure_maps(maps_dir, cx),
        }
    }

    fn measure_maps(maps_dir: String, cx: &mut Context<super::SettingsView>) -> Task<()> {
        let task = cx.background_spawn(async move { generated_usage(&maps_dir) });
        cx.spawn(async move |owner, cx| {
            let result = task.await;
            let _ = owner.update(cx, |view, cx| {
                if let Some(storage) = &mut view.storage {
                    storage.maps = result.map_or(UsageState::Failed, UsageState::Ready);
                    cx.notify();
                }
            });
        })
    }

    pub(super) fn remeasure_maps(
        &mut self,
        maps_dir: String,
        cx: &mut Context<super::SettingsView>,
    ) {
        self.maps = UsageState::Pending;
        self._measurement = Self::measure_maps(maps_dir, cx);
    }

    fn summary(&self, game: f64, colors: &Tokens, cx: &App) -> AnyElement {
        let mut total = game;
        let mut incomplete = false;
        let mut rows = div().flex().flex_col().gap(px(6.)).py(px(12.));
        let line = |key: &'static str, size: String| {
            div()
                .flex()
                .justify_between()
                .gap(px(8.))
                .text_size(px(12.))
                .child(div().text_color(colors.muted).child(t(key)))
                .child(div().text_color(colors.text).child(size))
        };
        rows = rows.child(line("settings.game.cacheStorage", format_bytes(game)));
        let mut measure = |state: &UsageState| match state {
            UsageState::Ready(usage) => {
                total += usage.bytes as f64;
                format_bytes(usage.bytes as f64)
            }
            UsageState::Pending => {
                incomplete = true;
                "...".into()
            }
            UsageState::Failed => {
                incomplete = true;
                "N/A".into()
            }
        };
        for panel in &self.panels {
            let panel = panel.read(cx);
            let name = match panel.kind {
                CachePanel::Pictures => "settings.pictures.title",
                CachePanel::Responses => "settings.responses.title",
                CachePanel::Replays => "settings.replaysCache.title",
                CachePanel::News => "settings.newsCache.title",
            };
            rows = rows.child(line(name, measure(&panel.result)));
        }
        rows = rows.child(line("maps.generate.resultTitle", measure(&self.maps)));
        if !incomplete {
            rows = rows.child(
                div()
                    .flex()
                    .justify_between()
                    .gap(px(8.))
                    .pt(px(8.))
                    .border_t_1()
                    .border_color(colors.border)
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.text)
                    .child(t("settings.storage.total"))
                    .child(format_bytes(total)),
            );
        }
        settings_group("cache-summary", None, vec![rows.into_any_element()], colors)
            .into_any_element()
    }
}

fn generated_usage(maps_dir: &str) -> std::io::Result<crate::http::disk::Usage> {
    use faf_domain::protocol::map_generator::is_generated_map;
    let mut usage = crate::http::disk::Usage::default();
    let entries = match std::fs::read_dir(maps_dir) {
        Ok(entries) => entries,
        Err(e) if maps_dir.is_empty() || e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(usage)
        }
        Err(e) => return Err(e),
    };
    let mut pending = Vec::new();
    for entry in entries {
        let entry = entry?;
        if entry.file_type()?.is_dir() && is_generated_map(&entry.file_name().to_string_lossy()) {
            pending.push(entry.path());
        }
    }
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let meta = entry.metadata()?;
            if meta.is_dir() {
                pending.push(entry.path());
            } else if meta.is_file() {
                usage.bytes += meta.len();
                usage.files += 1;
            }
        }
    }
    Ok(usage)
}

struct CacheUsage {
    kind: CachePanel,
    result: UsageState,
    _inspection: Option<Task<()>>,
}

enum UsageState {
    Pending,
    Ready(crate::http::disk::Usage),
    Failed,
}

impl CacheUsage {
    fn request(kind: CachePanel, clear: bool, cx: &mut Context<Self>) -> Self {
        let cache = cx.try_global::<crate::http::disk::DiskCache>().cloned();
        let task = cx.background_spawn(async move {
            let (bytes, files) = match kind {
                CachePanel::Pictures => return cache?.inspect(clear).await,
                CachePanel::Responses => faf_app::infra::inspect_response_cache(clear)?,
                CachePanel::Replays => faf_app::infra::inspect_replay_cache(clear)?,
                CachePanel::News => crate::views::news::inspect_cache(clear)?,
            };
            Some(crate::http::disk::Usage { bytes, files })
        });
        let ui_task = cx.spawn(async move |view, cx| {
            let usage = task.await;
            let _ = view.update(cx, |this, cx| {
                this.result = usage.map_or(UsageState::Failed, UsageState::Ready);
                cx.notify();
            });
        });
        Self {
            kind,
            result: UsageState::Pending,
            // Leaving Settings may cancel a read, but must not cancel an
            // explicit Clear before the background job reaches its worker.
            _inspection: if clear {
                ui_task.detach();
                None
            } else {
                Some(ui_task)
            },
        }
    }
}

impl Render for CacheUsage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::component::Disableable;

        let colors = crate::theme::tokens(cx).clone();
        let (title, hint, clear) = match self.kind {
            CachePanel::Pictures => (
                "settings.pictures.title",
                "settings.pictures.hint",
                "settings.pictures.clear",
            ),
            CachePanel::Responses => (
                "settings.responses.title",
                "settings.responses.hint",
                "settings.responses.clear",
            ),
            CachePanel::Replays => (
                "settings.replaysCache.title",
                "settings.replaysCache.hint",
                "settings.replaysCache.clear",
            ),
            CachePanel::News => (
                "settings.newsCache.title",
                "settings.newsCache.hint",
                "settings.newsCache.clear",
            ),
        };
        let pictures = self.kind == CachePanel::Pictures;
        let label = match self.result {
            UsageState::Ready(usage) => t_args(
                if pictures {
                    "settings.pictures.usage"
                } else {
                    "settings.dataCache.usage"
                },
                &[
                    ("count", &usage.files.to_string()),
                    ("size", &format_bytes(usage.bytes as f64)),
                    ("limit", &format_bytes(crate::http::disk::LIMIT as f64)),
                ],
            ),
            UsageState::Pending => t("embed.loading"),
            UsageState::Failed => t(if pictures {
                "settings.pictures.failed"
            } else {
                "settings.dataCache.failed"
            }),
        };
        let busy = matches!(self.result, UsageState::Pending);
        let empty = matches!(self.result, UsageState::Ready(usage) if usage.files == 0);
        let actions = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(colors.space(2))
            .child(
                crate::controls::button(("settings-cache-refresh", self.kind as usize))
                    .h(px(32.))
                    .label(crate::i18n::label("settings.game.refreshCache"))
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| {
                        *this = Self::request(this.kind, false, cx);
                        cx.notify();
                    })),
            )
            .child(
                crate::controls::button(("settings-cache-clear", self.kind as usize))
                    .h(px(32.))
                    .label(crate::i18n::label(clear))
                    .disabled(busy || empty)
                    .on_click(cx.listener(|this, _, _, cx| {
                        *this = Self::request(this.kind, true, cx);
                        cx.notify();
                    })),
            );
        settings_group(
            ("settings-cache-group", self.kind as usize),
            Some(t(title)),
            vec![
                setting_row(label, Some(t(hint)), None, None, actions, &colors).into_any_element(),
            ],
            &colors,
        )
    }
}

fn confirm_removal(
    core: Entity<Core>,
    target: Option<(String, i32)>,
    window: &mut Window,
    cx: &mut App,
) {
    if window.has_active_dialog(cx) {
        return;
    }
    window.open_dialog(cx, move |dialog, _, cx| {
        let colors = crate::theme::tokens(cx).clone();
        let owner = core.clone();
        let selection = target.clone();
        let title = target
            .as_ref()
            .map(|(name, _)| name.clone())
            .unwrap_or_else(|| t("settings.storage.clearAll"));
        let confirm_label = if target.is_some() {
            t("settings.game.companions.remove")
        } else {
            t("settings.storage.clearAll")
        };
        dialog.centered().title(title).width(px(490.)).child(
            div()
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .text_color(colors.muted)
                        .child(t(if target.is_some() {
                            "settings.storage.confirmOne"
                        } else {
                            "settings.storage.confirmAll"
                        })),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            crate::controls::button("cancel-clear")
                                .h(px(32.))
                                .label(t("common.cancel"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            crate::controls::button("confirm-clear")
                                .h(px(32.))
                                .danger()
                                .label(confirm_label)
                                .on_click(move |_, window, cx| {
                                    let command = match selection.clone() {
                                        Some((name, version)) => {
                                            SettingsCommand::RemoveGameVersion { name, version }
                                        }
                                        None => SettingsCommand::ClearGameCache,
                                    };
                                    owner.read(cx).dispatch(command);
                                    window.close_dialog(cx);
                                }),
                        ),
                ),
        )
    });
}

pub fn render_cache_panels(
    storage: Option<&Storage>,
    core: &Entity<Core>,
    prefs: &GamePreferences,
    cache_info: &GameCacheInfo,
    releases: &[ChangelogRelease],
    colors: &Tokens,
    cx: &mut Context<super::SettingsView>,
) -> Vec<AnyElement> {
    // Group 1: Retention & alerts
    let mut group1: Vec<AnyElement> = Vec::new();

    let core_kgm = core.clone();
    let core_kgml = core.clone();
    let limit_hint = SharedString::from(t("settings.game.keepGeneratedMapsLimitHint"));
    let keep_control = div()
        .flex()
        .items_center()
        .gap(colors.space(2))
        .child(setting_switch(
            "settings-cache-keep-gen",
            prefs.keep_generated_maps,
            false,
            t("settings.game.keepGeneratedMaps"),
            move |keep_generated_maps, _, cx| {
                dispatch_game(
                    &core_kgm,
                    GamePreferencesPatch {
                        keep_generated_maps: Some(keep_generated_maps),
                        ..Default::default()
                    },
                    cx,
                );
            },
        ))
        // The limit explains itself on hover, as the web number field's
        // `title`; the row carries no hint under its label.
        .child(
            div()
                .id("settings-cache-keep-gen-limit-hint")
                .tooltip(move |window, cx| Tooltip::new(limit_hint.clone()).build(window, cx))
                .child(number_field(
                    "settings-cache-keep-gen-limit",
                    prefs.keep_generated_maps_limit,
                    0,
                    MAX_KEPT_GENERATED_MAPS,
                    5,
                    !prefs.keep_generated_maps,
                    t("settings.game.keepGeneratedMapsLimit"),
                    move |limit, _, cx| {
                        dispatch_game(
                            &core_kgml,
                            GamePreferencesPatch {
                                keep_generated_maps_limit: Some(limit.min(MAX_KEPT_GENERATED_MAPS)),
                                ..Default::default()
                            },
                            cx,
                        );
                    },
                )),
        );
    group1.push(
        setting_row(
            t("settings.game.keepGeneratedMaps"),
            None,
            None,
            None,
            keep_control,
            colors,
        )
        .into_any_element(),
    );

    let current_lifetime = prefs.cache_lifetime_days.unwrap_or(0);
    let core_lt = core.clone();
    group1.push(
        setting_row(
            t("settings.game.cacheLifetime"),
            None,
            None,
            None,
            settings_select(
                "settings-cache-lifetime",
                lifetime_label(current_lifetime),
                t("settings.game.cacheLifetime"),
                [30u32, 14, 60, 90, 0]
                    .into_iter()
                    .map(|d| (d, lifetime_label(d)))
                    .collect(),
                current_lifetime,
                false,
                220.,
                move |days, _, cx| {
                    dispatch_game(
                        &core_lt,
                        GamePreferencesPatch {
                            cache_lifetime_days: Some(if days == 0 { None } else { Some(days) }),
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

    let current_alert = prefs.cache_size_alert_gb.unwrap_or(0);
    let core_al = core.clone();
    group1.push(
        setting_row(
            t("settings.game.cacheSizeAlert"),
            Some(t("settings.game.cacheSizeAlertHint")),
            None,
            None,
            settings_select(
                "settings-cache-alert",
                size_alert_label(current_alert),
                t("settings.game.cacheSizeAlert"),
                [10u32, 5, 15, 20, 30, 0]
                    .into_iter()
                    .map(|gb| (gb, size_alert_label(gb)))
                    .collect(),
                current_alert,
                false,
                220.,
                move |gb, _, cx| {
                    dispatch_game(
                        &core_al,
                        GamePreferencesPatch {
                            cache_size_alert_gb: Some(if gb == 0 { None } else { Some(gb) }),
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

    let core_rb = core.clone();
    group1.push(
        setting_row(
            t("settings.game.cacheRollingBranches"),
            Some(t("settings.game.cacheRollingBranchesHint")),
            None,
            Some(t("settings.game.experimentalBadge")),
            setting_switch(
                "settings-cache-rolling",
                prefs.cache_rolling_branches,
                false,
                t("settings.game.cacheRollingBranches"),
                move |cache_rolling_branches, _, cx| {
                    dispatch_game(
                        &core_rb,
                        GamePreferencesPatch {
                            cache_rolling_branches: Some(cache_rolling_branches),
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

    // Group 2: Storage & cached versions
    let total_size = format_bytes(cache_info.total_size_bytes);
    let core_clear = core.clone();
    let storage_actions = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(colors.space(2))
        .child(
            crate::controls::button("settings-cache-open-folder")
                .h(px(32.))
                .label(t("settings.game.openCacheFolder"))
                .on_click(|_, _, _| open_cache_folder()),
        )
        .child(
            crate::controls::button("settings-cache-refresh")
                .h(px(32.))
                .label(t("settings.game.refreshCache"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.refresh_game_cache(cx);
                })),
        );

    let mut group2: Vec<AnyElement> = Vec::new();
    group2.push(
        setting_row(
            t_args("settings.game.cacheUsed", &[("size", &total_size)]),
            Some(t_count(
                "settings.game.cacheContents",
                i64::from(cache_info.total_files),
            )),
            None,
            None,
            storage_actions,
            colors,
        )
        .into_any_element(),
    );

    let versions_body: AnyElement = if cache_info.versions.is_empty() {
        div()
            .text_size(px(12.))
            .text_color(colors.muted)
            .child(t("settings.game.noCachedVersions"))
            .into_any_element()
    } else {
        let mut list = div().flex().flex_col().mt(colors.space(1));
        for (ix, ver) in cache_info.versions.iter().enumerate() {
            let rel_info = match cached_version_release(ver, releases) {
                CachedVersionRelease::Dated(date) => {
                    let date = crate::datetime::long_date_of(&date, &date);
                    t_args("settings.game.cachedVersionReleased", &[("date", &date)])
                }
                CachedVersionRelease::Development => t("settings.game.cachedVersionDevelopment"),
                CachedVersionRelease::Unknown => t("settings.game.cachedVersionDateUnknown"),
            };
            let open_name = ver.name.clone();
            let url = ver.url.clone();
            let manager = core.clone();
            let remove = core.clone();
            let name = ver.name.clone();
            let remove_name = name.clone();
            let version = ver.version;
            let row = div()
                .flex_wrap()
                .flex()
                .items_center()
                .gap(colors.space(1))
                .py(px(2.))
                .border_t_1()
                .border_color(colors.border)
                .child(
                    div()
                        .id(("settings-cache-ver-open", ix))
                        .role(Role::Button)
                        .aria_label(t_args(
                            "settings.game.openLocalFolder",
                            &[("name", &ver.name)],
                        ))
                        .flex()
                        .flex_grow(1.)
                        .flex_wrap()
                        .min_w(px(180.))
                        .items_center()
                        .gap(colors.space(2))
                        .min_h(px(32.))
                        .px(colors.space(2))
                        .rounded(colors.radius("sm"))
                        .cursor_pointer()
                        .hover(|s| s.bg(colors.surface_hover))
                        .on_click(move |_, _, _| open_version_folder(&open_name))
                        .child(
                            div()
                                .flex_none()
                                .text_color(colors.muted)
                                .child(icon("folder").size(px(14.))),
                        )
                        .child(
                            div()
                                .flex_grow(1.)
                                .min_w(px(120.))
                                .truncate()
                                .text_size(px(13.))
                                .text_color(colors.text)
                                .child(ver.name.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(12.))
                                .text_color(colors.muted)
                                .child(rel_info),
                        )
                        .child(
                            div()
                                .flex_none()
                                .w(px(72.))
                                .text_right()
                                .text_size(px(12.))
                                .text_color(colors.muted)
                                .child(format_bytes(ver.size_bytes)),
                        ),
                )
                .when_some(ver.protected, |row, protected| {
                    row.child(
                        crate::controls::button(("protect-version", ix))
                            .small()
                            .label(t(if protected {
                                "settings.storage.release"
                            } else {
                                "settings.storage.protect"
                            }))
                            .on_click(move |_, _, cx| {
                                manager
                                    .read(cx)
                                    .dispatch(SettingsCommand::ProtectGameVersion {
                                        name: name.clone(),
                                        version,
                                        protect: !protected,
                                    })
                            }),
                    )
                    .when(!protected && ver.required_by.is_none(), |row| {
                        row.child(
                            crate::controls::button(("remove-version", ix))
                                .small()
                                .label(t("settings.game.companions.remove"))
                                .on_click(move |_, window, cx| {
                                    confirm_removal(
                                        remove.clone(),
                                        Some((remove_name.clone(), version)),
                                        window,
                                        cx,
                                    )
                                }),
                        )
                    })
                })
                .when_some(ver.required_by.as_deref(), |row, dependency| {
                    row.child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(t_args(
                                "settings.storage.requiredBy",
                                &[("name", dependency)],
                            )),
                    )
                })
                .when(ver.protected.is_none(), |row| {
                    row.child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(t("settings.storage.unmanaged")),
                    )
                })
                .when_some(url, |d, href| {
                    d.child(
                        crate::controls::button(("settings-cache-ver-link", ix))
                            .ghost()
                            .size(px(32.))
                            .icon(icon("external").size(px(14.)).text_color(colors.muted))
                            .accessibility_label(t_args(
                                "settings.game.openReleaseNotes",
                                &[("name", &ver.name)],
                            ))
                            .on_click(move |_, _, cx| open_https_url(&href, cx)),
                    )
                });
            list = list.child(row);
        }
        list.into_any_element()
    };

    group2.push(
        super::controls::searchable_block(
            &[
                &t("settings.game.knownVersions"),
                &t("settings.game.knownVersionsHint"),
                &t("settings.storage.protect"),
                &t("settings.storage.release"),
            ],
            setting_block(colors)
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.text)
                        .child(t("settings.game.knownVersions")),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(t("settings.game.knownVersionsHint")),
                )
                .child(versions_body),
            colors,
        )
        .into_any_element(),
    );

    let temp_owner = core.clone();
    let managed_text = t("settings.storage.managed");
    let temp_text = t("settings.storage.temporary");
    let clear_all_text = t("settings.storage.clearAll");
    let cache_empty = cache_info.total_files == 0;
    group2.push(
        super::controls::searchable_block(
            &[&managed_text, &temp_text, &clear_all_text],
            setting_block(colors)
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(managed_text.clone()),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .child(
                            crate::controls::button("settings-cache-temp")
                                .h(px(32.))
                                .label(temp_text.clone())
                                .on_click(move |_, _, cx| {
                                    temp_owner
                                        .read(cx)
                                        .dispatch(SettingsCommand::ClearTemporaryGameFiles)
                                }),
                        )
                        .child(
                            crate::controls::button("settings-cache-clear")
                                .h(px(32.))
                                .danger()
                                .disabled(cache_empty)
                                .label(clear_all_text.clone())
                                .on_click(move |_, window, cx| {
                                    confirm_removal(core_clear.clone(), None, window, cx)
                                }),
                        ),
                ),
            colors,
        )
        .into_any_element(),
    );
    let mut panels = Vec::new();
    if let Some(storage) = storage {
        panels.push(storage.summary(cache_info.total_size_bytes, colors, cx));
    }
    panels.extend([
        settings_group("settings-group-cache-prefs", None, group1, colors).into_any_element(),
        settings_group(
            "settings-group-cache-storage",
            Some(t("settings.game.cacheStorage")),
            group2,
            colors,
        )
        .into_any_element(),
    ]);
    if let Some(storage) = storage {
        panels.extend(storage.panels.iter().map(|panel| {
            let (title, hint) = match panel.read(cx).kind {
                CachePanel::Pictures => (t("settings.pictures.title"), t("settings.pictures.hint")),
                CachePanel::Responses => {
                    (t("settings.responses.title"), t("settings.responses.hint"))
                }
                CachePanel::Replays => (
                    t("settings.replaysCache.title"),
                    t("settings.replaysCache.hint"),
                ),
                CachePanel::News => (t("settings.newsCache.title"), t("settings.newsCache.hint")),
            };
            super::controls::searchable_block(&[&title, &hint], panel.clone(), colors)
                .into_any_element()
        }));
    }
    panels
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::rust_2021::test;

    fn sample_version(name: &str, version: i32, url: Option<&str>) -> CachedGameVersion {
        CachedGameVersion {
            required_by: None,
            protected: None,
            name: name.into(),
            version,
            file_count: 4,
            size_bytes: 1000.0,
            url: url.map(str::to_string),
        }
    }

    fn sample_release(id: &str, date: &str, kind: &str) -> ChangelogRelease {
        ChangelogRelease {
            id: id.into(),
            kind: kind.into(),
            date: date.into(),
            year: date.chars().take(4).collect(),
            source_url: format!("https://patchnotes.faforever.com/{id}"),
            web_url: format!("https://patchnotes.faforever.com/{id}"),
        }
    }

    #[test]
    fn uses_exact_release_metadata_for_numbered_build() {
        let ver = sample_version(
            "FAF Build 3840",
            3840,
            Some("https://github.com/FAForever/fa/releases/tag/3840"),
        );
        let rel = sample_release("3840", "2026-10-20", "Hotfix");
        assert_eq!(cached_version_release_id(&ver), Some("3840".into()));
        assert_eq!(
            cached_version_release(&ver, &[rel]),
            CachedVersionRelease::Dated("2026-10-20".into())
        );
    }

    #[test]
    fn rejects_invalid_dates_and_legacy_notes() {
        let ver = sample_version("FAF Build 3840", 3840, None);
        for bad in ["", "2026-2-20", "2026-02-31", "not a date"] {
            assert_eq!(
                cached_version_release(&ver, &[sample_release("3840", bad, "Hotfix")]),
                CachedVersionRelease::Unknown
            );
        }
        assert_eq!(
            cached_version_release(
                &ver,
                &[sample_release("3840", "2026-10-20", "Legacy notes")]
            ),
            CachedVersionRelease::Unknown
        );
    }

    #[test]
    fn recognises_development_branches_and_commits() {
        let rel = sample_release("3840", "2026-10-20", "Hotfix");
        for name in ["FAF Develop (c7d9d12)", "FAF Beta (c7d9d12)"] {
            let ver = sample_version(name, 3840, None);
            assert_eq!(cached_version_release_id(&ver), None);
            assert_eq!(
                cached_version_release(&ver, std::slice::from_ref(&rel)),
                CachedVersionRelease::Development
            );
        }
        let commit_ver = sample_version(
            "FAF Build 3840",
            3840,
            Some("https://github.com/FAForever/fa/commit/c7d9d12"),
        );
        assert_eq!(
            cached_version_release(&commit_ver, &[rel]),
            CachedVersionRelease::Development
        );
    }
}
