//! What the pathing and reclaim views show, worked out from the map's own
//! terrain and props: what each ogrid is to a layer's units, and where the
//! reclaim lies thickest.

use faf_app::infra::map_analysis::MapAreas;
use faf_domain::protocol::map_bounds::PlayableBounds;
use faf_domain::protocol::map_reclaim::{PropValue, ReclaimKind, Reclaimable};
use faf_domain::protocol::navigation::{Ground, NavGrid, NavLayer};

/// The pictures' side in pixels, whatever the map's size: one per ogrid on a
/// 20 km map.
pub const SIDE: usize = 1024;
/// Shades of the reclaim view's scale.
pub const LEVELS: usize = 5;
/// The reclaim is added up in this many bins along the map.
const BINS: usize = 128;
/// How far a bin's mass spreads in the reclaim picture, in bins.
const SPREAD: f32 = 1.3;
/// Mass below this share of the thickest is left off the reclaim picture.
/// Nearly every map has a tree or a pebble everywhere, and showing them all
/// would show nothing.
const LEAST_HEAT: f32 = 0.12;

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
    /// Per pixel, the ground itself; none outside the playable map.
    pub ground: Vec<Option<Ground>>,
    /// Of the playable map, level or nearly so, and passable but too uneven
    /// to build on.
    pub open_share: f32,
    pub steep_share: f32,
}

impl Layer {
    /// The ground at a pixel, if it is played on.
    pub fn at(&self, x: usize, y: usize) -> Option<Ground> {
        self.ground.get(y * SIDE + x).copied().flatten()
    }
}

/// The kinds of reclaim there are filters for, in their order.
pub const KINDS: [ReclaimKind; 4] = [
    ReclaimKind::Wreck,
    ReclaimKind::Tree,
    ReclaimKind::Rock,
    ReclaimKind::Other,
];

/// A rectangle from one corner to the opposite one, in shares of the preview.
pub type Corners = [[f32; 2]; 2];

pub struct Reclaim {
    things: Vec<Reclaimable>,
    frame: Frame,
    playable: Option<PlayableBounds>,
    /// The kinds shown and counted, as in [`KINDS`].
    shown: [bool; KINDS.len()],
    /// The mass that is as hot as it gets, from every kind together: leaving
    /// one out must not make the others look like more.
    full: f32,
    /// Per pixel, how thick the mass lies: 0 for little or none, 255 for the
    /// most. None outside the playable map.
    pub heat: Vec<Option<u8>>,
}

impl Reclaim {
    fn new(things: Vec<Reclaimable>, frame: Frame, playable: Option<PlayableBounds>) -> Self {
        let mut reclaim = Self {
            things,
            frame,
            playable,
            shown: [true; KINDS.len()],
            full: 0.,
            heat: Vec::new(),
        };
        reclaim.full = full_heat(&reclaim.field());
        reclaim.heat = reclaim.heat();
        reclaim
    }

    pub fn shown(&self) -> [bool; KINDS.len()] {
        self.shown
    }

    /// Show and count the kind at `index` of [`KINDS`], or leave it out.
    pub fn show(&mut self, index: usize, shown: bool) {
        if self.shown[index] != shown {
            self.shown[index] = shown;
            self.heat = self.heat();
        }
    }

    fn things_shown(&self) -> impl Iterator<Item = &Reclaimable> {
        self.things.iter().filter(|thing| {
            KINDS
                .iter()
                .zip(self.shown)
                .any(|(kind, shown)| shown && *kind == thing.kind)
        })
    }

    /// What there is of one kind, shown or not.
    pub fn of_kind(&self, kind: ReclaimKind) -> PropValue {
        total(self.things.iter().filter(|thing| thing.kind == kind))
    }

    /// What there is of the kinds shown.
    pub fn whole(&self) -> PropValue {
        total(self.things_shown())
    }

    /// What there is of them in a box.
    pub fn within(&self, [from, to]: Corners) -> PropValue {
        let between = |at: f32, axis: usize| {
            (from[axis].min(to[axis])..=from[axis].max(to[axis])).contains(&at)
        };
        total(self.things_shown().filter(|thing| {
            let [x, y] = self.frame.share(thing.x, thing.z);
            between(x, 0) && between(y, 1)
        }))
    }
}

