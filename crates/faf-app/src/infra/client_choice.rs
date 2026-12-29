//! Which of the two clients of a 1.2.0 or 1.2.1 installation on Windows is
//! used: the native one or the classic (Tauri) one.
//!
//! Later installers carry the native client alone, under the classic one's
//! executable name, and remove the second executable. Nothing here applies to
//! them.
//!
//! Both executables sit in one folder and share its `natives/`. The classic
//! one is what the shortcuts, `faf://` links, replay files and the updater
//! start, so it is the entry: once the player has chosen the native client it
//! passes every start on, arguments included ([`enter_classic`]). A native
//! executable started by itself (pinned to the taskbar) passes on the same way
//! after a switch back ([`enter_native`]).
//!
//! Three things are kept as files, because they are read before either client
//! has loaded its settings:
//!
//! - the choice itself;
//! - one lock per client, held while it runs, so that a start reaches the
//!   client that is up instead of putting a second one beside it;
//! - a marker for a native start that has not drawn its window yet. Still
//!   there after a timeout, it lets the classic launcher offer recovery.
//!   The classic client waits for the native lock before taking over.
//!
//! Nothing here applies unless both executables are present: a Linux package,
//! a phone and a development build carry one client and never ask.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

pub use faf_domain::native::{ClientChoice, ClientKind};

/// The classic client's executable: the binary's name in
/// `src-tauri/Cargo.toml`, which Tauri's installer keeps.
const CLASSIC_EXE: &str = "faforever-rust-client.exe";
/// The native client's, as 1.2.0 and 1.2.1 installed it.
const NATIVE_EXE: &str = "faforever-client-native.exe";

const CHOICE_FILE: &str = "client-choice";
const STARTING_FILE: &str = "native-client-starting";

/// A native start younger than this may simply not be done yet: a second
/// double-click is passed on too rather than taken for a failure.
const STILL_STARTING: Duration = Duration::from_secs(15);

/// This process's lock, held until it exits or [`choose`] gives it up.
static RUNNING: Mutex<Option<File>> = Mutex::new(None);
/// Whether this classic client runs because the native one did not come up.
static NATIVE_FAILED: AtomicBool = AtomicBool::new(false);

/// What a start comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// This process is the client.
    Run,
    /// This process handed off the start or the player cancelled it: exit.
    PassedOn,
}

/// Why the classic launcher is asking the user to retry instead of opening a
/// second core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryReason {
    /// The native client's process is still running, but its startup marker
    /// expired before its window opened.
    Stalled,
    /// The native client is already running, but launching it to hand over
    /// arguments failed transiently.
    PassOnFailed,
}

/// The classic client's start. Call it before anything else that makes this
/// process a client. Only checks handoff; the primary process acquires the
/// running lock via [`claim_running`] after single-instance ownership is won.
pub fn enter_classic(arguments: &[String], retry: impl Fn(RetryReason) -> bool) -> Entry {
    let Some(place) = Place::find(ClientKind::Classic) else {
        return Entry::Run;
    };
    loop {
        let reason = match place.classic_start(SystemTime::now()) {
            ClassicStart::Run => break,
            ClassicStart::ClearStaleAndRun => {
                place.clear_starting();
                break;
            }
            ClassicStart::NativeFailed => {
                place.native_failed();
                break;
            }
            ClassicStart::Launch => {
                place.mark_starting();
                if place.start(ClientKind::Native, arguments) {
                    return Entry::PassedOn;
                }
                place.native_failed();
                break;
            }
            ClassicStart::PassOn => {
                // A second launch cannot attest to the first window being ready.
                if place.start(ClientKind::Native, arguments) {
                    return Entry::PassedOn;
                }
                RetryReason::PassOnFailed
            }
            ClassicStart::Stalled => RetryReason::Stalled,
        };
        // Never start two cores or force a running game to close. On retry
        // recheck both the marker and the lock, retaining the original argv.
        if !retry(reason) {
            return Entry::PassedOn;
        }
    }
    Entry::Run
}

/// The native client's start, as [`enter_classic`]. Only checks handoff; the
/// primary process acquires the running lock and marks startup via
/// [`claim_running`] after single-instance ownership is won.
pub fn enter_native(arguments: &[String]) -> Entry {
    let Some(place) = Place::find(ClientKind::Native) else {
        return Entry::Run;
    };
    match place.native_start(SystemTime::now()) {
        NativeStart::Run => Entry::Run,
        NativeStart::HandOffClassic => {
            let _ = place.start(ClientKind::Classic, arguments);
            Entry::PassedOn
        }
        NativeStart::PreferClassic => {
            if place.start(ClientKind::Classic, arguments) {
                Entry::PassedOn
            } else {
                Entry::Run
            }
        }
    }
}

