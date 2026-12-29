//! Connectivity preferences, ICE debug windows, connectivity check, and live
//! relay diagnostics panels.
//!
//! Ports `ConnectivitySettingsSection.tsx`, `IceDebugWindowsSection` from
//! `DebugWindowsSettingsSection.tsx`, and `ConnectivityDiagnosticsSection.tsx`.

use gpui_kit::component::scroll::ScrollableElement;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use faf_domain::protocol::stun::IceTransport;
use faf_domain::state::settings::{ConnectivityPreferencesPatch, DebugPreferencesPatch};
use faf_domain::state::{
    CheckFinding, CheckOutcome, CheckStatus, CheckStep, ConnectivityCheck, ConnectivityCommand,
    ConnectivityPreferences, ConnectivityState, DebugPreferences, IceAdapter, JoinState,
    ProbeFailure, RelayPeer, RelayStatus, SettingsCommand,
};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{Disableable, Sizable, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_args, t_plural};
use crate::theme::{icon, tokens, Tokens};

use super::controls::{
    file_name_of, format_clock, format_short_datetime, open_folder_in_file_manager, plain_error,
    setting_block, setting_row, setting_switch, settings_group, settings_select, status_notice,
    NoticeAction, NoticeTone,
};

const JOIN_ADAPTERS: [(IceAdapter, &str); 4] = [
    (IceAdapter::Dynamic, "settings.connectivity.dynamic"),
    (IceAdapter::Java, "settings.connectivity.java"),
    (IceAdapter::ExpJava, "settings.connectivity.expJava"),
    (IceAdapter::Go, "settings.connectivity.go"),
];

const HOST_ADAPTERS: [(IceAdapter, &str); 3] = [
    (IceAdapter::Java, "settings.connectivity.java"),
    (IceAdapter::ExpJava, "settings.connectivity.expJava"),
    (IceAdapter::Go, "settings.connectivity.go"),
];

fn adapter_pref_label(adapter: IceAdapter) -> String {
    match adapter {
        IceAdapter::Dynamic => t("settings.connectivity.dynamic"),
        IceAdapter::Java => t("settings.connectivity.java"),
        IceAdapter::ExpJava => t("settings.connectivity.expJava"),
        IceAdapter::Go => t("settings.connectivity.go"),
    }
}

fn check_adapter_label(adapter: IceAdapter) -> String {
    match adapter {
        IceAdapter::Dynamic => t("settings.connectivityCheck.adapter.dynamic"),
        IceAdapter::Java => t("settings.connectivityCheck.adapter.java"),
        IceAdapter::ExpJava => t("settings.connectivityCheck.adapter.expJava"),
        IceAdapter::Go => t("settings.connectivityCheck.adapter.go"),
    }
}

fn transport_label(transport: IceTransport) -> String {
    match transport {
        IceTransport::Udp => t("settings.connectivityCheck.transport.udp"),
        IceTransport::Tcp => t("settings.connectivityCheck.transport.tcp"),
        IceTransport::Tls => t("settings.connectivityCheck.transport.tls"),
    }
}

fn outcome_icon(outcome: CheckOutcome) -> &'static str {
    match outcome {
        CheckOutcome::Running => "refresh",
        CheckOutcome::Info => "info",
        CheckOutcome::Pass => "check",
        CheckOutcome::Warn | CheckOutcome::Fail => "alert",
    }
}

fn outcome_label(outcome: CheckOutcome) -> String {
    match outcome {
        CheckOutcome::Running => t("settings.connectivityCheck.outcome.running"),
        CheckOutcome::Info => t("settings.connectivityCheck.outcome.info"),
        CheckOutcome::Pass => t("settings.connectivityCheck.outcome.pass"),
        CheckOutcome::Warn => t("settings.connectivityCheck.outcome.warn"),
        CheckOutcome::Fail => t("settings.connectivityCheck.outcome.fail"),
    }
}

fn outcome_color(outcome: CheckOutcome, colors: &Tokens) -> Hsla {
    match outcome {
        CheckOutcome::Running | CheckOutcome::Info => colors.muted,
        CheckOutcome::Pass => colors.color("ok-text"),
        CheckOutcome::Warn => colors.color("warn-text"),
        CheckOutcome::Fail => colors.color("error-text"),
    }
}

fn verdict_text(outcome: CheckOutcome) -> String {
    match outcome {
        CheckOutcome::Running => t("settings.connectivityCheck.running"),
        CheckOutcome::Info | CheckOutcome::Pass => t("settings.connectivityCheck.verdict.pass"),
        CheckOutcome::Warn => t("settings.connectivityCheck.verdict.warn"),
        CheckOutcome::Fail => t("settings.connectivityCheck.verdict.fail"),
    }
}

fn peer_state_label(state: &str) -> String {
    let key = match state {
        "new" => Some("settings.liveRelay.state.new"),
        "gathering" => Some("settings.liveRelay.state.gathering"),
        "awaitingCandidates" => Some("settings.liveRelay.state.awaitingCandidates"),
        "checking" => Some("settings.liveRelay.state.checking"),
        "connected" => Some("settings.liveRelay.state.connected"),
        "completed" => Some("settings.liveRelay.state.completed"),
        "disconnected" => Some("settings.liveRelay.state.disconnected"),
        _ => None,
    };
    key.map(t).unwrap_or_else(|| state.to_string())
}

