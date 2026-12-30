//! FAF's ICE adapters, fetched from FAForever's releases instead of being
//! bundled with the client: what the Java adapter
//! ([`ice_java_release`](super::ice_java_release)) and Pioneer
//! ([`ice_pioneer_release`](super::ice_pioneer_release)) have in common.
//!
//! A bundled adapter goes stale with every adapter release until the next
//! client release; a downloaded one follows FAF.
//!
//! What is trusted, and why:
//!
//! - The version comes from GitHub's API for FAForever's own repository, over
//!   HTTPS.
//! - The download address is built here from that release's tag and a fixed
//!   asset name, never taken from the API's answer, so nothing the answer says
//!   can point the download anywhere but FAForever's repository; it goes
//!   through [`https_only_download_client`](super::http::https_only_download_client),
//!   which refuses any redirect that leaves HTTPS.
//! - The bytes must match the SHA-256 GitHub publishes for the asset (its
//!   `digest` field). A release without one is not used.
//! - The file is written beside its final name and renamed into place only once
//!   it is complete and verified, so an adapter on disk is always a whole,
//!   checked one. A leftover `.partial` is swept at startup
//!   (`interrupted_work`).
//!
//! Offline, or with GitHub slow, blocked or rate limited, a game starts on the
//! adapter downloaded last. Only a machine that has never downloaded one waits
//! for the download, and not for long: see [`FIRST_DOWNLOAD_WAIT`].

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Deserialize;

/// Beside the adapters: the tag of the release called the newest when GitHub
/// was last asked, so a release FAF withdraws in favour of an older one is
/// followed back.
const CURRENT_FILE: &str = "current.txt";
/// How long asking GitHub for the newest release may take. Exceeds
/// `DOWNLOAD_CONNECT_TIMEOUT` (15 s) so a slow cold DNS lookup for
/// `api.github.com` can complete before the lookup gives up.
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(20);
/// How long the answer is good for. The client asks at startup, and again at
/// a game start once this has passed, so a client left open for days still
/// picks up a new adapter, without asking GitHub for every game: unsigned
/// requests to its API are limited to sixty an hour for the whole address.
const RECHECK_AFTER: Duration = Duration::from_secs(60 * 60);
/// How long a game start waits for the download when there is no adapter on
/// disk at all. Either is under 20 MB, a few seconds on most lines; the
/// download goes on in the background past this, so the next attempt finds it.
const FIRST_DOWNLOAD_WAIT: Duration = Duration::from_secs(60);
/// The largest adapter so far was 64 MB (the Java one's per-platform jars
/// before 3.4.2). Anything past this is not an adapter.
const MAX_BYTES: u64 = 128 * 1024 * 1024;

/// Which of a repository's releases is the one to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Channel {
    /// What GitHub calls the latest, which leaves out drafts and pre-releases.
    Stable,
    /// The highest version with a plain number, pre-release or not, for an
    /// adapter FAF has only ever published as pre-releases. Release candidates
    /// (`0.3.0-RC2`) stay out, and so does a release still without its files.
    Numbered,
}

/// One adapter: where FAF publishes it and how it is kept on disk.
pub(super) struct AdapterSource {
    /// How messages and the log name it: "the {label} could not be ...".
    pub label: &'static str,
    /// The repository under `github.com/FAForever`.
    pub repository: &'static str,
    pub channel: Channel,
    /// Names an adapter of one's own; nothing is fetched then.
    pub override_env: &'static str,
    /// Its folder in the client's data folder.
    pub folder: &'static str,
    /// A kept file is called `<prefix><tag><suffix>`.
    pub prefix: &'static str,
    pub suffix: &'static str,
    /// The release assets that will do for a tag, best first.
    pub assets: fn(&str) -> Vec<String>,
    /// Whether a file that starts like this is this kind of file. Not a check
    /// of what it is, which the digest answers, but of having been handed one
    /// at all.
    pub looks_right: fn(&[u8]) -> bool,
    /// Whether the file is run itself, and needs that permission.
    pub executable: bool,
    /// One look at a time: two would write the same `.partial`. Holds when the
    /// last look started, whatever it found.
    pub looking: tokio::sync::Mutex<Option<Instant>>,
}

