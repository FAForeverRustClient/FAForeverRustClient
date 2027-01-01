//! An installed map's pathing and reclaim, as pictures over its preview.
//!
//! The map's own files say both: the `.scmap` holds the heightmap, the water,
//! the ground and the props, the save file the mass and hydrocarbon markers
//! and the playable area. `faf_domain::protocol::navigation` turns the first
//! into the regions the game's AI pathing divides the map into, per layer;
//! `map_reclaim` adds up what the props are worth, from their blueprints in
//! the game's `env` archives. [`map_areas`] reads the files and answers with
//! the regions and sums themselves, for a client that draws them its own way;
//! [`map_analysis`] draws them, one picture per layer and one for the reclaim,
//! each the size of the map.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use faf_domain::native::{MapAnalysis, MapLayerPicture, ReclaimPicture};
use faf_domain::protocol::blueprint::parse_blueprint;
use faf_domain::protocol::map_bounds::PlayableBounds;
use faf_domain::protocol::map_reclaim::{
    prop_key, prop_value, summarize_reclaim, PropValue, ReclaimSummary,
};
use faf_domain::protocol::navigation::{self, NavGrid, Resource};
use faf_domain::protocol::scmap::{parse_scmap, ScmapTerrain};

/// The largest `.scmap` read. An 81 km map is a few hundred megabytes; more
/// is not a map.
const MAX_SCMAP_BYTES: u64 = 768 * 1024 * 1024;
/// A prop blueprint is a few kilobytes.
const MAX_PROP_BYTES: u64 = 256 * 1024;
/// The pictures are at most this many pixels a side: one per ogrid up to a
/// 20 km map, and every second or fourth ogrid on larger ones.
const MAX_PICTURE_SIDE: u32 = 1024;

/// An installed map's pathing regions and reclaim, not yet drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct MapAreas {
    /// The `.scmap`'s preview as a `data:` URL: square, a map that is not
    /// centred in it, black outside the playable area.
    pub preview: String,
    /// In ogrids.
    pub width: u32,
    pub height: u32,
    /// What of the map is played on, where its script restricts it.
    pub playable: Option<PlayableBounds>,
    pub has_water: bool,
    /// Land first; hover, amphibious and naval only on a map with water.
    pub layers: Vec<NavGrid>,
    /// By slot.
    pub starts: Vec<StartPosition>,
    pub reclaim: ReclaimSummary,
    /// Whether the map places wrecks of units, which `reclaim` leaves out.
    pub wrecks: bool,
}

/// Where the player in a lobby slot starts, in ogrids.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StartPosition {
    pub slot: u32,
    pub x: f32,
    pub z: f32,
}

/// The installed map `folder_name` as pictures, for the game install at
/// `game_path` (whose `env` archives hold the props' values).
pub fn map_analysis(folder_name: &str, game_path: &str) -> Result<MapAnalysis, String> {
    let areas = map_areas(folder_name, game_path)?;
    let reclaim = &areas.reclaim;
    Ok(MapAnalysis {
        width: areas.width,
        height: areas.height,
        has_water: areas.has_water,
        layers: areas.layers.iter().map(picture_of).collect(),
        reclaim: ReclaimPicture {
            mass: reclaim.mass,
            energy: reclaim.energy,
            props: reclaim.props,
            valued: reclaim.valued,
            image: heat_picture(reclaim.columns, reclaim.rows, &reclaim.mass_bins),
        },
        preview: areas.preview,
    })
}

