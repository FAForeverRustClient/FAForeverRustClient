//! General and Updates settings panels.
//!
//! Ports `GeneralSettingsSection.tsx` and `UpdatesSettingsSection.tsx`.

use faf_domain::native::ClientKind;
use faf_domain::state::settings::{
    EventsPreferencesPatch, GeneralPreferencesPatch, NavigationBackKey, NavigationPreferences,
    UpdatePreferencesPatch,
};
use faf_domain::state::{
    ClientUpdateCommand, ClientUpdateState, ClientUpdateStatus, EventsPreferences, FilterMemory,
    GeneralPreferences, SettingsCommand, Tab, UpdatePreferences, WeekStart,
};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::Disableable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::Core;
use crate::i18n::{self, t, t_args, t_count};
use crate::shell::tab_id;
use crate::theme::Tokens;

use super::controls::{
    format_clock_seconds, format_installer_size, plain_error, setting_row, setting_switch,
    settings_group, settings_select,
};

/// Start pages selectable in Settings, matching `START_PAGES` in
/// `GeneralSettingsSection.tsx`.
const START_PAGES: [Tab; 10] = [
    Tab::News,
    Tab::Chat,
    Tab::Play,
    Tab::Replays,
    Tab::Maps,
    Tab::Mods,
    Tab::Leaderboard,
    Tab::Tournaments,
    Tab::Events,
    Tab::Training,
];

const FILTER_MEMORY: [FilterMemory; 3] = [
    FilterMemory::Never,
    FilterMemory::Session,
    FilterMemory::Restart,
];

const BACK_KEYS: [NavigationBackKey; 3] = [
    NavigationBackKey::Escape,
    NavigationBackKey::Backspace,
    NavigationBackKey::None,
];

/// Shipped languages in the same order and native labels as `ui/src/i18n/locales.ts`.
const LOCALES: [(&str, &str); 6] = [
    ("en", "English"),
    ("de", "Deutsch"),
    ("fr", "Fran\u{00e7}ais"),
    (
        "ru",
        "\u{0420}\u{0443}\u{0441}\u{0441}\u{043a}\u{0438}\u{0439}",
    ),
    ("es", "Espa\u{00f1}ol"),
    ("pl", "Polski"),
];

fn start_page_label(tab: Tab) -> String {
    t(&format!("nav.tab.{}.label", tab_id(tab)))
}

fn filter_memory_label(memory: FilterMemory) -> String {
    let key = match memory {
        FilterMemory::Never => "settings.general.filterMemory.never",
        FilterMemory::Session => "settings.general.filterMemory.session",
        FilterMemory::Restart => "settings.general.filterMemory.restart",
    };
    t(key)
}

fn back_key_label(key: NavigationBackKey) -> String {
    t(match key {
        NavigationBackKey::Escape => "settings.general.navigation.backKey.escape",
        NavigationBackKey::Backspace => "settings.general.navigation.backKey.backspace",
        NavigationBackKey::None => "settings.general.navigation.backKey.none",
    })
}

fn week_start_label(week_start: WeekStart) -> String {
    match week_start {
        WeekStart::Monday => t("settings.events.weekStart.monday"),
        WeekStart::Sunday => t("settings.events.weekStart.sunday"),
    }
}

fn dispatch_general(core: &Entity<Core>, patch: GeneralPreferencesPatch, cx: &App) {
    core.read(cx)
        .dispatch(SettingsCommand::PatchGeneral { patch });
}

fn dispatch_navigation(core: &Entity<Core>, navigation: NavigationPreferences, cx: &App) {
    dispatch_general(
        core,
        GeneralPreferencesPatch {
            navigation: Some(navigation),
            ..Default::default()
        },
        cx,
    );
}

fn dispatch_events(core: &Entity<Core>, patch: EventsPreferencesPatch, cx: &App) {
    core.read(cx).dispatch(SettingsCommand::PatchEvents {
        patch: Box::new(patch),
    });
}

