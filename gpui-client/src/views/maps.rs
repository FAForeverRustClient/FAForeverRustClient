//! Map vault and installed map library.

mod analysis;
mod cards;
mod filters;
pub(in crate::views) mod generator;
mod saved;
mod terrain;
pub(super) mod vault;

use std::collections::HashSet;
use std::time::Duration;

use faf_domain::protocol::map_generator::is_generated_map;
use faf_domain::protocol::vault_query::MapVaultQuery;
use faf_domain::state::settings::{BrowsingPreferencesPatch, PreferenceList};
use faf_domain::state::{
    CatalogueMap, FilterMemory, GeneratorStatus, InstalledMap, MapGeneratorCommand,
    MapInstallStatus, MapListStatus, MapVisibilityStatus, MapsCommand, MapsSection, NavCommand,
    ReplayCommand, ReplayQuery, ReplaysSection, SettingsCommand, Tab, VaultMap,
};
use faf_domain::AppCommand;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Disableable, Selectable};
use gpui_kit::*;

use crate::core::{Core, HeldChanges, Slice, StateChanged};
use crate::i18n::{t, t_args, t_count};
use crate::theme::tokens;
use crate::views::play::maps::{MapIndex, PreviewCache};

pub(in crate::views) use filters::kilometres;
use filters::{FilterForm, Filters, Preset, Sort};

const SECTIONS: [(MapsSection, &str); 2] = [
    (MapsSection::Vault, "maps.view.tab.vault"),
    (MapsSection::Installed, "maps.view.tab.installed"),
];
const FILTER_KEYS: [&str; 2] = ["maps.vault", "maps.installed"];
const DEFAULT_PAGE_SIZE: u32 = 36;
/// `--maps-detail-width` in `maps.css`.
const DETAILS_WIDTH: Pixels = px(380.);

#[derive(Clone)]
enum MapItem {
    Vault(CatalogueMap),
    Installed(InstalledMap),
}

impl MapItem {
    fn folder(&self) -> &str {
        match self {
            Self::Vault(map) => &map.folder_name,
            Self::Installed(map) => &map.folder_name,
        }
    }

    fn name(&self) -> &str {
        match self {
            Self::Vault(map) => &map.display_name,
            Self::Installed(map) => &map.display_name,
        }
    }
}

/// Only displayed while the matching live request is outstanding. Dropping
/// this also cancels delivery when the player changes filters or leaves.
struct PagePreview {
    query: MapVaultQuery,
    rows: Vec<CatalogueMap>,
    _read: Task<()>,
}

pub struct MapsView {
    core: Entity<Core>,
    section: MapsSection,
    active: bool,
    held: HeldChanges,
    reset_on_leave: bool,
    filter_memory: FilterMemory,
    forms: [FilterForm; 2],
    filters: [Filters; 2],
    advanced: bool,
    catalogue_status: MapListStatus,
    browse: Vec<CatalogueMap>,
    preview: Option<PagePreview>,
    browse_status: MapListStatus,
    browse_query: MapVaultQuery,
    browse_total: Option<i32>,
    browse_pages: Option<i32>,
    installed: Vec<InstalledMap>,
    terrain: terrain::TerrainFilter,
    installed_status: MapListStatus,
    install: MapInstallStatus,
    open_folder_error: Option<String>,
    visibility: MapVisibilityStatus,
    generator: GeneratorStatus,
    dismissed_generator_failure: bool,
    favorites: HashSet<String>,
    installed_folders: HashSet<String>,
    player_id: Option<i32>,
    page_size: u32,
    page: u32,
    total_pages: u32,
    result_total: Option<usize>,
    unfiltered_count: usize,
    /// A map another view asked to see, until the vault tab is on screen.
    vault_request: Option<String>,
    results: Vec<MapItem>,
    results_dirty: bool,
    selected: Option<String>,
    index: MapIndex,
    previews: PreviewCache,
    scroll: UniformListScrollHandle,
    page_scroll: ScrollHandle,
    pager_jump: Entity<InputState>,
    filter_save: Option<Task<()>>,
    filter_search: Option<Task<()>>,
    #[cfg(test)]
    filter_search_requests: std::cell::Cell<usize>,
    _subscriptions: Vec<Subscription>,
}

