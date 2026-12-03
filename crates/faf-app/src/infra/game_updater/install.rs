//! Finishing an install once its files are in place: the engine version
//! stamped into the executable, the retail game's libraries brought across,
//! and the `fa_path.lua` the game's bootstrap reads.
//!
//! Separate from `update` because every way an install comes about (a fresh
//! update, a cached build, a replay's build) ends the same way, and that end
//! is here, once.

use std::io::{Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::content_store;
use super::rebuilt_engine;
use crate::infra::registry::{Hive, Registry, SystemRegistry};

/// Byte offsets inside `ForgedAlliance.exe` where the 4-byte little-endian
/// engine version number is stored. Mirrors `FAPatcher.version_addresses` in
/// the Python client's `fa/game_updater/patcher.py`: these must match
/// exactly or FA reports/behaves as the wrong version.
const VERSION_ADDRESSES: [u64; 3] = [0xd3d40, 0x47612d, 0x476666];

/// The retail Supreme Commander: Forged Alliance install root: where the
/// base-game `movies`, `sounds`, `fonts`, and `gamedata/*.scd` live. This is
/// **not** the FAF patch dir (`target_dir`, e.g. `.../replaydata`), which
/// only holds FAF's `.nx2` gamedata overrides and the patched executable.
///
/// Mirrors the Python client's `ForgedAlliance/app/path` setting, which
/// `writeFAPathLua` writes verbatim as `fa_path`. Getting this wrong is
/// invisible-but-crippling: the FAF init script mounts `fa_path/movies`,
/// `fa_path/sounds`, `fa_path/fonts`: point `fa_path` at the FAF patch dir
/// (which has none of those) and the game still *runs* (base unit/effect
/// blueprints come from the `.nx2` files, mounted relative to the exe), but
/// with no loading-screen movie, no audio, and broken menu fonts.
/// Confirmed live as the cause of exactly that symptom.
///
/// Resolution order: explicit `FAF_GAME_INSTALL_DIR` override → the original
/// game the player picked in Settings (`PathPreferences::original_game_dir`)
/// → the path the Java or Python client already has configured
/// ([`crate::infra::game::reference_retail_install_paths`]) → the folder GOG
/// recorded in the registry → the usual retail, GOG and Steam locations →
/// every Steam library, Steam's own folder taken from Program Files and from
/// the registry → `target_dir` as a last resort (preserves the old behaviour
/// rather than writing a knowingly bogus path when nothing is found). Every
/// candidate but the explicit override is validated by `gamedata/lua.scd`,
/// the same probe file Python's `validate_game_path` uses. The order is
/// [`retail_install_candidates`]'s.
///
/// The reference-client configs come before the guessed locations because
/// guessing only ever covers installs under `%ProgramFiles%`: a retail install
/// at, say, `C:\Games\THQ\Gas Powered Games\Supreme Commander - Forged
/// Alliance` fell through to the fallback and produced exactly the broken
/// game described above, silently. Hence the log lines: this decision is
/// otherwise invisible until someone reads a game log.
///
/// The player's own pick comes before both, because it is the only candidate
/// a player whose first FAF client is this one has (#474): neither reference
/// config exists on their machine, and a Steam library outside Program Files
/// is invisible to the guesses. That machine used to end up with nothing to
/// copy the engine's libraries from, and a game that stopped at "BugSplat.dll
/// is missing".
fn retail_install_dir(target_dir: &Path) -> PathBuf {
    retail_install_dir_with(crate::infra::paths::original_game_dir(), target_dir)
}

/// [`retail_install_dir`] with the player's pick handed in rather than read
/// from the configured paths, which are one value for the whole process.
fn retail_install_dir_with(picked: Option<PathBuf>, target_dir: &Path) -> PathBuf {
    if let Some(dir) = install_dir_override() {
        return dir;
    }
    resolve_retail_install_dir(
        retail_install_candidates(picked, &SystemRegistry),
        target_dir,
    )
}

/// `FAF_GAME_INSTALL_DIR`, a developer's switch taken as given.
fn install_dir_override() -> Option<PathBuf> {
    std::env::var("FAF_GAME_INSTALL_DIR")
        .ok()
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

/// Every place the original game may be, in the order they are tried.
///
/// Lazy past the player's pick: the reference configs, the registry and
/// Steam's library lists are only read when nothing before them was the game.
fn retail_install_candidates<'a>(
    picked: Option<PathBuf>,
    registry: &'a dyn Registry,
) -> impl Iterator<Item = PathBuf> + 'a {
    picked
        .into_iter()
        .flat_map(picked_candidates)
        .chain(std::iter::once_with(crate::infra::game::reference_retail_install_paths).flatten())
        .chain(std::iter::once_with(move || gog_registry_install_paths(registry)).flatten())
        .chain(std::iter::once_with(typical_retail_install_paths).flatten())
        .chain(std::iter::once_with(move || steam_retail_install_paths(registry)).flatten())
}

/// The folder the player picked, and the one above it.
///
/// Asked for the game's folder, people open the one holding the executable
/// they know, which is `bin`; the game's root is one level up.
fn picked_candidates(picked: PathBuf) -> Vec<PathBuf> {
    let parent = picked.parent().map(Path::to_path_buf);
    std::iter::once(picked).chain(parent).collect()
}

fn resolve_retail_install_dir(
    candidates: impl IntoIterator<Item = PathBuf>,
    target_dir: &Path,
) -> PathBuf {
    if let Some(dir) = candidates.into_iter().find(|p| is_retail_install(p)) {
        tracing::info!(path = %dir.display(), "resolved retail FA install for fa_path");
        return dir;
    }
    tracing::warn!(
        fallback = %target_dir.display(),
        "no retail FA install found: nothing to copy the engine's libraries from, and \
         fa_path falls back to the FAF patch dir, so the game will start without base \
         textures, sounds, movies or unit animations, if it starts at all. Choose the \
         original game's folder in Settings, Paths, or set FAF_GAME_INSTALL_DIR to \
         the install root holding gamedata/lua.scd."
    );
    target_dir.to_path_buf()
}

/// The probe the reference clients use to tell a real FA root from any other
/// directory: `gamedata/lua.scd` ships only with the base game, never with
/// FAF's `.nx2` overlay.
///
/// The original Supreme Commander passes that probe as well, so it is told
/// apart by its executable, the way the Java client's
/// `isGamePathValidWithErrorMessage` does: it is not the game FAF runs on,
/// and its libraries and `gamedata` are not Forged Alliance's.
fn is_retail_install(dir: &Path) -> bool {
    dir.join("gamedata").join("lua.scd").is_file()
        && !is_vanilla_install_with(dir, &VANILLA_GAME_HASHES)
}

/// SHA-256 of the original Supreme Commander's executable. The Java client's
/// `faf-client.vanillaGameHashes`, verbatim.
const VANILLA_GAME_HASHES: [&str; 1] =
    ["1AFBCD0CA85546470660FA8AC09B230E870EC65C8D1B33FEB6731BB5D4C366C5"];

/// Whether `dir/bin`'s executable is one of `hashes`. Java's choice of file:
/// `ForgedAlliance.exe` when there is one, `SupremeCommander.exe` otherwise.
/// An executable that cannot be read is not taken for the original game.
fn is_vanilla_install_with(dir: &Path, hashes: &[&str]) -> bool {
    let bin = dir.join("bin");
    let forged_alliance = bin.join("ForgedAlliance.exe");
    let exe = if forged_alliance.is_file() {
        forged_alliance
    } else {
        bin.join("SupremeCommander.exe")
    };
    let Some(hash) = executable_hash(&exe) else {
        return false;
    };
    let vanilla = hashes.iter().any(|known| known.eq_ignore_ascii_case(&hash));
    if vanilla {
        tracing::warn!(
            path = %dir.display(),
            "passed over the original Supreme Commander: FAF needs Forged Alliance"
        );
    }
    vanilla
}

