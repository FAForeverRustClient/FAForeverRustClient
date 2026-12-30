//! The official Java ICE adapter, fetched from FAForever's releases instead of
//! being bundled with the client. How, and what is trusted, is in
//! [`ice_release`](super::ice_release).
//!
//! The Java client does the same (`IceService.getNewestIceAdapter`): it asks
//! GitHub for the newest release of `FAForever/java-ice-adapter`, downloads
//! that release's jar once, and falls back to the newest jar it already has
//! when GitHub cannot be reached.
//!
//! `FAF_ICE_ADAPTER_JAR` still names a jar of one's own, and then nothing is
//! fetched.

use std::path::PathBuf;

use super::ice_release::{AdapterSource, Channel};

pub(super) static ADAPTER: AdapterSource = AdapterSource {
    label: "Java ICE adapter",
    repository: "java-ice-adapter",
    channel: Channel::Stable,
    override_env: "FAF_ICE_ADAPTER_JAR",
    // As the Java client calls it.
    folder: "ice_adapter",
    prefix: "faf-ice-adapter-",
    suffix: ".jar",
    assets,
    // Every jar is a zip archive, and every zip archive starts this way.
    looks_right: |head| head.starts_with(b"PK\x03\x04"),
    executable: false,
    looking: tokio::sync::Mutex::const_new(None),
};

/// The release's platform-independent jar. Since 3.4.2 that is
/// `faf-ice-adapter-<tag>.jar`; `-nojfx` is the name the Java client asks
/// for, the same bytes since 3.4.2, and taken when the plain one is missing.
/// The per-platform `-win` and `-linux` jars bundle JavaFX for windows the
/// adapter no longer has, and are never taken.
fn assets(tag: &str) -> Vec<String> {
    vec![
        format!("faf-ice-adapter-{tag}.jar"),
        format!("faf-ice-adapter-{tag}-nojfx.jar"),
    ]
}

/// The jar a game would start on now, without asking the network.
pub fn current_jar() -> Option<PathBuf> {
    ADAPTER.current()
}

/// The jar the next game starts on, downloaded first if there is none.
pub async fn jar_for_launch() -> Result<PathBuf, String> {
    ADAPTER.for_launch().await
}