fn peer_route_label(peer: &RelayPeer) -> String {
    if peer.local_candidate == "relay" || peer.remote_candidate == "relay" {
        t("settings.liveRelay.route.relay")
    } else if !peer.local_candidate.is_empty() && !peer.remote_candidate.is_empty() {
        t("settings.liveRelay.route.direct")
    } else {
        t("settings.liveRelay.route.pending")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhrasedFinding {
    pub title: String,
    pub detail: String,
    pub is_address: bool,
    pub full_path: Option<String>,
}

fn failure_text(failure: &ProbeFailure, transport: &str) -> String {
    match failure {
        ProbeFailure::Timeout { waited_ms } => {
            let seconds = ((*waited_ms as f64) / 1000.0).round().max(1.0) as u32;
            let sec_str = seconds.to_string();
            t_args(
                "settings.connectivityCheck.server.timeout",
                &[("transport", transport), ("seconds", &sec_str)],
            )
        }
        ProbeFailure::UnknownHost => t("settings.connectivityCheck.server.unknownHost"),
        ProbeFailure::Refused => t_args(
            "settings.connectivityCheck.server.refused",
            &[("transport", transport)],
        ),
        ProbeFailure::BadAnswer { reason } => t_args(
            "settings.connectivityCheck.server.badAnswer",
            &[("reason", reason)],
        ),
        ProbeFailure::Network { reason } => t_args(
            "settings.connectivityCheck.server.network",
            &[("transport", transport), ("reason", reason)],
        ),
    }
}

/// Phrase a `CheckFinding` into title and detail text in the active language.
/// Ports `phraseFinding` from `ConnectivityDiagnosticsSection.tsx`.
pub fn phrase_finding(finding: &CheckFinding, use_24_hour: bool) -> PhrasedFinding {
    match finding {
        CheckFinding::AdapterSelection { join, host, forced } => {
            let detail = if let Some(forced) = forced {
                t_args(
                    "settings.connectivityCheck.selection.forced",
                    &[("adapter", &check_adapter_label(*forced))],
                )
            } else {
                t_args(
                    "settings.connectivityCheck.selection.detail",
                    &[
                        ("join", &check_adapter_label(*join)),
                        ("host", &check_adapter_label(*host)),
                    ],
                )
            };
            PhrasedFinding {
                title: t("settings.connectivityCheck.selection.title"),
                detail,
                is_address: false,
                full_path: None,
            }
        }
        CheckFinding::JavaRuntime { path, version } => {
            let name = file_name_of(path);
            let detail = match version {
                Some(ver) => t_args(
                    "settings.connectivityCheck.javaRuntime.found",
                    &[("version", ver), ("path", name)],
                ),
                None => t_args(
                    "settings.connectivityCheck.javaRuntime.unknownVersion",
                    &[("path", name)],
                ),
            };
            PhrasedFinding {
                title: t("settings.connectivityCheck.javaRuntime.title"),
                detail,
                is_address: false,
                full_path: Some(path.clone()),
            }
        }
        CheckFinding::JavaRuntimeTooOld {
            path,
            version,
            required,
        } => {
            let req = required.to_string();
            PhrasedFinding {
                title: t("settings.connectivityCheck.javaRuntime.title"),
                detail: t_args(
                    "settings.connectivityCheck.javaRuntime.tooOld",
                    &[
                        ("version", version),
                        ("required", &req),
                        ("path", file_name_of(path)),
                    ],
                ),
                is_address: false,
                full_path: Some(path.clone()),
            }
        }
        CheckFinding::JavaRuntimeMissing { path, reason } => PhrasedFinding {
            title: t("settings.connectivityCheck.javaRuntime.title"),
            detail: t_args(
                "settings.connectivityCheck.javaRuntime.missing",
                &[("path", file_name_of(path)), ("reason", reason)],
            ),
            is_address: false,
            full_path: Some(path.clone()),
        },
        CheckFinding::JavaAdapter { path } => PhrasedFinding {
            title: t("settings.connectivityCheck.javaAdapter.title"),
            detail: t_args(
                "settings.connectivityCheck.javaAdapter.found",
                &[("path", file_name_of(path))],
            ),
            is_address: false,
            full_path: Some(path.clone()),
        },
        CheckFinding::JavaAdapterMissing => PhrasedFinding {
            title: t("settings.connectivityCheck.javaAdapter.title"),
            detail: t("settings.connectivityCheck.javaAdapter.missing"),
            is_address: false,
            full_path: None,
        },
        CheckFinding::PioneerAdapter { path } => PhrasedFinding {
            title: t("settings.connectivityCheck.pioneer.title"),
            detail: t_args(
                "settings.connectivityCheck.pioneer.found",
                &[("path", file_name_of(path))],
            ),
            is_address: false,
            full_path: Some(path.clone()),
        },
        CheckFinding::PioneerAdapterMissing { required } => PhrasedFinding {
            title: t("settings.connectivityCheck.pioneer.title"),
            detail: if *required {
                t("settings.connectivityCheck.pioneer.missingRequired")
            } else {
                t("settings.connectivityCheck.pioneer.missingOptional")
            },
            is_address: false,
            full_path: None,
        },
        CheckFinding::RelayList { count, regions } => {
            let detail = if *count == 0 {
                t("settings.connectivityCheck.relayList.empty")
            } else {
                let joined = regions.join(", ");
                t_plural(
                    "settings.connectivityCheck.relayList.found",
                    i64::from(*count),
                    &[("regions", &joined)],
                )
            };
            PhrasedFinding {
                title: t("settings.connectivityCheck.relayList.title"),
                detail,
                is_address: false,
                full_path: None,
            }
        }
        CheckFinding::RelayListNeedsSignIn => PhrasedFinding {
            title: t("settings.connectivityCheck.relayList.title"),
            detail: t("settings.connectivityCheck.relayList.signIn"),
            is_address: false,
            full_path: None,
        },
        CheckFinding::RelayListUnavailable { reason } => PhrasedFinding {
            title: t("settings.connectivityCheck.relayList.title"),
            detail: t_args(
                "settings.connectivityCheck.relayList.unavailable",
                &[("reason", reason)],
            ),
            is_address: false,
            full_path: None,
        },
        CheckFinding::RelayAddresses { game_id, count } => {
            let gid = game_id.to_string();
            let detail = if *count == 0 {
                t_args(
                    "settings.connectivityCheck.addresses.emptySession",
                    &[("gameId", &gid)],
                )
            } else {
                t_plural(
                    "settings.connectivityCheck.addresses.known",
                    i64::from(*count),
                    &[("gameId", &gid)],
                )
            };
            PhrasedFinding {
                title: t("settings.connectivityCheck.addresses.title"),
                detail,
                is_address: false,
                full_path: None,
            }
        }
        CheckFinding::NoRelayAddresses => PhrasedFinding {
            title: t("settings.connectivityCheck.addresses.title"),
            detail: t("settings.connectivityCheck.addresses.none"),
            is_address: false,
            full_path: None,
        },
        CheckFinding::RelayAddressesUnavailable { game_id, reason } => {
            let gid = game_id.to_string();
            PhrasedFinding {
                title: t("settings.connectivityCheck.addresses.title"),
                detail: t_args(
                    "settings.connectivityCheck.addresses.unavailable",
                    &[("gameId", &gid), ("reason", reason)],
                ),
                is_address: false,
                full_path: None,
            }
        }
        CheckFinding::ServerProbing { url, transport } => PhrasedFinding {
            title: url.clone(),
            detail: t_args(
                "settings.connectivityCheck.server.probing",
                &[("transport", &transport_label(*transport))],
            ),
            is_address: true,
            full_path: None,
        },
        CheckFinding::ServerReachable {
            url,
            transport,
            round_trip_ms,
            public_address,
        } => {
            let via = transport_label(*transport);
            let ms = round_trip_ms.to_string();
            let detail = if *transport != IceTransport::Udp {
                t_args(
                    "settings.connectivityCheck.server.connected",
                    &[("transport", &via), ("ms", &ms)],
                )
            } else if let Some(addr) = public_address {
                t_args(
                    "settings.connectivityCheck.server.answeredAt",
                    &[("transport", &via), ("ms", &ms), ("address", addr)],
                )
            } else {
                t_args(
                    "settings.connectivityCheck.server.answered",
                    &[("transport", &via), ("ms", &ms)],
                )
            };
            PhrasedFinding {
                title: url.clone(),
                detail,
                is_address: true,
                full_path: None,
            }
        }
        CheckFinding::ServerUnreachable {
            url,
            transport,
            failure,
        } => PhrasedFinding {
            title: url.clone(),
            detail: failure_text(failure, &transport_label(*transport)),
            is_address: true,
            full_path: None,
        },
        CheckFinding::ServerUnreadable { url } => PhrasedFinding {
            title: url.clone(),
            detail: t("settings.connectivityCheck.server.unreadable"),
            is_address: true,
            full_path: None,
        },
        CheckFinding::Reachability {
            answered,
            total,
            udp_blocked,
        } => {
            let ans = answered.to_string();
            let tot = total.to_string();
            let mut detail = if answered == total {
                t_plural(
                    "settings.connectivityCheck.reachability.all",
                    i64::from(*total),
                    &[("total", &tot)],
                )
            } else if *answered == 0 {
                t("settings.connectivityCheck.reachability.none")
            } else {
                t_args(
                    "settings.connectivityCheck.reachability.some",
                    &[("answered", &ans), ("total", &tot)],
                )
            };
            if *udp_blocked {
                detail.push(' ');
                detail.push_str(&t("settings.connectivityCheck.reachability.udpBlocked"));
            }
            PhrasedFinding {
                title: t("settings.connectivityCheck.reachability.title"),
                detail,
                is_address: false,
                full_path: None,
            }
        }
        CheckFinding::AdapterLog {
            file_name,
            modified_at,
            ..
        } => {
            let time = format_short_datetime(modified_at, use_24_hour);
            PhrasedFinding {
                title: t("settings.connectivityCheck.log.title"),
                detail: t_args(
                    "settings.connectivityCheck.log.found",
                    &[("file", file_name), ("time", &time)],
                ),
                is_address: false,
                full_path: None,
            }
        }
        CheckFinding::NoAdapterLog => PhrasedFinding {
            title: t("settings.connectivityCheck.log.title"),
            detail: t("settings.connectivityCheck.log.none"),
            is_address: false,
            full_path: None,
        },
    }
}

#[derive(Default)]
pub struct ConnectivityUiState {
    pub expanded_paths: BTreeSet<String>,
    pub log_expanded: bool,
    pub ice_folder_error: Option<String>,
}

fn dispatch_connectivity(core: &Entity<Core>, patch: ConnectivityPreferencesPatch, cx: &App) {
    core.read(cx).dispatch(SettingsCommand::PatchConnectivity {
        patch: ConnectivityPreferencesPatch {
            selection_version: Some(2),
            ..patch
        },
    });
}

fn dispatch_debug(core: &Entity<Core>, patch: DebugPreferencesPatch, cx: &App) {
    core.read(cx)
        .dispatch(SettingsCommand::PatchDebug { patch });
}

pub fn render_connectivity_panels(
    view: &super::SettingsView,
    colors: &Tokens,
    cx: &mut Context<super::SettingsView>,
) -> Vec<AnyElement> {
    let core = &view.core;
    let prefs = &view.settings.connectivity;
    let connectivity = &view.connectivity;
    let in_game = view.in_game;
    let use_24_hour = view.settings.chat.use_24_hour_time;

    let adv_hit = super::sections::keys_match(
        &view.search_query,
        &[
            "settings.category.advanced",
            "settings.connectivity.allowIpv6",
            "settings.connectivity.allowIpv6Hint",
        ],
    );
    let mut panels = vec![
        render_adapter_group(core, prefs, colors).into_any_element(),
        view.fold(2, "settings.category.advanced", adv_hit, colors, cx),
    ];
    if view.expanded(2, adv_hit) {
        let core_v6 = core.clone();
        panels.push(
            settings_group(
                "settings-network-advanced",
                None,
                vec![setting_row(
                    t("settings.connectivity.allowIpv6"),
                    Some(t("settings.connectivity.allowIpv6Hint")),
                    None,
                    None,
                    setting_switch(
                        "settings-connectivity-ipv6",
                        prefs.allow_ipv6,
                        false,
                        t("settings.connectivity.allowIpv6"),
                        move |allow_ipv6, _, cx| {
                            dispatch_connectivity(
                                &core_v6,
                                ConnectivityPreferencesPatch {
                                    allow_ipv6: Some(allow_ipv6),
                                    ..Default::default()
                                },
                                cx,
                            );
                        },
                    ),
                    colors,
                )
                .into_any_element()],
                colors,
            )
            .into_any_element(),
        );
    }
    panels.push(
        render_diagnostics_group(view, core, connectivity, in_game, use_24_hour, colors, cx)
            .into_any_element(),
    );
    panels
}

fn render_adapter_group(
    core: &Entity<Core>,
    prefs: &ConnectivityPreferences,
    colors: &Tokens,
) -> Stateful<Div> {
    let core_join = core.clone();
    let core_host = core.clone();

    let host_adapter = prefs.hosting();

    settings_group(
        "settings-group-connectivity-adapter",
        None,
        vec![
            setting_row(
                t("settings.connectivity.connectivityAdapter"),
                Some(t("settings.connectivity.connectivityAdapterHint")),
                None,
                None,
                settings_select(
                    "settings-connectivity-join",
                    adapter_pref_label(prefs.adapter),
                    t("settings.connectivity.connectivityAdapter"),
                    JOIN_ADAPTERS
                        .into_iter()
                        .map(|(v, key)| (v, t(key)))
                        .collect(),
                    prefs.adapter,
                    false,
                    318.,
                    move |adapter, _, cx| {
                        dispatch_connectivity(
                            &core_join,
                            ConnectivityPreferencesPatch {
                                adapter: Some(adapter),
                                ..Default::default()
                            },
                            cx,
                        );
                    },
                ),
                colors,
            )
            .into_any_element(),
            setting_row(
                t("settings.connectivity.hostAdapter"),
                Some(t("settings.connectivity.hostAdapterHint")),
                None,
                None,
                settings_select(
                    "settings-connectivity-host",
                    adapter_pref_label(host_adapter),
                    t("settings.connectivity.hostAdapter"),
                    HOST_ADAPTERS
                        .into_iter()
                        .map(|(v, key)| (v, t(key)))
                        .collect(),
                    host_adapter,
                    false,
                    318.,
                    move |host_adapter, _, cx| {
                        dispatch_connectivity(
                            &core_host,
                            ConnectivityPreferencesPatch {
                                host_adapter: Some(host_adapter),
                                ..Default::default()
                            },
                            cx,
                        );
                    },
                ),
                colors,
            )
            .into_any_element(),
        ],
        colors,
    )
}

pub(super) fn ice_debug_rows(
    core: &Entity<Core>,
    debug: &DebugPreferences,
    colors: &Tokens,
) -> Vec<AnyElement> {
    let c1 = core.clone();
    let c2 = core.clone();
    let c3 = core.clone();
    vec![
        setting_row(
            t("settings.debug.iceAdapterDebugWindow"),
            Some(t("settings.debug.iceAdapterDebugWindowHint")),
            None,
            None,
            setting_switch(
                "settings-debug-ice-debug",
                debug.ice_adapter_debug_window,
                false,
                t("settings.debug.iceAdapterDebugWindow"),
                move |ice_adapter_debug_window, _, cx| {
                    dispatch_debug(
                        &c1,
                        DebugPreferencesPatch {
                            ice_adapter_debug_window: Some(ice_adapter_debug_window),
                            ..Default::default()
                        },
                        cx,
                    );
                },
            ),
            colors,
        )
        .into_any_element(),
        setting_row(
            t("settings.debug.iceAdapterInfoWindow"),
            Some(t("settings.debug.iceAdapterInfoWindowHint")),
            None,
            None,
            setting_switch(
                "settings-debug-ice-info",
                debug.ice_adapter_info_window,
                false,
                t("settings.debug.iceAdapterInfoWindow"),
                move |ice_adapter_info_window, _, cx| {
                    dispatch_debug(
                        &c2,
                        DebugPreferencesPatch {
                            ice_adapter_info_window: Some(ice_adapter_info_window),
                            ..Default::default()
                        },
                        cx,
                    );
                },
            ),
            colors,
        )
        .into_any_element(),
        setting_row(
            t("settings.debug.iceAdapterConsoleWindow"),
            Some(t("settings.debug.iceAdapterConsoleWindowHint")),
            None,
            None,
            setting_switch(
                "settings-debug-ice-console",
                debug.ice_adapter_console_window,
                false,
                t("settings.debug.iceAdapterConsoleWindow"),
                move |ice_adapter_console_window, _, cx| {
                    dispatch_debug(
                        &c3,
                        DebugPreferencesPatch {
                            ice_adapter_console_window: Some(ice_adapter_console_window),
                            ..Default::default()
                        },
                        cx,
                    );
                },
            ),
            colors,
        )
        .into_any_element(),
    ]
}

impl ConnectivityUiState {
    fn open_ice_log_folder(&mut self) {
        self.ice_folder_error = open_ice_log_dir().err();
    }
}

pub(crate) fn open_check_dialog(core: Entity<Core>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| CheckDialog::new(core, cx));
    window.open_dialog(cx, move |dialog, window, cx| {
        let in_game = view.read(cx).in_game;
        let width = if in_game { px(1080.) } else { px(860.) };
        let closing = view.clone();
        let title = t("status.connectionCheck.title");
        dialog
            .title(
                div()
                    .id("connection-check-title")
                    .role(Role::Heading)
                    .aria_level(2)
                    .aria_label(title.clone())
                    .child(title),
            )
            .width((window.viewport_size().width - px(48.)).clamp(px(240.), width))
            .on_close(move |_, _, cx| closing.update(cx, |view, _| view.relay_poll = None))
            .child(view.clone())
    });
}

struct CheckDialog {
    core: Entity<Core>,
    ui: ConnectivityUiState,
    in_game: bool,
    relay_poll: Option<Task<()>>,
    _subscription: Subscription,
}

impl CheckDialog {
    fn new(core: Entity<Core>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.subscribe(&core, |view, _, changed: &StateChanged, cx| {
            if changed.touches(Slice::Lobby) {
                view.sync_relay(cx);
            }
            if changed.touches(Slice::Connectivity) || changed.touches(Slice::Settings) {
                cx.notify();
            }
        });
        let mut view = Self {
            core,
            ui: ConnectivityUiState::default(),
            in_game: false,
            relay_poll: None,
            _subscription: subscription,
        };
        view.run(cx);
        view.sync_relay(cx);
        view
    }

    fn run(&self, cx: &App) {
        let core = self.core.read(cx);
        if core.read(|state| state.connectivity.check.status != CheckStatus::Running) {
            core.dispatch(ConnectivityCommand::RunCheck);
        }
    }

    fn sync_relay(&mut self, cx: &mut Context<Self>) {
        let in_game = self
            .core
            .read(cx)
            .read(|state| state.lobby.join == JoinState::InGame);
        if in_game == self.in_game {
            return;
        }
        self.in_game = in_game;
        self.relay_poll = in_game.then(|| {
            let core = self.core.clone();
            core.read(cx)
                .dispatch(ConnectivityCommand::RefreshRelayStatus);
            cx.spawn(async move |view, cx| loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                if view
                    .update(cx, |_, cx| {
                        core.read(cx)
                            .dispatch(ConnectivityCommand::RefreshRelayStatus);
                    })
                    .is_err()
                {
                    break;
                }
            })
        });
        cx.refresh_windows();
        cx.notify();
    }
}

