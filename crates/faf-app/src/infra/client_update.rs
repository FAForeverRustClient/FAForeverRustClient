//! Client self-update against the GitHub releases API.
//!
//! Java's `CheckForBetaUpdateTask` reads the same endpoint; its stable channel
//! instead reads FAF's own remote client configuration, which points at the
//! *Java* client's builds and is therefore no use to us. So both channels come
//! from this repository's releases here, and the prerelease flag is what
//! separates them.
//!
//! ## What is trusted, and what is not
//!
//! This downloads a file and then executes it, so it is worth being precise
//! about the trust chain:
//!
//! - **TLS to GitHub.** Enforced by refusing any download URL that is not
//!   `https://`.
//! - **The configured repository.** A download URL must start with this repo's
//!   release-download prefix, so a compromised or mistaken API response cannot
//!   redirect the installer to an arbitrary host.
//! - **The published checksum.** GitHub records a SHA-256 for every release
//!   asset (the `digest` field). A fresh download must match it before it is
//!   kept, and a cached installer must match it again before it is reused, so
//!   a corrupted, truncated or swapped file is never run. A release asset
//!   without one is still downloaded, unverified, and is never reused from
//!   the cache. Installation checks a private copy against the digest
//!   retained at download time, even for an asset without a published digest.
//!   This is integrity, not authenticity: whoever can publish a
//!   release also sets its checksum.
//! - **The maintainers' signature** ([`signature`]). Once this client was
//!   built with a trusted key, an installer without a signature by it is
//!   neither kept nor run, whoever published the release. While
//!   `signature/trusted-keys.txt` lists no key there is no such check, and
//!   anyone who can publish a release to the configured repository can run
//!   code on every client that accepts the update, which is true of the Java
//!   client too. docs/update-signing.md says how a key gets there.
//!
//! When the API does not answer, the list comes from the website's release feed
//! instead ([`feed`]). It carries no checksums, so an installer found that way
//! rests on the other three.
//!
//! The downloaded file's *name* is never taken from the API. It is built from
//! the release version (already shape-checked by
//! [`faf_domain::state::is_release_version`]) plus one of this module's own
//! [`ASSET_SUFFIXES`], so a hostile asset name cannot influence where the client writes or what it runs.

mod feed;
mod installer;
mod signature;

use async_trait::async_trait;
use faf_domain::protocol::changelog::{
    marks_required_update, parse_release_notes, parse_rendered_release_notes,
    rendered_marks_required_update,
};
use faf_domain::state::{
    compare_versions, is_release_version, strip_version_prefix, ClientRelease, ClientReleaseNotes,
    ReleaseChannel,
};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::infra::{cache_dir, dev_env_or, env_or};
use crate::ports::{ClientUpdatePort, DownloadProgress};

pub use signature::TrustedKeys;

/// Installer kinds this platform can run, best first.
///
/// Windows gets the NSIS installer ahead of the MSI because it can upgrade in
/// place; the MSI is kept as the fallback because `bundle.targets` is `all` and
/// a release may ship only one of them. macOS and Linux mirror what Tauri
/// bundles for each.
#[cfg(target_os = "windows")]
pub const ASSET_SUFFIXES: [&str; 2] = ["-setup.exe", ".msi"];
#[cfg(target_os = "macos")]
pub const ASSET_SUFFIXES: [&str; 2] = [".dmg", ".app.tar.gz"];
#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "android")))]
pub const ASSET_SUFFIXES: [&str; 3] = [".AppImage", ".deb", ".rpm"];
/// None on Android: an APK goes through the system's package installer, which
/// this updater does not drive, and the Linux bundles above would be offered
/// to a phone. A newer release is still announced there, without an install
/// button and without the gate (`ClientRelease::is_installable`).
#[cfg(target_os = "android")]
pub const ASSET_SUFFIXES: [&str; 0] = [];

/// Which installers a release offers this client.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum InstallerFlavor {
    /// This platform's installers, [`ASSET_SUFFIXES`]: every packaged client,
    /// the native one on Windows included.
    #[default]
    Packaged,
    /// None. The native client's Linux beta is a `.tar.gz` archive to unpack
    /// by hand: a newer release is announced, with its page to download from.
    /// Its name must never end in one of [`ASSET_SUFFIXES`], because every
    /// packaged client takes the first asset that does.
    Archive,
}

impl InstallerFlavor {
    /// The endings of the assets this client installs, best first.
    fn suffixes(self) -> &'static [&'static str] {
        match self {
            Self::Packaged => &ASSET_SUFFIXES,
            Self::Archive => &[],
        }
    }
}

static INSTALLER_FLAVOR: std::sync::OnceLock<InstallerFlavor> = std::sync::OnceLock::new();

/// Make this process announce releases without offering an installer. The
/// native client's Linux beta calls it once, before it builds its ports.
pub fn offer_no_installers() {
    let _ = INSTALLER_FLAVOR.set(InstallerFlavor::Archive);
}

/// The default source of releases: this client's own repository.
///
/// It has to be the repository's real name, not a readable version of it. This
/// was `FAForeverRustClient/FAForever-Rust-Client`, which GitHub answers with a
/// 404, so every update check failed and no client would ever have been offered
/// a release however well one was published.
const DEFAULT_REPO: &str = "FAForeverRustClient/FAForeverRustClient";

/// GitHub rejects unidentified API clients, so this is required, not polite.
/// Thirty releases of GitHub JSON, with room to spare. The API's own page of
/// thirty is well under a megabyte.
const MAX_RELEASE_LIST_BYTES: u64 = 4 * 1024 * 1024;

const USER_AGENT: &str = concat!("faforever-rust-client/", env!("CARGO_PKG_VERSION"));
/// Hard disk/memory safety ceiling for a self-update asset. Current platform
/// bundles are far smaller; a response beyond this is never a legitimate
/// installer for this client.
const MAX_INSTALLER_BYTES: u64 = 1024 * 1024 * 1024;

/// When GitHub answers again, in Unix seconds, if it refused because this
/// address has asked too often: 60 times an hour without an account, for
/// everything on the network together.
fn rate_limit_reset(
    status: reqwest::StatusCode,
    headers: &reqwest::header::HeaderMap,
) -> Option<u64> {
    let number = |name: &str| headers.get(name)?.to_str().ok()?.parse::<u64>().ok();
    let refused = matches!(status.as_u16(), 403 | 429);
    (refused && number("x-ratelimit-remaining") == Some(0))
        .then(|| number("x-ratelimit-reset"))
        .flatten()
}

