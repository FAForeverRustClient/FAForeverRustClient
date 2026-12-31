use std::cell::RefCell;
use std::future::Future;
use std::rc::Rc;
use std::sync::Arc;

use faf_domain::protocol::map_generator::is_generated_map;
use faf_domain::protocol::map_generator_name::stated_map_size;
use faf_domain::state::maps::{base_folder_name, CatalogueMap, VaultMap};
use gpui_kit::http_client::Url;

use super::*;
pub(super) use crate::map_bounds::{folder_version, official_map};
use crate::map_bounds::{normalized_folder, official_details};
use crate::views::maps::kilometres;
use crate::views::replays::generated_placeholder as nameless_generated_map;
use faf_domain::AppState;

#[derive(Clone, Default)]
pub(in crate::views) struct MapIndex(Arc<MapLookup>);

#[derive(Default)]
struct MapLookup {
    records: Vec<CatalogueMap>,
    folders: HashMap<String, usize>,
    versions: HashMap<String, usize>,
    names: HashMap<String, usize>,
}

impl MapLookup {
    fn matches(&self, maps: &[CatalogueMap]) -> bool {
        self.records.len() == maps.len()
            && self
                .records
                .iter()
                .zip(maps)
                .all(|(old, new)| std::ptr::eq(&**old, &**new))
    }

    fn build(maps: &[CatalogueMap]) -> Self {
        let mut lookup = Self {
            records: maps.to_vec(),
            folders: HashMap::with_capacity(maps.len()),
            versions: HashMap::with_capacity(maps.len()),
            names: HashMap::with_capacity(maps.len()),
        };
        for (index, map) in maps.iter().enumerate() {
            lookup
                .folders
                .entry(map.folder_name.to_lowercase())
                .or_insert(index);
            lookup
                .versions
                .entry(base_folder_name(&map.folder_name))
                .or_insert(index);
            lookup
                .names
                .entry(map.display_name.to_lowercase())
                .or_insert(index);
        }
        lookup
    }
}

// All GPUI views are on the same thread. A weak reference lets the final
// consumer release the catalogue and its lookup tables on logout or close.
thread_local! {
    static SHARED_MAPS: RefCell<std::sync::Weak<MapLookup>> = const { RefCell::new(std::sync::Weak::new()) };
}

impl MapIndex {
    pub fn refresh(&mut self, maps: &[CatalogueMap]) -> bool {
        if self.0.matches(maps) {
            return false;
        }
        self.0 = SHARED_MAPS.with(|shared| {
            let mut slot = shared.borrow_mut();
            if let Some(index) = slot.upgrade().filter(|lookup| lookup.matches(maps)) {
                return index;
            }
            let index = Arc::new(MapLookup::build(maps));
            *slot = Arc::downgrade(&index);
            index
        });
        true
    }

    pub fn records(&self) -> &[CatalogueMap] {
        &self.0.records
    }

    pub fn find(&self, map: &str) -> Option<&VaultMap> {
        let name = normalized_folder(map);
        self.0
            .folders
            .get(&name)
            .or_else(|| self.0.versions.get(&base_folder_name(&name)))
            .or_else(|| self.0.names.get(&map.trim().to_lowercase()))
            .map(|&index| &*self.0.records[index])
    }

    pub fn display_name<'a>(&'a self, map: &'a str) -> &'a str {
        official_map(map)
            .map(|(_, name)| name)
            .or_else(|| self.find(map).map(|record| record.display_name.as_str()))
            .unwrap_or(map)
    }
}

pub(super) fn official_metadata(name: &str) -> Option<(i32, i32, i32)> {
    let map = official_details(official_map(name)?.0)?;
    Some((map.max_players, map.width, map.height))
}

pub(super) fn installed_map<'a>(maps: &'a MapsState, name: &str) -> Option<&'a InstalledMap> {
    let folder = normalized_folder(name);
    maps.installed
        .iter()
        .find(|map| map.folder_name.eq_ignore_ascii_case(&folder))
        .or_else(|| {
            (folder_version(&folder).is_none())
                .then(|| {
                    maps.installed
                        .iter()
                        .find(|map| base_folder_name(&map.folder_name) == folder)
                })
                .flatten()
        })
}

pub(in crate::views) fn map_size(index: &MapIndex, name: &str, state: &AppState) -> Option<String> {
    map_cells(index, name, state).and_then(|(width, height)| dimensions(width, height))
}

/// The short size the replay window shows (`mapSize(...).compact`): `10 km`
/// for a square map, `10 × 5 km` otherwise.
pub(in crate::views) fn compact_map_size(
    index: &MapIndex,
    name: &str,
    state: &AppState,
) -> Option<String> {
    let (width, height) = map_cells(index, name, state)?;
    format_compact_size(width, height)
}

/// Snapshot-backed equivalent of [`compact_map_size`] so replay card rendering
/// can resolve live map dimensions without acquiring `AppState`.
pub(in crate::views) fn compact_map_size_cached(
    index: &MapIndex,
    name: &str,
    installed: &HashMap<String, (i32, i32)>,
    decoded: &HashMap<String, i32>,
) -> Option<String> {
    let known = |width: i32, height: i32| (width > 0 && height > 0).then_some((width, height));
    let folder = normalized_folder(name);
    let (width, height) = stated_cells(name)
        .or_else(|| official_metadata(name).and_then(|(_, width, height)| known(width, height)))
        .or_else(|| {
            installed
                .get(&folder)
                .copied()
                .or_else(|| {
                    folder_version(&folder)
                        .is_none()
                        .then(|| installed.get(&base_folder_name(&folder)).copied())
                        .flatten()
                })
                .and_then(|(w, h)| known(w, h))
        })
        .or_else(|| {
            index
                .find(name)
                .and_then(|map| known(map.width, map.height))
        })
        .or_else(|| decoded.get(name).and_then(|&size| known(size, size)))?;
    format_compact_size(width, height)
}

fn format_compact_size(width: i32, height: i32) -> Option<String> {
    let (width, height) = (kilometres(width), kilometres(height));
    Some(if width == height {
        t_args("common.kilometres", &[("size", &width)])
    } else {
        t_args(
            "common.kilometresArea",
            &[("width", &width), ("height", &height)],
        )
    })
}