fn total<'a>(things: impl Iterator<Item = &'a Reclaimable>) -> PropValue {
    let (mass, energy) = things.fold((0_f64, 0_f64), |(mass, energy), thing| {
        (
            mass + f64::from(thing.value.mass),
            energy + f64::from(thing.value.energy),
        )
    });
    PropValue {
        mass: mass as f32,
        energy: energy as f32,
    }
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
            .map(|grid| layer(grid, frame, map.playable))
            .collect();
        Self {
            has_water: map.has_water,
            layers,
            reclaim: Reclaim::new(map.reclaimables, frame, map.playable),
            starts,
        }
    }
}

/// Whether an ogrid is played on: where its far corner is, as the game has it.
fn played_on(playable: Option<PlayableBounds>, column: usize, row: usize) -> bool {
    playable.is_none_or(|bounds| bounds.contains(column as f32 + 1., row as f32 + 1.))
}

fn layer(grid: &NavGrid, frame: Frame, playable: Option<PlayableBounds>) -> Layer {
    let (mut played, mut open, mut steep) = (0_usize, 0_usize, 0_usize);
    for (cell, ground) in grid.ground.iter().enumerate() {
        if played_on(playable, cell % frame.width, cell / frame.width) {
            played += 1;
            open += usize::from(*ground == Ground::Open);
            steep += usize::from(*ground == Ground::Steep);
        }
    }
    let share = |size: usize| size as f32 / played.max(1) as f32;
    let mut ground = vec![None; SIDE * SIDE];
    for y in 0..SIDE {
        for x in 0..SIDE {
            ground[y * SIDE + x] = frame
                .ogrid(x, y)
                .filter(|(column, row)| played_on(playable, *column, *row))
                .map(|(column, row)| grid.ground[row * frame.width + column]);
        }
    }
    Layer {
        layer: grid.layer,
        ground,
        open_share: share(open),
        steep_share: share(steep),
    }
}

impl Reclaim {
    /// Ogrids a side of a bin, and how many bins the map is wide and high.
    fn bins(&self) -> (usize, usize, usize) {
        let bin = (self.frame.side() / BINS).max(4);
        let along = |extent: usize| extent.div_ceil(bin).max(1);
        (bin, along(self.frame.width), along(self.frame.height))
    }

    /// The mass shown as a smooth field. Bin by bin it would be a mosaic of
    /// squares in which neither the map nor a rock field can be made out.
    fn field(&self) -> Vec<f32> {
        let (bin, columns, rows) = self.bins();
        let mut bins = vec![0_f32; columns * rows];
        for thing in self.things_shown() {
            let column = (thing.x.max(0.) as usize / bin).min(columns - 1);
            let row = (thing.z.max(0.) as usize / bin).min(rows - 1);
            bins[row * columns + column] += thing.value.mass;
        }
        spread(&bins, columns, rows)
    }