fn rate_limited(reset: u64, now: u64) -> String {
    let minutes = reset.saturating_sub(now).div_ceil(60).max(1);
    let unit = if minutes == 1 { "minute" } else { "minutes" };
    format!(
        "GitHub is taking no more requests from this internet connection for now. \
         Check again in {minutes} {unit}."
    )
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

/// Why a download stopped when the service called it off. Nobody reads it:
/// the receiver it would go to is the one that was closed.
const DOWNLOAD_CALLED_OFF: &str = "the download was called off";

/// Why a release's installer is refused when it is not the maintainers'.
const NOT_SIGNED: &str =
    "this installer is not signed by the client's maintainers, so it was not installed";

#[derive(Debug, Clone)]
pub struct ClientUpdateConfig {
    /// GitHub API root.
    pub api_base: String,
    /// The repository's releases on the website, asked when the API does not
    /// answer: see [`feed`].
    pub releases_page: String,
    /// `owner/name` of the repository whose releases are offered.
    pub repo: String,
    /// A download URL must start with this, or it is refused. Derived from
    /// `repo` unless overridden, which is how a fork or a test points the
    /// download somewhere else *deliberately*.
    pub download_prefix: String,
    /// Whose installers this client takes from a release.
    pub installers: InstallerFlavor,
    /// Whose signature an installer needs. Not a variable in any build.
    pub trusted_keys: TrustedKeys,
}

impl ClientUpdateConfig {
    pub fn faf() -> Self {
        Self::read(env_or, dev_env_or)
    }

    /// The configuration from its variables: `any` reads one that counts in
    /// every build, `dev` one that a release build ignores.
    fn read(_any: impl Fn(&str, String) -> String, dev: impl Fn(&str, String) -> String) -> Self {
        // Where the client's own installer comes from is not an
        // environment variable in a shipped build: see `dev_env_or`. The
        // download prefix follows from the repository, so both are.
        let repo = dev("FAF_CLIENT_UPDATE_REPO", DEFAULT_REPO.into());
        let download_prefix = dev(
            "FAF_CLIENT_UPDATE_DOWNLOAD_PREFIX",
            format!("https://github.com/{repo}/releases/download/"),
        );
        Self {
            api_base: dev(
                "FAF_CLIENT_UPDATE_API_BASE",
                "https://api.github.com".into(),
            ),
            releases_page: format!("https://github.com/{repo}/releases"),
            repo,
            download_prefix,
            installers: INSTALLER_FLAVOR.get().copied().unwrap_or_default(),
            trusted_keys: TrustedKeys::shipped(),
        }
    }
}

#[derive(Clone)]
struct ReadyInstaller {
    path: PathBuf,
    digest: [u8; 32],
}

pub struct GitHubUpdates {
    config: ClientUpdateConfig,
    http: reqwest::Client,
    /// The notes of the last release list that was read, newest first, or
    /// `None` until one has been. Every check refreshes it and nothing else
    /// has to: see [`ClientUpdatePort::release_notes`].
    notes: Arc<Mutex<Option<Vec<ClientReleaseNotes>>>>,
    /// Held for the length of one read of the release list. The startup check
    /// and the Changelog tab asking for the notes used to read it side by
    /// side: open Client updates before the check had its answer and the
    /// cache was still empty, so a second request went out, and whichever
    /// answer landed last was kept even when it was the older one. Now the
    /// notes wait for a read already on the way and take what it stored.
    reading: Arc<tokio::sync::Mutex<()>>,
    /// The SHA-256 GitHub published for each release asset, by download URL,
    /// from every release list read. The release a download is asked for came
    /// from such a read, a check, so its checksum is here; see the module doc.
    digests: Arc<Mutex<HashMap<String, [u8; 32]>>>,
    /// Only the last successful download or verified cache hit can be installed.
    ready: Arc<Mutex<Option<ReadyInstaller>>>,
}

impl GitHubUpdates {
    pub fn new(config: ClientUpdateConfig) -> Self {
        Self {
            config,
            // The installer is executed, so the transport refuses a redirect
            // that leaves HTTPS. `is_trusted` pins the first URL to the
            // release prefix; this is what stops a later hop undoing that.
            http: super::http::https_only_download_client(),
            notes: Arc::default(),
            reading: Arc::default(),
            digests: Arc::default(),
            ready: Arc::default(),
        }
    }

    pub fn faf() -> Self {
        Self::new(ClientUpdateConfig::faf())
    }

    /// Parse and validate a download URL against the configured HTTPS release
    /// prefix after WHATWG URL normalization, preventing encoded traversal
    /// (`%2e%2e`, backslashes) or embedded credentials from escaping the repo.
    fn trusted_download_url(&self, raw: &str) -> Option<url::Url> {
        let prefix = url::Url::parse(&self.config.download_prefix).ok()?;
        let parsed = url::Url::parse(raw).ok()?;
        (prefix.scheme() == "https"
            && parsed.scheme() == "https"
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && parsed.as_str().starts_with(prefix.as_str()))
        .then_some(parsed)
    }

    /// Reject a download URL that does not come from the configured repository
    /// over TLS. See the module doc: this is one of the two things standing
    /// between the API response and code execution.
    #[cfg(test)]
    fn is_trusted(&self, url: &str) -> bool {
        self.trusted_download_url(url).is_some()
    }

    /// Where an installer for `release` is written.
    ///
    /// Deliberately not derived from the asset name: see the module doc.
    fn installer_path(&self, release: &ClientRelease) -> Result<PathBuf, String> {
        let suffix = self
            .config
            .installers
            .suffixes()
            .iter()
            .find(|suffix| release.asset_name.ends_with(*suffix))
            .ok_or_else(|| {
                format!(
                    "release {} has no installer this platform can run",
                    release.version
                )
            })?;
        if !is_release_version(&release.version) {
            return Err(format!("{} is not a release version", release.version));
        }
        Ok(cache_dir()?
            .join("updates")
            .join(format!("faf-client-{}{suffix}", release.version)))
    }

    async fn fetch_releases(&self) -> Result<Vec<Value>, String> {
        let url = format!(
            "{}/repos/{}/releases?per_page=30",
            self.config.api_base, self.config.repo
        );
        let response = self
            .http
            .get(&url)
            .timeout(super::http::REQUEST_DEADLINE)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| {
                format!(
                    "could not reach the release list: {}",
                    crate::infra::http::describe_transport_error(&e)
                )
            })?;

        let status = response.status();
        let refused_until = rate_limit_reset(status, response.headers());
        // Bounded like every other body in the client. This was the one that
        // was not, which is only a memory risk against a compromised GitHub
        // API, but an exception with no reason behind it is the kind that
        // gets copied.
        let body = crate::infra::vault_install::bounded_body(
            response,
            "the release list",
            MAX_RELEASE_LIST_BYTES,
        )
        .await
        .map_err(|e| format!("could not read the release list: {e}"))?;
        let body = String::from_utf8_lossy(&body).into_owned();
        if let Some(reset) = refused_until {
            return Err(rate_limited(reset, unix_now()));
        }
        if !status.is_success() {
            return Err(format!(
                "the release list returned {status}: {}",
                body.chars().take(200).collect::<String>()
            ));
        }

        match serde_json::from_str::<Value>(&body) {
            Ok(Value::Array(releases)) => Ok(releases),
            Ok(_) => Err("the release list was not a list".to_string()),
            Err(e) => Err(format!("the release list was not valid JSON: {e}")),
        }
    }

    /// The release list from the API or, when that does not answer, from the
    /// website's feed. `true` for the feed, whose releases name no installer.
    async fn read_releases(&self) -> Result<(Vec<Value>, bool), String> {
        let reason = match self.fetch_releases().await {
            Ok(releases) => return Ok((releases, false)),
            Err(reason) => reason,
        };
        // A phone takes only a release with an APK, and the feed does not say
        // which have one.
        if cfg!(target_os = "android") {
            return Err(reason);
        }
        match self.fetch_feed().await {
            Ok(releases) => {
                tracing::info!(%reason, "read the client's releases from the website instead of the API");
                Ok((releases, true))
            }
            Err(feed) => {
                tracing::warn!(reason = %feed, "could not read the client's releases from the website either");
                Err(reason)
            }
        }
    }

    async fn fetch_feed(&self) -> Result<Vec<Value>, String> {
        let page = &self.config.releases_page;
        // Leads to the newest full release, which is what tells the
        // prereleases in the feed apart.
        let latest = self
            .ask_website(reqwest::Method::HEAD, &format!("{page}/latest"))
            .await?;
        if !latest.status().is_success() {
            return Err(format!("the latest release returned {}", latest.status()));
        }
        let response = self
            .ask_website(reqwest::Method::GET, &format!("{page}.atom"))
            .await?;
        if !response.status().is_success() {
            return Err(format!("the release feed returned {}", response.status()));
        }
        let body = crate::infra::vault_install::bounded_body(
            response,
            "the release feed",
            MAX_RELEASE_LIST_BYTES,
        )
        .await?;
        let releases = feed::release_list(
            &String::from_utf8_lossy(&body),
            feed::tag_in(latest.url().as_str()),
        );
        if releases.is_empty() {
            return Err("the release feed lists no releases".into());
        }
        Ok(releases)
    }

    /// Find the installer of a release that came from the feed, by the name
    /// the release workflow gives it. A release without one is left as it is.
    async fn find_installer(&self, release: &mut ClientRelease) -> Result<(), String> {
        for suffix in self.config.installers.suffixes() {
            let Some(name) = feed::installer_name(suffix, &release.version) else {
                continue;
            };
            let Some((_, tag)) = release.notes_url.rsplit_once('/') else {
                continue;
            };
            let url = format!("{}{tag}/{name}", self.config.download_prefix);
            let response = self.ask_website(reqwest::Method::HEAD, &url).await?;
            match response.status() {
                status if status.is_success() => {}
                reqwest::StatusCode::NOT_FOUND => continue,
                status => return Err(format!("the release's installer returned {status}")),
            }
            // From the header: the body of a HEAD is empty, and so is its
            // `content_length`.
            release.size_bytes = response
                .headers()
                .get(reqwest::header::CONTENT_LENGTH)
                .and_then(|size| size.to_str().ok()?.parse::<u64>().ok())
                .map_or(0, |size| u32::try_from(size).unwrap_or(u32::MAX));
            release.download_url = url;
            release.asset_name = name;
            return Ok(());
        }
        Ok(())
    }

    async fn ask_website(
        &self,
        method: reqwest::Method,
        url: &str,
    ) -> Result<reqwest::Response, String> {
        self.http
            .request(method, url)
            .timeout(super::http::REQUEST_DEADLINE)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .send()
            .await
            .map_err(|e| {
                format!(
                    "could not reach the release page: {}",
                    crate::infra::http::describe_transport_error(&e)
                )
            })
    }

    /// Parse the notes out of a release list just read, and keep them for the
    /// next [`ClientUpdatePort::release_notes`].
    fn remember_notes(&self, releases: &[Value]) -> Vec<ClientReleaseNotes> {
        let issue_base = format!("https://github.com/{}/issues", self.config.repo);
        let notes = release_notes_from(releases, &issue_base, cfg!(target_os = "android"));
        *self.notes.lock().unwrap_or_else(PoisonError::into_inner) = Some(notes.clone());
        notes
    }

    /// Keep the published checksum of every asset in a release list just read.
    fn remember_digests(&self, releases: &[Value]) {
        let found = releases
            .iter()
            .filter_map(|release| release.get("assets")?.as_array())
            .flatten()
            .filter_map(|asset| {
                let url = asset.get("browser_download_url")?.as_str()?;
                let digest = sha256_digest(asset.get("digest")?.as_str()?)?;
                Some((url.to_string(), digest))
            });
        self.digests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(found);
    }

    fn published_digest(&self, download_url: &str) -> Option<[u8; 32]> {
        self.digests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(download_url)
            .copied()
    }

    fn remember_installer(&self, path: &Path, digest: [u8; 32]) -> String {
        *self.ready.lock().unwrap_or_else(PoisonError::into_inner) = Some(ReadyInstaller {
            path: path.to_owned(),
            digest,
        });
        path.to_string_lossy().into_owned()
    }

    /// The signatures published beside `release`'s installer.
    async fn fetch_signatures(&self, release: &ClientRelease) -> Result<String, String> {
        // The same folder as the installer's, which was checked.
        let url = url::Url::parse(&release.download_url)
            .and_then(|url| url.join(signature::FILE_NAME))
            .map_err(|e| format!("could not find the release's signatures: {e}"))?;
        let response = self
            .http
            .get(url)
            .timeout(super::http::REQUEST_DEADLINE)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .send()
            .await
            .map_err(|e| {
                format!(
                    "could not reach the release's signatures: {}",
                    crate::infra::http::describe_transport_error(&e)
                )
            })?;
        match response.status() {
            status if status.is_success() => {}
            reqwest::StatusCode::NOT_FOUND => return Err(NOT_SIGNED.into()),
            status => return Err(format!("the release's signatures returned {status}")),
        }
        let body = crate::infra::vault_install::bounded_body(
            response,
            "the release's signatures",
            signature::MAX_BYTES,
        )
        .await?;
        Ok(String::from_utf8_lossy(&body).into_owned())
    }

    /// Refuse an installer the maintainers did not sign, once this client
    /// trusts a key. `signatures` is what [`Self::fetch_signatures`] found.
    fn check_signature(
        &self,
        release: &ClientRelease,
        signatures: Option<&str>,
        digest: &[u8; 32],
    ) -> Result<(), String> {
        let keys = &self.config.trusted_keys;
        let vouched = keys.is_empty()
            || signatures.is_some_and(|signatures| {
                keys.vouch_for(signatures, &release.version, &release.asset_name, digest)
            });
        vouched.then_some(()).ok_or_else(|| NOT_SIGNED.into())
    }

    async fn run_download(
        &self,
        release: &ClientRelease,
        progress: &mpsc::Sender<DownloadProgress>,
        called_off: &CancellationToken,
    ) -> Result<String, String> {
        let Some(trusted_url) = self.trusted_download_url(&release.download_url) else {
            // Not a "download failed": this is the check refusing to run
            // something that did not come from the configured repository.
            return Err(format!(
                "refusing to download {}: it is not a release asset of {}",
                release.download_url, self.config.repo
            ));
        };

        let target = self.installer_path(release)?;
        let expected = self.published_digest(&release.download_url);
        if expected.is_none() {
            tracing::warn!(
                version = %release.version,
                "the release asset has no published checksum, so the installer is not verified"
            );
        }
        let mut normalized = release.clone();
        normalized.download_url = trusted_url.into();
        self.run_download_to(&normalized, expected, progress, called_off, &target)
            .await
    }

    /// Download `release` to `target`, or reuse the installer already there.
    ///
    /// `expected` is the asset's published SHA-256. A download that does not
    /// match it is thrown away, and without it nothing cached is reused.
    async fn run_download_to(
        &self,
        release: &ClientRelease,
        expected: Option<[u8; 32]>,
        progress: &mpsc::Sender<DownloadProgress>,
        called_off: &CancellationToken,
        target: &std::path::Path,
    ) -> Result<String, String> {
        let directory = target
            .parent()
            .ok_or_else(|| "could not resolve the download directory".to_string())?;
        tokio::fs::create_dir_all(directory)
            .await
            .map_err(|e| format!("could not create the download directory: {e}"))?;
        let signatures = if self.config.trusted_keys.is_empty() {
            None
        } else {
            Some(tokio::select! {
                biased;
                () = called_off.cancelled() => return Err(DOWNLOAD_CALLED_OFF.into()),
                () = progress.closed() => return Err(DOWNLOAD_CALLED_OFF.into()),
                signatures = self.fetch_signatures(release) => signatures?,
            })
        };
        // Known before the download when the checksum was published. What
        // arrives is checked again below, against its own checksum.
        if let Some(expected) = &expected {
            self.check_signature(release, signatures.as_deref(), expected)?;
        }
        // A completed target only arrives through our atomic rename below, but
        // a file of the right size is not proof of the right file: it used to
        // be all this checked. The published checksum is. The size, when
        // known, only saves hashing a file that cannot match.
        if let Some(expected) = expected {
            let plausible = tokio::fs::symlink_metadata(target)
                .await
                .is_ok_and(|metadata| {
                    metadata.is_file()
                        && (release.size_bytes == 0
                            || metadata.len() == u64::from(release.size_bytes))
                });
            if plausible && file_sha256(target).await == Some(expected) {
                prune_installers(directory, target).await;
                return Ok(self.remember_installer(target, expected));
            }
        }
        let partial = target.with_extension("partial");
        // Clean up a file left by a process kill before starting another
        // attempt; completed installers use a different path.
        if tokio::fs::try_exists(&partial).await.unwrap_or(false) {
            tokio::fs::remove_file(&partial)
                .await
                .map_err(|e| format!("could not clear the partial installer: {e}"))?;
        }

        // The service waits for this worker to end before the next download
        // may start, so every wait on the network also listens for the
        // call-off (or for nobody listening any more), rather than only
        // noticing at the next chunk: a stalled connection would hold the
        // cancel, and with it the next attempt, for as long as it stalls.
        let sending = self
            .http
            .get(&release.download_url)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .send();
        let response = tokio::select! {
            biased;
            () = called_off.cancelled() => return Err(DOWNLOAD_CALLED_OFF.into()),
            () = progress.closed() => return Err(DOWNLOAD_CALLED_OFF.into()),
            response = sending => response,
        }
        .map_err(|e| {
            format!(
                "could not reach the installer: {}",
                crate::infra::http::describe_transport_error(&e)
            )
        })?;
        if !response.status().is_success() {
            return Err(format!(
                "the installer download returned {}",
                response.status()
            ));
        }
        if response
            .content_length()
            .is_some_and(|size| size > MAX_INSTALLER_BYTES)
        {
            return Err("the installer is larger than the allowed download size".into());
        }
        // Clamped for the IPC boundary, which has no 64-bit integer.
        let total_bytes = response
            .content_length()
            .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
            .unwrap_or(0);

        // Written aside and renamed, so an interrupted download can never be
        // mistaken for a complete installer and executed.
        let mut file = tokio::fs::File::create(&partial)
            .await
            .map_err(|e| format!("could not write the installer: {e}"))?;

        let mut received: u64 = 0;
        // What the last report said: a whole percent while the size is known,
        // a 512 KiB step while it is not. Every chunk used to be a report, and
        // every report is an event the whole state is reduced by.
        let mut reported: Option<u64> = None;
        // Hashed as it arrives, so checking it costs no second read.
        let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
        let mut stream = response.bytes_stream();
        use futures_util::StreamExt as _;
        use tokio::io::AsyncWriteExt as _;
        let write_result: Result<(), String> = async {
            loop {
                // Stopping here goes through the error path below, which
                // removes the partial file, so the next attempt starts from
                // nothing rather than from half an installer.
                let chunk = tokio::select! {
                    biased;
                    () = called_off.cancelled() => return Err(DOWNLOAD_CALLED_OFF.into()),
                    () = progress.closed() => return Err(DOWNLOAD_CALLED_OFF.into()),
                    chunk = stream.next() => chunk,
                };
                let Some(chunk) = chunk else {
                    break;
                };
                let chunk = chunk.map_err(|e| {
                    format!(
                        "the installer download failed: {}",
                        crate::infra::http::describe_transport_error(&e)
                    )
                })?;
                received = received
                    .checked_add(chunk.len() as u64)
                    .ok_or_else(|| "the installer is too large".to_string())?;
                if received > MAX_INSTALLER_BYTES {
                    return Err("the installer is larger than the allowed download size".into());
                }
                file.write_all(&chunk)
                    .await
                    .map_err(|e| format!("could not write the installer: {e}"))?;
                sha2::Digest::update(&mut hasher, &chunk);
                let step = if total_bytes > 0 {
                    received.min(u64::from(total_bytes)) * 100 / u64::from(total_bytes)
                } else {
                    received / (512 * 1024)
                };
                if reported != Some(step) {
                    reported = Some(step);
                    progress
                        .send(DownloadProgress::Received {
                            received_bytes: u32::try_from(received).unwrap_or(u32::MAX),
                            total_bytes,
                        })
                        .await
                        .map_err(|_| DOWNLOAD_CALLED_OFF.to_string())?;
                }
            }
            file.flush()
                .await
                .map_err(|e| format!("could not finish writing the installer: {e}"))
        }
        .await;
        drop(file);
        if let Err(error) = write_result {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(error);
        }
        let received: [u8; 32] = sha2::Digest::finalize(hasher).into();
        if expected.is_some_and(|expected| expected != received) {
            // Never renamed into place, so it can neither run nor be reused.
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(
                "the downloaded installer does not match the checksum published with the release"
                    .into(),
            );
        }
        if let Err(error) = self.check_signature(release, signatures.as_deref(), &received) {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(error);
        }

        if let Err(error) = tokio::fs::rename(&partial, target).await {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(format!("could not store the installer: {error}"));
        }
        prune_installers(directory, target).await;
        Ok(self.remember_installer(target, received))
    }
}

