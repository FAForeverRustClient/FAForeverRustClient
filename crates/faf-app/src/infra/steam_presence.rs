//! Steam's "playing Supreme Commander: Forged Alliance", for exactly as long as
//! a game runs (issue 364).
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
//! Windows and Linux, the two desktop platforms this client is released for.
//! Android has no Steam, so there the helper has nothing to load and says so.
//! On Linux the game runs through Wine or Proton but the library is the native
//! one, and it talks to the native Steam client, which does not mind that app
//! 9420 is a Windows game: ownership is what it checks. The process watched
//! there is the one the launch wrapper started, the same one the launcher
//! already waits on to notice the game ending.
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

/// Show the game running as `game_pid` on Steam until it exits.
///
/// Returns at once. The helper ends by itself when the game does, so nothing
/// has to stop it, and what it reported is logged when it has gone.
pub(crate) fn start(game_pid: u32) {
    let Some(mut command) = helper_command() else {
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
    tokio::spawn(async move { log_end(child.wait_with_output().await) });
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
/// status; the rest are the reasons it could not, each where it can happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
enum Exit {
    GameEnded = 0,
    #[cfg(any(windows, target_os = "linux"))]
    Usage = 2,
    #[cfg(any(windows, target_os = "linux"))]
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
}

#[cfg(not(any(windows, target_os = "linux")))]
mod helper {
    use super::{report, Exit};

    pub(super) fn run(_arguments: &[String]) -> i32 {
        report("Steam status is only available on Windows and Linux");
        Exit::Unsupported as i32
    }
}

/// The two things the helper needs from the operating system: a library loaded
/// at runtime, and a process it did not start to watch.
#[cfg(windows)]
mod system {
    use std::ffi::{c_char, c_void, CStr};

    use crate::infra::windows_process::{wide, Process};

    type Handle = isize;

    extern "system" {
        fn LoadLibraryW(file_name: *const u16) -> Handle;
        fn GetProcAddress(module: Handle, name: *const c_char) -> *mut c_void;
    }

    /// The game, by handle. Holding the handle from the start means a process
    /// id reused by something else later cannot keep the status alive.
    pub(super) struct Game(Process);

    impl Game {
        pub(super) fn open(pid: u32) -> Option<Self> {
            Process::open(pid).ok().map(Self)
        }

        pub(super) fn still_running_after(&self, milliseconds: u32) -> bool {
            self.0.still_running_after(milliseconds)
        }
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

    #[cfg(any(windows, target_os = "linux"))]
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
