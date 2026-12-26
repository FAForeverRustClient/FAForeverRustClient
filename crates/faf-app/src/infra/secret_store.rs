//! Where a remembered sign-in is kept: the system's keyring, or, where the
//! system has none this client can reach, a file only the client can read.
//!
//! Android is that second case. The `keyring` crate has no store for it and
//! falls back to one in memory, so "Stay signed in" lasted until the app was
//! closed. There the shell names a folder at start-up ([`use_folder`]) that is
//! private to the app and that Android leaves out of backups and transfers to
//! another device.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Keep secrets in files under `folder` instead of the keyring from now on.
/// Set once at start-up, by the Android shell; a later call is ignored.
pub fn use_folder(folder: PathBuf) {
    let _ = FOLDER.set(folder);
}

/// The secret `name` of `service`, if one is kept.
pub(crate) fn read(service: &str, name: &str) -> Option<String> {
    match FOLDER.get() {
        Some(folder) => read_file(folder, service, name),
        None => keyring::Entry::new(service, name)
            .ok()
            .and_then(|entry| entry.get_password().ok()),
    }
    .filter(|secret| !secret.is_empty())
}

/// Keep `secret`. Best effort, as a failure must not block a sign-in that
/// otherwise worked: it costs signing in again after the next start.
pub(crate) fn write(service: &str, name: &str, secret: &str) {
    match FOLDER.get() {
        Some(folder) => {
            if let Err(error) = write_file(folder, service, name, secret) {
                tracing::warn!(%error, "the sign-in could not be remembered");
            }
        }
        None => {
            if let Ok(entry) = keyring::Entry::new(service, name) {
                let _ = entry.set_password(secret);
            }
        }
    }
}

/// Forget the secret, if one is kept.
pub(crate) fn delete(service: &str, name: &str) {
    match FOLDER.get() {
        Some(folder) => {
            if let Err(error) = delete_file(folder, service, name) {
                tracing::warn!(%error, "the remembered sign-in could not be removed");
            }
        }
        None => {
            if let Ok(entry) = keyring::Entry::new(service, name) {
                let _ = entry.delete_credential();
            }
        }
    }
}

/// One file per secret. Neither part can lead out of the folder.
fn file(folder: &Path, service: &str, name: &str) -> PathBuf {
    let plain = |part: &str| -> String {
        part.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    };
    folder.join(format!("{}.{}.secret", plain(service), plain(name)))
}

fn read_file(folder: &Path, service: &str, name: &str) -> Option<String> {
    std::fs::read_to_string(file(folder, service, name)).ok()
}

/// Replaced in one step, so a crash leaves the old secret or the new one. The
/// file is readable by this user alone: it starts as a temporary file, which is
/// created that way, and the move keeps it.
fn write_file(folder: &Path, service: &str, name: &str, secret: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    super::settings_file::write_atomically(&file(folder, service, name), secret.as_bytes())
}

fn delete_file(folder: &Path, service: &str, name: &str) -> std::io::Result<()> {
    match std::fs::remove_file(file(folder, service, name)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_in_a_file_is_kept_replaced_and_forgotten() {
        let root = tempfile::tempdir().unwrap();
        // Not there yet, as on a fresh install.
        let folder = root.path().join("no_backup");
        assert_eq!(read_file(&folder, "client", "refresh_token"), None);
        write_file(&folder, "client", "refresh_token", "first").unwrap();
        write_file(&folder, "client", "refresh_token", "second").unwrap();
        write_file(&folder, "client-test", "refresh_token", "other").unwrap();
        assert_eq!(
            read_file(&folder, "client", "refresh_token").as_deref(),
            Some("second")
        );
        delete_file(&folder, "client", "refresh_token").unwrap();
        delete_file(&folder, "client", "refresh_token").unwrap();
        assert_eq!(read_file(&folder, "client", "refresh_token"), None);
        assert_eq!(
            read_file(&folder, "client-test", "refresh_token").as_deref(),
            Some("other")
        );
    }

    #[test]
    fn a_name_cannot_lead_out_of_the_folder() {
        let folder = Path::new("secrets");
        let path = file(folder, "../../etc", "a/b\\c");
        assert_eq!(path.parent(), Some(folder));
    }

    #[cfg(unix)]
    #[test]
    fn only_the_client_s_own_user_can_read_the_file() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = tempfile::tempdir().unwrap();
        write_file(folder.path(), "client", "refresh_token", "secret").unwrap();
        let mode = std::fs::metadata(file(folder.path(), "client", "refresh_token"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
    }
}