/// The scenario can be padded to a power of two. Use the actual starting
/// rectangle for display without changing the coordinate space of previews.
pub(in crate::views) fn playable_cells(map: &InstalledMap) -> Option<(i32, i32)> {
    let b = map.playable_bounds?;
    if b.x0 < 0 || b.z0 < 0 || b.x1 > map.width || b.z1 > map.height || b.x1 <= b.x0 || b.z1 <= b.z0
    {
        return None;
    }
    Some((b.x1 - b.x0, b.z1 - b.z0))
}

/// The size a generated map's own name states. The installed files give the
/// terrain padded to a power of two instead: 1024 for a 768 map.
pub(in crate::views) fn stated_cells(name: &str) -> Option<(i32, i32)> {
    if !is_generated_map(name) {
        return None;
    }
    let size = i32::try_from(stated_map_size(name)?).ok()?;
    Some((size, size))
}

fn map_cells(index: &MapIndex, name: &str, state: &AppState) -> Option<(i32, i32)> {
    let known = |width: i32, height: i32| (width > 0 && height > 0).then_some((width, height));
    // The recipe is available even before installation and stays authoritative
    // when the installed scenario reports the padded terrain size.
    stated_cells(name)
        .or_else(|| official_metadata(name).and_then(|(_, width, height)| known(width, height)))
        .or_else(|| {
            let map = installed_map(&state.maps, name)?;
            playable_cells(map).or_else(|| known(map.width, map.height))
        })
        .or_else(|| {
            index
                .find(name)
                .and_then(|map| known(map.width, map.height))
        })
        .or_else(|| {
            let size = state.map_generator.decoded.get(name)?.map_size as i32;
            known(size, size)
        })
}

pub(super) fn dimensions(width: i32, height: i32) -> Option<String> {
    (width > 0 && height > 0).then(|| format!("{} × {} km", kilometres(width), kilometres(height)))
}

/// Whole kilometres, the steps of the host dialog's size filter.
pub(super) fn rounded_kilometres(cells: i32) -> i32 {
    (f64::from(cells) / 51.2).round() as i32
}

pub(super) fn download_command(index: &MapIndex, folder: &str) -> Option<MapsCommand> {
    if is_generated_map(folder) || official_map(folder).is_some() {
        return None;
    }
    let normalized = normalized_folder(folder);
    let record = index.find(folder).filter(|map| {
        map.folder_name.eq_ignore_ascii_case(&normalized) || folder_version(&normalized).is_none()
    });
    let folder_name = record.map_or(normalized, |map| map.folder_name.clone());
    if folder_name.is_empty() {
        return None;
    }
    let download_url = record
        .and_then(|map| secure_url(&map.download_url))
        .or_else(|| {
            let mut url = Url::parse("https://content.faforever.com/maps/").ok()?;
            url.path_segments_mut()
                .ok()?
                .pop_if_empty()
                .push(&format!("{folder_name}.zip"));
            Some(url.into())
        })?;
    Some(MapsCommand::InstallMap {
        folder_name,
        download_url,
    })
}

struct PreviewPresentation<'a> {
    map: &'a str,
    label: &'a str,
    mission_faction: Option<faf_domain::state::CoopFaction>,
    /// Drawn in black and white, for a map that is ruled out.
    grayscale: bool,
    /// Decoration behind a title: cropped to the box rather than shown whole.
    backdrop: bool,
}

#[derive(Default)]
struct PendingPreviews {
    scheduled: bool,
    generated: Vec<String>,
    local: Vec<String>,
    resolve: Vec<String>,
}

impl PendingPreviews {
    fn dispatch(self, mut send: impl FnMut(faf_domain::AppCommand)) {
        // Match the generator, local preview reader and vault folder query
        // limits. A single render can enqueue more names than any of them.
        for names in self.generated.chunks(16) {
            send(
                MapGeneratorCommand::LoadPreviews {
                    map_names: names.to_vec(),
                }
                .into(),
            );
        }
        for names in self.local.chunks(64) {
            send(
                MapsCommand::LoadLocalPreviews {
                    folder_names: names.to_vec(),
                }
                .into(),
            );
        }
        for names in self.resolve.chunks(20) {
            send(
                MapsCommand::ResolveVaultFolders {
                    folder_names: names.to_vec(),
                }
                .into(),
            );
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PngStamp {
    ptr: usize,
    len: usize,
    sample: u64,
}

impl PngStamp {
    fn new(data: &str) -> Self {
        Self {
            ptr: data.as_ptr() as usize,
            len: data.len(),
            sample: data_sample(data),
        }
    }
}

struct CachedPng {
    stamp: PngStamp,
    image: Rc<LocalImage>,
    last_used: u64,
}

struct LocalImage {
    state: Rc<RefCell<DecodeState>>,
    // The cache and rendered sources share ownership. Dropping the last
    // reference cancels an outstanding decode.
    _task: Task<()>,
}

enum DecodeState {
    Loading(HashSet<EntityId>),
    InvalidData,
    Ready(Arc<RenderImage>),
}

// A highly compressed PNG can exceed the entire decoded cache by itself.
// Bound it on the worker so it cannot evict itself and restart on every paint.
fn fit_preview(image: Arc<RenderImage>, limit: u32) -> Option<Arc<RenderImage>> {
    if image.frame_count() != 1 {
        return None;
    }
    let size = image.size(0);
    let width = u32::try_from(size.width.0).ok()?;
    let height = u32::try_from(size.height.0).ok()?;
    let longest = width.max(height);
    if longest <= limit {
        return Some(image);
    }
    // Filtering all four channels equally preserves GPUI's BGRA order.
    let source =
        image::ImageBuffer::<image::Rgba<u8>, &[u8]>::from_raw(width, height, image.as_bytes(0)?)?;
    let side = |n: u32| ((u64::from(n) * u64::from(limit) / u64::from(longest)) as u32).max(1);
    let small = image::imageops::thumbnail(&source, side(width), side(height));
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(small)])))
}