static ADAPTERS: [&AdapterSource; 2] = [
    &super::ice_java_release::ADAPTER,
    &super::ice_pioneer_release::ADAPTER,
];

/// Look for newer adapters in the background. Called once at startup, so the
/// first game rarely waits for anything.
pub fn prefetch_ice_adapters() {
    for adapter in ADAPTERS {
        adapter.prefetch();
    }
}

/// The folders adapters are downloaded into, for the startup sweep.
pub(super) fn dirs() -> Vec<PathBuf> {
    ADAPTERS
        .iter()
        .filter_map(|adapter| adapter.dir())
        .collect()
}

/// Whether `name` is an adapter download left unfinished, for the startup
/// sweep.
pub(super) fn is_partial_download(name: &str) -> bool {
    ADAPTERS
        .iter()
        .any(|adapter| adapter.is_partial_download(name))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Need {
    /// Ask GitHub unless it was asked within [`RECHECK_AFTER`].
    Recheck,
    /// Any verified adapter will do; ask GitHub only when there is none.
    Any,
}

impl AdapterSource {
    /// Where the downloaded adapter is kept: a folder of its own in the
    /// client's data folder.
    pub fn dir(&self) -> Option<PathBuf> {
        crate::infra::project_dirs().map(|dirs| dirs.data_dir().join(self.folder))
    }

    /// The adapter a game would start on now, without asking the network: the
    /// override, or the one downloaded last. `None` before the first download.
    pub fn current(&self) -> Option<PathBuf> {
        self.override_path()
            .or_else(|| self.installed_in(&self.dir()?))
    }

    /// Look for a newer adapter in the background, unless one of one's own is
    /// set.
    pub fn prefetch(&'static self) {
        if self.override_path().is_some() {
            return;
        }
        if let Some(dir) = self.dir() {
            self.recheck_behind(dir);
        }
    }

    fn recheck_behind(&'static self, dir: PathBuf) {
        tokio::spawn(async move {
            if let Err(reason) = self.refresh(&dir, Need::Recheck).await {
                tracing::warn!(%reason, "could not look for a newer {}", self.label);
            }
        });
    }

    /// The adapter the next game starts on.
    ///
    /// Never waits on the network when there is one on disk: that one is used,
    /// and the newest release is looked for behind it when the last look is
    /// old, for the game after. With none on disk this waits for the download,
    /// up to [`FIRST_DOWNLOAD_WAIT`].
    pub async fn for_launch(&'static self) -> Result<PathBuf, String> {
        if let Some(path) = self.override_path() {
            return Ok(path);
        }
        let dir = self
            .dir()
            .ok_or("the client has no data folder to keep the ICE adapter in")?;
        if let Some(adapter) = self.installed_in(&dir) {
            self.recheck_behind(dir);
            return Ok(adapter);
        }

        tracing::info!(
            "no {} downloaded yet; fetching the newest release",
            self.label
        );
        // A task of its own, so that a wait that runs out does not take the
        // download with it: the next game start finds the adapter.
        let fetch = tokio::spawn(async move { self.refresh(&dir, Need::Any).await });
        match tokio::time::timeout(FIRST_DOWNLOAD_WAIT, fetch).await {
            Ok(Ok(Ok(adapter))) => Ok(adapter),
            Ok(Ok(Err(reason))) => Err(format!(
                "the {} could not be downloaded ({reason})",
                self.label
            )),
            Ok(Err(_)) => Err(format!("the {} download stopped unexpectedly", self.label)),
            Err(_) => Err(format!(
                "the {} is still downloading after {} seconds; try again in a moment",
                self.label,
                FIRST_DOWNLOAD_WAIT.as_secs()
            )),
        }
    }

    fn override_path(&self) -> Option<PathBuf> {
        std::env::var(self.override_env)
            .ok()
            .filter(|path| !path.trim().is_empty())
            .map(PathBuf::from)
    }

    /// Ask GitHub for the newest release, download it if it is not on disk yet,
    /// and return its file. Returns the one on disk instead when `need` says
    /// the network is not wanted.
    async fn refresh(&self, dir: &Path, need: Need) -> Result<PathBuf, String> {
        let mut last_look = self.looking.lock().await;
        let on_disk = self.installed_in(dir);
        match (need, &on_disk) {
            // Whoever held the lock may have just downloaded one.
            (Need::Any, Some(adapter)) => return Ok(adapter.clone()),
            (Need::Recheck, Some(adapter))
                if last_look.is_some_and(|at| at.elapsed() < RECHECK_AFTER) =>
            {
                return Ok(adapter.clone());
            }
            _ => {}
        }
        // Before the look, so that a failing one is not retried for every game.
        *last_look = Some(Instant::now());

        let http = crate::infra::http::https_only_download_client();
        let pick = tokio::time::timeout(LOOKUP_TIMEOUT, self.newest(&http))
            .await
            .map_err(|_| "GitHub did not answer in time".to_string())??;
        let target = dir.join(self.file_name(&pick.tag));
        if !target.is_file() {
            self.download(&http, &pick, dir, &target).await?;
            tracing::info!(version = %pick.tag, "downloaded the {}", self.label);
        }
        // Only a preference between adapters that are all verified: a failure
        // to record it costs nothing but which of them the next game picks.
        if let Err(error) = std::fs::write(dir.join(CURRENT_FILE), &pick.tag) {
            tracing::warn!(%error, "could not record the version of the {}", self.label);
        }
        self.prune(dir, &target);
        Ok(target)
    }

    async fn newest(&self, http: &reqwest::Client) -> Result<Pick, String> {
        let releases = format!(
            "https://api.github.com/repos/FAForever/{}/releases",
            self.repository
        );
        match self.channel {
            Channel::Stable => {
                let release: Release = ask(http, &format!("{releases}/latest")).await?;
                self.pick_asset(&release)
            }
            Channel::Numbered => {
                let listed: Vec<Release> = ask(http, &format!("{releases}?per_page=30")).await?;
                self.pick_numbered(&listed)
            }
        }
    }

    /// Stream the asset to `<target>.partial`, hashing it on the way, and rename
    /// it into place only when it is whole and matches the published digest.
    async fn download(
        &self,
        http: &reqwest::Client,
        pick: &Pick,
        dir: &Path,
        target: &Path,
    ) -> Result<(), String> {
        let response = http
            .get(&pick.url)
            .send()
            .await
            .map_err(|error| {
                format!(
                    "could not download the adapter: {}",
                    crate::infra::http::describe_transport_error(&error)
                )
            })?
            .error_for_status()
            .map_err(|error| format!("the adapter download answered {error}"))?;
        if response
            .content_length()
            .is_some_and(|size| size > MAX_BYTES)
        {
            return Err("the adapter download is larger than an adapter can be".into());
        }

        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|error| format!("could not create {}: {error}", dir.display()))?;
        let partial = partial_path(target);
        let mut file = tokio::fs::File::create(&partial)
            .await
            .map_err(|error| format!("could not write the adapter: {error}"))?;

        let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
        let mut received = 0u64;
        let mut head = Vec::with_capacity(4);
        let mut stream = response.bytes_stream();
        use futures_util::StreamExt as _;
        use tokio::io::AsyncWriteExt as _;
        let written: Result<(), String> = async {
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|error| {
                    format!(
                        "the adapter download failed: {}",
                        crate::infra::http::describe_transport_error(&error)
                    )
                })?;
                received = received
                    .checked_add(chunk.len() as u64)
                    .filter(|total| *total <= MAX_BYTES)
                    .ok_or("the adapter download is larger than an adapter can be")?;
                if head.len() < 4 {
                    let wanted = (4 - head.len()).min(chunk.len());
                    head.extend_from_slice(&chunk[..wanted]);
                }
                sha2::Digest::update(&mut hasher, &chunk);
                file.write_all(&chunk)
                    .await
                    .map_err(|error| format!("could not write the adapter: {error}"))?;
            }
            file.flush()
                .await
                .map_err(|error| format!("could not finish writing the adapter: {error}"))
        }
        .await;
        drop(file);

        let digest: [u8; 32] = sha2::Digest::finalize(hasher).into();
        let verdict = written.and_then(|()| {
            if digest != pick.sha256 {
                Err(
                    "the downloaded adapter does not match the checksum published with the release"
                        .into(),
                )
            } else if !(self.looks_right)(&head) {
                Err("the adapter download is not the kind of file expected".into())
            } else {
                Ok(())
            }
        });
        if let Err(reason) = verdict {
            // Never renamed into place, so it can neither run nor be reused.
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(reason);
        }
        if self.executable {
            if let Err(error) = allow_running(&partial) {
                let _ = tokio::fs::remove_file(&partial).await;
                return Err(format!("could not make the adapter executable: {error}"));
            }
        }
        if let Err(error) = tokio::fs::rename(&partial, target).await {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(format!("could not install the adapter: {error}"));
        }
        Ok(())
    }

    /// Remove every other downloaded adapter. Best effort: Windows keeps a file a
    /// running adapter has open, and that one goes on a later look instead.
    fn prune(&self, dir: &Path, keep: &Path) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let is_adapter = entry
                .file_name()
                .to_str()
                .and_then(|name| self.tag_of(name))
                .is_some();
            if is_adapter && path != keep && entry.file_type().is_ok_and(|kind| kind.is_file()) {
                let _ = std::fs::remove_file(&path);
            }
        }
    }

    /// The adapter the next game should start on: the release recorded as the newest,
    /// if it is on disk, and otherwise the highest version there is.
    fn installed_in(&self, dir: &Path) -> Option<PathBuf> {
        let recorded = std::fs::read_to_string(dir.join(CURRENT_FILE)).unwrap_or_default();
        let recorded = recorded.trim();
        if is_plain_tag(recorded) {
            let adapter = dir.join(self.file_name(recorded));
            if adapter.is_file() {
                return Some(adapter);
            }
        }
        let entries = std::fs::read_dir(dir).ok()?;
        entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .filter_map(|entry| {
                let name = entry.file_name().to_str()?.to_owned();
                let tag = self.tag_of(&name)?.to_owned();
                Some((version_key(&tag), tag, entry.path()))
            })
            .max_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)))
            .map(|(_, _, path)| path)
    }

    /// The name a release's adapter is kept under. The tag is the version, as
    /// the release names its assets: `3.4.2`, or `v3.4.0` for that one release.
    fn file_name(&self, tag: &str) -> String {
        format!("{}{tag}{}", self.prefix, self.suffix)
    }

    /// The tag in a name [`Self::file_name`] made, or `None` for any other file.
    fn tag_of<'a>(&self, name: &'a str) -> Option<&'a str> {
        name.strip_prefix(self.prefix)
            .and_then(|rest| rest.strip_suffix(self.suffix))
            // A suffix can be empty, and then an unfinished download would pass.
            .filter(|tag| is_plain_tag(tag) && !tag.ends_with(PARTIAL_SUFFIX))
    }

    /// Whether `name` is a download [`Self::download`] left unfinished, for the
    /// startup sweep.
    pub fn is_partial_download(&self, name: &str) -> bool {
        name.strip_suffix(PARTIAL_SUFFIX)
            .and_then(|name| self.tag_of(name))
            .is_some()
    }

    /// The highest plainly numbered release that has this platform's file.
    fn pick_numbered(&self, releases: &[Release]) -> Result<Pick, String> {
        releases
            .iter()
            .filter(|release| is_numbered(&release.tag_name))
            .filter_map(|release| self.pick_asset(release).ok())
            .max_by_key(|pick| version_key(&pick.tag))
            .ok_or_else(|| "no release has an adapter this client runs".to_string())
    }

    /// This platform's file in a release, and what it must hash to.
    fn pick_asset(&self, release: &Release) -> Result<Pick, String> {
        let tag = &release.tag_name;
        if !is_plain_tag(tag) {
            return Err(format!(
                "the adapter's newest release has a tag this client does not accept: {tag:?}"
            ));
        }
        let asset = (self.assets)(tag)
            .iter()
            .find_map(|name| release.assets.iter().find(|asset| &asset.name == name))
            .ok_or_else(|| {
                format!("the adapter's newest release, {tag}, has no file this client runs")
            })?;
        let sha256 = asset
            .digest
            .as_deref()
            .and_then(crate::infra::client_update::sha256_digest)
            .ok_or_else(|| {
                format!("the adapter's newest release, {tag}, publishes no checksum for its file")
            })?;
        Ok(Pick {
            tag: tag.clone(),
            url: format!(
                "https://github.com/FAForever/{}/releases/download/{tag}/{}",
                self.repository, asset.name
            ),
            sha256,
        })
    }
}

