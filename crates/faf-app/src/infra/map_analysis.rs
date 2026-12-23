//! An installed map's pathing and reclaim, as pictures over its preview.
//!
//! The map's own files say both: the `.scmap` holds the heightmap, the water,
//! the ground and the props, the save file the mass and hydrocarbon markers
//! and the playable area. `faf_domain::protocol::navigation` turns the first
//! into the regions the game's AI pathing divides the map into, per layer;
//! `map_reclaim` adds up what the props are worth, from their blueprints in
//! the game's `env` archives. This reads the files and draws the results, one
//! picture per layer and one for the reclaim, each the size of the map.
//!
//! [`map_reclaim`] is the reclaim alone, as two sums, for the game's lobby, and
//! [`map_slopes`] a picture for it of the ground units can and can't cross.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use faf_domain::native::{MapAnalysis, MapLayerPicture, ReclaimPicture};
use faf_domain::protocol::blueprint::{parse_blueprint, LuaTable};
use faf_domain::protocol::map_reclaim::{
    prop_key, prop_value, summarize_reclaim, wreck_value, wrecks, MapReclaim, PropValue, Wreck,
};
use faf_domain::protocol::navigation::{self, Area, NavGrid, Resource};
use faf_domain::protocol::scmap::{parse_scmap, ScmapTerrain};

use super::game_updater::is_base_game_map;

/// The largest `.scmap` read. An 81 km map is a few hundred megabytes; more
/// is not a map.
const MAX_SCMAP_BYTES: u64 = 768 * 1024 * 1024;
/// A prop blueprint is a few kilobytes, a unit's a few dozen.
const MAX_BLUEPRINT_BYTES: u64 = 256 * 1024;
/// The pictures are at most this many pixels a side: one per ogrid up to a
/// 20 km map, and every second or fourth ogrid on larger ones.
const MAX_PICTURE_SIDE: u32 = 1024;
/// How long a map's slopes stay in the cache.
const KEEP_PICTURES: std::time::Duration = std::time::Duration::from_secs(30 * 24 * 60 * 60);

/// The installed map `folder_name`, for the game install at `game_path`
/// (whose `env` archives hold the props' values).
pub fn map_analysis(folder_name: &str, game_path: &str) -> Result<MapAnalysis, String> {
    let map = super::map_markers::installed_map(&super::maps::maps_dir(), folder_name)?;
    let terrain = read_terrain(&map.scmap)?;

    let markers = super::map_markers::parse_markers(&map.save);
    let resources: Vec<Resource> = markers
        .mass
        .iter()
        .map(|[x, z]| (false, *x, *z))
        .chain(markers.hydro.iter().map(|[x, z]| (true, *x, *z)))
        .map(|(hydrocarbon, x, z)| Resource { hydrocarbon, x, z })
        .collect();
    let playable = navigation::playable_area(
        &scenario_type(&map.scenario).unwrap_or_default(),
        first_area(&map.save),
    );
    let mesh = navigation::generate(&terrain, &resources, playable);

    let mut layers = vec![picture_of(&mesh.land)];
    if mesh.has_water {
        layers.extend([
            picture_of(&mesh.hover),
            picture_of(&mesh.amphibious),
            picture_of(&mesh.naval),
        ]);
    }

    let values = prop_values(game_path);
    let bin = (terrain.width.max(terrain.height) / 128).max(4);
    let reclaim = summarize_reclaim(&terrain.props, terrain.width, terrain.height, bin, |key| {
        values.get(key).copied()
    });
    let reclaim = ReclaimPicture {
        mass: reclaim.mass,
        energy: reclaim.energy,
        props: reclaim.props,
        valued: reclaim.valued,
        image: heat_picture(reclaim.columns, reclaim.rows, &reclaim.mass_bins),
    };

    Ok(MapAnalysis {
        preview: super::scmap::preview_data_url(&map.scmap)?,
        width: terrain.width,
        height: terrain.height,
        has_water: mesh.has_water,
        layers,
        reclaim,
    })
}

