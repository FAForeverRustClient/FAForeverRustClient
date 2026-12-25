//! The ground (`ground.ts`): its heights as a texture, the squares of it that
//! are in view, and the textures of its layers. Every pass over the ground
//! goes through `Ground::draw`, with the program that pass uses.

use std::collections::HashMap;
use std::rc::Rc;

use faf_domain::native::{MapArea, MapScene};
use faf_domain::protocol::scmap_scene::GroundLayer;
use glow::HasContext as _;

use super::assets::Assets;
use super::files::parse_dds;
use super::gl::{
    bytes_of, bytes_of_words, empty_texture, plain_texture, sample, uniforms, upload_dds, Gl,
    Program, Texture, Uniform, Uniforms, Wrap,
};
use super::math::{box_visible, Plane};
use super::scene::SceneData;
use super::shaders::{HEIGHT_NORMALS, SCREEN_VERTEX, WATER_MAP};

/// Quads along the side of one square.
pub const SQUARE: usize = 16;
pub const SQUARE_INDICES: i32 = (SQUARE * SQUARE * 6) as i32;
const COARSEST_STEP: usize = 8;
/// An ogrid narrower than this many pixels does not need corners of its own.
const PIXELS_PER_QUAD: f32 = 1.5;
const LARGEST_LAYER: u32 = 2048;
/// The water's height where there is none: far below everything.
pub const NO_WATER: f32 = -10000.;

/// The lowest and highest point of each square, for one step. Where nothing of
/// a square is played on, the lowest is above the highest.
pub struct Extents {
    pub across: usize,
    pub down: usize,
    /// Low, then high.
    pub reach: Vec<[f32; 2]>,
}

pub struct Ground {
    gl: Rc<Gl>,
    width: usize,
    height: usize,
    height_scale: f32,
    samples: Vec<u16>,
    area: MapArea,
    /// West, north, east and south, as the shaders want it.
    pub playable: [f32; 4],
    pub heights: glow::Texture,
    pub low: f32,
    pub high: f32,
    /// Where the water ends up in the shaders: far below where there is none.
    pub water_elevation: f32,
    pub abyss_elevation: f32,
    extents: HashMap<usize, Rc<Extents>>,
    vertices: glow::VertexArray,
    origins: glow::Buffer,
    corners: glow::Buffer,
    indices: glow::Buffer,
    skirt: (glow::VertexArray, i32),
    height_normals: glow::Texture,
    pub water_map: glow::Texture,
    pub layers: Uniforms,
    squares: i32,
    pub step: usize,
}

impl Ground {
    pub fn new(gl: &Rc<Gl>, scene: &MapScene, data: &mut SceneData) -> Result<Self, String> {
        let (width, height) = (scene.width, scene.height);
        let water = &scene.water;
        let elevation = |value: f32| if water.present { value } else { NO_WATER };
        let samples = std::mem::take(&mut data.heights);
        if samples.len() != (width as usize + 1) * (height as usize + 1) {
            return Err("the map's heights do not fit its size".into());
        }
        let area = scene.playable;
        if area.x0 >= area.x1 || area.z0 >= area.z1 || area.x1 > width || area.z1 > height {
            return Err("the map's playable area is not on it".into());
        }
        unsafe {
            let heights = empty_texture(gl, glow::R16UI, width + 1, height + 1, glow::NEAREST)?;
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 2);
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                width as i32 + 1,
                height as i32 + 1,
                glow::RED_INTEGER,
                glow::UNSIGNED_SHORT,
                glow::PixelUnpackData::Slice(Some(bytes_of_words(&samples))),
            );

