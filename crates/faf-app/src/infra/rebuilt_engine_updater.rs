//! GitHub Releases updater and installer for the rebuilt engine (`faf-re`).
//!
//! Fetches `release.json` + `release.json.sig` from GitHub Releases, verifies
//! the 64-byte Ed25519 signature against `RELEASE_SIGNING_KEY` (matching
//! `src/moho/app/ReleaseSigning.h` in `faf-re`), downloads the platform-specific
//! archive into `cache_dir()`, checks its SHA-256, and atomically installs it
//! into `<faf_data_dir>/fafre/` with `.previous/` rollback support.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use faf_domain::state::settings::{RebuiltEngineArch, RebuiltEngineChannel};
use faf_domain::state::InstalledRebuiltEngine;
use flate2::read::GzDecoder;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::infra::game_updater::lease_install;
use crate::infra::{cache_dir, env_or};
use crate::ports::{
    ProcessPort, RebuiltEnginePort, RebuiltInstallOutcome, RebuiltInstallProgress,
    RebuiltReleaseInfo,
};
use crate::sync::LockExt;

/// Default GitHub repository for `faf-re` releases.
const DEFAULT_REPO: &str = "FAForever/faf-re";

/// Optional compile-time override for `DEFAULT_REPO` (overridable at runtime
/// via `FAF_REBUILT_ENGINE_REPO`).
const COMPILE_TIME_DEFAULT_REPO: &str = match option_env!("FAF_REBUILT_ENGINE_REPO") {
    Some(repo) if !repo.is_empty() => repo,
    _ => DEFAULT_REPO,
};

/// Ed25519 public key for `faf-re` release manifests (`src/moho/app/ReleaseSigning.h`).
const RELEASE_SIGNING_KEY: [u8; 32] = [
    0x1b, 0x07, 0xb6, 0xdd, 0x80, 0xf0, 0xea, 0x08, 0x36, 0x7d, 0xd5, 0x95, 0xf6, 0x1a, 0x64, 0x39,
    0xb6, 0x92, 0xc2, 0xe7, 0x08, 0x69, 0xb5, 0x51, 0xe8, 0x83, 0x30, 0x90, 0x67, 0x44, 0x3f, 0x3c,
];

const USER_AGENT: &str = concat!("faforever-rust-client/", env!("CARGO_PKG_VERSION"));
const CHECK_CACHE_TTL: Duration = Duration::from_secs(20 * 60);
const PREFLIGHT_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_MANIFEST_BYTES: usize = 2 * 1024 * 1024;
const MAX_SIGNATURE_BYTES: usize = 256;
const MAX_RELEASE_LIST_BYTES: usize = 4 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 1024 * 1024 * 1024;

const MANIFEST_FILE: &str = "manifest.json";
const STAGING_DIR: &str = ".staging";
const PREVIOUS_DIR: &str = ".previous";

#[derive(Debug, Clone, Deserialize)]
struct ReleaseManifest {
    schema: u32,
    tag: String,
    #[serde(default)]
    faf_game_versions: ManifestGameVersions,
    #[serde(default)]
    files: HashMap<String, ManifestFile>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct ManifestGameVersions {
    #[serde(default)]
    replay_checked: Vec<i32>,
    #[serde(default)]
    oldest: Option<i32>,
    #[serde(default)]
    latest: Option<i32>,
}

#[derive(Debug, Clone, Deserialize)]
struct ManifestFile {
    sha256: String,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    package: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LocalManifest {
    tag: String,
    arch: RebuiltEngineArch,
    channel: RebuiltEngineChannel,
    #[serde(default)]
    tested_game_versions: Vec<i32>,
    #[serde(default)]
    oldest_game_version: Option<i32>,
    #[serde(default)]
    latest_game_version: Option<i32>,
}

impl From<LocalManifest> for InstalledRebuiltEngine {
    fn from(m: LocalManifest) -> Self {
        Self {
            tag: m.tag,
            arch: m.arch,
            channel: m.channel,
            tested_game_versions: m.tested_game_versions,
            oldest_game_version: m.oldest_game_version,
            latest_game_version: m.latest_game_version,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Clone)]
struct CachedCheck {
    checked_at: Instant,
    channel: RebuiltEngineChannel,
    arch: RebuiltEngineArch,
    etag: Option<String>,
    release: Option<RebuiltReleaseInfo>,
}

pub struct RebuiltEngineClient {
    http: reqwest::Client,
    process: Arc<dyn ProcessPort>,
    repo: String,
    api_base: String,
    download_base: String,
    cache: Mutex<Option<CachedCheck>>,
}

impl RebuiltEngineClient {
    pub fn faf(process: Arc<dyn ProcessPort>) -> Self {
        let repo = env_or("FAF_REBUILT_ENGINE_REPO", COMPILE_TIME_DEFAULT_REPO);
        let api_base = env_or("FAF_REBUILT_ENGINE_API_BASE", "https://api.github.com");
        let download_base = env_or("FAF_REBUILT_ENGINE_DOWNLOAD_BASE", "https://github.com");
        Self {
            http: super::http::shared_http_client(),
            process,
            repo,
            api_base,
            download_base,
            cache: Mutex::new(None),
        }
    }