/// The regions, starts and reclaim of the installed map `folder_name`.
pub fn map_areas(folder_name: &str, game_path: &str) -> Result<MapAreas, String> {
    let map = super::map_files::installed_map(&super::maps::maps_dir(), folder_name)?;
    let size = std::fs::metadata(&map.scmap)
        .map_err(|error| format!("could not read the map file: {error}"))?
        .len();
    if size > MAX_SCMAP_BYTES {
        return Err("the map file is implausibly large".into());
    }
    let bytes = std::fs::read(&map.scmap)
        .map_err(|error| format!("could not read the map file: {error}"))?;
    let terrain = parse_scmap(&bytes)?;
    drop(bytes);

    let values = prop_values(game_path);
    let (width, height) = (terrain.width, terrain.height);
    let bounds = map.playable_bounds;
    let (mesh, reclaim) = analyze_terrain(terrain, bounds, &map.save, &values);

    let mut layers = vec![mesh.land];
    if mesh.has_water {
        layers.extend([mesh.hover, mesh.amphibious, mesh.naval]);
    }
    let mut starts: Vec<StartPosition> = super::map_markers::parse_markers(&map.save)
        .spawns
        .into_iter()
        .filter(|spawn| bounds.is_none_or(|b| b.contains(spawn.at[0], spawn.at[1])))
        .filter_map(|spawn| {
            let [x, z] = spawn.at;
            spawn.slot.map(|slot| StartPosition { slot, x, z })
        })
        .collect();
    starts.sort_by_key(|start| start.slot);

    let preview_bounds = bounds.and_then(|b| b.normalized(width as f32, height as f32));

    Ok(MapAreas {
        preview: super::scmap::preview_data_url(&map.scmap, preview_bounds)?,
        width,
        height,
        playable: bounds,
        has_water: mesh.has_water,
        layers,
        starts,
        reclaim,
        wrecks: has_wrecks(&map.save),
    })
}

/// Whether an army in a `_save.lua` has units in its `WRECKAGE` group, which
/// the game turns into wrecks as the map loads. Most maps carry the group
/// empty.
fn has_wrecks(save: &str) -> bool {
    const GROUP: &str = "['WRECKAGE'] = GROUP {";
    save.match_indices(GROUP).any(|(at, _)| {
        let mut depth = 1_i32;
        for line in save[at + GROUP.len()..].lines() {
            if line.trim_start().starts_with("type = '") {
                return true;
            }
            for byte in line.bytes() {
                match byte {
                    b'{' => depth += 1,
                    b'}' => depth -= 1,
                    _ => {}
                }
            }
            if depth <= 0 {
                return false;
            }
        }
        false
    })
}

/// The mesh and the reclaim of `terrain`, leaving out every resource and prop
/// outside `bounds`.
fn analyze_terrain(
    mut terrain: ScmapTerrain,
    bounds: Option<PlayableBounds>,
    save: &str,
    values: &HashMap<String, PropValue>,
) -> (navigation::MapNavigation, ReclaimSummary) {
    let markers = super::map_markers::parse_markers(save);
    let resources: Vec<Resource> = markers
        .mass
        .iter()
        .map(|[x, z]| (false, *x, *z))
        .chain(markers.hydro.iter().map(|[x, z]| (true, *x, *z)))
        .filter(|(_, x, z)| bounds.is_none_or(|b| b.contains(*x, *z)))
        .map(|(hydrocarbon, x, z)| Resource { hydrocarbon, x, z })
        .collect();
    let playable = bounds.map(PlayableBounds::as_area);
    let mesh = navigation::generate(&terrain, &resources, playable);

    let bin = (terrain.width.max(terrain.height) / 128).max(4);
    if let Some(b) = bounds {
        terrain.props.retain(|prop| b.contains(prop.x, prop.z));
    }
    let reclaim = summarize_reclaim(&terrain.props, terrain.width, terrain.height, bin, |key| {
        values.get(key).copied()
    });
    (mesh, reclaim)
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
    let retail = super::game_updater::find_retail_install();
    let install = super::unit_icons::install_dir_of(game_path);
    let mut values = HashMap::new();
    // The base game first, then FAF's copies over it.
    for archive in [
        retail.map(|dir| dir.join("gamedata").join("env.scd")),
        install.map(|dir| dir.join("gamedata").join("env.nx2")),
    ]
    .into_iter()
    .flatten()
    {
        if let Err(error) = read_prop_archive(&archive, &mut values) {
            tracing::warn!(archive = %archive.display(), %error, "could not read prop values");
        }
    }
    let values = Arc::new(values);
    *held = Some((game_path.to_owned(), values.clone()));
    values
}