impl Render for CheckDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let (check, relay, use_24_hour) = self.core.read(cx).read(|state| {
            (
                state.connectivity.check.clone(),
                self.in_game.then(|| state.connectivity.relay.clone()),
                state.settings.chat.use_24_hour_time,
            )
        });
        let wide = self.in_game && window.viewport_size().width >= px(760.);
        let results = if check.status == CheckStatus::Idle {
            div()
                .text_color(colors.muted)
                .child(t("settings.connectivityCheck.running"))
        } else {
            render_check_results(
                &self.ui,
                &check,
                CheckLayout {
                    use_24_hour,
                    compact: true,
                },
                &colors,
                |view| &mut view.ui,
                cx,
            )
        };
        div()
            .id("connection-check-body")
            .role(Role::Dialog)
            .aria_label(t("status.connectionCheck.title"))
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .max_h((window.viewport_size().height - px(160.)).max(px(150.)))
            .overflow_y_scrollbar()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap(colors.space(2))
                    .child(div().text_color(colors.muted).child(Text::new(
                        "connection-check-description".into(),
                        t("status.connectionCheck.body").into(),
                    )))
                    .child(
                        crate::controls::button("connection-check-run")
                            .h(px(32.))
                            .label(check_run_label(&check))
                            .disabled(check.status == CheckStatus::Running)
                            .on_click(cx.listener(|view, _, _, cx| view.run(cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(colors.space(3))
                    .items_start()
                    .when(!wide, |body| body.flex_col())
                    .child(
                        div()
                            .id("connection-check-results")
                            .role(Role::Group)
                            .aria_label(t("settings.connectivityCheck.label"))
                            .min_w_0()
                            .flex_1()
                            .when(!wide, |column| column.w_full())
                            .child(results),
                    )
                    .when_some(relay, |body, relay| {
                        body.child(
                            div()
                                .id("connection-check-live")
                                .role(Role::Group)
                                .aria_label(t("settings.liveRelay.label"))
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .flex_1()
                                .when(!wide, |column| column.w_full())
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(t("settings.liveRelay.label")),
                                )
                                .child(render_live_relay(&relay, &colors)),
                        )
                    }),
            )
            .when(!self.in_game, |body| {
                body.child(
                    div()
                        .id("connection-check-live-hint")
                        .role(Role::Group)
                        .aria_label(t("settings.liveRelay.label"))
                        .aria_description(t("status.connectionCheck.liveHint"))
                        .flex()
                        .gap(colors.space(2))
                        .items_start()
                        .text_color(colors.muted)
                        .child(icon("info").size(px(15.)).flex_none())
                        .child(div().min_w_0().child(format!(
                            "{} {}",
                            t("settings.liveRelay.label"),
                            t("status.connectionCheck.liveHint")
                        ))),
                )
            })
    }
}

