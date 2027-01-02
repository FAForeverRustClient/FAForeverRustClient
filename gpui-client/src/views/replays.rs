//! Native replay vault, local library and live games.

pub(in crate::views) mod analysis;
pub(in crate::views) mod columns;
mod detail;
mod filters;
mod friend;
mod live;
pub(in crate::views) mod roster;
mod rows;
mod saved;
mod search;
pub(crate) mod slider;
mod slots;
pub(crate) mod starting;
mod tags;
mod validity;
mod watched;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::controls::Button;
use faf_domain::protocol::map_generator::{is_generated_map, GENERATED_MAP_PREFIX};
use faf_domain::state::replays::{OnlineLookup, ReplayDownloadStatus};
use faf_domain::state::settings::{BrowsingPreferencesPatch, CustomGameView, ReplayNote};
use faf_domain::state::*;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable, Selectable, Sizable, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, HeldChanges, LocalReplayLibrary, Slice, StateChanged};
use crate::directory::Profiles;
use crate::i18n::{t, t_args};
use crate::theme::tokens;
use crate::views::{
    maps::vault,
    play::maps::{MapIndex, PreviewCache},
    saved_searches,
};

const SOURCES: [(ReplaysSection, &str); 3] = [
    (ReplaysSection::Live, "replays.source.live"),
    (ReplaysSection::Online, "replays.source.online"),
    (ReplaysSection::Local, "replays.source.local"),
];
const LOCAL_PAGE: usize = 100;
const LOCAL_BATCH: u32 = 360;
/// How often lobby events may draw the local list again, for its ages.
const AGES_EVERY: std::time::Duration = std::time::Duration::from_secs(10);

/// A replay another view asked to see: opened once the vault has found it.
#[derive(Default)]
struct ReplayRequest(Option<i32>);

impl Global for ReplayRequest {}

/// Opens the Replays tab on the vault with this search.
pub(in crate::views) fn search_vault(core: &Entity<Core>, query: ReplayQuery, cx: &App) {
    let core = core.read(cx);
    core.dispatch(ReplayCommand::SearchVault {
        query: Box::new(query),
    });
    // The search is the vault's: on Live or Local it would sit unread.
    core.dispatch(NavCommand::SelectReplaysSection {
        section: ReplaysSection::Online,
    });
    core.dispatch(NavCommand::Select { tab: Tab::Replays });
}

/// Opens the Replays tab on one replay and, once it is found, its details.
pub(in crate::views) fn show_replay(core: &Entity<Core>, uid: i32, cx: &mut App) {
    cx.set_global(ReplayRequest(Some(uid)));
    let query = ReplayQuery {
        replay_id: uid.to_string(),
        ..Default::default()
    };
    search_vault(core, query, cx);
}

/// View-side snapshot of replay slices refreshed only on state notifications so
/// `render`, `body`, and `render_row` never acquire the shared `AppState` lock
/// or deep-clone unchanged replay records.
#[derive(Default)]
struct ReplaysSnapshot {
    pub online: Vec<Arc<VaultReplay>>,
    pub live: Vec<Arc<Game>>,
    pub vault_status: VaultStatus,
    pub local_status: VaultStatus,
    pub playback_status: ReplayStatus,
    pub last_warning: Option<String>,
    pub live_tracking: Option<LiveReplayTracking>,
    pub download_status: ReplayDownloadStatus,
    pub vault_has_more: bool,
    pub vault_total_pages: Option<i32>,
    pub vault_total_records: Option<i32>,
    pub lobby_status: LobbyStatus,
    pub maps_vault_status: MapListStatus,
    pub coop_missions: Vec<CoopMission>,
    pub resolved_maps: HashMap<i32, String>,
    pub online_lookups: HashMap<i32, Arc<VaultReplay>>,
    pub known_lookups: HashSet<i32>,
    pub installed_map_sizes: HashMap<String, (i32, i32)>,
    pub decoded_map_sizes: HashMap<String, i32>,
    pub roster_style: roster::RosterStyleSnapshot,
    /// Held on Live only, for the ratings of the players on its cards.
    pub live_profiles: Option<Rc<Profiles>>,
}

struct PreparedEntry {
    pub item: rows::ReplayItem,
    pub preview: rows::PreviewData,
    pub live_map_size: Option<String>,
    pub teams: Rc<Vec<roster::Team>>,
    pub host_color: Option<Hsla>,
    pub lookup_uid: Option<i32>,
    pub group: Option<(String, usize)>,
}

/// Bounded per-page cache of prepared replay rows/cards. Cleared on any data,
/// source, layout, account, theme, or language change, and capped to the
/// currently displayed page length.
#[derive(Default)]
struct PreparedRowCache {
    pub entries: HashMap<usize, PreparedEntry>,
    pub theme_key: Option<(Hsla, Hsla, Hsla)>,
    pub language: String,
    #[cfg(test)]
    pub builds: usize,
    #[cfg(test)]
    pub hits: usize,
}

