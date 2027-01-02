//! The status bar along the bottom of the window, a port of
//! `ui/src/features/status/ClientStatusBar.tsx`: the client version, one task
//! line (game preparation, a join, matchmaking, or the first running background
//! activity with a "+N" for the others), and the FAF and chat connections, each
//! a button with a menu to reconnect or disconnect, the FAF one also opening the
//! connection check.

use crate::controls::Button;
use crate::menu::AccessibleMenu;
use faf_domain::state::replays::{ReplayDownloadStatus, VaultStatus};
use faf_domain::state::*;
use faf_domain::{AppCommand, AppState};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::Sizable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_args};
use crate::theme::{icon, tokens};
use crate::views::settings::{linux_runtime_install_step, open_check_dialog};
use crate::views::{leaderboard, news};

/// One thing the client is doing in the background.
#[derive(Debug, Clone, PartialEq)]
struct Activity {
    id: &'static str,
    label: String,
    /// Percent, or `None` while there is no measurement.
    progress: Option<u8>,
    cancel: Option<AppCommand>,
}

/// What the task line shows.
#[derive(Debug, Clone, PartialEq)]
enum Task {
    None,
    Preparing {
        detail: String,
        progress: Option<u8>,
    },
    Joining {
        note: String,
        cancel_label: &'static str,
    },
    JoinFailed(String),
    MatchFound(String),
    Matchmaking {
        label: String,
        stop: Option<Vec<String>>,
    },
    Activities(Vec<Activity>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CacheSource {
    News,
    Leaderboard(u32),
}

fn cache_source(state: &AppState) -> Option<CacheSource> {
    match state.nav.active_tab {
        Tab::News => Some(CacheSource::News),
        Tab::Leaderboard => {
            leaderboard::cached_since(&state.leaderboard).map(CacheSource::Leaderboard)
        }
        _ => None,
    }
}

/// Everything the bar shows, copied out of the state.
#[derive(Debug, Clone, PartialEq)]
struct Model {
    version: String,
    cache: Option<CacheSource>,
    lobby: LobbyStatus,
    lobby_not_answering: bool,
    chat: ChatStatus,
    player_name: Option<String>,
    task: Task,
    show_join_progress: bool,
}

fn share_of(done: u64, total: u64) -> Option<u8> {
    (total > 0).then(|| ((done * 100) / total).min(100) as u8)
}

fn bounded(progress: Option<u8>) -> Option<u8> {
    progress.map(|value| value.min(100))
}

fn queue_label(state: &AppState, name: &str) -> String {
    state
        .lobby
        .matchmaker_queues
        .iter()
        .find(|queue| queue.queue_name == name)
        .map(|queue| {
            t_args(
                "status.matchmaking.queue",
                &[("size", &queue.team_size.to_string())],
            )
        })
        .unwrap_or_else(|| name.to_string())
}

fn mod_name(state: &AppState, uid: &str) -> String {
    state
        .mods
        .vault
        .iter()
        .find(|entry| entry.uid == uid)
        .map(|entry| entry.display_name.clone())
        .or_else(|| {
            state
                .mods
                .installed
                .iter()
                .find(|entry| entry.uid == uid)
                .map(|entry| entry.display_name.clone())
        })
        .unwrap_or_else(|| uid.to_string())
}

/// The running background activities, in the web client's order.
fn activities(state: &AppState) -> Vec<Activity> {
    let mut list = Vec::new();
    let mut push = |id, label: String, progress: Option<u8>, cancel: Option<AppCommand>| {
        list.push(Activity {
            id,
            label,
            progress: bounded(progress),
            cancel,
        });
    };
    if matches!(state.replays.status, ReplayStatus::Connecting { .. }) {
        let step = state.replays.preparing.as_ref();
        push(
            "replay-start",
            match step {
                Some(step) => t_args(
                    "status.activity.startingReplayStep",
                    &[("detail", &step.detail)],
                ),
                None => t("status.activity.startingReplay"),
            },
            step.and_then(|step| step.progress),
            Some(ReplayCommand::CancelWatch.into()),
        );
    }
    if let Some(offline) = &state.auth.offline_game {
        push(
            "offline-game",
            t_args(
                "status.activity.settingUpOfflineGame",
                &[("detail", &offline.detail)],
            ),
            offline.progress,
            Some(AuthCommand::CancelOfflineGame.into()),
        );
    }
    if let ReplayDownloadStatus::Downloading { uid, progress } = state.replays.download_status {
        push(
            "replay-download",
            t_args(
                "status.activity.downloadingReplay",
                &[("uid", &uid.to_string())],
            ),
            progress,
            Some(ReplayCommand::CancelDownload { uid }.into()),
        );
    }
    if state.uploads.request.is_none() && state.uploads.status.is_busy() {
        let progress = match state.uploads.status {
            UploadStatus::Compressing {
                done_bytes,
                total_bytes,
            } => share_of(done_bytes.into(), total_bytes.into()),
            UploadStatus::Uploading {
                sent_bytes,
                total_bytes,
            } => share_of(sent_bytes.into(), total_bytes.into()),
            _ => None,
        };
        let cancel = state
            .uploads
            .status
            .is_cancellable()
            .then(|| UploadsCommand::Cancel.into());
        push("upload", t("status.upload.label"), progress, cancel);
    }
    if let MapInstallStatus::Installing {
        folder_name,
        progress,
    } = &state.maps.install_status
    {
        // Progress arrives many times a second and the vault has thousands of
        // maps, so their names are compared without a copy.
        let folder: String = folder_name.chars().flat_map(char::to_lowercase).collect();
        let is_it = |name: &str| {
            let name = name.chars().flat_map(char::to_lowercase);
            name.eq(folder.chars())
        };
        let name = state
            .maps
            .vault
            .iter()
            .find(|map| is_it(&map.folder_name))
            .map(|map| map.display_name.clone())
            .unwrap_or_else(|| folder_name.clone());
        let removing = state
            .maps
            .installed
            .iter()
            .any(|map| is_it(&map.folder_name));
        push(
            "map-install",
            t_args(
                if removing {
                    "status.activity.removingMap"
                } else {
                    "status.activity.installingMap"
                },
                &[("name", &name)],
            ),
            *progress,
            (!removing).then(|| {
                MapsCommand::CancelInstall {
                    folder_name: folder_name.clone(),
                }
                .into()
            }),
        );
    }
    if let ModInstallStatus::Installing { uid, progress } = &state.mods.install_status {
        let removing = state.mods.installed.iter().any(|entry| &entry.uid == uid);
        push(
            "mod-install",
            t_args(
                if removing {
                    "status.activity.removingMod"
                } else {
                    "status.activity.installingMod"
                },
                &[("name", &mod_name(state, uid))],
            ),
            *progress,
            (!removing).then(|| ModsCommand::CancelInstall { uid: uid.clone() }.into()),
        );
    }
    if let ModToggleStatus::Toggling { uid } = &state.mods.toggle_status {
        push(
            "mod-toggle",
            t_args(
                "status.activity.togglingMod",
                &[("name", &mod_name(state, uid))],
            ),
            None,
            None,
        );
    }
    if let ClientUpdateStatus::Downloading {
        received_bytes,
        total_bytes,
    } = state.client_update.status
    {
        let version = state
            .client_update
            .release
            .as_ref()
            .map(|release| release.version.clone())
            .unwrap_or_default();
        push(
            "client-update",
            t_args(
                "status.activity.downloadingUpdate",
                &[("version", &version)],
            ),
            share_of(received_bytes.into(), total_bytes.into()),
            Some(ClientUpdateCommand::CancelDownload.into()),
        );
    }
    match &state.galactic_war.status {
        GalacticWarStatus::Downloading {
            version,
            downloaded_bytes,
            total_bytes,
        } => push(
            "galactic-war",
            t_args(
                "status.activity.installingGalacticWar",
                &[("version", version)],
            ),
            share_of((*downloaded_bytes).into(), (*total_bytes).into()),
            Some(GalacticWarCommand::CancelInstall.into()),
        ),
        GalacticWarStatus::Installing { version } => push(
            "galactic-war",
            t_args(
                "status.activity.installingGalacticWar",
                &[("version", version)],
            ),
            None,
            Some(GalacticWarCommand::CancelInstall.into()),
        ),
        _ => {}
    }
    if let Some(step) = linux_runtime_install_step(&state.linux_runtime.status) {
        let progress = match state.linux_runtime.status {
            LinuxRuntimeStatus::Downloading {
                downloaded_bytes,
                total_bytes,
                ..
            } => share_of(downloaded_bytes.into(), total_bytes.into()),
            _ => None,
        };
        push(
            "linux-runtime",
            t_args("status.activity.settingUpLinux", &[("step", &step)]),
            progress,
            Some(LinuxRuntimeCommand::Cancel.into()),
        );
    }
    if let TutorialLaunchStatus::Preparing { detail, .. } = &state.tutorials.launch {
        push(
            "tutorial",
            t_args("status.activity.preparingTutorial", &[("detail", detail)]),
            None,
            Some(TutorialsCommand::CancelLaunch.into()),
        );
    }
    let generation = match &state.map_generator.status {
        GeneratorStatus::Preparing | GeneratorStatus::ResolvingVersion => {
            Some((t("replays.detail.preparingGenerator"), None))
        }
        GeneratorStatus::Downloading {
            version,
            downloaded_bytes,
            total_bytes,
        } => Some((
            t_args("maps.generate.downloading", &[("version", version)]),
            total_bytes.and_then(|total| share_of((*downloaded_bytes).into(), total.into())),
        )),
        GeneratorStatus::Generating { .. } => Some((t("lobby.details.generatingMap"), None)),
        _ => None,
    };
    if let Some((label, progress)) = generation {
        push(
            "map-generation",
            label,
            progress,
            Some(MapGeneratorCommand::Cancel.into()),
        );
    }
    let searches: [(bool, &'static str, &str); 12] = [
        (
            matches!(state.coop.catalog_status, CoopStatus::Loading),
            "coop-missions",
            "lobby.coop.loadingMissions",
        ),
        (
            matches!(state.maps.browse_status, MapListStatus::Loading),
            "map-search",
            "maps.view.searching",
        ),
        (
            matches!(state.maps.vault_status, MapListStatus::Loading),
            "map-catalogue",
            "maps.view.loadingVault",
        ),
        (
            matches!(state.mods.browse_status, ModListStatus::Loading),
            "mod-search",
            "mods.view.searching",
        ),
        (
            matches!(state.mods.vault_status, ModListStatus::Loading),
            "mod-catalogue",
            "mods.view.loadingVault",
        ),
        (
            matches!(state.replays.vault_status, VaultStatus::Loading),
            "replay-search",
            "replays.vault.searching",
        ),
        (
            matches!(state.maps.installed_status, MapListStatus::Loading),
            "map-scan",
            "maps.view.scanning",
        ),
        (
            matches!(state.mods.installed_status, ModListStatus::Loading),
            "mod-scan",
            "mods.installed.scanning",
        ),
        (
            matches!(state.leaderboard.catalog_status, LeaderboardStatus::Loading)
                || matches!(state.leaderboard.ratings_status, LeaderboardStatus::Loading)
                || matches!(state.leaderboard.season_status, LeaderboardStatus::Loading),
            "leaderboards",
            "leaderboard.view.loadingCatalog",
        ),
        (
            matches!(state.events.status, EventsStatus::Loading),
            "events",
            "events.loading",
        ),
        (
            matches!(
                state.tourney.status,
                faf_domain::state::tourney::TourneyLoadStatus::Loading
            ),
            "tournaments",
            "tournaments.loading",
        ),
        (
            matches!(state.changelog.status, ChangelogStatus::Loading),
            "changelog",
            "changelog.loading",
        ),
    ];
    for (active, id, key) in searches {
        if active {
            push(id, t(key), None, None);
        }
    }
    list
}

fn task(state: &AppState) -> Task {
    match &state.lobby.join {
        JoinState::Preparing {
            detail, progress, ..
        } => {
            return Task::Preparing {
                detail: detail.clone(),
                progress: bounded(*progress),
            }
        }
        JoinState::Joining { id, .. } => {
            return Task::Joining {
                note: t_args("status.join.connecting", &[("id", &id.to_string())]),
                cancel_label: "lobby.joinProgress.cancel",
            }
        }
        JoinState::Launched { launch } => {
            return Task::Joining {
                note: t_args("status.join.launched", &[("name", &launch.name)]),
                cancel_label: "lobby.joinProgress.cancelStarting",
            }
        }
        _ => {}
    }
    match &state.lobby.matchmaking {
        MatchmakingState::MatchFound { queue_name } => {
            return Task::MatchFound(t_args(
                "status.matchmaking.found",
                &[("queue", &queue_label(state, queue_name))],
            ))
        }
        MatchmakingState::Preparing { queue_names } => {
            return Task::Matchmaking {
                label: t("lobby.matchmaker.summary.preparing"),
                stop: Some(queue_names.clone()),
            }
        }
        MatchmakingState::Searching { queue_names } => {
            let names: Vec<String> = queue_names
                .iter()
                .map(|name| queue_label(state, name))
                .collect();
            return Task::Matchmaking {
                label: t_args(
                    "status.matchmaking.searching",
                    &[("queues", &names.join(", "))],
                ),
                stop: Some(queue_names.clone()),
            };
        }
        MatchmakingState::Launching { queue_name } => {
            return Task::Matchmaking {
                label: t_args(
                    "status.matchmaking.launching",
                    &[("queue", &queue_label(state, queue_name))],
                ),
                stop: None,
            }
        }
        MatchmakingState::Idle | MatchmakingState::Cancelled { .. } => {}
    }
    let running = activities(state);
    if !running.is_empty() {
        return Task::Activities(running);
    }
    // A previous join failure must not hide a new task's Cancel button.
    if let JoinState::Failed { reason, .. } | JoinState::LaunchFailed { reason } = &state.lobby.join
    {
        let plain = crate::errors::plain_error(reason);
        return Task::JoinFailed(t_args("status.join.failed", &[("reason", &plain)]));
    }
    Task::None
}

/// Fast, zero-allocation check for whether any background activity is active.
fn has_any_activity(state: &AppState) -> bool {
    matches!(state.replays.status, ReplayStatus::Connecting { .. })
        || state.auth.offline_game.is_some()
        || matches!(
            state.replays.download_status,
            ReplayDownloadStatus::Downloading { .. }
        )
        || (state.uploads.request.is_none() && state.uploads.status.is_busy())
        || matches!(
            state.maps.install_status,
            MapInstallStatus::Installing { .. }
        )
        || matches!(
            state.mods.install_status,
            ModInstallStatus::Installing { .. }
        )
        || matches!(state.mods.toggle_status, ModToggleStatus::Toggling { .. })
        || matches!(
            state.client_update.status,
            ClientUpdateStatus::Downloading { .. }
        )
        || matches!(
            state.galactic_war.status,
            GalacticWarStatus::Downloading { .. } | GalacticWarStatus::Installing { .. }
        )
        || linux_runtime_install_step(&state.linux_runtime.status).is_some()
        || matches!(
            state.tutorials.launch,
            TutorialLaunchStatus::Preparing { .. }
        )
        || matches!(
            state.map_generator.status,
            GeneratorStatus::Preparing
                | GeneratorStatus::ResolvingVersion
                | GeneratorStatus::Downloading { .. }
                | GeneratorStatus::Generating { .. }
        )
        || matches!(state.coop.catalog_status, CoopStatus::Loading)
        || matches!(state.maps.browse_status, MapListStatus::Loading)
        || matches!(state.maps.vault_status, MapListStatus::Loading)
        || matches!(state.mods.browse_status, ModListStatus::Loading)
        || matches!(state.mods.vault_status, ModListStatus::Loading)
        || matches!(state.replays.vault_status, VaultStatus::Loading)
        || matches!(state.maps.installed_status, MapListStatus::Loading)
        || matches!(state.mods.installed_status, ModListStatus::Loading)
        || matches!(state.leaderboard.catalog_status, LeaderboardStatus::Loading)
        || matches!(state.leaderboard.ratings_status, LeaderboardStatus::Loading)
        || matches!(state.leaderboard.season_status, LeaderboardStatus::Loading)
        || matches!(state.events.status, EventsStatus::Loading)
        || matches!(
            state.tourney.status,
            faf_domain::state::tourney::TourneyLoadStatus::Loading
        )
        || matches!(state.changelog.status, ChangelogStatus::Loading)
}

fn task_is_none(state: &AppState) -> bool {
    matches!(state.lobby.join, JoinState::Idle | JoinState::InGame)
        && matches!(
            state.lobby.matchmaking,
            MatchmakingState::Idle | MatchmakingState::Cancelled { .. }
        )
        && !has_any_activity(state)
}

fn model_unchanged(current: &Model, state: &AppState) -> bool {
    current.lobby == state.lobby.status
        && current.lobby_not_answering == state.lobby.server_not_answering
        && current.chat == state.chat.status
        && current.cache == cache_source(state)
        && current.show_join_progress == state.settings.game.show_join_progress
        && current.version == state.session.backend_version
        && current.player_name.as_deref()
            == state
                .auth
                .player
                .as_ref()
                .map(|player| player.name.as_str())
        && current.task == Task::None
        && task_is_none(state)
}

fn model(state: &AppState) -> Model {
    Model {
        cache: cache_source(state),
        version: state.session.backend_version.clone(),
        lobby: state.lobby.status,
        lobby_not_answering: state.lobby.server_not_answering,
        chat: state.chat.status,
        player_name: state.auth.player.as_ref().map(|player| player.name.clone()),
        task: task(state),
        show_join_progress: state.settings.game.show_join_progress,
    }
}

pub struct StatusBar {
    core: Entity<Core>,
    model: Model,
    news: Entity<news::NewsLoader>,
    _subscriptions: [Subscription; 3],
}

impl StatusBar {
    pub fn new(core: Entity<Core>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.subscribe(&core, |this, core, event: &StateChanged, cx| {
            if ![
                Slice::Nav,
                Slice::Session,
                Slice::Settings,
                Slice::Coop,
                Slice::Auth,
                Slice::Lobby,
                Slice::Chat,
                Slice::Replays,
                Slice::Uploads,
                Slice::Maps,
                Slice::Mods,
                Slice::ClientUpdate,
                Slice::GalacticWar,
                Slice::LinuxRuntime,
                Slice::Tutorials,
                Slice::MapGenerator,
                Slice::Leaderboard,
                Slice::Events,
                Slice::Tourney,
                Slice::Changelog,
            ]
            .into_iter()
            .any(|slice| event.touches(slice))
            {
                return;
            }
            let next = core.read(cx).read(|state| {
                if model_unchanged(&this.model, state) {
                    None
                } else {
                    Some(model(state))
                }
            });
            if let Some(next) = next {
                if next != this.model {
                    this.model = next;
                    cx.notify();
                }
            }
        });
        // The labels are translated when copied, so a language switch copies
        // them again.
        let language = cx.observe_global::<crate::i18n::ActiveLanguage>(|this, cx| {
            this.model = this.core.read(cx).read(model);
            cx.notify();
        });
        let news = news::shared_loader(cx);
        let news_changes = cx.observe(&news, |this, _, cx| {
            if this.model.cache == Some(CacheSource::News) {
                cx.notify();
            }
        });
        let model = core.read(cx).read(model);
        Self {
            core,
            model,
            news,
            _subscriptions: [subscription, language, news_changes],
        }
    }

    fn send(&self, command: impl Into<AppCommand>, cx: &App) {
        self.core.read(cx).dispatch(command);
    }

    fn progress(
        &self,
        id: &'static str,
        label: String,
        detail: Option<&str>,
        progress: Option<u8>,
        cx: &App,
    ) -> Div {
        let colors = tokens(cx);
        let value = match (detail, progress) {
            (Some(detail), Some(percent)) => format!("{detail}, {percent}%"),
            (Some(detail), None) => detail.to_owned(),
            (None, Some(percent)) => format!("{percent}%"),
            (None, None) => t("status.active"),
        };
        // `.client-status-progress`: `clamp(64px, 12vw, 160px)`, 96 px at
        // 900 px and below.
        let window_width = crate::theme::window_width(cx);
        let bar_width = if window_width <= 900. {
            96.
        } else {
            (window_width * 0.12).clamp(64., 160.)
        };
        let bar = div()
            .w(px(bar_width))
            .h(px(4.))
            .rounded(px(2.))
            .bg(colors.surface_raised)
            .overflow_hidden();
        let fill = match progress {
            Some(percent) => div()
                .h_full()
                .w(relative(percent as f32 / 100.))
                .bg(colors.accent),
            // Without a measurement: a short bar that says the work runs.
            None => div()
                .h_full()
                .w(relative(0.3))
                .bg(colors.accent.opacity(0.6)),
        };
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                bar.id(id)
                    .role(Role::ProgressIndicator)
                    .aria_label(label)
                    .aria_value(value)
                    .aria_min_numeric_value(0.)
                    .aria_max_numeric_value(100.)
                    .when_some(progress, |bar, percent| {
                        bar.aria_numeric_value(f64::from(percent))
                    })
                    .child(fill),
            )
            .child(
                div().w(px(32.)).text_color(colors.muted).child(
                    progress
                        .map(|percent| format!("{percent}%"))
                        .unwrap_or_default(),
                ),
            )
    }

    fn cancel_button(
        &self,
        id: &'static str,
        label: String,
        command: AppCommand,
        cx: &mut Context<Self>,
    ) -> Button {
        crate::controls::button(id)
            .ghost()
            .small()
            // The web cell is 12 px at the body weight, not a button label.
            .font_weight(FontWeight::NORMAL)
            .size(px(20.))
            .icon(icon("close").size(px(12.)))
            .accessibility_label(label.clone())
            .tooltip(label)
            .on_click(cx.listener(move |this, _, _, cx| this.send(command.clone(), cx)))
    }

    fn cache_notice(&self, cx: &mut Context<Self>) -> Option<Div> {
        let source = self.model.cache?;
        let text = match source {
            CacheSource::News => self.news.read(cx).cached_note()?,
            CacheSource::Leaderboard(at) => t_args(
                "cache.stored",
                &[("date", &crate::datetime::short_date_time(i64::from(at)))],
            ),
        };
        let row = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(tokens(cx).space(2))
            .child(
                div()
                    .id("status-cached")
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .min_w_0()
                    .truncate()
                    .child(text.clone())
                    .tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx)),
            );
        Some(
            row.when(matches!(source, CacheSource::Leaderboard(_)), |row| {
                row.child(
                    crate::controls::button("leaderboard-refresh-cached")
                        .ghost()
                        .xsmall()
                        .h(px(20.))
                        .flex_none()
                        .label(t("leaderboard.view.retry"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            leaderboard::retry_cached(this.core.read(cx))
                        })),
                )
            }),
        )
    }

    fn render_task(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let colors = tokens(cx).clone();
        let label = |text: String| div().min_w_0().truncate().child(text);
        let row = div()
            .id("status-task")
            .role(Role::Status)
            .a11y_synthetic_children(|builder| {
                builder
                    .parent_node()
                    .set_live(gpui_kit::accesskit::Live::Polite);
            })
            .aria_label(self.model.task_label())
            .flex()
            .items_center()
            .gap(colors.space(2))
            .min_w_0()
            .flex_1();
        let join_controls = |row: Stateful<Div>, cancel_label: &str, cx: &mut Context<Self>| {
            row.when(self.model.show_join_progress, |row| {
                let title = t("lobby.joinProgress.title");
                row.child(
                    crate::controls::button("status-show-join")
                        .ghost()
                        .small()
                        .size(px(20.))
                        .icon(icon("info").size(px(13.)))
                        .accessibility_label(title.clone())
                        .tooltip(title)
                        .on_click(|_, _, cx| crate::views::play::join_progress::show_dialog(cx)),
                )
            })
            .child(self.cancel_button(
                "status-cancel-join",
                t(cancel_label),
                LobbyCommand::CancelJoin.into(),
                cx,
            ))
        };
        Some(match &self.model.task {
            Task::None => return None,
            Task::Preparing { detail, progress } => join_controls(
                row.child(
                    label(format!("{} {detail}", t("status.matchSetup.label")))
                        .id("status-match-setup-label")
                        .text_color(colors.text)
                        .tooltip({
                            let tip = t_args("status.matchSetup.title", &[("detail", detail)]);
                            move |window, cx| Tooltip::new(tip.clone()).build(window, cx)
                        }),
                )
                .child(self.progress(
                    "status-match-setup",
                    t("status.matchSetup.aria"),
                    Some(detail),
                    *progress,
                    cx,
                )),
                "lobby.joinProgress.cancel",
                cx,
            )
            .into_any_element(),
            Task::Joining { note, cancel_label } => {
                join_controls(row.child(label(note.clone())), cancel_label, cx).into_any_element()
            }
            Task::JoinFailed(note) => row
                .child(
                    label(note.clone())
                        .id("native-join-status")
                        .role(Role::Alert)
                        .aria_label(note.clone())
                        .text_color(colors.error)
                        .tooltip({
                            let note = note.clone();
                            move |window, cx| Tooltip::new(note.clone()).build(window, cx)
                        }),
                )
                .into_any_element(),
            Task::MatchFound(note) => row
                .child(
                    label(note.clone())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.accent),
                )
                .into_any_element(),
            Task::Matchmaking { label: text, stop } => {
                let mut row = row
                    .child(div().size(px(8.)).rounded_full().bg(colors.accent))
                    .child(label(text.clone()));
                if let Some(queues) = stop.clone() {
                    row = row.child(
                        crate::controls::button("status-stop-matchmaking")
                            .ghost()
                            .small()
                            .size(px(20.))
                            .icon(icon("close").size(px(12.)))
                            .accessibility_label(t("lobby.matchmaker.stopSearching"))
                            .tooltip(t("lobby.matchmaker.stopSearching"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                for queue_name in &queues {
                                    this.send(
                                        LobbyCommand::Matchmake {
                                            queue_name: queue_name.clone(),
                                            start: false,
                                        },
                                        cx,
                                    );
                                }
                            })),
                    );
                }
                row.into_any_element()
            }
            Task::Activities(list) => {
                let first = &list[0];
                let rest = &list[1..];
                let title = activity_title(first, rest);
                let tip = title.clone();
                let mut row = row
                    .aria_label(title.clone())
                    .child(
                        label(first.label.clone())
                            .id("status-activity-label")
                            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx)),
                    )
                    .child(self.progress(
                        "status-activity",
                        first.label.clone(),
                        None,
                        first.progress,
                        cx,
                    ));
                if !rest.is_empty() {
                    row = row.child(
                        div()
                            .id("status-other-activities")
                            .px(px(6.))
                            .rounded(colors.radius("pill"))
                            .bg(colors.surface_raised)
                            .text_color(colors.muted)
                            .child(format!("+{}", rest.len()))
                            .tooltip(move |window, cx| {
                                Tooltip::new(title.clone()).build(window, cx)
                            }),
                    );
                }
                if let Some(command) = first.cancel.clone() {
                    row = row.child(self.cancel_button(
                        "status-cancel-activity",
                        t_args("status.activity.cancel", &[("task", &first.label)]),
                        command,
                        cx,
                    ));
                }
                row.into_any_element()
            }
        })
    }

    fn connection(&self, faf: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let (status, service, id) = if faf {
            (
                self.model.lobby_state(),
                "FAF".to_string(),
                "status-connection-faf",
            )
        } else {
            (
                self.model.chat_state(),
                t("status.service.chat"),
                "status-connection-chat",
            )
        };
        let state_label = t(match status {
            ConnectionState::Connected => "status.connection.connected",
            ConnectionState::Connecting if faf && self.model.lobby_not_answering => {
                "status.connection.notAnswering"
            }
            ConnectionState::Connecting => "status.connection.connecting",
            ConnectionState::Disconnected => "status.connection.disconnected",
        });
        let dot = status_dot(status, &colors);
        // The menu's header writes the state in its status colour, as the web
        // client's does.
        let state_color = colors.color(match status {
            ConnectionState::Connected => "ok-text",
            ConnectionState::Connecting => "warn-text",
            ConnectionState::Disconnected => "error-text",
        });
        let disconnected = status == ConnectionState::Disconnected;
        let can_connect = faf || self.model.player_name.is_some();
        let username = self.model.player_name.clone();
        let core = self.core.clone();
        let summary = t_args(
            "status.connection.summary",
            &[("service", &service), ("state", &state_label)],
        );
        crate::controls::button(id)
            .ghost()
            .small()
            .h_full()
            .min_w(px(118.))
            .px(px(9.))
            .rounded(px(0.))
            .border_l_1()
            .border_color(colors.border)
            .accessibility_label(summary.clone())
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(div().flex_none().size(px(7.)).rounded_full().bg(dot))
                    .child(summary)
                    // The web client's small marker that the cell opens a menu.
                    .child(div().ml_auto().child(chevron(colors.muted))),
            )
            // Above the cell, as the marker says and the web client does.
            // Opened downwards, the window edge pushed the menu back over the
            // cell, so a second click, or a screen reader replaying one, hit
            // the item underneath.
            .accessible_menu_with_anchor(Anchor::BottomRight, move |menu, _, cx| {
                let colors = tokens(cx).clone();
                let action_core = core.clone();
                let username = username.clone();
                let action = menu_row(
                    t(if disconnected {
                        "status.reconnect"
                    } else {
                        "status.disconnect"
                    }),
                    can_connect,
                )
                .on_click(move |_, _, cx| {
                    let core = action_core.read(cx);
                    match (faf, disconnected) {
                        (true, true) => core.dispatch(LobbyCommand::Connect),
                        (true, false) => core.dispatch(LobbyCommand::Disconnect),
                        (false, true) => {
                            if let Some(name) = username.clone() {
                                core.dispatch(ChatCommand::Connect { username: name });
                            }
                        }
                        (false, false) => core.dispatch(ChatCommand::Disconnect),
                    }
                });
                let state = capitalized(&state_label);
                let border = colors.border;
                let header = PopupMenuItem::element(move |_, _| {
                    // The row's own 8 px padding is taken back so the rule
                    // under the header runs the menu's full width.
                    div()
                        .flex()
                        .flex_1()
                        .items_center()
                        .gap(px(7.))
                        .h(px(32.))
                        .mx(px(-8.))
                        .px(px(8.))
                        .border_b_1()
                        .border_color(border)
                        .text_size(px(13.))
                        .line_height(relative(1.35))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(state_color)
                        .child(div().flex_none().size(px(7.)).rounded_full().bg(dot))
                        .child(name_node("status-menu-state", &state))
                })
                .disabled(true);
                let menu = menu.min_w(px(200.)).item(header).item(action);
                if faf {
                    let check_core = core.clone();
                    menu.item(menu_row(t("status.connectionCheck.open"), true).on_click(
                        move |_, window, cx| {
                            // Let the menu finish dismissing before the dialog takes focus.
                            window.defer(cx, {
                                let core = check_core.clone();
                                move |window, cx| open_check_dialog(core, window, cx)
                            });
                        },
                    ))
                } else {
                    menu
                }
            })
    }
}