    fn base_data_dir(&self) -> Option<PathBuf> {
        self.process
            .game_install_dir()
            .or_else(default_faf_data_dir)
    }

    fn fafre_dir(&self) -> Option<PathBuf> {
        self.base_data_dir().map(|dir| dir.join("fafre"))
    }

    fn effective_arch(arch: RebuiltEngineArch) -> RebuiltEngineArch {
        if cfg!(target_os = "linux") {
            RebuiltEngineArch::LinuxX64
        } else if arch == RebuiltEngineArch::LinuxX64 {
            RebuiltEngineArch::X64
        } else {
            arch
        }
    }

    fn package_key(arch: RebuiltEngineArch) -> &'static str {
        match arch {
            RebuiltEngineArch::X64 => "windows-x64",
            RebuiltEngineArch::X86 => "windows-x86",
            RebuiltEngineArch::LinuxX64 => "linux-x64",
        }
    }

    fn exe_name(arch: RebuiltEngineArch) -> &'static str {
        match arch {
            RebuiltEngineArch::X64 => "main_x64.exe",
            RebuiltEngineArch::X86 => "main.exe",
            RebuiltEngineArch::LinuxX64 => "ForgedAlliance",
        }
    }

    fn allowed_download_prefix(&self) -> String {
        format!(
            "{}/{}/releases/",
            self.download_base.trim_end_matches('/'),
            self.repo
        )
    }

    fn validate_download_url(&self, url: &str) -> Result<(), String> {
        if !url.starts_with("https://") && !url.starts_with("http://127.0.0.1") {
            return Err(format!("refusing non-HTTPS download URL: {url}"));
        }
        let prefix = self.allowed_download_prefix();
        if !url.starts_with(&prefix) {
            return Err(format!(
                "download URL {url} does not match expected repository prefix {prefix}"
            ));
        }
        Ok(())
    }

    async fn fetch_verified_manifest(
        &self,
        manifest_url: &str,
        sig_url: &str,
        channel: RebuiltEngineChannel,
        arch: RebuiltEngineArch,
    ) -> Result<RebuiltReleaseInfo, String> {
        self.validate_download_url(manifest_url)?;
        self.validate_download_url(sig_url)?;

        let manifest_bytes = self
            .fetch_bounded_bytes(manifest_url, MAX_MANIFEST_BYTES)
            .await?;
        let sig_bytes = self
            .fetch_bounded_bytes(sig_url, MAX_SIGNATURE_BYTES)
            .await?;
        verify_release_signature(&manifest_bytes, &sig_bytes, &RELEASE_SIGNING_KEY)?;

        let tag_download_prefix = format!(
            "{}/{}/releases/download/",
            self.download_base.trim_end_matches('/'),
            self.repo
        );
        parse_release_manifest(&manifest_bytes, channel, arch, &tag_download_prefix)
    }

    async fn fetch_bounded_bytes(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
        let response = self
            .http
            .get(url)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .timeout(PREFLIGHT_TIMEOUT)
            .send()
            .await
            .map_err(|e| format!("request to {url} failed: {e}"))?;
        if !response.status().is_success() {
            return Err(format!("HTTP {} from {url}", response.status().as_u16()));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|e| format!("failed reading response from {url}: {e}"))?;
        if bytes.len() > max_bytes {
            return Err(format!(
                "response from {url} exceeded {max_bytes} byte limit"
            ));
        }
        Ok(bytes.to_vec())
    }

