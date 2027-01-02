//! Shared map-folder scanning, Lua reading, and playable-area lookup.
//!
//! Used by `maps`, `map_markers`, `map_analysis`, `official_map_preview`, and
//! `uploads` so folder classification, duplicate refusal, hidden-layout guards,
//! and the playable-bounds lookup live in one place.

use std::path::{Path, PathBuf};

use faf_domain::protocol::map_bounds::{
    is_skirmish_scenario, named_area, playable_area_name, resolve_playable_area, PlayableBounds,
};
use faf_domain::protocol::navigation::Area;
use faf_domain::state::is_safe_folder_name;

use super::maps::{parse_scenario_lua, ScenarioInfo};

/// Refuse a save or scenario file larger than this. The largest save file in a
/// real maps folder of 436 maps is a few megabytes; a corrupt one should not
/// be read into memory whole.
const MAX_LUA_BYTES: u64 = 32 * 1024 * 1024;
/// Upper bound per map file kind collected before sorting.
const MAX_COLLECTED: usize = 16;
/// Sorted candidates retained per map file kind.
const MAX_CANDIDATES: usize = 4;

pub(super) const HIDDEN_LAYOUT: &str = "the generator hides this map's layout";

/// How the generator opens the description of a map whose layout it hides,
/// where any other map's begins with its seed.
const HIDDEN_LAYOUT_DESCRIPTION: &str = "Map originally generated at";

/// An installed map: the `.scmap`'s path, its scenario parsed, its save file
/// read, and the playable bounds its script sets.
pub(super) struct InstalledMap {
    pub(super) scmap: PathBuf,
    pub(super) scenario: ScenarioInfo,
    pub(super) save: String,
    /// See [`MapFolderEntries::playable_bounds`].
    pub(super) playable_bounds: Option<PlayableBounds>,
    /// What is played on as a game starts: the same, and also known for a map
    /// whose script widens the area later.
    pub(super) starting_bounds: Option<PlayableBounds>,
}

/// The area an active `SetPlayableArea` in the `_script.lua` at `path` names.
pub(super) fn script_area_name(path: &Path) -> Option<String> {
    playable_area_name(&read_lua(path).ok()?)
}

/// Lobby metadata can describe the starting area of an expanding map.
pub(super) fn initial_script_area_name(path: &Path) -> Option<String> {
    faf_domain::protocol::map_bounds::initial_playable_area_name(&read_lua(path).ok()?)
}

/// `Areas[area_name]` of the `_save.lua` at `path`.
pub(super) fn read_named_area_from_save(path: &Path, area_name: &str) -> Option<Area> {
    named_area(&read_lua(path).ok()?, area_name)
}

/// The top-level `.scmap`, `_scenario.lua`, `_save.lua` and `_script.lua`
/// candidates of a map folder, a bounded few of each, collected in a single
/// directory read.
#[derive(Default)]
pub(super) struct MapFolderEntries {
    scmaps: Vec<PathBuf>,
    pub(super) scenarios: Vec<PathBuf>,
    saves: Vec<PathBuf>,
    scripts: Vec<PathBuf>,
}

impl MapFolderEntries {
    fn record(&mut self, kind: MapFileKind, path: PathBuf) {
        let list = match kind {
            MapFileKind::Scmap => &mut self.scmaps,
            MapFileKind::Scenario => &mut self.scenarios,
            MapFileKind::Save => &mut self.saves,
            MapFileKind::Script => &mut self.scripts,
        };
        if list.len() < MAX_COLLECTED {
            list.push(path);
        }
    }

    fn finalize(&mut self) {
        for list in [
            &mut self.scmaps,
            &mut self.scenarios,
            &mut self.saves,
            &mut self.scripts,
        ] {
            list.sort();
            list.truncate(MAX_CANDIDATES);
        }
    }

    /// The folder's one `.scmap`: a folder with two is not guessed at.
    pub(super) fn scmap(&self) -> Result<&Path, String> {
        unique_path(&self.scmaps, ".scmap file")
    }

    /// Script-verified playable bounds of a skirmish map `width` by `height`
    /// ogrids: the area an active `SetPlayableArea` in the folder's
    /// `_script.lua` names, where its `_save.lua` puts it. `None` for any
    /// other map type, a script that restricts nothing, or an area that covers
    /// the whole map.
    ///
    /// The one lookup every reader goes through. `area_name_in` reads a
    /// script ([`script_area_name`]) and `area_in` finds the named area in a
    /// save ([`read_named_area_from_save`]), so the installed-maps scan can
    /// pass cached ones and a caller already holding the save need not read
    /// it again. No script is read for another map type: a campaign's runs to
    /// megabytes.
    pub(super) fn playable_bounds(
        &self,
        map_type: Option<&str>,
        width: i32,
        height: i32,
        area_name_in: impl FnMut(&Path) -> Option<String>,
        mut area_in: impl FnMut(&Path, &str) -> Option<Area>,
    ) -> Option<PlayableBounds> {
        if !map_type.is_some_and(is_skirmish_scenario) {
            return None;
        }
        let name = self
            .scripts
            .iter()
            .map(PathBuf::as_path)
            .find_map(area_name_in)?;
        self.saves
            .iter()
            .find_map(|path| resolve_playable_area(width, height, area_in(path, &name)?))
    }