fn check_run_label(check: &ConnectivityCheck) -> String {
    match check.status {
        CheckStatus::Running => t("settings.connectivityCheck.running"),
        CheckStatus::Finished { .. } => t("settings.connectivityCheck.runAgain"),
        CheckStatus::Idle => t("settings.connectivityCheck.run"),
    }
}

fn render_diagnostics_group(
    view: &super::SettingsView,
    core: &Entity<Core>,
    connectivity: &ConnectivityState,
    in_game: bool,
    use_24_hour: bool,
    colors: &Tokens,
    cx: &mut Context<super::SettingsView>,
) -> Stateful<Div> {
    let check = &connectivity.check;
    let running = check.status == CheckStatus::Running;
    let core_run = core.clone();

    let mut items: Vec<AnyElement> = Vec::new();
    items.push(
        setting_row(
            t("settings.connectivityCheck.label"),
            None,
            None,
            None,
            crate::controls::button("settings-conn-run-check")
                .h(px(32.))
                .disabled(running)
                .label(check_run_label(check))
                .on_click(move |_, _, cx| {
                    core_run.read(cx).dispatch(ConnectivityCommand::RunCheck);
                }),
            colors,
        )
        .into_any_element(),
    );

    if check.status != CheckStatus::Idle {
        items.push(
            setting_block(colors)
                .child(render_check_results(
                    &view.connectivity_ui,
                    check,
                    CheckLayout {
                        use_24_hour,
                        compact: false,
                    },
                    colors,
                    |view| &mut view.connectivity_ui,
                    cx,
                ))
                .into_any_element(),
        );
    }

    let relay_control: AnyElement = if in_game {
        div().into_any_element()
    } else {
        div()
            .text_size(px(12.))
            .text_color(colors.muted)
            .child(t("settings.liveRelay.noGame"))
            .into_any_element()
    };
    items.push(
        setting_row(
            t("settings.liveRelay.label"),
            Some(t("settings.liveRelay.hint")),
            None,
            None,
            relay_control,
            colors,
        )
        .into_any_element(),
    );

    if in_game {
        items.push(render_live_relay(&connectivity.relay, colors).into_any_element());
    }

    settings_group(
        "settings-group-connectivity-diag",
        Some(t("settings.section.troubleshooting.title")),
        items,
        colors,
    )
}

