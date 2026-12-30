//! FAF's Go ICE adapter, `faf-pioneer`, fetched from FAForever's releases
//! instead of being bundled with the client. How, and what is trusted, is in
//! [`ice_release`](super::ice_release).
//!
//! The newest one matters more here than for the Java adapter: 0.3.0 replaced
//! how two of them connect (plain ICE for WebRTC), so a pinned copy can end up
//! unable to reach the players who have a newer one.
//!
//! Every release so far is marked as a pre-release, which GitHub's "latest"
//! leaves out, so the highest plain version number is taken instead.
//!
//! `FAF_ICE_ADAPTER_PATH` names an executable of one's own, and then nothing is
//! fetched. A copy an older installer left beside the client is ignored.

use std::path::PathBuf;

use super::ice_release::{AdapterSource, Channel};

pub(super) static ADAPTER: AdapterSource = AdapterSource {
    label: "Go ICE adapter",
    repository: "faf-pioneer",
    channel: Channel::Numbered,
    override_env: "FAF_ICE_ADAPTER_PATH",
    folder: "pioneer_adapter",
    prefix: "faf-pioneer-",
    suffix: if cfg!(windows) { ".exe" } else { "" },
    assets,
    looks_right: is_executable,
    executable: true,
    looking: tokio::sync::Mutex::const_new(None),
};

fn assets(tag: &str) -> Vec<String> {
    vec![if cfg!(windows) {
        format!("faf-pioneer-{tag}-windows-amd64.exe")
    } else if cfg!(target_os = "macos") {
        format!("faf-pioneer-{tag}-darwin-amd64")
    } else {
        format!("faf-pioneer-{tag}-linux-amd64")
    }]
}

/// How this platform's executables start.
fn is_executable(head: &[u8]) -> bool {
    if cfg!(windows) {
        head.starts_with(b"MZ")
    } else if cfg!(target_os = "macos") {
        // 64-bit Mach-O, as Go writes it for Intel.
        head.starts_with(&[0xCF, 0xFA, 0xED, 0xFE])
    } else {
        head.starts_with(b"\x7FELF")
    }
}

/// The executable a game would start on now, without asking the network.
pub fn current_executable() -> Option<PathBuf> {
    ADAPTER.current()
}

/// The executable the next game starts on, downloaded first if there is none.
pub async fn executable_for_launch() -> Result<PathBuf, String> {
    ADAPTER.for_launch().await
}
