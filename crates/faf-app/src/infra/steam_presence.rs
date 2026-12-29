//! Steam's "playing Supreme Commander: Forged Alliance", for exactly as long as
//! a game runs (issue 364), and on Windows Steam's overlay inside that game.
//!
//! Steam counts a process as playing app N once that process has called
//! `SteamAPI_Init` as app N through Valve's Steamworks API library, and stops
//! when it calls `SteamAPI_Shutdown` or exits. The Java client makes that call
//! from the client itself, once, at startup (`SteamService`), which is why its
//! status and the hours Steam records cover the client being open rather than a
//! game being played. That is the complaint the issue was opened with.
//!
//! Here the call is made by a helper: this client's own executable started again
//! with [`HELPER_FLAG`], which loads the library, signs in as app
//! [`FORGED_ALLIANCE_APP_ID`], and watches the game's process. When the game
//! exits, the helper shuts the API down and exits too, and the status goes with
//! it. A separate process rather than this one, for three reasons:
//!
//! * `SteamAPI_Init` loads Steam's own client library into whichever process
//!   calls it. That should not be the process holding the player's session and
//!   the webview.
//! * Valve does not support initialising again after a shutdown in the same
//!   process, and one client runs many games.
//! * A helper that dies for any reason takes the status with it. A flag in this
//!   process could outlive the game it was about.
//!
//! On Windows the helper also starts the game. Steam loads its overlay into the
//! process that signs in, and from there into the programs that process starts,
//! which is how the Java client's games come by it. A game started by the
//! client, with the helper beside it, has the status and no overlay. So the
//! helper signs in first ([`prepare`]) and is then handed the launch
//! ([`Helper::launch`]). The client still watches and stops the game itself,
//! by its own handle (`infra::windows_process`), and a helper that dies costs
//! the status and not the game. Whatever goes wrong before the game has
//! started, a helper that stops answering included, the client starts it
//! directly, without Steam.
//!
//! Windows and Linux, the two desktop platforms this client is released for.
//! Android has no Steam, so there the helper has nothing to load and says so.
//! On Linux the game runs through Wine or Proton but the library is the native
//! one, and it talks to the native Steam client, which does not mind that app
//! 9420 is a Windows game: ownership is what it checks. The helper is started
//! beside the game there and watches the process the launch wrapper started,
//! the same one the launcher already waits on to notice the game ending. The
//! overlay is not its business on Linux: `infra::linux_runtime` loads it.
//!
//! Off unless the player turns it on (`GamePreferences::steam_presence`), and
//! quiet when it cannot work: no library in this build, Steam not running, or
//! Forged Alliance not in the signed-in account's library. Each of those is a
//! log line, never a message to the player, because none of them is something
//! going wrong with the game.
//!
//! The library is Valve's and is not covered by this client's MIT licence: it is
//! redistributed under the Steamworks SDK Access Agreement, see
//! `vendor/steamworks/README.md`. Nothing here talks to Steam except through it,
//! which is what the agreement's section 2.4 asks.

/// Supreme Commander: Forged Alliance on Steam. The same id the Java client
/// signs in as, from its `steam_appid.txt`.
pub const FORGED_ALLIANCE_APP_ID: u32 = 9420;

/// The first argument that makes this executable the helper instead of the
/// client. See [`run_helper_if_asked`].
pub const HELPER_FLAG: &str = "--steam-presence";

/// Valve's library, as the SDK's `redistributable_bin` names it for this
/// platform, and the folder of `redistributable_bin` it comes from.
#[cfg(windows)]
pub const LIBRARY: Option<(&str, &str)> = Some(("steam_api64.dll", "win64"));
#[cfg(target_os = "linux")]
pub const LIBRARY: Option<(&str, &str)> = Some(("libsteam_api.so", "linux64"));
#[cfg(not(any(windows, target_os = "linux")))]
pub const LIBRARY: Option<(&str, &str)> = None;