#[cfg(unix)]
fn allow_running(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

/// Windows goes by the name, not by a permission.
#[cfg(not(unix))]
fn allow_running(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

async fn ask<T: serde::de::DeserializeOwned>(
    http: &reqwest::Client,
    url: &str,
) -> Result<T, String> {
    http.get(url)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|error| {
            format!(
                "could not reach the adapter's releases: {}",
                crate::infra::http::describe_transport_error(&error)
            )
        })?
        .error_for_status()
        .map_err(|error| format!("the adapter's releases answered {error}"))?
        .json()
        .await
        .map_err(|error| format!("could not read the adapter's newest release: {error}"))
}

const PARTIAL_SUFFIX: &str = ".partial";

/// The temporary file an adapter is written to before it is renamed into place.
fn partial_path(target: &Path) -> PathBuf {
    let mut name = target.as_os_str().to_owned();
    name.push(PARTIAL_SUFFIX);
    PathBuf::from(name)
}

/// The numbers in a tag, for ordering: `v3.4.0` and `3.4.0` are equal, and
/// `3.10.0` is after `3.9.0`. Whatever follows the numbers is left to the
/// tie-break.
fn version_key(tag: &str) -> Vec<u64> {
    tag.trim_start_matches(['v', 'V'])
        .split(['.', '-'])
        .map_while(|part| part.parse().ok())
        .collect()
}

/// `0.3.1`, and not `0.3.0-RC2`.
fn is_numbered(tag: &str) -> bool {
    tag.trim_start_matches(['v', 'V'])
        .split('.')
        .all(|part| part.parse::<u64>().is_ok())
}

/// A tag that can only ever be one path segment: `3.4.2`, never `../x`.
fn is_plain_tag(tag: &str) -> bool {
    crate::infra::fa_debugger::is_plain_tag(tag)
}

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    #[serde(default)]
    digest: Option<String>,
}