impl LocalImage {
    fn start(data: String, large: bool, cx: &mut App) -> Rc<Self> {
        let renderer = cx.svg_renderer();
        let decode = cx.background_executor().spawn(async move {
            let bytes = png_data_bytes(&data)?;
            let image = Image::from_bytes(ImageFormat::Png, bytes)
                .to_image_data(renderer)
                .ok()?;
            fit_preview(image, if large { 1024 } else { 256 })
        });
        let state = Rc::new(RefCell::new(DecodeState::Loading(HashSet::new())));
        let pending = state.clone();
        let task = cx.spawn(async move |cx| {
            let result = decode
                .await
                .map_or(DecodeState::InvalidData, DecodeState::Ready);
            if let DecodeState::Loading(views) = pending.replace(result) {
                cx.update(|cx| {
                    if cx.has_global::<SharedLocalPreviews>() {
                        let store = cx.default_global::<SharedLocalPreviews>().store.clone();
                        let evicted = store
                            .borrow_mut()
                            .evict_to(MAX_CACHED_PNGS, MAX_LOCAL_PREVIEW_BYTES);
                        for old in evicted {
                            old.release(cx);
                        }
                    }
                    for view in views {
                        cx.notify(view);
                    }
                });
            }
        });
        Rc::new(Self { state, _task: task })
    }

    fn source(self: Rc<Self>) -> ImageSource {
        ImageSource::from(move |window: &mut Window, _: &mut App| {
            match &mut *self.state.borrow_mut() {
                DecodeState::Loading(views) => {
                    views.insert(window.current_view());
                    None
                }
                DecodeState::Ready(image) => Some(Ok(image.clone())),
                DecodeState::InvalidData => {
                    Some(Err(ImageCacheError::Asset("invalid map preview".into())))
                }
            }
        })
    }

    fn decoded_bytes(&self) -> usize {
        if let DecodeState::Ready(image) = &*self.state.borrow() {
            (0..image.frame_count())
                .filter_map(|i| image.as_bytes(i))
                .map(<[u8]>::len)
                .sum()
        } else {
            0
        }
    }

    fn release(&self, cx: &mut App) {
        if let DecodeState::Ready(image) = &*self.state.borrow() {
            cx.drop_image(image.clone(), None);
        }
    }
}

enum LocalPreview {
    Hit(Rc<LocalImage>),
    Miss((String, bool), PngStamp, String),
}

const MAX_CACHED_PNGS: usize = 128;
const MAX_LOCAL_PREVIEW_BYTES: usize = 16 * 1024 * 1024;
const BACKGROUND_LOCAL_PNGS: usize = 64;
const BACKGROUND_LOCAL_BYTES: usize = 8 * 1024 * 1024;

/// Hashes up to 256 bytes from the middle of `data`: the start and end of a
/// PNG are the same headers and trailer for every map.
fn data_sample(data: &str) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let bytes = data.as_bytes();
    let start = bytes.len().saturating_sub(256) / 2;
    let end = (start + 256).min(bytes.len());
    let mut hasher = DefaultHasher::new();
    hasher.write(&bytes[start..end]);
    hasher.finish()
}

// Keep two generations of recently requested folders. The core also records
// local misses. Returning to a very old folder can recheck the core once.
#[derive(Default)]
struct PreviewRequests {
    recent: HashSet<String>,
    previous: HashSet<String>,
}

impl PreviewRequests {
    const GENERATION: usize = 2048;

    fn first_request(&mut self, folder: &str) -> bool {
        if self.recent.contains(folder) {
            return false;
        }
        let previous = self.previous.take(folder);
        if self.recent.len() == Self::GENERATION {
            std::mem::swap(&mut self.recent, &mut self.previous);
            self.recent.clear();
        }
        let first = previous.is_none();
        self.recent
            .insert(previous.unwrap_or_else(|| folder.to_owned()));
        first
    }
}

/// Process-wide bounded LRU cache of decoded local and generated map preview
/// textures, shared across all tabs and dialogs so switching tabs or opening
/// dialogs reuses already-decoded GPU textures instead of re-decoding PNGs.
#[derive(Default)]
struct SharedLocalPreviews {
    store: Rc<RefCell<LocalPreviewStore>>,
}

impl Global for SharedLocalPreviews {}

#[derive(Default)]
struct LocalPreviewStore {
    images: HashMap<(String, bool), CachedPng>,
    small_urls: HashMap<String, Option<SharedString>>,
    large_urls: HashMap<String, Option<SharedString>>,
    clock: u64,
}

impl LocalPreviewStore {
    fn total_bytes(&self) -> usize {
        self.images
            .values()
            .map(|entry| entry.image.decoded_bytes())
            .sum()
    }

    fn lookup_png(&mut self, key: (String, bool), data: &str) -> LocalPreview {
        self.clock = self.clock.wrapping_add(1);
        let stamp = PngStamp::new(data);
        if let Some(cached) = self.images.get_mut(&key) {
            if cached.stamp == stamp {
                cached.last_used = self.clock;
                return LocalPreview::Hit(cached.image.clone());
            }
        }
        LocalPreview::Miss(key, stamp, data.to_owned())
    }

    fn evict_to(&mut self, max_entries: usize, max_bytes: usize) -> Vec<Rc<LocalImage>> {
        let mut total_bytes = self.total_bytes();
        let mut evicted = Vec::new();
        while self.images.len() > max_entries || total_bytes > max_bytes {
            let Some(oldest_key) = self
                .images
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            if let Some(removed) = self.images.remove(&oldest_key) {
                total_bytes = total_bytes.saturating_sub(removed.image.decoded_bytes());
                evicted.push(removed.image);
            }
        }
        evicted
    }

    fn cached_preview_url(&mut self, folder: &str, large: bool) -> Option<SharedString> {
        let cache = if large {
            &mut self.large_urls
        } else {
            &mut self.small_urls
        };
        if let Some(url) = cache.get(folder) {
            return url.clone();
        }
        let url = preview_url(folder, large).map(SharedString::from);
        if cache.len() > 256 {
            cache.clear();
        }
        cache.insert(folder.to_owned(), url.clone());
        url
    }
}

