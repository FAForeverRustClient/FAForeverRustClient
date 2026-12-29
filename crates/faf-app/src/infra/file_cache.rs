//! Bounded metadata cache. File stamps invalidate entries after local edits.
//!
//! Bounded twice: by entries, and, for what [`FileCache::text`] parses, by the
//! bytes of the files those entries were parsed from. A parse keeps at most
//! what its file held (`metadata_file` caps the fields it keeps well below
//! that), so the byte budget bounds what the cache holds even when every
//! entry comes from a file at the read limit, while a real collection, whose
//! files are a few kilobytes each, never reaches it.
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{de::DeserializeOwned, Deserialize, Serialize};

/// The most entries kept.
const MAX_ENTRIES: usize = 4096;

const DISK_SCHEMA: u32 = 2;
const MAX_DISK_COMPRESSED_BYTES: u64 = 8 * 1024 * 1024;
const MAX_DISK_JSON_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredEntry<T> {
    path: PathBuf,
    modified_secs: u64,
    modified_nanos: u32,
    size: u64,
    text_bytes: usize,
    value: T,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredFileCache<T> {
    schema: u32,
    entries: Vec<StoredEntry<T>>,
}

type DiskJob = Box<dyn FnOnce() + Send>;

fn disk_worker() -> Option<&'static mpsc::SyncSender<DiskJob>> {
    static QUEUE: OnceLock<Option<mpsc::SyncSender<DiskJob>>> = OnceLock::new();
    QUEUE
        .get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<DiskJob>(16);
            std::thread::Builder::new()
                .name("faf-file-cache".into())
                .spawn(move || {
                    for job in rx {
                        job();
                    }
                })
                .ok()?;
            Some(tx)
        })
        .as_ref()
}

fn discard_disk_file(path: &Path) {
    if let Err(error) = std::fs::remove_file(path) {
        if error.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(kind = ?error.kind(), "could not discard an unusable file metadata cache");
        }
    }
}

/// The most bytes of parsed files the entries may stand for. A real
/// `_scenario.lua` or `mod_info.lua` is a few kilobytes, so a full cache of
/// real ones is a fraction of this; sixteen files at the read limit fill it.
const MAX_TEXT_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug)]
struct Entries<T> {
    /// Stamp, size, value, and the bytes the value is counted as.
    values: HashMap<PathBuf, (SystemTime, u64, T, usize)>,
    order: VecDeque<PathBuf>,
    /// The sum of the counted bytes in `values`.
    text_bytes: usize,
}

#[derive(Debug)]
pub(super) struct FileCache<T> {
    entries: Mutex<Entries<T>>,
    text_budget: usize,
    dirty: Arc<AtomicBool>,
}

impl<T> Default for FileCache<T> {
    fn default() -> Self {
        Self::with_text_budget(MAX_TEXT_BYTES)
    }
}

impl<T> FileCache<T> {
    fn with_text_budget(text_budget: usize) -> Self {
        Self {
            entries: Mutex::new(Entries {
                values: HashMap::new(),
                order: VecDeque::new(),
                text_bytes: 0,
            }),
            text_budget,
            dirty: Arc::default(),
        }
    }
}

impl<T: Clone> FileCache<T> {
    pub fn get(&self, path: &Path, modified: SystemTime, size: u64) -> Option<T> {
        let entries = self
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        entries
            .values
            .get(path)
            .filter(|entry| entry.0 == modified && entry.1 == size)
            .map(|entry| entry.2.clone())
    }

    /// Keep `value`, bounded by entries only. For values that were not parsed
    /// from a file's text, such as a replay's header.
    pub fn insert(&self, path: PathBuf, modified: SystemTime, size: u64, value: T) {
        self.insert_counted(path, modified, size, value, 0);
    }

    /// Drop one path from the cache (for example after deleting the file).
    pub fn remove(&self, path: &Path) {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(evicted) = entries.values.remove(path) {
            entries.text_bytes = entries.text_bytes.saturating_sub(evicted.3);
            entries.order.retain(|existing| existing != path);
            self.dirty.store(true, Ordering::Release);
        }
    }

    /// Copy the current cache contents in insertion order for persistence.
    pub fn snapshot(&self) -> Vec<(PathBuf, SystemTime, u64, T)> {
        self.collect_entries(|path, (modified, size, value, _)| (path, modified, size, value))
    }

    fn snapshot_with_cost(&self) -> Vec<(PathBuf, SystemTime, u64, T, usize)> {
        self.collect_entries(|path, (modified, size, value, cost)| {
            (path, modified, size, value, cost)
        })
    }