impl MapsView {
    pub fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (section, filters, player_id, page_size, filter_memory) = core.read(cx).read(|state| {
            let browsing = &state.settings.browsing;
            let filter_memory = state.settings.general.filter_memory;
            let remember = filter_memory != FilterMemory::Never;
            let mut online = Filters::vault(Preset::parse(&browsing.map_vault_preset));
            online.sort = Sort::parse(&browsing.map_vault_sort).unwrap_or(online.sort);
            let mut local = Filters::installed();
            let player_id = state.auth.player.as_ref().map(|player| player.id);
            let page_size = if browsing.vault_page_size == 0 {
                DEFAULT_PAGE_SIZE
            } else {
                browsing.vault_page_size
            };
            if remember {
                if let Some(raw) = browsing.remembered_filters.get(FILTER_KEYS[0]) {
                    online.restore(raw, true);
                }
                if let Some(raw) = browsing.remembered_filters.get(FILTER_KEYS[1]) {
                    local.restore(raw, false);
                }
            }
            if !remember || online.preset == Preset::Mine && player_id.is_none() {
                let sort = online.sort;
                online = Filters::vault(Preset::Featured);
                online.sort = sort;
            }
            (
                state.nav.maps_section,
                [online, local],
                player_id,
                page_size,
                filter_memory,
            )
        });
        let forms = filters
            .each_ref()
            .map(|value| FilterForm::new(value, window, cx));
        let pager_jump = vault::pager_input(window, cx);
        let mut subscriptions = vec![
            cx.subscribe_in(
                &core,
                window,
                |this, _, event: &StateChanged, window, cx| this.refresh(event, window, cx),
            ),
            cx.subscribe_in(&pager_jump, window, |this, input, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. })
                    && input.update(cx, |state, cx| {
                        state.marked_text_range(window, cx).is_none()
                    })
                {
                    let raw = input.read(cx).value().to_string();
                    if let Some(target) = vault::parse_jump_page(&raw, Some(this.total_pages)) {
                        this.navigate_page(target, window, cx);
                    }
                    input.update(cx, |state, cx| state.set_value("", window, cx));
                }
            }),
        ];
        for (index, form) in forms.iter().enumerate() {
            for input in form.inputs() {
                subscriptions.push(cx.subscribe_in(
                    input,
                    window,
                    move |this, source, event, window, cx| {
                        this.filter_input(index, source, event, window, cx);
                    },
                ));
            }
        }
        let mut view = Self {
            core,
            section,
            active: false,
            held: HeldChanges::default(),
            reset_on_leave: false,
            filter_memory,
            forms,
            filters,
            advanced: false,
            catalogue_status: MapListStatus::Idle,
            browse: Vec::new(),
            preview: None,
            browse_status: MapListStatus::Idle,
            browse_query: MapVaultQuery::default(),
            browse_total: None,
            browse_pages: None,
            installed: Vec::new(),
            terrain: Default::default(),
            installed_status: MapListStatus::Idle,
            install: MapInstallStatus::Idle,
            open_folder_error: None,
            visibility: MapVisibilityStatus::Idle,
            generator: GeneratorStatus::Idle,
            dismissed_generator_failure: false,
            favorites: HashSet::new(),
            installed_folders: HashSet::new(),
            player_id,
            page_size,
            page: 1,
            total_pages: 1,
            result_total: None,
            unfiltered_count: 0,
            vault_request: None,
            results: Vec::new(),
            results_dirty: true,
            selected: None,
            index: MapIndex::default(),
            previews: PreviewCache::default(),
            scroll: UniformListScrollHandle::new(),
            page_scroll: ScrollHandle::new(),
            pager_jump,
            filter_save: None,
            filter_search: None,
            #[cfg(test)]
            filter_search_requests: std::cell::Cell::new(0),
            _subscriptions: subscriptions,
        };
        view.send(MapsCommand::LoadVault, cx);
        // Treat construction as the first visit so we only request the page once.
        view.refresh(&StateChanged([Slice::All].into()), window, cx);
        view
    }

    fn send(&self, command: impl Into<AppCommand>, cx: &App) {
        self.core.read(cx).dispatch(command);
    }

    fn online(&self) -> bool {
        self.section == MapsSection::Vault
    }

    fn section_index(&self) -> usize {
        usize::from(!self.online())
    }

    fn local_results(&self) -> bool {
        !self.online()
            || self.filters[0].preset == Preset::Favorites
            || self.filters[0].sort == Sort::Downloaded
    }

    fn query(&self) -> MapVaultQuery {
        self.filters[0].query(self.player_id, self.page, self.page_size)
    }

    fn search(&self, cx: &App) {
        if !self.local_results() {
            #[cfg(test)]
            self.filter_search_requests
                .set(self.filter_search_requests.get() + 1);
            self.send(
                MapsCommand::SearchVault {
                    query: self.query(),
                },
                cx,
            );
        }
    }

    /// The vault came on screen: the page held is kept while it is recent.
    fn visit(&self, cx: &App) {
        if !self.local_results() {
            self.send(
                MapsCommand::VisitVault {
                    query: self.query(),
                },
                cx,
            );
        }
    }

    fn rescan(&self, cx: &App) {
        self.send(MapsCommand::LoadInstalled, cx);
    }

    fn pick_section(&self, section: MapsSection, cx: &App) {
        if self.section != section {
            self.send(NavCommand::SelectMapsSection { section }, cx);
        }
    }

    fn refresh(&mut self, event: &StateChanged, window: &mut Window, cx: &mut Context<Self>) {
        let nav = event.touches(Slice::Nav);
        let mut maps = event.touches(Slice::Maps);
        let mut settings = event.touches(Slice::Settings);
        let mut generator = event.touches(Slice::MapGenerator);
        let mut auth = event.touches(Slice::Auth);
        let mut preview = event.touches(Slice::Install) || event.touches(Slice::Session);
        if !(nav || maps || settings || generator || auth || preview) {
            return;
        }
        // Another view asked for one map (`show_in_vault`); searched for once the
        // vault tab is the one on screen.
        if let Some(name) = cx
            .try_global::<VaultRequest>()
            .and_then(|request| request.0.clone())
        {
            cx.set_global(VaultRequest(None));
            self.vault_request = Some(name);
        }

        let was_active = self.active;
        if !nav && !was_active {
            self.held.hold(event);
            return;
        }
        let old_section = self.section;
        let next_active = if nav {
            self.core.read(cx).read(|state| {
                if state.nav.active_tab != Tab::Maps {
                    return false;
                }
                self.section = state.nav.maps_section;
                true
            })
        } else {
            was_active
        };
        if !next_active {
            self.held.hold(event);
            if was_active {
                self.active = false;
                self.filter_search = None;
                self.results_dirty |= self.preview.take().is_some();
                if self.filter_memory == FilterMemory::Never {
                    self.reset_unremembered_filters(window, cx);
                    self.back_to_start();
                    self.reset_on_leave = true;
                }
            }
            return;
        }
        self.active = true;
        let became_active = !was_active;
        let section_changed = old_section != self.section;
        if let Some(held) = became_active.then(|| self.held.take()).flatten() {
            maps |= held.touches(Slice::Maps);
            settings |= held.touches(Slice::Settings);
            generator |= held.touches(Slice::MapGenerator);
            auth |= held.touches(Slice::Auth);
            preview |= held.touches(Slice::Install) || held.touches(Slice::Session);
        }

        let mut changed = false;
        let mut ui_changed = section_changed || self.vault_request.is_some();
        let old_page_size = self.page_size;
        let old_player = self.player_id;
        self.core.read(cx).read(|state| {
            if settings {
                let browsing = &state.settings.browsing;
                self.filter_memory = state.settings.general.filter_memory;
                self.page_size = match browsing.vault_page_size {
                    0 => DEFAULT_PAGE_SIZE,
                    size => size,
                };
                let favorites: HashSet<_> = browsing
                    .favorite_maps
                    .iter()
                    .map(|folder| folder.to_lowercase())
                    .collect();
                changed |= self.favorites != favorites;
                self.favorites = favorites;
                ui_changed = true;
            }
            if auth {
                self.player_id = state.auth.player.as_ref().map(|player| player.id);
                ui_changed = true;
            }
            if generator {
                generator::note_status_change(&state.map_generator.status);
                if !matches!(state.map_generator.status, GeneratorStatus::Failed { .. }) {
                    self.dismissed_generator_failure = false;
                }
                if self.generator != state.map_generator.status {
                    self.generator = state.map_generator.status.clone();
                    ui_changed = true;
                }
            }
            if maps {
                let maps = &state.maps;
                let catalogue_changed = self.index.refresh(&maps.vault);
                let browse_changed = self.browse != maps.browse;
                if browse_changed {
                    self.browse = maps
                        .browse
                        .iter()
                        .cloned()
                        .map(CatalogueMap::from)
                        .collect();
                }
                let installed_changed = self.installed != maps.installed;
                if installed_changed {
                    self.terrain = Default::default();
                    self.installed.clone_from(&maps.installed);
                    self.installed_folders = self
                        .installed
                        .iter()
                        .map(|map| map.folder_name.to_lowercase())
                        .collect();
                }
                // Online pages use the server's rows. A catalogue refresh can
                // change details and previews without changing these results.
                ui_changed |= catalogue_changed;
                changed |= (catalogue_changed && self.local_results())
                    || browse_changed
                    || installed_changed
                    || self.browse_query != maps.browse_query
                    || self.browse_pages != maps.browse_total_pages
                    || self.browse_total != maps.browse_total_records;
                let status_changed = self.browse_status != maps.browse_status
                    || scan_display_changed(
                        self.section,
                        &self.installed_status,
                        &maps.installed_status,
                    )
                    || self.catalogue_status != maps.vault_status
                    || self.install != maps.install_status
                    || self.visibility != maps.visibility_status;
                ui_changed |= changed || status_changed;
                self.browse_status = maps.browse_status.clone();
                self.browse_query = maps.browse_query.clone();
                self.browse_pages = maps.browse_total_pages;
                self.browse_total = maps.browse_total_records;
                self.installed_status = maps.installed_status.clone();
                self.catalogue_status = maps.vault_status.clone();
                self.install = maps.install_status.clone();
                self.visibility = maps.visibility_status.clone();
            }
            if preview {
                ui_changed = true;
            }
        });
        let was_reset = std::mem::take(&mut self.reset_on_leave);
        if section_changed {
            self.filter_search = None;
            self.back_to_start();
        }
        // External changes to the game folders don't emit a state event.
        if became_active || section_changed {
            self.rescan(cx);
        }
        let query_changed = old_page_size != self.page_size || old_player != self.player_id;
        if query_changed {
            // Changing the account invalidates an unfinished edit. A page-size
            // change operates on the applied query, keeping the draft deadline.
            if old_player != self.player_id {
                self.filter_search = None;
            }
            self.page = 1;
        }
        if self.online() {
            if let Some(name) = self.vault_request.take() {
                self.search_vault_for(name, window, cx);
            } else if query_changed {
                self.search(cx);
            } else if became_active || section_changed {
                self.visit(cx);
            }
        }
        changed |= section_changed || was_reset || query_changed;
        changed |= self.sync_preview(cx);
        if changed || self.results_dirty {
            self.refresh_results();
            self.results_dirty = false;
            ui_changed = true;
        }
        if ui_changed {
            cx.notify();
        }
    }

    // Keep the live page authoritative, including empty results and failures.
    // Repeated catalogue and installed-file updates must not restart the read.
    fn sync_preview(&mut self, cx: &mut Context<Self>) -> bool {
        if self.local_results()
            || self.browse_status != MapListStatus::Loading
            || self.core.read(cx).read(|s| s.session.offline_auth)
        {
            return self.preview.take().is_some();
        }
        let query = self.query();
        if self.browse_query == query && !self.browse.is_empty() {
            return self.preview.take().is_some();
        }
        if self.preview.as_ref().is_some_and(|p| p.query == query) {
            return false;
        }
        let requested = query.clone();
        let read = cx.background_spawn(async move {
            let maps = faf_app::infra::maps::cached_public_page(&requested)?;
            Some((
                requested,
                maps.into_iter().map(CatalogueMap::from).collect::<Vec<_>>(),
            ))
        });
        let task = cx.spawn(async move |owner, cx| {
            let Some((requested, rows)) = read.await else {
                return;
            };
            let _ = owner.update(cx, |view, cx| {
                if let Some(preview) = view.preview.as_mut().filter(|p| p.query == requested) {
                    preview.rows = rows;
                    view.refresh_results();
                    cx.notify();
                }
            });
        });
        self.preview
            .replace(PagePreview {
                query,
                rows: Vec::new(),
                _read: task,
            })
            .is_some()
    }

    fn back_to_start(&mut self) {
        self.selected = None;
        self.page = 1;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    fn refresh_results(&mut self) {
        let current = &self.filters[self.section_index()];
        let page_size = self.page_size as usize;
        let local = self.local_results();
        let query = self.online().then(|| self.query());
        // Keep only references until filtering and paging are complete. In
        // particular, installed maps can each carry a long description.
        let mut page_range = |len: usize| {
            self.result_total = Some(len);
            self.total_pages = (len.div_ceil(page_size) as u32).max(1);
            self.page = self.page.clamp(1, self.total_pages);
            let start = (self.page as usize - 1) * page_size;
            start..(start + page_size).min(len)
        };
        self.results = if let Some(query) = query {
            let catalogue;
            let source: &[CatalogueMap] = if local {
                catalogue = current.catalogue_results(
                    self.index.records(),
                    &self.index,
                    &self.installed,
                    &self.favorites,
                    &query,
                );
                &catalogue
            } else {
                self.preview
                    .as_ref()
                    .filter(|preview| preview.query == query && !preview.rows.is_empty())
                    .map_or(&self.browse, |preview| &preview.rows)
            };
            let shown = source
                .iter()
                .filter(|map| query.include_hidden || !map.hidden)
                .filter(|map| {
                    current.install_filter.is_any()
                        || current
                            .install_filter
                            .matches(is_installed(&map.folder_name, &self.installed_folders))
                })
                .collect::<Vec<_>>();
            self.unfiltered_count = source.len();
            let range = if local {
                page_range(shown.len())
            } else {
                let mut existing = self.browse_query.clone();
                existing.page = self.page;
                let same_query = existing == query;
                self.total_pages =
                    self.browse_pages.filter(|_| same_query).unwrap_or(1).max(1) as u32;
                self.result_total = self
                    .browse_total
                    .filter(|_| same_query && current.install_filter.is_any())
                    .and_then(|value| usize::try_from(value).ok());
                0..shown.len()
            };
            shown[range]
                .iter()
                .map(|&map| MapItem::Vault(map.clone()))
                .collect()
        } else {
            self.unfiltered_count = 0;
            let mut shown =
                current.installed_results(&self.installed, &self.index, &self.favorites);
            shown.retain(|map| self.terrain.matches(&map.folder_name));
            shown[page_range(shown.len())]
                .iter()
                .map(|&map| MapItem::Installed(map.clone()))
                .collect()
        };
    }

    fn wide(window: &Window) -> bool {
        // Beside the results above 900 px, as `.maps-vault-layout` is.
        window.viewport_size().width > px(900.)
    }

    fn navigate_page(&mut self, page: u32, _window: &Window, cx: &mut Context<Self>) {
        // Page, sort and preset actions use the currently applied filters.
        // An edited draft keeps its original quiet-period deadline.
        self.page = page.clamp(1, self.total_pages);
        self.selected = None;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.search(cx);
        self.sync_preview(cx);
        self.refresh_results();
        cx.notify();
    }

    fn apply_filter(&mut self, window: &Window, cx: &mut Context<Self>) {
        let index = self.section_index();
        self.forms[index].apply(&mut self.filters[index], cx);
        self.navigate_page(1, window, cx);
        self.store_filters(cx);
    }

    fn store_filters(&mut self, cx: &mut Context<Self>) {
        if !self
            .core
            .read(cx)
            .read(|state| state.settings.general.filter_memory == FilterMemory::Restart)
        {
            return;
        }
        self.filter_save = Some(cx.spawn(async move |owner, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let _ = owner.update(cx, |view, cx| {
                if !view
                    .core
                    .read(cx)
                    .read(|state| state.settings.general.filter_memory == FilterMemory::Restart)
                {
                    return;
                }
                let changes = FILTER_KEYS
                    .into_iter()
                    .enumerate()
                    .map(|(index, key)| {
                        (
                            key.to_owned(),
                            Some(view.filters[index].encode(index == 0).to_string()),
                        )
                    })
                    .collect();
                view.send(SettingsCommand::PatchRememberedFilters { changes }, cx);
            });
        }));
    }

    fn install_map(&mut self, folder: String, url: String, cx: &App) {
        self.send(
            MapsCommand::InstallMap {
                folder_name: folder,
                download_url: url,
            },
            cx,
        );
    }

    fn favorite(&mut self, map: MapItem, cx: &App) {
        let folder = map.folder().to_lowercase();
        let starred = self.core.read(cx).read(|state| {
            state
                .settings
                .browsing
                .favorite_maps
                .iter()
                .any(|value| value.eq_ignore_ascii_case(&folder))
        });
        self.send(
            SettingsCommand::SetListMember {
                list: PreferenceList::FavoriteMaps,
                value: folder.clone(),
                member: !starred,
            },
            cx,
        );
        if !starred && !self.has_map(&folder) && !is_generated_map(&folder) {
            if let MapItem::Vault(map) = map {
                if !map.download_url.is_empty() {
                    self.install_map(map.folder_name.clone(), map.download_url.clone(), cx);
                }
            }
        }
    }

    fn has_map(&self, folder: &str) -> bool {
        is_installed(folder, &self.installed_folders)
    }

    fn replay_search(&self, name: String, cx: &App) {
        self.send(
            ReplayCommand::SearchVault {
                query: Box::new(ReplayQuery {
                    map: name,
                    ..Default::default()
                }),
            },
            cx,
        );
        self.send(
            NavCommand::SelectReplaysSection {
                section: ReplaysSection::Online,
            },
            cx,
        );
        self.send(NavCommand::Select { tab: Tab::Replays }, cx);
    }
}