/// Trim or clear the shared local/generated map preview texture cache when the
/// window loses focus (`drop_all == false`) or is minimized/hidden (`drop_all == true`).
pub(crate) fn trim_local_previews(cx: &mut App, drop_all: bool) {
    if !cx.has_global::<SharedLocalPreviews>() {
        return;
    }
    let store = cx.default_global::<SharedLocalPreviews>().store.clone();
    let released: Vec<Rc<LocalImage>> = {
        let mut store = store.borrow_mut();
        if drop_all {
            store.images.drain().map(|(_, entry)| entry.image).collect()
        } else {
            store.evict_to(BACKGROUND_LOCAL_PNGS, BACKGROUND_LOCAL_BYTES)
        }
    };
    for image in released {
        image.release(cx);
    }
}

/// Share decoded textures, but keep requests scoped to their view. A miss
/// in a listing must not suppress a later lookup from a newly opened dialog.
#[derive(Default)]
pub(in crate::views) struct PreviewCache {
    requests: PreviewRequests,
    pending: Rc<RefCell<PendingPreviews>>,
}

impl PreviewCache {
    pub fn image(
        &mut self,
        core: &Entity<Core>,
        maps: &MapIndex,
        map: &str,
        large: bool,
        cx: &mut App,
    ) -> AnyElement {
        self.image_with_urls(core, maps, map, large, (None, None), cx)
    }

    /// A small preview in black and white, for a vetoed map.
    pub fn vetoed_image(
        &mut self,
        core: &Entity<Core>,
        maps: &MapIndex,
        map: &str,
        cx: &mut App,
    ) -> AnyElement {
        self.render_preview(
            core,
            PreviewPresentation {
                map,
                label: maps.display_name(map),
                mission_faction: None,
                grayscale: true,
                backdrop: false,
            },
            maps.find(map),
            false,
            (None, None),
            cx,
        )
    }

    pub fn image_with_urls(
        &mut self,
        core: &Entity<Core>,
        maps: &MapIndex,
        map: &str,
        large: bool,
        urls: (Option<&str>, Option<&str>),
        cx: &mut App,
    ) -> AnyElement {
        self.render_preview(
            core,
            PreviewPresentation {
                map,
                label: maps.display_name(map),
                mission_faction: None,
                grayscale: false,
                backdrop: false,
            },
            maps.find(map),
            large,
            urls,
            cx,
        )
    }

    /// The large preview behind a title: filling its box to every edge, and
    /// nothing at all when the map has no picture.
    pub fn backdrop_with_urls(
        &mut self,
        core: &Entity<Core>,
        maps: &MapIndex,
        map: &str,
        urls: (Option<&str>, Option<&str>),
        cx: &mut App,
    ) -> AnyElement {
        self.render_preview(
            core,
            PreviewPresentation {
                map,
                label: maps.display_name(map),
                mission_faction: None,
                grayscale: false,
                backdrop: true,
            },
            maps.find(map),
            true,
            urls,
            cx,
        )
    }

    pub(super) fn image_for_mission(
        &mut self,
        core: &Entity<Core>,
        maps: &MapIndex,
        mission: &faf_domain::state::CoopMission,
        name: &str,
        faction: faf_domain::state::CoopFaction,
        cx: &mut App,
    ) -> AnyElement {
        let map = mission.map_folder_name.as_str();
        self.render_preview(
            core,
            PreviewPresentation {
                map,
                label: name,
                mission_faction: Some(faction),
                grayscale: false,
                backdrop: false,
            },
            maps.find(map),
            true,
            (
                Some(&mission.thumbnail_url_small),
                Some(&mission.thumbnail_url_large),
            ),
            cx,
        )
    }

    pub fn image_for_record(
        &mut self,
        core: &Entity<Core>,
        maps: &MapIndex,
        record: &VaultMap,
        large: bool,
        cx: &mut App,
    ) -> AnyElement {
        let label = if record.display_name.is_empty() {
            maps.display_name(&record.folder_name)
        } else {
            &record.display_name
        };
        self.render_preview(
            core,
            PreviewPresentation {
                map: &record.folder_name,
                label,
                mission_faction: None,
                grayscale: false,
                backdrop: false,
            },
            Some(record),
            large,
            (None, None),
            cx,
        )
    }

