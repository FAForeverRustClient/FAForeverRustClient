//! Disposable snapshots of public API responses, kept between runs so a view
//! can show the last answer at once and replace it when the request returns.
//!
//! One compressed file per response under `responses/<kind>/`, named by the
//! SHA-256 of its key. A file stores its key and API base, so a hash
//! collision or another environment reads as a miss. Each kind keeps at most
//! `limit` files; the least recently written go first. A broken file is
//! discarded, a missing directory is a miss, and nothing here is ever an
//! error the player sees: the network answer remains the source of truth.
//!
//! Only public records belong here: what the API would answer any player who
//! asked the same. The one list named after an account is the signed-in
//! player's own first page of vault replays, kept under a key of its own per
//! account. No private data, no token and no search typed by the player is
//! stored.

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::{mpsc, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

const SCHEMA: u32 = 1;
const MAX_COMPRESSED_BYTES: u64 = 8 * 1024 * 1024;
const MAX_JSON_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored<T> {
    schema: u32,
    api_base: String,
    key: String,
    /// Unix seconds.
    saved_at: i64,
    value: T,
}

/// A stored response and when it was written.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Cached<T> {
    pub value: T,
    pub saved_at: i64,
}

impl<T> Cached<T> {
    pub fn timestamp(&self) -> u32 {
        self.saved_at.clamp(0, i64::from(u32::MAX)) as u32
    }

    /// Seconds since it was written; a clock set back counts as just now.
    pub fn age_seconds(&self) -> i64 {
        (now() - self.saved_at).max(0)
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

fn file_name(key: &str) -> String {
    let digest = Sha256::digest(key.as_bytes());
    let mut name = String::with_capacity(digest.len() * 2 + 9);
    for byte in digest {
        name.push_str(&format!("{byte:02x}"));
    }
    name.push_str(".json.zst");
    name
}

fn kind_dir(kind: &str) -> Result<PathBuf, String> {
    Ok(super::cache_dir()?.join("responses").join(kind))
}

fn discard(path: &Path) {
    if let Err(error) = std::fs::remove_file(path) {
        if error.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(kind = ?error.kind(), "could not discard an unusable response cache");
        }
    }
}

pub(super) fn read_at<T: DeserializeOwned>(
    dir: &Path,
    key: &str,
    api_base: &str,
) -> Option<Cached<T>> {
    let path = dir.join(file_name(key));
    let metadata = std::fs::symlink_metadata(&path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    // Busy (an antivirus scan, another instance) is a miss, not a broken file.
    let file = std::fs::File::open(&path).ok()?;
    let decoded = (|| {
        if metadata.len() > MAX_COMPRESSED_BYTES {
            return None;
        }
        let capacity = (metadata.len().saturating_mul(5)).min(MAX_JSON_BYTES) as usize;
        let mut bytes = Vec::with_capacity(capacity);
        zstd::stream::read::Decoder::new(file)
            .ok()?
            .take(MAX_JSON_BYTES + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > MAX_JSON_BYTES {
            return None;
        }
        serde_json::from_slice::<Stored<T>>(&bytes).ok()
    })();
    match decoded {
        Some(stored) if stored.schema == SCHEMA && stored.key == key => {
            // Another API (a test server) is not broken, only someone else's.
            (stored.api_base == api_base).then_some(Cached {
                value: stored.value,
                saved_at: stored.saved_at,
            })
        }
        _ => {
            tracing::warn!("discarding an unusable response cache");
            discard(&path);
            None
        }
    }
}

pub(super) fn write_at<T: Serialize>(
    dir: &Path,
    key: &str,
    api_base: &str,
    value: &T,
    saved_at: i64,
    limit: usize,
) -> Result<(), String> {
    let bytes = serde_json::to_vec(&Stored {
        schema: SCHEMA,
        api_base: api_base.to_owned(),
        key: key.to_owned(),
        saved_at,
        value,
    })
    .map_err(|_| "could not serialize a response cache".to_string())?;
    if bytes.len() as u64 > MAX_JSON_BYTES {
        return Err("response cache is too large".into());
    }
    let compressed = zstd::stream::encode_all(bytes.as_slice(), 3)
        .map_err(|_| "could not compress a response cache".to_string())?;
    if compressed.len() as u64 > MAX_COMPRESSED_BYTES {
        return Err("compressed response cache is too large".into());
    }
    std::fs::create_dir_all(dir).map_err(|error| {
        format!(
            "could not create the response cache directory: {:?}",
            error.kind()
        )
    })?;
    let path = dir.join(file_name(key));
    super::settings_file::write_atomically(&path, &compressed)
        .map_err(|error| format!("could not replace a response cache: {:?}", error.kind()))?;
    prune(dir, &path, limit);
    Ok(())
}

/// Keep the `limit` most recently written files of a kind, `kept` always.
fn prune(dir: &Path, kept: &Path, limit: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|entry| owned(&entry.file_name().to_string_lossy()))
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            metadata
                .is_file()
                .then(|| (metadata.modified().unwrap_or(UNIX_EPOCH), entry.path()))
        })
        .collect();
    if files.len() <= limit {
        return;
    }
    files.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    let mut keep = limit.max(1);
    for (_, path) in files {
        if path == kept {
            continue;
        }
        if keep > 1 {
            keep -= 1;
            continue;
        }
        discard(&path);
    }
}