    fn collect_entries<U>(
        &self,
        map: impl Fn(PathBuf, (SystemTime, u64, T, usize)) -> U,
    ) -> Vec<U> {
        let entries = self
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        entries
            .order
            .iter()
            .filter_map(|path| {
                let entry = entries.values.get(path)?;
                Some(map(path.clone(), entry.clone()))
            })
            .collect()
    }

    /// Keep `value`, counted as `text_bytes` against the byte budget.
    fn insert_counted(
        &self,
        path: PathBuf,
        modified: SystemTime,
        size: u64,
        value: T,
        text_bytes: usize,
    ) {
        self.insert_inner(path, modified, size, value, text_bytes, true);
    }

    fn insert_inner(
        &self,
        path: PathBuf,
        modified: SystemTime,
        size: u64,
        value: T,
        text_bytes: usize,
        mark_dirty: bool,
    ) {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(old) = entries
            .values
            .insert(path.clone(), (modified, size, value, text_bytes))
        {
            entries.text_bytes -= old.3;
        } else {
            entries.order.push_back(path.clone());
        }
        entries.text_bytes += text_bytes;
        // Oldest first, and never the entry just kept: one file within the
        // read limit is always smaller than the budget.
        while entries.values.len() > MAX_ENTRIES || entries.text_bytes > self.text_budget {
            if entries.values.len() <= 1 {
                break;
            }
            let Some(oldest) = entries.order.pop_front() else {
                break;
            };
            if oldest == path {
                // Refreshed just now, so it is the newest.
                entries.order.push_back(oldest);
                continue;
            }
            if let Some(evicted) = entries.values.remove(&oldest) {
                entries.text_bytes -= evicted.3;
            }
        }
        if mark_dirty {
            self.dirty.store(true, Ordering::Release);
        }
    }

    /// The value kept for `path` while its stamp and size hold and `reuse`
    /// takes it, else `load`'s, kept. `None` only when `path`'s metadata
    /// cannot be read. Blocking, for a caller already off the runtime; bounded
    /// by entries only, for compact values derived from a file.
    pub fn get_or_load(
        &self,
        path: &Path,
        reuse: impl Fn(&T) -> bool,
        load: impl FnOnce() -> T,
    ) -> Option<T> {
        let metadata = std::fs::metadata(path).ok()?;
        let modified = metadata.modified().ok()?;
        if let Some(known) = self.get(path, modified, metadata.len()).filter(reuse) {
            return Some(known);
        }
        let value = load();
        self.insert(path.to_owned(), modified, metadata.len(), value.clone());
        Some(value)
    }

    /// `path` parsed, or `None` when it cannot be read. A file larger than
    /// `max_bytes` is one that cannot be read: it is refused before it is in
    /// memory ([`read_bounded_to_string`]), and said so once per scan.
    ///
    /// [`read_bounded_to_string`]: super::metadata_file::read_bounded_to_string
    pub async fn text(&self, path: &Path, max_bytes: u64, parse: fn(&str) -> T) -> Option<T> {
        self.text_with(
            path,
            max_bytes,
            super::metadata_file::read_bounded_to_string,
            parse,
        )
        .await
    }

    /// Like [`Self::text`], decoding non-UTF-8 bytes lossily rather than
    /// rejecting legacy Lua files.
    pub async fn text_lossy(&self, path: &Path, max_bytes: u64, parse: fn(&str) -> T) -> Option<T> {
        self.text_with(
            path,
            max_bytes,
            super::metadata_file::read_bounded_to_string_lossy,
            parse,
        )
        .await
    }

    async fn text_with(
        &self,
        path: &Path,
        max_bytes: u64,
        read: fn(&Path, u64) -> std::io::Result<String>,
        parse: fn(&str) -> T,
    ) -> Option<T> {
        let metadata = tokio::fs::metadata(path).await.ok()?;
        let modified = metadata.modified().ok()?;
        if let Some(known) = self.get(path, modified, metadata.len()) {
            return Some(known);
        }
        let text = match super::metadata_file::read_async_with(path, max_bytes, read).await {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::FileTooLarge => {
                tracing::warn!(?path, %error, "skipping an oversized metadata file");
                return None;
            }
            Err(_) => return None,
        };
        let value = parse(&text);
        self.insert_counted(
            path.to_owned(),
            modified,
            metadata.len(),
            value.clone(),
            text.len(),
        );
        Some(value)
    }
}