/// The trigger's dot: green connected, amber connecting, the quiet subtle
/// grey when disconnected (red is kept for errors, as on the web).
fn status_dot(status: ConnectionState, colors: &crate::theme::Tokens) -> Hsla {
    match status {
        ConnectionState::Connected => colors.ok,
        ConnectionState::Connecting => colors.warn,
        ConnectionState::Disconnected => colors.subtle,
    }
}

/// One of the menu's actions as the web client draws them: 32 px tall, 13 px
/// text, left aligned.
fn menu_row(label: String, enabled: bool) -> PopupMenuItem {
    PopupMenuItem::element(move |_, cx| {
        let colors = tokens(cx);
        div()
            .flex()
            .flex_1()
            .items_center()
            .h(px(32.))
            .text_size(px(13.))
            .line_height(relative(1.35))
            .text_color(if enabled { colors.text } else { colors.subtle })
            .whitespace_nowrap()
            .map(|row| {
                if enabled {
                    row.cursor_pointer()
                } else {
                    row.cursor_not_allowed()
                }
            })
            .child(name_node(format!("status-menu-{label}"), &label))
    })
    .disabled(!enabled)
}

/// The text of a custom menu row as a label node. The kit names only its own
/// text rows; AccessKit names a menu item from the value of the label nodes
/// inside it, so this keeps the row's name for screen readers.
fn name_node(id: impl Into<SharedString>, text: &str) -> impl IntoElement {
    let text = SharedString::from(text.to_owned());
    div()
        .id(ElementId::Name(id.into()))
        .role(Role::Label)
        .aria_value(text.clone())
        .child(text)
}

