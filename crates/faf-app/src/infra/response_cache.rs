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
//! Only responses that are the same for every player belong here. Nothing
//! that carries an account's own data, a token or a search typed by the
//! player is stored.

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::{Path, PathBuf},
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

fn read_at<T: DeserializeOwned>(dir: &Path, key: &str, api_base: &str) -> Option<Cached<T>> {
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
        let mut bytes = Vec::new();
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

fn write_at<T: Serialize>(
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
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".json.zst"))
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

/// Store the answer for `key`. A failure is logged and otherwise ignored:
/// the next run simply asks the network again.
pub(crate) async fn write<T: Serialize + Send + 'static>(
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

#[cfg(test)]
mod tests {
    use super::*;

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