    /// [`Self::playable_bounds`] as normalized `[x0, z0, x1, z1]` fractions,
    /// for a folder read straight from disk: its scenario gives the type and
    /// the size.
    pub(super) fn normalized_playable_bounds(&self) -> Option<[f32; 4]> {
        let scenario = self
            .scenarios
            .iter()
            .find_map(|path| Some(parse_scenario_lua(&read_lua(path).ok()?)))?;
        self.playable_bounds(
            scenario.map_type.as_deref(),
            scenario.width,
            scenario.height,
            script_area_name,
            read_named_area_from_save,
        )?
        .normalized(scenario.width as f32, scenario.height as f32)
    }
}

/// Top-level map files recognized inside a map folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MapFileKind {
    Scmap,
    Scenario,
    Save,
    Script,
}

/// Classify a top-level file name inside a map folder (case-insensitively).
fn classify_map_file(file_name: &std::ffi::OsStr) -> Option<MapFileKind> {
    let name = file_name.to_string_lossy().to_lowercase();
    if name.ends_with(".scmap") {
        Some(MapFileKind::Scmap)
    } else if name.ends_with("_scenario.lua") || name == "scenario.lua" {
        Some(MapFileKind::Scenario)
    } else if name.ends_with("_save.lua") {
        Some(MapFileKind::Save)
    } else if name.ends_with("_script.lua") {
        Some(MapFileKind::Script)
    } else {
        None
    }
}

/// Scan `folder` once for its `.scmap`, `_scenario.lua`, `_save.lua`, and
/// `_script.lua` entries.
pub(super) fn scan_map_folder(folder: &Path) -> Result<MapFolderEntries, String> {
    let mut entries = MapFolderEntries::default();
    for entry in std::fs::read_dir(folder)
        .map_err(|error| format!("could not read the map folder: {error}"))?
        .flatten()
    {
        // The name first: only a map file's entry is worth a metadata read.
        let Some(kind) = classify_map_file(&entry.file_name()) else {
            continue;
        };
        let path = entry.path();
        if path.is_file() {
            entries.record(kind, path);
        }
    }
    entries.finalize();
    Ok(entries)
}

fn unique_path<'a>(paths: &'a [PathBuf], what: &str) -> Result<&'a Path, String> {
    match paths {
        [only] => Ok(only.as_path()),
        [] => Err(format!("the map folder holds no {what}")),
        _ => Err(format!("the map folder holds more than one {what}")),
    }
}

/// The installed map `folder_name`, refused where its name is not a folder
/// name or the generator hides its layout.
///
/// The name arrives from the webview, so it goes through the same guard as an
/// install or an uninstall before it is joined onto the maps folder.
pub(super) fn installed_map(maps_dir: &Path, folder_name: &str) -> Result<InstalledMap, String> {
    if !is_safe_folder_name(folder_name) {
        return Err("that is not a map folder name".to_string());
    }
    if hides_its_layout(folder_name) {
        return Err(HIDDEN_LAYOUT.to_string());
    }
    let folder = [
        maps_dir.join(folder_name),
        maps_dir.join(folder_name.to_lowercase()),
    ]
    .into_iter()
    .find(|path| path.is_dir())
    .ok_or_else(|| "the map is not installed".to_string())?;

    let entries = scan_map_folder(&folder)?;
    let scmap = entries.scmap()?.to_owned();
    let scenario = read_lua(unique_path(&entries.scenarios, "_scenario.lua file")?)?;
    if scenario.contains(HIDDEN_LAYOUT_DESCRIPTION) {
        return Err(HIDDEN_LAYOUT.to_string());
    }
    let scenario = parse_scenario_lua(&scenario);
    let save = read_lua(unique_path(&entries.saves, "_save.lua file")?)?;
    // The folder's one save is read already: the area is looked up in it.
    let bounds_by = |area_name_in: fn(&Path) -> Option<String>| {
        entries.playable_bounds(
            scenario.map_type.as_deref(),
            scenario.width,
            scenario.height,
            area_name_in,
            |_, name| named_area(&save, name),
        )
    };
    let playable_bounds = bounds_by(script_area_name);
    let starting_bounds = bounds_by(initial_script_area_name);
    Ok(InstalledMap {
        scmap,
        scenario,
        save,
        playable_bounds,
        starting_bounds,
    })
}

/// A tournament, blind or unexplored map: the generator writes a placeholder
/// into its `.scmap` and no preview at all, so that nobody can scout it before
/// the game. Its `_save.lua` still names every mass point, and drawing them
/// would hand out exactly what the generator withholds, so these get no
/// picture from here and the caller keeps its placeholder.
///
/// Known by the name, which carries a generation time instead of a style for
/// exactly these maps; the scenario's description is checked as well, for a
/// name from a generator newer than the decoder.
fn hides_its_layout(folder_name: &str) -> bool {
    faf_domain::protocol::map_generator_name::decode(folder_name)
        .is_some_and(|decoded| decoded.visibility.is_some())
}

fn read_lua(path: &Path) -> Result<String, String> {
    // Bounded on the read as well as on the stated size, and lossy for legacy
    // Windows-1252 bytes in comments or descriptions.
    super::metadata_file::read_bounded_to_string_lossy(path, MAX_LUA_BYTES)
        .map_err(|error| format!("could not read {}: {error}", path.display()))
}