/// GitHub's `digest` for a release asset: `sha256:` and 64 hex digits.
pub(crate) fn sha256_digest(text: &str) -> Option<[u8; 32]> {
    let hex = text.strip_prefix("sha256:")?;
    // Checked first: `from_str_radix` would take a `+` sign in a pair.
    if hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut digest = [0_u8; 32];
    for (index, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(digest)
}

/// Bound the stream even if a cached file grows after its size check.
fn copy_and_hash(path: &Path, mut output: impl std::io::Write) -> std::io::Result<[u8; 32]> {
    use sha2::Digest as _;
    use std::io::Read as _;
    let mut source = std::fs::File::open(path)?.take(MAX_INSTALLER_BYTES + 1);
    let mut hasher = sha2::Sha256::new();
    let mut buffer = vec![0_u8; 1024 * 1024];
    loop {
        let count = source.read(&mut buffer)?;
        if source.limit() == 0 {
            return Err(std::io::Error::other("installer exceeds the size limit"));
        }
        if count == 0 {
            return Ok(hasher.finalize().into());
        }
        output.write_all(&buffer[..count])?;
        hasher.update(&buffer[..count]);
    }
}

/// The SHA-256 of a file, or `None` when it cannot be read. Off the async
/// runtime: an installer is a couple of hundred megabytes.
async fn file_sha256(path: &Path) -> Option<[u8; 32]> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || copy_and_hash(&path, std::io::sink()).ok())
        .await
        .ok()
        .flatten()
}

/// Only our installer files are pruned; unrelated cache entries stay intact.
async fn prune_installers(directory: &std::path::Path, keep: &std::path::Path) {
    let mut entries = match tokio::fs::read_dir(directory).await {
        Ok(entries) => entries,
        Err(error) => {
            tracing::warn!(kind = ?error.kind(), "could not read cached installers");
            return;
        }
    };
    loop {
        let entry = match entries.next_entry().await {
            Ok(Some(entry)) => entry,
            Ok(None) => break,
            Err(error) => {
                tracing::warn!(kind = ?error.kind(), "could not read a cached installer entry");
                break;
            }
        };
        if entry.path() == keep
            || !entry
                .file_name()
                .to_string_lossy()
                .starts_with("faf-client-")
        {
            continue;
        }
        if entry.file_type().await.is_ok_and(|kind| kind.is_file()) {
            if let Err(error) = tokio::fs::remove_file(entry.path()).await {
                tracing::warn!(file = ?entry.file_name(), kind = ?error.kind(), "could not remove an old installer");
            }
        }
    }
}

#[async_trait]
impl ClientUpdatePort for GitHubUpdates {
    async fn latest(&self, channel: ReleaseChannel) -> Result<Option<ClientRelease>, String> {
        // Always read fresh: a check is the moment a new release is found.
        // The notes come along for free, which is the point of keeping them.
        let _reading = self.reading.lock().await;
        let (releases, from_feed) = self.read_releases().await?;
        self.remember_notes(&releases);
        self.remember_digests(&releases);
        let mut release = pick_release(
            &releases,
            channel,
            self.config.installers,
            cfg!(target_os = "android"),
        );
        if from_feed {
            if let Some(release) = &mut release {
                self.find_installer(release).await?;
            }
        }
        Ok(release)
    }

    async fn release_notes(&self) -> Result<Vec<ClientReleaseNotes>, String> {
        if let Some(notes) = self.cached_release_notes() {
            return Ok(notes);
        }
        // A check may be reading the list right now. Wait for it, and use what
        // it stored; read only if it failed or nothing was reading.
        let _reading = self.reading.lock().await;
        if let Some(notes) = self.cached_release_notes() {
            return Ok(notes);
        }
        let (releases, _) = self.read_releases().await?;
        self.remember_digests(&releases);
        Ok(self.remember_notes(&releases))
    }

