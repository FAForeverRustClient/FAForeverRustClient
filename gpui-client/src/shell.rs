//! The application shell: one persistent navigation rail and one workspace,
//! driven by `AppState::nav` (AGENTS.md, UI design language). Signed out, the
//! workspace is the sign-in view.
//!
//! Also keeps the active palette in step with `settings.theme` and redraws the
//! window when the interface language changes.

use crate::menu::AccessibleMenu;
use gpui_kit::component::scroll::ScrollableElement;
use std::collections::HashMap;

use faf_domain::state::settings::{
    AppearancePreferencesPatch, NavigationPreferences, MAX_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH,
    SIDEBAR_RAIL_BELOW,
};
use faf_domain::state::{
    session::ConnectionStatus, AppState, AuthCommand, AuthMode, AuthStatus, LobbyStatus,
    MatchmakingState, NavCommand, SettingsCommand, SocialCommand, Tab, Theme, UiDensity,
};
use gpui_kit::accesskit::{AriaCurrent, Live};
use gpui_kit::base::actions::Cancel;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::component::WindowExt;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{CommandDeliveryFailed, Core, Slice, StartupChanged, StateChanged};
use crate::i18n::{self, t, t_args, t_count, ActiveLanguage};
use crate::install_banner::InstallBanner;
use crate::nav_history::{self, NavHistory, Place, Step};
use crate::notifications::NotificationCenter;
use crate::theme::{icon, tokens, Tokens};
use crate::views::leaderboard::player_card;
use crate::views::login::LoginView;

/// How many dialogs and panels a step back or forward closes at most.
const MAX_LAYERS: usize = 8;
/// Below this window width the rail drops to icons whatever the saved width,
/// as the web client's `@media (max-width: 900px)` rules.
const NARROW_WINDOW: f32 = 900.0;
/// The rail's width in that case, `grid-template-columns: 64px` there.
const NARROW_RAIL: f32 = 64.0;
/// One arrow key press on the sidebar divider, as `handleSidebarKeyDown`.
const RESIZE_STEP: f32 = 8.0;
/// The FAF wordmark, painted in `--color-brand-mark` like `BrandMark.tsx`.
const BRAND_MARK: &[u8] = include_bytes!("../../ui/public/assets/faflogo.svg");

fn clamp_sidebar_width(width: f32) -> f32 {
    width.clamp(f32::from(MIN_SIDEBAR_WIDTH), f32::from(MAX_SIDEBAR_WIDTH))
}

/// The rail's width in each window as the shell last drew it, for views that
/// size themselves to the workspace beside it.
#[derive(Default)]
struct RailWidths(HashMap<WindowId, f32>);

impl Global for RailWidths {}

/// The navigation rail's width in this window: what the shell last drew,
/// following the saved and dragged sidebar width, or before its first frame
/// the default layout (64 px at 900 px and below, the default width above).
pub fn rail_width(window: &Window, cx: &App) -> f32 {
    cx.try_global::<RailWidths>()
        .and_then(|widths| widths.0.get(&window.window_handle().window_id()))
        .copied()
        .unwrap_or_else(|| {
            if f32::from(window.viewport_size().width) <= NARROW_WINDOW {
                NARROW_RAIL
            } else {
                clamp_sidebar_width(f32::from(
                    faf_domain::state::settings::AppearancePreferences::default().sidebar_width,
                ))
            }
        })
}

/// Records the rail's width for [`rail_width`], only when it changed.
fn record_rail_width(width: f32, window: &Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let known = cx
        .try_global::<RailWidths>()
        .and_then(|widths| widths.0.get(&id))
        .copied();
    if known != Some(width) {
        cx.default_global::<RailWidths>().0.insert(id, width);
    }
}

/// What the profile line says about the lobby connection, as `presence` in
/// `AppShell.tsx`: green only when the lobby is connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Presence {
    Offline,
    Connecting,
    Online,
}

/// Everything the profile button at the foot of the rail shows, kept so the
/// shell redraws only when it changes, not on every lobby or social tick.
#[derive(Debug, Clone, PartialEq, Default)]
struct ProfileLine {
    player: Option<(i32, String)>,
    mode: AuthMode,
    presence: Option<Presence>,
    avatar_url: String,
    avatar_tooltip: String,
    /// The own name's colour from Settings, Chat: one set for this player,
    /// else the own-name colour, as `PlayerName` resolves it.
    name_color: Option<String>,
    /// Settings, Chat, "Colour names", for a name with no colour set.
    colored_names: bool,
}

impl ProfileLine {
    fn presence(state: &AppState) -> Presence {
        if state.auth.mode == AuthMode::Offline || state.lobby.status == LobbyStatus::Disconnected {
            Presence::Offline
        } else if state.lobby.status == LobbyStatus::Connecting {
            Presence::Connecting
        } else {
            Presence::Online
        }
    }

    fn from_state(state: &AppState, directory: &crate::directory::Directory) -> Self {
        let auth = &state.auth;
        let presence = Self::presence(state);
        let player = auth.player.as_ref().map(|p| (p.id, p.name.clone()));
        let own = player.as_ref().and_then(|(id, name)| {
            directory.player(&state.social.players, *id).or_else(|| {
                state
                    .social
                    .players
                    .iter()
                    .find(|profile| profile.login.eq_ignore_ascii_case(name))
            })
        });
        let names = &state.settings.chat.name_colors;
        let name_color = player.as_ref().and_then(|(_, name)| {
            names
                .players
                .iter()
                .find(|(login, _)| login.eq_ignore_ascii_case(name))
                .map(|(_, color)| color.clone())
                .filter(|color| !color.is_empty())
                .or_else(|| Some(names.self_color.clone()).filter(|color| !color.is_empty()))
        });
        Self {
            name_color,
            colored_names: state.settings.chat.colored_names,
            player,
            mode: auth.mode,
            presence: Some(presence),
            avatar_url: own.map(|p| p.avatar_url.clone()).unwrap_or_default(),
            avatar_tooltip: own.map(|p| p.avatar_tooltip.clone()).unwrap_or_default(),
        }
    }

    fn matches_state(&self, state: &AppState, directory: &crate::directory::Directory) -> bool {
        let auth = &state.auth;
        if self.mode != auth.mode
            || self.presence != Some(Self::presence(state))
            || self.colored_names != state.settings.chat.colored_names
        {
            return false;
        }
        let player_matches = match (&self.player, &auth.player) {
            (Some((id, name)), Some(p)) => *id == p.id && name == &p.name,
            (None, None) => true,
            _ => false,
        };
        if !player_matches {
            return false;
        }
        let own = auth.player.as_ref().and_then(|p| {
            directory.player(&state.social.players, p.id).or_else(|| {
                state
                    .social
                    .players
                    .iter()
                    .find(|profile| profile.login.eq_ignore_ascii_case(&p.name))
            })
        });
        let avatar_url = own.map_or("", |p| p.avatar_url.as_str());
        let avatar_tooltip = own.map_or("", |p| p.avatar_tooltip.as_str());
        if self.avatar_url != avatar_url || self.avatar_tooltip != avatar_tooltip {
            return false;
        }
        let names = &state.settings.chat.name_colors;
        let name_color = auth.player.as_ref().and_then(|p| {
            names
                .players
                .iter()
                .find(|(login, _)| login.eq_ignore_ascii_case(&p.name))
                .map(|(_, color)| color.as_str())
                .filter(|color| !color.is_empty())
                .or_else(|| Some(names.self_color.as_str()).filter(|color| !color.is_empty()))
        });
        self.name_color.as_deref() == name_color
    }

    fn presence_label(&self) -> String {
        t(match self.presence.unwrap_or(Presence::Offline) {
            Presence::Offline => "shell.sidebar.offline",
            Presence::Connecting => "shell.sidebar.connecting",
            Presence::Online => "shell.sidebar.online",
        })
    }
}

/// The rail's order, as `TAB_ORDER` in `ui/src/features/nav/tabs.tsx`.
const TAB_ORDER: [Tab; 14] = [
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
    Tab::Changelog,
    Tab::Units,
    Tab::Links,
    Tab::Settings,
];

/// The keyboard focus ring around a rail entry: `outline: 2px solid
/// var(--color-text); outline-offset: 2px` in `ui/src/features/nav/nav.css`.
const RING_WIDTH: f32 = 2.0;
const RING_OFFSET: f32 = 2.0;

/// The tab's id as the web client and the translation keys spell it.
pub fn tab_key(tab: Tab) -> &'static str {
    match tab {
        Tab::News => "news",
        Tab::Chat => "chat",
        Tab::Play => "play",
        Tab::Replays => "replays",
        Tab::Maps => "maps",
        Tab::Mods => "mods",
        Tab::Leaderboard => "leaderboard",
        Tab::Tournaments => "tournaments",
        Tab::Events => "events",
        Tab::Training => "training",
        Tab::Changelog => "changelog",
        Tab::Units => "units",
        Tab::Links => "links",
        Tab::Settings => "settings",
    }
}

/// The tab's id as an owned string.
pub fn tab_id(tab: Tab) -> String {
    tab_key(tab).to_string()
}

/// The tab's icon name from `ui/src/design-system/Icon.tsx`, matching
/// `TABS[id].icon` in `ui/src/features/nav/tabs.tsx`.
fn tab_icon(tab: Tab) -> &'static str {
    match tab {
        Tab::News => "news",
        Tab::Chat => "chat",
        Tab::Play => "play",
        Tab::Replays => "replays",
        Tab::Maps => "maps",
        Tab::Mods => "mods",
        Tab::Leaderboard => "leaderboard",
        Tab::Tournaments => "trophy",
        Tab::Events => "calendar",
        Tab::Training => "book",
        Tab::Changelog => "changelog",
        Tab::Units => "units",
        Tab::Links => "external",
        Tab::Settings => "settings",
    }
}

fn tab_label(tab: Tab) -> SharedString {
    i18n::label(tab_label_key(tab))
}