            let vertices = gl.create_vertex_array()?;
            gl.bind_vertex_array(Some(vertices));
            let (corners, indices) = square(gl)?;
            let origins = gl.create_buffer()?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(origins));
            gl.attribute(1, 2, 0, 0);
            gl.vertex_attrib_divisor(1, 1);
            gl.unbind_vertices();

            let mut ground = Self {
                gl: gl.clone(),
                width: width as usize,
                height: height as usize,
                height_scale: scene.height_scale,
                samples,
                area: scene.playable,
                playable: sides(scene.playable),
                heights,
                low: 0.,
                high: 0.,
                water_elevation: elevation(water.elevation),
                abyss_elevation: elevation(water.elevation_abyss),
                extents: HashMap::new(),
                vertices,
                origins,
                corners,
                indices,
                skirt: (vertices, 0),
                height_normals: heights,
                water_map: heights,
                layers: Vec::new(),
                squares: 0,
                step: 1,
            };
            let finest = ground.extents_at(1);
            let ends = |at: usize, pick: fn(f32, f32) -> f32| {
                finest.reach.iter().map(|reach| reach[at]).reduce(pick)
            };
            ground.low = ends(0, f32::min).unwrap_or(0.);
            ground.high = ends(1, f32::max).unwrap_or(0.);
            ground.skirt = ground.make_skirt()?;
            ground.height_normals =
                ground.compute(HEIGHT_NORMALS, "height-normals", width, height, &[])?;
            let bytes = |block: &[u8]| -> Result<glow::Texture, String> {
                let (across, down) = (width / 2, height / 2);
                if block.len() < across as usize * down as usize {
                    return Err("the map's water does not fit its size".into());
                }
                let texture = empty_texture(gl, glow::R8, across, down, glow::NEAREST)?;
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    0,
                    0,
                    across as i32,
                    down as i32,
                    glow::RED,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(block)),
                );
                Ok(texture)
            };
            let (foam, flatness) = (bytes(&data.foam)?, bytes(&data.flatness)?);
            ground.water_map = ground.compute(
                WATER_MAP,
                "water-map",
                width / 2,
                height / 2,
                &uniforms! {
                    Foam: foam,
                    Flatness: flatness,
                    WaterElevation: ground.water_elevation,
                    AbyssElevation: ground.abyss_elevation,
                    HasWater: water.present,
                },
            )?;
            gl.delete_texture(foam);
            gl.delete_texture(flatness);
            Ok(ground)
        }
    }

    /// The corners and triangles of a square, for the vertex array that is
    /// bound.
    pub fn bind_square(&self) {
        unsafe {
            self.gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.corners));
            self.gl
                .bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.indices));
        }
        self.gl.attribute(0, 2, 0, 0);
    }

    /// One of the pictures the engine works out from the heights.
    fn compute(
        &self,
        shader: &str,
        name: &str,
        width: u32,
        height: u32,
        values: &[Uniform],
    ) -> Result<glow::Texture, String> {
        let gl = &self.gl;
        let texture = empty_texture(gl, glow::RGBA8, width, height, glow::LINEAR)?;
        let program = Program::new(gl, name, SCREEN_VERTEX, shader, &[])?;
        unsafe {
            let frame = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(frame));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(texture),
                0,
            );
            gl.viewport(0, 0, width as i32, height as i32);
            program.start().set(values).set(&uniforms! {
                Heights: self.heights,
                HeightScale: self.height_scale,
                Playable: self.playable,
            });
            gl.draw_screen();
            gl.delete_framebuffer(frame);
        }
        Ok(texture)
    }

    pub fn height_at(&self, x: f32, z: f32) -> f32 {
        let [x0, z0, x1, z1] = self.playable;
        self.sample(
            x.round().clamp(x0, x1) as usize,
            z.round().clamp(z0, z1) as usize,
        )
    }

    fn sample(&self, x: usize, z: usize) -> f32 {
        f32::from(self.samples[z * (self.width + 1) + x]) * self.height_scale
    }

    /// Coarser where an ogrid is hardly wider than a pixel.
    pub fn choose_step(&mut self, ogrids_across: f32, pixels_across: f32) {
        let mut step = 1;
        while step < COARSEST_STEP
            && pixels_across / ogrids_across * (step as f32) < PIXELS_PER_QUAD
        {
            step *= 2;
        }
        self.step = step;
    }

    pub fn extents_at(&mut self, step: usize) -> Rc<Extents> {
        if let Some(known) = self.extents.get(&step) {
            return known.clone();
        }
        let span = SQUARE * step;
        let (across, down) = (self.width.div_ceil(span), self.height.div_ceil(span));
        let [west, north, east, south] = corners_of(self.area);
        let reach = (0..across * down)
            .map(|square| {
                let (x0, z0) = (square % across * span, square / across * span);
                let mut reach = [f32::INFINITY, f32::NEG_INFINITY];
                if x0 >= east || z0 >= south || x0 + span <= west || z0 + span <= north {
                    return reach;
                }
                for z in z0.max(north)..=(z0 + span).min(south) {
                    for x in x0.max(west)..=(x0 + span).min(east) {
                        let y = self.sample(x, z);
                        reach = [reach[0].min(y), reach[1].max(y)];
                    }
                }
                reach
            })
            .collect();
        let extents = Rc::new(Extents {
            across,
            down,
            reach,
        });
        self.extents.insert(step, extents.clone());
        extents
    }

    /// Decide which squares `draw` draws.
    pub fn look(&mut self, planes: &[Plane]) {
        let extents = self.extents_at(self.step);
        let span = (SQUARE * self.step) as f32;
        let mut origins = Vec::new();
        for (square, [low, high]) in extents.reach.iter().enumerate() {
            let x = (square % extents.across) as f32 * span;
            let z = (square / extents.across) as f32 * span;
            if low <= high && box_visible(planes, [x, *low, z], [x + span, *high, z + span]) {
                origins.extend([x, z]);
            }
        }
        self.squares = (origins.len() / 2) as i32;
        unsafe {
            self.gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.origins));
            self.gl.buffer_data_u8_slice(
                glow::ARRAY_BUFFER,
                bytes_of(&origins),
                glow::DYNAMIC_DRAW,
            );
        }
    }

    /// With the program in use.
    pub fn draw(&self, program: &Program) {
        program.set(&uniforms! {
            Heights: self.heights,
            HeightScale: self.height_scale,
            Step: self.step as f32,
            Playable: self.playable,
        });
        unsafe {
            self.gl.bind_vertex_array(Some(self.vertices));
            self.gl.draw_elements_instanced(
                glow::TRIANGLES,
                SQUARE_INDICES,
                glow::UNSIGNED_SHORT,
                0,
                self.squares,
            );
        }
        self.gl.unbind_vertices();
    }

    pub fn draw_skirt(&self) {
        unsafe {
            self.gl.bind_vertex_array(Some(self.skirt.0));
            self.gl.draw_arrays(glow::TRIANGLES, 0, self.skirt.1);
        }
        self.gl.unbind_vertices();
    }

    /// From the edge of what is played on straight down to its lowest point.
    fn make_skirt(&self) -> Result<(glow::VertexArray, i32), String> {
        let [x0, z0, x1, z1] = corners_of(self.area);
        let edge: Vec<(usize, usize)> = (x0..x1)
            .map(|x| (x, z0))
            .chain((z0..z1).map(|z| (x1, z)))
            .chain((x0 + 1..=x1).rev().map(|x| (x, z1)))
            .chain((z0 + 1..=z1).rev().map(|z| (x0, z)))
            .collect();
        let low = self.low;
        let corners: Vec<f32> = edge
            .iter()
            .enumerate()
            .flat_map(|(i, &(x, z))| {
                let (nx, nz) = edge[(i + 1) % edge.len()];
                let (y, ny) = (self.sample(x, z), self.sample(nx, nz));
                let [x, z, nx, nz] = [x, z, nx, nz].map(|side| side as f32);
                [
                    x, y, z, nx, ny, nz, x, low, z, nx, ny, nz, nx, low, nz, x, low, z,
                ]
            })
            .collect();
        let gl = &self.gl;
        unsafe {
            let vertices = gl.create_vertex_array()?;
            gl.bind_vertex_array(Some(vertices));
            gl.filled_buffer(glow::ARRAY_BUFFER, bytes_of(&corners))?;
            gl.attribute(0, 3, 0, 0);
            gl.unbind_vertices();
            Ok((vertices, corners.len() as i32 / 3))
        }
    }

    /// Every texture the layers need.
    pub fn texture_paths(scene: &MapScene) -> Vec<String> {
        scene
            .albedo
            .iter()
            .chain(&scene.normals)
            .map(|layer| layer.texture.clone())
            .collect()
    }

    /// Put the layers together, once their textures are there.
    pub fn take_layers(
        &mut self,
        scene: &MapScene,
        data: &SceneData,
        assets: &Assets,
    ) -> Result<(), String> {
        let gl = self.gl.clone();
        let (albedo, normals) = (&scene.albedo, &scene.normals);
        if albedo.len() < 10 || normals.len() < 9 {
            return Err("the map has too few ground layers".into());
        }
        let black = plain_texture(&gl, [0, 0, 0, 255], false)?;
        let clear = plain_texture(&gl, [0, 0, 0, 0], false)?;
        let flat = plain_texture(&gl, [128, 128, 255, 128], false)?;
        let mask = |file: &[u8]| match parse_dds(file) {
            Some(image) => upload_dds(&gl, &image, Wrap::Clamp),
            None => Ok(clear),
        };
        let [width, height] = [scene.width as f32, scene.height as f32];
        let tiles = |layers: &[GroundLayer]| -> Vec<f32> {
            layers
                .iter()
                .flat_map(|layer| {
                    let size = if layer.scale == 0. { 1. } else { layer.scale };
                    [width / size, height / size]
                })
                .collect()
        };
        let find = |layer: &GroundLayer, instead: Texture| {
            assets.texture(&layer.texture).unwrap_or(instead)
        };
        let all = |layers: &[GroundLayer], instead: Texture| -> Vec<Texture> {
            layers.iter().map(|layer| find(layer, instead)).collect()
        };
        self.layers = uniforms! {
            AlbedoArray: stack(&gl, &all(&albedo[1..8], black))?,
            NormalArray: stack(&gl, &all(&normals[..8], flat))?,
            AlbedoLower: find(&albedo[0], black).texture,
            AlbedoInfo: find(&albedo[8], black).texture,
            AlbedoUpper: find(&albedo[9], clear).texture,
            NormalInfo: find(&normals[8], flat).texture,
            UtilitySamplerA: mask(&data.mask_low)?.texture,
            UtilitySamplerB: mask(&data.mask_high)?.texture,
            UtilitySamplerC: self.water_map,
            HeightNormals: self.height_normals,
            HeightNormalsSpan: [width, height],
            AlbedoTile: tiles(albedo),
            NormalTile: tiles(normals),
            TerrainScale: [1. / width, 1. / height],
            WaterElevation: self.water_elevation,
        }
        .to_vec();
        Ok(())
    }
}

