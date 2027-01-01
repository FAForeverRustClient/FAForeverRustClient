//! What the pathing and reclaim views show, worked out from the map's own
//! regions: which of them are worth a name, which starts they join, where
//! their borders run, and where the reclaim lies thickest.

use faf_app::infra::map_analysis::{MapAreas, StartPosition};
use faf_domain::protocol::map_bounds::PlayableBounds;
use faf_domain::protocol::map_reclaim::ReclaimSummary;
use faf_domain::protocol::navigation::{Ground, NavGrid, NavLayer};

/// The pictures' side in pixels, whatever the map's size: one per ogrid on a
/// 20 km map.
pub const SIDE: usize = 1024;
/// As many areas get a name of their own, unless more of them hold a start.
const NAMED_AREAS: usize = 8;
/// The alphabet, and so the most names there are.
const MAX_NAMES: usize = 26;
/// The cells of an area too small to name, after every named one.
pub const REST: u8 = u8::MAX;
/// An area without starts or mass smaller than this share is not named.
const LEAST_SHARE: f32 = 0.01;
/// Obstacles of fewer pixels do not push an area's name away: a map is full
/// of single steep ogrids that separate nothing.
const LEAST_OBSTACLE: usize = 400;
/// How far from its marker a start looks for ground, in ogrids: some markers
/// stand on a steep spot.
const START_REACH: i32 = 8;
/// The most places named on the reclaim view.
const SPOTS: usize = 6;
/// Shades of the reclaim view's scale.
pub const LEVELS: usize = 5;
/// How far a bin's mass spreads in the reclaim picture, in bins.
const SPREAD: f32 = 1.3;

/// How a map lies in its square preview: along the long side, centred on the
/// short one.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    width: usize,
    height: usize,
}

impl Frame {
    fn side(self) -> usize {
        self.width.max(self.height).max(1)
    }

    /// The ogrid under the middle of a pixel, if there is map there.
    fn ogrid(self, x: usize, y: usize) -> Option<(usize, usize)> {
        let side = self.side();
        let along = |pixel: usize, extent: usize| {
            ((2 * pixel + 1) * side / (2 * SIDE))
                .checked_sub((side - extent) / 2)
                .filter(|at| *at < extent)
        };
        Some((along(x, self.width)?, along(y, self.height)?))
    }

    /// A position in ogrids as shares of the preview.
    fn share(self, x: f32, z: f32) -> [f32; 2] {
        let side = self.side() as f32;
        [
            (x + (side - self.width as f32) / 2.) / side,
            (z + (side - self.height as f32) / 2.) / side,
        ]
    }
}

pub struct Analysis {
    pub has_water: bool,
    pub starts: Vec<Start>,
    pub layers: Vec<Layer>,
    pub reclaim: Reclaim,
}

/// A start position, in shares of the preview.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Start {
    pub slot: u32,
    pub at: [f32; 2],
}

/// One kind of unit's view.
pub struct Layer {
    pub layer: NavLayer,
    /// Per pixel: 0 where the units cannot go, else the area from 1 in
    /// `areas`, or [`REST`].
    pub cells: Vec<u8>,
    /// Per pixel, the ground itself; none outside the playable map.
    pub ground: Vec<Option<Ground>>,
    pub areas: Vec<Area>,
    /// The areas not named, and their share of the map together.
    pub rest: usize,
    pub rest_share: f32,
    /// Of the playable map, level or nearly so, and steep but passable.
    pub open_share: f32,
    pub steep_share: f32,
    /// Starts where these units cannot go.
    pub stranded: usize,
}

/// One area these units can move about in.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    /// The slots that start in it.
    pub starts: Vec<u32>,
    pub mass: u32,
    /// Of the playable map.
    pub share: f32,
    /// Where its name stands, in shares of the preview.
    pub at: [f32; 2],
}

/// What a layer says about the starts, the question it is opened for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Connected,
    Split(usize),
    /// So many starts are where the units cannot go.
    Stranded(usize),
    /// No start is on it: so many areas of water.
    Areas(usize),
    Nowhere,
}