// A rescan runs on every visit. The vault shows only a scan failure notice,
// while Installed also uses the status for its empty state and refresh button.
// Changes to the actual installed list are handled separately.
fn scan_display_changed(section: MapsSection, old: &MapListStatus, new: &MapListStatus) -> bool {
    match section {
        MapsSection::Vault => {
            matches!(old, MapListStatus::Failed { .. })
                != matches!(new, MapListStatus::Failed { .. })
        }
        MapsSection::Installed => old != new,
    }
}

fn official_map(folder: &str) -> bool {
    faf_domain::state::training::official_map_name(folder).is_some()
}

fn is_installed(folder: &str, installed: &HashSet<String>) -> bool {
    official_map(folder) || installed.contains(&folder.to_lowercase())
}

/// A map another view asked to see in the vault, picked up by `MapsView`.
#[derive(Default)]
struct VaultRequest(Option<String>);

impl Global for VaultRequest {}

/// Opens the Maps tab on the vault, searching for this map by name: from a
/// lobby preview or a replay.
pub fn show_in_vault(core: &Entity<Core>, name: impl Into<String>, cx: &mut App) {
    cx.set_global(VaultRequest(Some(name.into())));
    let core = core.read(cx);
    core.dispatch(NavCommand::Select { tab: Tab::Maps });
    core.dispatch(NavCommand::SelectMapsSection {
        section: MapsSection::Vault,
    });
}

#[cfg(test)]
mod tests {
    use super::{scan_display_changed, MapListStatus, MapsSection};

    #[test]
    fn scan_status_only_redraws_visible_changes() {
        use MapListStatus::{Failed, Loading, Ready};
        let failed = Failed {
            reason: "scan failed".into(),
        };
        assert!(!scan_display_changed(MapsSection::Vault, &Ready, &Loading));
        assert!(!scan_display_changed(MapsSection::Vault, &Loading, &Ready));
        assert!(scan_display_changed(MapsSection::Vault, &Loading, &failed));
        assert!(scan_display_changed(MapsSection::Vault, &failed, &Ready));
        assert!(scan_display_changed(
            MapsSection::Installed,
            &Ready,
            &Loading
        ));
        assert!(scan_display_changed(
            MapsSection::Installed,
            &Loading,
            &Ready
        ));
    }
}