impl PreparedRowCache {
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn sync_environment(&mut self, theme_key: (Hsla, Hsla, Hsla), language: &str) {
        if self.theme_key != Some(theme_key) || self.language != language {
            self.entries.clear();
            self.theme_key = Some(theme_key);
            self.language.clear();
            self.language.push_str(language);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct LocalSearchKey {
    generation: u64,
    account: Option<i32>,
    revision: u64,
}

impl LocalSearchKey {
    fn accepts(self, result: Self, source: ReplaysSection, active: bool) -> bool {
        active && source == ReplaysSection::Local && self == result
    }
}

pub struct ReplaysView {
    core: Entity<Core>,
    source: ReplaysSection,
    active: bool,
    held: HeldChanges,
    offline: bool,
    auth_account: Option<i32>,
    /// The results bar's "Game result" switch, for the online results.
    show_results: bool,
    online_form: search::Form,
    online_query: ReplayQuery,
    online_request: Option<ReplayQuery>,
    online_started: bool,
    filter_search: Option<Task<()>>,
    #[cfg(test)]
    filter_dispatch_count: usize,
    local_form: search::Form,
    local_filters: search::LocalFilters,
    local_page: usize,
    local_matches: Vec<usize>,
    local_watched: Vec<usize>,
    local_limit: u32,
    local_game_running: bool,
    local_rescan: Option<Task<()>>,
    /// When a lobby event last drew the local list again.
    ages_drawn: std::time::Instant,
    /// Latest local replay library revision observed from `Core`.
    local_library: Arc<LocalReplayLibrary>,
    /// Exact library revision that `local_matches`, `local_watched`, and
    /// `displayed` index into.
    displayed_library: Arc<LocalReplayLibrary>,
    replay_notes: Arc<Vec<ReplayNote>>,
    local_search_gen: u64,
    local_search_task: Option<Task<()>>,
    live: live::Live,
    watched: Entity<watched::Watched>,
    local_watched_only: bool,
    local_watched_count: usize,
    displayed: Vec<usize>,
    snapshot: ReplaysSnapshot,
    row_cache: PreparedRowCache,
    total: usize,
    matching: usize,
    grid: vault::Grid,
    grid_columns: Option<usize>,
    /// A rewind asked for before the rows it is for reached the list, applied
    /// again once they have.
    rewind_pending: std::cell::Cell<bool>,
    page_scroll: ScrollHandle,
    pager_jump: Entity<InputState>,
    columns: columns::Columns,
    row_click: Option<Task<()>>,
    maps: MapIndex,
    art: PreviewCache,
    layout: CustomGameView,
    pending_maps: HashSet<i32>,
    _subscriptions: [Subscription; 4],
}

impl ReplaysView {
    pub fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let online_form = search::Form::new(ReplaysSection::Online, window, cx);
        let local_form = search::Form::new(ReplaysSection::Local, window, cx);
        let live = live::Live::new(&core, window, cx);
        let live_subscription = cx.subscribe_in(&live.search, window, |this, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.live_filter_changed(cx);
            }
        });
        let state_subscription = cx.subscribe_in(&core, window, |this, _, event, window, cx| {
            this.refresh(event, window, cx);
        });
        let watched = cx.new(|_| watched::Watched::load());
        let watched_subscription = cx.observe(&watched, |view, _, cx| {
            if view.source == ReplaysSection::Local {
                view.refresh_watched_current(cx);
                view.maybe_read_local_headers(cx);
            }
            cx.notify();
        });
        let pager_jump = vault::pager_input(window, cx);
        let jump_subscription =
            cx.subscribe_in(&pager_jump, window, |this, input, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. })
                    && input.update(cx, |state, cx| {
                        state.marked_text_range(window, cx).is_none()
                    })
                {
                    let total = match this.source {
                        ReplaysSection::Local => {
                            Some(this.matching.div_ceil(LOCAL_PAGE).max(1) as u32)
                        }
                        ReplaysSection::Online => this
                            .snapshot
                            .vault_total_pages
                            .and_then(|p| u32::try_from(p).ok())
                            .filter(|&p| p > 0),
                        ReplaysSection::Live => None,
                    };
                    let raw = input.read(cx).value().to_string();
                    if let Some(target) = vault::parse_jump_page(&raw, total) {
                        this.change_page(target, cx);
                    }
                    input.update(cx, |state, cx| state.set_value("", window, cx));
                }
            });
        let initial_local = core.read(cx).local_replays();
        let mut view = Self {
            core,
            source: ReplaysSection::Online,
            active: false,
            held: HeldChanges::default(),
            offline: false,
            auth_account: None,
            show_results: false,
            online_form,
            online_query: ReplayQuery::default(),
            online_request: None,
            online_started: false,
            filter_search: None,
            #[cfg(test)]
            filter_dispatch_count: 0,
            local_form,
            local_filters: search::LocalFilters::default(),
            local_page: 0,
            local_matches: Vec::new(),
            local_watched: Vec::new(),
            local_limit: LOCAL_BATCH,
            local_game_running: false,
            local_rescan: None,
            ages_drawn: std::time::Instant::now(),
            local_library: Arc::clone(&initial_local),
            displayed_library: initial_local,
            replay_notes: Arc::new(Vec::new()),
            local_search_gen: 0,
            local_search_task: None,
            live,
            watched,
            local_watched_only: false,
            local_watched_count: 0,
            displayed: Vec::new(),
            snapshot: ReplaysSnapshot::default(),
            row_cache: PreparedRowCache::default(),
            total: 0,
            matching: 0,
            grid: vault::Grid::default(),
            grid_columns: None,
            rewind_pending: std::cell::Cell::new(false),
            page_scroll: ScrollHandle::new(),
            pager_jump,
            columns: columns::Columns::default(),
            row_click: None,
            maps: MapIndex::default(),
            art: PreviewCache::default(),
            layout: CustomGameView::Tiles,
            pending_maps: HashSet::new(),
            _subscriptions: [
                live_subscription,
                state_subscription,
                watched_subscription,
                jump_subscription,
            ],
        };
        view.refresh(&StateChanged([Slice::All].into()), window, cx);
        if !view.offline {
            view.send(MapsCommand::LoadVault, cx);
            view.send(CoopCommand::LoadCatalog, cx);
            view.send(ReplayCommand::LoadFeaturedMods, cx);
            view.send(LeaderboardCommand::LoadCatalog, cx);
        }
        view
    }

    fn refresh(&mut self, event: &StateChanged, window: &mut Window, cx: &mut Context<Self>) {
        let nav = event.touches(Slice::Nav) || event.touches(Slice::Auth);
        let mut replays = event.touches(Slice::Replays);
        let mut maps = event.touches(Slice::Maps);
        let mut settings = event.touches(Slice::Settings);
        let mut lobby = event.touches(Slice::Lobby);
        let mut social = event.touches(Slice::Social);
        let mut mods = event.touches(Slice::Mods);
        let mut coop = event.touches(Slice::Coop);
        let mut map_generator = event.touches(Slice::MapGenerator);
        let other_relevant = event.touches(Slice::Leaderboard)
            || event.touches(Slice::Install)
            || coop
            || map_generator;

        let was_active = self.active;
        if !nav && !was_active {
            self.held.hold(event);
            return;
        }

        let next_active = if nav {
            self.core
                .read(cx)
                .read(|state| state.nav.active_tab == Tab::Replays)
        } else {
            was_active
        };

        if !next_active {
            self.held.hold(event);
            if was_active {
                self.active = false;
                self.filter_search = None;
                self.row_click = None;
                cx.set_global(ReplayRequest(None));
                self.local_game_running = false;
                self.local_rescan = None;
                self.local_search_gen = self.local_search_gen.wrapping_add(1);
                self.local_search_task = None;
                self.live.set_active(false, &self.core, window, cx);
                cx.notify();
            }
            return;
        }

        let became_active = !was_active && next_active;
        let mut flushed_other = false;
        if let Some(held) = became_active.then(|| self.held.take()).flatten() {
            replays |= held.touches(Slice::Replays);
            maps |= held.touches(Slice::Maps);
            settings |= held.touches(Slice::Settings);
            lobby |= held.touches(Slice::Lobby);
            social |= held.touches(Slice::Social);
            mods |= held.touches(Slice::Mods);
            coop |= held.touches(Slice::Coop);
            map_generator |= held.touches(Slice::MapGenerator);
            flushed_other = held.touches(Slice::Leaderboard)
                || held.touches(Slice::Install)
                || held.touches(Slice::Coop)
                || held.touches(Slice::MapGenerator);
        }

        let local_lobby = lobby && next_active && self.source == ReplaysSection::Local;
        // The lobby reports every change to any open game. Only the running ones
        // and the connection are on the Live page.
        let mut live = self.source == ReplaysSection::Live && (social || mods);
        let live_lobby = self.source == ReplaysSection::Live && lobby;
        // A friend or foe change also affects cached name colors with flags off.
        let roster_changed = social
            && (self.snapshot.roster_style.show_flags
                || self
                    .core
                    .read(cx)
                    .read(|state| self.snapshot.roster_style.relationships_changed(state)));
        if !(nav
            || became_active
            || replays
            || maps
            || settings
            || live
            || live_lobby
            || local_lobby
            || roster_changed
            || other_relevant
            || flushed_other)
        {
            return;
        }
        let previous = self.source;
        let was_offline = self.offline;
        let previous_account = self.auth_account;
        let previous_layout = self.layout;
        let mut maps_changed = false;
        let mut notes_changed = false;
        let mut online_vault_changed = false;
        let mut resolved_maps_changed = false;
        let next_local = self.core.read(cx).local_replays();
        let local_library_changed = next_local.revision != self.local_library.revision
            || !Arc::ptr_eq(&next_local, &self.local_library);
        if local_library_changed {
            self.local_library = next_local;
        }
        let core = self.core.read(cx);
        let (active, executed, game_running) = core.read(|state| {
            if nav {
                self.offline = state.auth.mode == AuthMode::Offline;
                self.auth_account = state.auth.player.as_ref().map(|player| player.id);
                if previous_account != self.auth_account || was_offline != self.offline {
                    // Rehydrate from the new session before building any rows. Auth
                    // changes need not arrive together with a replay/settings event.
                    self.snapshot = ReplaysSnapshot::default();
                    replays = true;
                    settings = true;
                    maps = true;
                    coop = true;
                    map_generator = true;
                }
                self.source = if self.offline {
                    ReplaysSection::Local
                } else {
                    state.nav.replays_section
                };
            }
            if maps {
                maps_changed = self.maps.refresh(&state.maps.vault);
                self.snapshot.maps_vault_status = state.maps.vault_status.clone();
                self.snapshot.installed_map_sizes.clear();
                for map in &state.maps.installed {
                    let (w, h) = crate::views::play::maps::playable_cells(map)
                        .unwrap_or((map.width, map.height));
                    if w > 0 && h > 0 {
                        let folder = map.folder_name.trim().to_lowercase();
                        self.snapshot
                            .installed_map_sizes
                            .insert(folder.clone(), (w, h));
                        let base = faf_domain::state::maps::base_folder_name(&folder);
                        self.snapshot
                            .installed_map_sizes
                            .entry(base)
                            .or_insert((w, h));
                    }
                }
            }
            if map_generator {
                self.snapshot.decoded_map_sizes = state
                    .map_generator
                    .decoded
                    .iter()
                    .map(|(k, v)| (k.clone(), v.map_size as i32))
                    .collect();
            }
            if coop {
                self.snapshot.coop_missions = state.coop.missions.clone();
            }
            if replays {
                let r = &state.replays;
                self.snapshot.vault_status = r.vault_status.clone();
                self.snapshot.local_status = r.local_status.clone();
                self.snapshot.playback_status = r.status.clone();
                self.snapshot.last_warning = r.last_warning.clone();
                self.snapshot.live_tracking = r.live_tracking.clone();
                self.snapshot.download_status = r.download_status.clone();
                self.snapshot.vault_has_more = r.vault_has_more;
                self.snapshot.vault_total_pages = r.vault_total_pages;
                self.snapshot.vault_total_records = r.vault_total_records;
                if self.snapshot.resolved_maps != r.resolved_maps {
                    self.snapshot.resolved_maps.clone_from(&r.resolved_maps);
                    resolved_maps_changed = true;
                }
                self.snapshot.known_lookups.clear();
                self.snapshot.online_lookups.retain(|uid, _| {
                    matches!(r.online_lookups.get(uid), Some(OnlineLookup::Found(_)))
                });
                for (&uid, lookup) in &r.online_lookups {
                    match lookup {
                        OnlineLookup::Loading | OnlineLookup::Missing => {
                            self.snapshot.known_lookups.insert(uid);
                        }
                        OnlineLookup::Found(found) => {
                            self.snapshot.known_lookups.insert(uid);
                            let keep = self
                                .snapshot
                                .online_lookups
                                .get(&uid)
                                .is_some_and(|existing| existing.as_ref() == found.as_ref());
                            if !keep {
                                self.snapshot
                                    .online_lookups
                                    .insert(uid, Arc::new((**found).clone()));
                            }
                        }
                        OnlineLookup::Failed { .. } => {}
                    }
                }
                let vault_differs = self.snapshot.online.len() != r.vault.len()
                    || self
                        .snapshot
                        .online
                        .iter()
                        .zip(&r.vault)
                        .any(|(old, new)| old.as_ref() != new);
                if vault_differs {
                    let old_by_uid: HashMap<i32, Arc<VaultReplay>> = self
                        .snapshot
                        .online
                        .drain(..)
                        .map(|item| (item.uid, item))
                        .collect();
                    self.snapshot.online = r
                        .vault
                        .iter()
                        .map(|replay| {
                            old_by_uid
                                .get(&replay.uid)
                                .filter(|old| old.as_ref() == replay)
                                .cloned()
                                .unwrap_or_else(|| Arc::new(replay.clone()))
                        })
                        .collect();
                    online_vault_changed = true;
                }
            }
            if nav || lobby {
                live |= live_lobby && self.snapshot.lobby_status != state.lobby.status;
                self.snapshot.lobby_status = state.lobby.status;
                let games = &state.lobby.live_games;
                let same = self.snapshot.live.len() == games.len()
                    && self
                        .snapshot
                        .live
                        .iter()
                        .zip(games)
                        .all(|(old, new)| old.as_ref() == new);
                if !same
                    && self.source == ReplaysSection::Live
                    && (lobby
                        || previous != self.source
                        || became_active
                        || previous_account != self.auth_account)
                {
                    live |= live_lobby;
                    let old_by_id: HashMap<i32, Arc<Game>> = self
                        .snapshot
                        .live
                        .drain(..)
                        .map(|game| (game.id, game))
                        .collect();
                    self.snapshot.live = games
                        .iter()
                        .map(|game| {
                            old_by_id
                                .get(&game.id)
                                .filter(|old| old.as_ref() == game)
                                .cloned()
                                .unwrap_or_else(|| Arc::new(game.clone()))
                        })
                        .collect();
                }
            }
            if self.source == ReplaysSection::Live && (nav || mods) {
                self.live.mod_ranks = state
                    .mods
                    .vault
                    .iter()
                    .map(|entry| (entry.uid.to_ascii_lowercase(), entry.ranked))
                    .collect();
            }
            if settings && self.replay_notes.as_ref() != &state.settings.social.replay_notes {
                self.replay_notes = Arc::new(state.settings.social.replay_notes.clone());
                notes_changed = true;
            }
            if settings || social || nav {
                self.snapshot.roster_style = roster::RosterStyleSnapshot::from_state(state);
            }
            if self.source == ReplaysSection::Live {
                if social || nav || became_active || self.snapshot.live_profiles.is_none() {
                    let old = self.snapshot.live_profiles.take().unwrap_or_default();
                    self.snapshot.live_profiles = Some(Profiles::snapshot(
                        &core.directory,
                        &state.social.players,
                        &old,
                    ));
                }
            } else {
                self.snapshot.live_profiles = None;
            }
            self.layout = if self.source == ReplaysSection::Live {
                state.settings.browsing.live_replay_view
            } else {
                state.settings.browsing.replays_view
            };
            (
                next_active,
                (replays && state.replays.vault_query != self.online_query)
                    .then(|| state.replays.vault_query.clone()),
                matches!(
                    state.lobby.join,
                    JoinState::Launched { .. } | JoinState::InGame
                ),
            )
        });
        let account_changed = previous_account != self.auth_account || was_offline != self.offline;
        if account_changed {
            self.local_search_gen = self.local_search_gen.wrapping_add(1);
            self.local_search_task = None;
            self.pending_maps.clear();
            self.live.reset_lookups();
            self.online_started = false;
        }
        // Never interpret Online or Live indices as Local indices while the
        // first background query is still running.
        if account_changed || previous != self.source {
            self.filter_search = None;
            self.displayed.clear();
            self.local_matches.clear();
            self.local_watched.clear();
            self.local_watched_count = 0;
            self.matching = 0;
            self.total = 0;
            self.row_click = None;
        }
        if self.source != ReplaysSection::Local || account_changed {
            self.displayed_library = Arc::clone(&self.local_library);
        }
        self.active = active;
        if previous != self.source || !active {
            self.row_click = None;
            self.row_cache.clear();
            if self.source != ReplaysSection::Live {
                self.snapshot.live.clear();
            }
        }
        if previous_layout != self.layout {
            self.row_cache.clear();
        }
        if nav {
            self.live.set_active(
                active && self.source == ReplaysSection::Live,
                &self.core,
                window,
                cx,
            );
        }
        if let Some(query) = executed {
            let mut prior_filters = self.online_query.clone();
            prior_filters.page = query.page;
            prior_filters.page_size = query.page_size;
            if prior_filters != query && self.online_request.as_ref() != Some(&query) {
                self.filter_search = None;
                self.online_form.sync_online(&query, window, cx);
            }
            self.online_query = query;
            self.online_request = None;
            if self.source == ReplaysSection::Online {
                self.rewind();
            }
        }
        if active && (nav || replays) {
            match self.source {
                ReplaysSection::Local if nav && (!was_active || previous != self.source) => {
                    self.scan_local(cx)
                }
                ReplaysSection::Online if nav && !self.online_started => {
                    self.online_started = true;
                    // Player and map searches can arrive with navigation without
                    // setting ReplayRequest, which only tracks opening a detail.
                    cx.defer_in(window, |this, window, cx| this.start_online(window, cx));
                }
                ReplaysSection::Online
                    if online_vault_changed
                        || resolved_maps_changed
                        || became_active
                        || previous != self.source =>
                {
                    self.resolve_online_maps(cx)
                }
                _ => {}
            }
        }
        if active && self.source == ReplaysSection::Local {
            if game_running {
                self.local_rescan = None;
            } else if local_lobby && self.local_game_running {
                self.local_rescan = Some(cx.spawn(async |view, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(2))
                        .await;
                    let _ = view.update(cx, |view, cx| view.scan_local(cx));
                }));
            }
            self.local_game_running = game_running;
        } else {
            self.local_game_running = false;
            self.local_rescan = None;
        }
        if previous != self.source {
            self.rewind();
        }
        let results_changed = previous != self.source
            || account_changed
            || match self.source {
                ReplaysSection::Online => {
                    online_vault_changed
                        || (replays && self.displayed.len() != self.snapshot.online.len())
                }
                ReplaysSection::Local => {
                    // Leaving the tab cancels an outstanding query. Resume it
                    // even if the replay revision stayed the same. A pending
                    // revision alone must not restart work on every lobby tick.
                    became_active
                        || local_library_changed
                        || (maps_changed && self.local_filters.uses_map_names())
                        || (notes_changed && self.local_filters.uses_notes())
                }
                ReplaysSection::Live => became_active || live || maps_changed,
            };
        if results_changed {
            self.rebuild(cx);
        } else if replays
            || maps
            || local_library_changed
            || settings
            || live
            || roster_changed
            || coop
            || map_generator
        {
            self.row_cache.clear();
            if self.source == ReplaysSection::Local && (maps_changed || settings) {
                // Map labels and layout can change without affecting the sorted order.
                self.grid_columns = None;
            }
        }
        if active && self.source == ReplaysSection::Local && replays {
            self.maybe_read_local_headers(cx);
        }
        if active && self.source == ReplaysSection::Online && (nav || replays) {
            self.open_requested(window, cx);
        }
        // The local cards say how long ago a game was played.
        let ages_due = local_lobby && self.ages_drawn.elapsed() >= AGES_EVERY;
        if ages_due {
            self.ages_drawn = std::time::Instant::now();
        }
        let ui_changed = previous != self.source
            || was_offline != self.offline
            || account_changed
            || results_changed
            || replays
            || maps
            || local_library_changed
            || settings
            || live
            || other_relevant
            || flushed_other
            || ages_due
            || roster_changed;
        if ui_changed {
            cx.notify();
        }
    }

    /// Opens the details of the replay another view asked for (`show_replay`)
    /// when its search has answered, and forgets it when nothing was found.
    fn open_requested(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(uid) = cx
            .try_global::<ReplayRequest>()
            .and_then(|request| request.0)
        else {
            return;
        };
        if self.online_query.replay_id != uid.to_string() {
            return;
        }
        let found = match self.snapshot.vault_status {
            VaultStatus::Ready => self
                .snapshot
                .online
                .iter()
                .find(|row| row.uid == uid)
                .cloned(),
            VaultStatus::Failed { .. } => None,
            _ => return,
        };
        cx.set_global(ReplayRequest(None));
        if let Some(replay) = found {
            cx.defer_in(window, move |this, window, cx| {
                this.open_detail(rows::ReplayItem::Online(replay), window, cx);
            });
        }
    }

    fn send(&self, command: impl Into<faf_domain::AppCommand>, cx: &App) {
        self.core.read(cx).dispatch(command);
    }

    fn patch(&self, patch: BrowsingPreferencesPatch, cx: &App) {
        self.send(
            SettingsCommand::PatchBrowsing {
                patch: Box::new(patch),
            },
            cx,
        );
    }

    fn start_online(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.source != ReplaysSection::Online {
            self.online_started = false;
            return;
        }
        let initial = self.core.read(cx).read(|state| {
            if state.replays.vault_status != VaultStatus::Idle {
                return None;
            }
            let player = state
                .auth
                .player
                .as_ref()
                .map(|player| player.name.clone())
                .unwrap_or_else(|| state.settings.browsing.replay_vault_player.clone());
            let after = if player.is_empty() {
                String::new()
            } else {
                filters::near_date(365)
            };
            Some(ReplayQuery {
                player,
                after,
                ..ReplayQuery::default()
            })
        });
        if let Some(query) = initial {
            self.online_form.sync_online(&query, window, cx);
            self.search_online(query, cx);
        } else {
            self.resolve_online_maps(cx);
        }
    }

    fn resolve_online_maps(&mut self, cx: &App) {
        let candidates = self
            .snapshot
            .online
            .iter()
            .filter(|replay| replay.replay_available && incomplete_vault_map(&replay.map))
            .map(|replay| replay.uid);
        let uids = map_requests(
            &mut self.pending_maps,
            candidates,
            &self.snapshot.resolved_maps,
        );
        if !uids.is_empty() {
            self.send(ReplayCommand::ResolveMaps { uids }, cx);
        }
    }

    /// Keep invalid bounds visible rather than silently dropping them in quick
    /// actions, manual submission, or the debounced search.
    fn select_advanced_tab(
        &mut self,
        online: bool,
        tab: search::AdvancedTab,
        cx: &mut Context<Self>,
    ) {
        // Presentation only: preserve the entire draft and pending debounce.
        self.form_mut(online).advanced_tab = tab;
        cx.notify();
    }

    fn ensure_valid_online_search(&mut self, cx: &mut Context<Self>) -> bool {
        self.ensure_valid_search(true, cx)
    }

    fn ensure_valid_search(&mut self, online: bool, cx: &mut Context<Self>) -> bool {
        let form = self.form_mut(online);
        if let Some(tab) = form.invalid_tab(cx) {
            form.advanced = true;
            form.advanced_tab = tab;
            cx.notify();
            return false;
        }
        true
    }

    /// Replacing this task cancels the last timer. Hydration uses silent
    /// InputState::set_value/SliderState::set_value; only user edit handlers
    /// call this method.
    fn queue_filter_search(&mut self, online: bool, cx: &mut Context<Self>) {
        let source = if online {
            ReplaysSection::Online
        } else {
            ReplaysSection::Local
        };
        if !self.active || self.source != source {
            return;
        }
        self.filter_search = Some(cx.spawn(async move |owner, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(1))
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.filter_search = None;
                if !view.active || view.source != source {
                    return;
                }
                if online {
                    if !view.ensure_valid_online_search(cx) {
                        return;
                    }
                    let query = view.online_draft(cx);
                    let mut current = view
                        .online_request
                        .clone()
                        .unwrap_or_else(|| view.online_query.clone());
                    current.page = query.page;
                    if query != current {
                        view.commit_online_search(query, cx);
                    }
                } else if view.local_form.draft_valid(cx)
                    && view.local_form.local_filters(cx) != view.local_filters
                {
                    view.apply_local_search(cx);
                }
            });
        }));
    }

    fn run_search(&mut self, cx: &mut Context<Self>) {
        self.filter_search = None;
        if !self.ensure_valid_online_search(cx) {
            return;
        }
        let query = self.online_draft(cx);
        self.commit_online_search(query, cx);
    }

    fn commit_online_search(&mut self, query: ReplayQuery, cx: &mut Context<Self>) {
        if query.player
            != self
                .core
                .read(cx)
                .read(|state| state.settings.browsing.replay_vault_player.clone())
        {
            self.patch(
                BrowsingPreferencesPatch {
                    replay_vault_player: Some(query.player.clone()),
                    ..Default::default()
                },
                cx,
            );
        }
        self.search_online(query, cx);
    }

    fn online_draft(&self, cx: &App) -> ReplayQuery {
        let tags = self.online_form.tags(cx);
        ReplayQuery {
            replay_ids: self.ids_with_tags(&tags, cx),
            ..self.online_form.query(
                self.online_request.as_ref().unwrap_or(&self.online_query),
                cx,
            )
        }
    }

    fn ids_with_tags(&self, tags: &[String], cx: &App) -> Vec<String> {
        if tags.is_empty() {
            return Vec::new();
        }
        let ids: Vec<_> = self.core.read(cx).read(|state| {
            state
                .settings
                .social
                .replay_notes
                .iter()
                .filter(|note| {
                    note.replay_id > 0
                        && note
                            .tags
                            .iter()
                            .any(|tag| tags.contains(&tag.to_lowercase()))
                })
                .map(|note| note.replay_id.to_string())
                .collect()
        });
        if ids.is_empty() {
            vec![String::from("0")]
        } else {
            ids
        }
    }

    fn search_online(&mut self, query: ReplayQuery, cx: &App) {
        self.filter_search = None;
        self.dispatch_online(query, cx);
    }

    /// A page/sort action changes the already-applied result set. It must not
    /// cancel a separately pending filter edit or submit that draft early.
    fn dispatch_online(&mut self, query: ReplayQuery, cx: &App) {
        #[cfg(test)]
        {
            self.filter_dispatch_count += 1;
        }
        self.online_request = Some(query.clone());
        self.send(
            ReplayCommand::SearchVault {
                query: Box::new(query),
            },
            cx,
        );
    }

    fn retry_online(&mut self, cx: &App) {
        self.search_online(
            self.online_request
                .clone()
                .unwrap_or_else(|| self.online_query.clone()),
            cx,
        );
    }

    fn form_mut(&mut self, online: bool) -> &mut search::Form {
        if online {
            &mut self.online_form
        } else {
            &mut self.local_form
        }
    }

    fn clear_form(&mut self, online: bool, window: &mut Window, cx: &mut Context<Self>) {
        if online {
            let query = self.online_form.ordered(&ReplayQuery {
                page_size: self.online_query.page_size,
                ..Default::default()
            });
            self.online_form.sync_online(&query, window, cx);
            self.search_online(query, cx);
        } else {
            self.local_form.clear_local(window, cx);
            self.apply_local_search(cx);
        }
    }

    // Sort the current, already applied result set without submitting a
    // partially edited search. Its independent debounce task stays alive.
    fn apply_result_order(&mut self, online: bool, cx: &mut Context<Self>) {
        if online {
            let query = self
                .online_form
                .ordered(self.online_request.as_ref().unwrap_or(&self.online_query));
            self.dispatch_online(query, cx);
            cx.notify();
        } else {
            self.local_filters.set_order(&self.local_form);
            self.refresh_local_results(cx);
        }
    }

    fn apply_local_search(&mut self, cx: &mut Context<Self>) {
        self.filter_search = None;
        if !self.ensure_valid_search(false, cx) {
            return;
        }
        self.local_filters = self.local_form.local_filters(cx);
        self.refresh_local_results(cx);
    }

    fn refresh_local_results(&mut self, cx: &mut Context<Self>) {
        self.local_page = 0;
        self.rebuild(cx);
        self.rewind();
        self.maybe_read_local_headers(cx);
        cx.notify();
    }

    fn scan_local(&self, cx: &App) {
        self.send(
            ReplayCommand::LoadLocal {
                limit: self.local_limit,
            },
            cx,
        );
    }

    fn local_page(&mut self, page: usize, cx: &mut Context<Self>) {
        self.local_page = page;
        self.show_local_page();
        self.rewind();
        self.maybe_read_local_headers(cx);
        cx.notify();
    }

    fn show_local_page(&mut self) {
        let matches = if self.local_watched_only {
            &self.local_watched
        } else {
            &self.local_matches
        };
        self.matching = matches.len();
        let (page, rows) = local_page_rows(matches, self.local_page);
        self.local_page = page;
        self.displayed = rows.to_vec();
        self.row_cache.clear();
        self.grid_columns = None;
    }

    fn refresh_watched_current(&mut self, cx: &App) {
        let watched = self.watched.read(cx);
        let entries = &self.displayed_library.entries;
        self.local_watched.clear();
        self.local_watched
            .extend(self.local_matches.iter().copied().filter(|&i| {
                entries
                    .get(i)
                    .is_some_and(|row| watched.contains_local(row))
            }));
        self.local_watched_count = self.local_watched.len();
        self.show_local_page();
    }

    fn maybe_read_local_headers(&mut self, cx: &App) {
        if self.local_search_task.is_some() || self.snapshot.local_status != VaultStatus::Ready {
            return;
        }
        let unread_depth = self
            .displayed
            .iter()
            .filter(|&&index| {
                self.displayed_library
                    .entries
                    .get(index)
                    .is_some_and(|replay| replay.status == LocalReplayStatus::Unread)
            })
            .max()
            .map_or(0, |index| *index + 1);
        let next = next_local_limit(
            self.local_limit,
            self.total as u32,
            unread_depth as u32,
            (self.local_page + 1) * LOCAL_PAGE >= self.matching,
        );
        if let Some(next) = next {
            self.local_limit = next;
            self.scan_local(cx);
        }
    }

    fn pick_file(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.playback_busy(cx) {
            return;
        }
        let start = self
            .local_library
            .entries
            .first()
            .and_then(|replay| Path::new(&replay.path).parent().map(Path::to_path_buf));
        let mut pick = crate::file_picker::Pick::file(t("replays.search.openFile"))
            .filter(t("replays.source.aria"), &["fafreplay", "scfareplay"]);
        pick.start = start;
        crate::file_picker::pick(pick, window, cx, |view, path, _, cx| {
            if valid_replay_path(&path) && !view.playback_busy(cx) {
                if let Some(path) = path.to_str() {
                    view.send(
                        ReplayCommand::OpenFile {
                            path: path.to_owned(),
                        },
                        cx,
                    );
                }
            }
        });
    }

    fn playback_busy(&self, _cx: &App) -> bool {
        matches!(
            self.snapshot.playback_status,
            ReplayStatus::Connecting { .. }
        )
    }

    fn local_search_key(&self) -> LocalSearchKey {
        LocalSearchKey {
            generation: self.local_search_gen,
            account: self.auth_account,
            revision: self.local_library.revision,
        }
    }

    fn apply_local_search_result(
        &mut self,
        key: LocalSearchKey,
        library: Arc<LocalReplayLibrary>,
        matches: Vec<usize>,
        cx: &mut Context<Self>,
    ) {
        if !self
            .local_search_key()
            .accepts(key, self.source, self.active)
        {
            return;
        }
        self.local_search_task = None;
        self.displayed_library = library;
        self.total = self.displayed_library.entries.len();
        self.local_matches = matches;
        self.refresh_watched_current(cx);
        self.maybe_read_local_headers(cx);
        cx.notify();
    }

    fn rebuild(&mut self, cx: &mut Context<Self>) {
        self.grid_columns = None;
        self.row_cache.clear();
        match self.source {
            ReplaysSection::Online => {
                self.local_search_task = None;
                self.total = self.snapshot.online.len();
                self.matching = self.total;
                self.displayed = (0..self.total).collect();
            }
            ReplaysSection::Local => {
                let library = Arc::clone(&self.local_library);
                self.local_search_gen = self.local_search_gen.wrapping_add(1);
                let key = self.local_search_key();
                if library.entries.is_empty() {
                    self.local_search_task = None;
                    self.apply_local_search_result(key, library, Vec::new(), cx);
                    return;
                }
                let filters = self.local_filters.clone();
                let maps = self.maps.clone();
                let notes = Arc::clone(&self.replay_notes);
                let search_library = Arc::clone(&library);
                let bg = cx.background_spawn(async move {
                    filters.indices_with_notes(&search_library.entries, &maps, &notes)
                });
                self.local_search_task = Some(cx.spawn(async move |view, cx| {
                    let matches = bg.await;
                    let _ = view.update(cx, |this, cx| {
                        this.apply_local_search_result(key, library, matches, cx);
                    });
                }));
            }
            ReplaysSection::Live => {
                self.local_search_task = None;
                self.total = self.snapshot.live.len();
                let indices = self.live.indices(
                    &self.snapshot.live,
                    &self.snapshot.roster_style.friends,
                    &self.maps,
                );
                self.matching = indices.len();
                self.displayed = indices.into_iter().take(self.live.limit).collect();
            }
        }
    }

    fn rewind(&self) {
        self.rewind_pending.set(true);
        self.grid.list.scroll_to(ListOffset {
            item_ix: 0,
            offset_in_item: px(0.),
        });
    }

    fn sources(&self, cx: &mut Context<Self>) -> impl IntoElement {
        vault::source_row(
            SOURCES
                .into_iter()
                .filter(|(source, _)| !self.offline || *source == ReplaysSection::Local)
                .map(|(source, key)| {
                    let tab = vault::source_button(key, key, self.source == source, cx).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.send(NavCommand::SelectReplaysSection { section: source }, cx)
                        }),
                    );
                    vault::source_tab(tab, self.source == source, cx)
                })
                .collect::<Vec<_>>(),
            cx,
        )
        .id("replay-sources")
        .role(Role::Group)
        .aria_label(t("replays.source.aria"))
    }
}