    fn heat(&self) -> Vec<Option<u8>> {
        let frame = self.frame;
        let (bin, columns, rows) = self.bins();
        let field = self.field();
        let mut heat = vec![None; SIDE * SIDE];
        // Between the middles of the four bins around an ogrid.
        let around = |ogrid: usize, bins: usize| {
            let at = ((ogrid as f32 + 0.5) / bin as f32 - 0.5).max(0.);
            let first = (at as usize).min(bins - 1);
            (first, (first + 1).min(bins - 1), at.fract())
        };
        for y in 0..SIDE {
            for x in 0..SIDE {
                let ogrid = frame
                    .ogrid(x, y)
                    .filter(|(column, row)| played_on(self.playable, *column, *row));
                if let Some((column, row)) = ogrid {
                    let (left, right, across) = around(column, columns);
                    let (top, bottom, down) = around(row, rows);
                    let along = |row: usize| {
                        let (from, to) =
                            (field[row * columns + left], field[row * columns + right]);
                        from + (to - from) * across
                    };
                    let (above, below) = (along(top), along(bottom));
                    heat[y * SIDE + x] = Some(warmth(above + (below - above) * down, self.full));
                }
            }
        }
        heat
    }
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

/// How hot `mass` is, counted from [`LEAST_HEAT`]. In proportion, so twice
/// the mass also looks it.
fn warmth(mass: f32, full: f32) -> u8 {
    if mass <= 0. || full <= 0. {
        return 0;
    }
    let share = ((mass / full).min(1.) - LEAST_HEAT) / (1. - LEAST_HEAT);
    (share.max(0.) * f32::from(u8::MAX)).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::rust_2021::test;

    const FRAME: Frame = Frame {
        width: 64,
        height: 64,
    };

    #[test]
    fn the_ground_is_shown_by_the_ogrid_and_only_where_the_map_is_played() {
        // Land cut in two by a wall four ogrids wide, with one steep ogrid.
        let mut ground: Vec<Ground> = (0..64 * 64)
            .map(|cell| match cell % 64 {
                30..34 => Ground::Blocked,
                _ => Ground::Open,
            })
            .collect();
        ground[40 * 64 + 10] = Ground::Steep;
        let grid = NavGrid {
            layer: NavLayer::Land,
            width: 64,
            height: 64,
            cells: vec![0; ground.len()],
            ground,
            regions: Vec::new(),
        };
        let bounds = PlayableBounds {
            x0: 0,
            z0: 32,
            x1: 64,
            z1: 64,
        };
        let view = layer(&grid, FRAME, Some(bounds));
        let at = |x: usize, z: usize| view.at(x * 16 + 8, z * 16 + 8);
        assert_eq!(at(10, 40), Some(Ground::Steep));
        assert_eq!(at(12, 40), Some(Ground::Open));
        assert_eq!(at(31, 40), Some(Ground::Blocked));
        assert_eq!(at(10, 10), None);
        // What is not played on counts for nothing either.
        assert!((view.open_share + view.steep_share - 60. / 64.).abs() < 0.001);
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
    fn a_box_counts_what_lies_in_it_of_the_kinds_shown() {
        let thing = |kind, x, z, mass| Reclaimable {
            kind,
            x,
            z,
            value: PropValue { mass, energy: 1. },
        };
        let things = vec![
            thing(ReclaimKind::Wreck, 16., 16., 100.),
            thing(ReclaimKind::Rock, 20., 20., 10.),
            thing(ReclaimKind::Tree, 60., 60., 1.),
        ];
        let mut reclaim = Reclaim::new(things, FRAME, None);
        // Drawn from the lower right to the upper left.
        let drawn = [[0.5, 0.5], [0.1, 0.1]];
        assert_eq!(reclaim.whole().mass, 111.);
        assert_eq!(reclaim.within(drawn).mass, 110.);
        reclaim.show(0, false);
        let left = reclaim.within(drawn);
        assert_eq!((left.mass, left.energy), (10., 1.));
        assert_eq!(reclaim.whole().mass, 11.);
        assert_eq!(reclaim.of_kind(ReclaimKind::Wreck).mass, 100.);
    }

    #[test]
    fn leaving_a_kind_out_never_makes_the_others_hotter() {
        let thing = |kind, at, mass| Reclaimable {
            kind,
            x: at,
            z: at,
            value: PropValue { mass, energy: 0. },
        };
        let things = vec![
            thing(ReclaimKind::Rock, 10., 100.),
            thing(ReclaimKind::Tree, 50., 40.),
        ];
        let mut reclaim = Reclaim::new(things, FRAME, None);
        let hottest = |reclaim: &Reclaim| reclaim.heat.iter().flatten().copied().max();
        let trees = 50 * 16 * SIDE + 50 * 16;
        let before = reclaim.heat[trees];
        reclaim.show(2, false);
        assert_eq!(reclaim.heat[trees], before);
        assert!(hottest(&reclaim) < Some(u8::MAX));
    }

    #[test]
    fn more_mass_is_never_colder_and_a_little_is_not_shown() {
        let field: Vec<f32> = (0..100).map(|mass| mass as f32).collect();
        let full = full_heat(&field);
        let warm: Vec<u8> = field.iter().map(|mass| warmth(*mass, full)).collect();
        assert!(warm.is_sorted());
        assert_eq!((warm[0], warm[5], warm[99]), (0, 0, u8::MAX));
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