impl Layer {
    /// What lies at a pixel: an area's cell value, or 0 for blocked ground.
    /// Passable ground too small to be an area is no part of one.
    pub fn at(&self, x: usize, y: usize) -> Option<u8> {
        let at = y * SIDE + x;
        match (self.cells.get(at)?, self.ground.get(at)?) {
            (0, Some(Ground::Blocked)) => Some(0),
            (0, _) | (_, None) => None,
            (cell, _) => Some(*cell),
        }
    }

    pub fn verdict(&self) -> Verdict {
        let held = self.areas.iter().filter(|a| !a.starts.is_empty()).count();
        match (held, self.stranded) {
            (0, _) => match self.areas.len() + self.rest {
                0 => Verdict::Nowhere,
                count => Verdict::Areas(count),
            },
            (1, 0) => Verdict::Connected,
            (1, stranded) => Verdict::Stranded(stranded),
            (count, _) => Verdict::Split(count),
        }
    }
}

/// The name of the area at `index`: A, B, C.
pub fn area_name(index: usize) -> String {
    char::from(b'A' + index.min(MAX_NAMES - 1) as u8).to_string()
}

pub struct Reclaim {
    pub mass: f64,
    pub energy: f64,
    pub props: usize,
    pub valued: usize,
    pub wrecks: bool,
    /// Per pixel, how thick the mass lies: 0 for none, 255 for the most.
    pub heat: Vec<u8>,
    pub spots: Vec<Spot>,
}

/// A place with much mass close together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// In shares of the preview.
    pub at: [f32; 2],
    pub radius: f32,
    pub mass: f64,
    /// Of all the mass on the map.
    pub share: f32,
}

impl From<MapAreas> for Analysis {
    fn from(map: MapAreas) -> Self {
        let (width, height) = (map.width as usize, map.height as usize);
        let frame = Frame { width, height };
        let starts: Vec<Start> = map
            .starts
            .iter()
            .map(|start| Start {
                slot: start.slot,
                at: frame.share(start.x, start.z),
            })
            .collect();
        let layers = map
            .layers
            .iter()
            .map(|grid| layer(grid, frame, map.playable, &map.starts, &starts))
            .collect();
        Self {
            has_water: map.has_water,
            layers,
            reclaim: reclaim(&map.reclaim, map.wrecks, frame),
            starts,
        }
    }
}

fn layer(
    grid: &NavGrid,
    frame: Frame,
    playable: Option<PlayableBounds>,
    positions: &[StartPosition],
    starts: &[Start],
) -> Layer {
    // An ogrid is played on where its far corner is, as the game has it.
    let inside = |column: usize, row: usize| {
        playable.is_none_or(|bounds| bounds.contains(column as f32 + 1., row as f32 + 1.))
    };
    let (mut played, mut open, mut steep) = (0_usize, 0_usize, 0_usize);
    for (cell, ground) in grid.ground.iter().enumerate() {
        played += usize::from(inside(cell % frame.width, cell / frame.width));
        open += usize::from(*ground == Ground::Open);
        steep += usize::from(*ground == Ground::Steep);
    }
    let share = |size: usize| (size as f32 / played.max(1) as f32).min(1.);
    let mut slots = vec![Vec::new(); grid.regions.len()];
    let mut stranded = 0;
    for start in positions {
        match region_near(grid, start) {
            0 => stranded += 1,
            region => slots[region as usize - 1].push(start.slot),
        }
    }

    // The areas with starts by slot, then the others by size.
    let mut order: Vec<usize> = (0..grid.regions.len()).collect();
    order.sort_by_key(|&index| {
        (
            slots[index].first().copied().unwrap_or(u32::MAX),
            std::cmp::Reverse(grid.regions[index].size),
        )
    });
    let held = slots.iter().filter(|slots| !slots.is_empty()).count();
    let mut named: Vec<usize> = order
        .into_iter()
        .filter(|&index| {
            let region = &grid.regions[index];
            !slots[index].is_empty() || region.mass > 0 || share(region.size) >= LEAST_SHARE
        })
        .collect();
    let most = held.clamp(NAMED_AREAS, MAX_NAMES);
    if let Some(&cut) = named.get(most) {
        // Maps are symmetric: an island is not named where its twin is not.
        let twin = grid.regions[cut].size;
        named.truncate(most);
        while named.last().is_some_and(|&index| {
            slots[index].is_empty() && grid.regions[index].size <= twin + twin / 10
        }) {
            named.pop();
        }
    }

    let mut classes = vec![REST; grid.regions.len() + 1];
    classes[0] = 0;
    for (position, &index) in named.iter().enumerate() {
        classes[index + 1] = position as u8 + 1;
    }
    let mut cells = vec![0_u8; SIDE * SIDE];
    let mut ground = vec![None; SIDE * SIDE];
    for y in 0..SIDE {
        for x in 0..SIDE {
            if let Some((column, row)) = frame.ogrid(x, y) {
                let at = row * frame.width + column;
                cells[y * SIDE + x] = classes[grid.cells[at] as usize];
                ground[y * SIDE + x] = inside(column, row).then(|| grid.ground[at]);
            }
        }
    }
    let distances = border_distances(&cells);
    let places = name_places(&cells, &distances, named.len(), starts);

    let reached: usize = grid.regions.iter().map(|region| region.size).sum();
    let named_size: usize = named.iter().map(|&index| grid.regions[index].size).sum();
    Layer {
        layer: grid.layer,
        cells,
        ground,
        areas: named
            .iter()
            .zip(places)
            .map(|(&index, at)| Area {
                starts: std::mem::take(&mut slots[index]),
                mass: grid.regions[index].mass,
                share: share(grid.regions[index].size),
                at,
            })
            .collect(),
        rest: grid.regions.len() - named.len(),
        rest_share: share(reached - named_size),
        open_share: share(open),
        steep_share: share(steep),
        stranded,
    }
}