/// The SHA-256 of `exe`, remembered while its size and modification time
/// stay the same.
///
/// The discovery runs on every path change and before every launch, and the
/// executable it hashes is megabytes that never change: reading it each time
/// made a settings change wait on the disk for nothing.
fn executable_hash(exe: &Path) -> Option<String> {
    use sha2::{Digest as _, Sha256};
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    use std::time::SystemTime;

    type Stamp = (PathBuf, u64, Option<SystemTime>);
    static KNOWN: OnceLock<Mutex<HashMap<Stamp, String>>> = OnceLock::new();

    let metadata = std::fs::metadata(exe).ok()?;
    let stamp: Stamp = (exe.to_path_buf(), metadata.len(), metadata.modified().ok());
    let known = KNOWN.get_or_init(Mutex::default);
    if let Some(hash) = known.lock().ok()?.get(&stamp) {
        return Some(hash.clone());
    }
    let bytes = std::fs::read(exe).ok()?;
    let hash = format!("{:x}", Sha256::digest(&bytes));
    let mut known = known.lock().ok()?;
    // A handful of installs at most; a bound in case paths keep changing.
    if known.len() >= 16 {
        known.clear();
    }
    known.insert(stamp, hash.clone());
    Some(hash)
}

/// The folder GOG installs Forged Alliance to, inside the player's GOG
/// library: its build's install directory on gogdb.org.
const GOG_FOLDER: &str = "Supreme Commander Forged Alliance";

/// Candidate retail install locations, mirroring the Python client's
/// `typicalForgedAlliancePaths` (THQ/GPG retail, bare retail, and the Steam
/// library: both `%ProgramFiles%` and `%ProgramFiles(x86)%`, since the
/// 32-bit game usually sits under the x86 tree), followed by GOG's two
/// default libraries: GOG Galaxy's `Games` folder under Program Files and
/// the offline installer's `GOG Games` at the root of the system drive.
fn typical_retail_install_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let suffixes = [
        r"THQ\Gas Powered Games\Supreme Commander - Forged Alliance",
        r"Supreme Commander - Forged Alliance",
        r"Steam\steamapps\common\Supreme Commander Forged Alliance",
    ];
    let program_files = program_files_dirs();
    for base in &program_files {
        for suffix in suffixes {
            out.push(base.join(suffix));
        }
    }
    for base in &program_files {
        out.push(base.join("GOG Galaxy").join("Games").join(GOG_FOLDER));
    }
    if let Some(drive) = std::env::var("SystemDrive")
        .ok()
        .filter(|drive| !drive.is_empty())
    {
        // `C:` alone is the current folder on that drive, not its root.
        out.push(PathBuf::from(format!(r"{drive}\GOG Games")).join(GOG_FOLDER));
    }
    out
}

/// `%ProgramFiles(x86)%` and `%ProgramFiles%`, the roots every guessed
/// location hangs off. Neither is set outside Windows, so nothing is guessed
/// there.
fn program_files_dirs() -> Vec<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles"]
        .into_iter()
        .filter_map(|var| std::env::var(var).ok())
        .filter(|base| !base.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// Forged Alliance's GOG product id: "Supreme Commander - Forged Alliance"
/// on gogdb.org, also the game inside the Supreme Commander Gold Edition
/// package.
const GOG_FORGED_ALLIANCE_ID: &str = "1444785261";

/// Where GOG lists its installed games, one subkey per product id, in
/// `HKEY_LOCAL_MACHINE`. Its installers are 32-bit, so the 64-bit registry
/// shows them under `WOW6432Node`; the plain key is a 32-bit Windows's.
const GOG_GAMES_KEYS: [&str; 2] = [
    r"SOFTWARE\WOW6432Node\GOG.com\Games",
    r"SOFTWARE\GOG.com\Games",
];

/// The folder GOG installed Forged Alliance to, from its `path` value.
///
/// A GOG install is wherever the player's library is, often on a games
/// drive, so the guesses above miss it as often as they find it; GOG writes
/// the answer down, the way Steam writes its libraries down.
fn gog_registry_install_paths(registry: &dyn Registry) -> Vec<PathBuf> {
    GOG_GAMES_KEYS
        .iter()
        .filter_map(|games| {
            registry.text(
                Hive::LocalMachine,
                &format!(r"{games}\{GOG_FORGED_ALLIANCE_ID}"),
                "path",
            )
        })
        .map(|path| PathBuf::from(path.trim()))
        .collect()
}

/// Forged Alliance in every library Steam knows about.
///
/// The guessed locations above only find the game in Steam's own folder. A
/// game this size is just as often in a second library on another drive
/// (`D:\SteamLibrary`), which no guess covers, and Steam lists every library
/// it has in `steamapps/libraryfolders.vdf` under its own folder. So that is
/// read rather than guessed at.
///
/// Steam's own folder is any of [`steam_roots`]: under Program Files, named
/// in the registry when Steam was installed anywhere else, and on Linux
/// under the home directory.
fn steam_retail_install_paths(registry: &dyn Registry) -> Vec<PathBuf> {
    let roots = steam_roots(registry);
    // The game in Steam's own folder, also when there is no library list:
    // the Java client's guess `~/.steam/steam/steamapps/common/...`.
    let mut out: Vec<PathBuf> = roots
        .iter()
        .map(|root| {
            root.join("steamapps")
                .join("common")
                .join("Supreme Commander Forged Alliance")
        })
        .collect();
    out.extend(steam_retail_install_paths_in(roots));
    out
}

/// The original game, wherever [`retail_install_dir`] would look, or `None`
/// when it is nowhere. Unlike that function it never falls back to the FAF
/// install: the Linux runtime asks whether there is a game to run at all,
/// and the install check reports where the game was found
/// (`ResolvedPaths::original_game_dir`).
pub(crate) fn find_retail_install() -> Option<PathBuf> {
    install_dir_override().or_else(|| {
        find_retail_install_with(crate::infra::paths::original_game_dir(), &SystemRegistry)
    })
}

/// [`find_retail_install`] without the override, with the pick and the
/// registry handed in.
fn find_retail_install_with(picked: Option<PathBuf>, registry: &dyn Registry) -> Option<PathBuf> {
    retail_install_candidates(picked, registry).find(|dir| is_retail_install(dir))
}

/// Refuse to start a game that would run without the original game's files.
///
/// FAF's install holds FAF's executable and Lua, nothing more. Without the
/// original game behind it, `fa_path.lua` points at FAF's own folder and the
/// game starts with no movies, no sounds and broken menu fonts, or not at
/// all for want of `BugSplat.dll`: a broken first game whose only
/// explanation is a line in the client log. Said before the launch instead,
/// with the fix.
///
/// A FAF install that is itself a full copy of the game passes, as it always
/// has: [`retail_install_dir`] falls back to it, and it holds everything.
/// Windows only, like [`require_game_libraries`]: under Wine the game may sit
/// in a prefix the client cannot look into, and the Linux runtime checks for
/// the game on its own.
pub fn require_original_game(install_dir: &Path) -> Result<(), String> {
    require_original_game_given(find_retail_install(), install_dir)
}

/// [`require_original_game`] with the discovery's answer handed in.
fn require_original_game_given(found: Option<PathBuf>, install_dir: &Path) -> Result<(), String> {
    if found.is_some() || is_retail_install(install_dir) {
        return Ok(());
    }
    Err(ORIGINAL_GAME_MISSING.to_string())
}

/// What [`require_original_game`] says. The settings row it names is the
/// one the missing-install banner opens the same picker for.
const ORIGINAL_GAME_MISSING: &str =
    "Supreme Commander: Forged Alliance was not found. FAF requires \
     Forged Alliance from Steam, GOG or disc for movies, sounds, fonts and libraries; the original \
     Supreme Commander is not sufficient. Choose its folder in Settings → Paths → Forged Alliance.";

/// Steam's own folder outside Windows: the first of [`steam_roots`] that
/// holds a library list, which is how faf-linux's `setup.sh` picks it. The
/// Linux runtime hands it to Proton and loads its overlay from it.
pub(crate) fn steam_install_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return None;
    }
    steam_roots(&SystemRegistry)
        .into_iter()
        .find(|root| root.join("steamapps").join("libraryfolders.vdf").is_file())
}