/// Where Valve's library is, if this build carries it.
///
/// `FAF_STEAM_API_PATH` first, which the shell sets to the copy bundled under
/// the resource directory, then the same few roots every other bundled helper
/// is searched in: `natives/steam/` is where the installer puts it, and
/// `vendor/steamworks/<platform>/` is where it is kept in the repository, which
/// is what a development build finds.
pub(crate) fn library_path() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;

    let (name, folder) = LIBRARY?;
    if let Some(path) = std::env::var_os("FAF_STEAM_API_PATH").filter(|path| !path.is_empty()) {
        let path = PathBuf::from(path);
        return path.is_file().then_some(path);
    }
    super::helper_search_roots()
        .into_iter()
        .flat_map(|root| {
            [
                root.join("natives").join("steam").join(name),
                root.join("vendor")
                    .join("steamworks")
                    .join(folder)
                    .join(name),
            ]
        })
        .find(|candidate| candidate.is_file())
}

/// The helper's command line up to the library, and the environment that tells
/// the library which app it is. `None`, with the reason logged, when this build
/// has no library or cannot say where its own executable is.
fn helper_command() -> Option<tokio::process::Command> {
    use std::process::Stdio;

    let Some(library) = library_path() else {
        tracing::info!("Steam status is on, but this build carries no Steamworks library");
        return None;
    };
    let executable = match std::env::current_exe() {
        Ok(executable) => executable,
        Err(error) => {
            tracing::warn!(%error, "cannot start the Steam status helper");
            return None;
        }
    };
    let mut command = tokio::process::Command::new(executable);
    command
        .arg(HELPER_FLAG)
        .arg(&library)
        // How the library learns which app it is. Steam sets both for a game
        // it launches itself; `steam_appid.txt` is the other way, and would
        // have to be written into a working directory.
        .env("SteamAppId", FORGED_ALLIANCE_APP_ID.to_string())
        .env("SteamGameId", FORGED_ALLIANCE_APP_ID.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    super::hide_console(&mut command);
    Some(command)
}

/// What the helper starts each line of its error output with. Valve's library
/// writes there too, the player's Steam id among other things, and the client's
/// log goes into bug reports.
const REPORT_PREFIX: &str = "steam-status: ";

/// Log what the helper reported, once it has gone.
fn log_end(ended: std::io::Result<std::process::Output>) {
    match ended {
        Ok(output) => {
            let printed = String::from_utf8_lossy(&output.stderr);
            let reason: Vec<_> = printed
                .lines()
                .filter_map(|line| line.strip_prefix(REPORT_PREFIX))
                .collect();
            match output.status.code() {
                Some(code) if code == Exit::GameEnded as i32 => {
                    tracing::info!("Steam status cleared: the game ended")
                }
                code => tracing::info!(
                    ?code,
                    reason = %reason.join(" "),
                    "Steam status helper ended early"
                ),
            }
        }
        Err(error) => tracing::warn!(%error, "lost track of the Steam status helper"),
    }
}

#[cfg(not(windows))]
pub(crate) use beside::{prepare, Helper};
#[cfg(windows)]
pub(crate) use relay::{prepare, Helper, Launch};

/// Showing a game the client starts itself: the helper runs beside it.
#[cfg(not(windows))]
mod beside {
    /// The helper for the next game. Not started before there is a game for it
    /// to watch.
    pub(crate) struct Helper;

    /// Nothing has to be ready before the game, so there always is one.
    pub(crate) async fn prepare() -> Option<Helper> {
        Some(Helper)
    }

    impl Helper {
        /// Show the game running as `game_pid` on Steam until it exits.
        ///
        /// Returns at once. The helper ends by itself when the game does, so
        /// nothing has to stop it, and what it reported is logged when it has
        /// gone.
        pub(crate) fn show(self, game_pid: u32) {
            let Some(mut command) = super::helper_command() else {
                return;
            };
            let child = match command.arg(game_pid.to_string()).spawn() {
                Ok(child) => child,
                Err(error) => {
                    tracing::warn!(%error, "cannot start the Steam status helper");
                    return;
                }
            };
            tracing::info!(game_pid, "Steam status helper started");
            tokio::spawn(async move { super::log_end(child.wait_with_output().await) });
        }
    }
}

/// Starting the game through the helper: what the two say to each other, and
/// the client's end of it.
///
/// One JSON value to a line, over the helper's standard input and output. The
/// helper says [`Reply::Ready`] once Steam has accepted it, the client sends one
/// [`Request`], and the helper answers [`Reply::Started`] or
/// [`Reply::Refused`].
#[cfg(windows)]
mod relay {
    use std::ffi::OsString;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::windows::io::AsHandle as _;
    use std::process::{ChildStdin, Stdio};
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
    use std::time::Duration;

    use serde::{Deserialize, Serialize};

    use crate::infra::windows_process::{
        Process, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    };

    /// How long a launch waits for Steam. Signing in takes a fraction of a
    /// second; a Steam client that has not answered by now is not going to
    /// hold up a game somebody is joining.
    const READY_WITHIN: Duration = Duration::from_secs(5);
    /// How long it waits for the helper to start the game. Longer than that,
    /// because a virus scanner can hold a freshly patched game for seconds, and
    /// limited at all because the launcher holds the game slot meanwhile.
    const STARTED_WITHIN: Duration = Duration::from_secs(10);
    /// How long a helper that was just ended may take to be gone.
    const GONE_WITHIN: Duration = Duration::from_secs(1);

    /// The game's command line, as `infra::game` put it together.
    #[derive(Debug, Serialize, Deserialize)]
    pub(super) struct Request {
        program: OsString,
        arguments: Vec<OsString>,
        directory: Option<OsString>,
        /// Set, or with no value removed, on top of the helper's own.
        environment: Vec<(OsString, Option<OsString>)>,
        /// Whether a console program gets no window; see
        /// [`crate::infra::console_window`]. A command does not say, so it is
        /// passed along beside it.
        hide_console: bool,
    }

    impl Request {
        pub(super) fn of(command: &std::process::Command, hide_console: bool) -> Self {
            Self {
                program: command.get_program().to_owned(),
                arguments: command.get_args().map(ToOwned::to_owned).collect(),
                directory: command.get_current_dir().map(|dir| dir.into()),
                environment: command
                    .get_envs()
                    .map(|(name, value)| (name.to_owned(), value.map(ToOwned::to_owned)))
                    .collect(),
                hide_console,
            }
        }

        pub(super) fn into_command(self) -> std::process::Command {
            let mut command = tokio::process::Command::new(self.program);
            command.args(self.arguments);
            if let Some(directory) = self.directory {
                command.current_dir(directory);
            }
            for (name, value) in self.environment {
                match value {
                    Some(value) => command.env(name, value),
                    None => command.env_remove(name),
                };
            }
            if self.hide_console {
                crate::infra::hide_console(&mut command);
            }
            command.into_std()
        }
    }

    #[derive(Debug, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub(super) enum Reply {
        /// Steam shows the status. `overlay` is whether Steam loaded its
        /// overlay into the helper, without which the game gets none either.
        Ready {
            overlay: bool,
        },
        Started {
            game_pid: u32,
        },
        /// Windows would not start the game, in its words.
        Refused {
            reason: String,
        },
    }

    /// One value on a line of its own, whatever Valve's library left unfinished
    /// on the one before.
    pub(super) fn send(to: &mut impl Write, value: &impl Serialize) -> std::io::Result<()> {
        let mut line = vec![b'\n'];
        serde_json::to_writer(&mut line, value)?;
        line.push(b'\n');
        to.write_all(&line)?;
        to.flush()
    }

    /// The next value, or `None` once the other side has gone. Lines that are
    /// not one are skipped: Valve's library prints notes of its own.
    pub(super) fn receive<T: for<'a> Deserialize<'a>>(from: &mut impl BufRead) -> Option<T> {
        let mut line = Vec::new();
        loop {
            line.clear();
            if from.read_until(b'\n', &mut line).ok()? == 0 {
                return None;
            }
            if let Ok(value) = serde_json::from_slice(&line) {
                return Some(value);
            }
        }
    }

    /// The replies on the helper's pipe, for as long as it is open. Read on a
    /// thread, because a read from a pipe cannot be given up on, and waiting for
    /// what the thread passes on can.
    pub(super) fn replies(from: impl Read + Send + 'static) -> std::io::Result<Receiver<Reply>> {
        let (passed_on, replies) = mpsc::channel();
        std::thread::Builder::new()
            .name("fa-steam-replies".into())
            .spawn(move || {
                let mut from = BufReader::new(from);
                while let Some(reply) = receive(&mut from) {
                    let _ = passed_on.send(reply);
                }
            })?;
        Ok(replies)
    }

    /// A helper Steam has accepted, waiting to be told which game to start.
    /// Dropped without a launch, it takes the status back and exits.
    pub(crate) struct Helper {
        process: Process,
        requests: ChildStdin,
        replies: Receiver<Reply>,
    }

    /// What became of a launch handed to the helper.
    #[derive(Debug)]
    pub(crate) enum Launch {
        Started(Process),
        /// The game itself could not be started, and why. Starting it directly
        /// would fail the same way.
        Refused(String),
        /// The helper went away before starting it, or had to be ended, which
        /// is logged. The game is still to be started.
        HelperGone,
    }

    /// Start a helper and wait until Steam has accepted it.
    ///
    /// `None` when it did not, whatever the reason: the reason is logged, and
    /// the game is started without Steam.
    pub(crate) async fn prepare() -> Option<Helper> {
        let mut command = super::helper_command()?;
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        // The standard library's child from here on: the launch is handed over
        // by `infra::game`'s `start_process`, which cannot wait on a future.
        let command = command.into_std();
        // All of it on a thread, which goes on when a launch called off drops
        // this: a helper Steam never answers is still ended, and one it accepts
        // exits with the [`Helper`] nobody took.
        tokio::task::spawn_blocking(move || start(command))
            .await
            .ok()?
    }

    /// [`prepare`], on the thread that waits for Steam.
    fn start(mut command: std::process::Command) -> Option<Helper> {
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                tracing::warn!(%error, "cannot start the Steam status helper");
                return None;
            }
        };
        let process = Process::from(child.as_handle().try_clone_to_owned().ok()?);
        let requests = child.stdin.take()?;
        let replies = replies(child.stdout.take()?)
            .inspect_err(|error| tracing::warn!(%error, "cannot hear the Steam status helper"))
            .ok()?;
        let helper = match replies.recv_timeout(READY_WITHIN) {
            Ok(Reply::Ready { overlay }) => {
                tracing::info!(overlay, "Steam status helper ready to start the game");
                Some(Helper {
                    process,
                    requests,
                    replies,
                })
            }
            Err(RecvTimeoutError::Timeout) => {
                tracing::warn!("Steam did not answer in time; going on without it");
                let _ = child.kill();
                None
            }
            // It has said why on its error output, which is logged below.
            _ => None,
        };
        // A thread rather than a task: it waits for as long as the game runs.
        let spawned = std::thread::Builder::new()
            .name("fa-steam-status".into())
            .spawn(move || super::log_end(child.wait_with_output()));
        if let Err(error) = spawned {
            tracing::warn!(%error, "could not follow the Steam status helper");
        }
        helper
    }

    impl Helper {
        /// Have the helper start `command`, as [`std::process::Command::spawn`]
        /// would have here.
        pub(crate) fn launch(
            mut self,
            command: &std::process::Command,
            hide_console: bool,
        ) -> Launch {
            // A few kilobytes, which the pipe holds whether or not the helper
            // is reading: this waits for nobody.
            let request = Request::of(command, hide_console);
            if let Err(error) = send(&mut self.requests, &request) {
                tracing::warn!(%error, "the Steam status helper took no launch");
                return Launch::HelperGone;
            }
            let mut answer = self.replies.recv_timeout(STARTED_WITHIN);
            if matches!(answer, Err(RecvTimeoutError::Timeout)) {
                tracing::warn!("the Steam status helper did not start the game in time");
                // So that it cannot start the game after the client has. Its
                // pipe closes with it, which ends the replies, with the answer
                // if there was one after all.
                let _ = self.process.end();
                answer = self.replies.recv_timeout(GONE_WITHIN);
            }
            outcome(answer.ok())
        }
    }

    /// What `answer` to a request says became of the launch; `None` is a helper
    /// that went without one.
    pub(super) fn outcome(answer: Option<Reply>) -> Launch {
        match answer {
            // The helper holds on to the game's process until it ends, so the
            // id cannot have been given to another one meanwhile.
            Some(Reply::Started { game_pid }) => {
                let access = PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION;
                match Process::open_with(game_pid, access) {
                    Ok(game) => Launch::Started(game),
                    Err(error) => Launch::Refused(format!(
                        "the game started, but the client cannot follow it: {error}"
                    )),
                }
            }
            Some(Reply::Refused { reason }) => Launch::Refused(reason),
            Some(Reply::Ready { .. }) | None => {
                tracing::warn!("the Steam status helper went away before starting the game");
                Launch::HelperGone
            }
        }
    }
}

