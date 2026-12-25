//! The trees, rocks and wrecks (`props.ts`). Every kind of prop has a few
//! meshes, finest first, and which one is drawn depends on how much of the
//! world fits across the screen where the prop stands. All props with the
//! same mesh go to the graphics card in one call.

use std::collections::HashMap;
use std::rc::Rc;

use faf_domain::native::{MapScene, PropLod};
use faf_domain::protocol::scmap_scene::EnvironmentCube;
use glow::HasContext as _;

use super::assets::{key_of, Assets};
use super::camera::CameraView;
use super::gl::{bytes_of, plain_texture, uniforms, Gl, Program, Texture, Uniform};
use super::ground::sides;
use super::math::{box_visible, Plane};
use super::mesh::Mesh;
use super::scene::{SceneData, PROP_WORDS};
use super::shaders::{
    mesh_technique, MeshShadow, MeshTechnique, MESH_FRAGMENT, MESH_SHADOW_FRAGMENT,
    MESH_SHADOW_VERTEX, MESH_VERTEX,
};

pub const BRDF_LOOKUP: &str = "/textures/engine/anisotropiclookup.dds";
/// FAF's first army colour; the props of a map belong to nobody.
const TEAM_COLOUR: [f32; 3] = [67. / 255., 110. / 255., 238. / 255.];
/// Three rows of a matrix, then how solid it is.
const FLOATS: usize = 13;
/// Past its last mesh a prop fades out over this distance, and is gone below
/// 0.2.
const FADE: f32 = 20.;
const FAINTEST: f32 = 0.2;

struct Instances {
    buffer: glow::Buffer,
    values: Vec<f32>,
}

impl Instances {
    fn new(gl: &Gl) -> Result<Self, String> {
        Ok(Self {
            buffer: unsafe { gl.create_buffer()? },
            values: Vec::new(),
        })
    }

    fn count(&self) -> i32 {
        (self.values.len() / FLOATS) as i32
    }

    fn send(&self, gl: &Gl) {
        if self.values.is_empty() {
            return;
        }
        unsafe {
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.buffer));
            gl.buffer_data_u8_slice(
                glow::ARRAY_BUFFER,
                bytes_of(&self.values),
                glow::DYNAMIC_DRAW,
            );
        }
    }

    /// Draw `mesh` where these are.
    fn draw(&self, gl: &Gl, mesh: &Mesh) {
        unsafe {
            gl.bind_vertex_array(Some(mesh.vertices));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.buffer));
            for row in 0..3 {
                gl.attribute(6 + row, 4, FLOATS * 4, row as usize * 16);
            }
            gl.attribute(9, 1, FLOATS * 4, 48);
            for location in 6..=9 {
                gl.vertex_attrib_divisor(location, 1);
            }
            gl.draw_elements_instanced(
                glow::TRIANGLES,
                mesh.index_count,
                glow::UNSIGNED_SHORT,
                0,
                self.count(),
            );
        }
    }
}

struct Kind {
    lod: PropLod,
    technique: MeshTechnique,
    /// `None` while its file is still on the way, or is damaged.
    mesh: Option<Rc<Mesh>>,
    /// What the camera sees, and what throws a shadow into its view.
    seen: Instances,
    shading: Instances,
}

struct Prop {
    model: usize,
    matrix: [f32; 12],
    size: f32,
}

struct Fallback {
    albedo: Texture,
    normals: Texture,
    none: Texture,
    cube: Texture,
}

pub struct Props {
    gl: Rc<Gl>,
    /// Per model, its levels of detail.
    kinds: Vec<Vec<Kind>>,
    props: Vec<Prop>,
    cubes: Vec<EnvironmentCube>,
    programs: HashMap<(bool, bool, &'static [&'static str]), Program>,
    meshes: HashMap<String, Rc<Mesh>>,
    fallback: Fallback,
}

/// The files of every mesh and its textures.
pub fn texture_paths(scene: &MapScene) -> Vec<String> {
    scene
        .props
        .iter()
        .flat_map(|model| &model.lods)
        .filter(|lod| mesh_technique(&lod.shader).is_some())
        .flat_map(|lod| [&lod.mesh, &lod.albedo, &lod.normals, &lod.specular])
        .cloned()
        .collect()
}