impl Render for ReplaysView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let source = self.sources(cx);
        let search = match self.source {
            ReplaysSection::Online => {
                let current = saved_searches::any(&self.core, saved::ONLINE, cx)
                    .then(|| self.current_search(true, cx));
                self.online_form
                    .render(&self.core, true, current.as_deref(), window, cx)
            }
            ReplaysSection::Local => {
                let current = saved_searches::any(&self.core, saved::LOCAL, cx)
                    .then(|| self.current_search(false, cx));
                self.local_form
                    .render(&self.core, false, current.as_deref(), window, cx)
            }
            ReplaysSection::Live => self.live_panel(window, cx),
        };
        let body = self.body(window, cx);
        vault::page(
            source,
            search,
            body,
            &self.page_scroll,
            vault::list_at_top(&self.grid.list),
            cx,
        )
    }
}

fn local_page_rows(matches: &[usize], requested: usize) -> (usize, &[usize]) {
    let page = requested.min(matches.len().saturating_sub(1) / LOCAL_PAGE);
    (
        page,
        matches.chunks(LOCAL_PAGE).nth(page).unwrap_or_default(),
    )
}

fn next_local_limit(limit: u32, total: u32, unread_depth: u32, at_end: bool) -> Option<u32> {
    (limit < total && (unread_depth > limit || at_end)).then(|| {
        unread_depth
            .max(limit.saturating_add(LOCAL_BATCH))
            .min(total)
    })
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn valid_replay_path(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("fafreplay")
                || extension.eq_ignore_ascii_case("scfareplay")
        })
}