    fn render_preview(
        &mut self,
        core: &Entity<Core>,
        PreviewPresentation {
            map,
            label,
            mission_faction,
            grayscale,
            backdrop,
        }: PreviewPresentation<'_>,
        record: Option<&VaultMap>,
        large: bool,
        (small_url, large_url): (Option<&str>, Option<&str>),
        cx: &mut App,
    ) -> AnyElement {
        let official = official_map(map);
        let folder = official
            .map(|(folder, _)| folder.to_string())
            .or_else(|| record.map(|record| record.folder_name.clone()))
            .unwrap_or_else(|| normalized_folder(map));
        let nameless = nameless_generated_map(&folder);
        let generated = nameless || is_generated_map(&folder);
        let store = cx.default_global::<SharedLocalPreviews>().store.clone();
        let (local, offline, stock_dir, playable) = core.read(cx).read(|state| {
            let data = if generated {
                state
                    .map_generator
                    .previews
                    .get(&folder)
                    .or_else(|| state.map_generator.previews.get(map))
            } else {
                state
                    .maps
                    .local_previews
                    .get(&base_folder_name(&folder))
                    .and_then(|preview| {
                        if large {
                            preview.large.as_ref().or(preview.small.as_ref())
                        } else {
                            preview.small.as_ref().or(preview.large.as_ref())
                        }
                    })
            };
            let paths = &state.install.resolved;
            let stock = official.and_then(|_| {
                state
                    .install
                    .checked
                    .then(|| paths.original_game_dir.clone())
            });
            (
                data.map(|data| store.borrow_mut().lookup_png((folder.clone(), large), data)),
                state.session.offline_auth,
                stock,
                // A picture behind a title is decoration and stays whole.
                (!backdrop)
                    .then(|| crate::map_bounds::playable(map, &state.maps.installed))
                    .flatten(),
            )
        });
        let local = local
            .map(|preview| self.load_png(preview, cx))
            // A malformed data URL still follows the missing-preview path.
            .filter(|art| !matches!(*art.state.borrow(), DecodeState::InvalidData));
        if !offline
            && !folder.is_empty()
            && !nameless
            && local.is_none()
            && self.requests.first_request(&folder)
        {
            self.queue_preview_request(
                core,
                generated,
                folder.clone(),
                record.is_none() && official.is_none(),
                cx,
            );
        }

        let mut sources = Vec::new();
        if let Some(art) = local {
            sources.push(art.source());
        }
        let stock_source = official.map(|_| {
            let stock = (stock_dir.clone(), folder.clone());
            ImageSource::from(move |window: &mut Window, cx: &mut App| {
                match window.use_asset::<StockPreview>(&stock, cx)? {
                    Some(image) => image.use_render_image(window, cx).map(Ok),
                    None => Some(Err(ImageCacheError::Asset(
                        "stock map preview unavailable".into(),
                    ))),
                }
            })
        });
        // Small tiles lead with the original game's clean 256 px terrain preview;
        // large previews prefer FAF's large preview service art (which carries
        // mass, hydro and spawn markers) and fall back to stock art last,
        // matching `mapThumbnailCandidates` in `ui/src/shared/mapPresentation.ts`.
        if !large {
            if let Some(source) = stock_source.clone() {
                sources.push(source);
            }
        }
        if generated {
            sources.push(ImageSource::from(
                crate::map_placeholder::generated_placeholder(),
            ));
        } else if !offline {
            let (custom_preferred, custom_fallback) = if large {
                (large_url, small_url)
            } else {
                (small_url, large_url)
            };
            let preferred = record.map(|map| {
                if large {
                    &map.thumbnail_url_large
                } else {
                    &map.thumbnail_url
                }
            });
            let fallback = record.map(|map| {
                if large {
                    &map.thumbnail_url
                } else {
                    &map.thumbnail_url_large
                }
            });
            let canonical = self.cached_preview_url(&folder, large, cx);
            let alternate = self.cached_preview_url(&folder, !large, cx);
            let mut added: Vec<String> = Vec::with_capacity(6);
            let mut push_url = |candidate: Option<&str>, trusted: bool| {
                let Some(raw) = candidate else {
                    return;
                };
                if raw.is_empty() {
                    return;
                }
                let url = if trusted {
                    raw.to_owned()
                } else {
                    let Some(url) = secure_url(raw) else {
                        return;
                    };
                    url
                };
                if !added.iter().any(|existing| existing == &url) {
                    let picture = match playable {
                        Some(part) => crate::http::pictures::masked(&url, part),
                        None => url.clone(),
                    };
                    added.push(url);
                    sources.push(ImageSource::from(picture));
                }
            };
            push_url(custom_preferred, false);
            if official.is_some() {
                push_url(canonical.as_deref(), true);
                push_url(preferred.map(String::as_str), false);
            } else {
                push_url(preferred.map(String::as_str), false);
                push_url(canonical.as_deref(), true);
            }
            push_url(fallback.map(String::as_str), false);
            push_url(alternate.as_deref(), true);
            push_url(custom_fallback, false);
        }
        if large {
            if let Some(source) = stock_source {
                sources.push(source);
            }
        }

        let colors = tokens(cx);
        use faf_domain::state::CoopFaction;
        let (missing, emblem) = match mission_faction {
            Some(faction) => {
                let id = match faction {
                    CoopFaction::Uef => 1,
                    CoopFaction::Aeon => 2,
                    CoopFaction::Cybran => 3,
                    CoopFaction::Seraphim => 4,
                    CoopFaction::Custom => 5,
                };
                (
                    t_args("lobby.coop.previewUnavailable", &[("mission", label)]),
                    super::galactic_war::faction_emblem_svg(id),
                )
            }
            None => (
                t_args("common.mapPreviewUnavailable", &[("name", label)]),
                None,
            ),
        };
        let foreground = colors.muted;
        let placeholder = move || {
            div()
                .id("map-art-unavailable")
                .role(Role::Image)
                .aria_label(missing.clone())
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(foreground)
                .child(if let Some(bytes) = emblem {
                    svg().data(bytes).size(px(40.)).text_color(foreground)
                } else {
                    svg()
                        .path("icons/map.svg")
                        .size(px(22.))
                        .text_color(foreground)
                })
                .into_any_element()
        };
        if backdrop {
            let nothing = Rc::new(|| Empty.into_any_element());
            return preview_chain(&sources, true, grayscale, "".into(), nothing);
        }
        if sources.is_empty() {
            return div()
                .id("map-art-missing")
                .size_full()
                .bg(colors.surface_raised)
                .child(placeholder())
                .into_any_element();
        }
        let alt = t_args("common.mapPreview", &[("name", label)]);
        let art = preview_chain(
            &sources,
            !large,
            grayscale,
            alt.into(),
            Rc::new(placeholder),
        );
        div()
            .id("map-art")
            .size_full()
            .bg(colors.surface_raised)
            .map(|frame| {
                if large {
                    // Map previews are square, and a GPUI image keeps its own
                    // proportions instead of fitting a box of another shape:
                    // in a frame wider than tall it filled the width and lost
                    // its bottom rows. A centred square as tall as the frame
                    // (never wider) shows the whole map.
                    frame.flex().items_center().justify_center().child(
                        div()
                            .flex_none()
                            .h_full()
                            .max_w_full()
                            .aspect_square()
                            .child(art),
                    )
                } else {
                    frame.child(art)
                }
            })
            .into_any_element()
    }