/// Acquire `current`'s running lock once this process has won single-instance
/// ownership. Also writes the native startup marker so a pinned native start
/// that stalls before opening a window can still be recovered.
pub fn claim_running(current: ClientKind) {
    if let Some(place) = Place::find(current) {
        if place.hold(current) && current == ClientKind::Native {
            place.mark_starting();
        }
    }
}

/// Only the primary native process can confirm that its window opened.
pub fn native_started() {
    if let Some(place) = Place::find(ClientKind::Native) {
        place.clear_starting();
    }
}

/// What the running client, `current`, shows about the choice.
pub fn status(current: ClientKind) -> ClientChoice {
    let place = Place::find(current);
    ClientChoice {
        available: place.is_some(),
        chosen: place.and_then(|place| place.choice()),
        native_failed: NATIVE_FAILED.load(Ordering::SeqCst),
    }
}

/// Whether both clients are installed beside each other.
pub fn is_shared_install(current: ClientKind) -> bool {
    Place::find(current).is_some()
}

/// Remember the player's choice. When it is not `current`, the caller restarts
/// next, and that start is passed on; this process's lock is given up here so
/// the other client does not take it for a running one.
pub fn choose(current: ClientKind, choice: ClientKind) -> Result<(), String> {
    let place = Place::find(current).ok_or("only one client is installed here")?;
    place.save(choice)?;
    place.clear_starting();
    if choice != current {
        *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum ClassicStart {
    Run,
    ClearStaleAndRun,
    Launch,
    PassOn,
    Stalled,
    NativeFailed,
}

#[derive(Debug, PartialEq, Eq)]
enum NativeStart {
    Run,
    /// Hand off to the classic client and exit even if spawning fails, so a
    /// second core never starts alongside a running classic or stalled native.
    HandOffClassic,
    /// Player prefers the classic client and neither is running yet.
    PreferClassic,
}

/// The folder with both executables and the one with the files above.
struct Place {
    install: PathBuf,
    state: PathBuf,
}

impl Place {
    /// `None` unless this process is the installed `current` client with the
    /// other one beside it.
    fn find(current: ClientKind) -> Option<Self> {
        if !cfg!(windows) || cfg!(debug_assertions) {
            return None;
        }
        let executable = std::env::current_exe().ok()?;
        let name = executable.file_name()?.to_str()?;
        if !name.eq_ignore_ascii_case(executable_name(current)) {
            return None;
        }
        let install = executable.parent()?.to_path_buf();
        let state = super::project_dirs()?.data_local_dir().to_path_buf();
        Self::at(install, state)
    }

    fn at(install: PathBuf, state: PathBuf) -> Option<Self> {
        [ClientKind::Native, ClientKind::Classic]
            .into_iter()
            .all(|client| install.join(executable_name(client)).is_file())
            .then_some(Self { install, state })
    }

    fn start_expired(&self, now: SystemTime) -> bool {
        std::fs::metadata(self.state.join(STARTING_FILE))
            .and_then(|marker| marker.modified())
            .is_ok_and(|at| now.duration_since(at).unwrap_or_default() >= STILL_STARTING)
    }

    fn classic_start(&self, now: SystemTime) -> ClassicStart {
        if self.is_running(ClientKind::Classic) {
            return ClassicStart::Run;
        }
        let running = self.is_running(ClientKind::Native);
        if self.start_expired(now) {
            if running {
                return ClassicStart::Stalled;
            }
            if self.choice() == Some(ClientKind::Classic) {
                return ClassicStart::ClearStaleAndRun;
            }
            return ClassicStart::NativeFailed;
        }
        if running {
            ClassicStart::PassOn
        } else if self.choice() == Some(ClientKind::Native) {
            ClassicStart::Launch
        } else {
            ClassicStart::Run
        }
    }

    fn native_start(&self, now: SystemTime) -> NativeStart {
        if self.start_expired(now) {
            return NativeStart::HandOffClassic;
        }
        // A running native client always receives the start, whatever choice
        // is saved on disk, preventing a launch ping-pong with `classic_start`.
        if self.is_running(ClientKind::Native) {
            return NativeStart::Run;
        }
        if self.is_running(ClientKind::Classic) {
            return NativeStart::HandOffClassic;
        }
        if self.choice() == Some(ClientKind::Classic) {
            return NativeStart::PreferClassic;
        }
        NativeStart::Run
    }

    /// Ask again: a choice that cannot be carried out is not one to keep.
    fn native_failed(&self) {
        NATIVE_FAILED.store(true, Ordering::SeqCst);
        self.clear_starting();
        let _ = std::fs::remove_file(self.state.join(CHOICE_FILE));
    }

    fn choice(&self) -> Option<ClientKind> {
        match std::fs::read_to_string(self.state.join(CHOICE_FILE))
            .ok()?
            .trim()
        {
            "native" => Some(ClientKind::Native),
            "classic" => Some(ClientKind::Classic),
            _ => None,
        }
    }

    fn save(&self, choice: ClientKind) -> Result<(), String> {
        let text = match choice {
            ClientKind::Native => "native",
            ClientKind::Classic => "classic",
        };
        std::fs::create_dir_all(&self.state)
            .and_then(|()| std::fs::write(self.state.join(CHOICE_FILE), text))
            .map_err(|error| format!("could not save the choice of client: {error}"))
    }

    /// Kept at its first time while it stands, so repeated starts of a client
    /// that never comes up do not look like fresh ones for ever.
    fn mark_starting(&self) {
        let _ = std::fs::create_dir_all(&self.state);
        let _ = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.state.join(STARTING_FILE));
    }

    fn clear_starting(&self) {
        let _ = std::fs::remove_file(self.state.join(STARTING_FILE));
    }

    fn start(&self, client: ClientKind, arguments: &[String]) -> bool {
        Command::new(self.install.join(executable_name(client)))
            .args(arguments.iter().skip(1))
            .spawn()
            .is_ok()
    }

    fn lock_file(&self, client: ClientKind) -> std::io::Result<File> {
        std::fs::create_dir_all(&self.state)?;
        OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.state.join(lock_name(client)))
    }

    fn is_running(&self, client: ClientKind) -> bool {
        self.lock_file(client)
            .is_ok_and(|file| matches!(file.try_lock(), Err(TryLockError::WouldBlock)))
    }

    /// Hold `client`'s lock for as long as this process runs. A second start
    /// of the same client finds it taken and is about to hand over anyway.
    fn hold(&self, client: ClientKind) -> bool {
        // Another start probing the lock holds it for a moment.
        for _ in 0..5 {
            if let Some(lock) = self.try_hold(client) {
                *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) = Some(lock);
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    fn try_hold(&self, client: ClientKind) -> Option<File> {
        let file = self.lock_file(client).ok()?;
        file.try_lock().is_ok().then_some(file)
    }
}

fn executable_name(client: ClientKind) -> &'static str {
    match client {
        ClientKind::Native => NATIVE_EXE,
        ClientKind::Classic => CLASSIC_EXE,
    }
}

fn lock_name(client: ClientKind) -> &'static Path {
    Path::new(match client {
        ClientKind::Native => "native-client.running",
        ClientKind::Classic => "classic-client.running",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place() -> (tempfile::TempDir, Place) {
        let root = tempfile::tempdir().expect("a folder");
        for name in [CLASSIC_EXE, NATIVE_EXE] {
            std::fs::write(root.path().join(name), "").expect("an executable");
        }
        let place = Place::at(root.path().into(), root.path().join("state")).expect("both clients");
        (root, place)
    }

    #[test]
    fn one_client_alone_is_no_choice() {
        let root = tempfile::tempdir().expect("a folder");
        std::fs::write(root.path().join(CLASSIC_EXE), "").expect("an executable");
        assert!(Place::at(root.path().into(), root.path().into()).is_none());
    }

    #[test]
    fn the_classic_client_runs_until_the_native_one_is_chosen() {
        let (_root, place) = place();
        let now = SystemTime::now();
        assert_eq!(place.choice(), None);
        assert_eq!(place.classic_start(now), ClassicStart::Run);
        place.save(ClientKind::Classic).expect("saved");
        assert_eq!(place.classic_start(now), ClassicStart::Run);
        place.save(ClientKind::Native).expect("saved");
        assert_eq!(place.classic_start(now), ClassicStart::Launch);
    }

    #[test]
    fn a_running_client_gets_the_start_whatever_is_chosen() {
        let (_root, place) = place();
        let now = SystemTime::now();
        place.save(ClientKind::Classic).expect("saved");
        let native = place.try_hold(ClientKind::Native).expect("free");
        assert!(place.is_running(ClientKind::Native));
        assert_eq!(place.classic_start(now), ClassicStart::PassOn);
        drop(native);
        assert!(!place.is_running(ClientKind::Native));

        place.save(ClientKind::Native).expect("saved");
        let _classic = place.try_hold(ClientKind::Classic).expect("free");
        assert_eq!(place.classic_start(now), ClassicStart::Run);
    }

    #[test]
    fn a_native_client_that_never_came_up_is_not_started_again() {
        let (_root, place) = place();
        place.save(ClientKind::Native).expect("saved");
        place.mark_starting();
        let now = SystemTime::now();
        assert_eq!(place.classic_start(now), ClassicStart::Launch);
        let later = now + STILL_STARTING + Duration::from_secs(1);
        assert_eq!(place.classic_start(later), ClassicStart::NativeFailed);
        place.native_failed();
        assert_eq!(place.choice(), None, "asked again");
        assert_eq!(place.classic_start(later), ClassicStart::Run);
    }

    #[test]
    fn stalled_start_rechecks_the_lock_and_first_window_on_retry() {
        let (_root, place) = place();
        place.save(ClientKind::Native).unwrap();
        let lock = place.try_hold(ClientKind::Native).unwrap();
        place.mark_starting();
        let start = std::fs::metadata(place.state.join(STARTING_FILE))
            .unwrap()
            .modified()
            .unwrap();
        let later = start + STILL_STARTING;
        assert_eq!(place.classic_start(start), ClassicStart::PassOn);
        assert_eq!(place.classic_start(later), ClassicStart::Stalled);
        drop(lock);
        assert_eq!(place.classic_start(later), ClassicStart::NativeFailed);

        let _lock = place.try_hold(ClientKind::Native).unwrap();
        place.clear_starting();
        assert_eq!(place.classic_start(later), ClassicStart::PassOn);
        assert!(!place.state.join(STARTING_FILE).exists());
    }

    #[test]
    fn native_start_prefers_running_native_over_classic_choice_and_never_splits_cores() {
        let (_root, place) = place();
        let now = SystemTime::now();
        place.save(ClientKind::Classic).expect("saved");
        // Neither running: honor the Classic preference.
        assert_eq!(place.native_start(now), NativeStart::PreferClassic);

        // Native is already running while choice says Classic: must keep the
        // start in Native so `classic_start` and `native_start` never ping-pong.
        let native = place.try_hold(ClientKind::Native).expect("free");
        assert_eq!(place.classic_start(now), ClassicStart::PassOn);
        assert_eq!(place.native_start(now), NativeStart::Run);
        drop(native);

        // Classic is already running: hand off unconditionally without fallback.
        place.save(ClientKind::Native).expect("saved");
        let _classic = place.try_hold(ClientKind::Classic).expect("free");
        assert_eq!(place.native_start(now), NativeStart::HandOffClassic);
    }

    #[test]
    fn stale_starting_marker_does_not_erase_explicit_classic_choice() {
        let (_root, place) = place();
        place.save(ClientKind::Classic).expect("saved");
        place.mark_starting();
        let later = SystemTime::now() + STILL_STARTING + Duration::from_secs(1);
        assert_eq!(place.classic_start(later), ClassicStart::ClearStaleAndRun);
        place.clear_starting();
        assert_eq!(place.choice(), Some(ClientKind::Classic));
    }

    #[test]
    fn a_native_client_that_came_up_leaves_no_marker() {
        let (_root, place) = place();
        place.save(ClientKind::Native).expect("saved");
        place.mark_starting();
        place.clear_starting();
        let later = SystemTime::now() + Duration::from_secs(3600);
        assert_eq!(place.classic_start(later), ClassicStart::Launch);
    }

    /// The installer replaces the classic client under its name and removes
    /// the second executable, so both names are one contract with it.
    #[test]
    fn the_installer_replaces_both_executables() {
        let manifest = include_str!("../../../../src-tauri/Cargo.toml");
        let binary = CLASSIC_EXE.trim_end_matches(".exe");
        assert!(manifest.contains(&format!("[[bin]]\nname = \"{binary}\"")));
        let bundle = include_str!("../../../../scripts/bundle-native-client.mjs");
        assert!(bundle.contains(&format!("\"{CLASSIC_EXE}\"")));
        let hooks = include_str!("../../../../src-tauri/windows/native-installer.nsh");
        assert!(hooks.contains(&format!("\"{NATIVE_EXE}\"")));
    }
}
