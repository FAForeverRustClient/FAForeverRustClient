//! Compressed disk caches for the replay library and command-stream parsers.
//!
//! - **Local replay index** (`local_replays_index.zst`): persists parsed
//!   [`LocalReplay`] headers keyed by `(path, modified, file_size)` so opening
//!   the Local tab on a fresh launch skips re-opening and decompressing
//!   thousands of unchanged `.fafreplay` files.
//! - **Replay details and analysis** (`replay_analysis/<sha256>.json.zst`):
//!   persists parsed [`ReplayDetails`] and [`ReplayAnalysis`] results keyed by
//!   `(path, uid, file_size, modified)` so reopening a replay's details or analysis
//!   panel skips re-walking the binary command stream.
//!
//! Writes are atomic (temp file + rename) and bounded; corrupt or older-schema
//! files are discarded silently so the replay files themselves remain the
//! source of truth.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use faf_domain::state::{LocalReplay, ReplayAnalysis, ReplayDetails};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};

const LOCAL_INDEX_SCHEMA: u32 = 1;
const ANALYSIS_SCHEMA: u32 = 1;
const MAX_COMPRESSED_BYTES: u64 = 8 * 1024 * 1024;
const MAX_JSON_BYTES: u64 = 32 * 1024 * 1024;
const ANALYSIS_CACHE_LIMIT: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FileStamp {
    path_hash: [u8; 32],
    pub size: u64,
    pub modified_secs: u64,
    pub modified_nanos: u32,
}