/// For callers already running on a blocking worker outside Tokio.
pub(super) fn read_blocking<T: DeserializeOwned>(
    kind: &str,
    key: &str,
    api_base: &str,
) -> Option<Cached<T>> {
    read_at(&kind_dir(kind).ok()?, key, api_base)
}

/// The stored answer for `key`, or `None` on any miss.
pub(crate) async fn read<T: DeserializeOwned + Send + 'static>(
    kind: &'static str,
    key: String,
    api_base: &str,
) -> Option<Cached<T>> {
    let dir = kind_dir(kind).ok()?;
    let api_base = api_base.to_owned();
    tokio::task::spawn_blocking(move || read_at(&dir, &key, &api_base))
        .await
        .ok()
        .flatten()
}

// One bounded FIFO keeps writes ordered and lets Clear run after queued
// saves. Never hold up a network result for compression, fsync or pruning.
type Job = Box<dyn FnOnce() + Send>;

fn worker() -> Option<&'static mpsc::SyncSender<Job>> {
    static QUEUE: OnceLock<Option<mpsc::SyncSender<Job>>> = OnceLock::new();
    QUEUE
        .get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<Job>(8);
            std::thread::Builder::new()
                .name("faf-response-cache".into())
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

pub(crate) fn write<T: Serialize + Send + 'static>(
    kind: &'static str,
    key: String,
    api_base: &str,
    value: T,
    limit: usize,
) {
    let Ok(dir) = kind_dir(kind) else {
        return;
    };
    let api_base = api_base.to_owned();
    let saved_at = now();
    if let Some(tx) = worker() {
        // Dropping a snapshot under pressure only costs a cache miss next run.
        let _ = tx.try_send(Box::new(move || {
            if let Err(error) = write_at(&dir, &key, &api_base, &value, saved_at, limit) {
                tracing::warn!(%error, kind, "could not store a response cache");
            }
        }));
    }
}

/// Write one entry and wait for it, for a caller that reads the entry back to
/// add to it: a queued write could still be pending then, or be dropped.
pub(crate) async fn write_now<T: Serialize + Send + 'static>(
    kind: &'static str,
    key: String,
    api_base: &str,
    value: T,
    limit: usize,
) {
    let Ok(dir) = kind_dir(kind) else {
        return;
    };
    let api_base = api_base.to_owned();
    let written =
        tokio::task::spawn_blocking(move || write_at(&dir, &key, &api_base, &value, now(), limit))
            .await;
    if let Ok(Err(error)) = written {
        tracing::warn!(%error, kind, "could not store a response cache");
    }
}

/// Remove every stored file for one cache `kind` on the ordered response-cache
/// worker so invalidation runs after any earlier queued writes.
pub(crate) fn clear_kind(kind: &'static str) {
    let Ok(dir) = kind_dir(kind) else {
        return;
    };
    if let Some(tx) = worker() {
        let _ = tx.try_send(Box::new(move || {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    if owned(&entry.file_name().to_string_lossy())
                        && entry.file_type().is_ok_and(|kind| kind.is_file())
                    {
                        discard(&entry.path());
                    }
                }
            }
        }));
    }
}