fn duration_text(seconds: i32) -> String {
    let seconds = seconds.max(0);
    let hours = seconds / 3600;
    let minutes = seconds / 60 % 60;
    if hours == 0 {
        format!("{minutes}:{:02}", seconds % 60)
    } else {
        format!("{hours}:{minutes:02}:{:02}", seconds % 60)
    }
}

/// Human-readable replay duration such as `1h 12m` or `32m 18s`, matching
/// `formatDuration` in `ui/src/shared/format/durations.ts`.
fn format_duration(seconds: i32) -> String {
    let total = seconds.max(0);
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    if hours > 0 {
        t_args(
            "duration.hoursMinutes",
            &[
                ("hours", &hours.to_string()),
                ("minutes", &minutes.to_string()),
            ],
        )
    } else {
        t_args(
            "duration.minutesSeconds",
            &[
                ("minutes", &minutes.to_string()),
                ("seconds", &format!("{:02}", total % 60)),
            ],
        )
    }
}

// The domain keeps a bounded cache, including empty results for failed lookups.
// Only suppress outstanding requests on this page so evicted names can be fetched again.
fn map_requests(
    pending: &mut HashSet<i32>,
    candidates: impl Iterator<Item = i32>,
    resolved: &HashMap<i32, String>,
) -> Vec<i32> {
    let mut next = HashSet::new();
    let requests = candidates
        .filter(|uid| !resolved.contains_key(uid) && next.insert(*uid) && !pending.contains(uid))
        .collect();
    *pending = next;
    requests
}