/// What to download, and what it must hash to.
#[derive(Debug, PartialEq, Eq)]
struct Pick {
    tag: String,
    url: String,
    sha256: [u8; 32],
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::ice_java_release::ADAPTER as JAVA;
    use crate::infra::ice_pioneer_release::ADAPTER as PIONEER;

    const HEX: &str = "b54b8b6fe798830ef39eb6c385eab6f430cfda0321a75412c4bf1eadfc88b19c";

    fn release(tag: &str, assets: &[(&str, Option<&str>)]) -> Release {
        Release {
            tag_name: tag.into(),
            assets: assets
                .iter()
                .map(|(name, digest)| Asset {
                    name: (*name).into(),
                    digest: digest.map(str::to_owned),
                })
                .collect(),
        }
    }

    #[test]
    fn the_plain_jar_is_taken_from_faforevers_repository_with_its_checksum() {
        let digest = format!("sha256:{HEX}");
        let pick = JAVA
            .pick_asset(&release(
                "3.4.2",
                &[
                    ("faf-ice-adapter-3.4.2-linux.jar", Some(&digest)),
                    ("faf-ice-adapter-3.4.2-nojfx.jar", Some(&digest)),
                    ("faf-ice-adapter-3.4.2.jar", Some(&digest)),
                ],
            ))
            .expect("a jar");
        assert_eq!(
            pick.url,
            "https://github.com/FAForever/java-ice-adapter/releases/download/3.4.2/faf-ice-adapter-3.4.2.jar"
        );
        assert_eq!(
            Some(pick.sha256),
            crate::infra::client_update::sha256_digest(&digest)
        );
    }