/// Run as the helper if this process was started as one.
///
/// `arguments` is the process's own, program name first. `None` means this is
/// the client, which carries on starting; `Some` is the helper's exit code,
/// once the game it was watching has gone. The shell asks before anything else
/// it does, because the helper must neither open a window nor hand itself to a
/// running client as a second instance.
pub fn run_helper_if_asked(arguments: &[String]) -> Option<i32> {
    if arguments.get(1).map(String::as_str) != Some(HELPER_FLAG) {
        return None;
    }
    Some(helper::run(&arguments[2..]))
}

/// What the helper's exit code says. Only [`Exit::GameEnded`] ever showed a
/// status for a game; the rest are the reasons it could not, each where it can
/// happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
enum Exit {
    GameEnded = 0,
    #[cfg(any(windows, target_os = "linux"))]
    Usage = 2,
    #[cfg(target_os = "linux")]
    GameGone = 3,
    #[cfg(any(windows, target_os = "linux"))]
    NoLibrary = 4,
    #[cfg(any(windows, target_os = "linux"))]
    NoEntryPoint = 5,
    #[cfg(any(windows, target_os = "linux"))]
    SteamRefused = 6,
    /// A platform without Valve's library: Android, which has no Steam, and
    /// any the client is not released for.
    #[cfg(not(any(windows, target_os = "linux")))]
    Unsupported = 7,
    /// The client went away, or refused the launch, before it named a game.
    #[cfg(windows)]
    NoGame = 8,
    /// The client was told why, and the player by the client.
    #[cfg(windows)]
    GameRefused = 9,
}