fn read_terrain(scmap: &Path) -> Result<ScmapTerrain, String> {
    let size = std::fs::metadata(scmap)
        .map_err(|error| format!("could not read the map file: {error}"))?
        .len();
    if size > MAX_SCMAP_BYTES {
        return Err("the map file is implausibly large".into());
    }
    let bytes =
        std::fs::read(scmap).map_err(|error| format!("could not read the map file: {error}"))?;
    parse_scmap(&bytes)
}

/// A map the lobby can pick: a player's own or one of the original game's.
fn lobby_map(folder_name: &str) -> Result<super::map_markers::InstalledMap, String> {
    if !is_base_game_map(folder_name) {
        return super::map_markers::installed_map(&super::maps::maps_dir(), folder_name);
    }
    let game = super::game_updater::find_retail_install()
        .ok_or_else(|| "the original game was not found".to_string())?;
    // The game ships these folders in upper case.
    let folder = folder_name.to_ascii_uppercase();
    super::map_markers::installed_map(&game.join("maps"), &folder)
}

/// The slopes of `folder_name` as a picture in the client's cache, for the
/// lobby to lay over its map. The game keeps a texture it has read, so a map
/// that was changed gets a file of another name.
pub fn map_slopes(folder_name: &str) -> Result<PathBuf, String> {
    let map = lobby_map(folder_name)?;
    let changed = std::fs::metadata(&map.scmap)
        .and_then(|file| file.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |time| time.as_secs());
    let folder = super::cache_dir()?.join("map-slopes");
    let file = folder.join(format!(
        "{}-{changed:x}.png",
        folder_name.to_ascii_lowercase()
    ));
    if file.is_file() {
        return Ok(file);
    }
    let (side, rgba) = slope_picture(&read_terrain(&map.scmap)?);
    std::fs::create_dir_all(&folder)
        .and_then(|()| {
            forget_old_pictures(&folder);
            std::fs::write(&file, super::png::encode_png(side, side, &rgba))
        })
        .map_err(|error| format!("could not keep the picture of the slopes: {error}"))?;
    Ok(file)
}

/// Deletes the pictures made more than [`KEEP_PICTURES`] ago.
fn forget_old_pictures(folder: &Path) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let made = entry.metadata().and_then(|file| file.modified()).ok();
        let age = made.and_then(|made| made.elapsed().ok());
        if age.is_some_and(|age| age > KEEP_PICTURES) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The ground as the FAF map editor's slope view paints it
/// (`GenerateControlTex.cs` and `FaTerrainShader.shader` in
/// FAForever/FAForeverMapEditor): an ogrid by the largest height difference
/// along its sides, from flat over gentle and steep to what no land unit
/// crosses. Where the terrain type blocks units it is that as well.
///
/// The picture is square with the map in its middle, like the map's preview.
/// Where a pixel stands for several ogrids it shows the steepest, so a cliff
/// never gets lost.
fn slope_picture(terrain: &ScmapTerrain) -> (u32, Vec<u8>) {
    let (width, height) = (terrain.width, terrain.height);
    let step = width.max(height).div_ceil(MAX_PICTURE_SIDE).max(1);
    let (columns, rows) = (width.div_ceil(step), height.div_ceil(step));
    let side = columns.max(rows);
    let (left, top) = ((side - columns) / 2, (side - rows) / 2);
    let mut rgba = vec![0; (side * side * 4) as usize];
    for row in 0..rows {
        for column in 0..columns {
            let (x0, z0) = (column * step, row * step);
            let steepest = (z0..(z0 + step).min(height))
                .flat_map(|z| (x0..(x0 + step).min(width)).map(move |x| (x, z)))
                .map(|(x, z)| navigation::slope(terrain, x, z))
                .fold(0.0_f32, f32::max);
            let under_water = terrain
                .water_elevation
                .is_some_and(|water| terrain.height_at(x0, z0) < water);
            let pixel = (((top + row) * side + left + column) * 4) as usize;
            rgba[pixel..pixel + 4].copy_from_slice(&slope_colour(steepest, under_water));
        }
    }
    (side, rgba)
}