fn tab_label_key(tab: Tab) -> &'static str {
    match tab {
        Tab::News => "nav.tab.news.label",
        Tab::Chat => "nav.tab.chat.label",
        Tab::Play => "nav.tab.play.label",
        Tab::Replays => "nav.tab.replays.label",
        Tab::Maps => "nav.tab.maps.label",
        Tab::Mods => "nav.tab.mods.label",
        Tab::Leaderboard => "nav.tab.leaderboard.label",
        Tab::Tournaments => "nav.tab.tournaments.label",
        Tab::Events => "nav.tab.events.label",
        Tab::Training => "nav.tab.training.label",
        Tab::Changelog => "nav.tab.changelog.label",
        Tab::Units => "nav.tab.units.label",
        Tab::Links => "nav.tab.links.label",
        Tab::Settings => "nav.tab.settings.label",
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PlayBadge {
    Searching,
    MatchFound,
}

fn play_badge(matchmaking: &MatchmakingState) -> Option<PlayBadge> {
    match matchmaking {
        MatchmakingState::MatchFound { .. } => Some(PlayBadge::MatchFound),
        MatchmakingState::Preparing { .. }
        | MatchmakingState::Searching { .. }
        | MatchmakingState::Launching { .. } => Some(PlayBadge::Searching),
        MatchmakingState::Idle | MatchmakingState::Cancelled { .. } => None,
    }
}

#[derive(Default, PartialEq, Eq)]
struct RailBadges {
    mentions: i64,
    play: Option<PlayBadge>,
}

impl RailBadges {
    fn for_tab(&self, tab: Tab) -> Option<(String, bool)> {
        match tab {
            Tab::Chat if self.mentions > 0 => {
                Some((t_count("nav.badge.mentions", self.mentions), false))
            }
            Tab::Play => self.play.map(|badge| match badge {
                PlayBadge::Searching => (t("nav.badge.searching"), false),
                PlayBadge::MatchFound => (t("nav.badge.matchFound"), true),
            }),
            _ => None,
        }
    }
}

pub struct Shell {
    core: Entity<Core>,
    active: Tab,
    signed_in: bool,
    ready: bool,
    command_error: Option<String>,
    badges: RailBadges,
    theme: Theme,
    density: UiDensity,
    reduce_motion: bool,
    background_name: String,
    background_path: Option<std::path::PathBuf>,
    background_dim: u8,
    /// Each tab's view, built on its first visit by `views::build` and held
    /// in its cached frame, keyed by tab id.
    views: HashMap<&'static str, Entity<TabFrame>>,
    login: Entity<LoginView>,
    /// The status bar along the bottom (`status_bar.rs`), shown once signed in.
    status_bar: Entity<crate::status_bar::StatusBar>,
    /// The panel F9 opens (`dev/inspector.rs`).
    #[cfg(debug_assertions)]
    inspector: Entity<crate::dev::Inspector>,
    /// The update notice at the foot of the rail, with the required-update
    /// gate and What's new it opens (`updates.rs`).
    updates: Entity<crate::updates::Updates>,
    /// The notification center, timed toasts, and desktop popup delivery.
    notifications: Entity<NotificationCenter>,
    /// Window-level join preparation and launch progress dialog.
    pub(crate) join_progress: Entity<crate::views::play::join_progress::JoinProgressDialog>,
    /// Window-level player moderation report dialog and minimized dock.
    pub(crate) reporting: Entity<crate::reporting::ReportingModal>,
    /// Window-level friends and foes management dialog.
    pub(crate) contacts: Entity<crate::views::contacts::ContactsDialog>,
    /// The replay start progress overlay (`ReplayStartDialog.tsx`).
    replay_start: Entity<crate::views::replays::starting::ReplayStartDialog>,
    /// The missing-install banner at the top of the workspace.
    install_banner: Entity<InstallBanner>,
    /// The one-time warning about a vault the game cannot read.
    _vault_location: Entity<crate::vault_location::VaultLocation>,
    /// The profile button at the foot of the rail.
    profile: ProfileLine,
    /// The rail's width, from `settings.appearance.sidebar_width` and while
    /// the divider is dragged.
    sidebar_width: f32,
    /// The pointer's x and the width when a drag on the divider started.
    resize_drag: Option<(Pixels, f32)>,
    /// The divider between rail and workspace, resizable from the keyboard.
    resizer_focus: FocusHandle,
    /// The profile button, so it can draw its keyboard focus ring.
    profile_focus: FocusHandle,
    /// One handle per rail entry, in `TAB_ORDER`, so an entry keeps its focus
    /// across renders and the shell can draw its focus ring.
    rail_focus: Vec<FocusHandle>,
    hover_load: Option<(Tab, Task<()>)>,
    switch_started: Option<Switch>,
    /// Deferred pointer focus transfer to the workspace so clicking a rail
    /// entry does not schedule a redundant frame on the old tab before
    /// `NavEvent::TabSelected` arrives.
    pending_pointer_focus: bool,
    /// The workspace, focusable from code only and never a Tab stop. A tab
    /// chosen with the pointer hands focus here, as the web client's
    /// `TabBarProps.onPointerSelect`: a clicked entry that kept the focus
    /// would show its keyboard ring on the next key press.
    workspace_focus: FocusHandle,
    _subscription: Subscription,
    _startup_subscription: Subscription,
    _delivery_subscription: Subscription,
    _activation_subscription: Subscription,
    _notifications_observation: Subscription,
    _join_progress_observation: Subscription,
    _reporting_observation: Subscription,
    _contacts_observation: Subscription,
    _replay_start_observation: Subscription,
    _language_task: Task<()>,
    /// Closing the dialogs and panels in the way of a step back or forward.
    uncovering: Option<Task<()>>,
    /// Back and forward through the places shown (`nav_history.rs`).
    /// The window the shell is in; keystrokes arrive from every window.
    window: WindowId,
    history: NavHistory,
    navigation: NavigationPreferences,
    /// Where the right button went down, while it may become a gesture.
    gesture_start: Option<Point<Pixels>>,
    _navigation_keys: Subscription,
}

impl Shell {
    pub fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        i18n::init_language();
        cx.set_global(ActiveLanguage(i18n::language()));

        let mut language_rx = i18n::subscribe();
        let language_task = cx.spawn(async move |this, cx| {
            while language_rx.changed().await.is_ok() {
                let language = *language_rx.borrow_and_update();
                if this
                    .update(cx, |_, cx| {
                        cx.set_global(ActiveLanguage(language));
                        cx.refresh_windows();
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        });

        let login = cx.new(|cx| LoginView::new(core.clone(), cx));
        let status_bar = cx.new(|cx| crate::status_bar::StatusBar::new(core.clone(), cx));
        let updates = cx.new(|cx| crate::updates::Updates::new(core.clone(), window, cx));
        let notifications = cx.new(|cx| NotificationCenter::new(core.clone(), window, cx));
        let notifications_observation = cx.observe(&notifications, |_, _, cx| cx.notify());
        let join_progress = cx.new(|cx| {
            crate::views::play::join_progress::JoinProgressDialog::new(core.clone(), window, cx)
        });
        let join_progress_observation = cx.observe(&join_progress, |_, _, cx| cx.notify());
        let reporting =
            cx.new(|cx| crate::reporting::ReportingModal::new(core.clone(), window, cx));
        let reporting_observation = cx.observe(&reporting, |_, _, cx| cx.notify());
        let contacts =
            cx.new(|cx| crate::views::contacts::ContactsDialog::new(core.clone(), window, cx));
        let contacts_observation = cx.observe(&contacts, |_, _, cx| cx.notify());
        let replay_start =
            cx.new(|cx| crate::views::replays::starting::ReplayStartDialog::new(core.clone(), cx));
        let replay_start_observation = cx.observe(&replay_start, |_, _, cx| cx.notify());
        let install_banner = cx.new(|cx| InstallBanner::new(core.clone(), cx));
        let vault_location =
            cx.new(|cx| crate::vault_location::VaultLocation::new(&core, window, cx));
        let subscription = cx.subscribe_in(
            &core,
            window,
            |this, _, event: &StateChanged, window, cx| {
                if event.touches(Slice::Nav)
                    || event.touches(Slice::Auth)
                    || event.touches(Slice::Settings)
                    || event.touches(Slice::Session)
                {
                    this.refresh(window, cx);
                }
                if event.touches(Slice::Auth)
                    || event.touches(Slice::Settings)
                    || event.touches(Slice::Social)
                {
                    this.refresh_profile(cx);
                } else if event.touches(Slice::Lobby) {
                    let presence = this.core.read(cx).read(ProfileLine::presence);
                    if this.profile.presence != Some(presence) {
                        this.profile.presence = Some(presence);
                        cx.notify();
                    }
                }
                if event.touches(Slice::Chat) || event.touches(Slice::Lobby) {
                    this.refresh_badges(cx);
                }
                if event.touches(Slice::Settings) {
                    this.sync_first_weekday(cx);
                }
            },
        );
        let startup_subscription = cx.subscribe(&core, |_, _, _: &StartupChanged, cx| cx.notify());
        let delivery_subscription =
            cx.subscribe(&core, |shell, _, event: &CommandDeliveryFailed, cx| {
                shell.command_error = Some(event.0.clone());
                cx.notify();
            });
        let activation_subscription = cx.observe_window_activation(window, |_, window, cx| {
            if !window.is_window_active() {
                if crate::exit::is_window_minimized(window) {
                    crate::http::pictures::trim_cold(cx);
                    crate::views::play::trim_local_previews(cx, true);
                } else {
                    crate::http::pictures::trim_background(cx);
                    crate::views::play::trim_local_previews(cx, false);
                }
            }
        });
        // After everything else has passed on a key: an open menu, dialog or
        // field takes Escape first.
        let navigation_keys = cx.observe_keystrokes(Self::navigation_key);
        let history = NavHistory::new(core.read(cx).read(|state| Place::of(&state.nav)));
        #[cfg(debug_assertions)]
        let inspected = core.clone();
        let mut shell = Self {
            core,
            active: Tab::default(),
            signed_in: false,
            ready: false,
            command_error: None,
            badges: RailBadges::default(),
            // Matches the startup palette, including any saved custom colors.
            theme: Theme::ForgeDark,
            density: UiDensity::Comfortable,
            reduce_motion: false,
            background_name: String::new(),
            background_path: None,
            background_dim: 0,
            views: HashMap::new(),
            login,
            status_bar,
            #[cfg(debug_assertions)]
            inspector: cx.new(|cx| crate::dev::Inspector::new(inspected, window, cx)),
            updates,
            notifications,
            join_progress,
            reporting,
            contacts,
            replay_start,
            install_banner,
            _vault_location: vault_location,
            profile: ProfileLine::default(),
            sidebar_width: clamp_sidebar_width(f32::from(
                faf_domain::state::settings::AppearancePreferences::default().sidebar_width,
            )),
            resize_drag: None,
            resizer_focus: cx.focus_handle(),
            profile_focus: cx.focus_handle(),
            rail_focus: TAB_ORDER.iter().map(|_| cx.focus_handle()).collect(),
            hover_load: None,
            switch_started: None,
            pending_pointer_focus: false,
            workspace_focus: cx.focus_handle(),
            _subscription: subscription,
            _startup_subscription: startup_subscription,
            _delivery_subscription: delivery_subscription,
            _activation_subscription: activation_subscription,
            _notifications_observation: notifications_observation,
            _join_progress_observation: join_progress_observation,
            _reporting_observation: reporting_observation,
            _contacts_observation: contacts_observation,
            _replay_start_observation: replay_start_observation,
            _language_task: language_task,
            window: window.window_handle().window_id(),
            uncovering: None,
            history,
            navigation: NavigationPreferences::default(),
            gesture_start: None,
            _navigation_keys: navigation_keys,
        };
        shell.refresh(window, cx);
        shell.refresh_profile(cx);
        shell.refresh_badges(cx);
        shell.sync_first_weekday(cx);
        shell
    }

    /// Hands the Events week start to every date field's calendar.
    fn sync_first_weekday(&self, cx: &mut Context<Self>) {
        let start = self
            .core
            .read(cx)
            .read(|state| state.settings.events.week_start);
        let first = crate::views::date_input::FirstWeekday(start);
        if cx.try_global::<crate::views::date_input::FirstWeekday>() != Some(&first) {
            cx.set_global(first);
        }
    }

    fn refresh_badges(&mut self, cx: &mut Context<Self>) {
        let next = self.core.read(cx).read(|state| RailBadges {
            mentions: state
                .chat
                .channels
                .iter()
                .map(|channel| i64::from(channel.unread_mentions))
                .sum(),
            play: play_badge(&state.lobby.matchmaking),
        });
        if self.badges != next {
            self.badges = next;
            cx.notify();
        }
    }

    fn render_startup(&self, tokens: &Tokens, cx: &mut Context<Self>) -> Div {
        let error = self.core.read(cx).startup_error().map(str::to_owned);
        let failed = error.is_some();
        let title = t(if failed {
            "shell.startup.failedTitle"
        } else {
            "shell.startup.title"
        });
        let body = error.unwrap_or_else(|| t("shell.startup.loading"));
        div()
            .flex()
            .size_full()
            .items_center()
            .justify_center()
            .bg(tokens.bg)
            .text_color(tokens.text)
            .child(
                div()
                    .id("shell-startup")
                    .role(if failed { Role::Alert } else { Role::Status })
                    .aria_label(format!("{title}. {body}"))
                    .a11y_synthetic_children(move |builder| {
                        builder.parent_node().set_live(if failed {
                            Live::Assertive
                        } else {
                            Live::Polite
                        });
                    })
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(tokens.space(4))
                    .p(px(24.0))
                    .border_1()
                    .border_color(tokens.border)
                    .rounded(tokens.radius("lg"))
                    .bg(tokens.surface)
                    .child(
                        gpui_kit::component::Icon::default()
                            .data(BRAND_MARK)
                            .w(px(68.))
                            .h(px(36.))
                            .text_color(tokens.color("brand-mark")),
                    )
                    .child(
                        div()
                            .text_size(tokens.font_size + px(4.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .max_w(px(400.))
                            .text_center()
                            .text_size(tokens.font_size)
                            .text_color(tokens.muted)
                            .child(body),
                    )
                    .when(failed, |card| {
                        use gpui_kit::component::button::ButtonVariants;
                        card.child(
                            crate::controls::button("shell-startup-retry")
                                .primary()
                                .label(t("shell.startup.retry"))
                                .on_click(cx.listener(|shell, _, _, cx| {
                                    shell.core.update(cx, Core::retry_startup)
                                })),
                        )
                    }),
            )
    }

    fn render_command_error(&self, tokens: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let message = self.command_error.as_ref()?;
        let title = t("shell.commandError.title");
        Some(
            div()
                .id("shell-command-error")
                .role(Role::Alert)
                .aria_label(format!("{title}. {message}"))
                .a11y_synthetic_children(|builder| {
                    builder.parent_node().set_live(Live::Assertive);
                })
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .gap(tokens.space(3))
                .p(tokens.space(3))
                .border_b_1()
                .border_color(tokens.error)
                .bg(tokens.surface)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens.color("error-text"))
                                .child(title),
                        )
                        .child(message.clone()),
                )
                .child(
                    crate::controls::button("shell-command-error-dismiss")
                        .label(t("shell.commandError.dismiss"))
                        .on_click(cx.listener(|shell, _, _, cx| {
                            shell.command_error = None;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }

    fn refresh_profile(&mut self, cx: &mut Context<Self>) {
        let core = self.core.read(cx);
        let next = core.read(|state| {
            if self.profile.matches_state(state, &core.directory) {
                None
            } else {
                Some(ProfileLine::from_state(state, &core.directory))
            }
        });
        if let Some(profile) = next {
            self.profile = profile;
            cx.notify();
        }
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready
            && self
                .core
                .read(cx)
                .read(|state| state.session.status == ConnectionStatus::Connected)
        {
            self.ready = true;
            cx.notify();
        }
        let (
            active,
            signed_in,
            theme,
            density,
            reduce_motion,
            use_24_hour,
            sidebar_width,
            background,
            dim,
        ) = self.core.read(cx).read(|state| {
            (
                state.nav.active_tab,
                state.auth.status == AuthStatus::LoggedIn,
                state.settings.theme,
                state.settings.appearance.density,
                state.settings.appearance.reduce_motion,
                state.settings.chat.use_24_hour_time,
                state.settings.appearance.sidebar_width,
                state.settings.appearance.background_image.clone(),
                state.settings.appearance.background_dim,
            )
        });
        let (place, navigation) = self.core.read(cx).read(|state| {
            (
                Place::of(&state.nav),
                state.settings.general.navigation.clone(),
            )
        });
        self.history.visit(place);
        self.navigation = navigation;
        // Changed in Settings rather than by dragging; a drag in progress wins.
        let sidebar_width = clamp_sidebar_width(f32::from(sidebar_width));
        if self.resize_drag.is_none() && sidebar_width != self.sidebar_width {
            self.sidebar_width = sidebar_width;
            cx.notify();
        }
        // Every time of day the client prints follows this one switch.
        if crate::datetime::set_use_24_hour(use_24_hour) {
            cx.refresh_windows();
        }
        let wallpaper_changed = self.background_name != background || self.background_dim != dim;
        if self.background_name != background {
            if let Some(path) = self.background_path.take() {
                ImageSource::from(path).remove_asset(cx);
            }
            self.background_path = faf_app::infra::backgrounds::background_path(&background).ok();
            self.background_name = background;
        }
        self.background_dim = dim;
        let view_changed = self.signed_in != signed_in || self.active != active;
        let appearance_changed =
            self.theme != theme || self.density != density || self.reduce_motion != reduce_motion;
        if view_changed {
            self.hover_load = None;
            if self.active != active && signed_in && self.signed_in {
                let mut switch = self
                    .switch_started
                    .take()
                    .filter(|s| s.tab == active)
                    .unwrap_or_else(|| Switch::new(active));
                switch.activated = switch.start.elapsed();
                self.switch_started = Some(switch);
            } else {
                self.switch_started = None;
            }
        }
        self.active = active;
        self.signed_in = signed_in;
        if appearance_changed {
            self.theme = theme;
            self.density = density;
            self.reduce_motion = reduce_motion;
            crate::theme::custom::palette(theme, cx)
                .with_density(density)
                .with_reduce_motion(reduce_motion)
                .install(cx);
        }
        // When the workspace swaps out a mounted view (such as LoginView after
        // signing in with the keyboard, or ChatView on a backend tab switch),
        // an entity-retained focus handle in the old view stays focused even
        // though it is no longer in the dispatch tree, stranding Tab. Hand
        // focus to the mounted workspace container unless the rail owns focus.
        if view_changed {
            let pointer_focus = std::mem::take(&mut self.pending_pointer_focus);
            if pointer_focus
                || (window.focused(cx).is_some()
                    && !self.rail_focus.iter().any(|h| h.is_focused(window)))
            {
                self.workspace_focus.focus(window, cx);
            }
        }
        if view_changed || appearance_changed || wallpaper_changed {
            cx.notify();
        }
    }

    /// Go one step, closing whatever covers the tab first (#911), as Escape
    /// would: a dialog that Escape must not close stays, and so does the tab
    /// below it. One layer at a time, since the next gets the key only once
    /// it has been drawn on top.
    fn uncover_and_step(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        if !self.signed_in || !self.covered(window, cx) {
            return self.step(step, cx);
        }
        self.uncovering = Some(cx.spawn_in(window, async move |shell, cx| {
            for _ in 0..MAX_LAYERS {
                let pressed = cx.update(|window, cx| {
                    window.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
                });
                if pressed.is_err() {
                    return;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(50))
                    .await;
                let clear = shell.update_in(cx, |shell, window, cx| {
                    let clear = !shell.covered(window, cx);
                    if clear {
                        shell.step(step, cx);
                    }
                    clear
                });
                if clear.unwrap_or(true) {
                    return;
                }
            }
        }));
    }

    /// Goes one place back or forward, if there is one.
    fn step(&mut self, step: Step, cx: &App) {
        let Some(place) = self.history.step(step).filter(|_| self.signed_in) else {
            return;
        };
        for command in place.commands() {
            self.core.read(cx).dispatch(command);
        }
    }

    /// Whether a dialog or panel covers the tab, so that the back key and the
    /// mouse belong to it.
    fn covered(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        window.has_active_dialog(cx)
            || self.notifications.read(cx).is_open()
            || self.join_progress.read(cx).is_visible()
            || self.reporting.read(cx).is_modal_open()
            || self.contacts.read(cx).is_open()
            || self.replay_start.read(cx).is_visible()
    }

    fn navigation_key(
        &mut self,
        event: &KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.action.is_some()
            || !self.signed_in
            || window.window_handle().window_id() != self.window
        {
            return;
        }
        let key = &event.keystroke;
        if self.navigation.cycle_tabs {
            if let Some(step) = nav_history::tab_step(key) {
                if let Some(tab) = nav_history::cycle_tab(&TAB_ORDER, self.active, step) {
                    self.core.read(cx).dispatch(NavCommand::Select { tab });
                }
                return;
            }
        }
        // A field where the key already means something.
        if event
            .context_stack
            .iter()
            .any(|context| context.contains("Input"))
        {
            return;
        }
        if let Some(step) = nav_history::arrow_step(key) {
            self.uncover_and_step(step, window, cx);
        } else if nav_history::is_back_key(key, self.navigation.back_key)
            && !self.covered(window, cx)
        {
            self.step(Step::Back, cx);
        }
    }

    /// The mouse's side buttons and the right-button drag. Listened to ahead
    /// of the elements and wherever the pointer is: a menu opened by the
    /// press covers the place where the drag ends.
    fn navigation_mouse(&self, cx: &Context<Self>) -> impl IntoElement {
        let shell = cx.weak_entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let down = shell.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    down.update(cx, |this, _| {
                        this.gesture_start = (event.button == MouseButton::Right
                            && this.navigation.mouse_gestures)
                            .then_some(event.position);
                    })
                    .ok();
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let step = shell.update(cx, |this, cx| {
                        let step = match event.button {
                            MouseButton::Navigate(direction) if this.navigation.mouse_buttons => {
                                Some(match direction {
                                    NavigationDirection::Back => Step::Back,
                                    NavigationDirection::Forward => Step::Forward,
                                })
                            }
                            MouseButton::Right => this
                                .gesture_start
                                .take()
                                .and_then(|start| nav_history::gesture(start, event.position)),
                            _ => None,
                        }?;
                        this.uncover_and_step(step, window, cx);
                        Some(())
                    });
                    if step.ok().flatten().is_some() {
                        // The menu the press opened gives way to the gesture.
                        if event.button == MouseButton::Right {
                            window.dispatch_action(Box::new(Cancel), cx);
                        }
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    fn hover_tab(&mut self, tab: Tab, entered: bool, cx: &mut Context<Self>) {
        if !entered {
            if self
                .hover_load
                .as_ref()
                .is_some_and(|(target, _)| *target == tab)
            {
                self.hover_load = None;
            }
            return;
        }
        self.hover_load = None;
        if !self.signed_in
            || self.active == tab
            || !matches!(
                tab,
                Tab::Play | Tab::Replays | Tab::Maps | Tab::Mods | Tab::Leaderboard
            )
        {
            return;
        }
        self.hover_load = Some((
            tab,
            cx.spawn(async move |shell, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(40))
                    .await;
                let _ = shell.update(cx, |shell, cx| {
                    if shell.signed_in && shell.active != tab {
                        crate::views::warm_tab(tab, &shell.core, cx);
                    }
                });
            }),
        ));
    }

    /// The navigation landmark, labelled like the web client's `<nav>`.
    ///
    /// Each entry is a GPUI Base button: a Tab stop in rail order, Enter and
    /// Space select it, and it reaches assistive technology as a button
    /// named by its label (the text child adds no node of its own), with
    /// `aria-current="page"` on the open tab and a Click action.
    fn render_rail(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = tokens(cx).clone();
        let keyboard = window.last_input_was_keyboard();
        let (width, rail) = self.rail_layout(window);
        record_rail_width(width, window, cx);
        self.updates
            .update(cx, |updates, cx| updates.set_rail(rail, cx));
        self.notifications
            .update(cx, |center, cx| center.set_rail_width(width, cx));
        let bell = self.signed_in.then(|| {
            self.notifications.update(cx, |center, cx| {
                center.render_bell(window, cx).into_any_element()
            })
        });
        let entry = |tab: Tab, focus: &FocusHandle| -> AnyElement {
            let id = tab_key(tab);
            let label = tab_label(tab);
            let badge = self.badges.for_tab(tab);
            let name = badge.as_ref().map_or_else(
                || label.clone(),
                |(badge, _)| format!("{label}, {badge}").into(),
            );
            let active = tab == self.active;
            let color = if active { tokens.text } else { tokens.muted };
            // Like `:focus-visible`: only while the keyboard is in use.
            let ring = keyboard && focus.is_focused(window);
            let select = cx.listener(move |shell, event: &ClickEvent, window, cx| {
                if shell.active != tab {
                    shell.switch_started = Some(Switch::new(tab));
                    shell.pending_pointer_focus = matches!(event, ClickEvent::Mouse(_));
                    shell.core.read(cx).dispatch(NavCommand::Select { tab });
                } else if matches!(event, ClickEvent::Mouse(_)) {
                    shell.workspace_focus.focus(window, cx);
                }
            });
            // A screen reader's Click selects the tab and leaves focus on
            // the entry, as Enter does. Without this handler GPUI would
            // synthesise a mouse click, which moves focus away.
            let select_from_reader = {
                let core = self.core.clone();
                move |_: Option<&accesskit::ActionData>, _: &mut Window, cx: &mut App| {
                    core.read(cx).dispatch(NavCommand::Select { tab });
                }
            };
            base::Button::new(SharedString::from(format!("tab-{id}")))
                .track_focus(focus)
                .accessibility_label(name.clone())
                .on_click(select)
                .on_hover(cx.listener(move |shell, hovered: &bool, _, cx| {
                    shell.hover_tab(tab, *hovered, cx)
                }))
                .on_a11y_action(AccessibleAction::Click, select_from_reader)
                .when(active, |entry| {
                    entry.a11y_synthetic_children(|builder| {
                        builder.parent_node().set_aria_current(AriaCurrent::Page);
                    })
                })
                .relative()
                .flex_row()
                .when(rail, |entry| entry.justify_center())
                .when(rail || badge.is_some(), |entry| {
                    entry.tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(name.clone()).build(window, cx)
                    })
                })
                .when(!rail, |entry| entry.justify_start().px(px(9.0)))
                .flex_none()
                .gap(px(10.0))
                .h(px(34.0))
                .rounded(tokens.radius("md"))
                .cursor_pointer()
                .text_size(px(13.0))
                .font_weight(FontWeight(450.0))
                .text_color(color)
                .when(active, |entry| {
                    entry
                        .bg(tokens.surface_raised)
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .hover(|entry| entry.bg(tokens.surface).text_color(tokens.text))
                .child(icon(tab_icon(tab)).size(px(17.0)).flex_none())
                .when(!rail, |entry| {
                    // The kit button's line box is exactly the text size,
                    // which would cut the descenders off a truncated label;
                    // the web label inherits the body's 1.45.
                    entry.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .line_height(relative(1.45))
                            .child(label),
                    )
                })
                .when_some(badge, |entry, (_, loud)| {
                    entry.child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(tokens.radius("pill"))
                            .when(rail, |badge| badge.absolute().top(px(3.)).right(px(8.)))
                            .when(!rail, |badge| badge.ml_auto())
                            .when(loud, |badge| {
                                badge
                                    .size(px(18.))
                                    .bg(tokens.accent)
                                    .text_color(tokens.color("accent-contrast"))
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("!")
                            })
                            .when(!loud, |badge| badge.size(px(8.)).bg(tokens.muted)),
                    )
                })
                .when(ring, |entry| {
                    let outset = px(-(RING_OFFSET + RING_WIDTH));
                    entry.child(
                        div()
                            .absolute()
                            .top(outset)
                            .bottom(outset)
                            .left(outset)
                            .right(outset)
                            .rounded(tokens.radius("md") + px(RING_OFFSET + RING_WIDTH))
                            .border_2()
                            .border_color(tokens.text),
                    )
                })
                .into_any_element()
        };
        // The places to play first; the client's own furniture (links out,
        // the game folders, settings) under a spacer, as `TabBar.tsx` does.
        let mut places = Vec::new();
        let mut furniture = Vec::new();
        for (tab, focus) in TAB_ORDER.into_iter().zip(&self.rail_focus) {
            if matches!(tab, Tab::Links | Tab::Settings) {
                furniture.push((tab, entry(tab, focus)));
            } else {
                places.push(entry(tab, focus));
            }
        }
        let mut furniture = furniture.into_iter();
        let links = furniture.next().map(|(_, el)| el);
        let settings = furniture.next().map(|(_, el)| el);
        div()
            .id("rail")
            .role(Role::Navigation)
            .aria_label(t("nav.main"))
            .flex()
            .flex_col()
            .flex_none()
            .w(px(width))
            .h_full()
            .px(px(if rail { 8.0 } else { 10.0 }))
            .bg(tokens.sidebar)
            .border_r_1()
            .border_color(tokens.border)
            .child(self.render_brand(rail, &tokens))
            .child(
                // Scrolls in a short window so the profile below stays put.
                // Four extra pixels each side keep the focus ring unclipped.
                div()
                    .id("rail-tabs")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .mx(px(-4.0))
                    .px(px(4.0))
                    .py(px(6.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .gap(px(2.0))
                            .children(places),
                    )
                    .child(div().flex_1().min_h(px(8.0)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .gap(px(2.0))
                            .children(links)
                            .child(self.render_game_folders(rail, &tokens))
                            .children(settings),
                    ),
            )
            .when(self.signed_in, |column| {
                column.child(self.render_footer(rail, bell, &tokens, window, cx))
            })
    }

    /// The Game folders entry (`GameFoldersMenu.tsx`): a tab-like button
    /// between the links and the settings that opens the client's folders and
    /// the log folders in the file manager. The menu opens to the right of
    /// the button, beside the sidebar, as the web flyout does.
    fn render_game_folders(&self, rail: bool, tokens: &Tokens) -> AnyElement {
        use crate::views::settings::{
            open_client_folder_by_id, open_log_dir, LogKind, CLIENT_FOLDERS,
        };
        use gpui_kit::component::button::ButtonVariants;

        let label = t("gameFolders.title");
        let caret = tokens.subtle;
        crate::controls::button("tab-game-folders")
            .ghost()
            .w_full()
            .h(px(34.0))
            .when(!rail, |button| button.px(px(9.0)))
            .when(rail, |button| button.px_0())
            .rounded(tokens.radius("md"))
            .accessibility_label(label.clone())
            .tooltip(label.clone())
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(10.0))
                    .when(rail, |row| row.justify_center())
                    .text_size(px(13.0))
                    .font_weight(FontWeight(450.0))
                    .text_color(tokens.muted)
                    .child(icon("folder").size(px(17.0)).flex_none())
                    .when(!rail, |row| {
                        row.child(div().min_w_0().truncate().child(label.clone()))
                            .child(
                                div()
                                    .flex_none()
                                    .ml_auto()
                                    .child(icon("chevronRight").size(px(14.0)).text_color(caret)),
                            )
                    }),
            )
            .accessible_menu_with_anchor(Anchor::LeftCenter, |menu, _, _| {
                let folder_icon = |id: &str| match id {
                    "maps" => "maps",
                    "mods" => "mods",
                    "replays" => "replays",
                    "gameCache" => "drive",
                    "gamePrefs" | "gamePrefsBackups" => "settings",
                    _ => "folder",
                };
                // `.game-folders-popover`: 4 px inside, at least 212 px wide.
                let mut menu = menu
                    .min_w(px(212.0))
                    .max_w(px(300.0))
                    .item(folder_group_title("settings.folders.label", true));
                for (id, key) in CLIENT_FOLDERS {
                    menu =
                        menu.item(folder_entry(folder_icon(id), key).on_click(move |_, _, _| {
                            if let Err(reason) = open_client_folder_by_id(id) {
                                tracing::warn!(folder = id, %reason, "could not open the folder");
                            }
                        }));
                }
                menu = menu.item(folder_group_title("gameFolders.diagnostics", false));
                for (kind, key) in [
                    (LogKind::Game, "settings.diagnostics.gameLogs"),
                    (LogKind::Client, "settings.diagnostics.clientLogs"),
                ] {
                    menu = menu.item(folder_entry("changelog", key).on_click(move |_, _, _| {
                        if let Err(reason) = open_log_dir(kind) {
                            tracing::warn!(%reason, "could not open the log folder");
                        }
                    }));
                }
                menu
            })
            .into_any_element()
    }

    /// The rail's width and whether it shows icons only, as the web client's
    /// `is-sidebar-rail` class and its narrow-window media query.
    fn rail_layout(&self, window: &Window) -> (f32, bool) {
        if f32::from(window.viewport_size().width) <= NARROW_WINDOW {
            return (NARROW_RAIL, true);
        }
        let width = self.sidebar_width;
        (width, width < f32::from(SIDEBAR_RAIL_BELOW))
    }

    /// The FAF mark and name at the top of the rail (`.brand`).
    fn render_brand(&self, rail: bool, tokens: &Tokens) -> Div {
        // The wordmark is about 2:1; the web client letterboxes it in a 38 px
        // square, so it is drawn 38 by 20 here.
        let mark = gpui_kit::component::Icon::default()
            .data(BRAND_MARK)
            .w(px(38.0))
            .h(px(20.0))
            .text_color(tokens.color("brand-mark"));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .min_h(px(60.0))
            .when(rail, |brand| brand.justify_center())
            .when(!rail, |brand| brand.px(px(8.0)))
            .child(div().flex_none().child(mark))
            .when(!rail, |brand| {
                brand.child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("FAForever"),
                        )
                        .child(
                            div()
                                .mt(px(2.0))
                                .truncate()
                                .text_size(px(11.0))
                                .text_color(tokens.subtle)
                                .child(i18n::label("shell.sidebar.desktopClient")),
                        ),
                )
            })
    }

    /// The update notice, the player's own profile button and the bell, held
    /// at the foot of the rail however short the window (`.sidebar-footer`).
    fn render_footer(
        &self,
        rail: bool,
        bell: Option<AnyElement>,
        tokens: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let row = div()
            .flex()
            .gap(px(9.0))
            .items_center()
            .when(rail, |row| row.flex_col().gap(px(6.0)))
            .child(self.render_profile(rail, tokens, window, cx))
            .when_some(bell, |row, bell| row.child(div().flex_none().child(bell)));
        div()
            .flex()
            .flex_col()
            .flex_none()
            // No gap: the hidden update notice is still a child, and a gap
            // beside it made the footer 8 px taller than the web's. The
            // notice keeps its own space below when it shows.
            .py(px(7.0))
            .border_t_1()
            .border_color(tokens.border)
            .child(self.updates.clone())
            .child(row)
    }

    /// The player's avatar, name and lobby presence. A click opens their
    /// player card; a right click opens the profile menu (`ProfileMenu.tsx`).
    fn render_profile(
        &self,
        rail: bool,
        tokens: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let profile = &self.profile;
        let label = match &profile.player {
            Some((_, name)) => t_args("shell.sidebar.openProfile", &[("name", name)]),
            None => t("shell.sidebar.profileUnavailable"),
        };
        let avatar: AnyElement = if !profile.avatar_url.is_empty() {
            let picture = crate::avatar::avatar(profile.avatar_url.clone(), 40., 20.);
            if profile.avatar_tooltip.is_empty() {
                picture.into_any_element()
            } else {
                let tip = profile.avatar_tooltip.clone();
                div()
                    .id("profile-avatar")
                    .child(picture)
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                    })
                    .into_any_element()
            }
        } else {
            let initial = profile
                .player
                .as_ref()
                .and_then(|(_, name)| name.chars().next())
                .unwrap_or('F')
                .to_uppercase()
                .to_string();
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(28.0))
                .rounded_full()
                .bg(tokens.accent)
                .text_color(tokens.accent_contrast)
                .text_size(px(11.0))
                .font_weight(FontWeight::BOLD)
                .child(initial)
                .into_any_element()
        };
        let name = match &profile.player {
            Some((_, name)) => name.clone(),
            None => t(if profile.mode == AuthMode::Offline {
                "shell.sidebar.noAccount"
            } else {
                "shell.sidebar.player"
            }),
        };
        // The signed-in player's name in their own colour, as the web
        // sidebar's `PlayerName` draws it; the placeholder stays plain.
        let name_color = match &profile.player {
            Some((_, own)) => profile
                .name_color
                .as_deref()
                .and_then(crate::theme::hex_color)
                .unwrap_or_else(|| {
                    if profile.colored_names {
                        tokens.nick_color(own)
                    } else {
                        tokens.text
                    }
                }),
            None => tokens.text,
        };
        let online = profile.presence == Some(Presence::Online);
        let copy = div()
            .flex()
            .flex_col()
            .min_w_0()
            .text_size(px(12.0))
            // `.profile-copy`'s line height; the kit button's own 1 would cut
            // the descenders off the truncated name.
            .line_height(relative(1.35))
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(name_color)
                    .child(name),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .text_size(px(11.0))
                    .text_color(tokens.subtle)
                    .child(
                        div()
                            .flex_none()
                            .size(px(6.0))
                            .rounded_full()
                            .bg(if online { tokens.ok } else { tokens.subtle }),
                    )
                    .child(profile.presence_label()),
            );
        // Like `:focus-visible`: the ring only while the keyboard is in use.
        let ring = window.last_input_was_keyboard() && self.profile_focus.is_focused(window);
        let button = base::Button::new("sidebar-profile")
            .track_focus(&self.profile_focus)
            .accessibility_label(label)
            .flex_row()
            .items_center()
            .gap(px(9.0))
            .min_w_0()
            .when(!rail, |button| button.flex_1().justify_start().px(px(4.0)))
            .when(rail, |button| button.justify_center())
            .py(px(3.0))
            .border_1()
            .border_color(if ring {
                tokens.accent
            } else {
                gpui_kit::transparent_black()
            })
            .rounded(tokens.radius("md"))
            .child(avatar)
            .when(!rail, |button| button.child(copy));
        let Some((id, name)) = profile.player.clone() else {
            return button.disabled(true).opacity(0.7).into_any_element();
        };
        let core = self.core.clone();
        let mode = profile.mode;
        let open_name = name.clone();
        button
            .cursor_pointer()
            .hover(|button| button.bg(tokens.surface_hover).border_color(tokens.border))
            .on_click(cx.listener(move |this, _, window, cx| {
                player_card::open(&this.core, Some(id), open_name.clone(), None, window, cx);
            }))
            .context_menu(move |menu, _, _| {
                let copy_name = name.clone();
                let core_contacts = core.clone();
                let core_offline = core.clone();
                let core_logout = core.clone();
                menu.label(t_args("shell.profileMenu.aria", &[("name", &name)]))
                    .item(PopupMenuItem::new(t("chat.menu.copyUsername")).on_click(
                        move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_name.clone()));
                        },
                    ))
                    .item(
                        PopupMenuItem::new(t("contacts.title")).on_click(move |_, _, cx| {
                            core_contacts
                                .read(cx)
                                .dispatch(SocialCommand::SetContactsOpen { open: true });
                        }),
                    )
                    .separator()
                    .item(
                        PopupMenuItem::new(t("auth.playOffline")).on_click(move |_, _, cx| {
                            core_offline
                                .read(cx)
                                .dispatch(AuthCommand::LaunchOfflineGame);
                        }),
                    )
                    .separator()
                    .item(PopupMenuItem::new(t("settings.account.logOut")).on_click(
                        move |_, _, cx| {
                            core_logout.read(cx).dispatch(if mode == AuthMode::Account {
                                AuthCommand::Logout
                            } else {
                                AuthCommand::LogoutTest
                            });
                        },
                    ))
            })
            .into_any_element()
    }

    /// A drag on the divider ended: one decision, saved once.
    fn end_resize(&mut self, cx: &mut Context<Self>) {
        if self.resize_drag.take().is_some() {
            self.persist_sidebar_width(cx);
            cx.notify();
        }
    }

    /// Saves the width once, at the end of a drag or per arrow key, and only
    /// the width, so it cannot write another appearance setting back.
    fn persist_sidebar_width(&self, cx: &App) {
        let width = self.sidebar_width.round() as u16;
        let current = self
            .core
            .read(cx)
            .read(|state| state.settings.appearance.sidebar_width);
        if current == width {
            return;
        }
        self.core
            .read(cx)
            .dispatch(SettingsCommand::PatchAppearance {
                patch: AppearancePreferencesPatch {
                    sidebar_width: Some(width),
                    ..Default::default()
                },
            });
    }

    /// The divider on the rail's right edge: drag it, or focus it and use the
    /// arrow keys (`.sidebar-resizer`). Hidden in a narrow window, where the
    /// rail is icons only whatever the setting.
    fn render_resizer(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if f32::from(window.viewport_size().width) <= NARROW_WINDOW {
            return None;
        }
        let tokens = tokens(cx).clone();
        let active = self.resize_drag.is_some()
            || (window.last_input_was_keyboard() && self.resizer_focus.is_focused(window));
        Some(
            div()
                .id("sidebar-resizer")
                .track_focus(&self.resizer_focus)
                .role(Role::Splitter)
                .aria_label(t("shell.sidebar.resize"))
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(self.sidebar_width - 6.0))
                .w(px(12.0))
                .cursor_col_resize()
                .group("sidebar-resizer")
                .child(
                    div()
                        .id("sidebar-resizer-line")
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(5.0))
                        .w(px(1.0))
                        .when(active, |line| line.bg(tokens.border_strong))
                        .group_hover("sidebar-resizer", |line| line.bg(tokens.border_strong)),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        this.resize_drag = Some((event.position.x, this.sidebar_width));
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    let step = match event.keystroke.key.as_str() {
                        "left" => -RESIZE_STEP,
                        "right" => RESIZE_STEP,
                        _ => return,
                    };
                    this.sidebar_width = clamp_sidebar_width(this.sidebar_width + step);
                    this.persist_sidebar_width(cx);
                    cx.stop_propagation();
                    cx.notify();
                }))
                .into_any_element(),
        )
    }
}