fn report(message: &str) {
    use std::io::Write as _;
    // The client reads this from the pipe and logs it. There is no console to
    // write to otherwise, so a failed write has nowhere better to go either.
    let message = message.replace(['\r', '\n'], " ");
    let _ = writeln!(std::io::stderr(), "{REPORT_PREFIX}{message}");
}

#[cfg(any(windows, target_os = "linux"))]
mod helper {
    use std::ffi::{c_char, c_void, CStr};

    use super::{report, system, Exit};

    /// How often the helper looks up from watching the game to let the library
    /// run its callbacks. The status needs none, but Valve asks every process
    /// that initialises the API to pump them, and once a second costs nothing.
    const POLL_MILLISECONDS: u32 = 1_000;
    /// `SteamErrMsg` in the SDK's `steam_api_common.h`.
    const ERROR_MESSAGE_LENGTH: usize = 1024;

    /// `SteamAPI_InitFlat`, the entry point the SDK documents for a library
    /// loaded at runtime: zero is success, anything else fills the message
    /// buffer with Steam's reason in English.
    type InitFlat = unsafe extern "C" fn(message: *mut c_char) -> i32;
    /// `SteamAPI_Init` as libraries from before `InitFlat` export it.
    type InitLegacy = unsafe extern "C" fn() -> bool;
    /// `SteamAPI_RunCallbacks` and `SteamAPI_Shutdown`.
    type Procedure = unsafe extern "C" fn();