#[derive(Clone, Copy)]
struct CheckLayout {
    use_24_hour: bool,
    compact: bool,
}

fn render_check_results<V: 'static>(
    ui: &ConnectivityUiState,
    check: &ConnectivityCheck,
    layout: CheckLayout,
    colors: &Tokens,
    state: fn(&mut V) -> &mut ConnectivityUiState,
    cx: &Context<V>,
) -> Div {
    let verdict = match check.status {
        CheckStatus::Finished { verdict } => verdict,
        _ => CheckOutcome::Running,
    };
    let when = format_clock(&check.started_at, layout.use_24_hour);

    let summary = div()
        .id("settings-conn-verdict")
        .role(Role::Status)
        .flex()
        .flex_wrap()
        .items_center()
        .gap(colors.space(2))
        .px(colors.space(4))
        .py(px(10.))
        .bg(colors.surface_raised)
        .child(
            div()
                .flex_none()
                .text_color(outcome_color(verdict, colors))
                .child(icon(outcome_icon(verdict)).size(px(15.))),
        )
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text)
                .child(verdict_text(verdict)),
        )
        .when(!when.is_empty(), |d| {
            d.child(
                div()
                    .ml_auto()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(t_args(
                        "settings.connectivityCheck.startedAt",
                        &[("time", &when)],
                    )),
            )
        });

    let mut lines = div()
        .flex()
        .flex_col()
        .border_t_1()
        .border_color(colors.border);

    for (ix, step) in check.steps.iter().enumerate() {
        lines = lines.child(render_check_line(ui, ix, step, layout, colors, state, cx));
    }

    div()
        .flex()
        .flex_col()
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
        .rounded(colors.radius("md"))
        .overflow_hidden()
        .child(summary)
        .when(!check.steps.is_empty(), |d| d.child(lines))
}