/// The region a start stands in, or the nearest within [`START_REACH`]; 0
/// where there is none. Ships never start anywhere.
fn region_near(grid: &NavGrid, start: &StartPosition) -> u32 {
    if grid.layer == NavLayer::Naval {
        return 0;
    }
    let (x, z) = (start.x.floor() as i32, start.z.floor() as i32);
    let mut nearest = (i32::MAX, 0);
    for dz in -START_REACH..=START_REACH {
        for dx in -START_REACH..=START_REACH {
            let (column, row) = (x + dx, z + dz);
            if column < 0 || row < 0 || column >= grid.width as i32 || row >= grid.height as i32 {
                continue;
            }
            let region = grid.cells[(row as u32 * grid.width + column as u32) as usize];
            let distance = dx * dx + dz * dz;
            if region != 0 && distance < nearest.0 {
                nearest = (distance, region);
            }
        }
    }
    nearest.1
}

/// Per pixel, how far the nearest obstacle worth avoiding is, in thirds of a
/// pixel (a 3-4 chamfer distance). The picture's own edge is no border.
fn border_distances(cells: &[u8]) -> Vec<u16> {
    let mut distances = vec![u16::MAX; cells.len()];
    let mut seen = vec![false; cells.len()];
    let mut obstacle = Vec::new();
    for from in 0..cells.len() {
        if cells[from] != 0 || seen[from] {
            continue;
        }
        obstacle.clear();
        obstacle.push(from);
        seen[from] = true;
        let mut next = 0;
        while next < obstacle.len() {
            let at = obstacle[next];
            next += 1;
            let (x, y) = (at % SIDE, at / SIDE);
            let neighbours = [
                (x > 0).then(|| at - 1),
                (x + 1 < SIDE).then(|| at + 1),
                (y > 0).then(|| at - SIDE),
                (y + 1 < SIDE).then(|| at + SIDE),
            ];
            for neighbour in neighbours.into_iter().flatten() {
                if cells[neighbour] == 0 && !seen[neighbour] {
                    seen[neighbour] = true;
                    obstacle.push(neighbour);
                }
            }
        }
        if obstacle.len() >= LEAST_OBSTACLE {
            for &at in &obstacle {
                distances[at] = 0;
            }
        }
    }

    let mut relax = |x: usize, y: usize, forward: bool| {
        let at = y * SIDE + x;
        let mut best = distances[at];
        let mut take =
            |from: usize, step: u16| best = best.min(distances[from].saturating_add(step));
        if forward {
            if x > 0 {
                take(at - 1, 3);
            }
            if y > 0 {
                take(at - SIDE, 3);
                if x > 0 {
                    take(at - SIDE - 1, 4);
                }
                if x + 1 < SIDE {
                    take(at - SIDE + 1, 4);
                }
            }
        } else {
            if x + 1 < SIDE {
                take(at + 1, 3);
            }
            if y + 1 < SIDE {
                take(at + SIDE, 3);
                if x + 1 < SIDE {
                    take(at + SIDE + 1, 4);
                }
                if x > 0 {
                    take(at + SIDE - 1, 4);
                }
            }
        }
        distances[at] = best;
    };
    for y in 0..SIDE {
        for x in 0..SIDE {
            relax(x, y, true);
        }
    }
    for y in (0..SIDE).rev() {
        for x in (0..SIDE).rev() {
            relax(x, y, false);
        }
    }
    distances
}