fn dispatch_updates(core: &Entity<Core>, patch: UpdatePreferencesPatch, cx: &App) {
    core.read(cx)
        .dispatch(SettingsCommand::PatchUpdates { patch });
}

pub fn render_general_panel(
    core: &Entity<Core>,
    general: &GeneralPreferences,
    events: &EventsPreferences,
    use_24_hour_time: bool,
    colors: &Tokens,
) -> Stateful<Div> {
    let mut rows: Vec<AnyElement> = Vec::new();

    // Start page
    let core_sp = core.clone();
    let start_page_choices: Vec<(Tab, String)> = START_PAGES
        .into_iter()
        .map(|tab| (tab, start_page_label(tab)))
        .collect();
    rows.push(
        setting_row(
            t("settings.general.startPage.label"),
            None,
            None,
            None,
            settings_select(
                "settings-start-page",
                start_page_label(general.start_page),
                t("settings.general.startPage.label"),
                start_page_choices,
                general.start_page,
                false,
                220.,
                move |tab, _, cx| {
                    dispatch_general(
                        &core_sp,
                        GeneralPreferencesPatch {
                            start_page: Some(tab),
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

    // Auto sign-in
    let core_al = core.clone();
    rows.push(
        setting_row(
            t("settings.general.autoLogin.label"),
            None,
            None,
            None,
            setting_switch(
                "settings-auto-login",
                general.auto_login,
                false,
                t("settings.general.autoLogin.label"),
                move |checked, _, cx| {
                    dispatch_general(
                        &core_al,
                        GeneralPreferencesPatch {
                            auto_login: Some(checked),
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

    // Keep running during a game
    let core_kr = core.clone();
    rows.push(
        setting_row(
            t("settings.general.keepRunningDuringGame.label"),
            Some(t("settings.general.keepRunningDuringGame.hint")),
            None,
            None,
            setting_switch(
                "settings-keep-running",
                general.keep_running_during_game,
                false,
                t("settings.general.keepRunningDuringGame.label"),
                move |checked, _, cx| {
                    dispatch_general(
                        &core_kr,
                        GeneralPreferencesPatch {
                            keep_running_during_game: Some(checked),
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

    // Remember typed entries
    let core_rt = core.clone();
    rows.push(
        setting_row(
            t("settings.general.rememberTypedEntries.label"),
            None,
            None,
            None,
            setting_switch(
                "settings-remember-typed",
                general.remember_typed_entries,
                false,
                t("settings.general.rememberTypedEntries.label"),
                move |checked, _, cx| {
                    dispatch_general(
                        &core_rt,
                        GeneralPreferencesPatch {
                            remember_typed_entries: Some(checked),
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

    // Filter memory
    let core_fm = core.clone();
    let fm_choices: Vec<(FilterMemory, String)> = FILTER_MEMORY
        .into_iter()
        .map(|m| (m, filter_memory_label(m)))
        .collect();
    rows.push(
        setting_row(
            t("settings.general.filterMemory.label"),
            Some(t("settings.general.filterMemory.hint")),
            None,
            None,
            settings_select(
                "settings-filter-memory",
                filter_memory_label(general.filter_memory),
                t("settings.general.filterMemory.label"),
                fm_choices,
                general.filter_memory,
                false,
                220.,
                move |memory, _, cx| {
                    dispatch_general(
                        &core_fm,
                        GeneralPreferencesPatch {
                            filter_memory: Some(memory),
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

    // Back and forward through the client (issue 840). The group is one value
    // in the patch, so it is saved whole.
    let navigation = &general.navigation;
    let mut navigation_switch =
        |id: &'static str,
         key: &str,
         checked: bool,
         change: fn(&mut NavigationPreferences, bool)| {
            let core = core.clone();
            let current = navigation.clone();
            let label = t(&format!("settings.general.navigation.{key}.label"));
            rows.push(
                setting_row(
                    label.clone(),
                    Some(t(&format!("settings.general.navigation.{key}.hint"))),
                    None,
                    None,
                    setting_switch(id, checked, false, label, move |checked, _, cx| {
                        let mut navigation = current.clone();
                        change(&mut navigation, checked);
                        dispatch_navigation(&core, navigation, cx);
                    }),
                    colors,
                )
                .into_any_element(),
            );
        };
    navigation_switch(
        "settings-nav-mouse-buttons",
        "mouseButtons",
        navigation.mouse_buttons,
        |navigation, on| navigation.mouse_buttons = on,
    );
    navigation_switch(
        "settings-nav-mouse-gestures",
        "mouseGestures",
        navigation.mouse_gestures,
        |navigation, on| navigation.mouse_gestures = on,
    );
    navigation_switch(
        "settings-nav-cycle-tabs",
        "cycleTabs",
        navigation.cycle_tabs,
        |navigation, on| navigation.cycle_tabs = on,
    );
    let core_bk = core.clone();
    let current = navigation.clone();
    rows.push(
        setting_row(
            t("settings.general.navigation.backKey.label"),
            Some(t("settings.general.navigation.backKey.hint")),
            None,
            None,
            settings_select(
                "settings-nav-back-key",
                back_key_label(navigation.back_key),
                t("settings.general.navigation.backKey.label"),
                BACK_KEYS
                    .into_iter()
                    .map(|key| (key, back_key_label(key)))
                    .collect(),
                navigation.back_key,
                false,
                220.,
                move |back_key, _, cx| {
                    dispatch_navigation(
                        &core_bk,
                        NavigationPreferences {
                            back_key,
                            ..current.clone()
                        },
                        cx,
                    );
                },
            ),
            colors,
        )
        .into_any_element(),
    );

    let reset = core.clone();
    rows.push(
        div()
            .flex()
            .justify_end()
            .py(px(8.))
            .child(
                crate::controls::button("navigation-reset")
                    .label(t("settings.category.reset"))
                    .on_click(move |_, _, cx| {
                        dispatch_navigation(&reset, NavigationPreferences::default(), cx)
                    }),
            )
            .into_any_element(),
    );
    rows.push(
        div()
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.muted)
            .pt(px(14.))
            .pb(px(6.))
            .child(t("settings.category.region"))
            .into_any_element(),
    );
    // Calendar week start
    let core_ws = core.clone();
    rows.push(
        setting_row(
            t("settings.events.weekStart.label"),
            None,
            None,
            None,
            settings_select(
                "settings-week-start",
                week_start_label(events.week_start),
                t("settings.events.weekStart.label"),
                vec![
                    (WeekStart::Monday, week_start_label(WeekStart::Monday)),
                    (WeekStart::Sunday, week_start_label(WeekStart::Sunday)),
                ],
                events.week_start,
                false,
                220.,
                move |week_start, _, cx| {
                    dispatch_events(
                        &core_ws,
                        EventsPreferencesPatch {
                            week_start: Some(week_start),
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
    rows.push(
        setting_row(
            t("settings.chat.24HourTime"),
            Some(t("settings.category.clockHint")),
            None,
            None,
            setting_switch(
                "settings-chat-24h",
                use_24_hour_time,
                false,
                t("settings.chat.24HourTime"),
                move |use_24_hour_time, _, cx| {
                    super::chat::dispatch_chat(
                        &core_24,
                        faf_domain::state::settings::ChatPreferencesPatch {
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

    // Language picker -> calls i18n::choose_language
    let current_lang = i18n::language();
    let current_lang_label = LOCALES
        .iter()
        .find(|(code, _)| *code == current_lang)
        .map_or("English", |(_, name)| *name)
        .to_string();
    let lang_choices: Vec<(&'static str, String)> = LOCALES
        .into_iter()
        .map(|(code, name)| (code, name.to_string()))
        .collect();
    rows.push(
        setting_row(
            t("settings.general.language.label"),
            None,
            None,
            None,
            settings_select(
                "settings-language",
                current_lang_label,
                t("settings.general.language.label"),
                lang_choices,
                current_lang,
                false,
                220.,
                |code, _, _| {
                    i18n::choose_language(code);
                },
            ),
            colors,
        )
        .into_any_element(),
    );

    settings_group("settings-group-general", None, rows, colors)
}

pub(super) fn reminders(
    core: &Entity<Core>,
    events: &EventsPreferences,
    colors: &Tokens,
) -> AnyElement {
    // Event reminders
    let reminders_control: AnyElement = if events.reminders.is_empty() {
        div()
            .text_size(px(14.))
            .text_color(colors.muted)
            .child(t("settings.events.reminders.none"))
            .into_any_element()
    } else {
        let core_rem = core.clone();
        div()
            .flex()
            .items_center()
            .gap(colors.space(2))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(t_count(
                        "settings.events.reminders.count",
                        events.reminders.len() as i64,
                    )),
            )
            .child(
                crate::controls::button("settings-clear-reminders")
                    .h(px(32.))
                    .label(t("settings.events.reminders.clear"))
                    .on_click(move |_, _, cx| {
                        dispatch_events(
                            &core_rem,
                            EventsPreferencesPatch {
                                reminders: Some(Vec::new()),
                                ..Default::default()
                            },
                            cx,
                        );
                    }),
            )
            .into_any_element()
    };

    setting_row(
        t("settings.events.reminders.label"),
        None,
        None,
        None,
        reminders_control,
        colors,
    )
    .into_any_element()
}
pub fn render_updates_panel(
    core: &Entity<Core>,
    updates: &UpdatePreferences,
    client_update: &ClientUpdateState,
    use_24_hour: bool,
    colors: &Tokens,
) -> Stateful<Div> {
    let mut rows: Vec<AnyElement> = Vec::new();

    // Announce optional updates
    let core_auto = core.clone();
    rows.push(
        setting_row(
            t("settings.updates.checkUpdatesAt"),
            None,
            None,
            None,
            setting_switch(
                "settings-updates-automatic",
                updates.automatic,
                false,
                t("settings.updates.checkUpdatesAt"),
                move |automatic, _, cx| {
                    dispatch_updates(
                        &core_auto,
                        UpdatePreferencesPatch {
                            automatic: Some(automatic),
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

    // Background download
    let core_bg = core.clone();
    let size_text = client_update
        .release
        .as_ref()
        .map(|r| format_installer_size(r.size_bytes))
        .filter(|s| !s.is_empty());
    let bg_hint = match size_text {
        Some(size) => format!(
            "{} {}",
            t("settings.updates.backgroundDownloadHint"),
            t_args("updates.installerSize", &[("size", &size)])
        ),
        None => t("settings.updates.backgroundDownloadHint"),
    };
    rows.push(
        setting_row(
            t("settings.updates.backgroundDownload"),
            Some(bg_hint),
            None,
            None,
            setting_switch(
                "settings-updates-background",
                updates.background_download,
                false,
                t("settings.updates.backgroundDownload"),
                move |background_download, _, cx| {
                    dispatch_updates(
                        &core_bg,
                        UpdatePreferencesPatch {
                            background_download: Some(background_download),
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

    // Include pre-releases
    let core_pre = core.clone();
    rows.push(
        setting_row(
            t("settings.updates.includePreReleases"),
            None,
            None,
            None,
            setting_switch(
                "settings-updates-prerelease",
                updates.pre_release,
                false,
                t("settings.updates.includePreReleases"),
                move |pre_release, _, cx| {
                    dispatch_updates(
                        &core_pre,
                        UpdatePreferencesPatch {
                            pre_release: Some(pre_release),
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

    // Show what's new
    let core_wn = core.clone();
    rows.push(
        setting_row(
            t("settings.updates.showWhatsNew"),
            None,
            None,
            None,
            setting_switch(
                "settings-updates-whatsnew",
                updates.show_whats_new,
                false,
                t("settings.updates.showWhatsNew"),
                move |show_whats_new, _, cx| {
                    dispatch_updates(
                        &core_wn,
                        UpdatePreferencesPatch {
                            show_whats_new: Some(show_whats_new),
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

    // Update status + Check now
    let (headline, tone_color) = describe_update_status(client_update, colors);
    let running = if client_update.current_version.is_empty() {
        t("settings.updates.versionUnknown")
    } else {
        t_args(
            "settings.updates.running",
            &[("version", &client_update.current_version)],
        )
    };
    let checked = format_clock_seconds(&client_update.last_checked, use_24_hour);
    let meta = if checked.is_empty() {
        running
    } else {
        format!(
            "{running} \u{00b7} {}",
            t_args("settings.updates.lastChecked", &[("time", &checked)])
        )
    };
    let core_check = core.clone();
    let busy = client_update.status.is_busy();
    let failure_detail = match &client_update.status {
        ClientUpdateStatus::Failed { reason } if !reason.trim().is_empty() => Some(reason.clone()),
        _ => None,
    };
    let status_control = div()
        .flex()
        .items_center()
        .gap(colors.space(3))
        .child(
            div()
                .flex()
                .flex_col()
                .items_end()
                .gap(px(2.))
                .child(
                    div()
                        .id("settings-updates-status-headline")
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tone_color)
                        .when_some(failure_detail, |el, reason| {
                            el.tooltip(move |window, cx| {
                                Tooltip::new(reason.clone()).build(window, cx)
                            })
                        })
                        .child(headline),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(meta),
                ),
        )
        .child(
            crate::controls::button("settings-updates-check-now")
                .h(px(32.))
                .disabled(busy)
                .label(t("settings.updates.checkNow"))
                .on_click(move |_, _, cx| {
                    core_check.read(cx).dispatch(ClientUpdateCommand::Check);
                }),
        );

    rows.push(
        setting_row(
            t("settings.updates.updateStatus"),
            None,
            None,
            None,
            status_control,
            colors,
        )
        .into_any_element(),
    );

    // Back to the classic client, where 1.2.0 or 1.2.1 installed both.
    if faf_app::infra::client_choice::is_shared_install(ClientKind::Native) {
        let core_switch = core.clone();
        rows.push(
            setting_row(
                t("settings.updates.client"),
                Some(t("settings.updates.clientHintClassic")),
                None,
                Some(t("settings.category.restart")),
                crate::controls::button("settings-updates-classic-client")
                    .h(px(32.))
                    .label(t("settings.updates.useClassicClient"))
                    .on_click(move |_, window, cx| {
                        if let Err(reason) = crate::exit::use_classic_client(&core_switch, cx) {
                            // Only an OK to press: the answer says nothing.
                            drop(window.prompt(
                                PromptLevel::Warning,
                                &t("clientChoice.failed"),
                                Some(&plain_error(&reason)),
                                &["OK"],
                                cx,
                            ));
                        }
                    }),
                colors,
            )
            .into_any_element(),
        );
    }

    settings_group("settings-group-updates", None, rows, colors)
}

fn describe_update_status(update: &ClientUpdateState, colors: &Tokens) -> (String, Hsla) {
    match &update.status {
        ClientUpdateStatus::Idle => (t("settings.updates.notCheckedYet"), colors.text),
        ClientUpdateStatus::Checking => (t("settings.updates.checking"), colors.text),
        ClientUpdateStatus::UpToDate => (t("settings.updates.upToDate"), colors.color("ok-text")),
        ClientUpdateStatus::Available
        | ClientUpdateStatus::Downloading { .. }
        | ClientUpdateStatus::Ready { .. }
        | ClientUpdateStatus::Installing => {
            let version = update
                .release
                .as_ref()
                .map(|r| r.version.clone())
                .unwrap_or_else(|| t("settings.updates.aNewerVersion"));
            (
                t_args("settings.updates.newerAvailable", &[("version", &version)]),
                colors.color("warn-text"),
            )
        }
        ClientUpdateStatus::Failed { reason } => (plain_error(reason), colors.color("error-text")),
    }
}