    async fn resolve_latest_release(
        &self,
        channel: RebuiltEngineChannel,
        arch: RebuiltEngineArch,
        force: bool,
    ) -> Result<Option<RebuiltReleaseInfo>, String> {
        let arch = Self::effective_arch(arch);
        let prev_etag = {
            let guard = self.cache.lock_or_recover();
            if let Some(cached) = guard.as_ref() {
                if !force
                    && cached.channel == channel
                    && cached.arch == arch
                    && cached.checked_at.elapsed() < CHECK_CACHE_TTL
                {
                    return Ok(cached.release.clone());
                }
                if cached.channel == channel {
                    cached.etag.clone()
                } else {
                    None
                }
            } else {
                None
            }
        };

        let (release, new_etag) = match channel {
            RebuiltEngineChannel::Release => {
                // Direct release URLs avoid api.github.com's unauthenticated rate limit.
                let base = format!(
                    "{}/{}/releases/latest/download",
                    self.download_base.trim_end_matches('/'),
                    self.repo
                );
                let manifest_url = format!("{base}/release.json");
                let sig_url = format!("{base}/release.json.sig");
                let info = self
                    .fetch_verified_manifest(&manifest_url, &sig_url, channel, arch)
                    .await?;
                (Some(info), None)
            }
            RebuiltEngineChannel::Nightly => {
                let api_url = format!(
                    "{}/repos/{}/releases?per_page=10",
                    self.api_base.trim_end_matches('/'),
                    self.repo
                );
                let mut req = self
                    .http
                    .get(&api_url)
                    .header(reqwest::header::USER_AGENT, USER_AGENT)
                    .timeout(PREFLIGHT_TIMEOUT);
                if let Some(etag) = prev_etag.as_deref() {
                    req = req.header(reqwest::header::IF_NONE_MATCH, etag);
                }
                let response = req
                    .send()
                    .await
                    .map_err(|e| format!("failed to query GitHub releases: {e}"))?;
                if response.status() == reqwest::StatusCode::NOT_MODIFIED {
                    let mut guard = self.cache.lock_or_recover();
                    if let Some(cached) = guard.as_mut() {
                        cached.checked_at = Instant::now();
                        return Ok(cached.release.clone());
                    }
                }
                if !response.status().is_success() {
                    return Err(format!(
                        "GitHub releases API returned HTTP {}",
                        response.status().as_u16()
                    ));
                }
                let etag = response
                    .headers()
                    .get(reqwest::header::ETAG)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned);
                let body = response
                    .bytes()
                    .await
                    .map_err(|e| format!("failed reading GitHub releases response: {e}"))?;
                if body.len() > MAX_RELEASE_LIST_BYTES {
                    return Err("GitHub releases list exceeded size limit".into());
                }
                let releases: Vec<GitHubRelease> = serde_json::from_slice(&body)
                    .map_err(|e| format!("invalid GitHub releases JSON: {e}"))?;
                let chosen = releases
                    .into_iter()
                    .filter(|r| !r.draft)
                    .find(|r| r.tag_name.contains("-nightly") || r.prerelease);
                let Some(rel) = chosen else {
                    return Ok(None);
                };
                let manifest_asset = rel
                    .assets
                    .iter()
                    .find(|a| a.name == "release.json")
                    .ok_or_else(|| format!("release {} has no release.json asset", rel.tag_name))?;
                let sig_asset = rel
                    .assets
                    .iter()
                    .find(|a| a.name == "release.json.sig")
                    .ok_or_else(|| {
                        format!("release {} has no release.json.sig asset", rel.tag_name)
                    })?;
                let info = self
                    .fetch_verified_manifest(
                        &manifest_asset.browser_download_url,
                        &sig_asset.browser_download_url,
                        channel,
                        arch,
                    )
                    .await?;
                (Some(info), etag)
            }
        };

        *self.cache.lock_or_recover() = Some(CachedCheck {
            checked_at: Instant::now(),
            channel,
            arch,
            etag: new_etag,
            release: release.clone(),
        });
        Ok(release)
    }
}

#[async_trait]
impl RebuiltEnginePort for RebuiltEngineClient {
    fn installed_info(&self) -> (Option<InstalledRebuiltEngine>, bool) {
        let Some(dir) = self.fafre_dir() else {
            return (None, false);
        };
        read_installed_state(&dir)
    }

    async fn check_latest(
        &self,
        channel: RebuiltEngineChannel,
        arch: RebuiltEngineArch,
        force: bool,
    ) -> Result<Option<RebuiltReleaseInfo>, String> {
        self.resolve_latest_release(channel, arch, force).await
    }

    fn install_or_update(
        &self,
        channel: RebuiltEngineChannel,
        arch: RebuiltEngineArch,
        force_check: bool,
        called_off: CancellationToken,
    ) -> mpsc::Receiver<RebuiltInstallProgress> {
        let (tx, rx) = mpsc::channel(32);
        let http = self.http.clone();
        let arch = Self::effective_arch(arch);
        let repo = self.repo.clone();
        let api_base = self.api_base.clone();
        let download_base = self.download_base.clone();
        let fafre_dir = self.fafre_dir();
        let process = self.process.clone();

        tokio::spawn(async move {
            let result = async {
                let Some(fafre_dir) = fafre_dir else {
                    return Err(
                        "no Forged Alliance install directory configured in Settings -> Paths"
                            .to_string(),
                    );
                };
                let _ = tx.send(RebuiltInstallProgress::Checking).await;
                let checker = RebuiltEngineClient {
                    http: http.clone(),
                    process,
                    repo,
                    api_base,
                    download_base,
                    cache: Mutex::new(None),
                };
                let release = tokio::select! {
                    res = checker.resolve_latest_release(channel, arch, force_check) => res?,
                    () = called_off.cancelled() => return Err("rebuilt engine download cancelled".into()),
                };
                let Some(release) = release else {
                    return Err("no matching faf-re release found on GitHub".into());
                };

                if force_check {
                    tokio::select! {
                        res = check_archive_accessible(&http, &release.download_url) => res?,
                        () = called_off.cancelled() => return Err("rebuilt engine download cancelled".into()),
                    }
                }

                let (installed, can_rollback) = read_installed_state(&fafre_dir);
                if let Some(current) = installed {
                    let exe = fafre_dir.join(Self::exe_name(arch));
                    if current.tag == release.tag
                        && current.arch == arch
                        && current.channel == channel
                        && exe.is_file()
                    {
                        return Ok(RebuiltInstallOutcome {
                            installed: current,
                            latest_tag: Some(release.tag),
                            can_rollback,
                        });
                    }
                }

                let cache_root = cache_dir()?.join("rebuilt_engine");
                fs::create_dir_all(&cache_root)
                    .map_err(|e| format!("failed creating cache dir: {e}"))?;
                let archive_path = cache_root.join(&release.file_name);

                let already_cached = verify_file_sha256(&archive_path, &release.sha256).is_ok();
                if !already_cached {
                    download_verified_archive(
                        &http,
                        &release,
                        &archive_path,
                        &tx,
                        &called_off,
                    )
                    .await?;
                }

                let _ = tx.send(RebuiltInstallProgress::Extracting).await;
                let release_clone = release.clone();
                let archive_clone = archive_path.clone();
                let fafre_clone = fafre_dir.clone();
                let _lease = lease_install(&fafre_dir).await;
                let outcome = tokio::task::spawn_blocking(move || {
                    install_from_archive(&fafre_clone, &archive_clone, &release_clone)
                })
                .await
                .map_err(|e| format!("install task failed: {e}"))??;
                Ok(outcome)
            }
            .await;

            let _ = tx.send(RebuiltInstallProgress::Finished(result)).await;
        });

        rx
    }