/// Where each named area has the most room for its name: far from its
/// borders, the picture's edge and the start markers.
fn name_places(cells: &[u8], distances: &[u16], areas: usize, starts: &[Start]) -> Vec<[f32; 2]> {
    const STEP: usize = 4;
    let middle = |pixel: usize| (pixel as f32 + 0.5) / SIDE as f32;
    let mut best = vec![(-1_f32, [0.5, 0.5]); areas];
    for y in (0..SIDE).step_by(STEP) {
        for x in (0..SIDE).step_by(STEP) {
            let class = cells[y * SIDE + x];
            if class == 0 || class == REST {
                continue;
            }
            let at = [middle(x), middle(y)];
            let edge = x.min(y).min(SIDE - 1 - x).min(SIDE - 1 - y) as f32;
            let mut room = (f32::from(distances[y * SIDE + x]) / 3.).min(edge);
            for start in starts {
                let away = (start.at[0] - at[0]).hypot(start.at[1] - at[1]) * SIDE as f32;
                room = room.min(away);
            }
            let place = &mut best[usize::from(class) - 1];
            if room > place.0 {
                *place = (room, at);
            }
        }
    }
    best.into_iter().map(|(_, at)| at).collect()
}

fn reclaim(summary: &ReclaimSummary, wrecks: bool, frame: Frame) -> Reclaim {
    let finite = |value: f64| if value.is_finite() { value } else { 0. };
    Reclaim {
        mass: finite(summary.mass),
        energy: finite(summary.energy),
        props: summary.props,
        valued: summary.valued,
        wrecks,
        heat: heat(summary, frame),
        spots: spots(summary, frame),
    }
}

/// The mass as a smooth field. Bin by bin it would be a mosaic of squares in
/// which neither the map nor a rock field can be made out.
fn heat(summary: &ReclaimSummary, frame: Frame) -> Vec<u8> {
    let (columns, rows) = (summary.columns as usize, summary.rows as usize);
    let field = spread(&summary.mass_bins, columns, rows);
    let full = full_heat(&field);
    let mut heat = vec![0_u8; SIDE * SIDE];
    // Between the middles of the four bins around an ogrid.
    let around = |ogrid: usize, bins: usize| {
        let at = ((ogrid as f32 + 0.5) / summary.bin.max(1) as f32 - 0.5).max(0.);
        let first = (at as usize).min(bins - 1);
        (first, (first + 1).min(bins - 1), at.fract())
    };
    for y in 0..SIDE {
        for x in 0..SIDE {
            if let Some((column, row)) = frame.ogrid(x, y) {
                let (left, right, across) = around(column, columns);
                let (top, bottom, down) = around(row, rows);
                let along = |row: usize| {
                    let (from, to) = (field[row * columns + left], field[row * columns + right]);
                    from + (to - from) * across
                };
                let (above, below) = (along(top), along(bottom));
                heat[y * SIDE + x] = warmth(above + (below - above) * down, full);
            }
        }
    }
    heat
}

