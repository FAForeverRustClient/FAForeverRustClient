//! One remote picture cache across windows. Keep GPUI's decoder, view
//! subscriptions and fallbacks, but release cold entries and their atlas tiles.
use super::Scheduler;
use std::collections::{HashMap, HashSet};
use std::future::{poll_fn, Future};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::*;

const MAX_BYTES: usize = 128 * 1024 * 1024;
const MAX_ENTRIES: usize = 1024;

#[derive(Default)]
struct Pictures {
    entries: HashMap<Resource, Entry>,
    frames: HashMap<WindowId, FramePictures>,
    scheduled: bool,
    over_budget: bool,
    scroll: HashMap<(WindowId, &'static str), usize>,
    hits: u64,
    misses: u64,
    warmed: u64,
    pending_warm: usize,
    reused: u64,
    switches: u64,
    switch_time: Duration,
}

impl Global for Pictures {}

#[derive(Default)]
struct FramePictures {
    collecting: bool,
    sources: HashSet<Resource>,
    previous: HashSet<Resource>,
}

impl FramePictures {
    fn start(&mut self) {
        self.collecting = true;
        std::mem::swap(&mut self.sources, &mut self.previous);
        self.sources.clear();
    }

    fn finish(&mut self) -> (bool, bool) {
        self.collecting = false;
        let unpinned = !self.previous.is_subset(&self.sources);
        let changed = unpinned || self.previous.len() != self.sources.len();
        self.previous.clear();
        (changed, unpinned)
    }
}

struct Entry {
    predicted: bool,
    last_used: Instant,
    bytes: Option<usize>,
}

/// Leave local assets, generated pictures and custom sources with their owners.
pub(crate) fn img(source: impl Into<ImageSource>) -> Img {
    match source.into() {
        ImageSource::Resource(source @ Resource::Uri(_)) => {
            gpui_kit::img(move |window: &mut Window, cx: &mut App| load(&source, window, cx))
        }
        other => gpui_kit::img(other),
    }
}

pub(crate) fn install(cx: &App) {
    cx.on_window_closed(|cx, id| {
        let queue = cx.try_global::<Scheduler>().cloned();
        let cache = cx.default_global::<Pictures>();
        cache.scroll.retain(|(window, _), _| *window != id);
        let removed = cache.frames.remove(&id).is_some();
        if removed {
            cache.sync_visible(queue.as_ref());
        }
        if removed && cache.over_budget {
            schedule_trim(cx);
        }
    })
    .detach();
}

// Called by window roots even on frames with no pictures. Otherwise a move
// to a text-only tab would pin every picture on the previous tab forever.
pub(crate) fn begin_frame(window: &Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let cache = cx.default_global::<Pictures>();
    let frame = cache.frames.entry(id).or_default();
    if frame.collecting {
        return;
    }
    frame.start();
    cx.defer(move |cx| {
        let queue = cx.try_global::<Scheduler>().cloned();
        let cache = cx.default_global::<Pictures>();
        let Some(frame) = cache.frames.get_mut(&id) else {
            return;
        };
        let (changed, unpinned) = frame.finish();
        if changed {
            cache.sync_visible(queue.as_ref());
        }
        // Recheck pressure on a change of working set, even if all pictures
        // in this frame were hits. A stationary window needs no idle timer.
        if unpinned && cache.over_budget {
            schedule_trim(cx);
        }
    });
}

pub(crate) fn load(
    source: &Resource,
    window: &mut Window,
    cx: &mut App,
) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
    // Also cover standalone views outside the main shell.
    begin_frame(window, cx);
    let cache = cx.default_global::<Pictures>();
    cache
        .frames
        .entry(window.window_handle().window_id())
        .or_default()
        .sources
        .insert(source.clone());
    if let Some(entry) = cache.entries.get_mut(source) {
        entry.last_used = Instant::now();
        let predicted = std::mem::take(&mut entry.predicted);
        if predicted && entry.bytes.is_none() {
            cache.pending_warm -= 1;
        }
        let result = window.use_asset::<Picture>(source, cx);
        if predicted && matches!(result, Some(Err(_))) {
            // A speculative failure must not suppress the user's actual load.
            cx.remove_asset::<Picture>(source);
            let cache = cx.default_global::<Pictures>();
            cache.entries.get_mut(source).unwrap().bytes = None;
            cache.misses += 1;
            schedule_trim(cx);
            return window.use_asset::<Picture>(source, cx);
        }
        let cache = cx.default_global::<Pictures>();
        cache.reused += u64::from(predicted);
        cache.hits += u64::from(matches!(result, Some(Ok(_))));
        cache.misses += u64::from(predicted && result.is_none());
        return result;
    }
    cache.misses += 1;
    cache.entries.insert(source.clone(), Entry::new(false));
    schedule_trim(cx);
    window.use_asset::<Picture>(source, cx)
}