    async fn rollback(&self) -> Result<RebuiltInstallOutcome, String> {
        let Some(fafre_dir) = self.fafre_dir() else {
            return Err("no Forged Alliance install directory configured".into());
        };
        let _lease = lease_install(&fafre_dir).await;
        tokio::task::spawn_blocking(move || rollback_install(&fafre_dir))
            .await
            .map_err(|e| format!("rollback task failed: {e}"))?
    }

    fn executable_path(&self, arch: RebuiltEngineArch) -> Option<PathBuf> {
        let arch = Self::effective_arch(arch);
        let exe = self.fafre_dir()?.join(Self::exe_name(arch));
        exe.is_file().then_some(exe)
    }
}

fn default_faf_data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let base = std::env::var_os("ALLUSERSPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
        Some(base.join("FAForever"))
    }
    #[cfg(not(windows))]
    {
        directories::BaseDirs::new().map(|dirs| dirs.home_dir().join(".faforever"))
    }
}

/// Resolve the `fafre` directory from a configured `game_path` (falling back to
/// the platform's default FAF data directory when `game_path` is empty).
pub fn fafre_dir_for_game_path(game_path: &str) -> Option<PathBuf> {
    let base = (!game_path.trim().is_empty())
        .then(|| crate::infra::game::install_dir_of(game_path))
        .flatten()
        .or_else(default_faf_data_dir)?;
    Some(base.join("fafre"))
}

/// Read the installed `faf-re` manifest directly from `<install_dir>/fafre/manifest.json`
/// without falling back to the platform default data directory.
pub(crate) fn installed_manifest_for_install_dir(
    install_dir: &Path,
) -> Option<InstalledRebuiltEngine> {
    read_installed_state(&install_dir.join("fafre")).0
}

/// Whether `game_version` is within the installed `faf-re` build's supported
/// replay parity range (`tested_game_versions` or `oldest..=latest`).
pub(crate) fn is_replay_version_supported(
    installed: &InstalledRebuiltEngine,
    game_version: Option<i32>,
) -> bool {
    let Some(version) = game_version else {
        return false;
    };
    if installed.tested_game_versions.contains(&version) {
        return true;
    }
    match (installed.oldest_game_version, installed.latest_game_version) {
        (Some(oldest), Some(latest)) => version >= oldest && version <= latest,
        (Some(oldest), None) => version >= oldest,
        (None, Some(latest)) => version <= latest,
        (None, None) => false,
    }
}

/// Verify the 64-byte Ed25519 signature over `manifest_bytes`.
pub(crate) fn verify_release_signature(
    manifest_bytes: &[u8],
    sig_bytes: &[u8],
    public_key_bytes: &[u8; 32],
) -> Result<(), String> {
    let sig_array: [u8; 64] = sig_bytes.try_into().map_err(|_| {
        format!(
            "invalid release.json.sig length: expected 64 bytes, got {}",
            sig_bytes.len()
        )
    })?;
    let verifying_key = VerifyingKey::from_bytes(public_key_bytes)
        .map_err(|e| format!("invalid release signing public key: {e}"))?;
    let signature = Signature::from_bytes(&sig_array);
    verifying_key
        .verify(manifest_bytes, &signature)
        .map_err(|_| "release.json signature verification failed".to_string())
}

fn parse_release_manifest(
    manifest_bytes: &[u8],
    channel: RebuiltEngineChannel,
    arch: RebuiltEngineArch,
    tag_download_prefix: &str,
) -> Result<RebuiltReleaseInfo, String> {
    let manifest: ReleaseManifest =
        serde_json::from_slice(manifest_bytes).map_err(|e| format!("invalid release.json: {e}"))?;
    if manifest.schema != 1 {
        return Err(format!(
            "unsupported release.json schema {}",
            manifest.schema
        ));
    }
    let package = RebuiltEngineClient::package_key(arch);
    let (file_name, file_meta) = manifest
        .files
        .into_iter()
        .find(|(_, meta)| meta.package.as_deref() == Some(package))
        .ok_or_else(|| format!("release {} has no package for {package}", manifest.tag))?;

    let download_url = format!("{tag_download_prefix}{}/{file_name}", manifest.tag);
    Ok(RebuiltReleaseInfo {
        tag: manifest.tag,
        arch,
        channel,
        file_name,
        download_url,
        sha256: file_meta.sha256,
        size: file_meta.size,
        tested_game_versions: manifest.faf_game_versions.replay_checked,
        oldest_game_version: manifest.faf_game_versions.oldest,
        latest_game_version: manifest.faf_game_versions.latest,
    })
}

