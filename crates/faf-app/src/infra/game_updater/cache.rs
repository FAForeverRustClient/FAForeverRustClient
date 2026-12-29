//! The game-file cache's manifest and its upkeep: which builds are cached,
//! the `versions` folder that mirrors them, and pruning, expiry, inspection
//! and clearing.
//!
//! Separate from the store itself (`content_store`), which knows files only by
//! checksum: this is the index that names them as builds, and the settings
//! page's view of it.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ports::InstalledBuild;

use super::content_store::{mirror_into, ContentStore};
use super::install::read_exe_version;
use super::safe_join_file;
use super::update::clear_file_list_cache;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub(super) struct CacheManifest {
    #[serde(default)]
    pub(super) entries: Vec<CacheManifestEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheManifestEntry {
    #[serde(default)]
    pub protected: bool,
    pub featured_mod: String,
    pub version: Option<i32>,
    pub resolved_version: i32,
    pub name: String,
    pub url: Option<String>,
    pub git_short_sha: Option<String>,
    pub signature: Option<String>,
    #[serde(default)]
    pub files: Vec<CachedFileInfo>,
    #[serde(default)]
    pub updated_at: u64,
    /// For an overlay (`nomads`, `coop`, ...): the `faf` build installed
    /// under it when it was cached. A replay prefers the entry cached over its
    /// own engine build, but what staging puts under an overlay is always the
    /// replay's engine build, never a guess: it used to take the newest cached
    /// `faf`, which for an older overlay is a base it was never played on.
    /// `None` for a base build, and for entries cached before this was
    /// recorded; how those are matched is `replay_version`'s
    /// `established_revision`.
    #[serde(default)]
    pub base_version: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedFileInfo {
    pub group: String,
    pub md5: String,
    #[serde(default)]
    pub name: Option<String>,
}

/// Mirror one manifest entry into the `versions` folder the settings page
/// reveals, as links to the store.
///
/// A browsing view only: nothing launches from it, so its entries are not
/// hashed here (that would reread every cached build on each cache
/// inspection). Damage is caught where it matters, when a build is staged.
fn sync_version_folder(cache_dir: &Path, entry: &CacheManifestEntry) {
    let parent = match cache_dir.parent() {
        Some(p) => p,
        None => return,
    };
    let versions_dir = parent.join("versions");
    let folder_name = crate::infra::sanitize_folder_name(&entry.name);
    let version_dir = versions_dir.join(folder_name);
    if versions_dir.is_symlink() || version_dir.is_symlink() || cache_dir.is_symlink() {
        return;
    }
    for f in &entry.files {
        let file_name = match &f.name {
            Some(n) => n.as_str(),
            None => continue,
        };
        let Some(src) = stored_path(cache_dir, f) else {
            continue;
        };
        if !src.is_file() {
            continue;
        }
        let Ok(dst) = safe_join_file(&version_dir, &f.group, file_name) else {
            continue;
        };
        let _ = mirror_into(&src, &dst);
    }
}

pub(super) fn load_cache_manifest(cache_dir: &Path) -> CacheManifest {
    let manifest_path = cache_dir.join("cache_manifest.json");
    if let Ok(content) = std::fs::read_to_string(manifest_path) {
        if let Ok(m) = serde_json::from_str::<CacheManifest>(&content) {
            return m;
        }
    }
    CacheManifest::default()
}

/// Held around every read-modify-write of the manifest.
///
/// A replay staging and a live install hold different install leases, so two
/// of them can finish at once; each read the manifest, added its own entry and
/// wrote the file back, and the second write dropped the first entry. One lock
/// for the process is enough: there is one manifest per cache, and a write is
/// a few kilobytes.
static MANIFEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock_manifest() -> std::sync::MutexGuard<'static, ()> {
    MANIFEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Replace the manifest whole, so a crash or a full disk mid-write leaves the
/// previous one rather than half of a new one.
fn write_cache_manifest(cache_dir: &Path, manifest: &CacheManifest) -> bool {
    let manifest_path = cache_dir.join("cache_manifest.json");
    if let Ok(json) = serde_json::to_string_pretty(manifest) {
        if let Err(error) =
            crate::infra::settings_file::write_atomically(&manifest_path, json.as_bytes())
        {
            tracing::warn!(%error, "could not write the game cache manifest");
            return false;
        }
        return true;
    }
    false
}

pub(super) fn save_cache_manifest_entry(cache_dir: &Path, mut entry: CacheManifestEntry) {
    if !cache_dir.is_dir() {
        let _ = std::fs::create_dir_all(cache_dir);
    }
    let _manifest = lock_manifest();
    sync_version_folder(cache_dir, &entry);
    let mut manifest = load_cache_manifest(cache_dir);
    manifest.entries.retain(|e| {
        let same = e.featured_mod == entry.featured_mod
            && e.resolved_version == entry.resolved_version
            && e.git_short_sha == entry.git_short_sha
            && e.name == entry.name;
        entry.protected |= same && e.protected;
        !same
    });
    manifest.entries.push(entry);
    write_cache_manifest(cache_dir, &manifest);
}

/// Normalized store key so case-insensitive filesystems (Windows/macOS) match
/// manifest entries and directory scans regardless of hex or folder casing.
fn normalized_file_key(group: &str, md5: &str) -> (String, String) {
    (group.to_ascii_lowercase(), md5.to_ascii_lowercase())
}

/// Normalized path key for set membership checks on case-insensitive platforms.
fn normalized_path_key(path: &Path) -> String {
    let text = path.to_string_lossy();
    #[cfg(any(windows, target_os = "macos"))]
    {
        text.to_ascii_lowercase()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        text.into_owned()
    }
}

fn required_by<'a>(
    entry: &CacheManifestEntry,
    entries: &'a [CacheManifestEntry],
) -> Option<&'a str> {
    if entry.featured_mod != "faf" {
        return None;
    }
    entries
        .iter()
        .find(|overlay| overlay.protected && overlay.base_version == Some(entry.resolved_version))
        .map(|overlay| overlay.name.as_str())
}