    /// This process signed in to Steam as Forged Alliance.
    struct Steam {
        run_callbacks: Option<Procedure>,
        shutdown: Option<Procedure>,
    }

    impl Steam {
        /// Load the library at `path` and sign in. Reports why it could not.
        fn sign_in(path: &str) -> Result<Self, Exit> {
            let library = system::Library::load(path).map_err(|reason| {
                report(&format!("cannot load {path}: {reason}"));
                Exit::NoLibrary
            })?;

            if let Some(init) = library.symbol(c"SteamAPI_InitFlat") {
                // Sound: the export has this signature in every SDK that has it
                // (`steam_api.h`, SDK 1.65).
                let init = unsafe { std::mem::transmute::<*mut c_void, InitFlat>(init) };
                let mut message: [c_char; ERROR_MESSAGE_LENGTH] = [0; ERROR_MESSAGE_LENGTH];
                // Sound: the buffer is the size the SDK declares for it, and the
                // library writes a nul-terminated message of at most that length.
                let result = unsafe { init(message.as_mut_ptr()) };
                if result != 0 {
                    // Sound: zero-initialised and written nul-terminated, so a
                    // terminator is always inside the buffer.
                    let reason = unsafe { CStr::from_ptr(message.as_ptr()) };
                    report(&format!(
                        "Steam refused (result {result}): {}",
                        reason.to_string_lossy()
                    ));
                    return Err(Exit::SteamRefused);
                }
            } else if let Some(init) = library.symbol(c"SteamAPI_Init") {
                // Sound: the export has this signature in every SDK that has it.
                let init = unsafe { std::mem::transmute::<*mut c_void, InitLegacy>(init) };
                // Sound: no arguments; the library reports failure as `false`.
                if !unsafe { init() } {
                    report("Steam refused: it is not running, or Forged Alliance is not in this account's library");
                    return Err(Exit::SteamRefused);
                }
            } else {
                report(&format!("{path} exports no Steam API entry point"));
                return Err(Exit::NoEntryPoint);
            }

            // Sound: the exports take no arguments and have this signature in
            // every SDK; they are only called after a successful init.
            let procedure = |name| {
                library.symbol(name).map(|address| unsafe {
                    std::mem::transmute::<*mut c_void, Procedure>(address)
                })
            };
            Ok(Self {
                run_callbacks: procedure(c"SteamAPI_RunCallbacks"),
                shutdown: procedure(c"SteamAPI_Shutdown"),
            })
        }