fn owned(name: &str) -> bool {
    name.strip_suffix(".json.zst")
        .is_some_and(|key| key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn real_directory(path: &Path) -> std::io::Result<bool> {
    match path.symlink_metadata() {
        Ok(meta) => Ok(meta.is_dir()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn inspect_at(root: &Path, clear: bool) -> std::io::Result<(u64, usize)> {
    let mut usage = (0, 0);
    if !real_directory(root)? {
        return Ok(usage);
    }
    for kind in [
        "leaderboard",
        "tutorials",
        "achievements",
        "map-pages",
        "player-history",
        "replays",
        "replay-maps",
    ] {
        let dir = root.join(kind);
        if !real_directory(&dir)? {
            continue;
        }
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            if !owned(&entry.file_name().to_string_lossy()) || !entry.file_type()?.is_file() {
                continue;
            }
            if clear {
                std::fs::remove_file(entry.path())?;
            } else {
                usage.0 += entry.metadata()?.len();
                usage.1 += 1;
            }
        }
    }
    Ok(usage)
}

fn inspect_events_at(cache_root: &Path, clear: bool) -> std::io::Result<(u64, usize)> {
    let events = cache_root.join("events");
    if !real_directory(&events)? {
        return Ok((0, 0));
    }
    let path = events.join("catalogue.json");
    let meta = match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => meta,
        Ok(_) => return Ok((0, 0)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((0, 0)),
        Err(e) => return Err(e),
    };
    if clear {
        std::fs::remove_file(&path)?;
        Ok((0, 0))
    } else {
        Ok((meta.len(), 1))
    }
}

/// Disk bytes and file count after optional removal. Call off the UI thread.
pub fn inspect_response_cache(clear: bool) -> Option<(u64, usize)> {
    let cache_root = super::cache_dir().ok()?;
    let responses_root = cache_root.join("responses");
    let (tx, rx) = mpsc::channel();
    worker()?
        .send(Box::new(move || {
            let result = (|| -> std::io::Result<(u64, usize)> {
                if !real_directory(&cache_root)? {
                    return Ok((0, 0));
                }
                let (resp_bytes, resp_files) = inspect_at(&responses_root, clear)?;
                let (evt_bytes, evt_files) = inspect_events_at(&cache_root, clear)?;
                Ok((resp_bytes + evt_bytes, resp_files + evt_files))
            })();
            let _ = tx.send(result.ok());
        }))
        .ok()?;
    rx.recv().ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_clear_only_touches_owned_files() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("leaderboard");
        write_at(&dir, "page", API, &42, 100, 8).unwrap();
        let maps = root.path().join("map-pages");
        write_at(&maps, "vault", API, &42, 100, 8).unwrap();
        let history = root.path().join("player-history");
        write_at(&history, "player-7", API, &42, 100, 8).unwrap();
        let replays = root.path().join("replays");
        write_at(&replays, "landing", API, &42, 100, 8).unwrap();
        let names = root.path().join("replay-maps");
        write_at(&names, "names", API, &42, 100, 8).unwrap();
        let unrelated = dir.join("other.json.zst");
        std::fs::write(&unrelated, b"keep").unwrap();
        let (size, count) = inspect_at(root.path(), false).unwrap();
        assert_eq!(count, 5);
        assert!(size > 0);
        assert_eq!(inspect_at(root.path(), true).unwrap(), (0, 0));
        assert!(unrelated.exists());
        assert!(!maps.join(file_name("vault")).exists());
        assert!(!history.join(file_name("player-7")).exists());
        assert!(!replays.join(file_name("landing")).exists());
        assert!(!names.join(file_name("names")).exists());
        assert!(!dir.join(file_name("page")).exists());
    }

    #[test]
    #[cfg(unix)]
    fn clearing_public_data_skips_linked_directories() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let file = other.path().join("catalogue.json");
        std::fs::write(&file, b"keep").unwrap();
        std::os::unix::fs::symlink(other.path(), root.path().join("events")).unwrap();
        assert_eq!(inspect_events_at(root.path(), true).unwrap(), (0, 0));
        assert!(file.exists());
        let responses = root.path().join("responses");
        let replays = other.path().join("replays");
        write_at(&replays, "landing", API, &42, 100, 8).unwrap();
        std::os::unix::fs::symlink(other.path(), &responses).unwrap();
        assert_eq!(inspect_at(&responses, true).unwrap(), (0, 0));
        assert!(replays.join(file_name("landing")).exists());
    }

    #[test]
    fn events_cache_is_counted_and_cleared_with_responses() {
        let root = tempfile::tempdir().unwrap();
        let events_dir = root.path().join("events");
        std::fs::create_dir_all(&events_dir).unwrap();
        let file = events_dir.join("catalogue.json");
        std::fs::write(&file, b"{\"events\":[]}").unwrap();
        let (bytes, files) = inspect_events_at(root.path(), false).unwrap();
        assert_eq!(files, 1);
        assert!(bytes > 0);
        assert_eq!(inspect_events_at(root.path(), true).unwrap(), (0, 0));
        assert!(!file.exists());
    }

    #[test]
    fn public_map_grid_round_trip() {
        use faf_domain::state::VaultMap;
        let dir = tempfile::tempdir().unwrap();
        let rows: Vec<_> = (1..=36)
            .map(|id| {
                let name = format!("Example map {id}");
                VaultMap {
                    map_id: id,
                    version_id: id,
                    display_name: name,
                    author: Some("Mapper".into()),
                    author_id: Some(7),
                    folder_name: format!("example_{id}.v0001"),
                    version: "1".into(),
                    description: "A map for four players. ".repeat(20),
                    map_type: "skirmish".into(),
                    max_players: 4,
                    width: 512,
                    height: 512,
                    games_played: 20,
                    version_games_played: 5,
                    ranked: true,
                    hidden: false,
                    recommended: true,
                    rating_tenths: 42,
                    reviews: 10,
                    created_at: "2024-05-01T12:00:00Z".into(),
                    download_url: format!("https://example.invalid/{id}.zip"),
                    thumbnail_url: format!("https://example.invalid/{id}.png"),
                    thumbnail_url_large: format!("https://example.invalid/large/{id}.png"),
                }
            })
            .collect();
        write_at(dir.path(), "grid", API, &rows, 100, 8).unwrap();
        let mut samples = Vec::new();
        for _ in 0..30 {
            let start = std::time::Instant::now();
            let saved = read_at::<Vec<VaultMap>>(dir.path(), "grid", API).unwrap();
            samples.push(start.elapsed());
            assert_eq!(saved.value, rows);
        }
        samples.sort_unstable();
        println!(
            "36 cached maps, disk read and decode: median {:?}, p95 {:?}",
            (samples[14] + samples[15]) / 2,
            samples[28]
        );
    }

    const API: &str = "https://api.example.invalid";

    #[test]
    fn round_trips_and_rejects_other_apis_keys_and_broken_files() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        write_at(dir, "boards", API, &vec!["global", "ladder_1v1"], 100, 8).unwrap();
        let cached = read_at::<Vec<String>>(dir, "boards", API).unwrap();
        assert_eq!(cached.value, ["global", "ladder_1v1"]);
        assert_eq!(cached.saved_at, 100);

        // Another environment's copy is a miss and stays for that environment.
        assert!(read_at::<Vec<String>>(dir, "boards", "https://other.invalid").is_none());
        assert!(dir.join(file_name("boards")).exists());
        // A different key is a different file.
        assert!(read_at::<Vec<String>>(dir, "leagues", API).is_none());

        // A file whose key differs (a collision) or that is cut off goes.
        let path = dir.join(file_name("boards"));
        std::fs::copy(&path, dir.join(file_name("other"))).unwrap();
        assert!(read_at::<Vec<String>>(dir, "other", API).is_none());
        assert!(!dir.join(file_name("other")).exists());
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
        assert!(read_at::<Vec<String>>(dir, "boards", API).is_none());
        assert!(!path.exists());

        // The wrong shape for the reader is broken too.
        write_at(dir, "boards", API, &7, 100, 8).unwrap();
        assert!(read_at::<Vec<String>>(dir, "boards", API).is_none());
    }

    #[test]
    fn keeps_only_the_newest_files_of_a_kind() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        for page in 1..=5 {
            write_at(dir, &format!("page {page}"), API, &page, 0, 3).unwrap();
            // Distinct modification times on coarse file systems.
            let path = dir.join(file_name(&format!("page {page}")));
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(1_000 + page as u64))
                .unwrap();
        }
        write_at(dir, "page 6", API, &6, 0, 3).unwrap();
        let left: Vec<i32> = (1..=6)
            .filter(|page| read_at::<i32>(dir, &format!("page {page}"), API).is_some())
            .collect();
        assert_eq!(left, [4, 5, 6]);
    }

    #[test]
    fn an_age_is_never_negative() {
        let future = Cached {
            value: (),
            saved_at: now() + 3_600,
        };
        assert_eq!(future.age_seconds(), 0);
        let old = Cached {
            value: (),
            saved_at: now() - 60,
        };
        assert!(old.age_seconds() >= 60);
    }
}
