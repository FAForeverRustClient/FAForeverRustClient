//! One remote picture cache across windows. Keep GPUI's decoder, view
//! subscriptions and fallbacks, but release cold entries and their atlas tiles.
use std::collections::{HashMap, HashSet};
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
}

impl Global for Pictures {}

#[derive(Default)]
struct FramePictures {
    collecting: bool,
    sources: HashSet<Resource>,
    previous: HashSet<Resource>,
}

impl FramePictures {
    fn start(&mut self, over_budget: bool) {
        self.collecting = true;
        if over_budget {
            std::mem::swap(&mut self.sources, &mut self.previous);
        }
        self.sources.clear();
    }

    fn finish(&mut self) -> bool {
        self.collecting = false;
        let unpinned = !self.previous.is_subset(&self.sources);
        self.previous.clear();
        unpinned
    }
}

struct Entry {
    item: ImageCacheItem,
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
        let cache = cx.default_global::<Pictures>();
        if cache.frames.remove(&id).is_some() && cache.over_budget {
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
    frame.start(cache.over_budget);
    cx.defer(move |cx| {
        let cache = cx.default_global::<Pictures>();
        let Some(frame) = cache.frames.get_mut(&id) else {
            return;
        };
        let unpinned = frame.finish();
        // Recheck pressure on a change of working set, even if all pictures
        // in this frame were hits. A stationary window needs no idle timer.
        if unpinned && cache.over_budget {
            schedule_trim(cx);
        }
    });
}

pub(crate) fn load(
    source: &Resource,
    window: &Window,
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
        return entry.item.use_image(window);
    }
    let item = ImageCacheItem::new(source, cx);
    let result = item.use_image(window);
    let cache = cx.default_global::<Pictures>();
    cache.entries.insert(
        source.clone(),
        Entry {
            item,
            last_used: Instant::now(),
            bytes: None,
        },
    );
    schedule_trim(cx);
    result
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
    let cache = cx.default_global::<Pictures>();
    let mut budget = Budget {
        count: cache.entries.len(),
        bytes: 0,
    };
    let mut pending = false;
    for entry in cache.entries.values_mut() {
        if entry.bytes.is_none() {
            entry.bytes = entry.item.get().map(|result| {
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
            let entry = cache.entries.remove(&key).unwrap();
            if let Some(Ok(image)) = entry.item.get() {
                released.push(image);
            }
        }
    }
    cache.over_budget = budget.exceeded();
    cache.scheduled = pending;
    for image in released {
        cx.drop_image(image, None);
    }
    pending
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
        // A pending ImageCacheItem owns both its task and the notifications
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
        frame.start(false);
        frame.sources.insert(url.clone());
        assert!(!frame.finish());
        frame.start(true);
        frame.sources.insert(url);
        assert!(!frame.finish());
        frame.start(true);
        assert!(frame.finish());
        frame.start(true);
        assert!(!frame.finish());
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
