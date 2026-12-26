//! The map's decals (`decals.ts`). Each is drawn as the squares of ground it
//! touches, so what goes to the graphics card is one entry per decal and
//! square. Decals next to each other in the map's order that share their
//! textures go out together; the order itself matters, since later ones cover
//! earlier ones.

use std::collections::HashMap;
use std::rc::Rc;

use faf_domain::native::MapScene;
use faf_domain::protocol::scmap_scene::MapDecal;
use glow::HasContext as _;

use super::assets::Assets;
use super::camera::CameraView;
use super::gl::{bytes_of, uniforms, Gl, Program};
use super::ground::{Ground, SQUARE, SQUARE_INDICES};
use super::math::{box_visible, dot, Vec3};
use super::shaders::DecalPass;

pub const DECAL_MASK: &str = "/textures/engine/decalMask.dds";

/// The square's origin, u, v, then the alpha and the turn.
const FLOATS: usize = 2 + 4 + 4 + 3;

struct PlacedDecal {
    pass: DecalPass,
    textures: Vec<String>,
    position: Vec3,
    /// u and v as `dot(row, position)`.
    u: [f32; 4],
    v: [f32; 4],
    turn: [f32; 2],
    /// Its extent over the ground: least and greatest x and z.
    x: [f32; 2],
    z: [f32; 2],
    far: f32,
    near: f32,
}

struct Batch {
    /// The first decal of the batch, whose textures all of it share.
    decal: usize,
    first: usize,
    count: usize,
}

pub struct Decals {
    gl: Rc<Gl>,
    placed: Vec<PlacedDecal>,
    vertices: glow::VertexArray,
    instances: glow::Buffer,
    batches: HashMap<DecalPass, Vec<Batch>>,
}

pub fn texture_paths(scene: &MapScene) -> Vec<String> {
    scene
        .decals
        .iter()
        .filter(|decal| DecalPass::of_kind(decal.kind).is_some())
        .flat_map(|decal| decal.textures.clone())
        .collect()
}

impl Decals {
    pub fn new(gl: &Rc<Gl>, scene: &MapScene, ground: &Ground) -> Result<Self, String> {
        unsafe {
            let instances = gl.create_buffer()?;
            let vertices = gl.create_vertex_array()?;
            gl.bind_vertex_array(Some(vertices));
            ground.bind_square();
            for location in 1..=4 {
                gl.enable_vertex_attrib_array(location);
                gl.vertex_attrib_divisor(location, 1);
            }
            gl.unbind_vertices();
            Ok(Self {
                gl: gl.clone(),
                placed: scene.decals.iter().filter_map(place).collect(),
                vertices,
                instances,
                batches: HashMap::new(),
            })
        }
    }

    /// Decide what `draw` draws.
    pub fn look(&mut self, camera: &CameraView, ground: &mut Ground) {
        let extents = ground.extents_at(ground.step);
        let span = (SQUARE * ground.step) as f32;
        let mut room: Vec<f32> = Vec::new();
        self.batches.clear();
        for (index, decal) in self.placed.iter().enumerate() {
            let alpha = strength(decal, camera);
            let ([x0, x1], [z0, z1]) = (decal.x, decal.z);
            if alpha < 1. / 255.
                || !box_visible(&camera.planes, [x0, ground.low, z0], [x1, ground.high, z1])
            {
                continue;
            }
            let first = room.len() / FLOATS;
            let cells = |[from, to]: [f32; 2], cells: usize| {
                let last = (to / span).floor();
                let from = (from / span).floor().max(0.) as usize;
                let end = if last < 0. {
                    0
                } else {
                    (last as usize + 1).min(cells)
                };
                from..end
            };
            for row in cells([z0, z1], extents.down) {
                for column in cells([x0, x1], extents.across) {
                    let [low, high] = extents.reach[row * extents.across + column];
                    if low > high {
                        continue;
                    }
                    let min = [column as f32 * span, low, row as f32 * span];
                    let max = [min[0] + span, high, min[2] + span];
                    if !meets(&decal.u, min, max)
                        || !meets(&decal.v, min, max)
                        || !box_visible(&camera.planes, min, max)
                    {
                        continue;
                    }
                    room.extend([min[0], min[2]]);
                    room.extend(decal.u);
                    room.extend(decal.v);
                    room.extend([alpha, decal.turn[0], decal.turn[1]]);
                }
            }
            let count = room.len() / FLOATS - first;
            if count == 0 {
                continue;
            }
            let batches = self.batches.entry(decal.pass).or_default();
            match batches.last_mut() {
                Some(last)
                    if last.first + last.count == first
                        && self.placed[last.decal].textures == decal.textures =>
                {
                    last.count += count;
                }
                _ => batches.push(Batch {
                    decal: index,
                    first,
                    count,
                }),
            }
        }
        unsafe {
            self.gl
                .bind_buffer(glow::ARRAY_BUFFER, Some(self.instances));
            self.gl
                .buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes_of(&room), glow::DYNAMIC_DRAW);
        }
    }

    pub fn has(&self, pass: DecalPass) -> bool {
        self.batches.contains_key(&pass)
    }

    /// With the program in use. A decal whose picture is missing is left out.
    pub fn draw(
        &self,
        pass: DecalPass,
        program: &Program,
        ground: &Ground,
        assets: &Assets,
        nothing: glow::Texture,
    ) {
        let gl = &self.gl;
        let (Some(batches), Some(mask)) = (self.batches.get(&pass), assets.texture(DECAL_MASK))
        else {
            return;
        };
        program.set(&uniforms! {
            Heights: ground.heights,
            Step: ground.step as f32,
            Playable: ground.playable,
            DecalMaskSampler: mask.texture,
        });
        unsafe {
            gl.bind_vertex_array(Some(self.vertices));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.instances));
            for batch in batches {
                let texture = |i: usize| {
                    let path = self.placed[batch.decal].textures.get(i)?;
                    assets.texture(path)
                };
                let Some(picture) = texture(0) else {
                    continue;
                };
                program.set(&uniforms! {
                    DecalAlbedoSampler: picture.texture,
                    DecalSpecSampler: texture(1).map_or(nothing, |found| found.texture),
                });
                let mut offset = batch.first * FLOATS * 4;
                for (location, size) in [(1, 2), (2, 4), (3, 4), (4, 3)] {
                    gl.attribute(location, size, FLOATS * 4, offset);
                    offset += size as usize * 4;
                }
                gl.draw_elements_instanced(
                    glow::TRIANGLES,
                    SQUARE_INDICES,
                    glow::UNSIGNED_SHORT,
                    0,
                    batch.count as i32,
                );
            }
        }
        gl.unbind_vertices();
    }
}

