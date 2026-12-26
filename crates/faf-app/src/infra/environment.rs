//! Which FAF deployment this run of the client talks to (issue 863): the live
//! one, FAF's test cluster, or a stack on this computer.
//!
//! All three serve the same names under a domain of their own (`baseDomain`
//! in FAForever/gitops-stack), so an environment is that domain, and for the
//! local stack plain HTTP, which is what it serves without a certificate of
//! its own. The addresses are the ones the Java client offers
//! (`content.faforever.com/dfc-config.json`). Every built-in `*.faforever.com` default passes through
//! [`address`] in [`env_or`](super::env_or). A `FAF_*` variable naming an
//! address still wins, which is how one service of a stack is replaced.
//!
//! Fixed once at startup, before the ports read their addresses. Switching
//! writes the choice to a file of its own and takes a restart. It is not in
//! the settings file because that one is saved from memory while the client
//! runs, and is not where a restart could rely on finding it.
//!
//! What belongs to one deployment is kept apart from the others': the
//! remembered sign-in ([`keyring_service`]) and the cache ([`cache_root`]).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub use faf_domain::state::FafEnvironment;

/// Decides the environment over the choice made on the sign-in screen.
const OVERRIDE_ENV: &str = "FAF_ENVIRONMENT";

const LIVE_DOMAIN: &str = "faforever.com";

static ACTIVE: OnceLock<FafEnvironment> = OnceLock::new();

/// Fix the environment of this run. Call it before
/// [`ports_from_env`](super::ports_from_env); later calls change nothing.
pub fn load() -> FafEnvironment {
    *ACTIVE.get_or_init(|| {
        let saved = choice_path().and_then(|path| std::fs::read_to_string(path).ok());
        resolve(override_value().as_deref(), saved.as_deref())
    })
}

/// The environment of this run; the live one until [`load`] was called.
pub fn active() -> FafEnvironment {
    ACTIVE.get().copied().unwrap_or_default()
}

/// Remember `environment` for the next start.
pub fn choose(environment: FafEnvironment) -> Result<(), String> {
    if override_value().is_some() {
        return Err(format!(
            "{OVERRIDE_ENV} is set and decides the environment. Unset it to choose here."
        ));
    }
    let path = choice_path().ok_or("could not resolve the settings directory")?;
    save(&path, environment)
}

fn save(path: &Path, environment: FafEnvironment) -> Result<(), String> {
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(path, code(environment)));
    written.map_err(|error| format!("could not save the environment: {error}"))
}

/// A built-in address, as the active environment names it.
pub(crate) fn address(default: String) -> String {
    address_in(active(), default)
}

/// The keyring service of the active environment's sign-in. The live one keeps
/// the name it always had.
pub(crate) fn keyring_service() -> String {
    match active() {
        FafEnvironment::Production => super::APP_SLUG.into(),
        other => format!("{}-{}", super::APP_SLUG, code(other)),
    }
}

/// The active environment's part of the cache in `root`. The live one keeps
/// the root itself.
pub(crate) fn cache_root(root: &Path) -> PathBuf {
    cache_root_in(active(), root)
}

fn cache_root_in(environment: FafEnvironment, root: &Path) -> PathBuf {
    match environment {
        FafEnvironment::Production => root.to_path_buf(),
        other => root.join("environments").join(code(other)),
    }
}

fn address_in(environment: FafEnvironment, default: String) -> String {
    let domain = match environment {
        FafEnvironment::Production => return default,
        FafEnvironment::Test => "faforever.xyz",
        FafEnvironment::Local => "faforever.localhost",
    };
    let host_start = default.find("://").map_or(0, |at| at + 3);
    let host_end = default[host_start..]
        .find(['/', ':', '?', '#'])
        .map_or(default.len(), |at| host_start + at);
    match default[host_start..host_end].strip_suffix(LIVE_DOMAIN) {
        Some(service) if service.is_empty() || service.ends_with('.') => {
            let scheme = match (environment, &default[..host_start]) {
                (FafEnvironment::Local, "https://") => "http://",
                (FafEnvironment::Local, "wss://") => "ws://",
                (_, scheme) => scheme,
            };
            format!("{scheme}{service}{domain}{}", &default[host_end..])
        }
        _ => default,
    }
}

/// The port chat listens on where no variable names one.
pub(crate) fn chat_port() -> u16 {
    chat_port_in(active())
}

fn chat_port_in(environment: FafEnvironment) -> u16 {
    match environment {
        FafEnvironment::Local => 80,
        _ => 443,
    }
}

/// Where chat connects. Plaintext only to the local stack and only on this
/// machine: the connection carries a token.
pub(crate) fn chat_url(host: &str, port: u16) -> String {
    chat_url_in(active(), host, port)
}

fn chat_url_in(environment: FafEnvironment, host: &str, port: u16) -> String {
    let plain = format!("ws://{host}:{port}");
    let on_this_machine = url::Url::parse(&plain).is_ok_and(|url| super::is_loopback(&url));
    if environment == FafEnvironment::Local && on_this_machine {
        plain
    } else {
        format!("wss://{host}:{port}")
    }
}

fn code(environment: FafEnvironment) -> &'static str {
    match environment {
        FafEnvironment::Production => "production",
        FafEnvironment::Test => "test",
        FafEnvironment::Local => "local",
    }
}