/// Where Steam names its own folder in the registry: per user (`SteamPath`,
/// which the Python client reads), then for the machine (`InstallPath`,
/// written by Steam's 32-bit installer, hence `WOW6432Node`).
const STEAM_REGISTRY: [(Hive, &str, &str); 3] = [
    (Hive::CurrentUser, r"Software\Valve\Steam", "SteamPath"),
    (
        Hive::LocalMachine,
        r"SOFTWARE\WOW6432Node\Valve\Steam",
        "InstallPath",
    ),
    (Hive::LocalMachine, r"SOFTWARE\Valve\Steam", "InstallPath"),
];

/// Where Steam itself is installed: under Program Files and wherever the
/// registry says on Windows; outside it, `~/.steam/steam` (the Java client's
/// guess), its usual target `~/.local/share/Steam`, the Flatpak's and the
/// Snap's. Each folder once: the registry usually names the Program Files
/// one again, in its own spelling.
fn steam_roots(registry: &dyn Registry) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = program_files_dirs()
        .into_iter()
        .map(|base| base.join("Steam"))
        .collect();
    roots.extend(STEAM_REGISTRY.iter().filter_map(|&(hive, key, value)| {
        let path = registry.text(hive, key, value)?;
        let path = path.trim();
        // `SteamPath` is written with forward slashes and in lower case.
        Some(PathBuf::from(if cfg!(windows) {
            path.replace('/', "\\")
        } else {
            path.to_string()
        }))
    }));
    if !cfg!(windows) {
        if let Some(dirs) = directories::BaseDirs::new() {
            let home = dirs.home_dir();
            roots.push(home.join(".steam").join("steam"));
            roots.push(home.join(".local").join("share").join("Steam"));
            roots.push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"));
            roots.push(home.join("snap/steam/common/.local/share/Steam"));
        }
    }
    let mut seen = std::collections::HashSet::new();
    roots.retain(|root| {
        let key = root
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_string();
        seen.insert(if cfg!(windows) {
            key.to_lowercase()
        } else {
            key
        })
    });
    roots
}

/// Every library a Steam folder lists. Current Steam keeps the list in
/// `steamapps`, older ones kept it in `config`; both are read, since a
/// library named twice costs one more look and a list missed costs the game.
fn steam_retail_install_paths_in(steam_roots: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    steam_roots
        .into_iter()
        .flat_map(|root| {
            [
                root.join("steamapps").join("libraryfolders.vdf"),
                root.join("config").join("libraryfolders.vdf"),
            ]
        })
        .filter_map(|list| crate::infra::game::read_small_text_file(&list))
        .flat_map(|vdf| steam_library_paths(&vdf))
        .map(|library| {
            library
                .join("steamapps")
                .join("common")
                .join("Supreme Commander Forged Alliance")
        })
        .collect()
}

/// The `"path"` of every library in a `libraryfolders.vdf`.
///
/// The file is Valve's KeyValues text: quoted keys and values in pairs,
/// braces around a nested block, `//` comments, and a backslash inside a
/// string doubled. Only the library paths matter here, so this reads the
/// pairs at any depth and keeps those, and stops short of being a parser:
/// anything it cannot make sense of is skipped rather than an error, since a
/// damaged or half-written file should cost a candidate, not the install.
fn steam_library_paths(vdf: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    // The key of the pair being read, once its value is all that is missing.
    let mut key: Option<String> = None;
    let mut chars = vdf.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            // A key followed by a block rather than a value: no pair here.
            '{' | '}' => key = None,
            '/' if chars.peek() == Some(&'/') => {
                chars.by_ref().find(|&c| c == '\n');
            }
            '"' => {
                let mut text = String::new();
                let mut closed = false;
                while let Some(c) = chars.next() {
                    match c {
                        '"' => {
                            closed = true;
                            break;
                        }
                        // Steam writes `\\` and `\"`. Anything else after a
                        // backslash was never escaped, so it stays as written.
                        '\\' => match chars.peek() {
                            Some(&next @ ('\\' | '"')) => {
                                text.push(next);
                                chars.next();
                            }
                            _ => text.push('\\'),
                        },
                        c => text.push(c),
                    }
                }
                if !closed {
                    break;
                }
                match key.take() {
                    None => key = Some(text),
                    Some(name) if name.eq_ignore_ascii_case("path") && !text.trim().is_empty() => {
                        paths.push(PathBuf::from(text));
                    }
                    Some(_) => {}
                }
            }
            _ => {}
        }
    }
    paths
}

/// Stamp `version` (little-endian, 4 bytes) into the three fixed offsets in
/// the FA executable.
///
/// Every failure here propagates: the callers use `?`. That is deliberate.
/// A half-patched or unpatched executable reports the wrong engine version,
/// which desyncs against everyone else in the lobby, so failing the update is
/// better than launching a subtly wrong game.
///
/// **The size check is load-bearing.** `Seek` past the end of a file is legal,
/// and the following write extends it, filling the gap with zero bytes. Without
/// the check, pointing this at any file smaller than the real executable (a
/// stub, a truncated download, or the `bin/<exe>` fallback below when the file
/// list shipped no executable at all) would not fail: it would silently produce
/// a corrupt multi-megabyte `ForgedAlliance.exe` in the user's install, which
/// only shows up when the game refuses to start.
///
/// The patch goes into a private copy that then replaces the executable (see
/// [`content_store::rewrite`]), not into the file itself: an executable that
/// is a hard link to a cache entry would otherwise change that entry under
/// its checksum, and a patch that fails halfway leaves the original intact.
///
/// The rebuilt engine's exe is left alone (#781): it reads the version from
/// the game files, and in its exe these offsets are machine code. See
/// [`rebuilt_engine`].
pub(super) fn patch_exe_version(exe_path: &Path, version: i32) -> Result<(), String> {
    if rebuilt_engine::is_rebuilt_engine(exe_path) {
        tracing::debug!(
            exe = %exe_path.display(),
            "not writing the version into the rebuilt engine: it reads it from the game files"
        );
        return Ok(());
    }
    let required = VERSION_ADDRESSES
        .iter()
        .copied()
        .max()
        .unwrap_or_default()
        .saturating_add(std::mem::size_of::<i32>() as u64);

    let length = std::fs::metadata(exe_path)
        .map_err(|e| format!("could not open {} for patching: {e}", exe_path.display()))?
        .len();
    if length < required {
        return Err(format!(
            "{} is {length} bytes, too small to be Forged Alliance (the version \
             offsets need at least {required}): refusing to patch it",
            exe_path.display()
        ));
    }

    let bytes = version.to_le_bytes();
    // Nearly every launch finds the stamp already there: the build has not
    // changed since the last game. Rewriting it anyway copied twelve
    // megabytes and flushed them to disk before every game, and gave the
    // executable a new modification time, which made the next checksum pass
    // read it again (see `checksums`).
    if exe_carries_version(exe_path, bytes) {
        return Ok(());
    }
    content_store::rewrite(exe_path, |file| {
        for &addr in &VERSION_ADDRESSES {
            file.seek(SeekFrom::Start(addr))
                .map_err(|e| format!("could not seek to {addr:#x}: {e}"))?;
            file.write_all(&bytes)
                .map_err(|e| format!("could not patch version at {addr:#x}: {e}"))?;
        }
        Ok(())
    })
}