/// The editor's colour for a slope, which it darkens a little, makes bluer
/// under water and lays over the ground at four fifths.
fn slope_colour(slope: f32, under_water: bool) -> [u8; 4] {
    let [r, g, b] = if slope <= 0.002 {
        [0.133, 0.718, 0.133]
    } else if slope <= 0.3 {
        [0.451, 0.812, 0.082]
    } else if slope < navigation::MAX_HEIGHT_DIFFERENCE {
        [0.9, 0.869, 0.0]
    } else {
        [0.831, 0.129, 0.129]
    };
    let water = if under_water { 0.1 } else { 0.0 };
    let channel = |value: f32| (value * 255.0).round() as u8;
    [
        channel(r * 0.8),
        channel(g * 0.8),
        channel(b * 0.8 + water),
        channel(0.8),
    ]
}

/// What there is to reclaim on `folder_name` when a game starts: its props and
/// its wrecks. The map is a player's own or one of the original game's.
pub fn map_reclaim(folder_name: &str, game_path: &str) -> Result<MapReclaim, String> {
    let map = lobby_map(folder_name)?;
    let terrain = read_terrain(&map.scmap)?;

    let values = prop_values(game_path);
    let side = terrain.width.max(terrain.height);
    let props = summarize_reclaim(&terrain.props, terrain.width, terrain.height, side, |key| {
        values.get(key).copied()
    });
    Ok(MapReclaim {
        props: PropValue {
            mass: props.mass as f32,
            energy: props.energy as f32,
        },
        wrecks: wreck_reclaim(&wrecks(&map.save), &terrain, game_path),
    })
}

fn wreck_reclaim(wrecks: &[Wreck], terrain: &ScmapTerrain, game_path: &str) -> PropValue {
    let mut total = PropValue::default();
    if wrecks.is_empty() {
        return total;
    }
    let keys: HashSet<String> = wrecks.iter().map(|wreck| unit_key(&wreck.unit)).collect();
    let mut units = HashMap::new();
    for archive in archives(game_path, "units") {
        let read = read_blueprints(
            &archive,
            |key| keys.contains(key),
            |key, unit| {
                units.insert(key, unit);
            },
        );
        if let Err(error) = read {
            tracing::warn!(archive = %archive.display(), %error, "could not read the wrecks' units");
        }
    }
    for wreck in wrecks {
        let Some(unit) = units.get(&unit_key(&wreck.unit)) else {
            tracing::debug!(unit = wreck.unit, "a wreck of a unit the game doesn't have");
            continue;
        };
        let ground = terrain.height_at(
            (wreck.x.max(0.0) as u32).min(terrain.width),
            (wreck.z.max(0.0) as u32).min(terrain.height),
        );
        let in_water = terrain.water_elevation.is_some_and(|water| water > ground);
        let worth = wreck_value(unit, in_water);
        total.mass += worth.mass;
        total.energy += worth.energy;
    }
    total
}

/// A unit's blueprint in the `units` archives, by the unit's id in lower case.
fn unit_key(id: &str) -> String {
    format!("units/{id}/{id}_unit.bp")
}

/// `type = 'skirmish',` in the scenario file.
fn scenario_type(scenario: &str) -> Option<String> {
    scenario.lines().find_map(|line| {
        let rest = line.trim_start().strip_prefix("type")?;
        let rest = rest.trim_start().strip_prefix('=')?.trim_start();
        let quote = rest.chars().next().filter(|c| *c == '\'' || *c == '"')?;
        let inner = &rest[1..];
        Some(inner[..inner.find(quote)?].to_owned())
    })
}

/// The first `RECTANGLE( x0, z0, x1, z1 )` of the save file's areas.
fn first_area(save: &str) -> Option<Area> {
    let areas = &save[save.find("Areas")?..];
    let inner = &areas[areas.find("RECTANGLE(")? + "RECTANGLE(".len()..];
    let inner = &inner[..inner.find(')')?];
    let mut numbers = inner.split(',').map(|part| part.trim().parse::<f32>().ok());
    Some(Area {
        x0: numbers.next()??,
        z0: numbers.next()??,
        x1: numbers.next()??,
        z1: numbers.next()??,
    })
}