impl FileStamp {
    pub(super) fn from_path(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        let modified = meta.modified().ok()?;
        let since = modified.duration_since(UNIX_EPOCH).ok()?;
        Some(Self {
            path_hash: Sha256::digest(path.as_os_str().as_encoded_bytes()).into(),
            size: meta.len(),
            modified_secs: since.as_secs(),
            modified_nanos: since.subsec_nanos(),
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredLocalEntry {
    path: PathBuf,
    modified_secs: u64,
    modified_nanos: u32,
    size: u64,
    replay: LocalReplay,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredLocalIndex {
    schema: u32,
    entries: Vec<StoredLocalEntry>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredReplayArtifact<T> {
    schema: u32,
    key: String,
    value: T,
}

type Job = Box<dyn FnOnce() + Send>;

fn worker() -> Option<&'static mpsc::SyncSender<Job>> {
    static QUEUE: OnceLock<Option<mpsc::SyncSender<Job>>> = OnceLock::new();
    QUEUE
        .get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<Job>(16);
            std::thread::Builder::new()
                .name("faf-replay-cache".into())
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

fn discard(path: &Path) {
    if let Err(error) = std::fs::remove_file(path) {
        if error.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(kind = ?error.kind(), "could not discard an unusable replay cache");
        }
    }
}

fn read_zstd_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let decoded = (|| {
        if meta.len() > MAX_COMPRESSED_BYTES {
            return None;
        }
        let capacity = (meta.len().saturating_mul(5)).min(MAX_JSON_BYTES) as usize;
        let mut bytes = Vec::with_capacity(capacity);
        zstd::stream::read::Decoder::new(file)
            .ok()?
            .take(MAX_JSON_BYTES + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > MAX_JSON_BYTES {
            return None;
        }
        serde_json::from_slice::<T>(&bytes).ok()
    })();
    if decoded.is_none() {
        discard(path);
    }
    decoded
}

fn write_zstd_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "replay cache path has no parent".to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("could not create replay cache dir: {error}"))?;
    let json = serde_json::to_vec(value)
        .map_err(|error| format!("could not encode replay cache: {error}"))?;
    if json.len() as u64 > MAX_JSON_BYTES {
        return Err("replay cache entry exceeds size limit".into());
    }
    let mut temp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("could not create replay cache temp file: {error}"))?;
    {
        let mut encoder = zstd::stream::write::Encoder::new(&mut temp, 3)
            .map_err(|error| format!("could not open replay cache compressor: {error}"))?;
        std::io::Write::write_all(&mut encoder, &json)
            .map_err(|error| format!("could not compress replay cache: {error}"))?;
        encoder
            .finish()
            .map_err(|error| format!("could not finish replay cache compression: {error}"))?;
    }
    temp.persist(path)
        .map_err(|error| format!("could not publish replay cache: {}", error.error))?;
    Ok(())
}

pub(super) fn load_local_index(path: &Path) -> Vec<(PathBuf, SystemTime, u64, LocalReplay)> {
    let Some(stored) = read_zstd_json::<StoredLocalIndex>(path) else {
        return Vec::new();
    };
    if stored.schema != LOCAL_INDEX_SCHEMA {
        discard(path);
        return Vec::new();
    }
    stored
        .entries
        .into_iter()
        .filter_map(|entry| {
            let modified =
                UNIX_EPOCH.checked_add(Duration::new(entry.modified_secs, entry.modified_nanos))?;
            Some((entry.path, modified, entry.size, entry.replay))
        })
        .collect()
}

pub(super) fn save_local_index_sync(
    path: &Path,
    entries: Vec<(PathBuf, SystemTime, u64, LocalReplay)>,
) -> Result<(), String> {
    let stored_entries: Vec<StoredLocalEntry> = entries
        .into_iter()
        .filter_map(|(path, modified, size, replay)| {
            let since = modified.duration_since(UNIX_EPOCH).ok()?;
            Some(StoredLocalEntry {
                path,
                modified_secs: since.as_secs(),
                modified_nanos: since.subsec_nanos(),
                size,
                replay,
            })
        })
        .collect();
    let stored = StoredLocalIndex {
        schema: LOCAL_INDEX_SCHEMA,
        entries: stored_entries,
    };
    write_zstd_json_atomic(path, &stored)
}

pub(super) fn save_local_index_async(
    path: PathBuf,
    entries: Vec<(PathBuf, SystemTime, u64, LocalReplay)>,
) {
    if let Some(tx) = worker() {
        let _ = tx.try_send(Box::new(move || {
            if let Err(error) = save_local_index_sync(&path, entries) {
                tracing::warn!(%error, "could not store local replay index");
            }
        }));
    }
}

fn artifact_key(kind: &str, uid: i32, stamp: FileStamp) -> String {
    format!(
        "{kind}-v{ANALYSIS_SCHEMA} {uid} {} {}.{} {:02x?}",
        stamp.size, stamp.modified_secs, stamp.modified_nanos, stamp.path_hash
    )
}

fn artifact_file_name(key: &str) -> String {
    let digest = Sha256::digest(key.as_bytes());
    let mut name = String::with_capacity(digest.len() * 2 + 9);
    for byte in digest {
        name.push_str(&format!("{byte:02x}"));
    }
    name.push_str(".json.zst");
    name
}

fn owned_artifact(name: &str) -> bool {
    name.strip_suffix(".json.zst")
        .is_some_and(|key| key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn prune_artifacts(dir: &Path, kept: &Path, limit: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|entry| owned_artifact(&entry.file_name().to_string_lossy()))
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            meta.is_file()
                .then(|| (meta.modified().unwrap_or(UNIX_EPOCH), entry.path()))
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

fn read_artifact<T: DeserializeOwned>(
    dir: &Path,
    kind: &str,
    uid: i32,
    stamp: FileStamp,
) -> Option<T> {
    let key = artifact_key(kind, uid, stamp);
    let path = dir.join(artifact_file_name(&key));
    let stored = read_zstd_json::<StoredReplayArtifact<T>>(&path)?;
    if stored.schema != ANALYSIS_SCHEMA || stored.key != key {
        discard(&path);
        return None;
    }
    Some(stored.value)
}

fn write_artifact_sync<T: Serialize>(
    dir: &Path,
    kind: &str,
    uid: i32,
    stamp: FileStamp,
    value: &T,
    limit: usize,
) -> Result<(), String> {
    let key = artifact_key(kind, uid, stamp);
    let path = dir.join(artifact_file_name(&key));
    let stored = StoredReplayArtifact {
        schema: ANALYSIS_SCHEMA,
        key,
        value,
    };
    write_zstd_json_atomic(&path, &stored)?;
    prune_artifacts(dir, &path, limit);
    Ok(())
}

pub(super) async fn load_details(
    dir: PathBuf,
    uid: i32,
    stamp: FileStamp,
) -> Option<ReplayDetails> {
    tokio::task::spawn_blocking(move || read_artifact(&dir, "details", uid, stamp))
        .await
        .ok()
        .flatten()
}

pub(super) fn save_details_async(dir: PathBuf, uid: i32, stamp: FileStamp, details: ReplayDetails) {
    if let Some(tx) = worker() {
        let _ = tx.try_send(Box::new(move || {
            if let Err(error) =
                write_artifact_sync(&dir, "details", uid, stamp, &details, ANALYSIS_CACHE_LIMIT)
            {
                tracing::warn!(%error, uid, "could not store replay details cache");
            }
        }));
    }
}

pub(super) async fn load_analysis(
    dir: PathBuf,
    uid: i32,
    stamp: FileStamp,
) -> Option<ReplayAnalysis> {
    tokio::task::spawn_blocking(move || read_artifact(&dir, "analysis", uid, stamp))
        .await
        .ok()
        .flatten()
}

pub(super) fn save_analysis_async(
    dir: PathBuf,
    uid: i32,
    stamp: FileStamp,
    analysis: ReplayAnalysis,
) {
    if let Some(tx) = worker() {
        let _ = tx.try_send(Box::new(move || {
            if let Err(error) = write_artifact_sync(
                &dir,
                "analysis",
                uid,
                stamp,
                &analysis,
                ANALYSIS_CACHE_LIMIT,
            ) {
                tracing::warn!(%error, uid, "could not store replay analysis cache");
            }
        }));
    }
}

fn is_cached_replay_file(name: &str) -> bool {
    // The cache root is shared. Only claim names produced by the vault and decoder.
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    if ext == "scfareplay" {
        if let Some(hash) = stem.strip_prefix("replay_") {
            return hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit());
        }
    }
    matches!(ext, "fafreplay" | "scfareplay")
        && stem
            .parse::<i32>()
            .is_ok_and(|uid| uid > 0 && uid.to_string() == stem)
}

fn inspect_replay_cache_at(cache_root: &Path, clear: bool) -> std::io::Result<(u64, usize)> {
    let mut usage = (0u64, 0usize);
    match cache_root.symlink_metadata() {
        Ok(meta) if !meta.is_dir() => return Ok(usage),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(usage),
        result => {
            result?;
        }
    }

    // 1. Persistent local replay header index.
    let index_path = cache_root.join("local_replays_index.zst");
    match index_path.symlink_metadata() {
        Ok(meta) if meta.is_file() => {
            if clear {
                std::fs::remove_file(&index_path)?;
            } else {
                usage.0 += meta.len();
                usage.1 += 1;
            }
        }
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }

    // 2. Parsed replay details and analysis snapshots.
    let analysis_dir = cache_root.join("replay_analysis");
    match analysis_dir.symlink_metadata() {
        Ok(meta) if meta.is_dir() => {
            for entry in std::fs::read_dir(&analysis_dir)? {
                let entry = entry?;
                if !owned_artifact(&entry.file_name().to_string_lossy())
                    || !entry.file_type()?.is_file()
                {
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
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }

    // 3. Downloaded or extracted vault replay files stored directly in cache_dir().
    for entry in std::fs::read_dir(cache_root)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        if !is_cached_replay_file(&entry.file_name().to_string_lossy()) {
            continue;
        }
        if clear {
            std::fs::remove_file(entry.path())?;
        } else {
            usage.0 += entry.metadata()?.len();
            usage.1 += 1;
        }
    }
    Ok(usage)
}

/// Disk bytes and file count for the replay cache (local replay index, parsed
/// details/analysis, and temporary downloaded vault replays) after optional
/// removal. Runs on the ordered replay-cache worker; call off the UI thread.
pub fn inspect_replay_cache(clear: bool) -> Option<(u64, usize)> {
    let cache_root = crate::infra::cache_dir().ok()?;
    let (tx, rx) = mpsc::channel();
    worker()?
        .send(Box::new(move || {
            let _ = tx.send(inspect_replay_cache_at(&cache_root, clear).ok());
        }))
        .ok()?;
    rx.recv().ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::state::{LocalReplayStatus, ReplayGameOption};

    fn sample_local_replay(name: &str) -> LocalReplay {
        LocalReplay {
            path: format!("/replays/{name}.fafreplay"),
            file_name: format!("{name}.fafreplay"),
            uid: Some(42),
            map: "Seton's Clutch".into(),
            mod_name: "faf".into(),
            title: name.into(),
            recorder: "Player".into(),
            start_time: Some(1_700_000_000),
            duration_seconds: Some(1_800),
            modified_time: 1_700_000_000,
            file_size_bytes: 12_345,
            num_players: 2,
            teams: Vec::new(),
            average_rating: Some(1500),
            sim_mods: Vec::new(),
            status: LocalReplayStatus::Legacy,
            watchable: true,
            game_version: Some(3814),
        }
    }

    #[test]
    fn local_index_round_trips_and_discards_corrupt_files() {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join("local_replays_index.zst");
        let modified = UNIX_EPOCH + Duration::new(1_700_000_000, 123_456);
        let replay = sample_local_replay("match");
        let path = PathBuf::from("/replays/match.fafreplay");

        save_local_index_sync(
            &index,
            vec![(path.clone(), modified, 12_345, replay.clone())],
        )
        .unwrap();
        let loaded = load_local_index(&index);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].0, path);
        assert_eq!(loaded[0].1, modified);
        assert_eq!(loaded[0].2, 12_345);
        assert_eq!(loaded[0].3, replay);

        std::fs::write(&index, b"not zstd").unwrap();
        assert!(load_local_index(&index).is_empty());
        assert!(!index.exists());
    }

    #[test]
    fn analysis_and_details_round_trip_and_invalidate_on_stamp_change() {
        let dir = tempfile::tempdir().unwrap();
        let stamp = FileStamp {
            path_hash: [1; 32],
            size: 50_000,
            modified_secs: 1_700_000_000,
            modified_nanos: 0,
        };
        let details = ReplayDetails {
            game_options: vec![ReplayGameOption {
                key: "Share".into(),
                value: "FullShare".into(),
            }],
            chat_messages: Vec::new(),
            command_stats: Vec::new(),
            sim_seconds: 1200,
            sim_mods: Vec::new(),
            game_version: Some(3814),
        };
        let analysis = ReplayAnalysis {
            uid: 99,
            ticks: 12_000,
            ..ReplayAnalysis::default()
        };

        write_artifact_sync(dir.path(), "details", 99, stamp, &details, 8).unwrap();
        write_artifact_sync(dir.path(), "analysis", 99, stamp, &analysis, 8).unwrap();

        assert_eq!(
            read_artifact::<ReplayDetails>(dir.path(), "details", 99, stamp),
            Some(details)
        );
        assert_eq!(
            read_artifact::<ReplayAnalysis>(dir.path(), "analysis", 99, stamp),
            Some(analysis)
        );

        let other_path = FileStamp {
            path_hash: [2; 32],
            ..stamp
        };
        assert!(read_artifact::<ReplayDetails>(dir.path(), "details", 99, other_path).is_none());
        assert!(read_artifact::<ReplayAnalysis>(dir.path(), "analysis", 99, other_path).is_none());
        let changed = FileStamp {
            size: 50_001,
            ..stamp
        };
        assert!(read_artifact::<ReplayDetails>(dir.path(), "details", 99, changed).is_none());
        assert!(read_artifact::<ReplayAnalysis>(dir.path(), "analysis", 99, changed).is_none());
    }

    #[test]
    fn prunes_oldest_entries_above_limit() {
        let dir = tempfile::tempdir().unwrap();
        for uid in 1..=5 {
            let stamp = FileStamp {
                path_hash: [1; 32],
                size: 100 + uid as u64,
                modified_secs: 1_700_000_000 + uid as u64,
                modified_nanos: 0,
            };
            let analysis = ReplayAnalysis {
                uid,
                ticks: uid as u32 * 100,
                ..ReplayAnalysis::default()
            };
            write_artifact_sync(dir.path(), "analysis", uid, stamp, &analysis, 2).unwrap();
        }
        let count = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| owned_artifact(&entry.file_name().to_string_lossy()))
            .count();
        assert_eq!(count, 2);
    }

    #[test]
    fn inspect_replay_cache_counts_and_clears_only_owned_replay_files() {
        let root = tempfile::tempdir().unwrap();
        let index = root.path().join("local_replays_index.zst");
        save_local_index_sync(&index, Vec::new()).unwrap();

        let analysis_dir = root.path().join("replay_analysis");
        let stamp = FileStamp {
            size: 100,
            modified_secs: 1_700_000_000,
            modified_nanos: 0,
            path_hash: [1; 32],
        };
        write_artifact_sync(
            &analysis_dir,
            "analysis",
            42,
            stamp,
            &ReplayAnalysis::default(),
            8,
        )
        .unwrap();
        let downloaded = root.path().join("42.fafreplay");
        std::fs::write(&downloaded, b"replay-bytes").unwrap();
        let extracted = root.path().join("42.scfareplay");
        std::fs::write(&extracted, b"body-bytes").unwrap();
        let unrelated = root.path().join("keep-me.json");
        let personal = root.path().join("favorite.fafreplay");
        std::fs::write(&personal, b"keep").unwrap();
        let decoded = root.path().join("replay_0123456789abcdef.scfareplay");
        std::fs::write(&decoded, b"decoded").unwrap();
        std::fs::write(&unrelated, b"keep").unwrap();

        let (bytes, files) = inspect_replay_cache_at(root.path(), false).unwrap();
        assert_eq!(files, 5);
        assert!(bytes > 0);

        assert_eq!(inspect_replay_cache_at(root.path(), true).unwrap(), (0, 0));
        assert!(!index.exists());
        assert!(!downloaded.exists());
        assert!(!extracted.exists());
        assert!(!decoded.exists());
        assert!(personal.exists());
        assert!(unrelated.exists());
    }
}