impl Props {
    pub fn new(gl: &Rc<Gl>, scene: &MapScene, data: &SceneData) -> Result<Self, String> {
        let mut kinds = Vec::new();
        for model in &scene.props {
            let mut lods = Vec::new();
            for lod in &model.lods {
                if let Some(technique) = mesh_technique(&lod.shader) {
                    lods.push(Kind {
                        lod: lod.clone(),
                        technique,
                        mesh: None,
                        seen: Instances::new(gl)?,
                        shading: Instances::new(gl)?,
                    });
                }
            }
            kinds.push(lods);
        }
        let [x0, z0, x1, z1] = sides(scene.playable);
        let props = data
            .props
            .as_chunks()
            .0
            .iter()
            .map(|words| {
                let model = words[0] as usize;
                let scale = scene.props.get(model).map_or(0., |model| model.scale);
                read_prop(words, model, scale)
            })
            .filter(|prop| {
                let (x, z) = (prop.matrix[3], prop.matrix[11]);
                (x0..=x1).contains(&x) && (z0..=z1).contains(&z)
            })
            .collect();
        Ok(Self {
            gl: gl.clone(),
            kinds,
            props,
            cubes: scene.environment_cubes.clone(),
            programs: HashMap::new(),
            meshes: HashMap::new(),
            fallback: Fallback {
                albedo: plain_texture(gl, [128, 128, 128, 255], false)?,
                normals: plain_texture(gl, [128, 128, 128, 128], false)?,
                none: plain_texture(gl, [0, 0, 0, 0], false)?,
                cube: plain_texture(gl, [0, 0, 0, 255], true)?,
            },
        })
    }

    /// Decide what `draw` draws; `light` bounds what can throw a shadow.
    pub fn look(
        &mut self,
        camera: &CameraView,
        light: Option<&[Plane; 6]>,
        assets: &mut Assets,
    ) -> Result<(), String> {
        for kind in self.kinds.iter_mut().flatten() {
            if kind.mesh.is_none() {
                let key = key_of(&kind.lod.mesh);
                if let Some(mesh) = assets.take_mesh(&key) {
                    let mesh = Rc::new(Mesh::new(&self.gl, &mesh)?);
                    self.meshes.insert(key.clone(), mesh);
                }
                kind.mesh = self.meshes.get(&key).cloned();
            }
            kind.seen.values.clear();
            kind.shading.values.clear();
        }
        for prop in &self.props {
            let Some(kinds) = self.kinds.get_mut(prop.model) else {
                continue;
            };
            if kinds.is_empty() || prop.size == 0. {
                continue;
            }
            let place = [prop.matrix[3], prop.matrix[7], prop.matrix[11]];
            let distance = camera.width_at(place);
            let fitting = kinds
                .iter()
                .position(|kind| kind.lod.cut_off <= 0. || kind.lod.cut_off >= distance)
                .unwrap_or(kinds.len() - 1);
            let kind = &mut kinds[fitting];
            let Some(mesh) = &kind.mesh else {
                continue;
            };
            let fade = if kind.lod.cut_off <= 0. {
                1.
            } else {
                (1. - (distance - kind.lod.cut_off) / FADE).min(1.)
            };
            if fade < FAINTEST {
                continue;
            }
            let reach = mesh.radius * prop.size;
            let (min, max) = (place.map(|at| at - reach), place.map(|at| at + reach));
            if box_visible(&camera.planes, min, max) {
                kind.seen.values.extend(prop.matrix);
                kind.seen.values.push(fade);
            }
            if kind.technique.shadow != MeshShadow::None
                && light.is_some_and(|planes| box_visible(planes, min, max))
            {
                kind.shading.values.extend(prop.matrix);
                kind.shading.values.push(fade);
            }
        }
        for kind in self.kinds.iter().flatten() {
            kind.seen.send(&self.gl);
            kind.shading.send(&self.gl);
        }
        Ok(())
    }

