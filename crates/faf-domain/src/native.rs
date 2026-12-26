//! What the page's native requests (`ui/src/ipc/native.ts`) answer with, when
//! `faf-app`'s adapters build the answer: plain data that crosses the shell
//! boundary outside [`crate::AppState`].
//!
//! Here rather than beside the adapters because the bindings export in
//! `faf-ipc` sees this crate and not `faf-app`, and a type it cannot see is a
//! type the frontend has to write out by hand. What only the shell builds is
//! in `faf_ipc::shell`.
//!
//! Specta refuses `usize` (a count past 2^53 would not survive as a JavaScript
//! number), so the counts below are exported as `u32`, which they never pass.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::protocol::navigation::NavLayer;
use crate::protocol::scmap_scene::{
    EnvironmentCube, GroundLayer, MapDecal, MapLight, MapSky, MapWater,
};

/// What the map dialog draws: an installed map's pathing regions per layer
/// and its reclaim, over its preview.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MapAnalysis {
    /// The `.scmap`'s preview, the picture the layers are drawn over.
    pub preview: String,
    /// In ogrids.
    pub width: u32,
    pub height: u32,
    pub has_water: bool,
    /// Land first; hover, amphibious and naval only on a map with water.
    pub layers: Vec<MapLayerPicture>,
    pub reclaim: ReclaimPicture,
}

/// One pathing layer of a [`MapAnalysis`].
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MapLayerPicture {
    pub layer: NavLayer,
    /// Regions the layer is divided into after culling.
    #[specta(type = u32)]
    pub regions: usize,
    /// The share of the map, from 0 to 1, units of the layer can reach.
    pub reachable: f32,
    /// `data:image/png;base64,...`: each region its own colour, where the
    /// layer cannot go dark, the size of the map.
    pub image: String,
}

/// The reclaim of a [`MapAnalysis`].
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReclaimPicture {
    pub mass: f64,
    pub energy: f64,
    #[specta(type = u32)]
    pub props: usize,
    /// Props whose blueprint was found and so counted.
    #[specta(type = u32)]
    pub valued: usize,
    /// Where the mass is: brighter where there is more.
    pub image: String,
}

/// What the 3D view draws a map from. The large blocks (the heightmap, the
/// masks, where each prop stands) come beside it as bytes, and the textures
/// and meshes named here are asked for by their paths.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MapScene {
    /// In ogrids.
    pub width: u32,
    pub height: u32,
    /// What of it is played on, the whole map where nothing says otherwise.
    pub playable: MapArea,
    pub height_scale: f32,
    /// The terrain shader's technique, `TTerrainXP`.
    pub shader: String,
    pub environment_cubes: Vec<EnvironmentCube>,
    pub light: MapLight,
    pub water: MapWater,
    /// Lower, strata 0 to 7, upper.
    pub albedo: Vec<GroundLayer>,
    /// The same without the upper layer.
    pub normals: Vec<GroundLayer>,
    pub decals: Vec<MapDecal>,
    /// Files older than version 58 have none; the game makes one up.
    pub sky: Option<MapSky>,
    /// How far the game moves the frame around the map up or down.
    pub border_elevation: f32,
    /// Every kind of prop on the map, in the order the props count them.
    pub props: Vec<PropModel>,
}

/// A rectangle of a map, in ogrids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MapArea {
    pub x0: u32,
    pub z0: u32,
    pub x1: u32,
    pub z1: u32,
}

/// How a kind of prop is drawn, from its blueprint.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PropModel {
    pub scale: f32,
    /// Finest first; empty where the blueprint is missing.
    pub lods: Vec<PropLod>,
}

/// One level of detail of a [`PropModel`]. The paths are where the game looks;
/// a texture may not exist.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PropLod {
    pub mesh: String,
    pub albedo: String,
    pub normals: String,
    pub specular: String,
    pub shader: String,
    /// How far away it is still used.
    pub cut_off: f32,
}

/// A map's clean picture and its markers, in map units.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MarkedMapPreview {
    /// The `.scmap`'s own preview, as `data:image/png;base64,...`, sized `width`
    /// by `height` with pixels outside any active playable area cleared to
    /// transparent.
    pub image: String,
    /// The map's extent in map units, from the scenario's `size`.
    pub width: f32,
    pub height: f32,
    /// `[x, z]` of each marker: across, then down the picture.
    pub mass: Vec<[f32; 2]>,
    pub hydro: Vec<[f32; 2]>,
    pub spawns: Vec<[f32; 2]>,
}

/// The pictures the installed game has, by the names the page asks for them
/// on the shell's `unit-icon` scheme.
#[derive(Debug, Clone, Default, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UnitIconNames {
    /// Upper-case blueprint ids.
    pub units: Vec<String>,
    /// Lower-case strategic icon names, `icon_land1_directfire`.
    pub strategic: Vec<String>,
}

/// The two clients the shared Windows installer carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ClientKind {
    /// The one drawn with GPUI.
    Native,
    /// The one drawn in a web view.
    Classic,
}

/// Which client the player chose, and whether there is a choice at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClientChoice {
    /// Both clients are installed beside each other.
    pub available: bool,
    /// `None` until the player has chosen.
    pub chosen: Option<ClientKind>,
    /// The native client was chosen but did not open its window last time.
    pub native_failed: bool,
}