impl<T: Clone + DeserializeOwned> FileCache<T> {
    /// Load previously persisted entries from `path` without marking the cache
    /// dirty. Corrupt or older-schema files are discarded silently.
    pub fn hydrate_from_disk(&self, path: &Path) {
        let Ok(meta) = std::fs::symlink_metadata(path) else {
            return;
        };
        if !meta.is_file() || meta.len() > MAX_DISK_COMPRESSED_BYTES {
            if meta.is_file() {
                discard_disk_file(path);
            }
            return;
        }
        let Ok(file) = std::fs::File::open(path) else {
            return;
        };
        let decoded = (|| {
            let capacity = (meta.len().saturating_mul(5)).min(MAX_DISK_JSON_BYTES) as usize;
            let mut bytes = Vec::with_capacity(capacity);
            zstd::stream::read::Decoder::new(file)
                .ok()?
                .take(MAX_DISK_JSON_BYTES + 1)
                .read_to_end(&mut bytes)
                .ok()?;
            if bytes.len() as u64 > MAX_DISK_JSON_BYTES {
                return None;
            }
            serde_json::from_slice::<StoredFileCache<T>>(&bytes).ok()
        })();
        let Some(stored) = decoded else {
            discard_disk_file(path);
            return;
        };
        if stored.schema != DISK_SCHEMA {
            discard_disk_file(path);
            return;
        }
        for entry in stored.entries {
            if entry.modified_nanos >= 1_000_000_000 || entry.text_bytes > self.text_budget {
                continue;
            }
            if let Some(modified) =
                UNIX_EPOCH.checked_add(Duration::new(entry.modified_secs, entry.modified_nanos))
            {
                self.insert_inner(
                    entry.path,
                    modified,
                    entry.size,
                    entry.value,
                    entry.text_bytes,
                    false,
                );
            }
        }
    }
}

fn write_snapshot_sync<T: Serialize>(
    path: &Path,
    snapshot: Vec<(PathBuf, SystemTime, u64, T, usize)>,
) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "file cache path has no parent".to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("could not create file cache dir: {error}"))?;
    let entries: Vec<StoredEntry<T>> = snapshot
        .into_iter()
        .filter_map(|(path, modified, size, value, text_bytes)| {
            let since = modified.duration_since(UNIX_EPOCH).ok()?;
            Some(StoredEntry {
                path,
                modified_secs: since.as_secs(),
                modified_nanos: since.subsec_nanos(),
                size,
                text_bytes,
                value,
            })
        })
        .collect();
    let stored = StoredFileCache {
        schema: DISK_SCHEMA,
        entries,
    };
    let json = serde_json::to_vec(&stored)
        .map_err(|error| format!("could not encode file cache: {error}"))?;
    if json.len() as u64 > MAX_DISK_JSON_BYTES {
        return Err("file cache snapshot exceeds size limit".into());
    }
    let mut temp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("could not create file cache temp file: {error}"))?;
    {
        let mut encoder = zstd::stream::write::Encoder::new(&mut temp, 3)
            .map_err(|error| format!("could not open file cache compressor: {error}"))?;
        std::io::Write::write_all(&mut encoder, &json)
            .map_err(|error| format!("could not compress file cache: {error}"))?;
        encoder
            .finish()
            .map_err(|error| format!("could not finish file cache compression: {error}"))?;
    }
    temp.persist(path)
        .map_err(|error| format!("could not publish file cache: {}", error.error))?;
    Ok(())
}

