//! An installed map's picture without anything drawn on it, and where its
//! resources and spawns are, for the client to draw FAF's own icons over it.
//!
//! The map generator bakes its markers into the preview it writes, as small
//! green and yellow dots that are neither FAF's mass and hydro icons nor quite
//! on the spot: measured against the `_save.lua` of a 1.22.2 map, every dot sat
//! a pixel up and to the left of its marker. The `.scmap` carries the same
//! terrain without any of them (see [`super::scmap`]), and the `_save.lua`
//! names every marker's position in map units, so the picture can be drawn the
//! way the vault's previews are: the terrain, then hydros, then mass, then the
//! spawns on top.
//!
//! The parsing follows the Python client's (`fa/maps_/_preview.py`), which
//! reads the save file line by line rather than through a Lua parser, and for
//! the same reason: a save file is generated, its layout does not vary, and a
//! map with a few hundred markers is a few thousand lines.

use std::path::Path;

use faf_domain::native::MarkedMapPreview;

use super::map_files::installed_map;

/// Where each kind of marker is, as read from a `_save.lua`.
#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct Markers {
    pub(super) mass: Vec<[f32; 2]>,
    pub(super) hydro: Vec<[f32; 2]>,
    pub(super) spawns: Vec<Spawn>,
}

/// An army's marker: the lobby slot its name numbers (`ARMY_3`), if it is a
/// number, and where it stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Spawn {
    pub(super) slot: Option<u32>,
    pub(super) at: [f32; 2],
}

/// The installed map `folder_name`'s picture and markers.
///
/// The name arrives from the webview, so it goes through the same guard as an
/// install or an uninstall before it is joined onto the maps folder.
pub fn marked_map_preview(folder_name: &str) -> Result<MarkedMapPreview, String> {
    marked_map_preview_in(&super::maps::maps_dir(), folder_name)
}

fn marked_map_preview_in(maps_dir: &Path, folder_name: &str) -> Result<MarkedMapPreview, String> {
    let map = installed_map(maps_dir, folder_name)?;
    let scenario = &map.scenario;
    if scenario.width <= 0 || scenario.height <= 0 {
        return Err("the map's scenario names no size".to_string());
    }
    let bounds = map.playable_bounds;
    let mut markers = parse_markers(&map.save);
    if let Some(bounds) = bounds {
        let inside = |point: &[f32; 2]| bounds.contains(point[0], point[1]);
        markers.mass.retain(inside);
        markers.hydro.retain(inside);
        markers.spawns.retain(|spawn| inside(&spawn.at));
    }
    let (width, height) = (scenario.width as f32, scenario.height as f32);
    let normalized = bounds.and_then(|b| b.normalized(width, height));
    let image = super::scmap::preview_data_url(&map.scmap, normalized)?;
    Ok(MarkedMapPreview {
        image,
        width,
        height,
        mass: markers.mass,
        hydro: markers.hydro,
        spawns: markers.spawns.into_iter().map(|spawn| spawn.at).collect(),
    })
}

/// Every mass, hydrocarbon and army marker in a `_save.lua`.
///
/// A marker is a block that opens with `['Name'] = {` and closes with `},`; its
/// `type` and `position` lines come in either order. The armies are known by
/// their name (`ARMY_1`), since their type is only `Blank Marker`.
pub(super) fn parse_markers(save: &str) -> Markers {
    #[derive(Clone, Copy)]
    enum Kind {
        Mass,
        Hydro,
    }
    let mut markers = Markers::default();
    // The slot of the army marker being read.
    let mut army: Option<Option<u32>> = None;
    let mut kind: Option<Kind> = None;
    let mut position: Option<[f32; 2]> = None;

    for line in save.lines() {
        let line = line.trim();
        if line.starts_with("['") && line.ends_with('{') {
            army = line[2..]
                .strip_prefix("ARMY_")
                .map(|name| name.split('\'').next().and_then(|slot| slot.parse().ok()));
            kind = None;
            position = None;
        } else if line.starts_with("['type']") {
            if line.contains("'Mass'") {
                kind = Some(Kind::Mass);
            } else if line.contains("'Hydrocarbon'") {
                kind = Some(Kind::Hydro);
            }
        } else if line.starts_with("['position']") {
            position = vector3_xz(line);
        } else if line == "}," || line == "}" {
            if let Some(at) = position {
                match (kind, army) {
                    (Some(Kind::Mass), _) => markers.mass.push(at),
                    (Some(Kind::Hydro), _) => markers.hydro.push(at),
                    (None, Some(slot)) => markers.spawns.push(Spawn { slot, at }),
                    (None, None) => {}
                }
            }
            army = None;
            kind = None;
            position = None;
        }
    }
    markers
}