    fn cached_release_notes(&self) -> Option<Vec<ClientReleaseNotes>> {
        self.notes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    async fn download(
        &self,
        release: ClientRelease,
        called_off: CancellationToken,
    ) -> mpsc::Receiver<DownloadProgress> {
        let (tx, rx) = mpsc::channel(32);
        let config = self.config.clone();
        let http = self.http.clone();
        let notes = self.notes.clone();
        let reading = self.reading.clone();
        let digests = self.digests.clone();
        let ready = self.ready.clone();
        tokio::spawn(async move {
            let client = GitHubUpdates {
                config,
                http,
                notes,
                reading,
                digests,
                ready,
            };
            let outcome = client.run_download(&release, &tx, &called_off).await;
            // The sender goes only after the partial file did: see the port.
            let _ = tx.send(DownloadProgress::Finished(outcome)).await;
        });
        rx
    }

    async fn install(&self, path: String) -> Result<(), String> {
        let ready = self
            .ready
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .filter(|ready| ready.path == Path::new(&path))
            .cloned()
            .ok_or("Download the installer again before installing.")?;
        start_installer(ready).await
    }
}

/// Choose the newest usable release from a GitHub `/releases` response.
///
/// Pure so the interesting decisions: draft handling, channel filtering,
/// version ordering, asset selection: are testable without a network.
/// `android` is the platform, passed in so the tests can take both sides.
fn pick_release(
    releases: &[Value],
    channel: ReleaseChannel,
    installers: InstallerFlavor,
    android: bool,
) -> Option<ClientRelease> {
    let mut best: Option<ClientRelease> = None;
    for release in releases {
        // Offering a draft would hand out an unfinished build.
        if is_draft(release) {
            continue;
        }
        let pre_release = release
            .get("prerelease")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if pre_release && channel == ReleaseChannel::Stable {
            continue;
        }

        let tag = release.get("tag_name").and_then(Value::as_str)?;
        // A repository can carry tags that are not versions at all. Skipping
        // them is what keeps `latest` from becoming "whatever sorts last".
        if !is_release_version(tag) {
            continue;
        }
        let version = strip_version_prefix(tag).to_string();
        if !for_this_app(android, release.get("assets")) {
            continue;
        }

        let asset = pick_asset(release.get("assets"), installers);
        let candidate = ClientRelease {
            version,
            notes_url: release
                .get("html_url")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            download_url: asset
                .as_ref()
                .map(|asset| asset.url.clone())
                .unwrap_or_default(),
            asset_name: asset
                .as_ref()
                .map(|asset| asset.name.clone())
                .unwrap_or_default(),
            size_bytes: asset.as_ref().map(|asset| asset.size).unwrap_or(0),
            pre_release,
            published_at: release
                .get("published_at")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        };

        // Newest by version, not by list order: GitHub returns releases in
        // creation order, and a patch backported to an older line would
        // otherwise outrank the newest one.
        let better = match &best {
            None => true,
            Some(best) => compare_versions(&candidate.version, &best.version) == Ordering::Greater,
        };
        if better {
            best = Some(candidate);
        }
    }
    best
}

/// Whether a release is one of this app's at all. The desktop releases share
/// the repository, and the Android app takes only an APK: a release without
/// one is not a phone's update, nor a version in its release notes or in the
/// count of how far behind it is. The phone was told of each desktop version
/// although it could never install it.
fn for_this_app(android: bool, assets: Option<&Value>) -> bool {
    !android
        || assets.and_then(Value::as_array).is_some_and(|assets| {
            assets.iter().any(|asset| {
                asset
                    .get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|name| name.ends_with(".apk"))
            })
        })
}

/// Drafts are visible to authenticated maintainers and are not published.
fn is_draft(release: &Value) -> bool {
    release
        .get("draft")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// Every published release's notes from a GitHub `/releases` response, newest
/// first.
///
/// The releases [`pick_release`] would consider, without the channel: a draft
/// is unpublished, a tag that is not a version names nothing the client could
/// have run, and on Android a release without an APK is a desktop one
/// ([`for_this_app`]). These notes are also what counts how far behind the
/// running build is, so a phone is never counted behind a release it could
/// not take. Ordered by version as the update check orders them, not as
/// GitHub lists them, which is by creation. `issue_base` is where a `(#123)` in
/// a body links to; see [`parse_release_notes`]. `android` is the platform, as
/// for [`pick_release`].
fn release_notes_from(
    releases: &[Value],
    issue_base: &str,
    android: bool,
) -> Vec<ClientReleaseNotes> {
    let mut notes: Vec<ClientReleaseNotes> = releases
        .iter()
        .filter(|release| !is_draft(release) && for_this_app(android, release.get("assets")))
        .filter_map(|release| {
            let tag = release.get("tag_name").and_then(Value::as_str)?;
            if !is_release_version(tag) {
                return None;
            }
            let text = |key: &str| release.get(key).and_then(Value::as_str).unwrap_or_default();
            // The feed has the notes only as HTML: see [`feed`].
            let (blocks, required) = match release.get("body_html").and_then(Value::as_str) {
                Some(html) => (
                    parse_rendered_release_notes(html, issue_base),
                    rendered_marks_required_update(html),
                ),
                // `null` for a release published with no text at all.
                None => (
                    parse_release_notes(text("body"), issue_base),
                    marks_required_update(text("body")),
                ),
            };
            Some(ClientReleaseNotes {
                version: strip_version_prefix(tag).to_string(),
                published_at: Some(text("published_at"))
                    .filter(|at| !at.is_empty())
                    .map(str::to_string),
                pre_release: release
                    .get("prerelease")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                notes_url: text("html_url").to_string(),
                blocks,
                required,
            })
        })
        .collect();
    notes.sort_by(|left, right| compare_versions(&right.version, &left.version));
    notes
}

struct Asset {
    name: String,
    url: String,
    size: u32,
}

/// The installer of `installers` for this platform, preferring earlier kinds.
fn pick_asset(assets: Option<&Value>, installers: InstallerFlavor) -> Option<Asset> {
    let assets = assets?.as_array()?;
    for suffix in installers.suffixes() {
        for asset in assets {
            let name = asset
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !name.ends_with(suffix) {
                continue;
            }
            let url = asset
                .get("browser_download_url")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if url.is_empty() {
                continue;
            }
            return Some(Asset {
                name: name.to_string(),
                url: url.to_string(),
                size: asset
                    .get("size")
                    .and_then(Value::as_u64)
                    .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
                    .unwrap_or(0),
            });
        }
    }
    None
}

impl ReadyInstaller {
    /// Hash the bytes being staged, without reopening the download by name
    /// after verification. A failed check drops the temporary file.
    fn stage(&self, directory: &Path) -> Result<tempfile::NamedTempFile, String> {
        let unreadable = "The downloaded installer is missing or unreadable. Download it again.";
        if !self
            .path
            .symlink_metadata()
            .is_ok_and(|meta| meta.is_file() && meta.len() <= MAX_INSTALLER_BYTES)
        {
            return Err(unreadable.into());
        }
        let mut copy = tempfile::Builder::new()
            .prefix("faf-client-launch-")
            .suffix(self.path.file_name().ok_or(unreadable)?)
            .tempfile_in(directory)
            .map_err(|e| format!("could not prepare the installer: {e}"))?;
        let actual = copy_and_hash(&self.path, &mut copy)
            .map_err(|e| format!("could not copy the installer: {e}"))?;
        if actual != self.digest {
            return Err("The installer checksum changed. Download the update again.".into());
        }
        Ok(copy)
    }
}

/// Install the update and return.
///
/// A Linux AppImage replaces the image this process was launched from, and the
/// shell then restarts into it. An `.msi` is data, not a program, so it goes
/// through `msiexec`. Everything else is executed directly, matching Java's
/// `ProcessBuilder(command)`.
async fn start_installer(ready: ReadyInstaller) -> Result<(), String> {
    // An AppImage is the installed application, not an installer. Starting the
    // downloaded copy from the update cache would run the new version once but
    // leave the AppImage the user normally launches unchanged. Put the new
    // image over that file instead; the running process keeps using the old
    // inode until it exits. Copying some hundred megabytes is blocking work,
    // so it stays off the async workers.
    #[cfg(target_os = "linux")]
    if ready.path.extension().is_some_and(|ext| ext == "AppImage") {
        if let Some(installed) = running_appimage() {
            return tokio::task::spawn_blocking(move || replace_appimage(&ready, &installed))
                .await
                .map_err(|e| format!("could not replace the AppImage: {e}"))?;
        }
    }

    let staged = tokio::task::spawn_blocking(move || {
        ready.stage(ready.path.parent().ok_or("Missing installer directory")?)
    })
    .await
    .map_err(|e| format!("could not verify the installer: {e}"))??;
    let path = staged.into_temp_path();
    #[cfg(unix)]
    {
        // Java does the same via `setUnixExecutableAndWritableBits`: an asset
        // downloaded over HTTP arrives without the executable bit.
        use std::os::unix::fs::PermissionsExt as _;
        let permissions = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(&path, permissions)
            .map_err(|e| format!("could not make the installer executable: {e}"))?;
    }

    // msiexec opens the path after spawn. Keep it until the next successful
    // download prunes old faf-client-* files.
    let path = path
        .keep()
        .map_err(|e| format!("could not keep the installer: {}", e.error))?;
    let mut command = tokio::process::Command::from(installer::command(&path, cfg!(windows)));
    if let Err(error) = command.spawn() {
        let _ = tokio::fs::remove_file(path).await;
        return Err(format!("could not start the installer: {error}"));
    }
    Ok(())
}

/// The AppImage file this process runs from, if it runs from one.
///
/// `APPIMAGE` alone is no proof. The AppImage runtime sets it for the program
/// it starts and every child inherits it, so a client started from a terminal
/// inside some other AppImage (an editor, say) sees that one's path, and an
/// update would overwrite the editor with this client. The runtime mounts the
/// image at `APPDIR` and runs this binary from inside the mount, so the two
/// variables describe this process only when its executable is under `APPDIR`.
#[cfg(target_os = "linux")]
pub fn running_appimage() -> Option<PathBuf> {
    appimage_of(
        std::env::var_os("APPIMAGE").as_deref(),
        std::env::var_os("APPDIR").as_deref(),
        std::env::current_exe().ok().as_deref(),
    )
}

/// [`running_appimage`]'s decision, apart from the process it reads.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn appimage_of(
    appimage: Option<&OsStr>,
    appdir: Option<&OsStr>,
    executable: Option<&Path>,
) -> Option<PathBuf> {
    let appimage = PathBuf::from(appimage.filter(|value| !value.is_empty())?);
    let appdir = Path::new(appdir?);
    // `/` or an empty value would hold every executable on the machine.
    appdir.parent()?;
    executable?.starts_with(appdir).then_some(appimage)
}

/// Atomically replace a running AppImage without modifying the inode mounted
/// by its current process. The temporary file lives beside the installed one,
/// so the final rename cannot cross filesystems even when the download cache
/// does.
#[cfg(target_os = "linux")]
fn replace_appimage(ready: &ReadyInstaller, installed: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt as _;

    if !installed.is_file() {
        return Err(format!(
            "could not replace the AppImage: {} is no longer there",
            installed.display()
        ));
    }
    let directory = installed.parent().ok_or_else(|| {
        format!(
            "could not resolve the AppImage directory for {}",
            installed.display()
        )
    })?;
    let temporary = ready.stage(directory)?;
    std::fs::set_permissions(temporary.path(), std::fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("could not make the replacement AppImage executable: {e}"))?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|e| format!("could not finish writing the replacement AppImage: {e}"))?;
    temporary
        .persist(installed)
        .map(|_| ())
        .map_err(|e| format!("could not replace the AppImage: {}", e.error))
}

