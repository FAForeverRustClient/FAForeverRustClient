//! The frame the game puts around a map (`border.ts`, "Render World Border"),
//! always the Seraphim one here. `UpdateWorldBorderState` in FAForever/fa
//! picks its meshes by the map's shape, and `MapImager` in the engine places
//! them.

use std::rc::Rc;

use faf_domain::native::MapScene;
use glow::HasContext as _;

use super::assets::Assets;
use super::gl::{uniforms, Gl, Program, Uniform};
use super::ground::sides;
use super::math::Vec3;
use super::mesh::Mesh;
use super::shaders::{BORDER_FRAGMENT, BORDER_VERTEX};

/// `UniformScale` of the meshes: they are made for a map 512 ogrids wide.
const SCALE: f32 = 1. / 512.;

#[derive(Debug, PartialEq)]
struct Shape {
    name: &'static str,
    /// The side of the map the mesh's width goes along.
    along: u32,
    turned: bool,
}

/// The game has frames for square maps and for those twice as wide as high.
/// For one twice as high as wide it draws none; here that is the wide one,
/// turned.
fn border_for(width: u32, height: u32) -> Option<Shape> {
    let shape = |name, along, turned| {
        Some(Shape {
            name,
            along,
            turned,
        })
    };
    if width == height {
        shape("squ_sera", width, false)
    } else if width == height * 2 {
        shape("hor_sera", width, false)
    } else if height == width * 2 {
        shape("hor_sera", height, true)
    } else {
        None
    }
}

/// The mesh, its colours, normals and specular map of the frame and of the
/// details on it.
fn files(shape: &Shape) -> [[String; 4]; 2] {
    ["", "_a"].map(|part| {
        ["lod0.scm", "albedo.dds", "normalsts.dds", "specteam.dds"]
            .map(|end| format!("/meshes/game/map-border_{}{part}_{end}", shape.name))
    })
}

/// Around what is played on.
fn shape_of(scene: &MapScene) -> Option<Shape> {
    let area = scene.playable;
    border_for(area.x1 - area.x0, area.z1 - area.z0)
}

pub fn texture_paths(scene: &MapScene) -> Vec<String> {
    shape_of(scene).iter().flat_map(files).flatten().collect()
}

struct Part {
    files: [String; 4],
    mesh: Option<Mesh>,
}

pub struct Border {
    gl: Rc<Gl>,
    shape: Option<Shape>,
    parts: Vec<Part>,
    middle: Vec3,
    program: Program,
}

impl Border {
    /// `low` and `high` are the lowest and the highest point of the ground.
    pub fn new(gl: &Rc<Gl>, scene: &MapScene, low: f32, high: f32) -> Result<Self, String> {
        let shape = shape_of(scene);
        let [x0, z0, x1, z1] = sides(scene.playable);
        Ok(Self {
            gl: gl.clone(),
            parts: shape
                .iter()
                .flat_map(files)
                .map(|files| Part { files, mesh: None })
                .collect(),
            shape,
            middle: [
                (x0 + x1) / 2.,
                (low + high) / 2. + scene.border_elevation,
                (z0 + z1) / 2.,
            ],
            program: Program::new(gl, "border", BORDER_VERTEX, BORDER_FRAGMENT, &[])?,
        })
    }

    pub fn draw(&mut self, shared: &[Uniform], assets: &mut Assets) -> Result<(), String> {
        let Some(shape) = &self.shape else {
            return Ok(());
        };
        let gl = &self.gl;
        unsafe { gl.enable(glow::CULL_FACE) };
        self.program.start().set(shared).set(&uniforms! {
            Middle: self.middle,
            Scale: shape.along as f32 * SCALE,
            Turn: if shape.turned { [0., 1.] } else { [1., 0.] },
        });
        for part in &mut self.parts {
            if part.mesh.is_none() {
                if let Some(mesh) = assets.take_mesh(&part.files[0]) {
                    part.mesh = Some(Mesh::new(gl, &mesh)?);
                }
            }
            let texture = |i: usize| assets.texture(&part.files[i]);
            let (Some(mesh), Some(albedo), Some(normals), Some(specular)) =
                (&part.mesh, texture(1), texture(2), texture(3))
            else {
                continue;
            };
            self.program.set(&uniforms! {
                albedoSampler: albedo.texture,
                normalsSampler: normals.texture,
                specularSampler: specular.texture,
            });
            unsafe {
                gl.bind_vertex_array(Some(mesh.vertices));
                gl.draw_elements(glow::TRIANGLES, mesh.index_count, glow::UNSIGNED_SHORT, 0);
            }
        }
        gl.unbind_vertices();
        unsafe { gl.disable(glow::CULL_FACE) };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_follows_the_map_s_shape() {
        let name = |width, height| border_for(width, height).map(|s| (s.name, s.along, s.turned));
        assert_eq!(name(512, 512), Some(("squ_sera", 512, false)));
        assert_eq!(name(1024, 512), Some(("hor_sera", 1024, false)));
        assert_eq!(name(512, 1024), Some(("hor_sera", 1024, true)));
        assert_eq!(name(1024, 256), None);
    }
}