/// `['position'] = VECTOR3( x, y, z ),` as `[x, z]`: `y` is the height.
fn vector3_xz(line: &str) -> Option<[f32; 2]> {
    let inner = &line[line.find('(')? + 1..];
    let inner = &inner[..inner.find(')')?];
    let mut parts = inner.split(',').map(|part| part.trim().parse::<f32>());
    let x = parts.next()?.ok()?;
    let _height = parts.next()?.ok()?;
    let z = parts.next()?.ok()?;
    Some([x, z])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shape of a generator's save file, cut down to one of each marker.
    const SAVE: &str = r"
Scenario = {
  Areas = {
    ['AREA_1'] = {
       ['rectangle'] = RECTANGLE( 128, 128, 896, 896 ),
    },
  },
  MasterChain = {
    ['_MASTERCHAIN_'] = {
      Markers = {
        ['ARMY_1'] = {
          ['type'] = STRING( 'Blank Marker' ),
          ['position'] = VECTOR3( 373.500000, 25.328125, 353.500000 ),
          ['orientation'] = VECTOR3( 0.00, 0.00, 0.00 ),
        },
        ['Mex 0'] = {
          ['size'] = FLOAT( 1.000000 ),
          ['type'] = STRING( 'Mass' ),
          ['position'] = VECTOR3( 360.500000, 25.328125, 351.500000 ),
        },
        ['Hydro 0'] = {
          ['position'] = VECTOR3( 269.500000, 25.320313, 217.500000 ),
          ['type'] = STRING( 'Hydrocarbon' ),
        },
        ['AIMarker 1'] = {
          ['type'] = STRING( 'Land Path Node' ),
          ['position'] = VECTOR3( 1.0, 2.0, 3.0 ),
        },
      },
    },
  },
}
";

    #[test]
    fn each_kind_of_marker_is_read_and_the_height_dropped() {
        let markers = parse_markers(SAVE);
        assert_eq!(
            markers.spawns,
            vec![Spawn {
                slot: Some(1),
                at: [373.5, 353.5],
            }]
        );
        assert_eq!(markers.mass, vec![[360.5, 351.5]]);
        // Position before type is the same marker.
        assert_eq!(markers.hydro, vec![[269.5, 217.5]]);
    }

    #[test]
    fn a_path_node_is_not_a_resource() {
        let markers = parse_markers(SAVE);
        assert_eq!(
            markers.mass.len() + markers.hydro.len() + markers.spawns.len(),
            3
        );
    }

    #[test]
    fn a_map_whose_layout_is_hidden_gets_no_markers() {
        // A tournament-style name from 1.22.2: a generation time where a
        // casual map carries its style.
        let error = marked_map_preview_in(
            Path::new("."),
            "neroxis_map_generator_1.22.2_l5k24r7tlgih4_bieaeai_aaaaaadkzvo6q",
        )
        .unwrap_err();
        assert_eq!(error, super::super::map_files::HIDDEN_LAYOUT);
    }

    #[test]
    fn a_name_that_leaves_the_maps_folder_is_refused() {
        let error = marked_map_preview_in(Path::new("."), "../secrets").unwrap_err();
        assert!(error.contains("not a map folder name"), "{error}");
    }
}