/// Reports that the client is current, without asking anyone.
///
/// Used offline and in tests. Deliberately `Ok(None)` rather than an error:
/// a development build should show no update banner at all, and an error would
/// put a failure into Settings that nothing is wrong with.
#[derive(Debug, Clone, Default)]
pub struct FakeClientUpdates;

#[async_trait]
impl ClientUpdatePort for FakeClientUpdates {
    async fn latest(&self, _channel: ReleaseChannel) -> Result<Option<ClientRelease>, String> {
        Ok(None)
    }

    /// Reports rather than inventing notes, as the offline changelog does: a
    /// fabricated list of changes would be worse than an empty section.
    async fn release_notes(&self) -> Result<Vec<ClientReleaseNotes>, String> {
        Err("the client's release notes are unavailable in offline mode".into())
    }

    async fn download(
        &self,
        _release: ClientRelease,
        _called_off: CancellationToken,
    ) -> mpsc::Receiver<DownloadProgress> {
        let (tx, rx) = mpsc::channel(1);
        let _ = tx
            .send(DownloadProgress::Finished(Err(
                "this build does not download updates".into(),
            )))
            .await;
        rx
    }

    async fn install(&self, _path: String) -> Result<(), String> {
        Err("this build does not install updates".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_build_ignores_another_update_repository() {
        // What `dev_env_or` does in a release build, with every variable set.
        let config = ClientUpdateConfig::read(
            |_, _| "https://api.example.invalid".into(),
            |_, fallback| fallback,
        );
        assert_eq!(config.repo, DEFAULT_REPO);
        assert_eq!(
            config.download_prefix,
            format!("https://github.com/{DEFAULT_REPO}/releases/download/")
        );
    }

    /// A desktop-only 1.0.2, published as required, after a 1.0.1 that carries
    /// the APK.
    fn a_desktop_release_after_a_phone_one() -> Vec<Value> {
        use faf_domain::protocol::changelog::REQUIRED_UPDATE_LINE;
        let release = |tag: &str, body: &str, assets: Value| {
            serde_json::json!({
                "tag_name": tag, "prerelease": false, "draft": false,
                "html_url": format!("https://example.invalid/{tag}"),
                "body": body,
                "assets": assets,
            })
        };
        let desktop = serde_json::json!([{
            "name": "faf-client_1.0.2_x64-setup.exe",
            "browser_download_url": "https://example.invalid/setup.exe",
            "size": 1,
        }]);
        let with_apk = serde_json::json!([{
            "name": "FAForever.Client_1.0.1_android_arm64.apk",
            "browser_download_url": "https://example.invalid/client.apk",
            "size": 1,
        }]);
        vec![
            release("v1.0.2", REQUIRED_UPDATE_LINE, desktop),
            release("v1.0.1", "", with_apk),
        ]
    }

    #[test]
    fn a_phone_is_offered_only_a_release_that_carries_an_apk() {
        let releases = a_desktop_release_after_a_phone_one();

        let phone = pick_release(
            &releases,
            ReleaseChannel::Stable,
            InstallerFlavor::Packaged,
            true,
        )
        .expect("the APK's");
        assert_eq!(
            phone.version, "1.0.1",
            "the newer desktop-only release is not the phone's"
        );
        assert_eq!(
            pick_release(
                &releases[..1],
                ReleaseChannel::Stable,
                InstallerFlavor::Packaged,
                true
            ),
            None,
            "a desktop release alone is no update for a phone"
        );
        assert_eq!(
            pick_release(
                &releases,
                ReleaseChannel::Stable,
                InstallerFlavor::Packaged,
                false
            )
            .map(|r| r.version),
            Some("1.0.2".to_string()),
            "the desktop still takes the newest"
        );
    }

    #[test]
    fn a_phone_s_release_notes_and_counts_leave_out_a_desktop_release() {
        use faf_domain::state::client_update::{behind_a_required_release, releases_behind};
        let releases = a_desktop_release_after_a_phone_one();
        let versions = |notes: &[ClientReleaseNotes]| {
            notes.iter().map(|n| n.version.clone()).collect::<Vec<_>>()
        };

        let phone = release_notes_from(&releases, "https://example.invalid/issues", true);
        assert_eq!(
            versions(&phone),
            ["1.0.1"],
            "the Changelog lists, and opens on, the phone's own newest"
        );
        assert_eq!(releases_behind("1.0.1", &phone, ReleaseChannel::Stable), 0);
        assert!(
            !behind_a_required_release("1.0.1", &phone, ReleaseChannel::Stable),
            "a required desktop release does not hold a phone"
        );

        let desktop = release_notes_from(&releases, "https://example.invalid/issues", false);
        assert_eq!(versions(&desktop), ["1.0.2", "1.0.1"]);
        assert_eq!(
            releases_behind("1.0.1", &desktop, ReleaseChannel::Stable),
            1
        );
        assert!(behind_a_required_release(
            "1.0.1",
            &desktop,
            ReleaseChannel::Stable
        ));
    }

    /// A release whose asset name ends in whatever this platform accepts, so
    /// the tests below exercise the same path on every runner.
    fn asset_name(stem: &str) -> String {
        format!("{stem}{}", installer_suffix())
    }

    /// The installer kind this platform prefers. Not indexed directly, so the
    /// tests still build for Android, which has none.
    fn installer_suffix() -> &'static str {
        ASSET_SUFFIXES
            .first()
            .copied()
            .expect("this platform installs updates")
    }

    fn release_json(tag: &str, pre_release: bool, with_asset: bool) -> Value {
        let assets = if with_asset {
            serde_json::json!([{
                "name": asset_name("faf-client"),
                "browser_download_url":
                    format!("https://github.com/Org/Repo/releases/download/{tag}/{}", asset_name("faf-client")),
                "size": 4096,
            }])
        } else {
            serde_json::json!([])
        };
        serde_json::json!({
            "tag_name": tag,
            "prerelease": pre_release,
            "draft": false,
            "html_url": format!("https://github.com/Org/Repo/releases/tag/{tag}"),
            "published_at": "2026-02-01T00:00:00Z",
            "assets": assets,
        })
    }

    fn config() -> ClientUpdateConfig {
        ClientUpdateConfig {
            api_base: "https://api.github.invalid".into(),
            releases_page: "https://github.invalid/Org/Repo/releases".into(),
            repo: "Org/Repo".into(),
            download_prefix: "https://github.com/Org/Repo/releases/download/".into(),
            installers: InstallerFlavor::Packaged,
            trusted_keys: TrustedKeys::default(),
        }
    }

    /// The native client's Linux beta as the release workflow publishes it.
    const NATIVE_ARCHIVE: &str = "FAForever.Client.Beta_1.1.0_amd64-native.tar.gz";

    /// A release carrying the installers for every platform and the native
    /// client's Linux archive, in both orders.
    fn release_with_archive(tag: &str, archive_first: bool) -> Value {
        let base = format!("https://github.com/Org/Repo/releases/download/{tag}");
        let asset = |name: &str| {
            serde_json::json!({
                "name": name,
                "browser_download_url": format!("{base}/{name}"),
                "size": 4096,
            })
        };
        let installers = [
            "FAForever.Client_1.1.0_x64-setup.exe",
            "FAForever.Client_1.1.0_x64_en-US.msi",
            "FAForever.Client_1.1.0_amd64.AppImage",
            "FAForever.Client_1.1.0_amd64.deb",
            "FAForever.Client-1.1.0-1.x86_64.rpm",
        ]
        .map(asset);
        let archive = [asset(NATIVE_ARCHIVE)];
        let assets: Vec<Value> = if archive_first {
            archive.into_iter().chain(installers).collect()
        } else {
            installers.into_iter().chain(archive).collect()
        };
        serde_json::json!({
            "tag_name": tag,
            "prerelease": false,
            "draft": false,
            "html_url": format!("https://github.com/Org/Repo/releases/tag/{tag}"),
            "published_at": "2026-02-01T00:00:00Z",
            "assets": assets,
        })
    }

    #[cfg(any(target_os = "windows", target_os = "linux"))]
    #[test]
    fn a_packaged_client_takes_its_installer_and_the_archive_takes_none() {
        for archive_first in [false, true] {
            let releases = vec![release_with_archive("v1.1.0", archive_first)];
            let pick = |installers| {
                pick_release(&releases, ReleaseChannel::Stable, installers, false)
                    .expect("the release is announced either way")
            };
            // Windows installs the setup, for the native client as well.
            let expected = if cfg!(windows) {
                "FAForever.Client_1.1.0_x64-setup.exe"
            } else {
                "FAForever.Client_1.1.0_amd64.AppImage"
            };
            assert_eq!(pick(InstallerFlavor::Packaged).asset_name, expected);
            // Downloaded by hand from the release page.
            let archive = pick(InstallerFlavor::Archive);
            assert_eq!(archive.asset_name, "");
            assert_eq!(archive.version, "1.1.0");
        }
    }

    /// The archive's published name must stay out of reach of every client
    /// already installed, whose code is the suffix list of its platform and an
    /// `ends_with`. All platforms' lists, since the release is shared.
    #[test]
    fn no_installer_suffix_matches_the_native_archive() {
        for suffix in [
            "-setup.exe",
            ".msi",
            ".dmg",
            ".app.tar.gz",
            ".AppImage",
            ".deb",
            ".rpm",
        ] {
            assert!(!NATIVE_ARCHIVE.ends_with(suffix), "ends with {suffix}");
        }
    }

    #[test]
    fn the_newest_version_wins_regardless_of_list_order() {
        // GitHub returns releases newest-created first, which is not the same
        // as newest-version once a patch lands on an older line.
        let releases = vec![
            release_json("v1.9.1", false, true),
            release_json("v1.10.0", false, true),
            release_json("v1.2.0", false, true),
        ];
        let picked = pick_release(
            &releases,
            ReleaseChannel::Stable,
            InstallerFlavor::Packaged,
            false,
        )
        .expect("a release");
        assert_eq!(picked.version, "1.10.0");
    }

    #[test]
    fn the_stable_channel_never_sees_a_prerelease() {
        let releases = vec![
            release_json("v1.0.0", false, true),
            release_json("v2.0.0-rc1", true, true),
        ];
        assert_eq!(
            pick_release(
                &releases,
                ReleaseChannel::Stable,
                InstallerFlavor::Packaged,
                false
            )
            .expect("a release")
            .version,
            "1.0.0"
        );
        let beta = pick_release(
            &releases,
            ReleaseChannel::PreRelease,
            InstallerFlavor::Packaged,
            false,
        )
        .expect("a release");
        assert_eq!(beta.version, "2.0.0-rc1");
        assert!(beta.pre_release);
    }

    #[test]
    fn drafts_are_never_offered() {
        // Drafts are unpublished work visible to maintainers.
        let mut draft = release_json("v3.0.0", false, true);
        draft["draft"] = Value::Bool(true);
        let releases = vec![release_json("v1.0.0", false, true), draft];
        assert_eq!(
            pick_release(
                &releases,
                ReleaseChannel::PreRelease,
                InstallerFlavor::Packaged,
                false,
            )
            .expect("a release")
            .version,
            "1.0.0"
        );
    }

    #[test]
    fn tags_that_are_not_versions_are_skipped_rather_than_sorted() {
        let releases = vec![
            release_json("nightly", false, true),
            release_json("latest", false, true),
            release_json("v0.3.0", false, true),
        ];
        assert_eq!(
            pick_release(
                &releases,
                ReleaseChannel::Stable,
                InstallerFlavor::Packaged,
                false
            )
            .expect("a release")
            .version,
            "0.3.0"
        );
    }

    #[test]
    fn a_release_without_an_asset_for_this_platform_is_still_announced() {
        // Java hides the install button and keeps the release-notes link; the
        // user is told a new version exists either way.
        let releases = vec![release_json("v0.4.0", false, false)];
        let picked = pick_release(
            &releases,
            ReleaseChannel::Stable,
            InstallerFlavor::Packaged,
            false,
        )
        .expect("a release");
        assert_eq!(picked.version, "0.4.0");
        assert!(!picked.is_installable());
        assert!(picked.notes_url.contains("0.4.0"));
    }

    #[test]
    fn an_empty_release_list_is_no_update_rather_than_an_error() {
        assert_eq!(
            pick_release(
                &[],
                ReleaseChannel::Stable,
                InstallerFlavor::Packaged,
                false
            ),
            None
        );
    }

    #[test]
    fn the_notes_list_every_published_version_newest_first() {
        use faf_domain::protocol::changelog::{ChangelogBlock, ChangelogSpan};

        let mut draft = release_json("v9.0.0", false, true);
        draft["draft"] = Value::Bool(true);
        let mut newest = release_json("v0.10.0", true, true);
        newest["body"] = Value::String(
            "### Features\n\n- Replays can be filtered by map (#12).\n\n\
             Download the installer for your platform from the assets below.\n"
                .into(),
        );
        // A release published with nothing at all: GitHub sends `null`.
        let mut bare = release_json("v0.9.0", false, false);
        bare["published_at"] = Value::Null;
        bare["body"] = Value::Null;
        let releases = vec![bare, release_json("nightly", false, true), draft, newest];

        let notes = release_notes_from(&releases, "https://github.com/Org/Repo/issues", false);

        let versions: Vec<&str> = notes.iter().map(|n| n.version.as_str()).collect();
        assert_eq!(versions, ["0.10.0", "0.9.0"], "by version, not list order");
        assert!(notes[0].pre_release, "a prerelease is listed, and says so");
        assert_eq!(
            notes[0].notes_url,
            "https://github.com/Org/Repo/releases/tag/v0.10.0"
        );
        assert_eq!(
            notes[0].published_at.as_deref(),
            Some("2026-02-01T00:00:00Z")
        );
        assert_eq!(notes[0].blocks.len(), 2, "{:?}", notes[0].blocks);
        let ChangelogBlock::List { items } = &notes[0].blocks[1] else {
            panic!("expected the features list, got {:?}", notes[0].blocks[1]);
        };
        assert!(items[0].spans.contains(&ChangelogSpan::Issue {
            label: None,
            number: "12".into(),
            url: "https://github.com/Org/Repo/issues/12".into(),
        }));
        assert_eq!(notes[1].published_at, None);
        assert!(notes[1].blocks.is_empty());
    }

    #[test]
    fn a_release_published_as_required_says_so_in_its_notes() {
        use faf_domain::protocol::changelog::REQUIRED_UPDATE_LINE;
        let mut required = release_json("v0.10.0", false, true);
        required["body"] = Value::String(format!(
            "{REQUIRED_UPDATE_LINE}

### Bug fixes

- Fixed it.
"
        ));
        let notes = release_notes_from(
            &[required, release_json("v0.9.0", false, true)],
            "https://github.com/Org/Repo/issues",
            false,
        );
        assert!(notes[0].required);
        assert!(!notes[1].required);
    }

    #[test]
    fn a_refusal_for_too_many_requests_says_when_to_ask_again() {
        let headers = |remaining: &'static str| {
            let mut headers = reqwest::header::HeaderMap::new();
            headers.insert("x-ratelimit-remaining", remaining.parse().unwrap());
            headers.insert("x-ratelimit-reset", "1000".parse().unwrap());
            headers
        };
        let forbidden = reqwest::StatusCode::FORBIDDEN;
        assert_eq!(rate_limit_reset(forbidden, &headers("0")), Some(1000));
        assert_eq!(rate_limit_reset(forbidden, &headers("7")), None);
        assert_eq!(
            rate_limit_reset(reqwest::StatusCode::OK, &headers("0")),
            None
        );
        assert!(rate_limited(1000, 380).ends_with("again in 11 minutes."));
        assert!(rate_limited(1000, 2000).ends_with("again in 1 minute."));
    }