fn corners_of(area: MapArea) -> [usize; 4] {
    [area.x0, area.z0, area.x1, area.z1].map(|side| side as usize)
}

/// West, north, east and south, as the shaders and the camera want it.
pub fn sides(area: MapArea) -> [f32; 4] {
    [area.x0, area.z0, area.x1, area.z1].map(|side| side as f32)
}

/// The corners of one square and its triangles, bound to the vertex array
/// that is bound.
fn square(gl: &Gl) -> Result<(glow::Buffer, glow::Buffer), String> {
    let side = SQUARE + 1;
    let corners: Vec<f32> = (0..side * side)
        .flat_map(|i| [(i % side) as f32, (i / side) as f32])
        .collect();
    let indices: Vec<u16> = (0..SQUARE * SQUARE)
        .flat_map(|quad| {
            let at = quad / SQUARE * side + quad % SQUARE;
            [at, at + side, at + 1, at + 1, at + side, at + side + 1]
        })
        .map(|index| index as u16)
        .collect();
    let corners = gl.filled_buffer(glow::ARRAY_BUFFER, bytes_of(&corners))?;
    gl.attribute(0, 2, 0, 0);
    let indices = gl.filled_buffer(glow::ELEMENT_ARRAY_BUFFER, bytes_of_words(&indices))?;
    Ok((corners, indices))
}