/// The bins' mass spread over their neighbours, a Gaussian along each side.
fn spread(bins: &[f32], columns: usize, rows: usize) -> Vec<f32> {
    let reach = (3. * SPREAD).ceil() as isize;
    let weights: Vec<f32> = (-reach..=reach)
        .map(|off| (-((off * off) as f32) / (2. * SPREAD * SPREAD)).exp())
        .collect();
    let sum: f32 = weights.iter().sum();
    let pass = |from: &[f32], across: bool| -> Vec<f32> {
        (0..columns * rows)
            .map(|cell| {
                let (column, row) = ((cell % columns) as isize, (cell / columns) as isize);
                let mass: f32 = (-reach..=reach)
                    .zip(&weights)
                    .filter_map(|(off, weight)| {
                        let (x, y) = if across {
                            (column + off, row)
                        } else {
                            (column, row + off)
                        };
                        let inside =
                            (0..columns as isize).contains(&x) && (0..rows as isize).contains(&y);
                        inside.then(|| from[y as usize * columns + x as usize] * weight)
                    })
                    .sum();
                mass / sum
            })
            .collect()
    };
    pass(&pass(bins, true), false)
}

/// The mass that is as hot as it gets: what all but the densest fiftieth of
/// the ground with mass stays under, so one rich rock field does not leave the
/// rest cold.
fn full_heat(field: &[f32]) -> f32 {
    let most = field.iter().copied().fold(0., f32::max);
    let mut held: Vec<f32> = field
        .iter()
        .copied()
        .filter(|mass| *mass > most / 200.)
        .collect();
    held.sort_by(f32::total_cmp);
    held.get(held.len() * 49 / 50).copied().unwrap_or(0.)
}

/// How hot `mass` is. The root lifts the middle, which mass lies in most.
fn warmth(mass: f32, full: f32) -> u8 {
    if mass <= 0. || full <= 0. {
        return 0;
    }
    ((mass / full).min(1.).sqrt() * f32::from(u8::MAX)).round() as u8
}