fn render_check_line<V: 'static>(
    ui: &ConnectivityUiState,
    ix: usize,
    step: &CheckStep,
    layout: CheckLayout,
    colors: &Tokens,
    state: fn(&mut V) -> &mut ConnectivityUiState,
    cx: &Context<V>,
) -> Div {
    let phrased = phrase_finding(&step.finding, layout.use_24_hour);
    let mark_color = outcome_color(step.outcome, colors);

    let show_path_toggle = phrased
        .full_path
        .as_deref()
        .is_some_and(|p| p != file_name_of(p));
    let path_open = ui.expanded_paths.contains(&step.id);

    let mut actions = div().flex().items_center().gap(colors.space(2));
    if show_path_toggle {
        let step_id = step.id.clone();
        actions = actions.child(
            crate::controls::button(("settings-conn-path-toggle", ix))
                .ghost()
                .small()
                .aria_expanded(path_open)
                .label(if path_open {
                    t("settings.connectivityCheck.hidePath")
                } else {
                    t("settings.connectivityCheck.showPath")
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    let paths = &mut state(this).expanded_paths;
                    if !paths.remove(&step_id) {
                        paths.insert(step_id.clone());
                    }
                    cx.notify();
                })),
        );
    }

    if matches!(step.finding, CheckFinding::AdapterLog { .. }) {
        let log_open = ui.log_expanded;
        actions = actions
            .child(
                crate::controls::button("settings-conn-log-toggle")
                    .ghost()
                    .small()
                    .aria_expanded(log_open)
                    .label(if log_open {
                        t("settings.connectivityCheck.log.hide")
                    } else {
                        t("settings.connectivityCheck.log.show")
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let ui = state(this);
                        ui.log_expanded = !ui.log_expanded;
                        cx.notify();
                    })),
            )
            .child(
                crate::controls::button("settings-conn-log-folder")
                    .ghost()
                    .small()
                    .label(t("settings.connectivityCheck.log.openFolder"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        state(this).open_ice_log_folder();
                        cx.notify();
                    })),
            );
    }

    let head = div()
        .flex()
        .when(layout.compact, |head| head.items_center())
        .when(!layout.compact, |head| head.items_start())
        .gap(colors.space(3))
        .child(
            div()
                .id(("settings-conn-mark", ix))
                .role(Role::Image)
                .aria_label(outcome_label(step.outcome))
                .flex_none()
                .w(px(20.))
                .h(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .text_color(mark_color)
                .child(icon(outcome_icon(step.outcome)).size(px(15.))),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .when(layout.compact, |copy| {
                    copy.flex_wrap()
                        .items_center()
                        .gap_x(colors.space(2))
                        .gap_y(px(2.))
                })
                .when(!layout.compact, |copy| copy.flex_col().gap(px(2.)))
                .child(
                    div()
                        .text_size(if phrased.is_address { px(12.) } else { px(13.) })
                        .font_weight(if phrased.is_address {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::SEMIBOLD
                        })
                        .text_color(colors.text)
                        .child(phrased.title),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(phrased.detail),
                ),
        )
        .child(actions);

    let mut row = div()
        .flex()
        .flex_col()
        .gap(colors.space(2))
        .px(colors.space(4))
        .py(if layout.compact {
            px(5.)
        } else {
            colors.space(2)
        })
        .when(ix > 0, |d| d.border_t_1().border_color(colors.border))
        .child(head);

    if show_path_toggle && path_open {
        if let Some(full_path) = phrased.full_path {
            row = row.child(
                div()
                    .ml(px(32.))
                    .p(colors.space(2))
                    .bg(colors.surface_raised)
                    .border_1()
                    .border_color(colors.border)
                    .rounded(colors.radius("sm"))
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(full_path),
            );
        }
    }

    if let CheckFinding::AdapterLog {
        file_name,
        tail,
        truncated,
        ..
    } = &step.finding
    {
        if ui.log_expanded {
            let tail_copy = tail.clone();
            row = row.child(
                div()
                    .ml(px(32.))
                    .flex()
                    .flex_col()
                    .gap(colors.space(2))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(colors.space(2))
                            .child(if *truncated {
                                div()
                                    .text_size(px(12.))
                                    .text_color(colors.muted)
                                    .child(t("settings.connectivityCheck.log.truncated"))
                            } else {
                                div()
                            })
                            .child(
                                crate::controls::button("settings-conn-log-copy")
                                    .ghost()
                                    .small()
                                    .label(t("settings.connectivityCheck.log.copy"))
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            tail_copy.clone(),
                                        ));
                                    }),
                            ),
                    )
                    .child(crate::scrollbars::panel(
                        div()
                            .id("settings-conn-log-text")
                            .aria_label(t_args(
                                "settings.connectivityCheck.log.contents",
                                &[("file", file_name)],
                            ))
                            .max_h(px(240.))
                            .overflow_y_scroll()
                            .p(colors.space(3))
                            .bg(colors.surface_raised)
                            .border_1()
                            .border_color(colors.border)
                            .rounded(colors.radius("sm"))
                            .text_size(px(11.))
                            .text_color(colors.text)
                            .child(tail.clone()),
                        None,
                    )),
            );
        }
        if let Some(reason) = &ui.ice_folder_error {
            let weak = cx.entity().downgrade();
            let retry_cb: NoticeAction = Rc::new(move |_, cx| {
                let _ = weak.update(cx, |this, cx| {
                    state(this).open_ice_log_folder();
                    cx.notify();
                });
            });
            row = row.child(div().ml(px(32.)).child(status_notice(
                "settings-conn-log-error",
                NoticeTone::Error,
                plain_error(reason),
                Some((t("common.retry"), retry_cb)),
            )));
        }
    }

    row
}