impl Entry {
    fn new(predicted: bool) -> Self {
        Self {
            predicted,
            last_used: Instant::now(),
            bytes: None,
        }
    }
}

impl Pictures {
    fn sync_visible(&self, queue: Option<&Scheduler>) {
        if let Some(queue) = queue {
            queue.visible(
                self.frames
                    .values()
                    .flat_map(|frame| frame.sources.iter().cloned()),
            );
        }
    }
}

// Use GPUI's asset subscriptions and decoder for both demand and speculation.
// Time only active polls, excluding the time asleep waiting for disk or HTTP.
struct Picture;
impl Asset for Picture {
    type Source = Resource;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;
    fn load(source: Resource, cx: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        let queue = cx.try_global::<Scheduler>().cloned();
        let load = ImageAssetLoader::load(source, cx);
        async move {
            let mut work = Duration::ZERO;
            let mut load = std::pin::pin!(load);
            let result = poll_fn(|cx| {
                let start = Instant::now();
                let result = load.as_mut().poll(cx);
                work += start.elapsed();
                result
            })
            .await;
            if let Some(queue) = queue.filter(|_| result.is_ok()) {
                queue.decoded(work);
            }
            result
        }
    }
}

const AHEAD: usize = 8;

fn predictable(raw: &str) -> bool {
    gpui_kit::http_client::Url::parse(raw).is_ok_and(|url| {
        super::public_url(&url)
            && url.port().is_none()
            && url
                .host_str()
                .is_some_and(|host| host == "faforever.com" || host.ends_with(".faforever.com"))
    })
}

pub(crate) fn warm(urls: impl IntoIterator<Item = String>, cx: &mut App) {
    let cache = cx.default_global::<Pictures>();
    if cache.over_budget || cache.entries.len() >= MAX_ENTRIES {
        return;
    }
    let mut left = (AHEAD - cache.pending_warm).min(MAX_ENTRIES - cache.entries.len());
    if left == 0 {
        return;
    }
    for url in urls.into_iter().take(32) {
        if !predictable(&url) {
            continue;
        }
        let source = Resource::Uri(url.into());
        let cache = cx.default_global::<Pictures>();
        if cache.entries.contains_key(&source) {
            continue;
        }
        cache.entries.insert(source.clone(), Entry::new(true));
        cache.warmed += 1;
        cache.pending_warm += 1;
        let _ = cx.fetch_asset::<Picture>(&source);
        schedule_trim(cx);
        left -= 1;
        if left == 0 {
            break;
        }
    }
}

// Nearest row first in either direction, in display order within the row.
// Clip the last, possibly partial row before asking the view for a URL.
fn next_items(
    visible: Range<usize>,
    columns: usize,
    total: usize,
    previous: Option<usize>,
) -> impl Iterator<Item = usize> {
    let up = previous.is_some_and(|start| start > visible.start);
    (0..visible.len().min(32))
        .map_while(move |offset| {
            if up {
                visible.start.checked_sub(offset + 1)
            } else {
                Some(visible.end + offset)
            }
        })
        .flat_map(move |row| row * columns..((row + 1) * columns).min(total))
}

// Skip the list's single-row measurement pass. Defer speculation until the
// visible rows have submitted their own assets.
pub(crate) fn ahead(
    name: &'static str,
    range: Range<usize>,
    columns: usize,
    total: usize,
    window: &Window,
    cx: &mut App,
    url: impl FnMut(usize) -> Option<String>,
) {
    if range.len() < 2 {
        return;
    }
    let key = (window.window_handle().window_id(), name);
    let cache = cx.default_global::<Pictures>();
    let previous = cache.scroll.insert(key, range.start);
    if previous == Some(range.start) || cache.over_budget || cache.pending_warm >= AHEAD {
        return;
    }
    let urls: Vec<_> = next_items(range, columns, total, previous)
        .take(32)
        .filter_map(url)
        .collect();
    if !urls.is_empty() {
        cx.defer(move |cx| warm(urls, cx));
    }
}

pub(crate) fn tab_drawn(elapsed: Duration, cx: &mut App) {
    let cache = cx.default_global::<Pictures>();
    cache.switches += 1;
    cache.switch_time += elapsed;
}

#[derive(Default)]
pub(crate) struct Snapshot {
    pub hits: u64,
    pub misses: u64,
    pub warmed: u64,
    pub reused: u64,
    pub bytes: usize,
    pub switches: u64,
    pub switch_time: Duration,
}