/// Whether 0 to 1 of a texture coordinate reaches into a box.
fn meets(row: &[f32; 4], min: Vec3, max: Vec3) -> bool {
    let (mut low, mut high) = (row[3], row[3]);
    for axis in 0..3 {
        let (a, b) = (row[axis] * min[axis], row[axis] * max[axis]);
        low += a.min(b);
        high += a.max(b);
    }
    high >= 0. && low <= 1.
}

/// It fades out over the second half of its reach, and in below its nearest.
fn strength(decal: &PlacedDecal, camera: &CameraView) -> f32 {
    let distance = camera.width_at(decal.position);
    let share = |limit: f32| ((distance - limit * 0.5) / (limit * 0.5)).clamp(0., 1.);
    if decal.near > 0. {
        share(decal.near)
    } else if decal.far > 0. {
        1. - share(decal.far)
    } else {
        0.
    }
}

fn place(decal: &MapDecal) -> Option<PlacedDecal> {
    let pass = DecalPass::of_kind(decal.kind)?;
    let [sx, sy, sz] = decal.scale;
    if sx == 0. || sy == 0. || sz == 0. {
        return None;
    }
    let [(nx, cx), (ny, cy), (nz, cz)] = decal.rotation.map(f32::sin_cos);
    let rotation = product(
        &product(
            &[[cy, 0., -ny], [0., 1., 0.], [ny, 0., cy]],
            &[[1., 0., 0.], [0., cx, nx], [0., -nx, cx]],
        ),
        &[[cz, nz, 0.], [-nz, cz, 0.], [0., 0., 1.]],
    );
    let [x, _, z] = decal.position;
    let row = |column: usize, scale: f32| {
        let part: Vec3 = std::array::from_fn(|i| rotation[i][column] / scale);
        [part[0], part[1], part[2], -dot(part, decal.position)]
    };
    let reach = |middle: f32, a: f32, b: f32| {
        let ends = [0., a, b, a + b];
        [
            middle + ends.into_iter().fold(0., f32::min),
            middle + ends.into_iter().fold(0., f32::max),
        ]
    };
    Some(PlacedDecal {
        pass,
        textures: decal.textures.clone(),
        position: decal.position,
        u: row(0, sx),
        v: row(2, sz),
        turn: [cy, ny],
        x: reach(x, sx * cy, -sz * ny),
        z: reach(z, sx * ny, sz * cy),
        far: decal.cut_off,
        near: decal.near_cut_off,
    })
}

fn product(a: &[Vec3; 3], b: &[Vec3; 3]) -> [Vec3; 3] {
    std::array::from_fn(|row| {
        std::array::from_fn(|column| (0..3).map(|k| a[row][k] * b[k][column]).sum())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_decal_runs_from_its_corner_along_its_own_axes() {
        let decal = place(&MapDecal {
            kind: 1,
            textures: vec!["a".into()],
            scale: [10., 1., 20.],
            position: [100., 5., 50.],
            rotation: [0.; 3],
            cut_off: 100.,
            near_cut_off: 0.,
        })
        .unwrap();
        assert_eq!((decal.x, decal.z), ([100., 110.], [50., 70.]));
        let u = |x: f32| dot([decal.u[0], decal.u[1], decal.u[2]], [x, 5., 50.]) + decal.u[3];
        assert!(u(100.).abs() < 1e-4 && (u(110.) - 1.).abs() < 1e-4);
        assert!(meets(&decal.u, [96., 0., 48.], [112., 9., 64.]));
        assert!(!meets(&decal.u, [112., 0., 48.], [128., 9., 64.]));
    }
}