fn incomplete_vault_map(map: &str) -> bool {
    let map = map.trim();
    map.is_empty() || map.eq_ignore_ascii_case("unknown map") || generated_placeholder(map)
}

/// A generated map the vault lists without its full name: it has no preview
/// to fetch or draw, only the map generator's picture.
pub(super) fn generated_placeholder(map: &str) -> bool {
    let name = map.trim();
    name.eq_ignore_ascii_case("neroxis map generator")
        || (name
            .get(..GENERATED_MAP_PREFIX.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(GENERATED_MAP_PREFIX))
            && !is_generated_map(name))
}

#[cfg(test)]
mod tests {
    use super::{
        next_local_limit, search, LocalReplay, LocalReplayStatus, MapIndex, ReplaysSection,
    };

    #[test]
    fn replay_map_requests_follow_the_page_and_retry_after_eviction() {
        use super::{map_requests, HashMap, HashSet};
        let mut pending = HashSet::new();
        let mut resolved = HashMap::new();
        assert_eq!(
            map_requests(&mut pending, [1, 1, 2].into_iter(), &resolved),
            [1, 2]
        );
        assert!(map_requests(&mut pending, 1..=2, &resolved).is_empty());
        resolved.insert(1, "Map".into());
        resolved.insert(2, String::new());
        assert!(map_requests(&mut pending, 1..=2, &resolved).is_empty());
        assert!(pending.is_empty());
        for start in (3..603).step_by(100) {
            assert_eq!(
                map_requests(&mut pending, start..start + 100, &resolved).len(),
                100
            );
            assert_eq!(pending.len(), 100);
        }
        resolved.remove(&1);
        assert_eq!(map_requests(&mut pending, 1..=2, &resolved), [1]);
    }