/// A layer as a picture: every region in its own colour, half transparent so
/// the map shows through, and the ogrids the layer cannot reach dark.
fn picture_of(grid: &NavGrid) -> MapLayerPicture {
    let step = grid
        .width
        .max(grid.height)
        .div_ceil(MAX_PICTURE_SIDE)
        .max(1);
    let (columns, rows) = (grid.width.div_ceil(step), grid.height.div_ceil(step));
    let mut rgba = Vec::with_capacity((columns * rows * 4) as usize);
    for row in 0..rows {
        for column in 0..columns {
            let cell = grid.cells[((row * step) * grid.width + column * step) as usize];
            rgba.extend_from_slice(&region_colour(cell));
        }
    }
    let reachable = grid.cells.iter().filter(|cell| **cell != 0).count();
    MapLayerPicture {
        layer: grid.layer,
        regions: grid.regions.len(),
        reachable: reachable as f32 / grid.cells.len().max(1) as f32,
        image: super::png::png_data_url(columns, rows, &rgba),
    }
}

/// Region 0 is where the layer cannot go; the others take hues a golden
/// angle apart, so neighbouring numbers never look alike.
fn region_colour(region: u32) -> [u8; 4] {
    if region == 0 {
        return [0, 0, 0, 170];
    }
    let hue = (region as f32 * 137.508) % 360.0;
    let [r, g, b] = hsl_to_rgb(hue, 0.65, 0.55);
    [r, g, b, 120]
}