fn read_prop_archive(
    archive: &Path,
    values: &mut HashMap<String, PropValue>,
) -> Result<(), String> {
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| e.to_string())?;
    for index in 0..zip.len() {
        let Ok(mut entry) = zip.by_index(index) else {
            continue;
        };
        let Ok(name) = entry.name() else {
            continue;
        };
        let key = prop_key(&name);
        if !key.ends_with("_prop.bp") || entry.size() > MAX_PROP_BYTES {
            continue;
        }
        let mut bytes = Vec::new();
        if entry.read_to_end(&mut bytes).is_err() {
            continue;
        }
        if let Ok(blueprint) = parse_blueprint(&String::from_utf8_lossy(&bytes)) {
            values.insert(key, prop_value(&blueprint));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_get_distinct_colours_and_the_closed_ground_is_dark() {
        assert_eq!(region_colour(0), [0, 0, 0, 170]);
        assert_ne!(region_colour(1), region_colour(2));
        assert_eq!(region_colour(1)[3], 120);
        assert_eq!(hsl_to_rgb(0.0, 1.0, 0.5), [255, 0, 0]);
        assert_eq!(hsl_to_rgb(120.0, 1.0, 0.5), [0, 255, 0]);
    }

    #[test]
    fn only_a_wreckage_group_with_units_in_it_places_wrecks() {
        let save = |units: &str| {
            format!(
                "['WRECKAGE'] = GROUP {{\n  Units = {{\n{units}  }},\n}},\n\
                 ['INITIAL'] = GROUP {{\n  ['UNIT_1'] = {{\n  type = 'ual0001',\n  }},\n}},\n"
            )
        };
        assert!(!has_wrecks(&save("")));
        assert!(has_wrecks(&save(
            "  ['UNIT_63'] = {\n  type = 'urs0201',\n  },\n"
        )));
        assert!(!has_wrecks(""));
    }

    #[test]
    fn analysis_excludes_resources_and_props_outside_active_playable_bounds() {
        use faf_domain::protocol::scmap::ScmapProp;

        let (width, height) = (64_u32, 64_u32);
        let blueprint = "/env/evergreen/props/rocks/rock01_prop.bp";
        let terrain = ScmapTerrain {
            version: 56,
            width,
            height,
            height_scale: 1.0 / 128.0,
            heights: vec![256; ((width + 1) * (height + 1)) as usize],
            water_elevation: None,
            terrain_types: vec![1; (width * height) as usize],
            props: vec![
                ScmapProp {
                    blueprint: blueprint.into(),
                    x: 32.0,
                    z: 32.0,
                },
                ScmapProp {
                    blueprint: blueprint.into(),
                    x: 32.0,
                    z: 4.0,
                },
            ],
        };
        let save = r"
Scenario = {
  MasterChain = {
    ['_MASTERCHAIN_'] = {
      Markers = {
        ['Mass Inside'] = {
          ['type'] = STRING( 'Mass' ),
          ['position'] = VECTOR3( 32.0, 2.0, 32.0 ),
        },
        ['Mass Outside'] = {
          ['type'] = STRING( 'Mass' ),
          ['position'] = VECTOR3( 32.0, 2.0, 15.5 ),
        },
      },
    },
  },
}
";
        let values = HashMap::from([(
            prop_key(blueprint),
            PropValue {
                mass: 50.0,
                energy: 10.0,
            },
        )]);
        let bounds = PlayableBounds {
            x0: 0,
            z0: 16,
            x1: 64,
            z1: 52,
        };

        let (mesh, reclaim) = analyze_terrain(terrain, Some(bounds), save, &values);
        let land_mass: u32 = mesh.land.regions.iter().map(|r| r.mass).sum();
        assert_eq!(land_mass, 1, "out-of-bounds mass marker must be excluded");
        assert_eq!(reclaim.props, 1);
        assert_eq!(reclaim.valued, 1);
        assert_eq!(reclaim.mass, 50.0);
        assert_eq!(reclaim.energy, 10.0);
    }
}
