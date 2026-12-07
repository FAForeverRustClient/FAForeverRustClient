//! Recorded build-order (`faf-bo/1`) parsing, lane derivation, route
//! reconstruction, stall detection, and geometry helpers.
//!
//! Ported from `ui/src/features/training/recording.ts` and `routeGeometry.ts`.
//! Category colours share `FlowCategory::color_token` with the replay build
//! flow (`views::replays::analysis::build_order`).

use std::collections::{HashMap, HashSet};

use gpui_kit::Hsla;
use serde_json::Value;

use crate::theme::Tokens;
use crate::views::replays::analysis::build_order::FlowCategory;

#[derive(Debug, Clone, PartialEq)]
pub struct BoNode {
    pub name: String,
    pub description: String,
    pub category: String,
    pub start_time: f64,
    pub finish_time: Option<f64>,
    pub entity_id: String,
    pub unit_id: Option<String>,
    pub x: f64,
    pub z: f64,
    pub builds: Vec<BoNode>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    pub kind: String,
    pub name: String,
    pub x: f64,
    pub z: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayableRect {
    pub x0: f64,
    pub z0: f64,
    pub x1: f64,
    pub z1: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MapMeta {
    pub name: String,
    pub size_x: Option<f64>,
    pub size_z: Option<f64>,
    pub playable: Option<PlayableRect>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunMeta {
    pub name: String,
    pub duration_ms: f64,
    pub map: MapMeta,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct EcoData {
    pub fields: Vec<String>,
    pub labels: HashMap<String, String>,
    pub rows: Vec<Vec<f64>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RawPathPoint {
    pub t: f64,
    pub x: f64,
    pub z: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RawPath {
    pub id: String,
    pub name: String,
    pub cat: String,
    pub ordinal: u64,
    pub birth: f64,
    pub points: Vec<RawPathPoint>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Envelope {
    pub schema: String,
    pub meta: RunMeta,
    pub bo: BoNode,
    pub eco: EcoData,
    pub markers: Vec<Marker>,
    pub paths: Vec<RawPath>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub key: String,
    pub name: String,
    pub cat: String,
    pub start: f64,
    pub end: Option<f64>,
    pub entity_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Lane {
    /// Entity id of the unit that owns this lane: the key both panes hover on.
    pub id: String,
    pub name: String,
    pub cat: String,
    pub bars: Vec<Bar>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoutePoint {
    pub x: f64,
    pub z: f64,
    pub reclaim: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MarkerPath {
    pub id: String,
    pub name: String,
    pub cat: String,
    pub ordinal: u64,
    pub birth: f64,
    /// Built from build sites (a builder's clean route) rather than the raw trail.
    pub derived: bool,
    pub points: Vec<RoutePoint>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StallSpan {
    pub from: f64,
    pub to: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stalls {
    pub mass: Vec<StallSpan>,
    pub energy: Vec<StallSpan>,
}

/// Bounds on a document the panes are willing to draw.
const MAX_DURATION_MS: f64 = 3.0 * 60.0 * 60.0 * 1000.0;
const MAX_BUILD_NODES: usize = 20_000;
const MAX_BUILD_DEPTH: usize = 200;
const MAX_MARKERS: usize = 20_000;
const MAX_PATHS: usize = 10_000;
const MAX_PATH_POINTS: usize = 500_000;
const MAX_DOCUMENT_CHARS: usize = 8 * 1024 * 1024;
const MAX_ROUTE_POINTS: usize = 100_000;
const MAX_SNAP_CHECKS: usize = 2_000_000;
const MAX_COORDINATE: f64 = 1_000_000.0;
const MAX_ECO_VALUES: usize = 500_000;
const MAX_TEXT_LEN: usize = 4096;
const MAX_SAFE_INT: u64 = 9_007_199_254_740_991;

fn as_text(value: &Value) -> Option<&str> {
    let text = value.as_str()?;
    (text.len() <= MAX_TEXT_LEN).then_some(text)
}

fn as_finite(value: &Value) -> Option<f64> {
    let n = value.as_f64()?;
    n.is_finite().then_some(n)
}

fn as_time(value: &Value) -> Option<f64> {
    let n = as_finite(value)?;
    (0.0..=MAX_DURATION_MS).contains(&n).then_some(n)
}

fn as_coordinate(value: &Value) -> Option<f64> {
    let n = as_finite(value)?;
    (n.abs() <= MAX_COORDINATE).then_some(n)
}

fn as_ordinal(value: &Value) -> Option<u64> {
    if let Some(n) = value.as_u64() {
        return (n <= MAX_SAFE_INT).then_some(n);
    }
    let f = as_finite(value)?;
    if f >= 0.0 && f.fract() == 0.0 && f <= MAX_SAFE_INT as f64 {
        Some(f as u64)
    } else {
        None
    }
}

/// Validate the build tree iteratively so a deep hostile document cannot
/// overflow the call stack.
fn validate_build_tree(root: &Value) -> bool {
    let mut stack: Vec<(&Value, usize)> = vec![(root, 0)];
    let mut nodes = 0usize;
    while let Some((node, depth)) = stack.pop() {
        nodes += 1;
        if nodes > MAX_BUILD_NODES || depth > MAX_BUILD_DEPTH {
            return false;
        }
        let Some(obj) = node.as_object() else {
            return false;
        };
        let Some(start_time) = obj.get("startTime").and_then(as_time) else {
            return false;
        };
        let finish_ok = match obj.get("finishTime") {
            Some(Value::Null) => true,
            Some(v) => as_time(v).is_some_and(|finish| finish >= start_time),
            None => false,
        };
        let description_ok = match obj.get("description") {
            None => true,
            Some(v) => as_text(v).is_some(),
        };
        let unit_id_ok = match obj.get("unitId") {
            None | Some(Value::Null) => true,
            Some(v) => as_text(v).is_some(),
        };
        let Some(builds) = obj.get("builds").and_then(Value::as_array) else {
            return false;
        };
        if obj.get("name").and_then(as_text).is_none()
            || obj.get("category").and_then(as_text).is_none()
            || obj.get("entityId").and_then(as_text).is_none()
            || !finish_ok
            || !description_ok
            || !unit_id_ok
            || obj.get("x").and_then(as_coordinate).is_none()
            || obj.get("z").and_then(as_coordinate).is_none()
        {
            return false;
        }
        if nodes + stack.len() + builds.len() > MAX_BUILD_NODES {
            return false;
        }
        for child in builds.iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    true
}

/// Construct a validated build tree (depth already guaranteed `<= MAX_BUILD_DEPTH`).
fn build_tree_from_validated(value: &Value) -> BoNode {
    let obj = value.as_object().expect("validated build object");
    let builds = obj["builds"]
        .as_array()
        .expect("validated builds array")
        .iter()
        .map(build_tree_from_validated)
        .collect();
    BoNode {
        name: obj["name"].as_str().unwrap_or_default().to_owned(),
        description: obj
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        category: obj["category"].as_str().unwrap_or_default().to_owned(),
        start_time: obj["startTime"].as_f64().unwrap_or(0.0),
        finish_time: obj["finishTime"].as_f64(),
        entity_id: obj["entityId"].as_str().unwrap_or_default().to_owned(),
        unit_id: obj.get("unitId").and_then(Value::as_str).map(str::to_owned),
        x: obj["x"].as_f64().unwrap_or(0.0),
        z: obj["z"].as_f64().unwrap_or(0.0),
        builds,
    }
}

fn index_first_nodes(root: &BoNode) -> HashMap<&str, &BoNode> {
    let mut index = HashMap::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        index.entry(node.entity_id.as_str()).or_insert(node);
        for child in node.builds.iter().rev() {
            stack.push(child);
        }
    }
    index
}

fn parse_map(value: Option<&Value>) -> Option<MapMeta> {
    let Some(value) = value else {
        return Some(MapMeta::default());
    };
    if value.is_null() {
        return Some(MapMeta::default());
    }
    let obj = value.as_object()?;
    let name = match obj.get("name") {
        None | Some(Value::Null) => String::new(),
        Some(v) => as_text(v)?.to_owned(),
    };
    let dimension = |key: &str| -> Option<Option<f64>> {
        match obj.get(key) {
            None | Some(Value::Null) => Some(None),
            Some(v) => {
                let n = as_coordinate(v)?;
                if n == 0.0 {
                    Some(None)
                } else if n >= 1.0 {
                    Some(Some(n))
                } else {
                    None
                }
            }
        }
    };
    let size_x = dimension("sizeX")?;
    let size_z = dimension("sizeZ")?;
    let playable = match obj.get("playable") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let rect = v.as_object()?;
            let x0 = as_coordinate(rect.get("x0")?)?;
            let z0 = as_coordinate(rect.get("z0")?)?;
            let x1 = as_coordinate(rect.get("x1")?)?;
            let z1 = as_coordinate(rect.get("z1")?)?;
            if x1 < x0 || z1 < z0 {
                return None;
            }
            Some(PlayableRect { x0, z0, x1, z1 })
        }
    };
    Some(MapMeta {
        name,
        size_x,
        size_z,
        playable,
    })
}

fn parse_eco(value: Option<&Value>) -> Option<EcoData> {
    let Some(value) = value else {
        return Some(EcoData::default());
    };
    if value.is_null() {
        return Some(EcoData::default());
    }
    let obj = value.as_object()?;
    let fields: Vec<String> = match obj.get("fields") {
        None | Some(Value::Null) => Vec::new(),
        Some(v) => {
            let list = v.as_array()?;
            if list.len() > 128 {
                return None;
            }
            let mut out = Vec::with_capacity(list.len());
            for item in list {
                out.push(as_text(item)?.to_owned());
            }
            out
        }
    };
    let labels: HashMap<String, String> = match obj.get("labels") {
        None | Some(Value::Null) => HashMap::new(),
        Some(v) => {
            let map = v.as_object()?;
            let mut out = HashMap::with_capacity(map.len());
            for (k, val) in map {
                out.insert(k.clone(), as_text(val)?.to_owned());
            }
            out
        }
    };
    let rows: Vec<Vec<f64>> = match obj.get("rows") {
        None | Some(Value::Null) => Vec::new(),
        Some(v) => {
            let list = v.as_array()?;
            if list.len() > 50_000 || list.len().saturating_mul(fields.len() + 1) > MAX_ECO_VALUES {
                return None;
            }
            let mut out = Vec::with_capacity(list.len());
            let mut previous = 0.0;
            for row_val in list {
                let row_arr = row_val.as_array()?;
                if row_arr.len() != fields.len() + 1 {
                    return None;
                }
                let t = as_time(&row_arr[0])?;
                if t < previous {
                    return None;
                }
                previous = t;
                let mut row = Vec::with_capacity(row_arr.len());
                for item in row_arr {
                    row.push(as_finite(item)?);
                }
                out.push(row);
            }
            out
        }
    };
    Some(EcoData {
        fields,
        labels,
        rows,
    })
}

fn parse_markers(value: &Value) -> Option<Vec<Marker>> {
    let list = value.as_array()?;
    if list.len() > MAX_MARKERS {
        return None;
    }
    let mut out = Vec::with_capacity(list.len());
    for marker in list {
        let obj = marker.as_object()?;
        out.push(Marker {
            kind: as_text(obj.get("type")?)?.to_owned(),
            name: as_text(obj.get("name")?)?.to_owned(),
            x: as_coordinate(obj.get("x")?)?,
            z: as_coordinate(obj.get("z")?)?,
        });
    }
    Some(out)
}

fn parse_paths(value: &Value) -> Option<Vec<RawPath>> {
    let list = value.as_array()?;
    if list.len() > MAX_PATHS {
        return None;
    }
    let mut ids = HashSet::with_capacity(list.len());
    let mut total_points = 0usize;
    let mut out = Vec::with_capacity(list.len());
    for path in list {
        let obj = path.as_object()?;
        let id = as_text(obj.get("id")?)?.to_owned();
        if !ids.insert(id.clone()) {
            return None;
        }
        let name = as_text(obj.get("name")?)?.to_owned();
        let cat = as_text(obj.get("cat")?)?.to_owned();
        let ordinal = as_ordinal(obj.get("ordinal")?)?;
        let birth = as_time(obj.get("birth")?)?;
        let raw_points = obj.get("points")?.as_array()?;
        total_points = total_points.saturating_add(raw_points.len());
        if total_points > MAX_PATH_POINTS {
            return None;
        }
        let mut points = Vec::with_capacity(raw_points.len());
        let mut previous = 0.0;
        for pt in raw_points {
            let pt_obj = pt.as_object()?;
            let t = as_time(pt_obj.get("t")?)?;
            if t < previous {
                return None;
            }
            previous = t;
            points.push(RawPathPoint {
                t,
                x: as_coordinate(pt_obj.get("x")?)?,
                z: as_coordinate(pt_obj.get("z")?)?,
            });
        }
        out.push(RawPath {
            id,
            name,
            cat,
            ordinal,
            birth,
            points,
        });
    }
    Some(out)
}

/// First sample at or after time, or strictly after it for an inclusive end.
fn point_index(points: &[RawPathPoint], time: f64, after: bool) -> usize {
    let mut lo = 0usize;
    let mut hi = points.len();
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if points[mid].t < time || (after && points[mid].t == time) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}

fn reclaim_run(builds: &[BoNode], start: usize) -> (usize, f64, f64) {
    let mut end = start;
    let mut from = f64::INFINITY;
    let mut to = 0.0f64;
    while end < builds.len() && builds[end].category == "reclaim" {
        let node = &builds[end];
        from = from.min(node.start_time);
        to = to.max(node.finish_time.unwrap_or(node.start_time));
        end += 1;
    }
    (end, from, to)
}

/// Bound combinations, not just individual arrays, before creating route geometry.
fn routes_fit(env: &Envelope, nodes: &HashMap<&str, &BoNode>) -> bool {
    let mass = env.markers.iter().filter(|m| m.kind == "Mass").count();
    let hydro = env
        .markers
        .iter()
        .filter(|m| m.kind == "Hydrocarbon")
        .count();
    let mut points = 0usize;
    let mut snap_checks = 0usize;
    for path in &env.paths {
        match nodes.get(path.id.as_str()) {
            None => points = points.saturating_add(path.points.len()),
            Some(node) if node.builds.is_empty() => {
                points = points.saturating_add(path.points.len());
            }
            Some(node) => {
                points = points.saturating_add(1);
                let mut i = 0;
                while i < node.builds.len() {
                    let child = &node.builds[i];
                    if child.category == "reclaim" {
                        let (end, from, to) = reclaim_run(&node.builds, i);
                        let count = point_index(&path.points, to, true)
                            .saturating_sub(point_index(&path.points, from, false));
                        points = points.saturating_add(count);
                        i = end;
                    } else {
                        points = points.saturating_add(1);
                        let checks = match child.category.as_str() {
                            "mex" => mass,
                            "power" => hydro,
                            _ => 0,
                        };
                        snap_checks = snap_checks.saturating_add(checks);
                        i += 1;
                    }
                    if points > MAX_ROUTE_POINTS || snap_checks > MAX_SNAP_CHECKS {
                        return false;
                    }
                }
            }
        }
        if points > MAX_ROUTE_POINTS {
            return false;
        }
    }
    true
}

/// Validate and parse a `faf-bo/1` recorded build-order JSON envelope.
pub fn parse_envelope(text: &str) -> Option<Envelope> {
    if text.is_empty() || text.len() > MAX_DOCUMENT_CHARS {
        return None;
    }
    let value: Value = serde_json::from_str(text).ok()?;
    let obj = value.as_object()?;
    if obj.get("schema").and_then(Value::as_str) != Some("faf-bo/1") {
        return None;
    }
    let meta_obj = obj.get("meta")?.as_object()?;
    let duration_ms = as_finite(meta_obj.get("durationMs")?)?;
    if !(1.0..=MAX_DURATION_MS).contains(&duration_ms) {
        return None;
    }
    let name = as_text(meta_obj.get("name")?)?.to_owned();
    let map = parse_map(meta_obj.get("map"))?;
    let bo_value = obj.get("bo")?;
    if !validate_build_tree(bo_value) {
        return None;
    }
    let eco = parse_eco(obj.get("eco"))?;
    let markers = parse_markers(obj.get("markers")?)?;
    let paths = parse_paths(obj.get("paths")?)?;
    let bo = build_tree_from_validated(bo_value);
    let env = Envelope {
        schema: "faf-bo/1".to_owned(),
        meta: RunMeta {
            name,
            duration_ms,
            map,
        },
        bo,
        eco,
        markers,
        paths,
    };
    let nodes = index_first_nodes(&env.bo);
    routes_fit(&env, &nodes).then_some(env)
}

/// Resolve a recorded category to its shared build-flow design token colour.
///
/// The nine shared categories map directly to `FlowCategory::color_token()`
/// from `views::replays::analysis::build_order`; `reclaim` uses `unit-engineer`
/// (warm orange) and unknown categories fall back to `FlowCategory::Unit`.
pub fn category_token(cat: &str) -> &'static str {
    match cat {
        "acu" => FlowCategory::Acu.color_token(),
        "factory" => FlowCategory::Factory.color_token(),
        "engie" => FlowCategory::Engie.color_token(),
        "mex" => FlowCategory::Mex.color_token(),
        "power" => FlowCategory::Power.color_token(),
        "reclaim" => "unit-engineer",
        "structure" => FlowCategory::Structure.color_token(),
        "bomber" => FlowCategory::Bomber.color_token(),
        "interceptor" => FlowCategory::Interceptor.color_token(),
        _ => FlowCategory::Unit.color_token(),
    }
}

pub fn category_color(cat: &str, colors: &Tokens) -> Hsla {
    colors.color(category_token(cat))
}

/// Colour painted along a route leg while the unit was reclaiming.
pub fn reclaim_leg_color(colors: &Tokens) -> Hsla {
    colors.color(FlowCategory::Power.color_token())
}

/// Split bombers/gunships and interceptors/fighters out of the coarse `unit` bucket.
pub fn refine_cat(cat: &str, name: &str) -> String {
    if cat != "unit" {
        return cat.to_owned();
    }
    let lower = name.to_lowercase();
    if lower.contains("bomber") || lower.contains("gunship") {
        return "bomber".to_owned();
    }
    if lower.contains("interceptor") || lower.contains("fighter") {
        return "interceptor".to_owned();
    }
    "unit".to_owned()
}

/// `m:ss` from milliseconds of game time.
pub fn mmss(ms: f64) -> String {
    let s = (ms / 1000.0).round().max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Flatten the build tree depth-first into one lane per producer.
pub fn to_lanes(root: &BoNode) -> Vec<Lane> {
    let mut lanes = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.builds.is_empty() {
            continue;
        }
        lanes.push(Lane {
            id: node.entity_id.clone(),
            name: node.name.clone(),
            cat: refine_cat(&node.category, &node.name),
            bars: node
                .builds
                .iter()
                .enumerate()
                .map(|(i, b)| Bar {
                    key: format!("{}-{}-{i}", b.entity_id, b.start_time),
                    name: b.name.clone(),
                    cat: refine_cat(&b.category, &b.name),
                    start: b.start_time,
                    end: b.finish_time,
                    entity_id: b.entity_id.clone(),
                })
                .collect(),
        });
        for child in node.builds.iter().rev() {
            stack.push(child);
        }
    }
    lanes
}

/// Rebuild each unit's route from its build sites (snapped onto resources),
/// splicing the raw trail back in for consecutive reclaim runs.
pub fn marker_paths(env: &Envelope) -> Vec<MarkerPath> {
    let nodes = index_first_nodes(&env.bo);
    let mass: Vec<&Marker> = env.markers.iter().filter(|m| m.kind == "Mass").collect();
    let hydro: Vec<&Marker> = env
        .markers
        .iter()
        .filter(|m| m.kind == "Hydrocarbon")
        .collect();
    let snap_dist = env.meta.map.size_x.unwrap_or(256.0) / 50.0;
    let snap_dist_sq = snap_dist * snap_dist;

    let nearest = |x: f64, z: f64, pool: &[&Marker]| -> Option<(f64, f64)> {
        let mut best: Option<(f64, f64)> = None;
        let mut best_sq = snap_dist_sq;
        for marker in pool {
            let dx = marker.x - x;
            let dz = marker.z - z;
            let d = dx * dx + dz * dz;
            if d < best_sq {
                best_sq = d;
                best = Some((marker.x, marker.z));
            }
        }
        best
    };

    let snap = |b: &BoNode| -> (f64, f64) {
        let pool = match b.category.as_str() {
            "mex" => Some(mass.as_slice()),
            "power" => Some(hydro.as_slice()),
            _ => None,
        };
        pool.and_then(|pool| nearest(b.x, b.z, pool))
            .unwrap_or((b.x, b.z))
    };

    env.paths
        .iter()
        .map(|p| {
            let Some(node) = nodes.get(p.id.as_str()).copied() else {
                return MarkerPath {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    cat: refine_cat(&p.cat, &p.name),
                    ordinal: p.ordinal,
                    birth: p.birth,
                    derived: false,
                    points: p
                        .points
                        .iter()
                        .map(|q| RoutePoint {
                            x: q.x,
                            z: q.z,
                            reclaim: false,
                        })
                        .collect(),
                };
            };
            if node.builds.is_empty() {
                return MarkerPath {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    cat: refine_cat(&p.cat, &p.name),
                    ordinal: p.ordinal,
                    birth: p.birth,
                    derived: false,
                    points: p
                        .points
                        .iter()
                        .map(|q| RoutePoint {
                            x: q.x,
                            z: q.z,
                            reclaim: false,
                        })
                        .collect(),
                };
            }

            let raw = &p.points;
            let mut points = vec![RoutePoint {
                x: node.x,
                z: node.z,
                reclaim: false,
            }];
            let mut i = 0usize;
            while i < node.builds.len() {
                let b = &node.builds[i];
                if b.category != "reclaim" {
                    let (x, z) = snap(b);
                    points.push(RoutePoint {
                        x,
                        z,
                        reclaim: false,
                    });
                    i += 1;
                    continue;
                }
                let (end, run_from, run_to) = reclaim_run(&node.builds, i);
                let mut windows: Vec<(f64, f64)> = node.builds[i..end]
                    .iter()
                    .map(|n| {
                        (
                            n.start_time - 2000.0,
                            n.finish_time.unwrap_or(n.start_time) + 2000.0,
                        )
                    })
                    .collect();
                windows.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut merged: Vec<(f64, f64)> = Vec::new();
                for (from, to) in windows {
                    if let Some(last) = merged.last_mut() {
                        if from <= last.1 {
                            last.1 = last.1.max(to);
                            continue;
                        }
                    }
                    merged.push((from, to));
                }
                let mut interval = 0usize;
                let stop = point_index(raw, run_to, true);
                for q in &raw[point_index(raw, run_from, false)..stop] {
                    while interval < merged.len() && merged[interval].1 < q.t {
                        interval += 1;
                    }
                    let reclaim = interval < merged.len() && q.t >= merged[interval].0;
                    points.push(RoutePoint {
                        x: q.x,
                        z: q.z,
                        reclaim,
                    });
                }
                i = end;
            }
            MarkerPath {
                id: p.id.clone(),
                name: p.name.clone(),
                cat: refine_cat(&p.cat, &p.name),
                ordinal: p.ordinal,
                birth: p.birth,
                derived: true,
                points,
            }
        })
        .collect()
}

/// Spans where a stored resource sat at zero (`<= 1`).
pub fn stall_spans(env: &Envelope, field: &str) -> Vec<StallSpan> {
    let Some(index) = env.eco.fields.iter().position(|f| f == field) else {
        return Vec::new();
    };
    let mut spans = Vec::new();
    let mut start: Option<f64> = None;
    for row in &env.eco.rows {
        let Some(&t) = row.first() else {
            continue;
        };
        let Some(&val) = row.get(index + 1) else {
            continue;
        };
        if val <= 1.0 {
            if start.is_none() {
                start = Some(t);
            }
        } else if let Some(from) = start.take() {
            spans.push(StallSpan { from, to: t });
        }
    }
    if let Some(from) = start {
        spans.push(StallSpan {
            from,
            to: env.meta.duration_ms,
        });
    }
    spans
}

/// Mass and energy stalls of a run, under the recorder's field names.
pub fn run_stalls(env: &Envelope) -> Stalls {
    Stalls {
        mass: stall_spans(env, "massStored"),
        energy: stall_spans(env, "engStored"),
    }
}

/// Shorten `text` to at most `max` characters, ending in an ellipsis when cut.
pub fn ellipsize(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    if max < 2 {
        return text.chars().take(max).collect();
    }
    let prefix: String = text.chars().take(max - 1).collect();
    format!("{}…", prefix.trim_end())
}

/// Split a unit's route into contiguous travel and reclaim polylines, preserving
/// every leg (ported from `routeGeometry.ts`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RouteGeometry {
    pub travel: Vec<Vec<(f64, f64)>>,
    pub reclaim: Vec<Vec<(f64, f64)>>,
}

pub fn route_geometry(points: &[RoutePoint]) -> RouteGeometry {
    let mut travel: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut reclaim: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut previous_kind: Option<bool> = None;

    for pair in points.windows(2) {
        let a = pair[0];
        let b = pair[1];
        let is_reclaim = a.reclaim && b.reclaim;
        let target = if is_reclaim {
            &mut reclaim
        } else {
            &mut travel
        };
        if previous_kind != Some(is_reclaim) {
            target.push(vec![(a.x, a.z), (b.x, b.z)]);
        } else if let Some(current) = target.last_mut() {
            current.push((b.x, b.z));
        }
        previous_kind = Some(is_reclaim);
    }

    RouteGeometry { travel, reclaim }
}

/// Closest squared distance from point `(px, pz)` to segment `(ax, az)-(bx, bz)`.
pub fn dist_sq_to_segment(px: f64, pz: f64, ax: f64, az: f64, bx: f64, bz: f64) -> f64 {
    let dx = bx - ax;
    let dz = bz - az;
    let len_sq = dx * dx + dz * dz;
    if len_sq == 0.0 {
        let ex = px - ax;
        let ez = pz - az;
        return ex * ex + ez * ez;
    }
    let t = (((px - ax) * dx + (pz - az) * dz) / len_sq).clamp(0.0, 1.0);
    let proj_x = ax + t * dx;
    let proj_z = az + t * dz;
    let ex = px - proj_x;
    let ez = pz - proj_z;
    ex * ex + ez * ez
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(entity_id: &str, category: &str) -> Value {
        json!({
            "name": category,
            "description": "",
            "category": category,
            "startTime": 0,
            "finishTime": null,
            "entityId": entity_id,
            "unitId": null,
            "x": 0,
            "z": 0,
            "builds": [],
        })
    }

    fn base_envelope() -> Value {
        json!({
            "schema": "faf-bo/1",
            "meta": {
                "name": "run",
                "durationMs": 60_000,
                "map": { "name": "Test", "sizeX": 256, "sizeZ": 256, "playable": null }
            },
            "bo": {
                "name": "ACU",
                "description": "",
                "category": "acu",
                "startTime": 0,
                "finishTime": null,
                "entityId": "0",
                "unitId": null,
                "x": 10,
                "z": 10,
                "builds": [],
            },
            "eco": { "fields": [], "labels": {}, "rows": [] },
            "markers": [],
            "paths": [],
        })
    }

    fn trail() -> Value {
        json!({
            "id": "0",
            "name": "ACU",
            "cat": "acu",
            "ordinal": 1,
            "birth": 0,
            "points": [],
        })
    }

    fn svg_runs(runs: &[Vec<(f64, f64)>]) -> String {
        let mut out = String::new();
        for run in runs {
            for (index, &(x, z)) in run.iter().enumerate() {
                if index == 0 {
                    out.push_str(&format!("M{x},{z}"));
                } else {
                    out.push_str(&format!("L{x},{z}"));
                }
            }
        }
        out
    }

    #[test]
    fn parse_envelope_refuses_invalid_documents() {
        assert!(parse_envelope("").is_none());
        assert!(parse_envelope("not json").is_none());
        assert!(parse_envelope("[]").is_none());
        assert!(parse_envelope(&json!({ "schema": "something-else" }).to_string()).is_none());

        let mut no_duration = base_envelope();
        no_duration["meta"]["durationMs"] = json!(0);
        assert!(parse_envelope(&no_duration.to_string()).is_none());
        assert!(parse_envelope(&base_envelope().to_string()).is_some());
    }

    #[test]
    fn parse_envelope_refuses_unbounded_or_deep_documents() {
        let valid = base_envelope().to_string();
        assert!(
            parse_envelope(&valid.replace("\"durationMs\":60000", "\"durationMs\":1e309"))
                .is_none()
        );
        assert!(
            parse_envelope(&valid.replace("\"durationMs\":60000", "\"durationMs\":1e15")).is_none()
        );
        assert!(
            parse_envelope(&valid.replace("\"durationMs\":60000", "\"durationMs\":1e-300"))
                .is_none()
        );
        assert!(parse_envelope(&valid.replace("\"x\":10", "\"x\":1e309")).is_none());

        // Deeply nested build tree past MAX_BUILD_DEPTH.
        let mut deep = node("leaf", "engie");
        for depth in 0..300 {
            let mut parent = node(&depth.to_string(), "engie");
            parent["builds"] = json!([deep]);
            deep = parent;
        }
        let mut env = base_envelope();
        env["bo"] = deep;
        assert!(parse_envelope(&env.to_string()).is_none());

        let mut broken = base_envelope();
        broken["bo"]["builds"] = json!([{ "entityId": "1" }]);
        assert!(parse_envelope(&broken.to_string()).is_none());

        let mut no_points = base_envelope();
        no_points["paths"] = json!([{ "id": "1" }]);
        assert!(parse_envelope(&no_points.to_string()).is_none());
    }

    #[test]
    fn parse_envelope_refuses_malformed_fields() {
        let mut cases: Vec<(&str, Value)> = Vec::new();
        let mut add = |label: &'static str, mutate: fn(&mut Value)| {
            let mut env = base_envelope();
            mutate(&mut env);
            cases.push((label, env));
        };

        add("numeric child name", |e| {
            let mut child = node("child", "unit");
            child["name"] = json!(42);
            e["bo"]["builds"] = json!([child]);
        });
        add("null node", |e| e["bo"] = Value::Null);
        add("null child", |e| e["bo"]["builds"] = json!([null]));
        add("numeric category", |e| e["bo"]["category"] = json!(1));
        add("numeric entity id", |e| e["bo"]["entityId"] = json!(1));
        add("string start time", |e| e["bo"]["startTime"] = json!("0"));
        add("inverted finish time", |e| {
            e["bo"]["startTime"] = json!(10);
            e["bo"]["finishTime"] = json!(1);
        });
        add("invalid node coordinate", |e| e["bo"]["x"] = Value::Null);
        add("null marker", |e| e["markers"] = json!([null]));
        add("numeric marker name", |e| {
            e["markers"] = json!([{ "type": "Mass", "name": 1, "x": 0, "z": 0 }]);
        });
        add("string marker coordinate", |e| {
            e["markers"] = json!([{ "type": "Mass", "name": "m", "x": "0", "z": 0 }]);
        });
        add("null path", |e| e["paths"] = json!([null]));
        add("numeric path name", |e| {
            let mut p = trail();
            p["name"] = json!(1);
            e["paths"] = json!([p]);
        });
        add("null path category", |e| {
            let mut p = trail();
            p["cat"] = Value::Null;
            e["paths"] = json!([p]);
        });
        add("string ordinal", |e| {
            let mut p = trail();
            p["ordinal"] = json!("1");
            e["paths"] = json!([p]);
        });
        add("string birth time", |e| {
            let mut p = trail();
            p["birth"] = json!("0");
            e["paths"] = json!([p]);
        });
        add("null path point", |e| {
            let mut p = trail();
            p["points"] = json!([null]);
            e["paths"] = json!([p]);
        });
        add("invalid path coordinate", |e| {
            let mut p = trail();
            p["points"] = json!([{ "t": 0, "x": null, "z": 0 }]);
            e["paths"] = json!([p]);
        });
        add("unsorted path samples", |e| {
            let mut p = trail();
            p["points"] = json!([{ "t": 10, "x": 0, "z": 0 }, { "t": 0, "x": 0, "z": 0 }]);
            e["paths"] = json!([p]);
        });
        add("string map", |e| e["meta"]["map"] = json!("map"));
        add("invalid map dimensions", |e| {
            e["meta"]["map"] = json!({ "sizeX": "256" });
        });
        add("subnormal map dimensions", |e| {
            e["meta"]["map"] = json!({ "sizeX": 1e-300 });
        });
        add("incomplete playable rect", |e| {
            e["meta"]["map"] = json!({ "playable": {} });
        });
        add("null metadata", |e| e["meta"] = Value::Null);
        add("numeric run name", |e| e["meta"]["name"] = json!(1));
        add("invalid eco fields", |e| {
            e["eco"] = json!({ "fields": "massStored" });
        });
        add("null eco row", |e| {
            e["eco"] = json!({ "fields": [], "rows": [null] });
        });
        add("short eco row", |e| {
            e["eco"] = json!({ "fields": ["massStored"], "rows": [[0]] });
        });
        add("string eco value", |e| {
            e["eco"] = json!({ "fields": ["massStored"], "rows": [[0, "0"]] });
        });
        add("invalid eco labels", |e| {
            e["eco"] = json!({ "labels": { "massStored": 42 } });
        });

        for (label, env) in cases {
            assert!(
                parse_envelope(&env.to_string()).is_none(),
                "expected refusal for {label}"
            );
        }
    }

    #[test]
    fn parse_envelope_normalizes_missing_legacy_map_and_eco() {
        let mut legacy = base_envelope();
        legacy["meta"] = json!({ "name": "old run", "durationMs": 60_000 });
        legacy.as_object_mut().unwrap().remove("eco");
        let accepted = parse_envelope(&legacy.to_string()).expect("legacy accepted");
        assert_eq!(accepted.meta.map, MapMeta::default());
        assert!(to_lanes(&accepted.bo).is_empty());
        assert!(marker_paths(&accepted).is_empty());
        assert_eq!(run_stalls(&accepted), Stalls::default());
    }

    #[test]
    fn to_lanes_gives_a_lane_to_every_producer_depth_first() {
        let mut fac = node("fac", "factory");
        fac["name"] = json!("Land Factory");
        fac["startTime"] = json!(5_000);
        fac["finishTime"] = json!(30_000);
        let mut eng = node("engie", "engie");
        eng["name"] = json!("Engineer");
        fac["builds"] = json!([eng]);
        let mut mex = node("mex", "mex");
        mex["name"] = json!("Mass Extractor");
        mex["startTime"] = json!(40_000);

        let mut env = base_envelope();
        env["bo"]["entityId"] = json!("acu");
        env["bo"]["builds"] = json!([fac, mex]);

        let parsed = parse_envelope(&env.to_string()).unwrap();
        let lanes = to_lanes(&parsed.bo);
        let ids: Vec<&str> = lanes.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(ids, ["acu", "fac"]);
        let acu_bars: Vec<&str> = lanes[0].bars.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(acu_bars, ["Land Factory", "Mass Extractor"]);
        let fac_bars: Vec<&str> = lanes[1].bars.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(fac_bars, ["Engineer"]);
    }

    #[test]
    fn refine_cat_splits_air_types_out_of_unit_bucket() {
        assert_eq!(refine_cat("unit", "Interceptor"), "interceptor");
        assert_eq!(refine_cat("unit", "Bomber"), "bomber");
        assert_eq!(refine_cat("unit", "Light Assault Bot"), "unit");
        assert_eq!(refine_cat("engie", "Bomber"), "engie");
    }

    #[test]
    fn marker_paths_handles_large_reclaim_runs_and_bounds() {
        let mut env = base_envelope();
        env["meta"]["durationMs"] = json!(3 * 60 * 60 * 1000);
        let builds: Vec<Value> = (0..19_999)
            .map(|i| {
                let mut n = node("0", "reclaim");
                n["startTime"] = json!(i * 500);
                n["finishTime"] = json!(i * 500 + 1);
                n
            })
            .collect();
        env["bo"]["builds"] = Value::Array(builds);
        let t = 19_998 * 500;
        let pts: Vec<Value> = (0..50_000)
            .map(|_| json!({ "t": t, "x": 1, "z": 1 }))
            .collect();
        let mut p = trail();
        p["points"] = Value::Array(pts);
        env["paths"] = json!([p]);

        let accepted = parse_envelope(&env.to_string()).expect("accepted");
        let routes = marker_paths(&accepted);
        assert_eq!(routes[0].points.len(), 50_001);
        assert!(routes[0].points[1..].iter().all(|pt| pt.reclaim));
        assert_eq!(to_lanes(&accepted.bo)[0].bars.len(), 19_999);

        // Duplicate paths refused.
        let mut dup = base_envelope();
        dup["paths"] = json!([trail(), trail()]);
        assert!(parse_envelope(&dup.to_string()).is_none());

        // Overlapping reclaim runs bounded.
        let mut overlap = base_envelope();
        overlap["bo"]["builds"] = Value::Array(
            (0..8)
                .map(|i| {
                    let mut n = node(
                        &i.to_string(),
                        if i % 2 == 1 { "structure" } else { "reclaim" },
                    );
                    n["startTime"] = json!(0);
                    n["finishTime"] = json!(10_000);
                    n
                })
                .collect(),
        );
        let mut op = trail();
        op["points"] = Value::Array(
            (0..30_000)
                .map(|_| json!({ "t": 0, "x": 0, "z": 0 }))
                .collect(),
        );
        overlap["paths"] = json!([op]);
        assert!(parse_envelope(&overlap.to_string()).is_none());
    }

    #[test]
    fn marker_paths_bounds_resource_snapping_and_combined_raw_routes() {
        let mut env = base_envelope();
        env["bo"]["builds"] = json!(["a", "b"]
            .into_iter()
            .map(|id| {
                let mut eng = node(id, "engie");
                eng["builds"] =
                    Value::Array((0..60).map(|i| node(&format!("{id}-{i}"), "mex")).collect());
                eng
            })
            .collect::<Vec<_>>());
        env["markers"] = Value::Array(
            (0..20_000)
                .map(|i| json!({ "type": "Mass", "name": i.to_string(), "x": 0, "z": 0 }))
                .collect(),
        );
        let mut pa = trail();
        pa["id"] = json!("a");
        let mut pb = trail();
        pb["id"] = json!("b");
        env["paths"] = json!([pa.clone()]);
        assert!(parse_envelope(&env.to_string()).is_some());
        env["paths"] = json!([pa, pb]);
        assert!(parse_envelope(&env.to_string()).is_none());

        // Combined raw route points bound.
        let pts: Vec<Value> = (0..60_000)
            .map(|_| json!({ "t": 0, "x": 0, "z": 0 }))
            .collect();
        let mut ra = trail();
        ra["id"] = json!("a");
        ra["points"] = Value::Array(pts.clone());
        let mut rb = trail();
        rb["id"] = json!("b");
        rb["points"] = Value::Array(pts);
        let mut raw_env = base_envelope();
        raw_env["paths"] = json!([ra.clone()]);
        assert!(parse_envelope(&raw_env.to_string()).is_some());
        raw_env["paths"] = json!([ra, rb]);
        assert!(parse_envelope(&raw_env.to_string()).is_none());
    }

    #[test]
    fn marker_paths_snaps_resources_splices_reclaim_and_preserves_raw_trails() {
        // Travel gaps between merged reclaim windows.
        let mut gap_env = base_envelope();
        let mut r1 = node("0", "reclaim");
        r1["startTime"] = json!(10_000);
        r1["finishTime"] = json!(11_000);
        let mut r2 = node("0", "reclaim");
        r2["startTime"] = json!(20_000);
        r2["finishTime"] = json!(21_000);
        gap_env["bo"]["builds"] = json!([r1, r2]);
        let mut gp = trail();
        gp["points"] = json!([
            { "t": 10_500, "x": 0, "z": 0 },
            { "t": 15_000, "x": 0, "z": 0 },
            { "t": 20_500, "x": 0, "z": 0 }
        ]);
        gap_env["paths"] = json!([gp]);
        let accepted = parse_envelope(&gap_env.to_string()).unwrap();
        let flags: Vec<bool> = marker_paths(&accepted)[0]
            .points
            .iter()
            .map(|p| p.reclaim)
            .collect();
        assert_eq!(flags, [false, true, false, true]);

        // Snapping onto resources.
        let mut snap_env = base_envelope();
        let mut m1 = node("m1", "mex");
        m1["x"] = json!(101);
        m1["z"] = json!(99);
        let mut s1 = node("s1", "structure");
        s1["x"] = json!(150);
        s1["z"] = json!(150);
        let mut eng = node("engie", "engie");
        eng["name"] = json!("Engineer");
        eng["x"] = json!(5);
        eng["z"] = json!(5);
        eng["builds"] = json!([m1, s1]);
        snap_env["bo"]["builds"] = json!([eng]);
        snap_env["markers"] = json!([{ "type": "Mass", "name": "mass1", "x": 100, "z": 100 }]);
        snap_env["paths"] = json!([{
            "id": "engie", "name": "Engineer", "cat": "engie", "ordinal": 1, "birth": 0,
            "points": [{ "t": 0, "x": 5, "z": 5 }]
        }]);
        let parsed = parse_envelope(&snap_env.to_string()).unwrap();
        let route = &marker_paths(&parsed)[0];
        assert!(route.derived);
        let coords: Vec<(f64, f64)> = route.points.iter().map(|p| (p.x, p.z)).collect();
        assert_eq!(coords, [(5.0, 5.0), (100.0, 100.0), (150.0, 150.0)]);
        assert!(route.points.iter().all(|p| !p.reclaim));

        // Raw trail for unit that never built anything.
        let mut raw_env = base_envelope();
        raw_env["paths"] = json!([{
            "id": "tank", "name": "Tank", "cat": "unit", "ordinal": 1, "birth": 0,
            "points": [{ "t": 0, "x": 1, "z": 1 }, { "t": 1_000, "x": 2, "z": 2 }]
        }]);
        let parsed = parse_envelope(&raw_env.to_string()).unwrap();
        let route = &marker_paths(&parsed)[0];
        assert!(!route.derived);
        assert_eq!(route.points.len(), 2);
    }

    #[test]
    fn stall_spans_reads_and_closes_open_stalls() {
        let mut env = base_envelope();
        env["eco"] = json!({
            "fields": ["massStored", "engStored"],
            "labels": {},
            "rows": [
                [0, 100, 0],
                [5_000, 100, 300],
                [10_000, 0, 300],
                [15_000, 50, 300],
                [40_000, 0, 300],
            ]
        });
        let parsed = parse_envelope(&env.to_string()).unwrap();
        assert_eq!(
            run_stalls(&parsed),
            Stalls {
                mass: vec![
                    StallSpan {
                        from: 10_000.0,
                        to: 15_000.0
                    },
                    StallSpan {
                        from: 40_000.0,
                        to: 60_000.0
                    }
                ],
                energy: vec![StallSpan {
                    from: 0.0,
                    to: 5_000.0
                }],
            }
        );
        assert!(stall_spans(&parsed, "notAField").is_empty());
    }

    #[test]
    fn ellipsize_and_category_token_match_web_rules() {
        assert_eq!(category_token("constructor"), category_token("unit"));
        assert_eq!(category_token("toString"), category_token("unit"));
        assert_eq!(ellipsize("T1 Engineer", 20), "T1 Engineer");
        assert_eq!(ellipsize("exact", 5), "exact");
        let cut = ellipsize("Experimental Mobile Factory", 12);
        assert_eq!(cut.chars().count(), 12);
        assert!(cut.ends_with('…'));
        assert!(cut.starts_with("Experimenta"));
        assert_eq!(ellipsize("Land Factory HQ", 6), "Land…");
        assert_eq!(mmss(95_000.0), "1:35");
    }

    #[test]
    fn route_geometry_preserves_travel_reclaim_and_gaps() {
        let pts: Vec<RoutePoint> = [false, true, true, false, true, true]
            .into_iter()
            .enumerate()
            .map(|(x, reclaim)| RoutePoint {
                x: x as f64,
                z: x as f64,
                reclaim,
            })
            .collect();
        let geom = route_geometry(&pts);
        assert_eq!(svg_runs(&geom.reclaim), "M1,1L2,2M4,4L5,5");
        assert_eq!(svg_runs(&geom.travel), "M0,0L1,1M2,2L3,3L4,4");
    }
}