/// The last step of every install pass: the retail game's own libraries into
/// the FAF `bin`, then `fa_path.lua`. One place, so the three ways an install
/// finishes (a fresh update, a cached version, a replay's version) cannot
/// disagree about either.
pub(super) fn finish_install(
    target_dir: &Path,
    featured_mod: &str,
    version: i32,
) -> Result<(), String> {
    let retail = retail_install_dir(target_dir);
    copy_retail_binaries(&retail, target_dir)?;
    write_fa_path_lua(
        target_dir,
        &retail,
        featured_mod,
        version,
        FORCE_AFFINITY.load(Ordering::Relaxed),
    )
}

/// The player's `force_affinity` preference, as the next `fa_path.lua` should
/// carry it. One value for every install pass: live games, replays, cached
/// builds, training and tutorials all finish through [`finish_install`], and
/// threading a flag through each of their call chains would say the same
/// thing many times over. The settings service sets it on load and on every
/// change, through `GameUpdaterPort::set_force_affinity`. On until then, the
/// preference's own default.
static FORCE_AFFINITY: AtomicBool = AtomicBool::new(true);

/// See [`FORCE_AFFINITY`].
pub fn set_force_affinity(enabled: bool) {
    FORCE_AFFINITY.store(enabled, Ordering::Relaxed);
}

/// The files a FAF install's `bin` needs from the game the player owns.
///
/// FAF's file list ships the patched executable and FAF's own Lua, never the
/// engine's runtime libraries: those are the retail game's, not FAF's to hand
/// out. Something has to bring them across, and on a machine where this
/// client was the first FAF client, nothing did. The game then stopped at
/// "BugSplat.dll is missing" the moment a lobby started, and installing the
/// Java client fixed it, because the Java client copies exactly these files.
/// The list and the rule (only a file the FAF install lacks) are its
/// `GameBinariesUpdateTaskImpl`.
const RETAIL_BINARIES: [&str; 13] = [
    "BsSndRpt.exe",
    "BugSplat.dll",
    "BugSplatRc.dll",
    "DbgHelp.dll",
    "GDFBinary.dll",
    "Microsoft.VC80.CRT.manifest",
    "SHSMP.DLL",
    "msvcm80.dll",
    "msvcp80.dll",
    "msvcr80.dll",
    "sx32w.dll",
    "wxmsw24u-vs80.dll",
    "zlibwapi.dll",
];

/// Copy the [`RETAIL_BINARIES`] the FAF install is missing from the retail
/// install's `bin`.
///
/// A file already in the FAF install is left alone, whatever its content: it
/// may be the one FAF shipped. Names are compared without case, both ways,
/// since a retail install copied onto a case-sensitive disk keeps whatever
/// spelling it had. Nothing to copy from is not an error here: with no retail
/// install found, `retail_dir` is the FAF install itself, and that is already
/// reported where it is resolved.
fn copy_retail_binaries(retail_dir: &Path, target_dir: &Path) -> Result<(), String> {
    if retail_dir == target_dir {
        return Ok(());
    }
    let Ok(sources) = std::fs::read_dir(retail_dir.join("bin")) else {
        return Ok(());
    };
    let target_bin = target_dir.join("bin");
    std::fs::create_dir_all(&target_bin)
        .map_err(|error| format!("could not create {}: {error}", target_bin.display()))?;
    let present: Vec<String> = std::fs::read_dir(&target_bin)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|entry| entry.file_name().to_str().map(str::to_ascii_lowercase))
                .collect()
        })
        .unwrap_or_default();
    for source in sources.flatten() {
        let file_name = source.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        let wanted = RETAIL_BINARIES
            .iter()
            .any(|binary| binary.eq_ignore_ascii_case(name));
        if !wanted {
            continue;
        }
        let destination = target_bin.join(name);
        if !present.contains(&name.to_ascii_lowercase()) {
            std::fs::copy(source.path(), &destination)
                .map_err(|error| format!("could not copy {name} from the game install: {error}"))?;
            tracing::info!(file = name, "copied a game library into the FAF install");
        }
        // A retail install copied off a disc keeps the read-only flag, and a
        // read-only file in the FAF install is one the next update cannot
        // replace. The Java client clears it for the same reason, on a file
        // copied in an earlier pass as much as on one copied now. Windows
        // only, where read-only is one attribute and not the Unix mode bits
        // the lint below is about: there is nothing to make world-writable.
        #[cfg(windows)]
        #[allow(clippy::permissions_set_readonly_false)]
        if let Ok(metadata) = std::fs::metadata(&destination) {
            let mut permissions = metadata.permissions();
            if permissions.readonly() {
                permissions.set_readonly(false);
                let _ = std::fs::set_permissions(&destination, permissions);
            }
        }
    }
    Ok(())
}

/// Refuse a FAF install the game cannot start from, saying what to do.
///
/// `ForgedAlliance.exe` needs `BugSplat.dll` before it runs a line of its
/// own, so without it the launch ends in a Windows error box naming a file
/// the player has never heard of (#474). That is the state an install is
/// left in when [`copy_retail_binaries`] had nothing to copy from: no
/// original game was found, or the one found lacks the file. Only
/// `BugSplat.dll` is looked for, as the one every report names: the rest of
/// [`RETAIL_BINARIES`] come from the same folder in the same pass.
///
/// Asked by the launch rather than made part of [`finish_install`]: a
/// staging that fails there is taken as "fetch the build instead" (see
/// `replay_version`), and fetching it again would not bring this file.
pub fn require_game_libraries(target_dir: &Path) -> Result<(), String> {
    let bin = target_dir.join("bin");
    let present = std::fs::read_dir(&bin).is_ok_and(|mut entries| {
        entries.any(|entry| {
            entry.is_ok_and(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.eq_ignore_ascii_case("BugSplat.dll"))
            })
        })
    });
    if present {
        return Ok(());
    }
    Err(format!(
        "Forged Alliance cannot start without BugSplat.dll, and {} has none. FAF copies it \
         from your Supreme Commander: Forged Alliance (not the original Supreme Commander), \
         and none with it was found. Choose its folder in Settings → Paths → Forged Alliance \
         (on Steam: steamapps\\common\\Supreme Commander Forged Alliance).",
        bin.display()
    ))
}

/// Mirrors `fa/path.py:writeFAPathLua`. Written into `target_dir` (the FAF
/// patch dir, e.g. `.../replaydata`); the FAF init script beside the exe
/// reads it to locate everything else.
///
/// `fa_path` is the **retail install root** ([`retail_install_dir`]), not
/// `target_dir`: the init script mounts `fa_path/{movies,sounds,fonts}` and
/// `fa_path/gamedata/*.scd` from it, none of which exist under the FAF patch
/// dir. This matches Python writing its `ForgedAlliance/app/path` setting
/// verbatim. (FAF's own `.nx2` gamedata overrides are mounted separately by
/// the init script, relative to the exe: `InitFileDir/../gamedata`: so
/// they keep coming from `target_dir` regardless of `fa_path`.)
///
/// `custom_vault_path` is the user's actual vault root
/// ([`documents_vault_dir`], mirroring Python's `util.VAULTS_BASE_DIR`),
/// the same root [`default_map_search_dirs`]'s first entry stages maps into,
/// so the two never diverge.
fn write_fa_path_lua(
    target_dir: &Path,
    retail_dir: &Path,
    featured_mod: &str,
    version: i32,
    force_affinity: bool,
) -> Result<(), String> {
    // Written inside a Lua string literal that FA executes on start.
    super::require_featured_mod_name(featured_mod)?;
    let vault_path = documents_vault_dir().unwrap_or_else(|| target_dir.join("vault"));
    let content = format!(
        "fa_path = \"{}\"\ncustom_vault_path = \"{}\"\nGameType = \"{featured_mod}\"\nGameVersion = \"{version}\"\nClientVersion = \"{}\"\nForceAffinity = \"{force_affinity}\"\n",
        slashed(retail_dir),
        slashed(&vault_path),
        env!("CARGO_PKG_VERSION"),
    );
    std::fs::write(target_dir.join("fa_path.lua"), content)
        .map_err(|e| format!("could not write fa_path.lua: {e}"))
}