    fn queue_preview_request(
        &self,
        core: &Entity<Core>,
        generated: bool,
        folder: String,
        resolve: bool,
        cx: &mut App,
    ) {
        let should_schedule = {
            let mut pending = self.pending.borrow_mut();
            if generated {
                pending.generated.push(folder);
            } else {
                if resolve {
                    pending.resolve.push(folder.clone());
                }
                pending.local.push(folder);
            }
            let schedule = !pending.scheduled;
            pending.scheduled = true;
            schedule
        };
        if should_schedule {
            let pending = Rc::clone(&self.pending);
            let core = core.clone();
            cx.defer(move |cx| {
                let batch = std::mem::take(&mut *pending.borrow_mut());
                batch.dispatch(|command| core.read(cx).dispatch(command));
            });
        }
    }

    fn cached_preview_url(
        &mut self,
        folder: &str,
        large: bool,
        cx: &mut App,
    ) -> Option<SharedString> {
        cx.default_global::<SharedLocalPreviews>()
            .store
            .borrow_mut()
            .cached_preview_url(folder, large)
    }

    fn load_png(&mut self, preview: LocalPreview, cx: &mut App) -> Rc<LocalImage> {
        let (key, stamp, data) = match preview {
            LocalPreview::Hit(image) => return image,
            LocalPreview::Miss(key, stamp, data) => (key, stamp, data),
        };
        let image = LocalImage::start(data, key.1, cx);
        let store = cx.default_global::<SharedLocalPreviews>().store.clone();
        let (replaced, evicted) = {
            let mut store = store.borrow_mut();
            let clock = store.clock;
            let replaced = store.images.insert(
                key,
                CachedPng {
                    stamp,
                    image: image.clone(),
                    last_used: clock,
                },
            );
            let evicted = store.evict_to(MAX_CACHED_PNGS, MAX_LOCAL_PREVIEW_BYTES);
            (replaced.map(|old| old.image), evicted)
        };
        if let Some(old) = replaced {
            old.release(cx);
        }
        for old in evicted {
            old.release(cx);
        }
        image
    }

    /// Cancel any deferred work on dialog release without dropping shared textures.
    pub fn clear(&mut self, _cx: &mut App) {
        self.requests = PreviewRequests::default();
        *self.pending.borrow_mut() = PendingPreviews::default();
    }
}

fn preview_chain(
    sources: &[ImageSource],
    cover: bool,
    grayscale: bool,
    alt: SharedString,
    placeholder: Rc<dyn Fn() -> AnyElement>,
) -> AnyElement {
    let Some((source, rest)) = sources.split_first() else {
        return placeholder();
    };
    let rest = rest.to_vec();
    crate::http::pictures::img(source.clone())
        .id(("map-preview-image", rest.len()))
        .role(Role::Image)
        .aria_label(alt.clone())
        .size_full()
        .grayscale(grayscale)
        .object_fit(if cover {
            ObjectFit::Cover
        } else {
            ObjectFit::Contain
        })
        .with_loading({
            let placeholder = placeholder.clone();
            move || placeholder()
        })
        .with_fallback(move || {
            preview_chain(&rest, cover, grayscale, alt.clone(), placeholder.clone())
        })
        .into_any_element()
}

/// What Copy image in an enlarged preview puts on the clipboard: the large
/// preview read from the map's own folder when it is installed, otherwise
/// the address of the vault's large preview.
///
/// Resolved lazily when the user clicks Copy image so open preview dialogs do
/// not base64-decode full-resolution PNGs on every display refresh.
pub(in crate::views) fn large_preview_copy(
    core: &Entity<Core>,
    folder: &str,
    record: Option<&VaultMap>,
    _cx: &App,
) -> crate::views::map_zoom::CopySource {
    use crate::views::map_zoom::CopySource;
    let folder = record.map_or_else(|| normalized_folder(folder), |map| map.folder_name.clone());
    let fallback_link = record
        .map(|map| map.thumbnail_url_large.as_str())
        .and_then(secure_url)
        .or_else(|| preview_url(&folder, true));
    let core = core.clone();
    CopySource::Lazy(Rc::new(move |cx: &App| {
        let local = core.read(cx).read(|state| {
            let image = if is_generated_map(&folder) {
                state.map_generator.previews.get(&folder)
            } else {
                state
                    .maps
                    .local_previews
                    .get(&base_folder_name(&folder))
                    .and_then(|preview| preview.large.as_ref().or(preview.small.as_ref()))
            };
            image.cloned()
        });
        if let Some(bytes) = local.as_deref().and_then(png_data_bytes) {
            return CopySource::Image(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)));
        }
        fallback_link
            .clone()
            .map_or(CopySource::Nothing, CopySource::Link)
    }))
}

/// Only predict the first remote source. Local art, official maps and
/// generated maps have their own load paths and need no speculative GET.
pub(in crate::views) fn predicted_url(folder: &str, thumbnail: &str) -> Option<String> {
    let folder = normalized_folder(folder);
    if folder.is_empty()
        || is_generated_map(&folder)
        || nameless_generated_map(&folder)
        || official_map(&folder).is_some()
    {
        return None;
    }
    secure_url(thumbnail).or_else(|| preview_url(&folder, false))
}

fn preview_url(folder: &str, large: bool) -> Option<String> {
    if folder.is_empty() {
        return None;
    }
    let mut url = Url::parse("https://content.faforever.com/maps/previews/").ok()?;
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .push(if large { "large" } else { "small" })
        .push(&format!("{folder}.png"));
    Some(url.into())
}

use crate::urls::upgraded_https as secure_url;

struct StockPreview;

impl Asset for StockPreview {
    type Source = (Option<String>, String);
    type Output = Option<Arc<Image>>;