        /// Keep the status up until `game` ends.
        fn show(&self, game: &system::Game) {
            while game.still_running_after(POLL_MILLISECONDS) {
                if let Some(run_callbacks) = self.run_callbacks {
                    // Sound: see `sign_in`.
                    unsafe { run_callbacks() };
                }
            }
        }
    }

    impl Drop for Steam {
        fn drop(&mut self) {
            if let Some(shutdown) = self.shutdown {
                // Sound: see `sign_in`; called once, after the last callback.
                unsafe { shutdown() };
            }
        }
    }

    /// Watch a game the client has started.
    #[cfg(target_os = "linux")]
    pub(super) fn run(arguments: &[String]) -> i32 {
        let (Some(path), Some(game_pid)) = (
            arguments.first(),
            arguments.get(1).and_then(|pid| pid.parse::<u32>().ok()),
        ) else {
            report("usage: --steam-presence <Steamworks library> <game process id>");
            return Exit::Usage as i32;
        };

        // The game first. If it has already gone there is nothing to show.
        let Some(game) = system::Game::open(game_pid) else {
            report("the game is not running");
            return Exit::GameGone as i32;
        };
        match Steam::sign_in(path) {
            Ok(steam) => steam.show(&game),
            Err(exit) => return exit as i32,
        }
        Exit::GameEnded as i32
    }