/// The user's vault root, including a Java-client configured custom vault when
/// available. Shared by
/// [`write_fa_path_lua`] (as `custom_vault_path`) and
/// [`default_map_search_dirs`] (as its first, and primary, map search dir),
/// they must never diverge, since that's exactly the bug this fixes.
pub(super) fn documents_vault_dir() -> Option<PathBuf> {
    Some(crate::infra::faf_content::vault_dir())
}

/// A path the way FA reads it from `fa_path.lua`: forward slashes, and a Linux
/// path on the `Z:` drive Wine maps the filesystem root to.
///
/// The spelling is [`game_visible_path`]'s, so the command line and this file
/// cannot drift apart. Unlike the command line it does not wait for a launch
/// wrapper: outside Windows the only program that ever reads this file is FA
/// running under Wine.
///
/// [`game_visible_path`]: crate::infra::game::game_visible_path
fn slashed(path: &Path) -> String {
    let wine = !cfg!(windows) && !crate::infra::game::is_native_linux_rebuilt_active();
    slashed_for(path, wine)
}

fn slashed_for(path: &Path, wine: bool) -> String {
    crate::infra::game::game_visible_path(path, wine).replace('\\', "/")
}

/// Rewrite `fa_path` and `custom_vault_path` inside `target_dir/fa_path.lua`
/// for the specified runtime (`wine = true` for `Z:/...` paths under Wine,
/// `wine = false` for native Windows/Linux paths).
pub(crate) fn rewrite_fa_path_lua_paths(target_dir: &Path, wine: bool) -> Result<(), String> {
    let lua_path = target_dir.join("fa_path.lua");
    let Ok(contents) = std::fs::read_to_string(&lua_path) else {
        return Ok(());
    };
    let retail = retail_install_dir(target_dir);
    let vault_path = documents_vault_dir().unwrap_or_else(|| target_dir.join("vault"));
    let fa_line = format!("fa_path = \"{}\"", slashed_for(&retail, wine));
    let vault_line = format!("custom_vault_path = \"{}\"", slashed_for(&vault_path, wine));
    let updated: Vec<String> = contents
        .lines()
        .map(|line| {
            if line.starts_with("fa_path = ") {
                fa_line.clone()
            } else if line.starts_with("custom_vault_path = ") {
                vault_line.clone()
            } else {
                line.to_string()
            }
        })
        .collect();
    let mut out = updated.join("\n");
    if contents.ends_with('\n') {
        out.push('\n');
    }
    std::fs::write(&lua_path, out).map_err(|e| format!("could not update fa_path.lua: {e}"))
}

/// Whether every one of the version offsets in `exe_path` already holds
/// `bytes`. A file that cannot be read does not, so the caller goes on to
/// patch it and reports whatever is wrong with it.
fn exe_carries_version(exe_path: &Path, bytes: [u8; 4]) -> bool {
    use std::io::Read as _;
    let Ok(mut file) = std::fs::File::open(exe_path) else {
        return false;
    };
    VERSION_ADDRESSES.iter().all(|&addr| {
        let mut found = [0_u8; 4];
        file.seek(SeekFrom::Start(addr)).is_ok()
            && file.read_exact(&mut found).is_ok()
            && found == bytes
    })
}