    // Not `async fn`: that would borrow the `&mut App` argument, and the trait
    // needs a `'static` future.
    #[allow(clippy::manual_async_fn)]
    fn load(
        (install, folder): Self::Source,
        _: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        async move {
            let bytes = faf_app::infra::official_map_preview::preview_png_from(install, &folder)?;
            Some(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
        }
    }
}

// The two preview commands return PNG data URLs in AppState. Decode only
// that format here. Use the shared asset library once it exposes a decoder.
pub(in crate::views) fn png_data_bytes(data: &str) -> Option<Vec<u8>> {
    let encoded = data.strip_prefix("data:image/png;base64,")?;
    let (blocks, []) = encoded.as_bytes().as_chunks::<4>() else {
        return None;
    };
    let mut decoded = Vec::with_capacity(blocks.len() * 3);
    let mut blocks = blocks.iter().peekable();
    fn digit(byte: u8) -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    while let Some(block) = blocks.next() {
        let (a, b) = (digit(block[0])?, digit(block[1])?);
        decoded.push(a << 2 | b >> 4);
        if block[2..] == *b"==" && blocks.peek().is_none() {
            break;
        }
        let c = digit(block[2])?;
        decoded.push(b << 4 | c >> 2);
        if block[3] == b'=' && blocks.peek().is_none() {
            break;
        }
        decoded.push(c << 6 | digit(block[3])?);
    }
    Some(decoded)
}

#[cfg(test)]
mod tests {
    use super::{folder_version, official_metadata, OFFICIAL_MAPS};
    use super::{normalized_folder, official_map, png_data_bytes, preview_url};

    #[test]
    fn a_generated_map_without_its_full_name_asks_for_no_remote_preview() {
        use super::{nameless_generated_map, predicted_url};
        for name in ["Neroxis Map Generator", "neroxis_map_generator_"] {
            assert!(nameless_generated_map(&normalized_folder(name)), "{name}");
            assert_eq!(predicted_url(name, "/assets/mapgen-placeholder.png"), None);
        }
        assert!(!nameless_generated_map("some_map.v0001"));
        assert!(predicted_url("some_map.v0001", "").is_some());
    }

    #[test]
    fn installing_a_generated_map_keeps_its_recipe_size() {
        use super::{compact_map_size_cached, map_size, AppState, MapIndex};
        let name = "neroxis_map_generator_1.23.0_rsg7toq2e6rfo_bygqf7yibecqo737";
        let mut state = AppState::default();
        let index = MapIndex::default();
        assert_eq!(
            map_size(&index, name, &state).as_deref(),
            Some("16.25 × 16.25 km")
        );
        state.maps.installed.push(
            serde_json::from_value(serde_json::json!({
                "folderName": name, "displayName": name, "width": 1024, "height": 1024
            }))
            .unwrap(),
        );
        assert_eq!(
            map_size(&index, name, &state).as_deref(),
            Some("16.25 × 16.25 km")
        );
        let installed = [(name.to_owned(), (1024, 1024))].into();
        assert_eq!(
            compact_map_size_cached(&index, name, &installed, &Default::default()),
            compact_map_size_cached(&index, name, &Default::default(), &Default::default()),
        );
    }

    #[test]
    fn installed_map_size_uses_the_starting_rectangle() {
        use super::{map_cells, AppState, MapIndex};
        let mut state = AppState::default();
        let index = MapIndex::default();
        let name = "dualgap_adaptive.v0014";
        state.maps.installed.push(serde_json::from_value(serde_json::json!({
            "folderName": name, "displayName": "DualGap Adaptive", "width": 1024, "height": 1024,
            "playableBounds": {"x0": 0, "z0": 201, "x1": 1024, "z1": 831}
        })).unwrap());
        assert_eq!(map_cells(&index, name, &state), Some((1024, 630)));
        state.maps.installed[0].playable_bounds = None;
        assert_eq!(map_cells(&index, name, &state), Some((1024, 1024)));
    }

    #[test]
    fn preview_batches_deliver_every_name_within_backend_limits() {
        use super::{MapGeneratorCommand, MapsCommand, PendingPreviews, PreviewCache};
        use faf_domain::AppCommand;

        let names: Vec<_> = (0..65).map(|i| format!("map_{i}")).collect();
        let batch = PendingPreviews {
            scheduled: true,
            generated: names.clone(),
            local: names.clone(),
            resolve: names.clone(),
        };
        let mut delivered = [Vec::new(), Vec::new(), Vec::new()];
        batch.dispatch(|command| {
            let (index, limit, chunk) = match command {
                AppCommand::MapGenerator(MapGeneratorCommand::LoadPreviews { map_names }) => {
                    (0, 16, map_names)
                }
                AppCommand::Maps(MapsCommand::LoadLocalPreviews { folder_names }) => {
                    (1, 64, folder_names)
                }
                AppCommand::Maps(MapsCommand::ResolveVaultFolders { folder_names }) => {
                    (2, 20, folder_names)
                }
                _ => panic!("unexpected preview command"),
            };
            assert!((1..=limit).contains(&chunk.len()));
            delivered[index].extend(chunk);
        });
        for list in delivered {
            assert_eq!(list, names);
        }

        let mut listing = PreviewCache::default();
        let mut dialog = PreviewCache::default();
        assert!(listing.requests.first_request("map"));
        assert!(!listing.requests.first_request("map"));
        assert!(dialog.requests.first_request("map"));
    }

    #[test]
    fn preview_requests_keep_hot_folders_across_rotations() {
        use super::PreviewRequests;
        let mut requests = PreviewRequests::default();
        assert!(requests.first_request("hot"));
        assert!(requests.first_request("cold"));
        for i in 0..3 * PreviewRequests::GENERATION {
            assert!(requests.first_request(&i.to_string()));
            assert!(!requests.first_request("hot"));
        }
        assert!(requests.first_request("cold"));
        assert!(requests.recent.len() + requests.previous.len() <= 2 * PreviewRequests::GENERATION);
    }

    #[test]
    fn local_preview_reuses_pending_loads_and_detects_replaced_data() {
        use super::{
            CachedPng, DecodeState, LocalImage, LocalPreview, LocalPreviewStore, PngStamp, Rc,
            RefCell, Task,
        };
        let mut cache = LocalPreviewStore::default();
        let mut data = String::from("data:image/png;base64,AAAA");
        let key = ("test".to_owned(), false);
        let image = Rc::new(LocalImage {
            state: Rc::new(RefCell::new(DecodeState::Loading(Default::default()))),
            _task: Task::ready(()),
        });
        cache.images.insert(
            key.clone(),
            CachedPng {
                stamp: PngStamp::new(&data),
                image: image.clone(),
                last_used: 0,
            },
        );
        assert!(
            matches!(cache.lookup_png(key.clone(), &data), LocalPreview::Hit(hit) if Rc::ptr_eq(&hit, &image))
        );
        assert_eq!(cache.images[&key].last_used, 1);
        assert!(matches!(
            cache.lookup_png((key.0.clone(), true), &data),
            LocalPreview::Miss(..)
        ));
        // Same address and length, different contents.
        data.pop();
        data.push('B');
        assert!(
            matches!(cache.lookup_png(key, &data), LocalPreview::Miss(_, _, bytes) if bytes == data)
        );
    }

