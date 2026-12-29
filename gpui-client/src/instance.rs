//! One client at a time, and what a second start is for.
//!
//! Double-clicking a `.fafreplay` or following a `faf://` link starts a whole
//! new process. Two clients would fight over one lobby connection, so the
//! useful answer is the Tauri shell's (`tauri-plugin-single-instance` in
//! `src-tauri/src/lib.rs`): hand the command line to the client that is
//! already running, raise its window, and exit quietly.
//!
//! The first start holds an exclusive lock on a file in the client's folder
//! for as long as it runs; the operating system releases it when the process
//! ends, however it ends. It also listens on a loopback port and writes that
//! port and a random token beside the lock. A later start that finds the lock
//! held reads both, connects, sends the token and its arguments, and exits.
//! A connection without the token is dropped.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use faf_domain::protocol::deep_link::deep_link_argument;
use faf_domain::state::{AuthMode, ConnectionStatus, NavCommand, ReplayCommand};
use gpui_kit::*;

use crate::core::Core;

const LOCK_FILE: &str = "native-instance.lock";
const ADDRESS_FILE: &str = "native-instance.address";
/// The most a second start may send: a command line, not a payload.
const MAX_MESSAGE: u64 = 64 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(2);

/// What this process is.
pub enum Start {
    /// The client: run it, and take arguments from later starts.
    First(Instance),
    /// A later start whose arguments the running client took: exit.
    Handed,
}

/// The running client's claim: the lock, held until the process ends, and
/// the arguments later starts send.
pub struct Instance {
    lock: Option<File>,
    arguments: tokio::sync::mpsc::UnboundedReceiver<Vec<String>>,
}

/// Where the running client listens, written beside the lock as `port token`.
struct Address {
    port: u16,
    token: String,
}

impl Address {
    fn encode(&self) -> String {
        format!("{} {}", self.port, self.token)
    }

    fn decode(text: &str) -> std::io::Result<Self> {
        let invalid = || std::io::Error::new(std::io::ErrorKind::InvalidData, "bad address file");
        let (port, token) = text.trim().split_once(' ').ok_or_else(invalid)?;
        Ok(Self {
            port: port.parse().map_err(|_| invalid())?,
            token: token.to_string(),
        })
    }
}

/// The folder the lock and address live in: the client's local data folder.
fn instance_dir() -> Option<PathBuf> {
    crate::diagnostics::client_dir()
}

/// Become the client, or hand `arguments` to the one that is running.
///
/// Anything that stops the check from working (no folder, a lock that cannot
/// be read) starts the client: a second client is a nuisance, a client that
/// never starts is worse. A development build may run beside an installed
/// client or another checkout, as the Tauri shell's does (`src-tauri/src/lib.rs`).
pub fn claim(arguments: &[String]) -> Start {
    if cfg!(debug_assertions) {
        return Start::First(Instance::unlocked());
    }
    let Some(dir) = instance_dir() else {
        tracing::warn!("no folder for the single-instance lock; starting anyway");
        return Start::First(Instance::unlocked());
    };
    match claim_in(&dir, arguments) {
        Ok(start) => start,
        Err(error) => {
            tracing::warn!(%error, "single-instance check failed; starting anyway");
            Start::First(Instance::unlocked())
        }
    }
}

fn claim_in(dir: &Path, arguments: &[String]) -> std::io::Result<Start> {
    std::fs::create_dir_all(dir)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(LOCK_FILE))?;
    match lock.try_lock() {
        Ok(()) => Instance::listen(dir, lock).map(Start::First),
        Err(TryLockError::WouldBlock) => {
            hand_over(dir, arguments);
            Ok(Start::Handed)
        }
        Err(TryLockError::Error(error)) => Err(error),
    }
}

impl Instance {
    /// A client that could not take the lock and listens for nothing.
    fn unlocked() -> Self {
        let (_sender, arguments) = tokio::sync::mpsc::unbounded_channel();
        Self {
            lock: None,
            arguments,
        }
    }