/// One array out of several textures, because a shader may read only sixteen
/// and a map has more. Each level is filled from the same level of the texture
/// itself, so the smaller copies stay the ones its author made.
fn stack(gl: &Rc<Gl>, textures: &[Texture]) -> Result<glow::Texture, String> {
    let longest = |texture: &Texture| texture.width.max(texture.height);
    let side = textures
        .iter()
        .map(longest)
        .max()
        .unwrap_or(4)
        .clamp(4, LARGEST_LAYER);
    let levels = side.ilog2() + 1;
    let copy = Program::new(
        gl,
        "layer-copy",
        SCREEN_VERTEX,
        "uniform sampler2D Source;
         uniform float Level;
         in vec2 vUv;
         out vec4 outColor;
         void main() { outColor = textureLod(Source, vUv, Level); }",
        &[],
    )?;
    unsafe {
        let array = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(array));
        gl.tex_storage_3d(
            glow::TEXTURE_2D_ARRAY,
            levels as i32,
            glow::RGBA8,
            side as i32,
            side as i32,
            textures.len() as i32,
        );
        sample(
            gl,
            glow::TEXTURE_2D_ARRAY,
            glow::LINEAR_MIPMAP_LINEAR,
            Wrap::Repeat,
        );
        copy.start();
        let frame = gl.create_framebuffer()?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(frame));
        for (layer, texture) in textures.iter().enumerate() {
            let difference = (side as f32 / longest(texture) as f32).log2();
            for level in 0..levels {
                gl.framebuffer_texture_layer(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    Some(array),
                    level as i32,
                    layer as i32,
                );
                let across = (side >> level).max(1) as i32;
                gl.viewport(0, 0, across, across);
                copy.set(&uniforms! {
                    Source: texture.texture,
                    Level: (level as f32 - difference).max(0.),
                });
                gl.draw_screen();
            }
        }
        gl.delete_framebuffer(frame);
        Ok(array)
    }
}