/// The places with the most mass within a short walk, richest first and
/// without overlap.
fn spots(summary: &ReclaimSummary, frame: Frame) -> Vec<Spot> {
    let (columns, rows) = (summary.columns as i32, summary.rows as i32);
    let reach = (columns.max(rows) / 20).max(1);
    let mut bins = summary.mass_bins.clone();
    let total: f64 = bins.iter().map(|mass| f64::from(*mass)).sum();
    let within = |column: i32, row: i32| {
        (-reach..=reach)
            .flat_map(move |dy| (-reach..=reach).map(move |dx| (dx, dy)))
            .filter(move |(dx, dy)| dx * dx + dy * dy <= reach * reach)
            .map(move |(dx, dy)| (column + dx, row + dy))
            .filter(move |(x, y)| (0..columns).contains(x) && (0..rows).contains(y))
            .map(move |(x, y)| (y * columns + x) as usize)
    };
    let mut found: Vec<Spot> = Vec::new();
    let mut taken: Vec<(i32, i32)> = Vec::new();
    while found.len() < SPOTS {
        let mut best = (0_f64, 0, 0);
        for row in 0..rows {
            for column in 0..columns {
                let apart = taken.iter().all(|(x, y)| {
                    let (dx, dy) = (x - column, y - row);
                    dx * dx + dy * dy > 4 * reach * reach
                });
                if !apart || bins[(row * columns + column) as usize] <= 0. {
                    continue;
                }
                let mass = within(column, row).map(|at| f64::from(bins[at])).sum();
                if mass > best.0 {
                    best = (mass, column, row);
                }
            }
        }
        let (mass, column, row) = best;
        // Below a quarter of the richest place, or a fiftieth of it all, a
        // place is not worth the trip over any other.
        let least = found.first().map_or(0., |first| first.mass / 4.);
        if mass <= 0. || mass < least.max(total / 50.) {
            break;
        }
        for at in within(column, row) {
            bins[at] = 0.;
        }
        taken.push((column, row));
        let middle = |bin: i32| (bin as f32 + 0.5) * summary.bin as f32;
        found.push(Spot {
            at: frame.share(middle(column), middle(row)),
            radius: (reach as f32 + 0.5) * summary.bin as f32 / frame.side() as f32,
            mass,
            share: (mass / total) as f32,
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::protocol::navigation::NavRegion;
    use std::prelude::rust_2021::test;

    fn ground_of(cells: &[u32]) -> Vec<Ground> {
        let ground = |cell: &u32| match cell {
            0 => Ground::Blocked,
            _ => Ground::Open,
        };
        cells.iter().map(ground).collect()
    }

    /// A 64 by 64 map whose land is cut in two by a wall four ogrids wide.
    fn divided(mass: [u32; 2]) -> NavGrid {
        let cells: Vec<u32> = (0..64 * 64)
            .map(|cell| match cell % 64 {
                0..30 => 1,
                30..34 => 0,
                _ => 2,
            })
            .collect();
        let region = |id: u32| NavRegion {
            id,
            size: 30 * 64,
            mass: mass[id as usize - 1],
            hydrocarbons: 0,
        };
        NavGrid {
            layer: NavLayer::Land,
            width: 64,
            height: 64,
            ground: ground_of(&cells),
            cells,
            regions: vec![region(1), region(2)],
        }
    }

    const FRAME: Frame = Frame {
        width: 64,
        height: 64,
    };

    fn view(grid: &NavGrid, positions: &[(u32, f32, f32)]) -> Layer {
        let positions: Vec<_> = positions
            .iter()
            .map(|&(slot, x, z)| StartPosition { slot, x, z })
            .collect();
        let starts: Vec<_> = positions
            .iter()
            .map(|start| Start {
                slot: start.slot,
                at: FRAME.share(start.x, start.z),
            })
            .collect();
        layer(grid, FRAME, None, &positions, &starts)
    }

    #[test]
    fn starts_on_both_sides_of_a_wall_are_split() {
        let split = view(&divided([1, 2]), &[(1, 50., 20.), (2, 10., 20.)]);
        assert_eq!(split.verdict(), Verdict::Split(2));
        // Slot 1's side is A, though it is the second region.
        assert_eq!(
            (split.areas[0].starts.as_slice(), split.areas[0].mass),
            (&[1][..], 2)
        );
        assert_eq!(split.cells[SIDE / 2 * SIDE + SIDE - 1], 1);
        assert_eq!(split.cells[SIDE / 2 * SIDE + SIDE / 2], 0);

        let together = view(&divided([0, 0]), &[(1, 50., 20.), (2, 50., 40.)]);
        assert_eq!(together.verdict(), Verdict::Connected);
        assert!(together.areas[1].starts.is_empty());
    }

    #[test]
    fn of_two_islands_as_large_as_each_other_both_are_named_or_none() {
        // Ten islands in columns of six ogrids, the last three of a size.
        let mut grid = divided([0, 0]);
        let size = |island: usize| if island < 7 { 60 - island * 4 } else { 20 };
        grid.cells = (0..64 * 64)
            .map(|cell| {
                let (island, column) = (cell % 64 / 6, cell % 64 % 6);
                let land = island < 10 && column > 0 && cell / 64 < size(island);
                if land {
                    island as u32 + 1
                } else {
                    0
                }
            })
            .collect();
        grid.regions = (0..10)
            .map(|island| NavRegion {
                id: island as u32 + 1,
                size: size(island) * 5,
                mass: 1,
                hydrocarbons: 0,
            })
            .collect();
        let view = view(&grid, &[]);
        assert_eq!((view.areas.len(), view.rest), (7, 3));
    }

    #[test]
    fn a_start_on_a_steep_spot_counts_for_the_ground_beside_it() {
        let wall = view(&divided([0, 0]), &[(1, 31., 20.)]);
        assert_eq!((wall.stranded, wall.areas[0].starts.len()), (0, 1));
    }

    #[test]
    fn ships_speak_of_waters_and_not_of_starts() {
        let mut grid = divided([0, 0]);
        grid.layer = NavLayer::Naval;
        assert_eq!(view(&grid, &[(1, 50., 20.)]).verdict(), Verdict::Areas(2));
        grid.cells.fill(0);
        grid.ground.fill(Ground::Blocked);
        grid.regions.clear();
        let dry = view(&grid, &[(1, 50., 20.)]);
        assert_eq!(dry.verdict(), Verdict::Nowhere);
        assert_eq!((dry.open_share, dry.steep_share), (0., 0.));
    }

    #[test]
    fn names_keep_clear_of_walls_but_not_of_single_steep_ogrids() {
        let mut grid = divided([0, 0]);
        grid.cells[10 * 64 + 10] = 0;
        let view = view(&grid, &[]);
        let pixel = |x: usize, z: usize| (z * 16 + 8) * SIDE + x * 16 + 8;
        // Beside the wall, and beside the one steep ogrid.
        let distances = border_distances(&view.cells);
        assert!(distances[pixel(29, 40)] < 40);
        assert!(distances[pixel(11, 10)] > 500);
        // The name stands inside its own area.
        let [x, y] = view.areas[0].at;
        let at = (y * SIDE as f32) as usize * SIDE + (x * SIDE as f32) as usize;
        assert_eq!(view.cells[at], 1);
    }

    #[test]
    fn the_ground_is_shown_by_the_ogrid_and_only_where_the_map_is_played() {
        let mut grid = divided([0, 0]);
        grid.ground[40 * 64 + 10] = Ground::Steep;
        // The mesh closes this ogrid, the ground under it is fine.
        grid.cells[40 * 64 + 12] = 0;
        let bounds = PlayableBounds {
            x0: 0,
            z0: 32,
            x1: 64,
            z1: 64,
        };
        let view = layer(&grid, FRAME, Some(bounds), &[], &[]);
        let ground = |x: usize, z: usize| view.ground[(z * 16 + 8) * SIDE + x * 16 + 8];
        assert_eq!(ground(10, 40), Some(Ground::Steep));
        assert_eq!(ground(12, 40), Some(Ground::Open));
        assert_eq!(ground(31, 40), Some(Ground::Blocked));
        assert_eq!(ground(10, 10), None);
    }

    #[test]
    fn a_map_that_is_not_square_lies_in_the_middle_of_its_picture() {
        let wide = Frame {
            width: 512,
            height: 256,
        };
        assert_eq!(wide.ogrid(0, 0), None);
        assert_eq!(wide.ogrid(0, SIDE / 4), Some((0, 0)));
        assert_eq!(wide.ogrid(SIDE - 1, SIDE * 3 / 4 - 1), Some((511, 255)));
        assert_eq!(wide.ogrid(0, SIDE * 3 / 4), None);
        assert_eq!(wide.share(256., 0.), [0.5, 0.25]);
    }

    #[test]
    fn the_richest_places_come_first_and_do_not_overlap() {
        let mut mass_bins = vec![0.; 64 * 64];
        mass_bins[10 * 64 + 10] = 100.;
        mass_bins[10 * 64 + 11] = 100.;
        mass_bins[50 * 64 + 50] = 90.;
        mass_bins[30 * 64 + 30] = 4.;
        let found = spots(
            &ReclaimSummary {
                mass: 294.,
                energy: 0.,
                props: 4,
                valued: 4,
                bin: 4,
                columns: 64,
                rows: 64,
                mass_bins,
            },
            Frame {
                width: 256,
                height: 256,
            },
        );
        let masses: Vec<_> = found.iter().map(|spot| spot.mass).collect();
        assert_eq!(masses, [200., 90.]);
    }

    #[test]
    fn more_mass_is_never_colder() {
        let field: Vec<f32> = (0..100).map(|mass| mass as f32).collect();
        let full = full_heat(&field);
        let warm: Vec<u8> = field.iter().map(|mass| warmth(*mass, full)).collect();
        assert!(warm.is_sorted());
        assert_eq!((warm[0], warm[99]), (0, u8::MAX));
        // No mass anywhere is cold everywhere.
        assert_eq!(warmth(0., full_heat(&[0.; 4])), 0);
    }

    #[test]
    fn mass_spreads_evenly_and_none_is_made() {
        let mut bins = vec![0.; 32 * 32];
        bins[16 * 32 + 16] = 100.;
        let field = spread(&bins, 32, 32);
        assert!((field.iter().sum::<f32>() - 100.).abs() < 0.1);
        assert!(field[16 * 32 + 16] > field[16 * 32 + 17]);
        assert!((field[16 * 32 + 15] - field[17 * 32 + 16]).abs() < 0.001);
    }
}