    #[test]
    fn local_pages_preserve_sorted_indices_and_clamp_after_filtering() {
        use super::{local_page_rows, LOCAL_PAGE};
        let indices: Vec<_> = (0..2 * LOCAL_PAGE + 1).rev().collect();
        assert_eq!(
            local_page_rows(&indices, 1),
            (1, &indices[LOCAL_PAGE..2 * LOCAL_PAGE])
        );
        assert_eq!(
            local_page_rows(&indices, 9),
            (2, &indices[2 * LOCAL_PAGE..])
        );
        assert_eq!(
            local_page_rows(&indices[..LOCAL_PAGE], 2),
            (0, &indices[..LOCAL_PAGE])
        );
        assert_eq!(local_page_rows(&[], 3), (0, &[][..]));
    }

    #[test]
    fn local_replay_scanning_reads_ahead_when_a_filter_hides_unread_files() {
        assert_eq!(next_local_limit(360, 1200, 0, true), Some(720));
        assert_eq!(next_local_limit(360, 1200, 999, false), Some(999));
        assert_eq!(next_local_limit(360, 400, 400, false), Some(400));
        assert_eq!(next_local_limit(360, 1200, 359, false), None);
        assert_eq!(next_local_limit(360, 359, 359, true), None);
    }

    #[test]
    fn local_library_snapshot_search_matches_baseline_across_filters_and_ties() {
        use faf_domain::state::replays::{LocalReplayPlayer, LocalReplayTeam};
        use faf_domain::state::settings::{ReplayNote, SocialPreferences};

        let make = |i: u32, title: &str, map: &str, mod_name: &str, time: u32| LocalReplay {
            path: format!("C:/Replays/Game_{i}.fafreplay"),
            file_name: format!("Game_{i}.fafreplay"),
            uid: (!i.is_multiple_of(5)).then_some(1000 + i as i32),
            map: map.into(),
            mod_name: mod_name.into(),
            title: title.into(),
            recorder: if i.is_multiple_of(2) {
                "Alice".into()
            } else {
                "Bob".into()
            },
            start_time: Some(time),
            duration_seconds: Some((i % 60) as i32 * 60),
            modified_time: time,
            file_size_bytes: 100_000 + (i % 3) * 50_000,
            num_players: if i.is_multiple_of(2) { 2 } else { 4 },
            teams: vec![LocalReplayTeam {
                team: "2".into(),
                players: vec![
                    LocalReplayPlayer {
                        name: if i % 4 == 1 {
                            "[FAF]StormLord".into()
                        } else {
                            format!("Player_{i}")
                        },
                        faction: Some(1),
                        rating: Some(1200 + (i % 400) as i32),
                        ai: false,
                        country: None,
                        start_spot: Some(1 + (i % 4) as i32),
                    },
                    LocalReplayPlayer {
                        name: "Éric".into(),
                        faction: Some(2),
                        rating: Some(1500),
                        ai: false,
                        country: None,
                        start_spot: Some(2),
                    },
                ],
            }],
            average_rating: Some(1350 + (i % 300) as i32),
            sim_mods: if i.is_multiple_of(3) {
                vec!["Total Mayhem".into()]
            } else {
                vec![]
            },
            status: LocalReplayStatus::Complete,
            watchable: !i.is_multiple_of(7),
            game_version: Some(3820),
        };

        let raw: Vec<LocalReplay> = (0..40)
            .map(|i| {
                make(
                    i,
                    if i.is_multiple_of(3) {
                        "Same Title"
                    } else {
                        "Other"
                    },
                    if i.is_multiple_of(2) {
                        "scmp_009"
                    } else {
                        "adaptive_dual_gap"
                    },
                    if i.is_multiple_of(6) { "coop" } else { "faf" },
                    1_735_689_600 + (i / 4) * 3600,
                )
            })
            .collect();
        let lib = crate::core::LocalReplayLibrary::from_slice(1, &raw);
        let maps = MapIndex::default();
        let social = SocialPreferences {
            replay_notes: vec![
                ReplayNote {
                    replay_id: 1001,
                    path: None,
                    comment: "great drop".into(),
                    tags: vec!["fav".into()],
                },
                ReplayNote {
                    replay_id: 0,
                    path: Some("c:/replays/game_0.fafreplay".into()),
                    comment: "local only note".into(),
                    tags: vec!["skirmish".into()],
                },
            ],
            ..Default::default()
        };

        for sort in 0..=4 {
            for desc in [false, true] {
                for (player, exact, slot, map, after, note, tag) in [
                    ("", false, None, "", "", "", ""),
                    ("storm", false, None, "", "", "", ""),
                    ("[faf]stormlord", true, Some(2), "", "", "", ""),
                    ("éric", false, None, "seton", "2025-01-01", "", ""),
                    ("", false, None, "", "", "drop", ""),
                    ("", false, None, "", "", "", "skirmish"),
                ] {
                    let mut filter = search::LocalFilters::default();
                    filter.sort = sort;
                    filter.query.sort_descending = desc;
                    filter.query.player = player.into();
                    filter.query.exact_player = exact;
                    filter.query.player_slot = slot;
                    filter.query.map = map.into();
                    filter.query.after = after.into();
                    filter.note = note.into();
                    if !tag.is_empty() {
                        filter.tags = vec![tag.into()];
                    }
                    let baseline = filter.indices(&raw, &maps, &social);
                    let from_arc =
                        filter.indices_with_notes(&lib.entries, &maps, &social.replay_notes);
                    assert_eq!(
                        from_arc, baseline,
                        "mismatch for sort={sort} desc={desc} player={player} note={note}"
                    );
                }
            }
        }
    }