fn render_live_relay(relay: &RelayStatus, colors: &Tokens) -> Div {
    match relay {
        RelayStatus::Idle => setting_block(colors).child(
            div()
                .text_size(px(13.))
                .text_color(colors.muted)
                .child(t("settings.liveRelay.asking")),
        ),
        RelayStatus::Unsupported { .. } => setting_block(colors).child(
            div()
                .text_size(px(13.))
                .text_color(colors.muted)
                .child(t("settings.liveRelay.unsupported")),
        ),
        RelayStatus::Unavailable { reason } => setting_block(colors).child(
            div()
                .id("settings-live-relay-unavailable")
                .role(Role::Alert)
                .text_size(px(13.))
                .text_color(colors.color("error-text"))
                .child(t_args(
                    "settings.liveRelay.unavailable",
                    &[("reason", reason)],
                )),
        ),
        RelayStatus::Live { snapshot } => {
            let version = if snapshot.adapter_version.is_empty() {
                t("common.unknown")
            } else {
                snapshot.adapter_version.clone()
            };
            let state = if snapshot.game_state.is_empty() {
                t("common.unknown")
            } else {
                snapshot.game_state.clone()
            };
            let mut block = setting_block(colors).child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(t_args(
                        "settings.liveRelay.summary",
                        &[("version", &version), ("state", &state)],
                    )),
            );

            if snapshot.peers.is_empty() {
                block = block.child(
                    div()
                        .text_size(px(13.))
                        .text_color(colors.muted)
                        .child(t("settings.liveRelay.noPeers")),
                );
            } else {
                let header = div()
                    .flex()
                    .items_center()
                    .py(px(6.))
                    .border_b_1()
                    .border_color(colors.border)
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.muted)
                    .child(div().flex_1().child(t("settings.liveRelay.player")))
                    .child(div().w(px(180.)).child(t("settings.liveRelay.state")))
                    .child(div().w(px(180.)).child(t("settings.liveRelay.route")));

                let mut table = div().flex().flex_col().child(header);
                let last = snapshot.peers.len().saturating_sub(1);
                for (ix, peer) in snapshot.peers.iter().enumerate() {
                    let player_name = if peer.login.is_empty() {
                        let id_s = peer.player_id.to_string();
                        t_args("settings.liveRelay.unknownPlayer", &[("id", &id_s)])
                    } else {
                        peer.login.clone()
                    };
                    let dot_color = if peer.connected {
                        colors.ok
                    } else {
                        colors.warn
                    };
                    table = table.child(
                        div()
                            .flex()
                            .items_center()
                            .py(px(8.))
                            .when(ix < last, |d| d.border_b_1().border_color(colors.border))
                            .text_size(px(13.))
                            .text_color(colors.text)
                            .child(div().flex_1().min_w_0().truncate().child(player_name))
                            .child(
                                div()
                                    .w(px(180.))
                                    .flex()
                                    .items_center()
                                    .gap(colors.space(2))
                                    .child(div().size(px(8.)).rounded_full().bg(dot_color))
                                    .child(peer_state_label(&peer.state)),
                            )
                            .child(div().w(px(180.)).child(peer_route_label(peer))),
                    );
                }
                block = block.child(table);
            }
            block
        }
    }
}