/// Read the 4-byte engine version stamped into `ForgedAlliance.exe` at `0xd3d40`.
pub fn read_exe_version(exe_path: &Path) -> Option<i32> {
    use std::io::Read as _;
    let mut file = std::fs::File::open(exe_path).ok()?;
    let length = file.metadata().ok()?.len();
    let min_len = VERSION_ADDRESSES[0] + 4;
    if length < min_len {
        return None;
    }
    file.seek(SeekFrom::Start(VERSION_ADDRESSES[0])).ok()?;
    let mut buf = [0u8; 4];
    file.read_exact(&mut buf).ok()?;
    let ver = i32::from_le_bytes(buf);
    if (3000..=10000).contains(&ver) {
        Some(ver)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;

    use crate::infra::game_updater::content_store::link_into;
    use crate::infra::game_updater::test_support::put_in_store;

    #[test]
    fn patches_all_three_version_offsets_little_endian() {
        let dir = std::env::temp_dir().join(format!("forge-patch-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fake.exe");
        // Large enough to cover the highest offset (0x47612d) plus 4 bytes.
        std::fs::write(&path, vec![0u8; 0x476670]).unwrap();

        patch_exe_version(&path, 3828).expect("should patch");

        let mut file = std::fs::File::open(&path).unwrap();
        for &addr in &VERSION_ADDRESSES {
            let mut buf = [0u8; 4];
            file.seek(SeekFrom::Start(addr)).unwrap();
            file.read_exact(&mut buf).unwrap();
            assert_eq!(i32::from_le_bytes(buf), 3828, "offset {addr:#x}");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #781: the version offsets are machine code in the rebuilt engine's exe,
    /// so it comes out of the update byte for byte as it went in, small or
    /// large. An exe whose product name is the original's is still patched.
    #[test]
    fn leaves_the_rebuilt_engine_exactly_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        for (product, size) in [("faf-re", 0usize), ("faf-re", 0x476670)] {
            let mut exe = rebuilt_engine::test_executable(Some(product), true);
            exe.resize(exe.len().max(size), 0);
            let path = dir.path().join("ForgedAlliance.exe");
            std::fs::write(&path, &exe).unwrap();
            patch_exe_version(&path, 3838).expect("nothing to do is not a failure");
            assert_eq!(std::fs::read(&path).unwrap(), exe);
        }

        let mut original =
            rebuilt_engine::test_executable(Some("Supreme Commander Forged Alliance"), false);
        original.resize(0x476670, 0);
        let path = dir.path().join("original.exe");
        std::fs::write(&path, &original).unwrap();
        patch_exe_version(&path, 3838).unwrap();
        assert_eq!(read_exe_version(&path), Some(3838));
    }

    #[test]
    fn refuses_to_patch_a_file_too_small_to_be_the_executable() {
        // The regression this guards: seeking past the end of a short file and
        // writing is legal, and would leave a zero-filled 4.6 MB "executable"
        // behind rather than reporting a problem.
        let dir = std::env::temp_dir().join(format!("forge-patch-small-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("stub.exe");
        std::fs::write(&path, b"not really an executable").unwrap();

        let error = patch_exe_version(&path, 3828).expect_err("a stub must not be patched");
        assert!(error.contains("too small"), "{error}");
        assert_eq!(
            std::fs::metadata(&path).unwrap().len(),
            24,
            "the file must be left exactly as it was"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_retail_root_outside_the_guessed_locations_still_wins_over_the_fallback() {
        // The shape of the install this fixes: the right THQ layout, but
        // under `C:\Games`, so `typical_retail_install_paths` never sees it.
        // Before the reference configs were consulted this fell straight
        // through to `target_dir` and the game launched with no base content.
        let temp = tempfile::tempdir().unwrap();
        let retail = temp
            .path()
            .join("Games/THQ/Supreme Commander - Forged Alliance");
        std::fs::create_dir_all(retail.join("gamedata")).unwrap();
        std::fs::write(retail.join("gamedata").join("lua.scd"), b"base game").unwrap();

        let patch_dir = temp.path().join("FAForever/replaydata");
        let guessed_but_absent = temp.path().join("Program Files/THQ/SCFA");

        assert_eq!(
            resolve_retail_install_dir([guessed_but_absent, retail.clone()], &patch_dir),
            retail,
            "the first candidate that actually holds gamedata/lua.scd must win"
        );
    }

    #[test]
    fn the_faf_patch_dir_is_only_a_last_resort() {
        // It has `gamedata/*.nx2` but no `.scd`, so it must never satisfy the
        // probe: reaching it means we knowingly write a degraded `fa_path`,
        // which is what the warning in `resolve_retail_install_dir` is for.
        let temp = tempfile::tempdir().unwrap();
        let patch_dir = temp.path().join("replaydata");
        std::fs::create_dir_all(patch_dir.join("gamedata")).unwrap();
        std::fs::write(patch_dir.join("gamedata").join("units.nx2"), b"overlay").unwrap();

        assert!(!is_retail_install(&patch_dir));
        assert_eq!(
            resolve_retail_install_dir([patch_dir.clone()], &patch_dir),
            patch_dir
        );
    }

    /// The reported bug: a player whose first FAF client was this one got
    /// "BugSplat.dll is missing" on joining a lobby, because nothing brought
    /// the retail game's libraries into the FAF install. Installing the Java
    /// client fixed it, since that is what the Java client does.
    #[test]
    fn the_retail_games_libraries_are_copied_into_the_faf_install() {
        let temp = tempfile::tempdir().unwrap();
        let retail = temp.path().join("retail");
        let faf = temp.path().join("faf");
        std::fs::create_dir_all(retail.join("bin")).unwrap();
        std::fs::create_dir_all(faf.join("bin")).unwrap();
        std::fs::write(retail.join("bin").join("BugSplat.dll"), b"retail bugsplat").unwrap();
        std::fs::write(retail.join("bin").join("shsmp.dll"), b"retail shsmp").unwrap();
        std::fs::write(retail.join("bin").join("msvcr80.dll"), b"retail crt").unwrap();
        std::fs::write(retail.join("bin").join("SupremeCommander.exe"), b"not ours").unwrap();
        // Already in the FAF install, possibly FAF's own: left as it is.
        std::fs::write(faf.join("bin").join("MSVCR80.dll"), b"faf crt").unwrap();

        copy_retail_binaries(&retail, &faf).unwrap();

        let read = |name: &str| std::fs::read(faf.join("bin").join(name)).ok();
        assert_eq!(
            read("BugSplat.dll").as_deref(),
            Some(&b"retail bugsplat"[..])
        );
        assert_eq!(read("shsmp.dll").as_deref(), Some(&b"retail shsmp"[..]));
        assert_eq!(read("MSVCR80.dll").as_deref(), Some(&b"faf crt"[..]));
        assert_eq!(
            read("SupremeCommander.exe"),
            None,
            "only the listed libraries"
        );
        let names = std::fs::read_dir(faf.join("bin")).unwrap().count();
        assert_eq!(names, 3, "no second spelling of a file already there");
    }

    /// Issue #474: a new player picks Steam's Forged Alliance, the client
    /// redirects the setting to its own copy and remembers the original. That
    /// remembered install is where the libraries must come from, wherever it
    /// is: before, it was "found again" only if it happened to sit in one of
    /// the guessed locations, and the first game stopped at "BugSplat.dll is
    /// missing".
    #[test]
    fn the_original_game_the_player_picked_is_where_the_libraries_come_from() {
        let temp = tempfile::tempdir().unwrap();
        let picked = temp
            .path()
            .join("E/Games/steamapps/common/Supreme Commander Forged Alliance");
        std::fs::create_dir_all(picked.join("gamedata")).unwrap();
        std::fs::create_dir_all(picked.join("bin")).unwrap();
        std::fs::write(picked.join("gamedata").join("lua.scd"), b"base game").unwrap();
        std::fs::write(picked.join("bin").join("BugSplat.dll"), b"retail bugsplat").unwrap();
        let faf = temp.path().join("ProgramData/FAForever");
        std::fs::create_dir_all(faf.join("bin")).unwrap();

        let retail = retail_install_dir_with(Some(picked.clone()), &faf);
        assert_eq!(retail, picked);
        copy_retail_binaries(&retail, &faf).unwrap();
        assert!(faf.join("bin").join("BugSplat.dll").is_file());

        // A remembered install that has since gone is passed over, not used.
        let uninstalled = temp.path().join("uninstalled");
        assert_ne!(
            retail_install_dir_with(Some(uninstalled.clone()), &faf),
            uninstalled
        );
    }

    /// The shape `steamapps/libraryfolders.vdf` has had since 2021, trimmed
    /// from a real one: Steam's own folder, then a second library on another
    /// drive, each with the apps it holds (9420 is Forged Alliance).
    const LIBRARY_FOLDERS: &str = r#""libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"label"		""
		"contentid"		"5170145960380766423"
		"totalsize"		"0"
		"update_clean_bytes_tally"		"104950392"
		"time_last_update_verified"		"1727000000"
		"apps"
		{
			"228980"		"411823519"
		}
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"
		"label"		""
		"contentid"		"8723412347812340912"
		"totalsize"		"1000203087872"
		"update_clean_bytes_tally"		"5426358291"
		"time_last_update_verified"		"1727000000"
		"apps"
		{
			"9420"		"5426358291"
		}
	}
}
"#;

    #[test]
    fn every_library_steam_lists_is_read() {
        assert_eq!(
            steam_library_paths(LIBRARY_FOLDERS),
            vec![
                PathBuf::from(r"C:\Program Files (x86)\Steam"),
                PathBuf::from(r"D:\SteamLibrary"),
            ]
        );
    }

    #[test]
    fn a_damaged_library_list_costs_candidates_not_the_install() {
        assert!(steam_library_paths("").is_empty());
        // Cut off mid-write.
        assert!(
            steam_library_paths("\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"").is_empty()
        );
        // A value that happens to read "path" is a value, not a key.
        assert!(steam_library_paths(r#""label" "path" "contentid" "1""#).is_empty());
        // A comment, and a backslash nobody escaped, are both survivable.
        assert_eq!(
            steam_library_paths("// edited by hand\n\"path\" \"F:\\Steam\""),
            vec![PathBuf::from(r"F:\Steam")]
        );
    }

    /// The common case none of the guessed locations covers: Steam itself
    /// under Program Files, the game in a second library on another drive.
    #[test]
    fn a_steam_library_on_another_drive_is_found() {
        let temp = tempfile::tempdir().unwrap();
        let steam = temp.path().join("Program Files (x86)/Steam");
        let library = temp.path().join("D/SteamLibrary");
        let game = library.join("steamapps/common/Supreme Commander Forged Alliance");
        std::fs::create_dir_all(game.join("gamedata")).unwrap();
        std::fs::write(game.join("gamedata").join("lua.scd"), b"base game").unwrap();
        std::fs::create_dir_all(steam.join("steamapps")).unwrap();
        // Written the way Steam writes it, every backslash doubled.
        let quoted =
            |path: &Path| format!("\"{}\"", path.display().to_string().replace('\\', r"\\"));
        std::fs::write(
            steam.join("steamapps").join("libraryfolders.vdf"),
            format!(
                "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t{}\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t{}\n\t}}\n}}\n",
                quoted(&steam),
                quoted(&library),
            ),
        )
        .unwrap();
        let patch_dir = temp.path().join("FAForever");

        assert_eq!(
            resolve_retail_install_dir(steam_retail_install_paths_in([steam]), &patch_dir),
            game
        );
    }

    /// A Forged Alliance root with the probe file, at `dir`.
    fn a_retail_install(dir: &Path) {
        std::fs::create_dir_all(dir.join("gamedata")).unwrap();
        std::fs::write(dir.join("gamedata").join("lua.scd"), b"base game").unwrap();
    }

    /// A Steam library list naming `libraries`, written the way Steam writes
    /// it, every backslash doubled.
    fn a_library_list(steam: &Path, libraries: &[&Path]) {
        let entries: String = libraries
            .iter()
            .enumerate()
            .map(|(index, library)| {
                let quoted = library.display().to_string().replace('\\', r"\\");
                format!("\t\"{index}\"\n\t{{\n\t\t\"path\"\t\t\"{quoted}\"\n\t}}\n")
            })
            .collect();
        std::fs::create_dir_all(steam.join("steamapps")).unwrap();
        std::fs::write(
            steam.join("steamapps").join("libraryfolders.vdf"),
            format!("\"libraryfolders\"\n{{\n{entries}}}\n"),
        )
        .unwrap();
    }

    /// Steam installed somewhere other than Program Files is named only in
    /// the registry, and its libraries are read from there as from any
    /// other Steam folder.
    #[test]
    fn a_steam_installed_outside_program_files_is_found_through_the_registry() {
        use crate::infra::registry::fake::FakeRegistry;
        let temp = tempfile::tempdir().unwrap();
        let steam = temp.path().join("Games").join("Steam");
        let library = temp.path().join("Library");
        let game = library
            .join("steamapps")
            .join("common")
            .join("Supreme Commander Forged Alliance");
        a_retail_install(&game);
        a_library_list(&steam, &[steam.as_path(), library.as_path()]);
        // `SteamPath` is written with forward slashes.
        let registry = FakeRegistry::default().with(
            Hive::CurrentUser,
            r"Software\Valve\Steam",
            "SteamPath",
            &steam.display().to_string().replace('\\', "/"),
        );

        assert!(steam_roots(&registry).contains(&steam));
        let candidates = steam_retail_install_paths(&registry);
        assert!(candidates.contains(&game), "{candidates:?}");
        // Without the registry entry that library is nowhere in the list.
        assert!(!steam_retail_install_paths(&FakeRegistry::default()).contains(&game));
    }

    /// Steam's machine-wide entry is read as well, and a folder the registry
    /// names twice, in two spellings, is read once.
    #[cfg(windows)]
    #[test]
    fn steams_machine_entry_counts_and_one_folder_is_one_root() {
        use crate::infra::registry::fake::FakeRegistry;
        let steam = r"E:\Apps\Steam";
        let registry = FakeRegistry::default()
            .with(
                Hive::CurrentUser,
                r"Software\Valve\Steam",
                "SteamPath",
                "e:/apps/steam",
            )
            .with(
                Hive::LocalMachine,
                r"SOFTWARE\WOW6432Node\Valve\Steam",
                "InstallPath",
                steam,
            );
        let roots = steam_roots(&registry);
        let named = roots
            .iter()
            .filter(|root| root.to_string_lossy().eq_ignore_ascii_case(steam))
            .count();
        assert_eq!(named, 1, "{roots:?}");
    }

    /// GOG writes down where it installed each game, under the game's product
    /// id; Forged Alliance's is read from there, wherever the library is.
    #[test]
    fn gogs_record_of_forged_alliance_is_a_candidate() {
        use crate::infra::registry::fake::FakeRegistry;
        let temp = tempfile::tempdir().unwrap();
        let game = temp.path().join("GOG Library").join(GOG_FOLDER);
        a_retail_install(&game);
        let registry = FakeRegistry::default().with(
            Hive::LocalMachine,
            r"SOFTWARE\WOW6432Node\GOG.com\Games\1444785261",
            "path",
            &game.display().to_string(),
        );

        assert_eq!(
            gog_registry_install_paths(&registry),
            std::slice::from_ref(&game)
        );
        let patch_dir = temp.path().join("FAForever");
        assert_eq!(
            resolve_retail_install_dir(gog_registry_install_paths(&registry), &patch_dir),
            game
        );
        // Another GOG game is not taken for it.
        let other = FakeRegistry::default().with(
            Hive::LocalMachine,
            r"SOFTWARE\WOW6432Node\GOG.com\Games\1158031056",
            "path",
            &game.display().to_string(),
        );
        assert!(gog_registry_install_paths(&other).is_empty());
    }

    /// The player's pick first, GOG's record before the guesses, Steam's
    /// libraries last: what GOG wrote down beats any guess.
    #[test]
    fn the_candidates_come_in_the_documented_order() {
        use crate::infra::registry::fake::FakeRegistry;
        let temp = tempfile::tempdir().unwrap();
        let picked = temp.path().join("Picked");
        let gog = temp.path().join("GOG").join(GOG_FOLDER);
        let steam = temp.path().join("Steam");
        let registry = FakeRegistry::default()
            .with(
                Hive::LocalMachine,
                r"SOFTWARE\WOW6432Node\GOG.com\Games\1444785261",
                "path",
                &gog.display().to_string(),
            )
            .with(
                Hive::CurrentUser,
                r"Software\Valve\Steam",
                "SteamPath",
                &steam.display().to_string(),
            );
        let steam_game = steam
            .join("steamapps")
            .join("common")
            .join("Supreme Commander Forged Alliance");

        let candidates: Vec<PathBuf> =
            retail_install_candidates(Some(picked.clone()), &registry).collect();
        let at = |path: &Path| candidates.iter().position(|candidate| candidate == path);
        assert_eq!(at(&picked), Some(0));
        let (gog_at, steam_at) = (at(&gog).unwrap(), at(&steam_game).unwrap());
        assert!(gog_at < steam_at, "{candidates:?}");
    }

    /// Asked for the game's folder, a player who opens `bin` still gets the
    /// game: its root is the folder above.
    #[test]
    fn a_picked_bin_folder_finds_the_game_above_it() {
        let temp = tempfile::tempdir().unwrap();
        let game = temp.path().join("Supreme Commander Forged Alliance");
        a_retail_install(&game);
        std::fs::create_dir_all(game.join("bin")).unwrap();
        let faf = temp.path().join("FAForever");

        assert_eq!(retail_install_dir_with(Some(game.join("bin")), &faf), game);
    }

    /// No original game: the launch is refused with the way to fix it,
    /// unless the FAF install is itself a full copy of the game.
    #[test]
    fn a_launch_without_the_original_game_is_refused_with_the_fix() {
        let temp = tempfile::tempdir().unwrap();
        let faf = temp.path().join("FAForever");
        std::fs::create_dir_all(faf.join("bin")).unwrap();

        let error = require_original_game_given(None, &faf).expect_err("no original game");
        assert!(
            error.contains("Settings → Paths → Forged Alliance"),
            "{error}"
        );
        assert!(
            error.contains("not sufficient"),
            "names the base game it is not: {error}"
        );
        assert!(error.contains("Settings"), "{error}");
        require_original_game_given(Some(temp.path().join("game")), &faf).unwrap();

        a_retail_install(&faf);
        require_original_game_given(None, &faf).unwrap();
    }

    /// The remembered hash follows the file: a changed executable is hashed
    /// again rather than answered from memory.
    #[test]
    fn a_changed_executable_is_hashed_again() {
        use sha2::{Digest as _, Sha256};
        let temp = tempfile::tempdir().unwrap();
        let exe = temp.path().join("SupremeCommander.exe");
        std::fs::write(&exe, b"first").unwrap();
        assert_eq!(
            executable_hash(&exe),
            Some(format!("{:x}", Sha256::digest(b"first")))
        );
        std::fs::write(&exe, b"second build").unwrap();
        assert_eq!(
            executable_hash(&exe),
            Some(format!("{:x}", Sha256::digest(b"second build")))
        );
        assert_eq!(executable_hash(&temp.path().join("missing.exe")), None);
    }

    /// When nothing could be copied, the game cannot start, and the player
    /// should hear why from the client rather than from a Windows error box.
    #[test]
    fn a_faf_install_without_the_games_libraries_says_what_to_do() {
        let temp = tempfile::tempdir().unwrap();
        let faf = temp.path().join("FAForever");
        std::fs::create_dir_all(faf.join("bin")).unwrap();
        std::fs::write(faf.join("bin").join("ForgedAlliance.exe"), b"patched").unwrap();

        let error = require_game_libraries(&faf).expect_err("BugSplat.dll is missing");
        assert!(error.contains("BugSplat.dll"), "{error}");
        assert!(
            error.contains("Settings"),
            "the fix belongs in the message: {error}"
        );

        // Whatever its spelling, once it is there the install can start.
        std::fs::write(faf.join("bin").join("bugsplat.dll"), b"copied").unwrap();
        require_game_libraries(&faf).unwrap();
    }

    /// The original Supreme Commander has a `gamedata/lua.scd` too. The Java
    /// client tells it apart by its executable's hash, and so does this, so a
    /// player who owns both and picks the wrong one is not handed its files.
    #[test]
    fn the_original_supreme_commander_is_not_taken_for_forged_alliance() {
        use sha2::{Digest as _, Sha256};
        let temp = tempfile::tempdir().unwrap();
        let vanilla = temp.path().join("Supreme Commander");
        std::fs::create_dir_all(vanilla.join("gamedata")).unwrap();
        std::fs::create_dir_all(vanilla.join("bin")).unwrap();
        std::fs::write(vanilla.join("gamedata").join("lua.scd"), b"base game").unwrap();
        std::fs::write(vanilla.join("bin").join("SupremeCommander.exe"), b"vanilla").unwrap();
        let hash = format!("{:x}", Sha256::digest(b"vanilla"));

        assert!(is_vanilla_install_with(&vanilla, &[hash.as_str()]));
        assert!(!is_vanilla_install_with(&vanilla, &VANILLA_GAME_HASHES));
        // As in Java, a ForgedAlliance.exe beside it is the file looked at.
        std::fs::write(vanilla.join("bin").join("ForgedAlliance.exe"), b"patched").unwrap();
        assert!(!is_vanilla_install_with(&vanilla, &[hash.as_str()]));
    }

    /// The Java client clears the read-only flag on every library it handles,
    /// not only on the ones it has just copied: a file left read-only by an
    /// earlier copy would otherwise stay that way for good.
    #[cfg(windows)]
    #[test]
    #[allow(clippy::permissions_set_readonly_false)]
    fn a_library_copied_earlier_loses_its_read_only_flag_too() {
        let temp = tempfile::tempdir().unwrap();
        let retail = temp.path().join("retail");
        std::fs::create_dir_all(retail.join("bin")).unwrap();
        std::fs::write(retail.join("bin").join("BugSplat.dll"), b"retail").unwrap();
        let faf = temp.path().join("faf");
        std::fs::create_dir_all(faf.join("bin")).unwrap();
        let earlier = faf.join("bin").join("BugSplat.dll");
        std::fs::write(&earlier, b"copied before").unwrap();
        let mut permissions = std::fs::metadata(&earlier).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&earlier, permissions).unwrap();

        copy_retail_binaries(&retail, &faf).unwrap();

        assert!(!std::fs::metadata(&earlier)
            .unwrap()
            .permissions()
            .readonly());
        assert_eq!(std::fs::read(&earlier).unwrap(), b"copied before");
    }

    #[test]
    fn no_retail_install_means_nothing_to_copy() {
        let temp = tempfile::tempdir().unwrap();
        let faf = temp.path().join("faf");
        std::fs::create_dir_all(faf.join("bin")).unwrap();
        std::fs::write(faf.join("bin").join("BugSplat.dll"), b"faf").unwrap();

        // The fallback when no retail install is found is the FAF install itself.
        copy_retail_binaries(&faf, &faf).unwrap();
        // And a retail path without a bin folder is not an error either.
        copy_retail_binaries(&temp.path().join("missing"), &faf).unwrap();

        assert_eq!(std::fs::read_dir(faf.join("bin")).unwrap().count(), 1);
    }

    #[test]
    fn fa_path_lua_names_a_linux_path_on_wines_z_drive() {
        // Spelled out rather than built with `slashed`, so the test fails if
        // the translation does.
        let steam = Path::new(
            "/home/player/.local/share/Steam/steamapps/common/Supreme Commander Forged Alliance",
        );
        let expected = if cfg!(windows) {
            "/home/player/.local/share/Steam/steamapps/common/Supreme Commander Forged Alliance"
        } else {
            "Z:/home/player/.local/share/Steam/steamapps/common/Supreme Commander Forged Alliance"
        };
        assert_eq!(slashed(steam), expected);
        // A Windows path keeps its drive and only turns its separators.
        assert_eq!(slashed(Path::new(r"C:\Games\FA")), "C:/Games/FA");
    }

    #[test]
    fn fa_path_lua_carries_a_disabled_affinity_as_the_string_false() {
        let dir = tempfile::tempdir().unwrap();
        write_fa_path_lua(dir.path(), &dir.path().join("retail"), "faf", 3840, false)
            .expect("should write");
        let content = std::fs::read_to_string(dir.path().join("fa_path.lua")).unwrap();
        assert!(content.contains("ForceAffinity = \"false\""), "{content}");
    }

    #[test]
    fn writes_fa_path_lua_with_expected_fields() {
        let dir = std::env::temp_dir().join(format!("forge-lua-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let retail = dir.join("retail-install");
        write_fa_path_lua(&dir, &retail, "ladder1v1", 3684, true).expect("should write");
        let content = std::fs::read_to_string(dir.join("fa_path.lua")).unwrap();

        assert!(content.contains("GameType = \"ladder1v1\""));
        assert!(content.contains("GameVersion = \"3684\""));
        // A string: FAF's init script tests `ForceAffinity == "true"`, which
        // a bare Lua `true` never equals.
        assert!(content.contains("ForceAffinity = \"true\""));
        assert!(!content.contains('\\'), "paths must use forward slashes");
        // fa_path must be the retail install root, never the FAF patch dir,
        // the game mounts movies/sounds/fonts from it (the bug this guards).
        assert!(
            content.contains(&format!("fa_path = \"{}\"", slashed(&retail))),
            "fa_path should be the retail install dir: {content}",
        );
        assert!(
            !content.contains(&format!("fa_path = \"{}/bin\"", slashed(&dir))),
            "fa_path must not point at the FAF patch dir's bin: {content}",
        );
        // Only meaningful on a host that can resolve a Documents dir (not
        // every CI runner can): where it does, `write_fa_path_lua` must use
        // it rather than falling back to the never-populated
        // `target_dir/vault` (the bug this test guards).
        if let Some(vault_dir) = documents_vault_dir() {
            assert!(
                content.contains(&format!("custom_vault_path = \"{}\"", slashed(&vault_dir))),
                "custom_vault_path should be the user's real vault root ({}): {content}",
                slashed(&vault_dir),
            );
            assert!(
                !content.contains(&format!(
                    "custom_vault_path = \"{}",
                    slashed(&dir.join("vault"))
                )),
                "custom_vault_path must not point at an unpopulated target_dir/vault: {content}",
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn patching_a_staged_executable_leaves_the_cached_entry_alone() {
        let temp = tempfile::tempdir().unwrap();
        let cache = temp.path().join("cache");
        let exe = vec![0u8; 0x476670];
        let md5 = put_in_store(&cache, "bin", &exe);
        let entry = cache.join("bin").join(&md5);
        // Linked rather than copied, as a staged non-executable file is: the
        // patch must still not reach through to the store.
        let staged = temp.path().join("replaydata").join("bin").join("game.exe");
        link_into(&entry, &md5, &staged).unwrap();

        patch_exe_version(&staged, 3838).unwrap();

        assert_eq!(read_exe_version(&staged), Some(3838));
        assert_eq!(std::fs::read(&entry).unwrap(), exe);
    }

    /// The executable already carries the build, which is nearly every
    /// launch: it is left exactly as it is. It used to be copied, patched
    /// with the same bytes and flushed to disk before every game.
    #[test]
    fn an_executable_already_stamped_is_not_written_again() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("ForgedAlliance.exe");
        std::fs::write(&path, vec![0u8; 0x476670]).unwrap();
        patch_exe_version(&path, 3838).unwrap();
        let stamped = std::fs::metadata(&path).unwrap().modified().unwrap();

        // Long enough apart for any file system's timestamps to tell.
        std::thread::sleep(std::time::Duration::from_millis(1_100));
        patch_exe_version(&path, 3838).unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            stamped,
            "the same stamp must not rewrite the file"
        );

        patch_exe_version(&path, 3839).unwrap();
        assert_eq!(read_exe_version(&path), Some(3839), "a new build still is");
    }
}