/// The active tab, drawn as a cached view. GPUI builds a view again when it,
/// or a view inside it, was notified; otherwise it copies what the view drew
/// in the last frame. Without this frame, the tab was built again whenever
/// anything else in the window changed: a hover in the rail, a toast, the
/// status bar. Tabs subscribe to the core and notify themselves; changes to
/// what every view reads (theme, language, clock format) refresh the window.
pub(crate) struct TabFrame {
    view: AnyView,
    /// How often the tab was built, for `live_tab_is_reused_while_the_shell_changes`.
    #[cfg(test)]
    builds: usize,
}

impl Render for TabFrame {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::http::pictures::cached_part_built(window, cx);
        #[cfg(test)]
        {
            self.builds += 1;
        }
        div().size_full().child(self.view.clone())
    }
}

#[cfg(all(test, windows))]
mod tab_tour;

struct Switch {
    tab: Tab,
    start: std::time::Instant,
    activated: std::time::Duration,
}

// Only installed when tab diagnostics are enabled. The first draw can be a
// loading indicator, so also time the first result frame and any live refresh.
struct ResultTimer {
    tab: Tab,
    start: std::time::Instant,
    previewed: bool,
    ready: bool,
}

impl Global for ResultTimer {}

pub(crate) fn results_drawn(tab: Tab, cached: bool, cx: &mut App) {
    let Some(timer) = cx.try_global::<ResultTimer>() else {
        return;
    };
    if timer.tab != tab || timer.ready || (cached && timer.previewed) {
        return;
    }
    let start = timer.start;
    let timer = cx.global_mut::<ResultTimer>();
    timer.previewed |= cached;
    timer.ready = !cached;
    cx.defer(move |_| {
        tracing::debug!(target: "faf_gpui::tabs", tab = tab_key(tab), cached,
            results_us = start.elapsed().as_micros(), "navigation to results");
    });
}