    fn listen(dir: &Path, lock: File) -> std::io::Result<Self> {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
        let address = Address {
            port: listener.local_addr()?.port(),
            token: random_token()?,
        };
        write_address(dir, &address)?;
        let (sender, arguments) = tokio::sync::mpsc::unbounded_channel();
        let token = address.token;
        std::thread::Builder::new()
            .name("faf-gpui-instance".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    match read_message(stream, &token) {
                        Some(arguments) => {
                            if sender.send(arguments).is_err() {
                                return;
                            }
                        }
                        None => tracing::warn!("ignored a malformed second-start message"),
                    }
                }
            })?;
        Ok(Self {
            lock: Some(lock),
            arguments,
        })
    }

    /// Open what this start was given, then take later starts' arguments for
    /// as long as the application runs.
    pub fn run(self, core: Entity<Core>, startup_arguments: Vec<String>, cx: &mut App) {
        open_arguments(&core, &startup_arguments, true, cx);
        let mut arguments = self.arguments;
        let lock = self.lock;
        cx.spawn(async move |cx| {
            // Held here so the lock lives as long as this task: the
            // application's lifetime.
            let _lock = lock;
            while let Some(received) = arguments.recv().await {
                tracing::info!("a second start handed its arguments over");
                cx.update(|cx| {
                    raise_windows(cx);
                    open_arguments(&core, &received, false, cx);
                });
            }
        })
        .detach();
    }
}

fn random_token() -> std::io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| std::io::Error::other(error.to_string()))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Write the address beside the lock, replacing the previous one in one step.
/// It holds the token, so only this user may read it.
fn write_address(dir: &Path, address: &Address) -> std::io::Result<()> {
    let target = dir.join(ADDRESS_FILE);
    let partial = dir.join(format!("{ADDRESS_FILE}.partial"));
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        // One left by an interrupted start would keep the rights it has.
        let _ = std::fs::remove_file(&partial);
        options.mode(0o600);
    }
    options
        .open(&partial)?
        .write_all(address.encode().as_bytes())?;
    std::fs::rename(partial, target)
}

/// The token line, then the arguments as one JSON array. `None` for a wrong
/// token or anything that does not parse.
fn read_message(stream: TcpStream, token: &str) -> Option<Vec<String>> {
    stream.set_read_timeout(Some(IO_TIMEOUT)).ok()?;
    let mut reply = stream.try_clone().ok()?;
    let mut reader = BufReader::new(stream.take(MAX_MESSAGE));
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    if line.trim_end() != token {
        return None;
    }
    let mut body = String::new();
    reader.read_to_string(&mut body).ok()?;
    let arguments = serde_json::from_str::<Vec<String>>(&body).ok()?;
    let _ = reply.write_all(b"ok\n");
    Some(arguments)
}

/// Send `arguments` to the running client. A client that is still starting may
/// not have written its address yet, so this tries for a few seconds.
fn hand_over(dir: &Path, arguments: &[String]) {
    for attempt in 0..10 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(300));
        }
        match send_to_running(dir, arguments) {
            Ok(()) => {
                tracing::info!("handed the arguments to the running client");
                return;
            }
            Err(error) => tracing::debug!(%error, attempt, "could not reach the running client"),
        }
    }
    tracing::warn!("a client is running but could not be reached; this start exits");
}

fn send_to_running(dir: &Path, arguments: &[String]) -> std::io::Result<()> {
    let address = Address::decode(&std::fs::read_to_string(dir.join(ADDRESS_FILE))?)?;
    let mut stream = TcpStream::connect_timeout(
        &SocketAddr::from((Ipv4Addr::LOCALHOST, address.port)),
        IO_TIMEOUT,
    )?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.write_all(address.token.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.write_all(&serde_json::to_vec(arguments)?)?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer)?;
    if answer.trim() == "ok" {
        Ok(())
    } else {
        Err(std::io::Error::other("the running client did not accept"))
    }
}

/// Bring the client's windows to the front.
pub(crate) fn raise_windows(cx: &mut App) {
    // Also shows a window hidden during a game, which then stays open after
    // it (`exit::restore`).
    crate::exit::restore(cx);
}

/// The replay file among `argv`, if any (`startup::replay_argument`). An
/// address is not a file: a client started as the game (#860) is given the
/// game's `/savereplay gpgnet://…/<name>.SCFAreplay`.
pub fn replay_argument(argv: &[String]) -> Option<&str> {
    argv.iter().skip(1).map(String::as_str).find(|argument| {
        let lowered = argument.to_ascii_lowercase();
        !lowered.contains("://")
            && (lowered.ends_with(".fafreplay") || lowered.ends_with(".scfareplay"))
    })
}