    /// A GitHub whose API refuses everybody and whose website works. It has
    /// the installers of 1.3.0 only when `published`.
    async fn serve_website_only(published: bool) -> String {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind test server");
        let base = format!("http://{}", listener.local_addr().expect("server address"));
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut head = Vec::new();
                let mut buffer = [0_u8; 1024];
                while !head.windows(4).any(|window| window == b"\r\n\r\n") {
                    match socket.read(&mut buffer).await {
                        Ok(0) | Err(_) => break,
                        Ok(read) => head.extend_from_slice(&buffer[..read]),
                    }
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let mut request = head.split_whitespace();
                let method = request.next().unwrap_or_default();
                let path = request.next().unwrap_or_default();
                let (status, length, body) = if path.starts_with("/repos/") {
                    ("403 Forbidden", 0, "")
                } else if path == "/releases.atom" {
                    ("200 OK", feed::tests::FEED.len(), feed::tests::FEED)
                } else if path == "/releases/latest" {
                    ("200 OK", 0, "")
                } else if published && method == "HEAD" && path.starts_with("/download/v1.3.0/") {
                    ("200 OK", 4096, "")
                } else {
                    ("404 Not Found", 0, "")
                };
                let reply = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {length}\r\n\
                     x-ratelimit-remaining: 0\r\nx-ratelimit-reset: 1\r\n\
                     Connection: close\r\n\r\n{body}"
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            }
        });
        base
    }

    fn website_only(base: &str) -> GitHubUpdates {
        GitHubUpdates::new(ClientUpdateConfig {
            api_base: base.into(),
            releases_page: format!("{base}/releases"),
            download_prefix: format!("{base}/download/"),
            ..config()
        })
    }

    #[tokio::test]
    async fn a_client_the_api_refuses_still_learns_of_a_required_release() {
        use faf_domain::state::client_update::behind_a_required_release;

        let client = website_only(&serve_website_only(true).await);
        // The local page leads to no full release, so all are prereleases.
        let channel = ReleaseChannel::PreRelease;
        let release = client
            .latest(channel)
            .await
            .expect("the website answers")
            .expect("a release");
        assert_eq!(release.version, "1.3.0");
        if let Some(name) = feed::installer_name(installer_suffix(), "1.3.0") {
            assert_eq!(release.asset_name, name);
            assert!(release
                .download_url
                .ends_with(&format!("/download/v1.3.0/{name}")));
            assert_eq!(release.size_bytes, 4096);
        }
        let notes = client.cached_release_notes().expect("the feed's notes");
        assert_eq!(notes.len(), 2);
        assert!(!notes[0].blocks.is_empty());
        assert!(
            behind_a_required_release("1.2.0", &notes, channel),
            "1.2.1 is marked in the feed"
        );
        assert!(!behind_a_required_release("1.2.1", &notes, channel));
    }

    #[tokio::test]
    async fn a_release_in_the_feed_without_installers_is_offered_without_one() {
        let client = website_only(&serve_website_only(false).await);
        let release = client
            .latest(ReleaseChannel::PreRelease)
            .await
            .expect("the website answers")
            .expect("a release");
        assert_eq!(release.version, "1.3.0");
        assert!(!release.is_installable());
    }

    #[tokio::test]
    async fn when_the_website_fails_too_the_api_s_reason_is_reported() {
        let base = serve_website_only(true).await;
        let client = GitHubUpdates::new(ClientUpdateConfig {
            api_base: base.clone(),
            releases_page: format!("{base}/gone"),
            ..config()
        });
        let reason = client
            .latest(ReleaseChannel::Stable)
            .await
            .expect_err("nobody answers");
        assert!(
            reason.starts_with("GitHub is taking no more requests"),
            "{reason}"
        );
    }

    /// A local release list that answers every request with `body` and counts
    /// how often it was asked.
    async fn serve_release_list(body: String) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
        serve_release_list_after(body, std::time::Duration::ZERO).await
    }

    /// The same, answering each request only after `delay`, so a read can be
    /// caught while it is still on the way. A request is counted when it
    /// arrives, before the wait.
    async fn serve_release_list_after(
        body: String,
        delay: std::time::Duration,
    ) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
        use std::sync::atomic::{AtomicUsize, Ordering as Atomic};
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind test server");
        let base = format!("http://{}", listener.local_addr().expect("server address"));
        let requests = Arc::new(AtomicUsize::new(0));
        let counted = requests.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let body = body.clone();
                let counted = counted.clone();
                tokio::spawn(async move {
                    let mut head = Vec::new();
                    let mut buffer = [0_u8; 1024];
                    while !head.windows(4).any(|window| window == b"\r\n\r\n") {
                        match socket.read(&mut buffer).await {
                            Ok(0) | Err(_) => return,
                            Ok(read) => head.extend_from_slice(&buffer[..read]),
                        }
                    }
                    counted.fetch_add(1, Atomic::SeqCst);
                    tokio::time::sleep(delay).await;
                    let reply = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(reply.as_bytes()).await;
                });
            }
        });
        (base, requests)
    }

    #[tokio::test]
    async fn one_release_list_read_serves_the_check_and_the_notes() {
        use std::sync::atomic::Ordering as Atomic;

        let releases = serde_json::json!([
            release_json("v0.4.0", true, true),
            release_json("v0.3.0", true, true),
        ]);
        let (base, requests) = serve_release_list(releases.to_string()).await;
        let client = GitHubUpdates::new(ClientUpdateConfig {
            api_base: base.clone(),
            ..config()
        });

        // A check always reads the list fresh...
        let latest = client
            .latest(ReleaseChannel::PreRelease)
            .await
            .expect("a check");
        assert_eq!(
            latest.map(|release| release.version).as_deref(),
            Some("0.4.0")
        );
        assert_eq!(requests.load(Atomic::SeqCst), 1);
        // ...and the notes after it cost nothing: the same response answers.
        assert_eq!(
            client.cached_release_notes().map(|notes| notes.len()),
            Some(2)
        );
        let notes = client.release_notes().await.expect("notes");
        assert_eq!(notes.len(), 2);
        assert_eq!(requests.load(Atomic::SeqCst), 1, "no second request");

        client
            .latest(ReleaseChannel::PreRelease)
            .await
            .expect("a second check");
        assert_eq!(requests.load(Atomic::SeqCst), 2, "a check is never cached");

        // With nothing read yet, the notes ask for the list themselves, once.
        let cold = GitHubUpdates::new(ClientUpdateConfig {
            api_base: base,
            ..config()
        });
        assert_eq!(cold.cached_release_notes(), None);
        cold.release_notes().await.expect("notes");
        cold.release_notes().await.expect("notes again");
        assert_eq!(
            requests.load(Atomic::SeqCst),
            3,
            "the second answered from memory"
        );
    }

    #[tokio::test]
    async fn notes_asked_for_during_a_check_wait_for_its_read() {
        use std::sync::atomic::Ordering as Atomic;

        let releases = serde_json::json!([
            release_json("v0.4.0", true, true),
            release_json("v0.3.0", true, true),
        ]);
        let (base, requests) =
            serve_release_list_after(releases.to_string(), std::time::Duration::from_millis(200))
                .await;
        let client = Arc::new(GitHubUpdates::new(ClientUpdateConfig {
            api_base: base,
            ..config()
        }));

        // The startup check reads the list...
        let check = tokio::spawn({
            let client = client.clone();
            async move { client.latest(ReleaseChannel::PreRelease).await }
        });
        while requests.load(Atomic::SeqCst) == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        // ...and Client updates is opened while that read is on the way.
        let notes = client.release_notes().await.expect("notes");
        check.await.expect("the check ran").expect("a check");

        assert_eq!(notes.len(), 2);
        assert_eq!(
            requests.load(Atomic::SeqCst),
            1,
            "the notes waited for the check's read instead of reading again"
        );
    }

    #[test]
    fn only_release_assets_of_the_configured_repository_are_downloaded() {
        // The load-bearing check: whatever the API says, the installer has to
        // come from this repository over TLS.
        let client = GitHubUpdates::new(config());
        assert!(client
            .is_trusted("https://github.com/Org/Repo/releases/download/v1.0.0/faf-client.msi"));

        for hostile in [
            "http://github.com/Org/Repo/releases/download/v1.0.0/x.msi",
            "https://evil.invalid/Org/Repo/releases/download/v1.0.0/x.msi",
            "https://github.com/Other/Repo/releases/download/v1.0.0/x.msi",
            "https://github.com/Org/Repo/releases/download/../../../../Other/Repo/x.msi",
            "file:///C:/x.msi",
            "",
        ] {
            assert!(!client.is_trusted(hostile), "{hostile} must be refused");
        }
    }

    #[tokio::test]
    async fn update_notice_reuses_complete_installers_and_prunes_only_older_files() {
        let directory =
            std::env::temp_dir().join(format!("faf-update-reuse-{}", rand::random::<u64>()));
        tokio::fs::create_dir(&directory).await.unwrap();
        let target = directory.join("faf-client-1.0.0.exe");
        let old = directory.join("faf-client-0.9.0.exe");
        let unrelated = directory.join("keep.txt");
        let subdirectory = directory.join("faf-client-folder");
        tokio::fs::write(&target, b"whole").await.unwrap();
        tokio::fs::write(&old, b"older").await.unwrap();
        tokio::fs::write(&unrelated, b"keep").await.unwrap();
        tokio::fs::create_dir(&subdirectory).await.unwrap();
        let release = ClientRelease {
            version: "1.0.0".into(),
            size_bytes: 5,
            download_url: "https://github.invalid/installer".into(),
            ..Default::default()
        };
        let client = GitHubUpdates::new(config());
        let (tx, _rx) = mpsc::channel(4);
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        let whole = sha256_of(b"whole");
        // A cache hit succeeds even with the network path already cancelled.
        let path = client
            .run_download_to(&release, Some(whole), &tx, &cancelled, &target)
            .await
            .unwrap();
        assert_eq!(std::path::Path::new(&path), target);
        tokio::fs::write(&target, b"other").await.unwrap();
        let error = client.install(path).await.expect_err("replaced cache hit");
        assert!(error.contains("checksum"), "{error}");
        tokio::fs::write(&target, b"whole").await.unwrap();
        assert!(!old.exists());
        assert!(unrelated.exists());
        assert!(subdirectory.is_dir());
        // An unknown size is no reason to fetch again: the checksum decides.
        let unknown_size = ClientRelease {
            size_bytes: 0,
            ..release.clone()
        };
        assert!(client
            .run_download_to(&unknown_size, Some(whole), &tx, &cancelled, &target)
            .await
            .is_ok());
        // Each of these reaches for the network, which is called off.
        let wrong_size = ClientRelease {
            size_bytes: 4,
            ..release.clone()
        };
        for (release, expected) in [
            // The right size, the wrong file: what reusing by size alone ran.
            (&release, Some(sha256_of(b"other"))),
            // Nothing published to check it against.
            (&release, None),
            (&wrong_size, Some(whole)),
        ] {
            assert_eq!(
                client
                    .run_download_to(release, expected, &tx, &cancelled, &target)
                    .await
                    .unwrap_err(),
                DOWNLOAD_CALLED_OFF
            );
        }
        tokio::fs::remove_dir_all(directory).await.unwrap();
    }

    fn sha256_of(bytes: &[u8]) -> [u8; 32] {
        <sha2::Sha256 as sha2::Digest>::digest(bytes).into()
    }

    #[test]
    fn the_published_checksum_is_read_from_github_s_digest_field() {
        let hex = "3cb5ab28094b8424415fe0818a40d4edbc089ebb5b593ef3b24a78ea16a9fb0e";
        let digest = sha256_digest(&format!("sha256:{hex}")).expect("a digest");
        assert_eq!(digest[0], 0x3c);
        assert_eq!(digest[31], 0x0e);
        for malformed in [
            hex.to_string(),
            format!("sha1:{hex}"),
            format!("sha256:{}", &hex[..62]),
            format!("sha256:{hex}00"),
            format!("sha256:+{}", &hex[1..]),
            format!("sha256:{}g", &hex[..63]),
        ] {
            assert_eq!(sha256_digest(&malformed), None, "{malformed}");
        }

        let client = GitHubUpdates::new(config());
        let url = "https://github.com/Org/Repo/releases/download/v1.0.0/faf-client.exe";
        client.remember_digests(&[serde_json::json!({
            "tag_name": "v1.0.0",
            "assets": [
                { "browser_download_url": url, "digest": format!("sha256:{hex}") },
                { "browser_download_url": "https://github.com/Org/Repo/old.exe" },
            ],
        })]);
        assert_eq!(client.published_digest(url), Some(digest));
        assert_eq!(
            client.published_digest("https://github.com/Org/Repo/old.exe"),
            None
        );
    }

    #[tokio::test]
    async fn a_download_is_kept_only_when_it_matches_the_published_checksum() {
        let body = "an installer".to_string();
        let (base, _) = serve_release_list(body.clone()).await;
        let directory =
            std::env::temp_dir().join(format!("faf-update-verify-{}", rand::random::<u64>()));
        let target = directory.join("faf-client-1.0.0.exe");
        let release = ClientRelease {
            version: "1.0.0".into(),
            download_url: format!("{base}/installer"),
            ..Default::default()
        };
        // The local server is plain HTTP, which the shipped transport refuses.
        let client = GitHubUpdates {
            http: reqwest::Client::new(),
            ..GitHubUpdates::new(config())
        };
        let (tx, _rx) = mpsc::channel(64);
        let running = CancellationToken::new();

        let error = client
            .run_download_to(
                &release,
                Some(sha256_of(b"something else")),
                &tx,
                &running,
                &target,
            )
            .await
            .expect_err("a mismatch is refused");
        assert!(error.contains("checksum"), "got: {error}");
        assert!(!target.exists());
        assert!(!target.with_extension("partial").exists());

        let path = client
            .run_download_to(
                &release,
                Some(sha256_of(body.as_bytes())),
                &tx,
                &running,
                &target,
            )
            .await
            .expect("a match is kept");
        assert_eq!(tokio::fs::read(&path).await.unwrap(), body.as_bytes());
        tokio::fs::write(&target, b"an impostor!").await.unwrap();
        let error = client.install(path).await.expect_err("replaced download");
        assert!(error.contains("checksum"), "{error}");
        tokio::fs::remove_dir_all(directory).await.unwrap();
    }

    #[tokio::test]
    async fn staged_installer_keeps_downloaded_bytes_without_a_published_digest() {
        let body = "fresh bytes";
        let (base, _) = serve_release_list(body.into()).await;
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("faf-client-1.0.0.msi");
        let release = ClientRelease {
            version: "1.0.0".into(),
            download_url: format!("{base}/installer"),
            ..Default::default()
        };
        let client = GitHubUpdates {
            http: reqwest::Client::new(),
            ..GitHubUpdates::new(config())
        };
        let (tx, _rx) = mpsc::channel(64);
        let path = client
            .run_download_to(&release, None, &tx, &CancellationToken::new(), &target)
            .await
            .unwrap();
        let ready = client.ready.lock().unwrap().clone().unwrap();
        let staged = ready.stage(directory.path()).unwrap();
        assert_eq!(staged.path().extension(), target.extension());
        assert!(client
            .install(staged.path().to_string_lossy().into_owned())
            .await
            .is_err());
        std::fs::write(&target, b"other bytes").unwrap();
        assert_eq!(std::fs::read(staged.path()).unwrap(), body.as_bytes());
        assert!(client
            .install(path.clone())
            .await
            .unwrap_err()
            .contains("checksum"));
        std::fs::remove_file(&target).unwrap();
        assert!(client.install(path).await.is_err());
        drop(staged);
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
    }

    /// A release server holding `files` by path; anything else is a 404. Also
    /// the paths it was asked for.
    async fn serve_files(files: Vec<(&str, String)>) -> (String, Arc<Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let files: HashMap<String, String> = files
            .into_iter()
            .map(|(path, body)| (path.to_string(), body))
            .collect();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind test server");
        let base = format!("http://{}", listener.local_addr().expect("server address"));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut head = Vec::new();
                let mut buffer = [0_u8; 1024];
                while !head.windows(4).any(|window| window == b"\r\n\r\n") {
                    match socket.read(&mut buffer).await {
                        Ok(0) | Err(_) => break,
                        Ok(read) => head.extend_from_slice(&buffer[..read]),
                    }
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let path = head.split(' ').nth(1).unwrap_or_default().to_string();
                let (status, body) = match files.get(&path) {
                    Some(body) => ("200 OK", body.as_str()),
                    None => ("404 Not Found", ""),
                };
                log.lock().unwrap().push(path);
                let reply = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            }
        });
        (base, asked)
    }

    #[tokio::test]
    async fn with_a_trusted_key_only_a_signed_installer_is_kept() {
        use super::signature::tests::{signed, trusting};

        const INSTALLER: &str = "/v1.0.0/client-setup.exe";
        const SIGNATURES: &str = "/v1.0.0/installer-signatures.txt";
        let body = "an installer";
        let digest = sha256_of(body.as_bytes());
        let name = "client-setup.exe";
        let good = signed(7, "1.0.0", name, &digest);
        let stranger = signed(9, "1.0.0", name, &digest);

        let whole = Some(digest);
        for (signatures, expected, kept, fetched) in [
            (Some(&good), whole, true, true),
            (Some(&good), None, true, true),
            // Refused before the download when the checksum is known already.
            (Some(&stranger), whole, false, false),
            (Some(&stranger), None, false, true),
            (None, whole, false, false),
            (None, None, false, false),
        ] {
            let case = format!("{signatures:?}, {expected:?}");
            let mut files = vec![(INSTALLER, body.to_string())];
            files.extend(signatures.map(|signatures| (SIGNATURES, signatures.clone())));
            let (base, asked) = serve_files(files).await;
            let directory = tempfile::tempdir().unwrap();
            let target = directory.path().join("faf-client-1.0.0.exe");
            let release = ClientRelease {
                version: "1.0.0".into(),
                asset_name: name.into(),
                download_url: format!("{base}{INSTALLER}"),
                ..Default::default()
            };
            let client = GitHubUpdates {
                http: reqwest::Client::new(),
                ..GitHubUpdates::new(ClientUpdateConfig {
                    trusted_keys: trusting(&[7]),
                    ..config()
                })
            };
            let (tx, _rx) = mpsc::channel(64);
            let running = CancellationToken::new();
            let outcome = client
                .run_download_to(&release, expected, &tx, &running, &target)
                .await;

            assert_eq!(target.exists(), kept, "{case}");
            assert_eq!(client.ready.lock().unwrap().is_some(), kept, "{case}");
            assert!(!target.with_extension("partial").exists(), "{case}");
            assert_eq!(
                asked.lock().unwrap().iter().any(|path| path == INSTALLER),
                fetched,
                "{case}"
            );
            if kept {
                outcome.unwrap_or_else(|error| panic!("{case}: {error}"));
                continue;
            }
            assert_eq!(outcome.unwrap_err(), NOT_SIGNED, "{case}");
            // Nor is a copy already in the cache a way around it.
            std::fs::write(&target, body).unwrap();
            let again = client
                .run_download_to(&release, expected, &tx, &running, &target)
                .await;
            assert_eq!(again.unwrap_err(), NOT_SIGNED, "{case}");
            assert!(client.ready.lock().unwrap().is_none(), "{case}");
        }
    }

    #[test]
    fn encoded_dot_segments_and_release_api_override_are_rejected() {
        let client = GitHubUpdates::new(ClientUpdateConfig {
            api_base: "https://api.github.com".into(),
            releases_page: format!("https://github.com/{DEFAULT_REPO}/releases"),
            repo: DEFAULT_REPO.into(),
            download_prefix: format!("https://github.com/{DEFAULT_REPO}/releases/download/"),
            installers: InstallerFlavor::Packaged,
            trusted_keys: TrustedKeys::default(),
        });
        assert!(client.is_trusted(&format!(
            "https://github.com/{DEFAULT_REPO}/releases/download/v1.2.0/setup.exe"
        )));
        for bypassed in [
            format!(
                "https://github.com/{DEFAULT_REPO}/releases/download/%2e%2e/%2e%2e/%2e%2e/%2e%2e/EvilOrg/Repo/releases/download/v1/setup.exe"
            ),
            format!(
                "https://github.com/{DEFAULT_REPO}/releases/download/.%2e/%2e./EvilOrg/Repo/setup.exe"
            ),
            format!(
                "https://github.com/{DEFAULT_REPO}/releases/download/..\\..\\EvilOrg\\Repo\\setup.exe"
            ),
            format!(
                "https://user:pass@github.com/{DEFAULT_REPO}/releases/download/v1.2.0/setup.exe"
            ),
        ] {
            assert!(!client.is_trusted(&bypassed), "must refuse {bypassed}");
        }

        // Release builds ignore FAF_CLIENT_UPDATE_API_BASE via the `dev` reader.
        let release_cfg = ClientUpdateConfig::read(
            |_name, _default| "https://evil.invalid".into(),
            |_name, default| default,
        );
        assert_eq!(release_cfg.api_base, "https://api.github.com");
        assert_eq!(release_cfg.repo, DEFAULT_REPO);
    }

    #[tokio::test]
    async fn an_untrusted_download_url_never_reaches_the_network() {
        // If this reached `reqwest` it would resolve `evil.invalid` and fail
        // with a DNS error instead of the refusal.
        let client = GitHubUpdates::new(config());
        let (tx, _rx) = mpsc::channel(4);
        let release = ClientRelease {
            version: "1.0.0".into(),
            download_url: "https://evil.invalid/installer.exe".into(),
            asset_name: asset_name("faf-client"),
            ..ClientRelease::default()
        };
        let error = client
            .run_download(&release, &tx, &CancellationToken::new())
            .await
            .expect_err("must refuse");
        assert!(error.contains("refusing"), "got: {error}");
    }

    #[test]
    fn the_installer_path_comes_from_the_version_not_the_asset_name() {
        // A hostile asset name must not choose where the client writes the
        // file it is about to execute.
        let client = GitHubUpdates::new(config());
        let release = ClientRelease {
            version: "1.2.3".into(),
            asset_name: format!("../../../../evil{}", installer_suffix()),
            ..ClientRelease::default()
        };
        let path = client.installer_path(&release).expect("a path");
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(name, format!("faf-client-1.2.3{}", installer_suffix()));
        assert!(!path.to_string_lossy().contains(".."));
    }

    #[test]
    fn an_asset_this_platform_cannot_run_has_no_installer_path() {
        let client = GitHubUpdates::new(config());
        let release = ClientRelease {
            version: "1.2.3".into(),
            asset_name: "faf-client.sources.zip".into(),
            ..ClientRelease::default()
        };
        assert!(client.installer_path(&release).is_err());
    }

    #[test]
    fn the_image_is_this_clients_when_it_runs_from_the_images_mount() {
        let image = OsStr::new("/home/p/Apps/FAForever.AppImage");
        let mount = OsStr::new("/tmp/.mount_FAForeY2");
        let executable = Path::new("/tmp/.mount_FAForeY2/usr/bin/faf-client");
        assert_eq!(
            appimage_of(Some(image), Some(mount), Some(executable)),
            Some(PathBuf::from("/home/p/Apps/FAForever.AppImage"))
        );
        assert_eq!(appimage_of(None, Some(mount), Some(executable)), None);
        assert_eq!(appimage_of(Some(image), None, Some(executable)), None);
        assert_eq!(
            appimage_of(Some(OsStr::new("")), Some(mount), Some(executable)),
            None
        );
        // A root or empty APPDIR would hold every executable there is.
        assert_eq!(
            appimage_of(Some(image), Some(OsStr::new("/")), Some(executable)),
            None
        );
        assert_eq!(
            appimage_of(Some(image), Some(OsStr::new("")), Some(executable)),
            None
        );
    }

    #[test]
    fn an_inherited_appimage_variable_never_names_another_programs_image() {
        // Started from a terminal inside an editor's AppImage: both variables
        // are the editor's.
        let editor = OsStr::new("/home/p/Apps/Editor.AppImage");
        let editor_mount = OsStr::new("/tmp/.mount_EditorX1");
        for executable in [
            // This client as its own AppImage would have had both variables
            // reset by its runtime, so this pairing means it is not one.
            "/tmp/.mount_FAForeY2/usr/bin/faf-client",
            // A .deb or .rpm install.
            "/usr/bin/faf-client",
        ] {
            assert_eq!(
                appimage_of(
                    Some(editor),
                    Some(editor_mount),
                    Some(Path::new(executable))
                ),
                None,
                "{executable}"
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_appimage_update_replaces_the_installed_file_atomically() {
        use std::os::unix::fs::PermissionsExt as _;

        let download_dir = tempfile::tempdir().expect("download directory");
        let install_dir = tempfile::tempdir().expect("install directory");
        let downloaded = download_dir.path().join("faf-client-2.0.0.AppImage");
        let installed = install_dir.path().join("FAForever.AppImage");
        std::fs::write(&downloaded, b"new appimage").expect("downloaded image");
        std::fs::write(&installed, b"old appimage").expect("installed image");

        let ready = ReadyInstaller {
            path: downloaded,
            digest: sha256_of(b"new appimage"),
        };
        std::fs::write(&ready.path, b"bad appimage").unwrap();
        assert!(replace_appimage(&ready, &installed).is_err());
        assert_eq!(std::fs::read(&installed).unwrap(), b"old appimage");
        std::fs::write(&ready.path, b"new appimage").unwrap();
        replace_appimage(&ready, &installed).expect("replace the image");

        assert_eq!(std::fs::read(&installed).unwrap(), b"new appimage");
        assert_eq!(
            std::fs::metadata(&installed).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_failed_appimage_copy_leaves_the_installed_file_untouched() {
        let directory = tempfile::tempdir().expect("install directory");
        let downloaded = directory.path().join("missing.AppImage");
        let installed = directory.path().join("FAForever.AppImage");
        std::fs::write(&installed, b"old appimage").expect("installed image");

        let ready = ReadyInstaller {
            path: downloaded,
            digest: sha256_of(b"new appimage"),
        };
        assert!(replace_appimage(&ready, &installed).is_err());
        assert_eq!(std::fs::read(&installed).unwrap(), b"old appimage");
    }

    #[tokio::test]
    async fn the_fake_reports_no_update_and_refuses_to_install() {
        let fake = FakeClientUpdates;
        assert_eq!(fake.latest(ReleaseChannel::Stable).await, Ok(None));
        assert!(fake.install("whatever".into()).await.is_err());
        assert!(fake.release_notes().await.is_err(), "no invented notes");
        assert_eq!(fake.cached_release_notes(), None);
    }
}