impl Switch {
    fn new(tab: Tab) -> Self {
        Self {
            tab,
            start: std::time::Instant::now(),
            activated: std::time::Duration::ZERO,
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::http::pictures::begin_frame(window, cx);
        if let Some(signal) = cx
            .try_global::<crate::Startup>()
            .and_then(|s| s.first_frame.take())
        {
            cx.defer(move |cx| {
                let _ = signal.send(());
                crate::views::news::preload(cx);
            });
        }
        if self.ready
            && cx
                .try_global::<crate::Startup>()
                .is_some_and(|s| s.ready.get().is_none())
        {
            cx.defer(|cx| {
                cx.global::<crate::Startup>().ready.get_or_init(|| {
                    #[cfg(windows)]
                    crate::preread::start();
                    std::time::Instant::now()
                });
            });
        }
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(handle) = HasWindowHandle::window_handle(window) {
                if let RawWindowHandle::Win32(win32) = handle.as_raw() {
                    gpui_windows::set_main_screen(
                        win32.hwnd.get(),
                        if !self.ready {
                            "settings.perf.startup"
                        } else if !self.signed_in {
                            "auth.signIn"
                        } else {
                            tab_label_key(self.active)
                        },
                    );
                }
            }
        }
        if let Some(switch) = self.switch_started.take_if(|s| s.tab == self.active) {
            let render = switch.start.elapsed();
            if tracing::enabled!(target: "faf_gpui::tabs", tracing::Level::DEBUG) {
                cx.set_global(ResultTimer {
                    tab: switch.tab,
                    start: switch.start,
                    previewed: false,
                    ready: false,
                });
            }
            let revisit = self.views.contains_key(tab_key(self.active));
            cx.defer(move |cx| {
                let elapsed = switch.start.elapsed();
                crate::http::pictures::tab_drawn(elapsed, cx);
                tracing::debug!(target: "faf_gpui::tabs", tab = tab_key(switch.tab), revisit,
                    activation_us = switch.activated.as_micros(), render_start_us = render.as_micros(),
                    drawn_us = elapsed.as_micros(), "navigation to first draw");
                #[cfg(all(test, windows))]
                if cx.try_global::<tab_tour::Samples>().is_some() {
                    cx.global_mut::<tab_tour::Samples>().0.push((switch.tab, switch.activated, render, elapsed));
                }
            });
        }
        let tokens = tokens(cx).clone();
        // Set before any tab renders, so their page padding follows the
        // window in the same frame.
        let width = crate::theme::MainWindowWidth(f32::from(window.viewport_size().width));
        if cx.try_global::<crate::theme::MainWindowWidth>().copied() != Some(width) {
            cx.set_global(width);
        }
        if !self.ready {
            return self.render_startup(&tokens, cx).into_any_element();
        }
        let workspace: AnyElement = if !self.signed_in {
            self.login.clone().into_any_element()
        } else {
            let active = self.active;
            let core = self.core.clone();
            let frame = self
                .views
                .entry(tab_key(active))
                .or_insert_with(|| {
                    let view = crate::views::build(active, &core, window, cx);
                    cx.new(|_| TabFrame {
                        view,
                        #[cfg(test)]
                        builds: 0,
                    })
                })
                .clone();
            crate::http::pictures::expect_cached_part(window, cx);
            frame
                .cached(StyleRefinement::default().size_full())
                .into_any_element()
        };
        let mut replay_start_overlay = None;
        let (notif_panel, notif_toasts, join_overlay, report_overlay, contacts_overlay) =
            if self.signed_in {
                let (panel, toasts) = self.notifications.update(cx, |center, cx| {
                    (
                        center.render_panel(window, cx),
                        center.render_toasts(window, cx),
                    )
                });
                let join = self
                    .join_progress
                    .update(cx, |dialog, cx| dialog.render_overlay(window, cx));
                let report = self
                    .reporting
                    .update(cx, |modal, cx| modal.render_overlay(window, cx));
                let contacts = self
                    .contacts
                    .update(cx, |dialog, cx| dialog.render_overlay(window, cx));
                replay_start_overlay = self
                    .replay_start
                    .update(cx, |dialog, cx| dialog.render_overlay(window, cx));
                (panel, toasts, join, report, contacts)
            } else {
                (None, None, None, None, None)
            };
        let escape_active = self.notifications.read(cx).is_open()
            || self.join_progress.read(cx).is_visible()
            || self.reporting.read(cx).is_modal_open()
            || self.contacts.read(cx).is_open()
            || self.replay_start.read(cx).is_visible();
        let resizer = self
            .signed_in
            .then(|| self.render_resizer(window, cx))
            .flatten();
        let workspace = if self.signed_in {
            // One banner row above the tab, as `.workspace-banners`, and the
            // status bar under it: the rail runs the window's full height
            // beside both, as the web client's grid does.
            div()
                .flex()
                .flex_col()
                .size_full()
                .children(self.render_command_error(&tokens, cx))
                .child(self.install_banner.clone())
                .child(div().flex_1().min_h_0().child(workspace))
                .child(self.status_bar.clone())
                .into_any_element()
        } else {
            workspace
        };
        // Signed out the login screen has the window to itself, as the web
        // client shows `LoginView` instead of the shell: no rail to click.
        let rail = self
            .signed_in
            .then(|| self.render_rail(window, cx).into_any_element());
        let main_row = div()
            .relative()
            .flex()
            .flex_row()
            .flex_1()
            .min_h_0()
            .when_some(rail, |row, rail| row.child(rail))
            .child(
                // The rail comes first in paint order, so Tab walks the rail
                // and then the workspace without any tab indices.
                div()
                    .id("workspace")
                    .track_focus(&self.workspace_focus)
                    .role(Role::Main)
                    .when(self.signed_in, |main| {
                        main.aria_label(t_args(
                            "nav.content.aria",
                            &[("tab", &tab_label(self.active))],
                        ))
                    })
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .when_some(
                        self.background_path.as_ref().filter(|_| self.signed_in),
                        |main, path| {
                            main.child(
                                img(path.as_path())
                                    .absolute()
                                    .inset_0()
                                    .size_full()
                                    .object_fit(ObjectFit::Cover),
                            )
                            .child(
                                div().absolute().inset_0().bg(tokens
                                    .bg
                                    .opacity(f32::from(self.background_dim.min(90)) / 100.)),
                            )
                        },
                    )
                    .child(workspace),
            )
            .when_some(resizer, |row, resizer| row.child(resizer));
        let dragging = self.resize_drag.is_some();
        #[cfg(debug_assertions)]
        let inspector = Some(self.inspector.clone());
        #[cfg(not(debug_assertions))]
        let inspector = None::<Empty>;
        div()
            .relative()
            .size_full()
            .when(dragging, |root| {
                root.cursor_col_resize()
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        let Some((start_x, start_width)) = this.resize_drag else {
                            return;
                        };
                        let width = clamp_sidebar_width(
                            start_width + f32::from(event.position.x - start_x),
                        );
                        if width != this.sidebar_width {
                            this.sidebar_width = width;
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseUpEvent, _, cx| this.end_resize(cx)),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseUpEvent, _, cx| this.end_resize(cx)),
                    )
            })
            .flex()
            .flex_col()
            .bg(tokens.bg)
            .text_color(tokens.text)
            .text_size(tokens.font_size)
            .when(escape_active, |root| {
                root.on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        if this
                            .contacts
                            .update(cx, |dialog, cx| dialog.handle_escape(cx))
                            || this
                                .reporting
                                .update(cx, |modal, cx| modal.handle_escape(cx))
                            || this
                                .join_progress
                                .update(cx, |dialog, cx| dialog.handle_escape(cx))
                            || this
                                .replay_start
                                .update(cx, |dialog, cx| dialog.handle_escape(cx))
                        {
                            cx.stop_propagation();
                        } else if this.notifications.read(cx).is_open() {
                            this.notifications.update(cx, |center, cx| {
                                center.close_panel(true, window, cx);
                            });
                            cx.stop_propagation();
                        }
                    }
                }))
            })
            .children(if self.signed_in {
                None
            } else {
                self.render_command_error(&tokens, cx)
            })
            .child(main_row)
            .when(self.signed_in, |root| root.child(self.navigation_mouse(cx)))
            .when_some(notif_toasts, |root, toasts| root.child(toasts))
            .when_some(notif_panel, |root, panel| root.child(panel))
            .when_some(join_overlay, |root, overlay| root.child(overlay))
            .when_some(report_overlay, |root, overlay| root.child(overlay))
            .when_some(contacts_overlay, |root, overlay| root.child(overlay))
            .when_some(replay_start_overlay, |root, overlay| root.child(overlay))
            .children(inspector)
            .into_any_element()
    }
}