async fn check_archive_accessible(http: &reqwest::Client, url: &str) -> Result<(), String> {
    let head = http
        .head(url)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .timeout(PREFLIGHT_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("could not reach GitHub archive {url}: {e}"))?;
    let status = head.status();
    if status.is_success() {
        return Ok(());
    }
    if matches!(status.as_u16(), 403 | 405 | 501) {
        let range = http
            .get(url)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .header(reqwest::header::RANGE, "bytes=0-0")
            .timeout(PREFLIGHT_TIMEOUT)
            .send()
            .await
            .map_err(|e| format!("could not reach GitHub archive {url}: {e}"))?;
        let range_status = range.status();
        // Drop immediately without reading the body in case Range is ignored.
        drop(range);
        if range_status.is_success() {
            return Ok(());
        }
        return Err(format!(
            "archive is not accessible on GitHub (HTTP {}): {url}",
            range_status.as_u16()
        ));
    }
    Err(format!(
        "archive is not accessible on GitHub (HTTP {}): {url}",
        status.as_u16()
    ))
}

async fn download_verified_archive(
    http: &reqwest::Client,
    release: &RebuiltReleaseInfo,
    dest_path: &Path,
    tx: &mpsc::Sender<RebuiltInstallProgress>,
    called_off: &CancellationToken,
) -> Result<(), String> {
    let response = tokio::select! {
        res = http
            .get(&release.download_url)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .send() => res.map_err(|e| format!("download failed: {e}"))?,
        () = called_off.cancelled() => return Err("rebuilt engine download cancelled".into()),
    };
    if !response.status().is_success() {
        return Err(format!(
            "HTTP {} downloading {}",
            response.status().as_u16(),
            release.file_name
        ));
    }

    let total_bytes = response
        .content_length()
        .or(release.size)
        .map(|v| u32::try_from(v).unwrap_or(u32::MAX));
    let _ = tx
        .send(RebuiltInstallProgress::DownloadStarted { total_bytes })
        .await;

    let part_path = dest_path.with_extension("part");
    let mut file = File::create(&part_path)
        .map_err(|e| format!("could not create {}: {e}", part_path.display()))?;
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut stream = response.bytes_stream();

    loop {
        let chunk = tokio::select! {
            item = stream.next() => item,
            () = called_off.cancelled() => {
                drop(file);
                let _ = fs::remove_file(&part_path);
                return Err("rebuilt engine download cancelled".into());
            }
        };
        let Some(chunk) = chunk else {
            break;
        };
        let chunk = chunk.map_err(|e| format!("download stream error: {e}"))?;
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if downloaded > MAX_ARCHIVE_BYTES {
            drop(file);
            let _ = fs::remove_file(&part_path);
            return Err("downloaded archive exceeded 1 GiB limit".into());
        }
        file.write_all(&chunk)
            .map_err(|e| format!("failed writing {}: {e}", part_path.display()))?;
        hasher.update(&chunk);
        let _ = tx
            .send(RebuiltInstallProgress::DownloadProgress {
                downloaded_bytes: u32::try_from(downloaded).unwrap_or(u32::MAX),
                total_bytes,
            })
            .await;
    }

    file.flush()
        .map_err(|e| format!("failed flushing {}: {e}", part_path.display()))?;
    drop(file);

    let actual_sha = hex_lower(&hasher.finalize());
    if !actual_sha.eq_ignore_ascii_case(&release.sha256) {
        let _ = fs::remove_file(&part_path);
        return Err(format!(
            "SHA-256 mismatch for {}: expected {}, got {actual_sha}",
            release.file_name, release.sha256
        ));
    }

    if dest_path.exists() {
        let _ = fs::remove_file(dest_path);
    }
    fs::rename(&part_path, dest_path)
        .map_err(|e| format!("failed finalizing {}: {e}", dest_path.display()))?;
    Ok(())
}

fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<(), String> {
    let mut file = File::open(path).map_err(|e| format!("open failed: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("read failed: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual = hex_lower(&hasher.finalize());
    if actual.eq_ignore_ascii_case(expected_hex) {
        Ok(())
    } else {
        Err(format!(
            "SHA-256 mismatch: expected {expected_hex}, got {actual}"
        ))
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn read_installed_state(fafre_dir: &Path) -> (Option<InstalledRebuiltEngine>, bool) {
    let manifest_path = fafre_dir.join(MANIFEST_FILE);
    let installed = fs::read_to_string(&manifest_path)
        .ok()
        .and_then(|s| serde_json::from_str::<LocalManifest>(&s).ok())
        .map(InstalledRebuiltEngine::from);
    let can_rollback = fafre_dir.join(PREVIOUS_DIR).join(MANIFEST_FILE).is_file();
    (installed, can_rollback)
}

fn install_from_archive(
    fafre_dir: &Path,
    archive_path: &Path,
    release: &RebuiltReleaseInfo,
) -> Result<RebuiltInstallOutcome, String> {
    fs::create_dir_all(fafre_dir)
        .map_err(|e| format!("could not create {}: {e}", fafre_dir.display()))?;
    let staging = fafre_dir.join(STAGING_DIR);
    if staging.exists() {
        fs::remove_dir_all(&staging).map_err(|e| format!("could not clean staging dir: {e}"))?;
    }
    fs::create_dir_all(&staging).map_err(|e| format!("could not create staging dir: {e}"))?;

    if release.file_name.ends_with(".zip") {
        extract_zip(archive_path, &staging)?;
    } else if release.file_name.ends_with(".tar.gz") {
        extract_tar_gz(archive_path, &staging)?;
    } else {
        return Err(format!("unsupported archive format: {}", release.file_name));
    }

    let local_manifest = LocalManifest {
        tag: release.tag.clone(),
        arch: release.arch,
        channel: release.channel,
        tested_game_versions: release.tested_game_versions.clone(),
        oldest_game_version: release.oldest_game_version,
        latest_game_version: release.latest_game_version,
    };
    let manifest_json = serde_json::to_string_pretty(&local_manifest)
        .map_err(|e| format!("failed serializing manifest: {e}"))?;
    fs::write(staging.join(MANIFEST_FILE), manifest_json)
        .map_err(|e| format!("failed writing staging manifest: {e}"))?;

    let previous = fafre_dir.join(PREVIOUS_DIR);
    if previous.exists() {
        fs::remove_dir_all(&previous)
            .map_err(|e| format!("could not clear previous backup: {e}"))?;
    }
    let has_existing = fafre_dir.join(MANIFEST_FILE).is_file();
    if has_existing {
        fs::create_dir_all(&previous).map_err(|e| format!("could not create backup dir: {e}"))?;
        move_dir_entries(fafre_dir, &previous, &[STAGING_DIR, PREVIOUS_DIR]).map_err(|e| {
            format!("could not move current faf-re files (is the game still running?): {e}")
        })?;
    } else {
        // Clean any leftover non-dot entries before moving staging in.
        clear_non_dot_entries(fafre_dir)?;
    }

    move_dir_entries(&staging, fafre_dir, &[])
        .map_err(|e| format!("failed activating staged faf-re files: {e}"))?;
    let _ = fs::remove_dir_all(&staging);

    let can_rollback = previous.join(MANIFEST_FILE).is_file();
    Ok(RebuiltInstallOutcome {
        installed: local_manifest.into(),
        latest_tag: Some(release.tag.clone()),
        can_rollback,
    })
}

fn rollback_install(fafre_dir: &Path) -> Result<RebuiltInstallOutcome, String> {
    let previous = fafre_dir.join(PREVIOUS_DIR);
    if !previous.join(MANIFEST_FILE).is_file() {
        return Err("no previous faf-re version available for rollback".into());
    }
    let staging = fafre_dir.join(STAGING_DIR);
    if staging.exists() {
        fs::remove_dir_all(&staging).map_err(|e| format!("could not clean staging dir: {e}"))?;
    }
    fs::create_dir_all(&staging).map_err(|e| format!("could not create staging dir: {e}"))?;

    move_dir_entries(fafre_dir, &staging, &[STAGING_DIR, PREVIOUS_DIR]).map_err(|e| {
        format!("could not move current faf-re files (is the game still running?): {e}")
    })?;
    move_dir_entries(&previous, fafre_dir, &[])
        .map_err(|e| format!("could not restore previous faf-re files: {e}"))?;
    move_dir_entries(&staging, &previous, &[])
        .map_err(|e| format!("could not save replaced faf-re files: {e}"))?;
    let _ = fs::remove_dir_all(&staging);

    let (installed, can_rollback) = read_installed_state(fafre_dir);
    let installed = installed
        .ok_or_else(|| "restored rollback directory is missing manifest.json".to_string())?;
    Ok(RebuiltInstallOutcome {
        installed,
        latest_tag: None,
        can_rollback,
    })
}

fn clear_non_dot_entries(dir: &Path) -> Result<(), String> {
    let entries =
        fs::read_dir(dir).map_err(|e| format!("failed reading {}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str == STAGING_DIR || name_str == PREVIOUS_DIR {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            fs::remove_dir_all(&path)
                .map_err(|e| format!("failed removing {}: {e}", path.display()))?;
        } else {
            fs::remove_file(&path)
                .map_err(|e| format!("failed removing {}: {e}", path.display()))?;
        }
    }
    Ok(())
}

fn move_dir_entries(from: &Path, to: &Path, skip: &[&str]) -> Result<(), String> {
    let entries =
        fs::read_dir(from).map_err(|e| format!("failed reading {}: {e}", from.display()))?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if skip.iter().any(|s| *s == name_str) {
            continue;
        }
        let src = entry.path();
        let dst = to.join(&name);
        fs::rename(&src, &dst)
            .map_err(|e| format!("failed moving {} -> {}: {e}", src.display(), dst.display()))?;
    }
    Ok(())
}

fn safe_relative_path(raw: &Path) -> Result<PathBuf, String> {
    let mut clean = PathBuf::new();
    for comp in raw.components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("unsafe archive path: {}", raw.display()));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err("empty archive entry path".into());
    }
    Ok(clean)
}

fn extract_zip(archive_path: &Path, dest: &Path) -> Result<(), String> {
    let file = File::open(archive_path)
        .map_err(|e| format!("could not open {}: {e}", archive_path.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("invalid zip archive {}: {e}", archive_path.display()))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| format!("zip entry error: {e}"))?;
        let Some(enclosed) = entry.enclosed_name() else {
            continue;
        };
        let rel = safe_relative_path(&enclosed)?;
        let out_path = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("failed creating dir {}: {e}", out_path.display()))?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("failed creating dir {}: {e}", parent.display()))?;
            }
            let mut out = File::create(&out_path)
                .map_err(|e| format!("failed creating {}: {e}", out_path.display()))?;
            std::io::copy(&mut entry, &mut out)
                .map_err(|e| format!("failed extracting {}: {e}", out_path.display()))?;
        }
    }
    Ok(())
}