fn hsl_to_rgb(hue: f32, saturation: f32, lightness: f32) -> [u8; 3] {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let section = hue / 60.0;
    let second = chroma * (1.0 - (section % 2.0 - 1.0).abs());
    let (r, g, b) = match section as u32 {
        0 => (chroma, second, 0.0),
        1 => (second, chroma, 0.0),
        2 => (0.0, chroma, second),
        3 => (0.0, second, chroma),
        4 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    let offset = lightness - chroma / 2.0;
    let channel = |value: f32| ((value + offset) * 255.0).round().clamp(0.0, 255.0) as u8;
    [channel(r), channel(g), channel(b)]
}

/// Mass per bin as a picture: amber, more opaque where there is more. The
/// square root keeps one big rock field from washing out every tree line.
fn heat_picture(columns: u32, rows: u32, bins: &[f32]) -> String {
    let peak = bins.iter().copied().fold(0.0_f32, f32::max);
    let mut rgba = Vec::with_capacity(bins.len() * 4);
    for value in bins {
        let share = if peak > 0.0 {
            (value / peak).sqrt()
        } else {
            0.0
        };
        rgba.extend_from_slice(&[255, 196, 64, (share * 230.0).round() as u8]);
    }
    super::png::png_data_url(columns, rows, &rgba)
}

/// Every prop blueprint's value for the install whose executable is
/// `game_path`: the original game's `env.scd` with FAF's `env.nx2` over it.
/// Read once per install and kept for the session.
fn prop_values(game_path: &str) -> Arc<HashMap<String, PropValue>> {
    type Held = Option<(String, Arc<HashMap<String, PropValue>>)>;
    static READ: OnceLock<Mutex<Held>> = OnceLock::new();
    let mut held = READ
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((path, values)) = held.as_ref() {
        if path == game_path {
            return values.clone();
        }
    }
    let mut values = HashMap::new();
    for archive in archives(game_path, "env") {
        let read = read_blueprints(
            &archive,
            |key| key.ends_with("_prop.bp"),
            |key, prop| {
                values.insert(key, prop_value(&prop));
            },
        );
        if let Err(error) = read {
            tracing::warn!(archive = %archive.display(), %error, "could not read prop values");
        }
    }
    let values = Arc::new(values);
    *held = Some((game_path.to_owned(), values.clone()));
    values
}

/// The game's archives called `name`: the base game's first, then FAF's, whose
/// copies go over it.
fn archives(game_path: &str, name: &str) -> impl Iterator<Item = PathBuf> {
    let retail = super::game_updater::find_retail_install();
    let install = super::unit_icons::install_dir_of(game_path);
    [
        retail.map(|dir| dir.join("gamedata").join(format!("{name}.scd"))),
        install.map(|dir| dir.join("gamedata").join(format!("{name}.nx2"))),
    ]
    .into_iter()
    .flatten()
}

/// Hands every blueprint in the archive whose key (see [`prop_key`]) is `wanted`
/// to `take`.
fn read_blueprints(
    archive: &Path,
    wanted: impl Fn(&str) -> bool,
    mut take: impl FnMut(String, LuaTable),
) -> Result<(), String> {
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    // Left to detect where the archive starts, `zip` searches the whole gigabyte
    // for it, which takes seconds.
    let config = zip::read::Config {
        archive_offset: zip::read::ArchiveOffset::Known(0),
    };
    let mut zip = zip::ZipArchive::with_config(config, std::io::BufReader::new(file))
        .map_err(|e| e.to_string())?;
    for index in 0..zip.len() {
        let Some(Ok(name)) = zip.name_for_index(index) else {
            continue;
        };
        let key = prop_key(&name);
        if !wanted(&key) {
            continue;
        }
        let Ok(mut entry) = zip.by_index(index) else {
            continue;
        };
        if entry.size() > MAX_BLUEPRINT_BYTES {
            continue;
        }
        let mut bytes = Vec::new();
        if entry.read_to_end(&mut bytes).is_err() {
            continue;
        }
        if let Ok(blueprint) = parse_blueprint(&String::from_utf8_lossy(&bytes)) {
            take(key, blueprint);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scenario_type_and_the_first_area_are_read() {
        let scenario = "ScenarioInfo = {\n    name = 'Dual Gap',\n    type = 'skirmish',\n    size = {512, 512},\n}";
        assert_eq!(scenario_type(scenario).as_deref(), Some("skirmish"));
        let save = "Scenario = {\n  Areas = {\n    ['AREA_1'] = {\n      ['rectangle'] = RECTANGLE( 0, 16, 512, 496 ),\n    },\n  },\n}";
        assert_eq!(
            first_area(save),
            Some(Area {
                x0: 0.0,
                z0: 16.0,
                x1: 512.0,
                z1: 496.0
            })
        );
        assert_eq!(first_area("Scenario = { Areas = { } }"), None);
    }

    #[test]
    fn a_cliff_shows_in_the_slopes_of_a_map_that_is_not_square() {
        // 8 by 4 ogrids: a step of 1 at x = 4, the rest flat, all under water.
        let heights = (0..5).flat_map(|_| (0..9).map(|x| u16::from(x > 4) + 1));
        let terrain = ScmapTerrain {
            version: 56,
            width: 8,
            height: 4,
            height_scale: 1.0,
            heights: heights.collect(),
            water_elevation: Some(10.0),
            terrain_types: vec![1; 32],
            props: Vec::new(),
        };
        let (side, rgba) = slope_picture(&terrain);
        assert_eq!(side, 8);
        let pixel = |x: usize, z: usize| &rgba[(z * 8 + x) * 4..][..4];
        assert_eq!(pixel(0, 0), [0; 4], "above the map there is nothing");
        assert_eq!(pixel(0, 2), slope_colour(0.0, true));
        assert_eq!(pixel(4, 2), slope_colour(1.0, true));
        assert_ne!(pixel(4, 2), slope_colour(1.0, false));
        assert_eq!(pixel(5, 5), slope_colour(0.0, true));
        assert_eq!(pixel(5, 6), [0; 4]);
    }

    #[test]
    fn regions_get_distinct_colours_and_the_closed_ground_is_dark() {
        assert_eq!(region_colour(0), [0, 0, 0, 170]);
        assert_ne!(region_colour(1), region_colour(2));
        assert_eq!(region_colour(1)[3], 120);
        assert_eq!(hsl_to_rgb(0.0, 1.0, 0.5), [255, 0, 0]);
        assert_eq!(hsl_to_rgb(120.0, 1.0, 0.5), [0, 255, 0]);
    }
}