    /// Start the game the client asks for, and watch it. Steam first, so that
    /// its overlay is here for the game to inherit; see `relay` for the talk
    /// with the client.
    #[cfg(windows)]
    pub(super) fn run(arguments: &[String]) -> i32 {
        use super::relay::{receive, send, Reply, Request};

        let Some(path) = arguments.first() else {
            report("usage: --steam-presence <Steamworks library>");
            return Exit::Usage as i32;
        };
        let steam = match Steam::sign_in(path) {
            Ok(steam) => steam,
            Err(exit) => return exit as i32,
        };
        let ready = Reply::Ready {
            overlay: system::overlay_is_loaded(),
        };
        let request = match send(&mut std::io::stdout(), &ready) {
            Ok(()) => receive::<Request>(&mut std::io::stdin().lock()),
            Err(_) => None,
        };
        let Some(request) = request else {
            report("the client started no game");
            return Exit::NoGame as i32;
        };

        let mut replies = match system::release_standard_handles() {
            Ok(replies) => replies,
            Err(error) => {
                report(&format!("cannot start the game: {error}"));
                return Exit::NoGame as i32;
            }
        };
        let game = match request.into_command().spawn() {
            Ok(game) => game,
            Err(error) => {
                let reason = error.to_string();
                let _ = send(&mut replies, &Reply::Refused { reason });
                return Exit::GameRefused as i32;
            }
        };
        let game = system::Game::from(std::os::windows::io::OwnedHandle::from(game));
        let game_pid = game.id();
        // A client that has gone meanwhile leaves the game running, as it does
        // one it started itself, and the status is still about that game.
        let _ = send(&mut replies, &Reply::Started { game_pid });
        steam.show(&game);
        Exit::GameEnded as i32
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod helper {
    use super::{report, Exit};

    pub(super) fn run(_arguments: &[String]) -> i32 {
        report("Steam status is only available on Windows and Linux");
        Exit::Unsupported as i32
    }
}

/// What the helper needs from the operating system: a library loaded at
/// runtime, and a process to watch.
#[cfg(windows)]
mod system {
    use std::ffi::{c_char, c_void, CStr};
    use std::fs::File;
    use std::os::windows::io::AsHandle as _;

    use crate::infra::windows_process::wide;
    pub(super) use crate::infra::windows_process::Process as Game;

    type Handle = isize;

    /// From `winbase.h`.
    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    const HANDLE_FLAG_INHERIT: u32 = 1;

    extern "system" {
        fn LoadLibraryW(file_name: *const u16) -> Handle;
        fn GetModuleHandleW(module_name: *const u16) -> Handle;
        fn GetProcAddress(module: Handle, name: *const c_char) -> *mut c_void;
        fn GetStdHandle(which: u32) -> Handle;
        fn SetStdHandle(which: u32, handle: Handle) -> i32;
        fn SetHandleInformation(handle: Handle, mask: u32, flags: u32) -> i32;
    }

    /// Whether Steam loaded its overlay into this process, by the name its
    /// 64-bit library goes by. The client is a 64-bit program.
    pub(super) fn overlay_is_loaded() -> bool {
        let name = wide("GameOverlayRenderer64.dll".as_ref());
        // Sound: a nul-terminated name that outlives the call. The handle is
        // only compared, never used.
        unsafe { GetModuleHandleW(name.as_ptr()) != 0 }
    }

    /// Take this process's pipes to the client off its standard handles, and
    /// return the one the replies go out on.
    ///
    /// The game would inherit them otherwise. A game the client starts itself
    /// gets no standard handles, the client being a program without a console,
    /// and a launch command that opens a console of its own writes to that
    /// console only if it was not handed something else.
    pub(super) fn release_standard_handles() -> std::io::Result<File> {
        // A duplicate, which is not inherited.
        let replies = std::io::stdout().as_handle().try_clone_to_owned()?;
        for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            // Sound: plain values, and a handle this process was given at its
            // start and does not close.
            unsafe {
                SetHandleInformation(GetStdHandle(which), HANDLE_FLAG_INHERIT, 0);
                SetStdHandle(which, 0);
            }
        }
        Ok(File::from(replies))
    }

    /// A loaded library. Never unloaded: the process exits soon after.
    pub(super) struct Library(Handle);

    impl Library {
        pub(super) fn load(path: &str) -> Result<Self, String> {
            let path = wide(path.as_ref());
            // Sound: a nul-terminated UTF-16 path that outlives the call.
            let module = unsafe { LoadLibraryW(path.as_ptr()) };
            if module == 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            Ok(Self(module))
        }

        pub(super) fn symbol(&self, name: &CStr) -> Option<*mut c_void> {
            // Sound: a loaded library that is never unloaded, and a
            // nul-terminated name that outlives the call.
            let address = unsafe { GetProcAddress(self.0, name.as_ptr()) };
            (!address.is_null()).then_some(address)
        }
    }
}

#[cfg(target_os = "linux")]
mod system {
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::time::Duration;

    /// From `dlfcn.h`: resolve every symbol at load time, so a library missing
    /// one fails here rather than in the middle of a call.
    const RTLD_NOW: c_int = 2;
    /// From `errno.h`: the process exists but belongs to somebody else.
    const EPERM: i32 = 1;