    /// The props before the water, or those the game draws after it.
    pub fn draw(&mut self, late: bool, shared: &[Uniform], assets: &Assets) -> Result<(), String> {
        let gl = self.gl.clone();
        let brdf = assets.texture(BRDF_LOOKUP).unwrap_or(self.fallback.none);
        unsafe { gl.enable(glow::CULL_FACE) };
        for kind in self.kinds.iter().flatten() {
            let technique = &kind.technique;
            let Some(mesh) = &kind.mesh else {
                continue;
            };
            if kind.seen.count() == 0 || technique.late != late {
                continue;
            }
            let environment =
                environment_of(&self.cubes, technique, assets).unwrap_or(self.fallback.cube);
            unsafe {
                gl.color_mask(true, true, true, technique.glows);
                if technique.blend {
                    gl.enable(glow::BLEND);
                    gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                } else {
                    gl.disable(glow::BLEND);
                }
            }
            let texture =
                |path: &str, instead: Texture| assets.texture(path).unwrap_or(instead).texture;
            let own = uniforms! {
                albedoSampler: texture(&kind.lod.albedo, self.fallback.albedo),
                normalsSampler: texture(&kind.lod.normals, self.fallback.normals),
                specularSampler: texture(&kind.lod.specular, self.fallback.none),
                environmentSampler: environment.texture,
                anisotropicSampler: brdf.texture,
                envLodBias: (environment.width as f32 / 512.).log2(),
                alphaRef: technique.alpha_ref,
                teamColor: TEAM_COLOUR,
            };
            program_for(&mut self.programs, &gl, false, technique)?
                .start()
                .set(shared)
                .set(&own);
            kind.seen.draw(&gl, mesh);
        }
        gl.unbind_vertices();
        unsafe {
            gl.color_mask(true, true, true, true);
            gl.disable(glow::BLEND);
            gl.disable(glow::CULL_FACE);
        }
        Ok(())
    }

    pub fn draw_shadows(&mut self, shared: &[Uniform], assets: &Assets) -> Result<(), String> {
        let gl = self.gl.clone();
        for kind in self.kinds.iter().flatten() {
            let Some(mesh) = &kind.mesh else {
                continue;
            };
            if kind.shading.count() == 0 {
                continue;
            }
            let albedo = assets
                .texture(&kind.lod.albedo)
                .unwrap_or(self.fallback.albedo);
            program_for(&mut self.programs, &gl, true, &kind.technique)?
                .start()
                .set(shared)
                .set(&uniforms! { albedoSampler: albedo.texture });
            kind.shading.draw(&gl, mesh);
        }
        gl.unbind_vertices();
        Ok(())
    }
}

fn read_prop(words: &[u32; PROP_WORDS], model: usize, scale: f32) -> Prop {
    let word = |at: usize| f32::from_bits(words[at]);
    let sizes: [f32; 3] = std::array::from_fn(|axis| word(13 + axis) * scale);
    let mut matrix = [0.; 12];
    for row in 0..3 {
        for axis in 0..3 {
            matrix[row * 4 + axis] = word(4 + axis * 3 + row) * sizes[axis];
        }
        matrix[row * 4 + 3] = word(1 + row);
    }
    Prop {
        model,
        matrix,
        size: sizes.into_iter().map(f32::abs).fold(0., f32::max),
    }
}

/// The map can give each faction's things a reflection of their own.
fn environment_of(
    cubes: &[EnvironmentCube],
    technique: &MeshTechnique,
    assets: &Assets,
) -> Option<Texture> {
    let faction = match technique.defines[0] {
        "UNIT_AEON" | "UNIT_AEON_CZAR" => "<aeon>",
        "UNIT_INSECT" => "<cybran>",
        "UNIT_SERAPHIM" => "<seraphim>",
        "UNIT_UEF" => "<uef>",
        _ => "<default>",
    };
    let named = |name: &str| {
        cubes
            .iter()
            .find(|cube| cube.name.eq_ignore_ascii_case(name))
    };
    let cube = named(faction)
        .or_else(|| named("<default>"))
        .or(cubes.first())?;
    assets.texture(&cube.texture)
}

fn program_for<'a>(
    programs: &'a mut HashMap<(bool, bool, &'static [&'static str]), Program>,
    gl: &Rc<Gl>,
    shadow: bool,
    technique: &MeshTechnique,
) -> Result<&'a Program, String> {
    use std::collections::hash_map::Entry;
    let clip = shadow && technique.shadow == MeshShadow::Clip;
    Ok(match programs.entry((shadow, clip, technique.defines)) {
        Entry::Occupied(known) => known.into_mut(),
        Entry::Vacant(room) => {
            let mut defines = technique.defines.to_vec();
            if clip {
                defines.push("CLIP");
            }
            let (vertex, fragment) = if shadow {
                (MESH_SHADOW_VERTEX, MESH_SHADOW_FRAGMENT)
            } else {
                (MESH_VERTEX, MESH_FRAGMENT)
            };
            let name = format!("prop {}", technique.defines[0]);
            room.insert(Program::new(gl, &name, vertex, fragment, &defines)?)
        }
    })
}