fn is_entry_protected(entry: &CacheManifestEntry, entries: &[CacheManifestEntry]) -> bool {
    entry.protected || required_by(entry, entries).is_some()
}

fn remove_version_mirror(versions_dir: &Path, folder_name: &str) {
    if versions_dir.is_symlink() {
        return;
    }
    let target = versions_dir.join(folder_name);
    if target.is_symlink() {
        return;
    }
    if let (Ok(canonical_root), Ok(canonical_target)) =
        (versions_dir.canonicalize(), target.canonicalize())
    {
        if canonical_target.starts_with(&canonical_root) && canonical_target != canonical_root {
            let _ = std::fs::remove_dir_all(canonical_target);
        }
    }
}

#[cfg(test)]
fn prune_cache_manifest(cache_dir: &Path) {
    let _guard = lock_manifest();
    prune_cache_manifest_locked(cache_dir);
}

fn prune_cache_manifest_locked(cache_dir: &Path) {
    let mut manifest = load_cache_manifest(cache_dir);
    if manifest.entries.is_empty() {
        return;
    }
    let parent = cache_dir.parent();
    let versions_dir = parent.map(|p| p.join("versions"));
    let mut dropped_folders = Vec::new();

    // An entry is a whole build or nothing. Shrinking it to the files still
    // stored made it a partial build that staged "successfully": a replay of
    // it then ran with the rest of whatever build was installed before, and
    // desynced or crashed. Dropped, the build is downloaded again instead,
    // which is what staging already does when a listed file is missing.
    manifest.entries.retain(|entry| {
        let keep = entry
            .files
            .iter()
            .all(|f| stored_path(cache_dir, f).is_some_and(|p| p.is_file()));
        if !keep {
            dropped_folders.push(crate::infra::sanitize_folder_name(&entry.name));
        }
        keep
    });
    if let Some(v_dir) = &versions_dir {
        for folder_name in dropped_folders {
            let still_used = manifest.entries.iter().any(|entry| {
                crate::infra::sanitize_folder_name(&entry.name).eq_ignore_ascii_case(&folder_name)
            });
            if !still_used {
                remove_version_mirror(v_dir, &folder_name);
            }
        }
    }
    write_cache_manifest(cache_dir, &manifest);
}

/// Resolve only manifest entries in the store, never paths supplied by a view.
fn build_files<'a>(
    root: &'a Path,
    entry: &'a CacheManifestEntry,
) -> impl Iterator<Item = PathBuf> + 'a {
    entry
        .files
        .iter()
        .filter_map(move |file| stored_path(root, file))
}

// Older manifests may use uppercase hex for a lowercase file on Linux.
fn stored_path(root: &Path, file: &CachedFileInfo) -> Option<PathBuf> {
    let store = ContentStore::new(root);
    let path = store.entry_path(&file.group, &file.md5).ok()?;
    if file.md5.bytes().any(|b| b.is_ascii_uppercase()) && !path.exists() {
        return store
            .entry_path(&file.group, &file.md5.to_ascii_lowercase())
            .ok();
    }
    Some(path)
}

pub(crate) fn manage_version(root: &Path, name: &str, version: i32, protect: Option<bool>) {
    if root.is_symlink() {
        return;
    }
    let _guard = lock_manifest();
    let mut manifest = load_cache_manifest(root);
    let matched: Vec<usize> = manifest
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.name == name && entry.resolved_version == version)
        .map(|(index, _)| index)
        .collect();
    if matched.is_empty() {
        return;
    }
    if let Some(value) = protect {
        for index in matched {
            manifest.entries[index].protected = value;
        }
        write_cache_manifest(root, &manifest);
        return;
    }
    if matched
        .iter()
        .any(|&index| is_entry_protected(&manifest.entries[index], &manifest.entries))
    {
        return;
    }

    let retained_keys: std::collections::HashSet<(String, String)> = manifest
        .entries
        .iter()
        .enumerate()
        .filter(|(index, _)| !matched.contains(index))
        .flat_map(|(_, entry)| {
            entry
                .files
                .iter()
                .map(|file| normalized_file_key(&file.group, &file.md5))
        })
        .collect();

    let Ok(canonical) = root.canonicalize() else {
        return;
    };
    let mut seen_remove = std::collections::HashSet::new();
    let mut unshared_paths = Vec::new();
    for &index in &matched {
        for file in &manifest.entries[index].files {
            let key = normalized_file_key(&file.group, &file.md5);
            if !retained_keys.contains(&key) && seen_remove.insert(key) {
                if let Some(path) = stored_path(root, file) {
                    unshared_paths.push(path);
                }
            }
        }
    }

    // Attempt to remove unshared files before dropping the manifest entry so a
    // file locked by a running game does not leave orphaned disk usage with no
    // manifest row left to manage it.
    let mut any_locked = false;
    for file in unshared_paths {
        if file.is_symlink() {
            continue;
        }
        if file.canonicalize().is_ok_and(|p| p.starts_with(&canonical)) {
            if let Err(err) = std::fs::remove_file(&file) {
                if file.exists() {
                    tracing::warn!(
                        path = %file.display(),
                        error = %err,
                        "could not remove cached game file; keeping version in manifest"
                    );
                    any_locked = true;
                }
            }
        }
    }
    if any_locked {
        return;
    }

    for index in matched.into_iter().rev() {
        manifest.entries.remove(index);
    }
    if !write_cache_manifest(root, &manifest) {
        return;
    }
    let folder = crate::infra::sanitize_folder_name(name);
    if !manifest
        .entries
        .iter()
        .any(|e| crate::infra::sanitize_folder_name(&e.name).eq_ignore_ascii_case(&folder))
    {
        if let Some(parent) = root.parent() {
            remove_version_mirror(&parent.join("versions"), &folder);
        }
    }
}