pub(crate) fn snapshot(cx: &App) -> Snapshot {
    let Some(cache) = cx.try_global::<Pictures>() else {
        return Snapshot::default();
    };
    Snapshot {
        hits: cache.hits,
        misses: cache.misses,
        warmed: cache.warmed,
        reused: cache.reused,
        bytes: cache.entries.values().filter_map(|entry| entry.bytes).sum(),
        switches: cache.switches,
        switch_time: cache.switch_time,
    }
}

fn schedule_trim(cx: &mut App) {
    let cache = cx.default_global::<Pictures>();
    // Batch accounting outside layout and paint. Stop waking once the
    // outstanding loads settle, including entries that scrolled off screen.
    if !cache.scheduled {
        cache.scheduled = true;
        cx.spawn(async move |cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            if !cx.update(trim) {
                break;
            }
        })
        .detach();
    }
}

fn trim(cx: &mut App) -> bool {
    cx.update_global::<Pictures, _>(|cache, cx| cache.trim(cx))
}

impl Pictures {
    fn trim(&mut self, cx: &mut App) -> bool {
        let cache = self;
        let mut budget = Budget {
            count: cache.entries.len(),
            bytes: 0,
        };
        let mut pending = false;
        cache.pending_warm = 0;
        for (source, entry) in &mut cache.entries {
            if entry.bytes.is_none() {
                entry.bytes = cx.fetch_asset::<Picture>(source).map(|result| {
                    result.map_or(0, |image| {
                        (0..image.frame_count())
                            .filter_map(|i| image.as_bytes(i))
                            .map(<[u8]>::len)
                            .sum()
                    })
                });
            }
            if let Some(bytes) = entry.bytes {
                budget.bytes += bytes;
            } else {
                pending = true;
                cache.pending_warm += usize::from(entry.predicted);
            }
        }

        let mut released = Vec::new();
        if budget.exceeded() {
            // The limits are soft when the visible set alone exceeds them.
            let cold = cache
                .entries
                .iter()
                .filter(|(key, _)| {
                    !cache
                        .frames
                        .values()
                        .any(|frame| frame.sources.contains(*key))
                })
                .map(|(key, entry)| (entry.last_used, key.clone(), entry.bytes));
            for key in budget.evictions(cold) {
                cache.entries.remove(&key);
                if let Some(Ok(image)) = cx.fetch_asset::<Picture>(&key) {
                    released.push(image);
                }
                cx.remove_asset::<Picture>(&key);
            }
        }
        cache.over_budget = budget.exceeded();
        cache.scheduled = pending;
        for image in released {
            cx.drop_image(image, None);
        }
        pending
    }
}

struct Budget {
    count: usize,
    bytes: usize,
}

impl Budget {
    fn exceeded(&self) -> bool {
        self.count > MAX_ENTRIES || self.bytes > MAX_BYTES
    }

    fn evictions<K>(&mut self, cold: impl Iterator<Item = (Instant, K, Option<usize>)>) -> Vec<K> {
        // A pending asset owns both its task and the notifications
        // for views awaiting its result. Only finished loads may be dropped.
        let mut candidates: Vec<_> = cold
            .filter_map(|(used, key, size)| Some((used, key, size?)))
            .collect();
        candidates.sort_unstable_by_key(|(used, _, _)| *used);
        let mut evict = Vec::new();
        for (_, key, size) in candidates {
            if !self.exceeded() {
                break;
            }
            if size == 0 && self.count <= MAX_ENTRIES {
                continue;
            }
            evict.push(key);
            self.count -= 1;
            self.bytes -= size;
        }
        evict
    }
}

#[cfg(test)]
mod tests {
    use super::{Budget, FramePictures, Resource, MAX_BYTES, MAX_ENTRIES};
    use std::time::{Duration, Instant};

    #[test]
    fn predict_only_nearby_rows_and_public_faf_urls() {
        use super::{next_items, predictable};
        assert!(next_items(0..5, 1, 11, None).eq(5..10));
        assert!(next_items(5..10, 1, 11, Some(0)).eq([10]));
        assert!(next_items(3..8, 2, 20, Some(5)).eq([4, 5, 2, 3, 0, 1]));
        assert!(next_items(0..2, 3, 10, Some(0)).eq([6, 7, 8, 9]));
        assert!(next_items(6..11, 1, 11, Some(0)).next().is_none());
        assert!(predictable("https://content.faforever.com/image.png"));
        for url in [
            "https://notfaforever.com/image.png",
            "http://content.faforever.com/image.png",
            "https://content.faforever.com/image.png?token=example",
            "https://user@content.faforever.com/image.png",
            "https://example.com/image.png",
        ] {
            assert!(!predictable(url));
        }
    }