    #[test]
    fn preview_downscaling_preserves_aspect_and_reuses_small_images() {
        use super::{fit_preview, Arc, RenderImage};
        let buffer = image::RgbaImage::from_pixel(32, 8, image::Rgba([1, 2, 3, 255]));
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
        let small = fit_preview(image.clone(), 16).unwrap();
        assert_eq!(small.size(0).width.0, 16);
        assert_eq!(small.size(0).height.0, 4);
        assert_eq!(&small.as_bytes(0).unwrap()[..4], &[1, 2, 3, 255]);
        assert!(Arc::ptr_eq(
            &fit_preview(image.clone(), 32).unwrap(),
            &image
        ));
    }

    #[test]
    fn shared_local_preview_lru_enforces_entry_and_byte_budgets() {
        use super::{
            Arc, CachedPng, DecodeState, LocalImage, LocalPreviewStore, PngStamp, Rc, RefCell, Task,
        };
        use gpui_kit::RenderImage;

        let make_image = |side: u32| {
            let buffer = image::RgbaImage::new(side, side);
            let rendered = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
            Rc::new(LocalImage {
                state: Rc::new(RefCell::new(DecodeState::Ready(rendered))),
                _task: Task::ready(()),
            })
        };

        let mut cache = LocalPreviewStore::default();
        let img_old = make_image(16); // 1,024 bytes
        let img_mid = make_image(16); // 1,024 bytes
        let img_new = make_image(16); // 1,024 bytes

        cache.images.insert(
            ("old".into(), false),
            CachedPng {
                stamp: PngStamp::new("a"),
                image: img_old.clone(),
                last_used: 1,
            },
        );
        cache.images.insert(
            ("mid".into(), false),
            CachedPng {
                stamp: PngStamp::new("b"),
                image: img_mid.clone(),
                last_used: 2,
            },
        );
        cache.images.insert(
            ("new".into(), false),
            CachedPng {
                stamp: PngStamp::new("c"),
                image: img_new.clone(),
                last_used: 3,
            },
        );

        // Byte cap of 2,048 bytes evicts only the oldest entry.
        let evicted = cache.evict_to(10, 2048);
        assert_eq!(evicted.len(), 1);
        assert!(Rc::ptr_eq(&evicted[0], &img_old));
        assert!(!cache.images.contains_key(&("old".into(), false)));
        assert!(cache.images.contains_key(&("mid".into(), false)));
        assert!(cache.images.contains_key(&("new".into(), false)));

        // Entry cap of 1 evicts the next oldest entry.
        let evicted = cache.evict_to(1, 1024 * 1024);
        assert_eq!(evicted.len(), 1);
        assert!(Rc::ptr_eq(&evicted[0], &img_mid));
        assert!(cache.images.contains_key(&("new".into(), false)));
    }

    #[test]
    fn shared_map_index_detects_replacements_at_equal_length() {
        use super::{CatalogueMap, MapIndex, VaultMap};
        let map = |name: &str| {
            CatalogueMap::from(VaultMap {
                map_id: 1,
                version_id: 1,
                display_name: name.into(),
                author: None,
                author_id: None,
                folder_name: "custom.v0001".into(),
                version: "1".into(),
                description: String::new(),
                map_type: String::new(),
                max_players: 2,
                width: 512,
                height: 512,
                games_played: 0,
                version_games_played: 0,
                ranked: false,
                hidden: false,
                recommended: false,
                rating_tenths: 0,
                reviews: 0,
                created_at: String::new(),
                download_url: String::new(),
                thumbnail_url: String::new(),
                thumbnail_url_large: String::new(),
            })
        };
        let mut first = MapIndex::default();
        let mut second = MapIndex::default();
        let mut maps = [map("Original")];
        assert!(first.refresh(&maps));
        assert!(second.refresh(&maps));
        assert!(std::sync::Arc::ptr_eq(&first.0, &second.0));
        assert!(!first.refresh(&maps));
        maps[0] = map("Edited");
        assert!(first.refresh(&maps));
        assert_eq!(first.display_name("custom.v0001"), "Edited");
        assert_eq!(second.display_name("custom.v0001"), "Original");
        assert!(second.refresh(&maps));
        assert!(std::sync::Arc::ptr_eq(&first.0, &second.0));
    }

    #[test]
    fn play_map_preview_sources_use_real_folders_and_png_data() {
        assert_eq!(official_map("Seton's Clutch").unwrap().0, "scmp_009");
        assert_eq!(
            normalized_folder(r"maps\scmp_009.v0002\scmp_009_scenario.lua"),
            "scmp_009.v0002"
        );
        let url = preview_url("map name#1", false).unwrap();
        assert!(url.ends_with("/small/map%20name%231.png"));
        assert_eq!(
            png_data_bytes("data:image/png;base64,iVBORw0KGgo=").unwrap(),
            b"\x89PNG\r\n\x1a\n"
        );
        assert!(png_data_bytes("data:image/png;base64,a===abcdef=").is_none());
        assert!(png_data_bytes("data:image/png;base64,iVBOR").is_none());
        assert_eq!(png_data_bytes("data:image/png;base64,QQ==").unwrap(), b"A");
    }
    #[test]
    fn official_map_metadata_covers_the_host_catalogue() {
        assert_eq!(official_metadata("The Ditch"), Some((6, 1024, 1024)));
        assert!(OFFICIAL_MAPS
            .into_iter()
            .all(|(folder, _)| official_metadata(folder).is_some()));
        assert_eq!(folder_version("Astro Crater.V0012.zip"), Some(12));
    }
}