    #[test]
    fn the_nojfx_jar_stands_in_for_a_missing_plain_one() {
        let digest = format!("sha256:{HEX}");
        let pick = JAVA
            .pick_asset(&release(
                "3.5.0",
                &[
                    ("faf-ice-adapter-3.5.0-win.jar", Some(&digest)),
                    ("faf-ice-adapter-3.5.0-nojfx.jar", Some(&digest)),
                ],
            ))
            .expect("a jar");
        assert!(pick.url.ends_with("/3.5.0/faf-ice-adapter-3.5.0-nojfx.jar"));
    }

    #[test]
    fn a_release_without_a_runnable_jar_or_a_checksum_is_refused() {
        let digest = format!("sha256:{HEX}");
        assert!(JAVA
            .pick_asset(&release(
                "3.5.0",
                &[("faf-ice-adapter-3.5.0-win.jar", Some(&digest))]
            ))
            .is_err());
        assert!(JAVA
            .pick_asset(&release("3.5.0", &[("faf-ice-adapter-3.5.0.jar", None)]))
            .is_err());
        assert!(JAVA
            .pick_asset(&release(
                "3.5.0",
                &[("faf-ice-adapter-3.5.0.jar", Some("sha512:abc"))]
            ))
            .is_err());
    }

    #[test]
    fn a_tag_that_could_leave_its_path_segment_is_refused() {
        let digest = format!("sha256:{HEX}");
        for tag in ["../3.4.2", "3.4.2/x", "", ".."] {
            let name = format!("faf-ice-adapter-{tag}.jar");
            assert!(
                JAVA.pick_asset(&release(tag, &[(&name, Some(&digest))]))
                    .is_err(),
                "{tag:?}"
            );
        }
    }