    // In glibc itself since 2.34, and in `libdl`, which the standard library
    // links on this target, before that.
    extern "C" {
        fn dlopen(file_name: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlerror() -> *const c_char;
        fn kill(pid: c_int, signal: c_int) -> c_int;
    }

    /// The game, by process id. Linux has no handle to hold on to without a
    /// newer kernel than every player has, so this asks once a second whether
    /// the process still exists. A reused id in the second after the game
    /// ends is the only way to be wrong, and the client reaps its child within
    /// half a second of it exiting, before any reuse is likely.
    pub(super) struct Game(c_int);

    impl Game {
        pub(super) fn open(pid: u32) -> Option<Self> {
            let game = Self(c_int::try_from(pid).ok()?);
            game.exists().then_some(game)
        }

        fn exists(&self) -> bool {
            // Sound: signal 0 sends nothing; it only checks the process exists
            // and that we may signal it.
            if unsafe { kill(self.0, 0) } == 0 {
                return true;
            }
            std::io::Error::last_os_error().raw_os_error() == Some(EPERM)
        }

        pub(super) fn still_running_after(&self, milliseconds: u32) -> bool {
            std::thread::sleep(Duration::from_millis(u64::from(milliseconds)));
            self.exists()
        }
    }

    /// A loaded library. Never unloaded: the process exits soon after.
    pub(super) struct Library(*mut c_void);

    impl Library {
        pub(super) fn load(path: &str) -> Result<Self, String> {
            let path = CString::new(path).map_err(|error| error.to_string())?;
            // Sound: a nul-terminated path that outlives the call.
            let handle = unsafe { dlopen(path.as_ptr(), RTLD_NOW) };
            if handle.is_null() {
                // Sound: `dlerror` returns the message for the failure just
                // above, or null, and the message stays valid until the next
                // `dl*` call on this thread.
                let message = unsafe { dlerror() };
                return Err(if message.is_null() {
                    "unknown error".to_string()
                } else {
                    unsafe { CStr::from_ptr(message) }
                        .to_string_lossy()
                        .into_owned()
                });
            }
            Ok(Self(handle))
        }

        pub(super) fn symbol(&self, name: &CStr) -> Option<*mut c_void> {
            // Sound: a loaded library that is never unloaded, and a
            // nul-terminated name that outlives the call.
            let address = unsafe { dlsym(self.0, name.as_ptr()) };
            (!address.is_null()).then_some(address)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(list: &[&str]) -> Vec<String> {
        list.iter().map(|argument| argument.to_string()).collect()
    }

    #[test]
    fn the_client_is_not_the_helper() {
        assert_eq!(run_helper_if_asked(&arguments(&["faf.exe"])), None);
        assert_eq!(
            run_helper_if_asked(&arguments(&["faf.exe", "replay.fafreplay"])),
            None
        );
        // Only as the first argument: a replay path that happens to follow
        // the flag's spelling somewhere later is still the client.
        assert_eq!(
            run_helper_if_asked(&arguments(&["faf.exe", "x", HELPER_FLAG])),
            None
        );
    }

    #[test]
    fn a_helper_without_a_game_exits_without_showing_anything() {
        let code = run_helper_if_asked(&arguments(&["faf.exe", HELPER_FLAG]));
        assert!(matches!(code, Some(code) if code != Exit::GameEnded as i32));
    }

    /// Steam closed, or a helper that crashed, must never be why a game does
    /// not start; a game Windows refuses is not worth a second attempt.
    #[cfg(windows)]
    #[test]
    fn a_lost_helper_is_not_a_game_that_would_not_start() {
        use relay::{outcome, replies, send, Launch, Reply};

        let told = |printed: Vec<u8>| {
            let replies = replies(std::io::Cursor::new(printed)).unwrap();
            outcome(replies.recv().ok())
        };
        let lost = told(Vec::new());
        assert!(matches!(lost, Launch::HelperGone), "{lost:?}");

        let mut answer = Vec::new();
        let reason = "The requested operation requires elevation. (os error 740)";
        send(
            &mut answer,
            &Reply::Refused {
                reason: reason.into(),
            },
        )
        .unwrap();
        let refused = told(answer);
        assert!(
            matches!(&refused, Launch::Refused(told) if told == reason),
            "{refused:?}"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_helper_for_a_game_that_is_gone_says_so() {
        // Not a process id any system hands out: the largest a pid can be on
        // Linux is 2^22, and Windows ids are multiples of four.
        let code = run_helper_if_asked(&arguments(&[
            "faf.exe",
            HELPER_FLAG,
            "steam_api64.dll",
            "4194311",
        ]));
        assert_eq!(code, Some(Exit::GameGone as i32));
    }
}