/// The menu row draws 8 px of padding around an item; these rows reach past it
/// to the menu's edges, as the web client's entries do.
const MENU_ROW_INSET: f32 = 8.0;

/// `.game-folders-group-title`: the group's name, 12 px in the subtle colour.
/// Groups after the first sit under a rule (`.game-folders-group + .game-folders-group`).
fn folder_group_title(key: &'static str, first: bool) -> PopupMenuItem {
    PopupMenuItem::element(move |_, cx| {
        let tokens = tokens(cx).clone();
        div()
            .flex_1()
            .mx(px(-MENU_ROW_INSET))
            .px(px(10.0))
            .pt(px(6.0))
            .pb(px(4.0))
            .when(!first, |title| {
                title
                    .mt(px(2.0))
                    .pt(px(10.0))
                    .border_t_1()
                    .border_color(tokens.border)
            })
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(tokens.subtle)
            .child(t(key))
    })
    .disabled(true)
}

/// `.game-folders-entry`: a 16 px icon and a 13 px label, 32 px tall, with an
/// arrow on the pointed row saying the folder opens outside the client.
fn folder_entry(icon_name: &'static str, key: &'static str) -> PopupMenuItem {
    PopupMenuItem::element(move |_, cx| {
        let tokens = tokens(cx).clone();
        let group = SharedString::from(format!("game-folders-{key}"));
        div()
            .group(group.clone())
            .flex_1()
            .mx(px(-MENU_ROW_INSET))
            .px(px(10.0))
            .min_h(px(32.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .text_size(px(13.0))
            .font_weight(FontWeight(450.0))
            .text_color(tokens.text)
            .cursor_pointer()
            .child(
                div()
                    .flex_none()
                    .flex()
                    .text_color(tokens.muted)
                    .group_hover(group.clone(), |icon| icon.text_color(tokens.text))
                    .child(icon(icon_name).size(px(16.0))),
            )
            .child(div().flex_1().min_w_0().truncate().child(t(key)))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .ml(tokens.space(2))
                    .text_color(tokens.subtle)
                    .opacity(0.0)
                    .group_hover(group, |arrow| arrow.opacity(1.0))
                    .child(icon("external").size(px(13.0))),
            )
    })
}

#[cfg(test)]
mod tests {
    use super::{
        play_badge, tab_icon, tab_id, MatchmakingState, PlayBadge, Presence, ProfileLine,
        RailBadges, Shell, Tab, TAB_ORDER,
    };
    use crate::theme::icons::icon_bytes;

    #[test]
    fn profile_line_follows_lobby_and_own_avatar() {
        use faf_domain::state::{AppState, AuthMode, LobbyStatus, Player, PlayerProfile};

        let mut state = AppState::default();
        state.auth.player = Some(Player {
            id: 7,
            name: "Brick".into(),
            roles: Vec::new(),
        });
        let directory = crate::directory::Directory::default();
        // Signed in but the lobby is not connected: offline, not online.
        assert_eq!(
            ProfileLine::from_state(&state, &directory).presence,
            Some(Presence::Offline)
        );
        state.lobby.status = LobbyStatus::Connecting;
        assert_eq!(
            ProfileLine::from_state(&state, &directory).presence,
            Some(Presence::Connecting)
        );
        state.lobby.status = LobbyStatus::Connected;
        assert_eq!(
            ProfileLine::from_state(&state, &directory).presence,
            Some(Presence::Online)
        );
        state.auth.mode = AuthMode::Offline;
        assert_eq!(
            ProfileLine::from_state(&state, &directory).presence,
            Some(Presence::Offline)
        );

        // The own avatar is found by login, whatever its case.
        state.social.players.push(PlayerProfile {
            id: 7,
            login: "brick".into(),
            avatar_url: "https://example.invalid/a.png".into(),
            ..Default::default()
        });
        let directory = crate::directory::Directory::default();
        let line = ProfileLine::from_state(&state, &directory);
        assert_eq!(line.player, Some((7, "Brick".into())));
        assert_eq!(line.avatar_url, "https://example.invalid/a.png");
    }

    const WEB_TABS_TSX: &str = include_str!("../../ui/src/features/nav/tabs.tsx");

    #[test]
    fn every_rail_tab_matches_web_client_icon() {
        for tab in TAB_ORDER {
            let id = super::tab_key(tab);
            assert_eq!(
                serde_json::to_value(tab)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned)),
                Some(id.to_owned()),
                "tab_key drifted from serde serialization for {tab:?}"
            );
            let icon_name = tab_icon(tab);
            assert!(
                icon_bytes(icon_name).is_some(),
                "rail tab {id} references unknown icon {icon_name}"
            );
            let expected_snippet = format!(r#"icon: "{icon_name}""#);
            let line = WEB_TABS_TSX
                .lines()
                .find(|line| line.trim_start().starts_with(&format!("{id}:")))
                .unwrap_or_else(|| panic!("tab {id} missing from ui/src/features/nav/tabs.tsx"));
            assert!(
                line.contains(&expected_snippet),
                "rail tab {id} icon mismatch: expected `{expected_snippet}` in `{line}`"
            );
        }
    }

    #[test]
    fn rail_badges_report_mentions_and_matchmaking() {
        assert!(RailBadges::default().for_tab(Tab::Chat).is_none());
        let badges = RailBadges {
            mentions: 12,
            play: Some(PlayBadge::Searching),
        };
        let (mentions, loud) = badges.for_tab(Tab::Chat).expect("mention badge");
        assert!(mentions.contains("12"));
        assert!(!loud);
        assert_eq!(badges.for_tab(Tab::Play).map(|(_, loud)| loud), Some(false));
        assert!(badges.for_tab(Tab::Settings).is_none());

        assert_eq!(play_badge(&MatchmakingState::Idle), None);
        assert_eq!(
            play_badge(&MatchmakingState::Cancelled { queue_name: None }),
            None
        );
        assert_eq!(
            play_badge(&MatchmakingState::Preparing {
                queue_names: vec![]
            }),
            Some(PlayBadge::Searching)
        );
        assert_eq!(
            play_badge(&MatchmakingState::Searching {
                queue_names: vec![]
            }),
            Some(PlayBadge::Searching)
        );
        assert_eq!(
            play_badge(&MatchmakingState::Launching {
                queue_name: "ladder1v1".into()
            }),
            Some(PlayBadge::Searching)
        );
        let found = play_badge(&MatchmakingState::MatchFound {
            queue_name: "ladder1v1".into(),
        });
        assert_eq!(found, Some(PlayBadge::MatchFound));
        assert_eq!(
            RailBadges {
                play: found,
                ..badges
            }
            .for_tab(Tab::Play)
            .map(|(_, loud)| loud),
            Some(true)
        );
    }

    /// Exercises live theme switching (`forgeLight`, `javaClient`, `pythonClient`),
    /// synchronous non-default startup theme installation in `Shell::new`, and
    /// live `i18n::set_language` redraws in a real desktop window.
    ///
    /// Run manually with `FAF_FAKE_AUTH=1 cargo test -j 1 -- --ignored live_theme_and_language_switch`.
    #[test]
    #[ignore = "opens a desktop window to verify live theme and language switching"]
    fn live_theme_and_language_switch() {
        use std::time::Duration;

        use faf_domain::state::{SettingsCommand, Theme as DomainTheme};
        use gpui_kit::component::{Theme as ComponentTheme, ThemeMode};
        use gpui_kit::*;

        use crate::core;
        use crate::i18n::{self, ActiveLanguage};
        use crate::theme::{tokens, Tokens};

        std::env::set_var("FAF_FAKE_AUTH", "1");

        gpui_kit::application()
            .with_assets(gpui_kit::assets::Assets)
            .run(|cx| {
                gpui_kit::init(cx);
                Tokens::load("forgeDark").install(cx);
                let (core, runtime) = core::start(cx);
                let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
                let (_window, _shell) = gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        ..Default::default()
                    },
                    cx,
                    |window, cx| cx.new(|cx| Shell::new(core.clone(), window, cx)),
                )
                .expect("open verification window");

                cx.spawn(async move |cx| {
                    let _keep_runtime = runtime;

                    async fn wait_for(
                        cx: &mut AsyncApp,
                        mut predicate: impl FnMut(&mut App) -> bool,
                    ) -> bool {
                        for _ in 0..150 {
                            if cx.update(&mut predicate) {
                                return true;
                            }
                            cx.background_executor()
                                .timer(Duration::from_millis(20))
                                .await;
                        }
                        cx.update(&mut predicate)
                    }

                    // Wait for `core::start`'s startup `SettingsCommand::Load` (and its
                    // retry backoff if the settings file is unreadable) to settle first.
                    assert!(
                        wait_for(cx, |cx| {
                            core.read(cx).read(|state| {
                                state.session.status
                                    == faf_domain::state::ConnectionStatus::Connected
                            })
                        })
                        .await,
                        "core startup did not complete in time"
                    );

                    let previous = cx.update(|cx| {
                        core.read(cx).read(|state| {
                            (
                                state.settings.theme,
                                state.settings.appearance.density,
                                state.settings.appearance.reduce_motion,
                            )
                        })
                    });

                    // 1. Live switch to forgeLight + German.
                    cx.update(|cx| {
                        core.read(cx).dispatch(SettingsCommand::SetTheme {
                            theme: DomainTheme::ForgeLight,
                        });
                        i18n::set_language("de");
                    });
                    assert!(
                        wait_for(cx, |cx| {
                            !tokens(cx).is_dark()
                                && ComponentTheme::global(cx).mode == ThemeMode::Light
                                && ComponentTheme::global(cx).background == tokens(cx).bg
                                && cx.global::<ActiveLanguage>().0 == "de"
                        })
                        .await,
                        "forgeLight + de did not apply"
                    );

                    // 2. Live switch to javaClient + English.
                    cx.update(|cx| {
                        core.read(cx).dispatch(SettingsCommand::SetTheme {
                            theme: DomainTheme::JavaClient,
                        });
                        i18n::set_language("en");
                    });
                    assert!(
                        wait_for(cx, |cx| {
                            tokens(cx).is_dark()
                                && ComponentTheme::global(cx).mode == ThemeMode::Dark
                                && ComponentTheme::global(cx).radius == px(6.0)
                                && cx.global::<ActiveLanguage>().0 == "en"
                        })
                        .await,
                        "javaClient + en did not apply"
                    );

                    // 3. Live switch to pythonClient + French.
                    cx.update(|cx| {
                        core.read(cx).dispatch(SettingsCommand::SetTheme {
                            theme: DomainTheme::PythonClient,
                        });
                        i18n::set_language("fr");
                    });
                    assert!(
                        wait_for(cx, |cx| {
                            tokens(cx).is_dark()
                                && ComponentTheme::global(cx).radius == px(2.0)
                                && cx.global::<ActiveLanguage>().0 == "fr"
                        })
                        .await,
                        "pythonClient + fr did not apply"
                    );

                    // 4. Startup ordering check: open a fresh Shell while state.settings.theme
                    // is already non-default (ForgeLight), verifying Shell::new -> refresh ->
                    // Tokens::install runs cleanly during open_window without re-entrancy panic.
                    cx.update(|cx| {
                        core.read(cx).dispatch(SettingsCommand::SetTheme {
                            theme: DomainTheme::ForgeLight,
                        });
                    });
                    assert!(
                        wait_for(cx, |cx| !tokens(cx).is_dark()).await,
                        "forgeLight did not apply before second-window check"
                    );
                    cx.update(|cx| {
                        Tokens::load("forgeDark").install(cx);
                        let bounds = Bounds::centered(None, size(px(800.0), px(600.0)), cx);
                        gpui_kit::open_window(
                            WindowOptions {
                                window_bounds: Some(WindowBounds::Windowed(bounds)),
                                ..Default::default()
                            },
                            cx,
                            |window, cx| cx.new(|cx| Shell::new(core.clone(), window, cx)),
                        )
                        .expect("open second window with pre-loaded ForgeLight theme");
                        assert!(
                            !tokens(cx).is_dark(),
                            "Shell::new must apply pre-loaded theme"
                        );
                        assert_eq!(ComponentTheme::global(cx).mode, ThemeMode::Light);
                    });

                    // Put back what the player had: the switches above went through
                    // the real core, which saves them to the settings file.
                    let (theme, density, reduce_motion) = previous;
                    cx.update(|cx| {
                        core.read(cx).dispatch(SettingsCommand::SetTheme { theme });
                        core.read(cx).dispatch(SettingsCommand::PatchAppearance {
                            patch: faf_domain::state::settings::AppearancePreferencesPatch {
                                density: Some(density),
                                reduce_motion: Some(reduce_motion),
                                ..Default::default()
                            },
                        });
                    });
                    cx.background_executor()
                        .timer(Duration::from_millis(800))
                        .await;
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
    }

    /// Exercises live density switching (`Comfortable` 14 px <-> `Compact` 13 px),
    /// theme font families, `reduce_motion` toggle, and walks every tab at both
    /// densities in a real desktop window.
    ///
    /// Run manually with `FAF_FAKE_AUTH=1 cargo test -j 1 -- --ignored live_density_fonts_and_motion`.
    #[test]
    #[ignore = "opens a desktop window to verify density, fonts, reduce_motion and every tab"]
    fn live_density_fonts_and_motion() {
        use std::time::Duration;

        use faf_domain::state::settings::AppearancePreferencesPatch;
        use faf_domain::state::{
            AuthCommand, AuthStatus, NavCommand, SettingsCommand, Theme as DomainTheme, UiDensity,
        };
        use gpui_kit::component::Theme as ComponentTheme;
        use gpui_kit::*;

        use crate::core;
        use crate::theme::{tokens, Tokens};

        std::env::set_var("FAF_FAKE_AUTH", "1");

        gpui_kit::application()
            .with_assets(gpui_kit::assets::Assets)
            .run(|cx| {
                gpui_kit::init(cx);
                // As in `main.rs`: the plugin that keeps the window rem at the
                // web's 16 px in both densities, which step 2 checks.
                crate::text_scale::install(cx);
                Tokens::load("forgeDark").install(cx);
                let (core, runtime) = core::start(cx);
                let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
                let (window_handle, _shell) = gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        titlebar: Some(TitlebarOptions {
                            title: Some("FAForever Client (density check)".into()),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    cx,
                    |window, cx| cx.new(|cx| Shell::new(core.clone(), window, cx)),
                )
                .expect("open verification window");

                cx.spawn(async move |cx| {
                    let _keep_runtime = runtime;

                    async fn wait_for(
                        cx: &mut AsyncApp,
                        mut predicate: impl FnMut(&mut App) -> bool,
                    ) -> bool {
                        for _ in 0..150 {
                            if cx.update(&mut predicate) {
                                return true;
                            }
                            cx.background_executor()
                                .timer(Duration::from_millis(20))
                                .await;
                        }
                        cx.update(&mut predicate)
                    }

                    assert!(
                        wait_for(cx, |cx| {
                            core.read(cx).read(|state| {
                                state.session.status
                                    == faf_domain::state::ConnectionStatus::Connected
                            })
                        })
                        .await,
                        "core startup did not complete in time"
                    );

                    let previous = cx.update(|cx| {
                        core.read(cx).read(|state| {
                            (
                                state.settings.theme,
                                state.settings.appearance.density,
                                state.settings.appearance.reduce_motion,
                            )
                        })
                    });

                    // 1. Comfortable defaults: 14 px body, 13 px mono, motion enabled.
                    // The saved settings may hold either density and reduced
                    // motion, so start from the defaults rather than assume
                    // them; `previous` puts the saved values back at the end.
                    cx.update(|cx| {
                        core.read(cx).dispatch(SettingsCommand::PatchAppearance {
                            patch: AppearancePreferencesPatch {
                                density: Some(UiDensity::Comfortable),
                                reduce_motion: Some(false),
                                ..Default::default()
                            },
                        });
                    });
                    assert!(
                        wait_for(cx, |cx| {
                            tokens(cx).density == UiDensity::Comfortable
                                && ComponentTheme::global(cx).font_size == px(14.0)
                                && !cx.reduce_motion()
                        })
                        .await,
                        "the comfortable defaults did not apply"
                    );
                    cx.update(|cx| {
                        assert_eq!(tokens(cx).font_size, px(14.0));
                        assert_eq!(ComponentTheme::global(cx).font_size, px(14.0));
                        assert_eq!(ComponentTheme::global(cx).mono_font_size, px(13.0));
                        assert!(!ComponentTheme::global(cx).font_family.is_empty());
                        assert!(!ComponentTheme::global(cx).mono_font_family.is_empty());
                        assert!(!cx.reduce_motion());
                        assert!(ComponentTheme::global(cx).motion.duration_fast > Duration::ZERO);
                    });

                    // 2. Switch density live to Compact (13 px) + enable reduce_motion.
                    cx.update(|cx| {
                        core.read(cx).dispatch(SettingsCommand::PatchAppearance {
                            patch: AppearancePreferencesPatch {
                                density: Some(UiDensity::Compact),
                                reduce_motion: Some(true),
                                ..Default::default()
                            },
                        });
                    });
                    assert!(
                        wait_for(cx, |cx| {
                            tokens(cx).density == UiDensity::Compact
                                && ComponentTheme::global(cx).font_size == px(13.0)
                                && ComponentTheme::global(cx).mono_font_size == px(12.0)
                                && cx.reduce_motion()
                                && ComponentTheme::global(cx).motion.duration_normal
                                    == Duration::ZERO
                        })
                        .await,
                        "compact density + reduce_motion did not apply live"
                    );

                    // The window rem stays the web's 16 px in the compact density:
                    // the web keeps its controls in pixels there (`text_scale`).
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    let rem_compact = cx.update(|cx| {
                        window_handle
                            .update(cx, |_, window, _| window.rem_size())
                            .expect("read window rem_size")
                    });
                    assert_eq!(rem_compact, crate::text_scale::REM);

                    // 3. Switch across themes to verify font families stay resolved.
                    for theme in [
                        DomainTheme::JavaClient,
                        DomainTheme::PythonClient,
                        DomainTheme::ForgeLight,
                        DomainTheme::ForgeDark,
                    ] {
                        cx.update(|cx| {
                            core.read(cx).dispatch(SettingsCommand::SetTheme { theme });
                        });
                        assert!(
                            wait_for(cx, |cx| {
                                core.read(cx).read(|state| state.settings.theme == theme)
                                    && ComponentTheme::global(cx).font_size == px(13.0)
                            })
                            .await,
                            "theme switch did not preserve compact font_size"
                        );
                    }

                    // 4. Restore Comfortable (14 px) + reduce_motion false.
                    cx.update(|cx| {
                        core.read(cx).dispatch(SettingsCommand::PatchAppearance {
                            patch: AppearancePreferencesPatch {
                                density: Some(UiDensity::Comfortable),
                                reduce_motion: Some(false),
                                ..Default::default()
                            },
                        });
                    });
                    assert!(
                        wait_for(cx, |cx| {
                            tokens(cx).density == UiDensity::Comfortable
                                && ComponentTheme::global(cx).font_size == px(14.0)
                                && !cx.reduce_motion()
                                && ComponentTheme::global(cx).motion.duration_normal
                                    > Duration::ZERO
                        })
                        .await,
                        "comfortable density + motion restore did not apply live"
                    );

                    // The interface scale reaches the drawn window at once,
                    // without the window being resized or reactivated (#901).
                    #[cfg(windows)]
                    {
                        let saved_scale = cx.update(|cx| {
                            core.read(cx)
                                .read(|state| state.settings.appearance.ui_scale)
                        });
                        let set_scale = |percent: u16, cx: &mut AsyncApp| {
                            cx.update(|cx| {
                                core.read(cx).dispatch(SettingsCommand::PatchAppearance {
                                    patch: AppearancePreferencesPatch {
                                        ui_scale: Some(percent),
                                        ..Default::default()
                                    },
                                });
                            });
                        };
                        cx.update(|cx| crate::interface_scale::follow(&core, window_handle, cx));
                        let scale_factor = move |cx: &mut App| {
                            window_handle
                                .update(cx, |_, window, _| window.scale_factor())
                                .expect("read the window's scale")
                        };
                        set_scale(100, cx);
                        cx.background_executor()
                            .timer(Duration::from_millis(400))
                            .await;
                        let display = cx.update(scale_factor);
                        set_scale(125, cx);
                        assert!(
                            wait_for(cx, |cx| (scale_factor(cx) - display * 1.25).abs() < 0.01)
                                .await,
                            "the interface scale did not reach the window"
                        );
                        set_scale(saved_scale, cx);
                        cx.background_executor()
                            .timer(Duration::from_millis(400))
                            .await;
                    }

                    // Sign in offline so every workspace tab is mounted.
                    cx.update(|cx| {
                        core.read(cx)
                            .dispatch(AuthCommand::Login { remember: true });
                    });
                    assert!(
                        wait_for(cx, |cx| {
                            core.read(cx)
                                .read(|state| state.auth.status == AuthStatus::LoggedIn)
                        })
                        .await,
                        "offline sign-in did not complete in time"
                    );

                    // 5. Walk all 14 tabs at both densities without panicking.
                    // When `FAF_CAPTURE_DIR` is set, pause briefly and notify so an
                    // external capture script can grab each tab at both densities.
                    let capture_dir = std::env::var("FAF_CAPTURE_DIR").ok();
                    for density in [UiDensity::Comfortable, UiDensity::Compact] {
                        let expected_px = crate::theme::base_font_size(density);
                        cx.update(|cx| {
                            core.read(cx).dispatch(SettingsCommand::PatchAppearance {
                                patch: AppearancePreferencesPatch {
                                    density: Some(density),
                                    ..Default::default()
                                },
                            });
                        });
                        assert!(
                            wait_for(cx, |cx| ComponentTheme::global(cx).font_size == expected_px)
                                .await
                        );
                        let density_name = match density {
                            UiDensity::Comfortable => "comfortable",
                            UiDensity::Compact => "compact",
                        };
                        for tab in TAB_ORDER {
                            cx.update(|cx| {
                                core.read(cx).dispatch(NavCommand::Select { tab });
                            });
                            assert!(
                                wait_for(cx, |cx| {
                                    core.read(cx).read(|state| state.nav.active_tab == tab)
                                })
                                .await
                            );
                            cx.background_executor()
                                .timer(Duration::from_millis(if capture_dir.is_some() {
                                    350
                                } else {
                                    60
                                }))
                                .await;
                            if let Some(dir) = &capture_dir {
                                let name = format!("{density_name}-{}.bmp", tab_id(tab));
                                let path = std::path::Path::new(dir).join(name);
                                capture_window_bmp(&window_handle, &path, cx);
                            }
                        }
                    }

                    // Put back what the player had: the switches above went through
                    // the real core, which saves them to the settings file.
                    let (theme, density, reduce_motion) = previous;
                    cx.update(|cx| {
                        core.read(cx).dispatch(SettingsCommand::SetTheme { theme });
                        core.read(cx).dispatch(SettingsCommand::PatchAppearance {
                            patch: faf_domain::state::settings::AppearancePreferencesPatch {
                                density: Some(density),
                                reduce_motion: Some(reduce_motion),
                                ..Default::default()
                            },
                        });
                    });
                    cx.background_executor()
                        .timer(Duration::from_millis(800))
                        .await;
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
    }

    /// The active tab is a cached view: a change that only concerns the
    /// shell (a hover in the rail, a toast, the status bar) draws the window
    /// again without building the tab. Prints the draw time of such frames
    /// next to frames that build everything, as every frame did before.
    ///
    /// Run manually with
    /// `FAF_FAKE_AUTH=1 cargo test -j 1 -- --ignored live_tab_is_reused_while_the_shell_changes --nocapture`.
    #[cfg(windows)]
    #[test]
    #[ignore = "opens a desktop window to verify that the active tab is reused"]
    fn live_tab_is_reused_while_the_shell_changes() {
        use std::time::Duration;

        use faf_domain::state::{AuthCommand, AuthStatus, NavCommand};
        use gpui_kit::*;

        use crate::core;
        use crate::theme::Tokens;

        std::env::set_var("FAF_FAKE_AUTH", "1");

        gpui_kit::application()
            .with_assets(gpui_kit::assets::Assets)
            .run(|cx| {
                gpui_kit::init(cx);
                crate::text_scale::install(cx);
                Tokens::load("forgeDark").install(cx);
                let (core, runtime) = core::start(cx);
                let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
                let (_window, shell) = gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        ..Default::default()
                    },
                    cx,
                    |window, cx| cx.new(|cx| Shell::new(core.clone(), window, cx)),
                )
                .expect("open verification window");

                cx.spawn(async move |cx| {
                    let _keep_runtime = runtime;

                    async fn wait_for(
                        cx: &mut AsyncApp,
                        mut predicate: impl FnMut(&mut App) -> bool,
                    ) -> bool {
                        for _ in 0..250 {
                            if cx.update(&mut predicate) {
                                return true;
                            }
                            cx.background_executor()
                                .timer(Duration::from_millis(20))
                                .await;
                        }
                        cx.update(&mut predicate)
                    }

                    assert!(
                        wait_for(cx, |cx| {
                            core.read(cx).read(|state| {
                                state.session.status
                                    == faf_domain::state::ConnectionStatus::Connected
                            })
                        })
                        .await,
                        "core startup did not complete in time"
                    );
                    cx.update(|cx| {
                        core.read(cx)
                            .dispatch(AuthCommand::Login { remember: true });
                    });
                    assert!(
                        wait_for(cx, |cx| {
                            core.read(cx)
                                .read(|state| state.auth.status == AuthStatus::LoggedIn)
                        })
                        .await,
                        "offline sign-in did not complete in time"
                    );

                    for tab in [Tab::Chat, Tab::Play, Tab::Changelog] {
                        cx.update(|cx| core.read(cx).dispatch(NavCommand::Select { tab }));
                        assert!(
                            wait_for(cx, |cx| {
                                shell.read(cx).active == tab
                                    && shell.read(cx).views.contains_key(super::tab_key(tab))
                            })
                            .await
                        );
                        // Let the tab settle: first pictures, scroll positions.
                        cx.background_executor()
                            .timer(Duration::from_millis(1500))
                            .await;
                        let frame = cx.update(|cx| shell.read(cx).views[super::tab_key(tab)].clone());

                        // A change from inside the tab (including async image completion)
                        // must invalidate the cached frame, even after shell-only draws.
                        let before = cx.update(|cx| {
                            let frame = frame.read(cx);
                            let builds = frame.builds;
                            let child = frame.view.entity_id();
                            cx.notify(child);
                            builds
                        });
                        assert!(wait_for(cx, |cx| frame.read(cx).builds > before).await,
                            "{tab:?} did not redraw after its child changed");
                        // Let what that redraw started settle before measuring.
                        cx.background_executor()
                            .timer(Duration::from_millis(1000))
                            .await;

                        let mut runs = Vec::new();
                        for everything in [false, true] {
                            let builds = cx.update(|cx| frame.read(cx).builds);
                            let (draws, time, _) = gpui_windows::frame_statistics();
                            for _ in 0..120 {
                                cx.update(|cx| {
                                    if everything {
                                        cx.refresh_windows();
                                    } else {
                                        shell.update(cx, |_, cx| cx.notify());
                                    }
                                });
                                cx.background_executor()
                                    .timer(Duration::from_millis(17))
                                    .await;
                            }
                            let built = cx.update(|cx| frame.read(cx).builds) - builds;
                            let (after_draws, after_time, _) = gpui_windows::frame_statistics();
                            let drawn = after_draws - draws;
                            assert!(drawn >= 60, "{tab:?}: only {drawn} frames drawn");
                            let average = (after_time - time).as_secs_f64() * 1000.0 / drawn as f64;
                            runs.push((built, drawn, average));
                        }
                        let ((reused_built, reused_drawn, reused), (all_built, all_drawn, all)) =
                            (runs[0], runs[1]);
                        eprintln!(
                            "{tab:?}: shell changes {reused_drawn} frames, tab built {reused_built} times, {reused:.2} ms a frame; full redraws {all_drawn} frames, tab built {all_built} times, {all:.2} ms a frame"
                        );
                        assert!(
                            reused_built <= 3,
                            "{tab:?}: the tab was built {reused_built} times while only the shell changed"
                        );
                        assert!(all_built as u64 >= all_drawn / 2, "{tab:?}: a refresh must build the tab");
                    }
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
    }

    /// Native desktop integration test: real view subscriptions/tasks, fake
    /// backend ports, and per-view actual SearchVault dispatch counts.
    #[cfg(windows)]
    #[test]
    #[ignore = "requires a Windows GPUI desktop; run explicitly"]
    fn native_search_debounce_r14() {
        use crate::views::{maps::MapsView, mods::ModsView, replays::ReplaysView};
        use faf_domain::state::{AuthCommand, AuthStatus, NavCommand, ReplaysSection};
        use gpui_kit::*;
        use std::time::Duration;

        std::env::set_var("FAF_FAKE_AUTH", "1");
        gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
            gpui_kit::init(cx);
            crate::i18n::set_language("ru");
            crate::text_scale::install(cx);
            crate::theme::Tokens::load("forgeDark").install(cx);
            let (core, runtime) = crate::core::start_with_ports(faf_app::infra::fake_ports, cx);
            let bounds = Bounds::centered(None, size(px(1280.), px(720.)), cx);
            let (window_handle, shell) = gpui_kit::open_window(WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            }, cx, |window,cx| cx.new(|cx| Shell::new(core.clone(), window, cx))).expect("open fixture");
            cx.spawn(async move |cx| {
                let _keep_runtime = runtime;
                async fn wait_for(cx: &mut AsyncApp, mut predicate: impl FnMut(&mut App) -> bool) -> bool {
                    for _ in 0..250 {
                        if cx.update(&mut predicate) { return true; }
                        cx.background_executor().timer(Duration::from_millis(20)).await;
                    }
                    cx.update(&mut predicate)
                }
                macro_rules! pause {($ms:expr) => {cx.background_executor().timer(Duration::from_millis($ms)).await}}
                macro_rules! edit {($tab:expr,$field:expr,$value:expr) => {{
                    cx.update(|cx| {
                        let any = shell.read(cx).views[super::tab_key($tab)].read(cx).view.clone();
                        window_handle.update(cx, |_, window, cx| match $tab {
                            Tab::Replays => any.downcast::<ReplaysView>().unwrap().update(cx, |view,cx| view.r14_test_edit($field,$value,window,cx)),
                            Tab::Maps => any.downcast::<MapsView>().unwrap().update(cx, |view,cx| view.r14_test_edit($field,$value,window,cx)),
                            Tab::Mods => any.downcast::<ModsView>().unwrap().update(cx, |view,cx| view.r14_test_edit($field,$value,window,cx)),
                            _ => unreachable!(),
                        }).unwrap();
                    });
                }}}
                macro_rules! enter {($tab:expr) => {{
                    cx.update(|cx| {
                        let any = shell.read(cx).views[super::tab_key($tab)].read(cx).view.clone();
                        match $tab {
                            Tab::Replays => any.downcast::<ReplaysView>().unwrap().update(cx, |view,cx| view.r14_test_enter(cx)),
                            Tab::Maps => any.downcast::<MapsView>().unwrap().update(cx, |view,cx| view.r14_test_enter(cx)),
                            Tab::Mods => any.downcast::<ModsView>().unwrap().update(cx, |view,cx| view.r14_test_enter(cx)),
                            _ => unreachable!(),
                        }
                    });
                }}}
                macro_rules! toggle {($tab:expr) => {{
                    cx.update(|cx| {
                        let any = shell.read(cx).views[super::tab_key($tab)].read(cx).view.clone();
                        window_handle.update(cx, |_, window, cx| match $tab {
                            Tab::Replays => any.downcast::<ReplaysView>().unwrap().update(cx, |view,cx| view.r14_test_exact(false,cx)),
                            Tab::Maps => any.downcast::<MapsView>().unwrap().update(cx, |view,cx| view.r14_test_ranked(Some(true),window,cx)),
                            Tab::Mods => any.downcast::<ModsView>().unwrap().update(cx, |view,cx| view.r14_test_ranked(Some(true),window,cx)),
                            _ => unreachable!(),
                        }).unwrap();
                    });
                }}}
                macro_rules! page {($tab:expr) => {{
                    cx.update(|cx| {
                        let any = shell.read(cx).views[super::tab_key($tab)].read(cx).view.clone();
                        window_handle.update(cx, |_, window, cx| match $tab {
                            Tab::Replays => any.downcast::<ReplaysView>().unwrap().update(cx, |view,cx| view.r14_test_page(2,cx)),
                            Tab::Maps => any.downcast::<MapsView>().unwrap().update(cx, |view,cx| view.r14_test_page(2,window,cx)),
                            Tab::Mods => any.downcast::<ModsView>().unwrap().update(cx, |view,cx| view.r14_test_page(2,cx)),
                            _ => unreachable!(),
                        }).unwrap();
                    });
                }}}
                macro_rules! state {($tab:expr) => {{
                    cx.update(|cx| {
                        let any = shell.read(cx).views[super::tab_key($tab)].read(cx).view.clone();
                        match $tab {
                            Tab::Replays => {
                                let (q,p,n) = any.downcast::<ReplaysView>().unwrap().read(cx).r14_test_state();
                                (q.player,p,n as u64,q.page)
                            },
                            Tab::Maps => {
                                let (q,p,n) = any.downcast::<MapsView>().unwrap().read(cx).r14_test_state();
                                (q.search,p,n as u64,q.page)
                            },
                            Tab::Mods => {
                                let (q,p,n) = any.downcast::<ModsView>().unwrap().read(cx).r14_test_state();
                                (q.search,p,n as u64,q.page)
                            },
                            _ => unreachable!(),
                        }
                    })
                }}}
                assert!(wait_for(cx, |cx| core.read(cx).read(|state| state.session.status == faf_domain::state::ConnectionStatus::Connected)).await);
                cx.update(|cx| core.read(cx).dispatch(AuthCommand::Login { remember: true }));
                assert!(wait_for(cx, |cx| core.read(cx).read(|state| state.auth.status == AuthStatus::LoggedIn)).await);
                for tab in [Tab::Replays, Tab::Maps, Tab::Mods] {
                    cx.update(|cx| core.read(cx).dispatch(NavCommand::Select { tab }));
                    assert!(wait_for(cx, |cx| shell.read(cx).active == tab && shell.read(cx).views.contains_key(super::tab_key(tab))).await);
                    pause!(350);
                    let initial = state!(tab);
                    pause!(1100);
                    assert_eq!(state!(tab).2, initial.2, "hydration dispatched an extra search");
                    assert!(!state!(tab).1, "hydration left a pending search");
                    edit!(tab, "name", "r14-first");
                    pause!(550);
                    assert_eq!(state!(tab).2, initial.2, "early first dispatch");
                    edit!(tab, "name", "r14-latest");
                    pause!(560); // past first edit's deadline, before latest's
                    assert_eq!(state!(tab).2, initial.2, "not trailing debounce");
                    pause!(620);
                    let applied = state!(tab);
                    assert_eq!((applied.0.as_str(), applied.1, applied.2, applied.3), ("r14-latest", false, initial.2+1, 1), "latest only");
                    edit!(tab, "name", "r14-manual");
                    pause!(150);
                    enter!(tab);
                    pause!(250);
                    assert_eq!((state!(tab).0.as_str(), state!(tab).2), ("r14-manual", initial.2+2), "Enter did not immediately submit");
                    pause!(1000);
                    assert_eq!(state!(tab).2, initial.2+2, "manual search repeated");
                    edit!(tab, "after", "01.");
                    pause!(1150);
                    assert_eq!(state!(tab).2, initial.2+2, "partial date submitted");
                    edit!(tab, "after", "");
                    edit!(tab, "name", "r14-invalid-fixed");
                    pause!(1150);
                    assert_eq!((state!(tab).0.as_str(), state!(tab).2), ("r14-invalid-fixed", initial.2+3), "valid recovery failed");
                    // Page retains the applied query, then original deadline
                    // applies the pending search and resets pagination.
                    edit!(tab, "name", "r14-after-page");
                    pause!(100);
                    page!(tab);
                    pause!(350);
                    assert_eq!((state!(tab).0.as_str(), state!(tab).2, state!(tab).1), ("r14-invalid-fixed", initial.2+4, true), "page applied draft too early");
                    pause!(750);
                    assert_eq!((state!(tab).0.as_str(), state!(tab).2, state!(tab).3), ("r14-after-page", initial.2+5, 1));
                    // A reverted draft must not fetch the same result twice.
                    edit!(tab, "name", "r14-revert");
                    pause!(100);
                    edit!(tab, "name", "r14-after-page");
                    pause!(1150);
                    assert_eq!(state!(tab).2, initial.2+5, "unchanged draft fetched again");
                    toggle!(tab);
                    pause!(450);
                    assert_eq!(state!(tab).2, initial.2+5, "toggle applied too early");
                    pause!(700);
                    assert_eq!(state!(tab).2, initial.2+6, "toggle did not debounce");
                    edit!(tab, "name", "r14-leaving");
                    pause!(100);
                    cx.update(|cx| core.read(cx).dispatch(NavCommand::Select { tab: Tab::News }));
                    assert!(wait_for(cx, |cx| shell.read(cx).active == Tab::News).await);
                    pause!(1150);
                    assert_eq!(state!(tab).2, initial.2+6, "hidden tab dispatched pending filter");
                    assert!(!state!(tab).1, "hidden tab kept timer");
                    println!("{tab:?}: trailing, manual cancellation, invalid date, page reset, no-op, toggle, tab cancellation passed");
                }
                cx.update(|cx| {
                    core.read(cx).dispatch(NavCommand::SelectReplaysSection { section: ReplaysSection::Local });
                    core.read(cx).dispatch(NavCommand::Select { tab: Tab::Replays });
                });
                assert!(wait_for(cx, |cx| shell.read(cx).active == Tab::Replays).await);
                pause!(450);
                let local = state!(Tab::Replays);
                edit!(Tab::Replays, "name", "r14-local");
                pause!(550);
                assert_ne!(state!(Tab::Replays).0, "r14-local");
                pause!(620);
                assert_eq!(state!(Tab::Replays).0, "r14-local");
                assert_eq!(state!(Tab::Replays).2, local.2, "local replay sent remote query");
                println!("Local replay: delayed local filtering without remote search passed");
                cx.update(|cx| cx.quit());
            }).detach();
        });
    }

    #[cfg(windows)]
    fn capture_window_bmp(
        window_handle: &gpui_kit::AnyWindowHandle,
        path: &std::path::Path,
        cx: &mut gpui_kit::AsyncApp,
    ) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows::Win32::Foundation::{HWND, RECT};
        use windows::Win32::Graphics::Gdi::{
            CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
            ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        };
        use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

        #[link(name = "user32")]
        extern "system" {
            fn PrintWindow(
                hwnd: *mut std::ffi::c_void,
                hdc: *mut std::ffi::c_void,
                flags: u32,
            ) -> i32;
        }
        const PW_RENDERFULLCONTENT: u32 = 2;

        let hwnd = cx.update(|cx| {
            window_handle
                .update(cx, |_, window, _| {
                    let Ok(handle) = HasWindowHandle::window_handle(window) else {
                        return None;
                    };
                    match handle.as_raw() {
                        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
                        _ => None,
                    }
                })
                .ok()
                .flatten()
        });
        let Some(hwnd_raw) = hwnd else {
            return;
        };
        let hwnd = HWND(hwnd_raw as _);
        unsafe {
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_err() {
                return;
            }
            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;
            if width <= 0 || height <= 0 {
                return;
            }
            let screen_dc = GetDC(None);
            let mem_dc = CreateCompatibleDC(Some(screen_dc));
            let bitmap = CreateCompatibleBitmap(screen_dc, width, height);
            let old = SelectObject(mem_dc, bitmap.into());
            let printed = PrintWindow(hwnd.0, mem_dc.0, PW_RENDERFULLCONTENT);
            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: height,
                    biPlanes: 1,
                    biBitCount: 24,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let stride = ((width * 3 + 3) & !3) as usize;
            let mut pixels = vec![0u8; stride * height as usize];
            let rows = if printed != 0 {
                GetDIBits(
                    mem_dc,
                    bitmap,
                    0,
                    height as u32,
                    Some(pixels.as_mut_ptr().cast()),
                    &mut bmi,
                    DIB_RGB_COLORS,
                )
            } else {
                0
            };
            SelectObject(mem_dc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            if rows == 0 {
                return;
            }
            let file_size = 54u32 + pixels.len() as u32;
            let mut bmp = Vec::with_capacity(file_size as usize);
            bmp.extend_from_slice(b"BM");
            bmp.extend_from_slice(&file_size.to_le_bytes());
            bmp.extend_from_slice(&0u32.to_le_bytes());
            bmp.extend_from_slice(&54u32.to_le_bytes());
            bmp.extend_from_slice(&40u32.to_le_bytes());
            bmp.extend_from_slice(&width.to_le_bytes());
            bmp.extend_from_slice(&height.to_le_bytes());
            bmp.extend_from_slice(&1u16.to_le_bytes());
            bmp.extend_from_slice(&24u16.to_le_bytes());
            bmp.extend_from_slice(&0u32.to_le_bytes());
            bmp.extend_from_slice(&(pixels.len() as u32).to_le_bytes());
            bmp.extend_from_slice(&0i32.to_le_bytes());
            bmp.extend_from_slice(&0i32.to_le_bytes());
            bmp.extend_from_slice(&0u32.to_le_bytes());
            bmp.extend_from_slice(&0u32.to_le_bytes());
            bmp.extend_from_slice(&pixels);
            let _ = std::fs::write(path, bmp);
        }
    }

    #[cfg(not(windows))]
    fn capture_window_bmp(
        _window_handle: &gpui_kit::AnyWindowHandle,
        _path: &std::path::Path,
        _cx: &mut gpui_kit::AsyncApp,
    ) {
    }
}