fn from_code(value: &str) -> Option<FafEnvironment> {
    [
        FafEnvironment::Production,
        FafEnvironment::Test,
        FafEnvironment::Local,
    ]
    .into_iter()
    .find(|environment| code(*environment).eq_ignore_ascii_case(value.trim()))
}

/// The variable wins over the saved choice. A value that names nothing is
/// ignored, so a typo ends at the live servers rather than nowhere.
fn resolve(variable: Option<&str>, saved: Option<&str>) -> FafEnvironment {
    if let Some(value) = variable {
        if let Some(environment) = from_code(value) {
            return environment;
        }
        tracing::warn!(value, "{OVERRIDE_ENV} names no known environment");
    }
    saved.and_then(from_code).unwrap_or_default()
}

fn override_value() -> Option<String> {
    std::env::var(OVERRIDE_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

fn choice_path() -> Option<PathBuf> {
    super::project_dirs().map(|dirs| dirs.config_dir().join("environment"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_built_in_address_moves_to_the_environments_domain() {
        let test = |address: &str| address_in(FafEnvironment::Test, address.into());
        assert_eq!(
            test("https://api.faforever.com"),
            "https://api.faforever.xyz"
        );
        assert_eq!(test("chat.faforever.com"), "chat.faforever.xyz");
        assert_eq!(
            test("wss://webclient.faforever.com/api/link"),
            "wss://webclient.faforever.xyz/api/link"
        );
    }

    /// The region works on what the environment chose, so FAF's test cluster
    /// is reached through its own second set of names.
    #[test]
    fn the_region_applies_to_the_environments_address() {
        use crate::infra::region::Region;
        let reached = |environment| {
            let address = address_in(environment, "https://api.faforever.com/data".into());
            Region::Russia.localize(&address).into_owned()
        };
        for (environment, address) in [
            (
                FafEnvironment::Production,
                "https://api.ru.faforever.com/data",
            ),
            (FafEnvironment::Test, "https://api.ru.faforever.xyz/data"),
            // A stack on this computer needs no way around.
            (FafEnvironment::Local, "http://api.faforever.localhost/data"),
        ] {
            assert_eq!(reached(environment), address);
        }
    }

    /// `endpoints` in the Java client's `dfc-config.json`, as of December 2026.
    #[test]
    fn the_environments_are_the_java_clients() {
        for (environment, scheme, domain, chat) in [
            (
                FafEnvironment::Production,
                "https",
                "faforever.com",
                "wss://chat.faforever.com:443",
            ),
            (
                FafEnvironment::Test,
                "https",
                "faforever.xyz",
                "wss://chat.faforever.xyz:443",
            ),
            (
                FafEnvironment::Local,
                "http",
                "faforever.localhost",
                "ws://chat.faforever.localhost:80",
            ),
        ] {
            for service in ["api", "user", "hydra"] {
                assert_eq!(
                    address_in(environment, format!("https://{service}.faforever.com")),
                    format!("{scheme}://{service}.{domain}")
                );
            }
            let host = address_in(environment, "chat.faforever.com".into());
            assert_eq!(
                chat_url_in(environment, &host, chat_port_in(environment)),
                chat
            );
        }
    }

    #[test]
    fn the_local_stacks_sockets_are_accepted_and_a_remote_one_stays_encrypted() {
        let lobby = "ws://ws.faforever.localhost/?verify=abc";
        assert_eq!(super::super::validated_ws_url(lobby).unwrap(), lobby);
        assert!(super::super::validated_ws_url("ws://ws.faforever.xyz/?verify=abc").is_err());
        assert!(super::super::validated_ws_url("ws://localhost.example.com/").is_err());
        assert_eq!(
            chat_url_in(FafEnvironment::Local, "chat.faforever.xyz", 443),
            "wss://chat.faforever.xyz:443"
        );
    }

    #[test]
    fn nothing_but_fafs_own_hosts_moves() {
        for address in [
            "https://api.github.com",
            "https://example.com/faforever.com",
            "https://notfaforever.com",
            "https://api.faforever.com.example.com",
            "openid offline lobby",
            "443",
            "",
        ] {
            assert_eq!(address_in(FafEnvironment::Test, address.into()), address);
        }
    }

    #[test]
    fn production_changes_no_address_and_no_folder() {
        let address = "https://api.faforever.com";
        assert_eq!(
            address_in(FafEnvironment::Production, address.into()),
            address
        );
        let root = Path::new("cache");
        assert_eq!(cache_root_in(FafEnvironment::Production, root), root);
        assert_ne!(
            cache_root_in(FafEnvironment::Test, root),
            cache_root_in(FafEnvironment::Local, root)
        );
    }

    #[test]
    fn the_variable_wins_and_a_typo_never_does() {
        assert_eq!(resolve(None, None), FafEnvironment::Production);
        assert_eq!(resolve(None, Some("test\n")), FafEnvironment::Test);
        assert_eq!(resolve(Some("Local"), Some("test")), FafEnvironment::Local);
        assert_eq!(resolve(Some("tset"), None), FafEnvironment::Production);
        assert_eq!(resolve(None, Some("garbage")), FafEnvironment::Production);
    }

    #[test]
    fn a_saved_choice_reads_back() {
        let dir = std::env::temp_dir().join(format!("faf-environment-{}", std::process::id()));
        let path = dir.join("environment");
        for environment in [FafEnvironment::Local, FafEnvironment::Production] {
            save(&path, environment).unwrap();
            let saved = std::fs::read_to_string(&path).unwrap();
            assert_eq!(resolve(None, Some(&saved)), environment);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