    #[test]
    #[ignore = "runs the native GPUI event loop in a separate process"]
    fn headless_warm_uses_one_real_gpui_decode() {
        use crate::http::disk::{DiskCache, Lookup};
        use crate::http::{HttpClient, ImageClient, Scheduler};
        use gpui_kit::WindowingRequest;
        use std::sync::Arc;
        const URL: &str = "https://content.faforever.com/warm-test.png";
        let dir = tempfile::tempdir().unwrap();
        let disk = DiskCache::new(dir.path().into()).unwrap();
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(async {
                let Some(Lookup::Miss(ticket)) = disk.lookup(URL).await else {
                    panic!("empty directory")
                };
                disk.save(
                    ticket,
                    crate::http::disk::now() + 60,
                    include_bytes!("../../../ui/public/flags/de.png"),
                );
                assert_eq!(disk.inspect(false).await.unwrap().files, 1);
            });
        let client = ImageClient::new(Some(disk)).unwrap();
        let _busy = client
            .scheduler
            .slots
            .clone()
            .try_acquire_many_owned(crate::http::PICTURE_SLOTS as u32)
            .unwrap();
        let queue = client.scheduler.clone();
        let completed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let done = completed.clone();
        gpui_kit::application()
            .with_windowing(WindowingRequest::Headless)
            .with_http_client(Arc::new(client) as Arc<dyn HttpClient>)
            .run(move |cx| {
                cx.set_global(queue);
                super::warm([URL.to_owned(), URL.to_owned()], cx);
                cx.spawn(async move |cx| {
                    for _ in 0..200 {
                        cx.background_executor()
                            .timer(Duration::from_millis(10))
                            .await;
                        if cx.update(|cx| !super::trim(cx)) {
                            break;
                        }
                    }
                    cx.update(|cx| {
                        let stats = super::snapshot(cx);
                        let totals = cx.global::<Scheduler>().snapshot();
                        done.store(
                            stats.bytes > 0
                                && stats.warmed == 1
                                && totals.disk_hits == 1
                                && totals.decoded == 1
                                && totals.downloads == 0,
                            std::sync::atomic::Ordering::Release,
                        );
                        cx.quit();
                    });
                })
                .detach();
            });
        assert!(completed.load(std::sync::atomic::Ordering::Acquire));
    }

    #[test]
    fn picture_budget_releases_oldest_cold_entries_and_respects_pins() {
        let now = Instant::now();
        let older = now - Duration::from_secs(1);
        let cold = [(now, "recent", Some(10)), (older, "old", Some(20))];
        let mut budget = Budget {
            count: 3,
            bytes: MAX_BYTES + 20,
        };
        assert_eq!(budget.evictions(cold.into_iter()), ["old"]);
        assert!(!budget.exceeded());
        let mut budget = Budget {
            count: 3,
            bytes: MAX_BYTES + 31,
        };
        assert_eq!(budget.evictions(cold.into_iter()), ["old", "recent"]);
        // The last picture was pinned until the user left the tab.
        assert!(budget.exceeded());
        assert_eq!(
            budget.evictions([(now, "released", Some(MAX_BYTES + 1))].into_iter()),
            ["released"]
        );
        assert!(!budget.exceeded());
    }

    #[test]
    fn over_budget_frames_only_recheck_when_pictures_leave() {
        let mut frame = FramePictures::default();
        let url = Resource::Uri("https://example.invalid/map.png".into());
        frame.start();
        frame.sources.insert(url.clone());
        assert_eq!(frame.finish(), (true, false));
        frame.start();
        frame.sources.insert(url);
        assert_eq!(frame.finish(), (false, false));
        frame.start();
        assert_eq!(frame.finish(), (true, true));
        frame.start();
        assert_eq!(frame.finish(), (false, false));
    }

    #[test]
    fn pressure_keeps_pending_downloads_until_completion() {
        let now = Instant::now();
        let mut budget = Budget {
            count: MAX_ENTRIES + 2,
            bytes: 0,
        };
        let cold = [(now, "pending", None), (now, "failed", Some(0))];
        assert_eq!(budget.evictions(cold.into_iter()), ["failed"]);
        assert!(budget.exceeded());
        budget.bytes = 128;
        assert_eq!(
            budget.evictions([(now, "finished", Some(128))].into_iter()),
            ["finished"]
        );
        assert!(!budget.exceeded());
    }
}