fn extract_tar_gz(archive_path: &Path, dest: &Path) -> Result<(), String> {
    let file = File::open(archive_path)
        .map_err(|e| format!("could not open {}: {e}", archive_path.display()))?;
    let gz = GzDecoder::new(file);
    let mut archive = tar::Archive::new(gz);
    let entries = archive
        .entries()
        .map_err(|e| format!("invalid tar.gz archive {}: {e}", archive_path.display()))?;
    for entry in entries {
        let mut entry = entry.map_err(|e| format!("tar entry error: {e}"))?;
        let raw_path = entry
            .path()
            .map_err(|e| format!("tar entry path error: {e}"))?
            .into_owned();
        if raw_path == Path::new(".") || raw_path.as_os_str().is_empty() {
            continue;
        }
        let rel = safe_relative_path(&raw_path)?;
        let out_path = dest.join(rel);
        if entry.header().entry_type().is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("failed creating dir {}: {e}", out_path.display()))?;
        } else if entry.header().entry_type().is_file() {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("failed creating dir {}: {e}", parent.display()))?;
            }
            entry
                .unpack(&out_path)
                .map_err(|e| format!("failed extracting {}: {e}", out_path.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn signature_verification_accepts_valid_and_rejects_tampered() {
        let signing_key = SigningKey::from_bytes(&[7u8; 32]);
        let verifying_key = signing_key.verifying_key().to_bytes();
        let payload = br#"{"schema":1,"tag":"2026.12.001"}"#;
        let sig = signing_key.sign(payload).to_bytes();

        assert!(verify_release_signature(payload, &sig, &verifying_key).is_ok());

        let mut tampered = payload.to_vec();
        tampered[0] = b' ';
        assert!(verify_release_signature(&tampered, &sig, &verifying_key).is_err());
        assert!(verify_release_signature(payload, &[0u8; 10], &verifying_key).is_err());
    }

    #[test]
    fn parses_release_manifest_for_each_platform() {
        let json = br#"{
            "schema": 1,
            "tag": "2026.12.001",
            "faf_game_versions": {
                "replay_checked": [3835, 3840],
                "oldest": 3800,
                "latest": 3840
            },
            "files": {
                "faf-engine-2026.12.001-x64.zip": {
                    "sha256": "aaaa",
                    "size": 100,
                    "package": "windows-x64"
                },
                "faf-engine-2026.12.001-x86.zip": {
                    "sha256": "bbbb",
                    "size": 90,
                    "package": "windows-x86"
                },
                "faf-engine-2026.12.001-linux-x64.tar.gz": {
                    "sha256": "cccc",
                    "size": 110,
                    "package": "linux-x64"
                }
            }
        }"#;
        let x64 = parse_release_manifest(
            json,
            RebuiltEngineChannel::Release,
            RebuiltEngineArch::X64,
            "https://github.com/FAForever/faf-re/releases/download/",
        )
        .unwrap();
        assert_eq!(x64.file_name, "faf-engine-2026.12.001-x64.zip");
        assert_eq!(x64.tested_game_versions, vec![3835, 3840]);
        assert_eq!(x64.oldest_game_version, Some(3800));
        assert_eq!(x64.latest_game_version, Some(3840));

        let linux = parse_release_manifest(
            json,
            RebuiltEngineChannel::Release,
            RebuiltEngineArch::LinuxX64,
            "https://github.com/FAForever/faf-re/releases/download/",
        )
        .unwrap();
        assert_eq!(linux.file_name, "faf-engine-2026.12.001-linux-x64.tar.gz");
    }

    #[test]
    fn zip_install_and_rollback_preserve_previous_version() {
        let temp = tempfile::tempdir().unwrap();
        let fafre = temp.path().join("fafre");

        let make_zip = |name: &str, content: &[u8]| -> PathBuf {
            let path = temp.path().join(name);
            let file = File::create(&path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            zip.start_file("main_x64.exe", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(content).unwrap();
            zip.finish().unwrap();
            path
        };

        let zip1 = make_zip("v1.zip", b"v1-binary");
        let rel1 = RebuiltReleaseInfo {
            tag: "2026.12.001".into(),
            arch: RebuiltEngineArch::X64,
            channel: RebuiltEngineChannel::Release,
            file_name: "v1.zip".into(),
            download_url: String::new(),
            sha256: String::new(),
            size: None,
            tested_game_versions: vec![3840],
            oldest_game_version: Some(3800),
            latest_game_version: Some(3840),
        };
        let out1 = install_from_archive(&fafre, &zip1, &rel1).unwrap();
        assert_eq!(out1.installed.tag, "2026.12.001");
        assert!(!out1.can_rollback);
        assert_eq!(fs::read(fafre.join("main_x64.exe")).unwrap(), b"v1-binary");

        let zip2 = make_zip("v2.zip", b"v2-binary");
        let rel2 = RebuiltReleaseInfo {
            tag: "2026.12.002".into(),
            file_name: "v2.zip".into(),
            ..rel1
        };
        let out2 = install_from_archive(&fafre, &zip2, &rel2).unwrap();
        assert_eq!(out2.installed.tag, "2026.12.002");
        assert!(out2.can_rollback);
        assert_eq!(fs::read(fafre.join("main_x64.exe")).unwrap(), b"v2-binary");

        let rolled = rollback_install(&fafre).unwrap();
        assert_eq!(rolled.installed.tag, "2026.12.001");
        assert!(rolled.can_rollback);
        assert_eq!(fs::read(fafre.join("main_x64.exe")).unwrap(), b"v1-binary");
    }

    #[tokio::test]
    async fn archive_preflight_handles_head_200_and_range_fallback_and_404() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            for _ in 0..4 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 1024];
                let n = socket.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                let response = if req.starts_with("HEAD /ok.zip") {
                    "HTTP/1.1 200 OK\r\nContent-Length: 42\r\nConnection: close\r\n\r\n"
                } else if req.starts_with("HEAD /range.zip") {
                    "HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n"
                } else if req.starts_with("GET /range.zip") && req.contains("bytes=0-0") {
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx"
                } else {
                    "HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n"
                };
                let _ = socket.write_all(response.as_bytes()).await;
            }
        });

        let client = reqwest::Client::new();
        assert!(
            check_archive_accessible(&client, &format!("http://{addr}/ok.zip"))
                .await
                .is_ok()
        );
        assert!(
            check_archive_accessible(&client, &format!("http://{addr}/range.zip"))
                .await
                .is_ok()
        );
        let err = check_archive_accessible(&client, &format!("http://{addr}/missing.zip"))
            .await
            .unwrap_err();
        assert!(err.contains("404"));
    }

    #[test]
    fn replay_version_support_checks_tested_list_and_bounds() {
        let installed = InstalledRebuiltEngine {
            tag: "2026.12.001".into(),
            arch: RebuiltEngineArch::X64,
            channel: RebuiltEngineChannel::Release,
            tested_game_versions: vec![3825],
            oldest_game_version: Some(3830),
            latest_game_version: Some(3840),
        };
        assert!(!is_replay_version_supported(&installed, None));
        assert!(is_replay_version_supported(&installed, Some(3825)));
        assert!(is_replay_version_supported(&installed, Some(3830)));
        assert!(is_replay_version_supported(&installed, Some(3835)));
        assert!(is_replay_version_supported(&installed, Some(3840)));
        assert!(!is_replay_version_supported(&installed, Some(3829)));
        assert!(!is_replay_version_supported(&installed, Some(3841)));

        let empty_bounds = InstalledRebuiltEngine {
            tested_game_versions: vec![],
            oldest_game_version: None,
            latest_game_version: None,
            ..installed
        };
        assert!(!is_replay_version_supported(&empty_bounds, Some(3835)));
    }

    #[test]
    fn installed_manifest_for_install_dir_reads_only_explicit_dir() {
        let temp = tempfile::tempdir().unwrap();
        assert!(installed_manifest_for_install_dir(temp.path()).is_none());

        let fafre = temp.path().join("fafre");
        fs::create_dir_all(&fafre).unwrap();
        fs::write(fafre.join("manifest.json"), "not json").unwrap();
        assert!(installed_manifest_for_install_dir(temp.path()).is_none());

        let manifest = LocalManifest {
            tag: "2026.12.002".into(),
            arch: RebuiltEngineArch::X64,
            channel: RebuiltEngineChannel::Release,
            tested_game_versions: vec![3840],
            oldest_game_version: Some(3835),
            latest_game_version: Some(3840),
        };
        fs::write(
            fafre.join("manifest.json"),
            serde_json::to_string(&manifest).unwrap(),
        )
        .unwrap();
        let loaded = installed_manifest_for_install_dir(temp.path()).expect("manifest");
        assert_eq!(loaded.tag, "2026.12.002");
        assert_eq!(loaded.tested_game_versions, vec![3840]);
    }
}