    #[test]
    fn local_search_revision_guard_rejects_obsolete_completions() {
        use super::LocalSearchKey;
        let key = LocalSearchKey {
            generation: 5,
            revision: 10,
            account: Some(42),
        };
        let local = ReplaysSection::Local;
        assert!(key.accepts(key, local, true));
        assert!(!key.accepts(key, local, false));
        assert!(!key.accepts(key, ReplaysSection::Online, true));
        assert!(!key.accepts(key, ReplaysSection::Live, true));
        for current in [
            LocalSearchKey {
                generation: 6,
                ..key
            },
            LocalSearchKey {
                revision: 11,
                ..key
            },
            LocalSearchKey {
                account: Some(99),
                ..key
            },
            LocalSearchKey {
                account: None,
                ..key
            },
        ] {
            assert!(!current.accepts(key, local, true));
        }
    }

    #[test]
    #[ignore = "measures snapshot lock-hold time vs local search query time over 10,000 replays"]
    fn measure_local_search_lock_hold_vs_query_time() {
        use faf_domain::state::replays::{LocalReplayPlayer, LocalReplayTeam};
        use std::sync::{Arc, Mutex, RwLock};
        use std::time::Instant;

        let raw: Vec<LocalReplay> = (0..10_000u32)
            .map(|i| LocalReplay {
                path: format!("archive/{i}.fafreplay"),
                file_name: format!("{i}.fafreplay"),
                uid: Some(i as i32 + 1),
                map: "test".into(),
                title: format!("Match {}", i % 97),
                mod_name: "faf".into(),
                recorder: String::new(),
                start_time: None,
                duration_seconds: None,
                modified_time: 1_760_000_000 - i * 7200,
                file_size_bytes: 0,
                num_players: 8,
                teams: vec![LocalReplayTeam {
                    team: "2".into(),
                    players: (0..8)
                        .map(|slot| LocalReplayPlayer {
                            name: if slot == 7 && i % 10 == 3 {
                                "[TEAM]StormLord".into()
                            } else {
                                format!("User_{i:05}_{slot}")
                            },
                            faction: None,
                            rating: None,
                            ai: false,
                            country: None,
                            start_spot: Some(slot + 1),
                        })
                        .collect(),
                }],
                average_rating: None,
                sim_mods: vec![],
                status: LocalReplayStatus::Complete,
                watchable: true,
                game_version: None,
            })
            .collect();
        let app_state_lock = RwLock::new(raw.clone());
        let snapshot_lock = Mutex::new(Arc::new(crate::core::LocalReplayLibrary::from_slice(
            1, &raw,
        )));
        let maps = MapIndex::default();
        let social = faf_domain::state::settings::SocialPreferences::default();
        let mut filter = search::LocalFilters::default();
        filter.query.exact_player = false;
        filter.query.player = "sToRm".into();
        filter.query.after = "2025-01-01".into();

        // Baseline: filtering/sorting inside AppState read lock.
        let mut baseline_lock_ns = Vec::with_capacity(30);
        for _ in 0..30 {
            let t0 = Instant::now();
            let guard = app_state_lock.read().unwrap();
            let res = filter.indices(&guard, &maps, &social);
            drop(guard);
            baseline_lock_ns.push(t0.elapsed().as_nanos());
            assert!(!res.is_empty());
        }
        // The snapshot path has no AppState guard in this synthetic query.
        // Batch pointer reads to avoid zero-duration samples on coarse timers.
        let mut snap_lock_ns = Vec::with_capacity(30);
        let mut query_ns = Vec::with_capacity(30);
        for _ in 0..30 {
            let t0 = Instant::now();
            for _ in 0..1000 {
                std::hint::black_box(snapshot_lock.lock().unwrap().clone());
            }
            snap_lock_ns.push(t0.elapsed().as_nanos() / 1000);
            let lib = snapshot_lock.lock().unwrap().clone();
            let t1 = Instant::now();
            let res = filter.indices_with_notes(&lib.entries, &maps, &social.replay_notes);
            query_ns.push(t1.elapsed().as_nanos());
            assert!(!res.is_empty());
        }
        baseline_lock_ns.sort_unstable();
        snap_lock_ns.sort_unstable();
        query_ns.sort_unstable();
        println!(
            "local_search_lock_hold baseline_appstate_lock_median_us={:.2} candidate_snapshot_read_median_ns={} candidate_offlock_query_median_us={:.2}",
            baseline_lock_ns[15] as f64 / 1000.0,
            snap_lock_ns[15],
            query_ns[15] as f64 / 1000.0,
        );
    }
}