    #[test]
    fn the_release_answer_is_read_as_github_sends_it() {
        let release: Release = serde_json::from_str(&format!(
            r#"{{"tag_name":"3.4.2","prerelease":false,"assets":[{{"name":"faf-ice-adapter-3.4.2.jar","size":17201698,"digest":"sha256:{HEX}"}}]}}"#
        ))
        .expect("GitHub's release JSON");
        assert!(JAVA.pick_asset(&release).is_ok());
    }

    #[test]
    fn versions_order_by_their_numbers() {
        assert!(version_key("3.10.0") > version_key("3.9.0"));
        assert_eq!(version_key("v3.4.0"), version_key("3.4.0"));
        assert!(version_key("3.4.2") > version_key("v3.4.0"));
    }

    #[test]
    fn the_recorded_release_wins_over_a_higher_one_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("faf-ice-adapter-3.4.2.jar"), b"PK").unwrap();
        std::fs::write(dir.path().join("faf-ice-adapter-3.4.1.jar"), b"PK").unwrap();
        assert_eq!(
            JAVA.installed_in(dir.path()),
            Some(dir.path().join("faf-ice-adapter-3.4.2.jar"))
        );
        std::fs::write(dir.path().join(CURRENT_FILE), "3.4.1").unwrap();
        assert_eq!(
            JAVA.installed_in(dir.path()),
            Some(dir.path().join("faf-ice-adapter-3.4.1.jar"))
        );
    }

    #[test]
    fn an_unfinished_download_is_never_taken_for_a_jar() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("faf-ice-adapter-3.4.2.jar.partial"), b"PK").unwrap();
        assert_eq!(JAVA.installed_in(dir.path()), None);
        assert!(JAVA.is_partial_download("faf-ice-adapter-3.4.2.jar.partial"));
        assert!(!JAVA.is_partial_download("faf-ice-adapter-3.4.2.jar"));
        assert!(!JAVA.is_partial_download("faf-ice-adapter-../x.jar.partial"));
        assert!(!JAVA.is_partial_download("something-else.partial"));
    }

    #[test]
    fn pruning_keeps_the_new_jar_and_what_is_not_an_adapter() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "faf-ice-adapter-3.4.1.jar",
            "faf-ice-adapter-3.4.2.jar",
            CURRENT_FILE,
            "notes.txt",
        ] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        let keep = dir.path().join("faf-ice-adapter-3.4.2.jar");
        JAVA.prune(dir.path(), &keep);
        assert!(keep.exists());
        assert!(!dir.path().join("faf-ice-adapter-3.4.1.jar").exists());
        assert!(dir.path().join(CURRENT_FILE).exists());
        assert!(dir.path().join("notes.txt").exists());
    }

    fn pioneer_release(tag: &str) -> Release {
        let digest = format!("sha256:{HEX}");
        let names = (PIONEER.assets)(tag);
        let assets: Vec<_> = names
            .iter()
            .map(|name| (name.as_str(), Some(digest.as_str())))
            .collect();
        release(tag, &assets)
    }

    #[test]
    fn pioneer_takes_the_highest_number_and_no_release_candidate() {
        let pick = PIONEER
            .pick_numbered(&[
                pioneer_release("0.4.0-RC1"),
                pioneer_release("0.3.0"),
                pioneer_release("0.3.10"),
                pioneer_release("0.3.9"),
            ])
            .expect("a release");
        assert_eq!(pick.tag, "0.3.10");
        assert!(pick
            .url
            .starts_with("https://github.com/FAForever/faf-pioneer/releases/download/0.3.10/"));
    }

    #[test]
    fn a_pioneer_release_still_without_its_files_is_passed_over() {
        let pick = PIONEER
            .pick_numbered(&[release("0.4.0", &[]), pioneer_release("0.3.1")])
            .expect("the release before");
        assert_eq!(pick.tag, "0.3.1");
        assert!(PIONEER.pick_numbered(&[release("0.4.0", &[])]).is_err());
    }

    #[test]
    fn an_unfinished_pioneer_is_swept_and_never_run() {
        let dir = tempfile::tempdir().unwrap();
        let name = PIONEER.file_name("0.3.1");
        std::fs::write(dir.path().join(format!("{name}.partial")), b"MZ").unwrap();
        assert_eq!(PIONEER.installed_in(dir.path()), None);
        assert!(PIONEER.is_partial_download(&format!("{name}.partial")));
        assert!(!PIONEER.is_partial_download(&name));

        std::fs::write(dir.path().join(&name), b"MZ").unwrap();
        assert_eq!(
            PIONEER.installed_in(dir.path()),
            Some(dir.path().join(name))
        );
    }

    #[test]
    fn a_web_page_counts_as_neither_adapter() {
        assert!((JAVA.looks_right)(b"PK\x03\x04"));
        assert!(!(JAVA.looks_right)(b"PK"));
        for source in [&JAVA, &PIONEER] {
            assert!(!(source.looks_right)(b"<!DO"));
        }
    }
}