// Only the names created by Partial::beside and the checksum writer belong
// to us. A mirror can also contain ordinary game files ending in .partial.
fn store_partial(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".partial") else {
        return false;
    };
    stem == super::checksums::FILE_NAME
        || stem
            .strip_prefix('.')
            .and_then(|s| s.rsplit_once('.'))
            .is_some_and(|(file, nonce)| {
                !file.is_empty()
                    && nonce.len() == 16
                    && nonce.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
}

fn remove_stale_temp_files(root: &Path, recursive: bool, matches: fn(&str) -> bool) {
    if root.is_symlink() {
        return;
    }
    let Ok(root) = root.canonicalize() else {
        return;
    };
    let mut dirs = vec![root.clone()];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            if recursive && ft.is_dir() {
                dirs.push(entry.path());
            } else if ft.is_file() && matches(&entry.file_name().to_string_lossy()) {
                let path = entry.path();
                if entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|time| time.elapsed().ok())
                    .is_some_and(|age| age.as_secs() > 86400)
                    && path.canonicalize().is_ok_and(|p| p.starts_with(&root))
                {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }
}

fn clean_interrupted_files(root: &Path, downloads: &Path) {
    remove_stale_temp_files(root, true, store_partial);
    if let Some(parent) = root.parent() {
        remove_stale_temp_files(&parent.join("versions"), true, store_partial);
    }
    remove_stale_temp_files(
        downloads,
        false,
        crate::infra::interrupted_work::is_vault_download,
    );
}

/// Only abandoned store/mirror/download writes older than 24 hours.
pub(crate) async fn clear_temporary(root: &Path) {
    let root = root.to_owned();
    let downloads =
        crate::infra::scratch_dir().unwrap_or_else(|_| crate::infra::shared_scratch_dir());
    let _ = tokio::task::spawn_blocking(move || clean_interrupted_files(&root, &downloads)).await;
}

/// Prune files in `cache_dir` older than `max_age_days`. If `max_age_days == 0`, no files are removed.
pub async fn clean_expired_cache_files(
    cache_dir: &Path,
    max_age_days: u32,
) -> Result<usize, String> {
    if max_age_days == 0 || cache_dir.is_symlink() || !cache_dir.is_dir() {
        return Ok(0);
    }
    let max_age = std::time::Duration::from_secs(max_age_days as u64 * 86400);
    let now = std::time::SystemTime::now();
    let mut candidates = Vec::new();

    let mut stack = vec![cache_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let mut entries = match tokio::fs::read_dir(&dir).await {
            Ok(e) => e,
            Err(_) => continue,
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let Ok(ft) = entry.file_type().await else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            if ft.is_dir() {
                stack.push(path);
            } else if ft.is_file() {
                // The index of what is stored, not a stored file: expiring it
                // forgot every build still on disk after a month without a
                // launch, and left their files to age out unused.
                if path.parent() == Some(cache_dir)
                    && path.file_name().and_then(|name| name.to_str())
                        == Some("cache_manifest.json")
                {
                    continue;
                }
                let Ok(metadata) = entry.metadata().await else {
                    continue;
                };
                let mtime = metadata.modified().unwrap_or(now);
                if let Ok(age) = now.duration_since(mtime) {
                    if age > max_age {
                        candidates.push(path);
                    }
                }
            }
        }
    }
    if candidates.is_empty() {
        return Ok(0);
    }
    let root = cache_dir.to_owned();
    tokio::task::spawn_blocking(move || {
        let _guard = lock_manifest();
        let manifest = load_cache_manifest(&root);
        let protected: std::collections::HashSet<String> = manifest
            .entries
            .iter()
            .filter(|entry| is_entry_protected(entry, &manifest.entries))
            .flat_map(|entry| build_files(&root, entry))
            .map(|path| normalized_path_key(&path))
            .collect();
        let removed = candidates
            .into_iter()
            .filter(|file| {
                !protected.contains(&normalized_path_key(file))
                    && std::fs::symlink_metadata(file).is_ok_and(|m| {
                        m.is_file()
                            && m.modified().is_ok_and(|modified| {
                                now.duration_since(modified).is_ok_and(|age| age > max_age)
                            })
                    })
                    && std::fs::remove_file(file).is_ok()
            })
            .count();
        if removed > 0 {
            prune_cache_manifest_locked(&root);
        }
        removed
    })
    .await
    .map_err(|e| e.to_string())
}

/// Remove all files from the game files cache and clear in-memory caches.
pub async fn clear_game_cache(cache_dir: &Path) -> Result<(), String> {
    clear_file_list_cache();
    // The record of what each installed file hashed to goes with the files
    // below; this is the copy in memory. Clearing the cache is also how a
    // player asks for every file to be read again on the next launch.
    super::checksums::forget(cache_dir);
    let root = cache_dir.to_owned();
    tokio::task::spawn_blocking(move || {
        let _guard = lock_manifest();
        if let Some(parent) = root.parent() {
            let versions_dir = parent.join("versions");
            if versions_dir.is_dir() && !versions_dir.is_symlink() {
                let _ = std::fs::remove_dir_all(&versions_dir);
            }
        }
        if root.is_dir() && !root.is_symlink() {
            let entries = std::fs::read_dir(&root)
                .map_err(|e| format!("could not read cache directory: {e}"))?;
            for entry in entries.flatten() {
                let path = entry.path();
                if let Ok(file_type) = entry.file_type() {
                    if file_type.is_symlink() {
                        continue;
                    }
                    if file_type.is_dir() {
                        let _ = std::fs::remove_dir_all(&path);
                    } else {
                        let _ = std::fs::remove_file(&path);
                    }
                }
            }
        }
        Ok::<(), String>(())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn read_game_type_from_fa_path(dir: &Path) -> Option<String> {
    let content = std::fs::read_to_string(dir.join("fa_path.lua")).ok()?;
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("GameType = \"") {
            if let Some(game_type) = rest.strip_suffix('"') {
                return Some(game_type.to_string());
            }
        }
    }
    None
}

struct BuildInfo {
    resolved_version: Option<i32>,
    git_short_sha: Option<String>,
    signature: Option<String>,
    commit_url: Option<String>,
}

fn read_build_info(dir: &Path) -> Option<BuildInfo> {
    let content = std::fs::read_to_string(dir.join(".faf_build.json")).ok()?;
    let val: serde_json::Value = serde_json::from_str(&content).ok()?;
    let git_short_sha = val
        .get("gitShortSha")
        .and_then(|s| s.as_str())
        .map(|s| s.to_string());
    let signature = val
        .get("signature")
        .and_then(|s| s.as_str())
        .map(|s| s.to_string());
    let commit_url = val
        .get("commitUrl")
        .and_then(|s| s.as_str())
        .map(|s| s.to_string());
    Some(BuildInfo {
        resolved_version: val
            .get("resolvedVersion")
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok())
            .filter(|v| (3636..=10000).contains(v)),
        git_short_sha,
        signature,
        commit_url,
    })
}

/// Read the build stamp the preparation run left in `dir`, for a recording's
/// header.
///
/// A missing or unreadable stamp is not an error: it only means the install
/// was never prepared by this client, and the recording goes without.
pub fn read_installed_build(dir: &Path) -> Option<InstalledBuild> {
    let content = std::fs::read_to_string(dir.join(".faf_build.json")).ok()?;
    let val: Value = serde_json::from_str(&content).ok()?;
    let text = |key: &str| val.get(key).and_then(|s| s.as_str()).map(String::from);
    Some(InstalledBuild {
        git_sha: text("gitSha"),
        git_short_sha: text("gitShortSha"),
        signature: text("signature"),
    })
}

fn dir_files_stats(dir: &Path) -> (usize, u64) {
    let mut files = 0;
    let mut size = 0;
    for sub in &["gamedata", "bin"] {
        let sub_dir = dir.join(sub);
        if let Ok(entries) = std::fs::read_dir(sub_dir) {
            for entry in entries.flatten() {
                if let Ok(m) = entry.metadata() {
                    if m.is_file() {
                        files += 1;
                        size += m.len();
                    }
                }
            }
        }
    }
    (files, size)
}

/// Calculate cache size, count, and discovered game versions.
pub async fn inspect_game_cache(
    cache_dir: &Path,
    install_dirs: &[PathBuf],
) -> faf_domain::state::GameCacheInfo {
    let mut total_size_bytes = 0u64;
    let mut total_files = 0usize;
    let mut existing_cache_files: std::collections::HashMap<(String, String), u64> =
        std::collections::HashMap::new();
    let mut legacy_exe_versions: std::collections::BTreeMap<i32, (usize, u64)> =
        std::collections::BTreeMap::new();

    if cache_dir.is_dir() {
        let mut stack = vec![cache_dir.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let mut entries = match tokio::fs::read_dir(&dir).await {
                Ok(e) => e,
                Err(_) => continue,
            };
            while let Ok(Some(entry)) = entries.next_entry().await {
                let path = entry.path();
                let metadata = match entry.metadata().await {
                    Ok(m) => m,
                    Err(_) => continue,
                };
                if metadata.is_dir() {
                    stack.push(path);
                } else if metadata.is_file() {
                    // The two records kept beside the store, not entries in it.
                    let name = path.file_name().and_then(|n| n.to_str());
                    if name == Some("cache_manifest.json")
                        || name == Some(super::checksums::FILE_NAME)
                    {
                        continue;
                    }
                    let len = metadata.len();
                    total_size_bytes += len;
                    total_files += 1;

                    if let (Some(md5), Some(group_dir)) =
                        (path.file_name().and_then(|n| n.to_str()), path.parent())
                    {
                        if let Some(group) = group_dir.file_name().and_then(|n| n.to_str()) {
                            existing_cache_files.insert(normalized_file_key(group, md5), len);
                        }
                    }

                    if let Some(v) = read_exe_version(&path) {
                        if v >= 3636 {
                            let entry = legacy_exe_versions.entry(v).or_insert((0, 0));
                            entry.0 += 1;
                            entry.1 += len;
                        }
                    }
                }
            }
        }
    }

    let root = cache_dir.to_owned();
    let (mut versions, mut recorded_names) = tokio::task::spawn_blocking(move || {
        let _guard = lock_manifest();
        let manifest = load_cache_manifest(&root);
        let mut versions: Vec<faf_domain::state::CachedGameVersion> = Vec::new();
        let mut recorded_names: std::collections::HashSet<String> =
            std::collections::HashSet::new();

        for entry in &manifest.entries {
            let mut count = 0usize;
            let mut size = 0u64;
            for f in &entry.files {
                if let Some(&file_len) =
                    existing_cache_files.get(&normalized_file_key(&f.group, &f.md5))
                {
                    count += 1;
                    size += file_len;
                }
            }
            if count > 0 {
                sync_version_folder(&root, entry);
                let dependency = required_by(entry, &manifest.entries).map(str::to_owned);
                recorded_names.insert(entry.name.clone());
                if let Some(existing) = versions
                    .iter_mut()
                    .find(|v| v.name == entry.name && v.version == entry.resolved_version)
                {
                    // `faf` and `ladder1v1` share a build name and version;
                    // keep one row and preserve protection across both.
                    existing.required_by = existing.required_by.take().or(dependency);
                    existing.protected =
                        Some(existing.protected.unwrap_or(false) || entry.protected);
                    existing.file_count =
                        existing.file_count.max(count.min(u32::MAX as usize) as u32);
                    existing.size_bytes = existing.size_bytes.max(size as f64);
                    if existing.url.is_none() {
                        existing.url = entry.url.clone();
                    }
                } else {
                    versions.push(faf_domain::state::CachedGameVersion {
                        protected: Some(entry.protected),
                        required_by: dependency,
                        name: entry.name.clone(),
                        version: entry.resolved_version,
                        file_count: count.min(u32::MAX as usize) as u32,
                        size_bytes: size as f64,
                        url: entry.url.clone(),
                    });
                }
            }
        }
        (versions, recorded_names)
    })
    .await
    .unwrap_or_default();

    // Settings stores paths to bin/ForgedAlliance.exe. Other callers can
    // supply install roots. The build stamp and fa_path.lua live at the root.
    let mut inspected = std::collections::HashSet::new();
    for path in install_dirs {
        let dir = if path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("ForgedAlliance.exe"))
        {
            let Some(bin) = path.parent().filter(|dir| {
                dir.file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case("bin"))
            }) else {
                continue;
            };
            let Some(root) = bin.parent().filter(|root| !root.as_os_str().is_empty()) else {
                continue;
            };
            root
        } else {
            path.as_path()
        };
        if !inspected.insert(dir) || !dir.join("bin/ForgedAlliance.exe").is_file() {
            continue;
        }
        let game_type = read_game_type_from_fa_path(dir);
        let build_info = read_build_info(dir);
        let (f_count, f_size) = dir_files_stats(dir);

        if let Some(gt) = game_type {
            let is_develop = gt == "fafdevelop";
            let is_beta = gt == "fafbeta";
            if is_develop || is_beta {
                let (name, url) = match &build_info {
                    Some(info) if info.git_short_sha.is_some() => (
                        format!(
                            "FAF {} ({})",
                            if is_develop { "Develop" } else { "Beta" },
                            info.git_short_sha.as_ref().unwrap()
                        ),
                        info.commit_url.clone().unwrap_or_else(|| {
                            format!(
                                "https://github.com/FAForever/fa/commits/{}",
                                if is_develop {
                                    "develop"
                                } else {
                                    "deploy/fafbeta"
                                }
                            )
                        }),
                    ),
                    Some(info) if info.signature.is_some() => (
                        format!(
                            "FAF {} ({})",
                            if is_develop { "Develop" } else { "Beta" },
                            info.signature.as_ref().unwrap()
                        ),
                        info.commit_url.clone().unwrap_or_else(|| {
                            format!(
                                "https://github.com/FAForever/fa/commits/{}",
                                if is_develop {
                                    "develop"
                                } else {
                                    "deploy/fafbeta"
                                }
                            )
                        }),
                    ),
                    _ => (
                        format!("FAF {}", if is_develop { "Develop" } else { "Beta" }),
                        format!(
                            "https://github.com/FAForever/fa/commits/{}",
                            if is_develop {
                                "develop"
                            } else {
                                "deploy/fafbeta"
                            }
                        ),
                    ),
                };
                if !recorded_names.contains(&name) {
                    recorded_names.insert(name.clone());
                    versions.push(faf_domain::state::CachedGameVersion {
                        required_by: None,
                        protected: None,
                        name,
                        version: 0,
                        file_count: f_count.min(u32::MAX as usize) as u32,
                        size_bytes: f_size as f64,
                        url: Some(url),
                    });
                }
            } else if gt == "faf" || gt == "ladder1v1" {
                let exe_path = dir.join("bin").join("ForgedAlliance.exe");
                // The rebuilt engine does not have the legacy version offset.
                if let Some(v) = read_exe_version(&exe_path)
                    .or_else(|| build_info.as_ref().and_then(|info| info.resolved_version))
                {
                    if v >= 3636 {
                        let name = format!("FAF Build {v}");
                        if !recorded_names.contains(&name) {
                            recorded_names.insert(name.clone());
                            versions.push(faf_domain::state::CachedGameVersion {
                                required_by: None,
                                protected: None,
                                name,
                                version: v,
                                file_count: f_count.min(u32::MAX as usize) as u32,
                                size_bytes: f_size as f64,
                                url: Some(format!(
                                    "https://github.com/FAForever/fa/releases/tag/{v}"
                                )),
                            });
                        }
                    }
                }
            }
        }
    }

    // Fallback: add standalone legacy PE binaries discovered in cache_dir
    for (version, (file_count, size_bytes)) in legacy_exe_versions {
        let name = format!("FAF Build {version}");
        if !recorded_names.contains(&name) {
            recorded_names.insert(name.clone());
            versions.push(faf_domain::state::CachedGameVersion {
                required_by: None,
                protected: None,
                name,
                version,
                file_count: file_count.min(u32::MAX as usize) as u32,
                size_bytes: size_bytes as f64,
                url: Some(format!(
                    "https://github.com/FAForever/fa/releases/tag/{version}"
                )),
            });
        }
    }

    versions.sort_by(|a, b| b.version.cmp(&a.version).then_with(|| a.name.cmp(&b.name)));

    faf_domain::state::GameCacheInfo {
        total_size_bytes: total_size_bytes as f64,
        total_files: total_files.min(u32::MAX as usize) as u32,
        versions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn cache_actions_preserve_shared_files_and_pinned_builds() {
        use super::super::test_support::{build_entry, put_in_store};
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("game_files");
        let shared = put_in_store(&root, "bin", b"shared");
        let unique = put_in_store(&root, "bin", b"unique");
        let common = ("bin", "shared.dll", shared.as_str());
        save_cache_manifest_entry(
            &root,
            build_entry(1, &[common, ("bin", "one.dll", &unique)]),
        );
        save_cache_manifest_entry(&root, build_entry(2, &[common]));
        manage_version(&root, "FAF Build 2", 2, Some(true));
        save_cache_manifest_entry(&root, build_entry(2, &[common]));
        manage_version(&root, "FAF Build 2", 2, None);
        manage_version(&root, "FAF Build 1", 1, None);
        assert!(!root.join("bin").join(unique).exists());
        let path = root.join("bin").join(shared);
        let age = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 86400);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(age)
            .unwrap();
        let partial = root.join("bin/.old.0123456789abcdef.partial");
        let other = root.join("bin/unrelated.partial");
        let fresh = root.join("bin/.new.0123456789abcdef.partial");
        let downloads = temp.path().join("downloads");
        std::fs::create_dir_all(downloads.join("nested")).unwrap();
        let stale = downloads.join(".faf-download-0123456789abcdef");
        let nested = downloads.join("nested/.faf-download-0123456789abcdef");
        let keep = downloads.join(".faf-download-keep");
        for file in [&partial, &other, &stale, &nested, &keep] {
            std::fs::File::create(file)
                .unwrap()
                .set_modified(age)
                .unwrap();
        }
        std::fs::File::create(&fresh).unwrap();
        clean_interrupted_files(&root, &downloads);
        assert!(!partial.exists() && !stale.exists());
        assert!(other.exists() && fresh.exists() && nested.exists() && keep.exists());
        clean_expired_cache_files(&root, 1).await.unwrap();
        assert!(path.exists());
        assert_eq!(
            inspect_game_cache(&root, &[]).await.versions[0].protected,
            Some(true)
        );
        manage_version(&root, "FAF Build 2", 2, Some(false));
        clean_expired_cache_files(&root, 1).await.unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn the_installed_build_stamp_is_read_back_and_its_absence_is_not_an_error() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(read_installed_build(temp.path()), None);

        // The shape `ensure_latest_game_version` writes: a stable install
        // has nulls for the git fields, which must read back as absent.
        std::fs::write(
            temp.path().join(".faf_build.json"),
            json!({
                "featuredMod": "fafdevelop",
                "signature": "1a2b3c4",
                "gitSha": "abcdef1987654321",
                "gitShortSha": "abcdef1",
                "commitUrl": null,
            })
            .to_string(),
        )
        .unwrap();
        assert_eq!(
            read_installed_build(temp.path()),
            Some(InstalledBuild {
                git_sha: Some("abcdef1987654321".into()),
                git_short_sha: Some("abcdef1".into()),
                signature: Some("1a2b3c4".into()),
            })
        );

        std::fs::write(
            temp.path().join(".faf_build.json"),
            json!({ "signature": "1a2b3c4", "gitSha": null }).to_string(),
        )
        .unwrap();
        assert_eq!(
            read_installed_build(temp.path()),
            Some(InstalledBuild {
                signature: Some("1a2b3c4".into()),
                ..InstalledBuild::default()
            })
        );

        std::fs::write(temp.path().join(".faf_build.json"), "not json").unwrap();
        assert_eq!(read_installed_build(temp.path()), None);
    }

    #[test]
    fn a_build_missing_a_file_is_dropped_whole() {
        let root = tempfile::tempdir().unwrap();
        let cache_dir = root.path().join("cache");
        std::fs::create_dir_all(cache_dir.join("bin")).unwrap();
        std::fs::create_dir_all(cache_dir.join("gamedata")).unwrap();
        // Only the executable is stored; the build also lists its lua.nx2.
        std::fs::write(cache_dir.join("bin").join("md5_exe"), b"exe").unwrap();
        let file = |group: &str, md5: &str, name: &str| CachedFileInfo {
            group: group.to_string(),
            md5: md5.to_string(),
            name: Some(name.to_string()),
        };
        save_cache_manifest_entry(
            &cache_dir,
            CacheManifestEntry {
                protected: false,
                featured_mod: "faf".to_string(),
                version: Some(3837),
                resolved_version: 3837,
                name: "FAF Build 3837".to_string(),
                url: None,
                git_short_sha: None,
                signature: None,
                files: vec![
                    file("bin", "md5_exe", "ForgedAlliance.exe"),
                    file("gamedata", "md5_lua", "lua.nx2"),
                ],
                updated_at: 100,
                base_version: None,
            },
        );

        prune_cache_manifest(&cache_dir);
        assert!(
            load_cache_manifest(&cache_dir).entries.is_empty(),
            "a partial build stayed indexed and would stage as if whole"
        );
    }

    #[tokio::test]
    async fn the_index_is_not_expired_with_the_files_it_lists() {
        let root = tempfile::tempdir().unwrap();
        let cache_dir = root.path().join("cache");
        std::fs::create_dir_all(cache_dir.join("bin")).unwrap();
        let manifest = cache_dir.join("cache_manifest.json");
        let stale = cache_dir.join("bin").join("old");
        for path in [&manifest, &stale] {
            std::fs::write(path, b"{}").unwrap();
            std::fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(std::time::SystemTime::UNIX_EPOCH)
                .unwrap();
        }
        assert_eq!(clean_expired_cache_files(&cache_dir, 1).await.unwrap(), 1);
        assert!(manifest.is_file(), "the index expired with the files");
        assert!(!stale.exists());
    }

    #[tokio::test]
    async fn cache_cleanup_and_inspection_works() {
        let temp_dir = std::env::temp_dir().join(format!("faf-test-cache-{}", std::process::id()));
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        tokio::fs::create_dir_all(temp_dir.join("bin"))
            .await
            .unwrap();
        tokio::fs::write(temp_dir.join("bin").join("test.bin"), b"test data")
            .await
            .unwrap();

        let info = inspect_game_cache(&temp_dir, &[]).await;
        assert_eq!(info.total_files, 1);
        assert_eq!(info.total_size_bytes, 9.0);

        let removed = clean_expired_cache_files(&temp_dir, 0).await.unwrap();
        assert_eq!(removed, 0);

        clear_game_cache(&temp_dir).await.unwrap();
        let info_after = inspect_game_cache(&temp_dir, &[]).await;
        assert_eq!(info_after.total_files, 0);
        assert_eq!(info_after.total_size_bytes, 0.0);

        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
    }

    #[tokio::test]
    async fn installed_versions_accept_settings_executables_and_rebuilt_engines() {
        let root = tempfile::tempdir().unwrap();
        let cache = root.path().join("game_files");
        let mut paths = Vec::new();
        for version in [3840, 3841] {
            let dir = root.path().join(version.to_string());
            std::fs::create_dir_all(dir.join("bin")).unwrap();
            let exe = dir.join("bin/ForgedAlliance.exe");
            std::fs::write(&exe, b"rebuilt").unwrap();
            std::fs::write(dir.join("fa_path.lua"), "GameType = \"faf\"\n").unwrap();
            std::fs::write(
                dir.join(".faf_build.json"),
                format!(r#"{{"resolvedVersion":{version}}}"#),
            )
            .unwrap();
            paths.push(exe);
            paths.push(dir);
        }
        let info = inspect_game_cache(&cache, &paths).await;
        assert_eq!(
            info.versions.iter().map(|v| v.version).collect::<Vec<_>>(),
            [3841, 3840]
        );
        assert_eq!(info.total_files, 0, "active installs are not cache storage");
        std::fs::remove_file(&paths[0]).unwrap();
        assert_eq!(
            inspect_game_cache(&cache, &paths[..1]).await.versions.len(),
            0
        );
        assert_eq!(
            inspect_game_cache(&cache, &paths[2..3]).await.versions[0].version,
            3841
        );
    }

    #[tokio::test]
    async fn cache_manifest_indexing_and_multi_version_inspection_works() {
        // Nested under a directory of its own, because `sync_version_folder`
        // writes to `cache_dir.parent()/versions/<entry name>`: with the cache
        // directly in the temp directory, every test in this file shared one
        // `versions` folder. This test and the staging one below both index an
        // entry called "FAF Develop (abcdef1)" holding a `lua.nx2`, so they
        // wrote the same file with different contents, in parallel, and
        // whichever finished second decided what the other one read back.
        let root =
            std::env::temp_dir().join(format!("faf-test-cache-manifest-{}", std::process::id()));
        let temp_dir = root.join("cache");
        let _ = tokio::fs::remove_dir_all(&root).await;
        tokio::fs::create_dir_all(temp_dir.join("bin"))
            .await
            .unwrap();
        tokio::fs::create_dir_all(temp_dir.join("gamedata"))
            .await
            .unwrap();

        // Write files for build 3837 (exe + gamedata)
        tokio::fs::write(temp_dir.join("bin").join("md5_exe_3837"), b"12345678")
            .await
            .unwrap();
        tokio::fs::write(
            temp_dir.join("gamedata").join("md5_lua_3837"),
            b"1234567890",
        )
        .await
        .unwrap();

        // Write files for fafdevelop
        tokio::fs::write(
            temp_dir.join("gamedata").join("md5_dev_lua"),
            b"develop_lua_content",
        )
        .await
        .unwrap();

        let entry_3837 = CacheManifestEntry {
            protected: false,
            featured_mod: "faf".to_string(),
            version: Some(3837),
            resolved_version: 3837,
            name: "FAF Build 3837".to_string(),
            url: Some("https://github.com/FAForever/fa/releases/tag/3837".to_string()),
            git_short_sha: None,
            signature: None,
            files: vec![
                CachedFileInfo {
                    group: "bin".to_string(),
                    md5: "md5_exe_3837".to_string(),
                    name: Some("ForgedAlliance.exe".to_string()),
                },
                CachedFileInfo {
                    group: "gamedata".to_string(),
                    md5: "md5_lua_3837".to_string(),
                    name: Some("lua.nx2".to_string()),
                },
            ],
            updated_at: 100,
            base_version: None,
        };
        save_cache_manifest_entry(&temp_dir, entry_3837);

        let entry_dev = CacheManifestEntry {
            protected: false,
            featured_mod: "fafdevelop".to_string(),
            version: None,
            resolved_version: 0,
            name: "FAF Develop (abcdef1)".to_string(),
            url: Some("https://github.com/FAForever/fa/commits/abcdef1".to_string()),
            git_short_sha: Some("abcdef1".to_string()),
            signature: Some("abcdef1".to_string()),
            files: vec![CachedFileInfo {
                group: "gamedata".to_string(),
                md5: "md5_dev_lua".to_string(),
                name: Some("lua.nx2".to_string()),
            }],
            updated_at: 101,
            base_version: None,
        };
        save_cache_manifest_entry(&temp_dir, entry_dev);

        let info = inspect_game_cache(&temp_dir, &[]).await;
        assert_eq!(info.total_files, 3);
        assert_eq!(info.total_size_bytes, 37.0); // 37 bytes total
        assert_eq!(info.versions.len(), 2);

        let v_3837 = info
            .versions
            .iter()
            .find(|v| v.name == "FAF Build 3837")
            .unwrap();
        assert_eq!(v_3837.version, 3837);
        assert_eq!(v_3837.file_count, 2);
        assert_eq!(v_3837.size_bytes, 18.0);
        assert_eq!(
            v_3837.url.as_deref(),
            Some("https://github.com/FAForever/fa/releases/tag/3837")
        );

        let v_dev = info
            .versions
            .iter()
            .find(|v| v.name == "FAF Develop (abcdef1)")
            .unwrap();
        assert_eq!(v_dev.version, 0);
        assert_eq!(v_dev.file_count, 1);
        assert_eq!(v_dev.size_bytes, 19.0);
        assert_eq!(
            v_dev.url.as_deref(),
            Some("https://github.com/FAForever/fa/commits/abcdef1")
        );

        let _ = tokio::fs::remove_dir_all(&root).await;
    }

    #[tokio::test]
    async fn manage_version_protects_overlay_base_and_handles_faf_ladder_pair() {
        let root =
            std::env::temp_dir().join(format!("faf-test-cache-manage-{}", std::process::id()));
        let cache = root.join("game_files");
        let _ = tokio::fs::remove_dir_all(&root).await;
        tokio::fs::create_dir_all(cache.join("bin")).await.unwrap();
        tokio::fs::create_dir_all(cache.join("gamedata"))
            .await
            .unwrap();
        let base_md5 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let overlay_md5 = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        tokio::fs::write(cache.join("bin").join(base_md5), b"base-exe")
            .await
            .unwrap();
        tokio::fs::write(cache.join("gamedata").join(overlay_md5), b"overlay-data")
            .await
            .unwrap();

        let faf_entry = CacheManifestEntry {
            protected: false,
            featured_mod: "faf".into(),
            version: Some(3837),
            resolved_version: 3837,
            name: "FAF Build 3837".into(),
            url: None,
            git_short_sha: None,
            signature: None,
            files: vec![CachedFileInfo {
                group: "bin".into(),
                md5: base_md5.to_ascii_uppercase(),
                name: Some("ForgedAlliance.exe".into()),
            }],
            updated_at: 100,
            base_version: None,
        };
        let ladder_entry = CacheManifestEntry {
            featured_mod: "ladder1v1".into(),
            ..faf_entry.clone()
        };
        let overlay_entry = CacheManifestEntry {
            protected: true,
            featured_mod: "fafdevelop".into(),
            version: Some(9001),
            resolved_version: 9001,
            name: "FAF Develop 9001".into(),
            url: None,
            git_short_sha: None,
            signature: None,
            files: vec![CachedFileInfo {
                group: "gamedata".into(),
                md5: overlay_md5.into(),
                name: Some("lua.nx2".into()),
            }],
            updated_at: 101,
            base_version: Some(3837),
        };
        save_cache_manifest_entry(&cache, faf_entry);
        save_cache_manifest_entry(&cache, ladder_entry);
        save_cache_manifest_entry(&cache, overlay_entry);

        // Removing the faf base while a protected overlay depends on it must be refused.
        manage_version(&cache, "FAF Build 3837", 3837, None);
        assert!(cache.join("bin").join(base_md5).is_file());

        // Inspect deduplicates faf + ladder1v1 into one UI row.
        let info = inspect_game_cache(&cache, &[]).await;
        assert_eq!(
            info.versions
                .iter()
                .filter(|v| v.name == "FAF Build 3837")
                .count(),
            1
        );

        let base = info.versions.iter().find(|v| v.version == 3837).unwrap();
        assert_eq!(base.protected, Some(false));
        assert_eq!(base.required_by.as_deref(), Some("FAF Develop 9001"));

        // Protecting and unprotecting both faf + ladder1v1 works cleanly.
        manage_version(&cache, "FAF Build 3837", 3837, Some(true));
        let manifest = load_cache_manifest(&cache);
        assert!(manifest
            .entries
            .iter()
            .filter(|e| e.name == "FAF Build 3837")
            .all(|e| e.protected));

        // Unprotect overlay and base, then remove the faf + ladder1v1 pair.
        manage_version(&cache, "FAF Develop 9001", 9001, Some(false));
        manage_version(&cache, "FAF Build 3837", 3837, Some(false));
        manage_version(&cache, "FAF Build 3837", 3837, None);
        assert!(!cache.join("bin").join(base_md5).exists());
        assert!(cache.join("gamedata").join(overlay_md5).is_file());

        let _ = tokio::fs::remove_dir_all(&root).await;
    }
}
