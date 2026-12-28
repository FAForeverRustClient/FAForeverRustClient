//! Windows resources of the executable: the client icon and the version
//! information Explorer shows, as the Tauri bundle gives its executable.
//!
//! The icon is resource 1, the one GPUI loads for its windows' title bar and
//! taskbar button. GPUI embeds its own manifest (common controls, DPI
//! awareness), so none is added here.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

#[path = "build/catalogs.rs"]
mod catalogs;
#[path = "build/shaders.rs"]
mod shaders;

fn main() {
    catalogs::generate();
    shaders::generate();
    println!("cargo:rerun-if-changed=build.rs");
    flags();
    settings_keys();
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // The Windows UI runs on the executable's main stack. A populated
    // vault exceeded the default 1 MiB in a debug build. Reserve 8 MiB
    // (committed on demand) for nested GPUI layout and window callbacks.
    match env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => println!("cargo:rustc-link-arg-bin=faf-gpui=/STACK:8388608"),
        Ok("gnu") => println!("cargo:rustc-link-arg-bin=faf-gpui=-Wl,--stack,8388608"),
        _ => {}
    }
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("set by Cargo"));
    let icon = manifest_dir.join("../src-tauri/icons/icon.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let icon = fs::canonicalize(&icon).expect("the client icon in src-tauri/icons");

    let version = env::var("CARGO_PKG_VERSION").expect("set by Cargo");
    let numbers: Vec<u16> = version
        .split(['.', '-', '+'])
        .take(3)
        .map(|part| part.parse().unwrap_or(0))
        .collect();
    let number = |index: usize| numbers.get(index).copied().unwrap_or(0);
    let comma = format!("{},{},{},0", number(0), number(1), number(2));

    let mut script = String::new();
    // Backslashes doubled: the resource compiler reads C-style strings.
    let icon_path = icon
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .replace('\\', "\\\\");
    let _ = writeln!(script, "1 ICON \"{icon_path}\"");
    let _ = write!(
        script,
        r#"1 VERSIONINFO
FILEVERSION {comma}
PRODUCTVERSION {comma}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "FAForever Client"
      VALUE "ProductName", "FAForever Client"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "InternalName", "faf-gpui"
      VALUE "OriginalFilename", "faf-gpui.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("set by Cargo"));
    let script_path = out_dir.join("faf-gpui.rc");
    fs::write(&script_path, script).expect("write the resource script");
    embed_resource::compile(&script_path, embed_resource::NONE)
        .manifest_optional()
        .expect("compile the Windows resources");
}

/// The web client's country flags (`ui/public/flags`), embedded as a table
/// of lowercase codes and PNG bytes for `src/flags.rs`, so chat and player
/// lists draw the same pictures.
fn flags() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("set by Cargo"));
    let dir = manifest_dir.join("../ui/public/flags");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut entries: Vec<(String, PathBuf)> = fs::read_dir(&dir)
        .map(|read| {
            read.filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "png"))
                .filter_map(|path| {
                    let code = path.file_stem()?.to_str()?.to_ascii_lowercase();
                    Some((code, fs::canonicalize(&path).ok()?))
                })
                .collect()
        })
        .unwrap_or_default();
    entries.sort();
    let mut table = String::from("pub(crate) static FLAGS: &[(&str, &[u8])] = &[\n");
    for (code, path) in entries {
        let _ = writeln!(
            table,
            "    ({code:?}, include_bytes!({:?})),",
            path.to_string_lossy()
        );
    }
    table.push_str("];\n");
    let out = PathBuf::from(env::var("OUT_DIR").expect("set by Cargo")).join("flags.rs");
    fs::write(out, table).expect("write the flag table");
}

/// Extract literal translation keys from the settings panels. The search
/// index can cover closed groups without constructing their widgets.
fn settings_keys() {
    use std::collections::{BTreeMap, BTreeSet};
    let mut keys: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for file in [
        "General",
        "Account",
        "Chat",
        "Appearance",
        "Notifications",
        "Game",
        "Paths",
        "Cache",
        "Diagnostics",
        "Performance",
        "Connectivity",
    ] {
        let path = format!("src/views/settings/{}.rs", file.to_lowercase());
        println!("cargo:rerun-if-changed={path}");
        let raw = fs::read_to_string(path).expect("settings panel");
        // Ignore trailing `#[cfg(test)] mod tests` blocks so test fixtures
        // never pollute the live search index.
        let source = raw
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap_or(&raw)
            .split("#[cfg(test)]\r\nmod tests")
            .next()
            .unwrap_or(&raw);
        for key in source.split('"') {
            let valid = key.starts_with("settings.")
                || matches!(key, "maps.generate.resultTitle" | "notifications.test.open");
            if !valid || !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'.') {
                continue;
            }
            let section =
                if key.starts_with("settings.updates.") || key == "settings.category.restart" {
                    "Updates"
                } else if key.starts_with("settings.events.reminders")
                    || key == "notifications.test.open"
                {
                    "Notifications"
                } else if key.starts_with("settings.nameColors.")
                    || matches!(
                        key,
                        "settings.chat.colorEveryName"
                            | "settings.appearance.group.nameColors"
                            | "settings.category.nameHint"
                    )
                {
                    "Chat"
                } else if key.starts_with("settings.debug.ice")
                    || key == "settings.section.debugWindows.title"
                    || file == "Performance"
                {
                    "Diagnostics"
                } else if key == "maps.generate.resultTitle" {
                    "Cache"
                } else {
                    file
                };
            keys.entry(section).or_default().insert(key.to_owned());
        }
    }
    // Navigation switches construct these labels from their preference names.
    for name in ["cycleTabs", "mouseGestures", "mouseButtons"] {
        for suffix in ["label", "hint"] {
            keys.entry("General")
                .or_default()
                .insert(format!("settings.general.navigation.{name}.{suffix}"));
        }
    }
    let mut out = String::from("fn section_search_keys(section: SettingsSection) -> &'static [&'static str] { match section {");
    for (section, labels) in keys {
        let _ = write!(
            out,
            "SettingsSection::{section} => &{:?},",
            labels.into_iter().collect::<Vec<_>>()
        );
    }
    out.push_str("} }");
    fs::write(
        PathBuf::from(env::var("OUT_DIR").unwrap()).join("settings_keys.rs"),
        out,
    )
    .unwrap();
}