/// The first letter in upper case, as the web client's `text-transform:
/// capitalize` writes the one-word states ("verbindet" as "Verbindet").
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The web client's CSS triangle marking that the cell opens a menu upwards:
/// 8 px wide, 5 px tall.
fn chevron(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let origin = bounds.origin;
            let mut builder = PathBuilder::fill();
            builder.move_to(point(origin.x, origin.y + px(5.)));
            builder.line_to(point(origin.x + px(8.), origin.y + px(5.)));
            builder.line_to(point(origin.x + px(4.), origin.y));
            builder.close();
            if let Ok(path) = builder.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w(px(8.))
    .h(px(5.))
}

fn activity_title(first: &Activity, rest: &[Activity]) -> String {
    if rest.is_empty() {
        return first.label.clone();
    }
    let remaining = rest
        .iter()
        .map(|activity| activity.label.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{}. {}: {remaining}",
        first.label,
        t("status.activity.alsoRunning")
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConnectionState {
    Disconnected,
    Connecting,
    Connected,
}

impl Model {
    /// The task line in words, for a screen reader.
    fn task_label(&self) -> String {
        match &self.task {
            Task::None => String::new(),
            Task::Preparing { detail, .. } => format!("{} {detail}", t("status.matchSetup.label")),
            Task::Joining { note, .. } | Task::JoinFailed(note) | Task::MatchFound(note) => {
                note.clone()
            }
            Task::Matchmaking { label, .. } => label.clone(),
            Task::Activities(list) => list[0].label.clone(),
        }
    }

    fn lobby_state(&self) -> ConnectionState {
        match self.lobby {
            LobbyStatus::Connected => ConnectionState::Connected,
            LobbyStatus::Connecting => ConnectionState::Connecting,
            _ => ConnectionState::Disconnected,
        }
    }

    fn chat_state(&self) -> ConnectionState {
        match self.chat {
            ChatStatus::Connected => ConnectionState::Connected,
            ChatStatus::Connecting => ConnectionState::Connecting,
            _ => ConnectionState::Disconnected,
        }
    }
}

impl Render for StatusBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let version = if self.model.version.is_empty() {
            env!("CARGO_PKG_VERSION").to_string()
        } else {
            self.model.version.clone()
        };
        // Tells the two clients apart in screenshots and bug reports. Only shown:
        // as part of the version itself, `-gpui` would rank below the release
        // and the update check would offer that release forever.
        let version = format!("v{version} GPUI");
        div()
            .id("status-bar")
            .role(Role::ContentInfo)
            .aria_label(t("status.bar.aria"))
            .flex()
            .flex_none()
            .items_center()
            .gap(colors.space(3))
            .h(px(24.))
            .pl(px(8.))
            .border_t_1()
            .border_color(colors.border)
            .bg(colors.bg)
            .text_size(px(12.))
            .text_color(colors.muted)
            .child(
                div()
                    .id("status-version")
                    .role(Role::Label)
                    .aria_label(version.clone())
                    .flex_none()
                    .child(version),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(colors.space(2))
                    .children(self.cache_notice(cx))
                    .children(self.render_task(cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .h_full()
                    .child(self.connection(true, cx))
                    .child(self.connection(false, cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    #[test]
    fn cache_notice_tracks_the_visible_board_and_tab() {
        let mut state = AppState::default();
        state.nav.active_tab = Tab::Leaderboard;
        state.leaderboard.mode = LeaderboardMode::Ratings;
        let fresh = model(&state);
        assert_eq!(fresh.cache, None);
        state.leaderboard.ratings_cached_at = Some(10);
        state.leaderboard.catalog_cached_at = Some(20);
        assert!(!model_unchanged(&fresh, &state));
        assert_eq!(cache_source(&state), Some(CacheSource::Leaderboard(10)));
        state.leaderboard.mode = LeaderboardMode::Leagues;
        assert_eq!(cache_source(&state), Some(CacheSource::Leaderboard(20)));
        state.leaderboard.catalog_cached_at = None;
        assert_eq!(cache_source(&state), None);
        state.leaderboard.mode = LeaderboardMode::Ratings;
        let cached = model(&state);
        state.nav.active_tab = Tab::News;
        assert!(!model_unchanged(&cached, &state));
        assert_eq!(cache_source(&state), Some(CacheSource::News));
        state.nav.active_tab = Tab::Chat;
        assert_eq!(cache_source(&state), None);
    }

    #[test]
    fn a_server_error_redraws_the_lobby_status() {
        let mut state = AppState::default();
        state.lobby.status = LobbyStatus::Connecting;
        let connecting = model(&state);
        state.lobby.server_not_answering = true;
        assert!(!model_unchanged(&connecting, &state));
        assert!(model(&state).lobby_not_answering);
    }

    #[test]
    fn shares_round_down_and_cap() {
        assert_eq!(share_of(0, 0), None);
        assert_eq!(share_of(1, 3), Some(33));
        assert_eq!(share_of(5, 4), Some(100));
    }

    #[test]
    fn the_menu_header_capitalizes_the_state() {
        assert_eq!(capitalized("verbindet"), "Verbindet");
        assert_eq!(capitalized("éteint"), "Éteint");
        assert_eq!(capitalized(""), "");
    }

    #[test]
    fn an_idle_client_shows_no_task() {
        let state = AppState::default();
        assert_eq!(task(&state), Task::None);
    }

    #[test]
    fn preparation_comes_before_background_work() {
        let mut state = AppState::default();
        state.maps.browse_status = MapListStatus::Loading;
        state.lobby.join = JoinState::Preparing {
            phase: Default::default(),
            detail: "Downloading map".into(),
            progress: Some(140),
        };
        assert_eq!(
            task(&state),
            Task::Preparing {
                detail: "Downloading map".into(),
                progress: Some(100)
            }
        );
    }

    #[test]
    fn join_controls_follow_launch_state_even_with_dialog_disabled() {
        let mut state = AppState::default();
        state.settings.game.show_join_progress = false;
        state.lobby.join = JoinState::Joining {
            id: 7,
            prepared: true,
        };
        let current = model(&state);
        assert!(!current.show_join_progress);
        assert!(matches!(
            current.task,
            Task::Joining {
                cancel_label: "lobby.joinProgress.cancel",
                ..
            }
        ));
        state.lobby.join = JoinState::LaunchFailed {
            reason: "failed".into(),
        };
        assert!(matches!(task(&state), Task::JoinFailed(_)));
        state.lobby.join = JoinState::Idle;
        assert_eq!(task(&state), Task::None);
    }

    #[test]
    fn previous_join_failure_does_not_hide_replay_or_generator_cancel() {
        let mut state = AppState::default();
        state.lobby.join = JoinState::Failed {
            id: 7,
            reason: "closed".into(),
        };
        state.replays.status = ReplayStatus::Connecting {
            launch: ReplayLaunch::Vault { uid: 8 },
        };
        let Task::Activities(list) = task(&state) else {
            panic!("expected replay progress")
        };
        assert_eq!(list[0].cancel, Some(ReplayCommand::CancelWatch.into()));
        state.replays.status = ReplayStatus::Idle;
        state.map_generator.status = GeneratorStatus::Preparing;
        let Task::Activities(list) = task(&state) else {
            panic!("expected generator progress")
        };
        assert_eq!(list[0].cancel, Some(MapGeneratorCommand::Cancel.into()));
    }

    #[test]
    fn coop_catalog_activity_appears_and_clears() {
        let mut state = AppState::default();
        let idle = model(&state);
        state.coop.catalog_status = CoopStatus::Loading;
        assert!(!model_unchanged(&idle, &state));
        let loading = model(&state);
        assert!(matches!(&loading.task, Task::Activities(list) if list[0].id == "coop-missions"));
        state.coop.catalog_status = CoopStatus::Ready;
        assert!(!model_unchanged(&loading, &state));
        assert_eq!(model(&state), idle);
    }

    #[test]
    fn several_searches_list_in_order() {
        let mut state = AppState::default();
        state.maps.browse_status = MapListStatus::Loading;
        state.events.status = EventsStatus::Loading;
        let Task::Activities(list) = task(&state) else {
            panic!("activities expected");
        };
        assert_eq!(
            list.iter().map(|a| a.id).collect::<Vec<_>>(),
            ["map-search", "events"]
        );
        let title = activity_title(&list[0], &list[1..]);
        assert!(title.starts_with(&list[0].label));
        assert!(title.ends_with(&list[1].label));
        assert_eq!(activity_title(&list[0], &[]), list[0].label);
    }

    #[test]
    fn linux_install_is_cancellable_activity_but_checking_is_quiet() {
        let mut state = AppState::default();
        state.linux_runtime.status = LinuxRuntimeStatus::Checking;
        assert!(activities(&state).is_empty());
        state.linux_runtime.status = LinuxRuntimeStatus::Downloading {
            component: LinuxRuntimeComponent::Proton,
            downloaded_bytes: 1,
            total_bytes: 3,
        };
        let downloading = activities(&state);
        assert_eq!(downloading.len(), 1);
        assert_eq!(downloading[0].id, "linux-runtime");
        assert!(downloading[0].label.contains("GE-Proton"));
        assert_eq!(downloading[0].progress, Some(33));
        assert!(matches!(
            downloading[0].cancel,
            Some(AppCommand::LinuxRuntime(LinuxRuntimeCommand::Cancel))
        ));
        state.linux_runtime.status = LinuxRuntimeStatus::Installing {
            step: LinuxRuntimeStep::CreatingPrefix,
        };
        assert_eq!(activities(&state)[0].progress, None);
    }
}