fn open_ice_log_dir() -> Result<(), String> {
    let dir = faf_app::infra::ice_java::log_directory();
    open_folder_in_file_manager(&dir, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n;
    use std::prelude::rust_2021::test;

    #[test]
    fn phrases_connectivity_findings_in_english() {
        let _guard = i18n::lock_language();
        i18n::set_language("en");

        let sel = phrase_finding(
            &CheckFinding::AdapterSelection {
                join: IceAdapter::Dynamic,
                host: IceAdapter::Java,
                forced: None,
            },
            true,
        );
        assert_eq!(sel.title, "Selected adapter");
        assert!(sel.detail.contains("Dynamic"));
        assert!(sel.detail.contains("Java"));

        let srv = phrase_finding(
            &CheckFinding::ServerReachable {
                url: "stun:eu.relay.example.org".into(),
                transport: IceTransport::Udp,
                round_trip_ms: 23,
                public_address: Some("203.0.113.7:51234".into()),
            },
            true,
        );
        assert!(srv.is_address);
        assert_eq!(srv.title, "stun:eu.relay.example.org");
        assert!(srv.detail.contains("23 ms"));
        assert!(srv.detail.contains("203.0.113.7:51234"));

        let timeout = phrase_finding(
            &CheckFinding::ServerUnreachable {
                url: "turn:us.relay.example.org?transport=tcp".into(),
                transport: IceTransport::Tcp,
                failure: ProbeFailure::Timeout { waited_ms: 3000 },
            },
            true,
        );
        assert!(timeout.detail.contains("TCP"));
        assert!(timeout.detail.contains('3'));
    }
}