/// Open the replay file and the `faf://` link `argv` carries. At startup a
/// replay waits for the backend and a remembered sign-in, as
/// `startup::open_replay_at_startup` does: playback needs the settings and the
/// session's token.
fn open_arguments(core: &Entity<Core>, argv: &[String], startup: bool, cx: &mut App) {
    if let Some(path) = replay_argument(argv) {
        let command = ReplayCommand::OpenFile {
            path: path.to_string(),
        };
        if startup {
            let core = core.clone();
            cx.spawn(async move |cx| {
                wait_until_ready(&core, cx).await;
                cx.update(|cx| core.read(cx).dispatch(command));
            })
            .detach();
        } else {
            core.read(cx).dispatch(command);
        }
    }
    if let Some(url) = deep_link_argument(argv) {
        core.read(cx)
            .dispatch(NavCommand::OpenLink { url: url.into() });
    }
}

/// Up to a minute for the backend to be ready, then, while a remembered
/// sign-in is being restored, up to twenty seconds for it.
async fn wait_until_ready(core: &Entity<Core>, cx: &mut AsyncApp) {
    const STEP: Duration = Duration::from_millis(250);
    let check = |cx: &mut AsyncApp, ready: fn(&faf_domain::AppState) -> bool| {
        cx.update(|cx| core.read(cx).read(ready))
    };
    for _ in 0..240 {
        if check(cx, |state| {
            state.session.status == ConnectionStatus::Connected
        }) {
            break;
        }
        cx.background_executor().timer(STEP).await;
    }
    for _ in 0..80 {
        if check(cx, |state| {
            !(state.settings.general.auto_login
                && state.auth.player.is_none()
                && state.auth.mode == AuthMode::Account)
        }) {
            break;
        }
        cx.background_executor().timer(STEP).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn finds_a_replay_after_the_executable() {
        let argv = args(&["client.exe", "--flag", "C:/games/Match.FAFReplay"]);
        assert_eq!(replay_argument(&argv), Some("C:/games/Match.FAFReplay"));
        assert_eq!(replay_argument(&args(&["game.fafreplay"])), None);
        assert_eq!(
            replay_argument(&args(&[
                "c",
                "/savereplay",
                "gpgnet://localhost/1/a.SCFAreplay"
            ])),
            None
        );
        assert_eq!(replay_argument(&args(&["client.exe", "notes.txt"])), None);
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "faf-gpui-instance-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_second_start_hands_its_arguments_to_the_first() {
        let dir = scratch("handover");
        let Start::First(mut first) = claim_in(&dir, &args(&["client"])).unwrap() else {
            panic!("the first start must become the client");
        };
        let replay = r"C:\My Replays\Match 123.fafreplay";
        for target in ["faf://example", replay] {
            let sent = args(&["client", target]);
            assert!(matches!(claim_in(&dir, &sent).unwrap(), Start::Handed));
            let received = first.arguments.blocking_recv().unwrap();
            assert_eq!(received, sent);
            if target == replay {
                assert_eq!(replay_argument(&received), Some(replay));
            }
        }
        drop(first);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_client_s_own_user_can_read_the_address() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = scratch("rights");
        let partial = dir.join(format!("{ADDRESS_FILE}.partial"));
        std::fs::write(&partial, "left over").unwrap();
        std::fs::set_permissions(&partial, std::fs::Permissions::from_mode(0o644)).unwrap();
        let address = Address {
            port: 1,
            token: "token".into(),
        };
        write_address(&dir, &address).unwrap();
        let written = dir.join(ADDRESS_FILE);
        assert_eq!(std::fs::read_to_string(&written).unwrap(), "1 token");
        let mode = std::fs::metadata(&written).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_wrong_token_is_dropped() {
        let dir = scratch("token");
        let Start::First(_first) = claim_in(&dir, &args(&["client"])).unwrap() else {
            panic!("the first start must become the client");
        };
        let address =
            Address::decode(&std::fs::read_to_string(dir.join(ADDRESS_FILE)).unwrap()).unwrap();
        let mut stream =
            TcpStream::connect(SocketAddr::from((Ipv4Addr::LOCALHOST, address.port))).unwrap();
        stream.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
        stream.write_all(b"not-the-token\n[\"client\"]").unwrap();
        stream.shutdown(std::net::Shutdown::Write).unwrap();
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
        assert_ne!(answer.trim(), "ok");
        let _ = std::fs::remove_dir_all(dir);
    }
}