impl<T: Clone + Serialize + Send + 'static> FileCache<T> {
    /// Persist the current snapshot to `path` on the background worker if any
    /// entry changed since the last flush.
    pub fn flush_if_dirty_async(&self, path: PathBuf) {
        if !self.dirty.swap(false, Ordering::AcqRel) {
            return;
        }
        let Some(tx) = disk_worker() else {
            self.dirty.store(true, Ordering::Release);
            return;
        };
        let snapshot = self.snapshot_with_cost();
        let dirty = self.dirty.clone();
        if tx
            .try_send(Box::new(move || {
                if let Err(error) = write_snapshot_sync(&path, snapshot) {
                    dirty.store(true, Ordering::Release);
                    tracing::warn!(%error, "could not store file metadata cache");
                }
            }))
            .is_err()
        {
            self.dirty.store(true, Ordering::Release);
        }
    }

    #[cfg(test)]
    pub fn save_disk_sync(&self, path: &Path) -> Result<(), String> {
        self.dirty.store(false, Ordering::Release);
        write_snapshot_sync(path, self.snapshot_with_cost())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn performance_metadata_cache_reuses_reads_and_invalidates_changed_files() {
        static PARSES: AtomicUsize = AtomicUsize::new(0);
        fn parse(text: &str) -> String {
            PARSES.fetch_add(1, Ordering::Relaxed);
            text.to_owned()
        }
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("metadata.lua");
        std::fs::write(&path, "first").unwrap();
        let cache = FileCache::default();
        const MAX: u64 = 1024;
        assert_eq!(
            cache.text(&path, MAX, parse).await.as_deref(),
            Some("first")
        );
        assert_eq!(
            cache.text(&path, MAX, parse).await.as_deref(),
            Some("first")
        );
        assert_eq!(PARSES.load(Ordering::Relaxed), 1);
        std::fs::write(&path, "changed contents").unwrap();
        assert_eq!(
            cache.text(&path, MAX, parse).await.as_deref(),
            Some("changed contents")
        );
        assert_eq!(PARSES.load(Ordering::Relaxed), 2);
        std::fs::remove_file(&path).unwrap();
        assert!(cache.text(&path, MAX, parse).await.is_none());
    }

    /// Many files, each within the read limit, cannot add up past the byte
    /// budget: the oldest entries go first, and what fits stays cached.
    #[tokio::test]
    async fn metadata_cache_stays_within_its_byte_budget() {
        fn keep(text: &str) -> String {
            text.to_owned()
        }
        let folder = tempfile::tempdir().unwrap();
        let cache = FileCache::with_text_budget(10);
        let mut paths = Vec::new();
        for index in 0..4 {
            let path = folder.path().join(format!("{index}_scenario.lua"));
            std::fs::write(&path, "abcd").unwrap();
            assert_eq!(cache.text(&path, 1024, keep).await.as_deref(), Some("abcd"));
            paths.push(path);
        }

        let entries = cache.entries.lock().unwrap();
        assert_eq!(entries.text_bytes, 8, "two four-byte files fit in ten");
        assert_eq!(entries.values.len(), 2);
        assert!(entries.values.contains_key(&paths[2]));
        assert!(entries.values.contains_key(&paths[3]));
    }

    #[tokio::test]
    async fn disk_persistence_round_trips_and_skips_reparse_after_restart() {
        static PARSES: AtomicUsize = AtomicUsize::new(0);
        fn parse(text: &str) -> String {
            PARSES.fetch_add(1, Ordering::Relaxed);
            text.to_owned()
        }
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("map_scenario.lua");
        std::fs::write(&file, "ScenarioInfo = { name = 'Alpha' }").unwrap();
        let cache_file = folder.path().join("scenarios.zst");

        let first = FileCache::default();
        assert_eq!(
            first.text(&file, 1024, parse).await.as_deref(),
            Some("ScenarioInfo = { name = 'Alpha' }")
        );
        assert_eq!(PARSES.load(Ordering::Relaxed), 1);
        first.save_disk_sync(&cache_file).unwrap();

        let restarted = FileCache::default();
        restarted.hydrate_from_disk(&cache_file);
        assert!(!restarted.dirty.load(Ordering::Acquire));
        assert_eq!(
            restarted.text(&file, 1024, parse).await.as_deref(),
            Some("ScenarioInfo = { name = 'Alpha' }")
        );
        assert_eq!(PARSES.load(Ordering::Relaxed), 1);

        std::fs::write(&file, "ScenarioInfo = { name = 'Beta' }").unwrap();
        assert_eq!(
            restarted.text(&file, 1024, parse).await.as_deref(),
            Some("ScenarioInfo = { name = 'Beta' }")
        );
        assert_eq!(PARSES.load(Ordering::Relaxed), 2);
        assert!(restarted.dirty.load(Ordering::Acquire));
    }

    #[test]
    fn restored_text_counts_towards_the_next_eviction() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("metadata.zst");
        let first = FileCache::with_text_budget(10);
        first.insert_counted("old".into(), UNIX_EPOCH, 3, "old".to_owned(), 6);
        first.save_disk_sync(&path).unwrap();
        let restored = FileCache::with_text_budget(10);
        restored.hydrate_from_disk(&path);
        assert_eq!(restored.entries.lock().unwrap().text_bytes, 6);
        restored.insert_counted("new".into(), UNIX_EPOCH, 5, "new".to_owned(), 5);
        assert!(restored.get(Path::new("old"), UNIX_EPOCH, 3).is_none());
        assert_eq!(restored.entries.lock().unwrap().text_bytes, 5);
    }

    #[test]
    fn disk_persistence_discards_corrupt_cache_file() {
        let folder = tempfile::tempdir().unwrap();
        let cache_file = folder.path().join("corrupt.zst");
        std::fs::write(&cache_file, b"not zstd").unwrap();
        let cache: FileCache<String> = FileCache::default();
        cache.hydrate_from_disk(&cache_file);
        assert!(!cache_file.exists());
        assert!(cache.snapshot().is_empty());
    }
}
