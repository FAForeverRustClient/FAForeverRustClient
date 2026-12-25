//! The few things every pass of the 3D view does with OpenGL (`gl.ts`):
//! compile a program and set its uniforms by name, put a DDS on the graphics
//! card, make a target to draw into.
//!
//! Every call is made by the render thread (`engine.rs`), whose context is
//! current for as long as the thread runs. That is what the `unsafe` blocks
//! of this module and of the passes rely on.

use std::collections::HashMap;
use std::ops::Deref;
use std::rc::Rc;

use glow::HasContext as _;

use super::files::{decode_dxt, level_side, DdsFormat, DdsImage};

pub struct Gl {
    raw: glow::Context,
    /// Bound wherever a pass needs no vertices: the core profile draws
    /// nothing without a vertex array.
    empty: glow::VertexArray,
}

impl Deref for Gl {
    type Target = glow::Context;

    fn deref(&self) -> &glow::Context {
        &self.raw
    }
}

impl Gl {
    pub fn new(raw: glow::Context) -> Result<Rc<Self>, String> {
        unsafe {
            let empty = raw.create_vertex_array()?;
            raw.bind_vertex_array(Some(empty));
            // As in OpenGL ES 3, which the shaders are written for.
            raw.enable(glow::TEXTURE_CUBE_MAP_SEAMLESS);
            Ok(Rc::new(Self { raw, empty }))
        }
    }

    pub fn unbind_vertices(&self) {
        unsafe { self.bind_vertex_array(Some(self.empty)) }
    }

    /// Three corners that cover the screen, for `SCREEN_VERTEX`.
    pub fn draw_screen(&self) {
        self.unbind_vertices();
        unsafe { self.draw_arrays(glow::TRIANGLES, 0, 3) }
    }

    /// A buffer that is filled once, and stays bound.
    pub fn filled_buffer(&self, target: u32, bytes: &[u8]) -> Result<glow::Buffer, String> {
        unsafe {
            let buffer = self.create_buffer()?;
            self.bind_buffer(target, Some(buffer));
            self.buffer_data_u8_slice(target, bytes, glow::STATIC_DRAW);
            Ok(buffer)
        }
    }

    /// Where the vertices of the bound array have their numbers, from the bound
    /// buffer.
    pub fn attribute(&self, location: u32, size: i32, stride: usize, offset: usize) {
        unsafe {
            self.enable_vertex_attrib_array(location);
            self.vertex_attrib_pointer_f32(
                location,
                size,
                glow::FLOAT,
                false,
                stride as i32,
                offset as i32,
            );
        }
    }
}

/// The bytes of numbers, as the graphics card reads them.
pub fn bytes_of(values: &[f32]) -> &[u8] {
    // Every bit pattern of an `f32` is four initialised bytes.
    unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), std::mem::size_of_val(values)) }
}

pub fn bytes_of_words(values: &[u16]) -> &[u8] {
    // As above.
    unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), std::mem::size_of_val(values)) }
}

#[derive(Clone)]
pub enum Value {
    Number(f32),
    Flag(bool),
    Vector([f32; 4]),
    Matrix([f32; 16]),
    List(Rc<[f32]>),
    Texture(glow::Texture),
}

impl From<f32> for Value {
    fn from(value: f32) -> Self {
        Self::Number(value)
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Flag(value)
    }
}

impl From<[f32; 2]> for Value {
    fn from([x, y]: [f32; 2]) -> Self {
        Self::Vector([x, y, 0., 0.])
    }
}

impl From<[f32; 3]> for Value {
    fn from([x, y, z]: [f32; 3]) -> Self {
        Self::Vector([x, y, z, 0.])
    }
}

impl From<[f32; 4]> for Value {
    fn from(value: [f32; 4]) -> Self {
        Self::Vector(value)
    }
}

impl From<[f32; 16]> for Value {
    fn from(value: [f32; 16]) -> Self {
        Self::Matrix(value)
    }
}

impl From<Vec<f32>> for Value {
    fn from(value: Vec<f32>) -> Self {
        Self::List(value.into())
    }
}

impl From<glow::NativeTexture> for Value {
    fn from(value: glow::NativeTexture) -> Self {
        Self::Texture(value)
    }
}

pub type Uniform = (&'static str, Value);
pub type Uniforms = Vec<Uniform>;

/// `uniforms! { View: camera.view, Time: time }`
macro_rules! uniforms {
    ($($name:ident: $value:expr),* $(,)?) => {
        [$((stringify!($name), $crate::map3d::gl::Value::from($value))),*]
    };
}
pub(super) use uniforms;

struct Place {
    location: glow::UniformLocation,
    kind: u32,
    /// How many numbers the shader takes; more would be an error.
    numbers: usize,
    /// The texture unit of a sampler.
    unit: Option<u32>,
}

/// A compiled program. Uniforms the compiler dropped are ignored when set.
pub struct Program {
    gl: Rc<Gl>,
    program: glow::Program,
    uniforms: HashMap<String, Place>,
}

impl Program {
    pub fn new(
        gl: &Rc<Gl>,
        name: &str,
        vertex: &str,
        fragment: &str,
        defines: &[&str],
    ) -> Result<Self, String> {
        let mut head = String::from("#version 300 es\n");
        for define in defines {
            head.push_str(&format!("#define {define}\n"));
        }
        head.push_str(
            "precision highp float;\nprecision highp int;\nprecision highp sampler2D;\n\
             precision highp sampler2DArray;\nprecision highp samplerCube;\n\
             precision highp usampler2D;\n",
        );
        unsafe {
            let program = gl.create_program()?;
            let mut reasons = Vec::new();
            for (kind, source) in [
                (glow::VERTEX_SHADER, vertex),
                (glow::FRAGMENT_SHADER, fragment),
            ] {
                let shader = gl.create_shader(kind)?;
                gl.shader_source(shader, &format!("{head}{source}"));
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    reasons.push(gl.get_shader_info_log(shader));
                }
                gl.attach_shader(program, shader);
                gl.delete_shader(shader);
            }
            if reasons.is_empty() {
                gl.link_program(program);
                if !gl.get_program_link_status(program) {
                    reasons.push(gl.get_program_info_log(program));
                }
            }
            if !reasons.is_empty() {
                gl.delete_program(program);
                return Err(format!(
                    "the {name} shader does not compile: {}",
                    reasons.join("\n")
                ));
            }

            gl.use_program(Some(program));
            let mut uniforms = HashMap::new();
            let mut units = 0;
            for index in 0..gl.get_active_uniforms(program) {
                let Some(info) = gl.get_active_uniform(program, index) else {
                    continue;
                };
                let Some(location) = gl.get_uniform_location(program, &info.name) else {
                    continue;
                };
                let unit = sampler_target(info.utype).map(|_| {
                    gl.uniform_1_i32(Some(&location), units as i32);
                    units += 1;
                    units - 1
                });
                let part = match info.utype {
                    glow::FLOAT_MAT4 => 16,
                    glow::FLOAT_VEC4 => 4,
                    glow::FLOAT_VEC3 => 3,
                    glow::FLOAT_VEC2 => 2,
                    _ => 1,
                };
                uniforms.insert(
                    info.name.trim_end_matches("[0]").to_owned(),
                    Place {
                        location,
                        kind: info.utype,
                        numbers: part * info.size.max(1) as usize,
                        unit,
                    },
                );
            }
            Ok(Self {
                gl: gl.clone(),
                program,
                uniforms,
            })
        }
    }

    pub fn start(&self) -> &Self {
        unsafe { self.gl.use_program(Some(self.program)) }
        self
    }

    /// For the program in use.
    pub fn set(&self, values: &[Uniform]) -> &Self {
        for (name, value) in values {
            if let Some(uniform) = self.uniforms.get(*name) {
                self.set_one(uniform, value);
            }
        }
        self
    }

    fn set_one(&self, uniform: &Place, value: &Value) {
        let gl = &self.gl;
        let at = Some(&uniform.location);
        unsafe {
            let list: &[f32] = match value {
                Value::Texture(texture) => {
                    if let Some((unit, target)) = uniform.unit.zip(sampler_target(uniform.kind)) {
                        gl.active_texture(glow::TEXTURE0 + unit);
                        gl.bind_texture(target, Some(*texture));
                    }
                    return;
                }
                Value::Flag(flag) => return gl.uniform_1_i32(at, i32::from(*flag)),
                Value::Number(number) if uniform.kind == glow::INT => {
                    return gl.uniform_1_i32(at, *number as i32)
                }
                Value::Number(number) => return gl.uniform_1_f32(at, *number),
                Value::Vector(vector) => vector,
                Value::Matrix(matrix) => matrix,
                Value::List(list) => list,
            };
            let list = &list[..uniform.numbers.min(list.len())];
            match uniform.kind {
                glow::FLOAT_MAT4 => gl.uniform_matrix_4_f32_slice(at, false, list),
                glow::FLOAT_VEC4 => gl.uniform_4_f32_slice(at, list),
                glow::FLOAT_VEC3 => gl.uniform_3_f32_slice(at, list),
                glow::FLOAT_VEC2 => gl.uniform_2_f32_slice(at, list),
                _ => gl.uniform_1_f32_slice(at, list),
            }
        }
    }
}

fn sampler_target(kind: u32) -> Option<u32> {
    match kind {
        glow::SAMPLER_CUBE => Some(glow::TEXTURE_CUBE_MAP),
        glow::SAMPLER_2D_ARRAY => Some(glow::TEXTURE_2D_ARRAY),
        glow::SAMPLER_2D | glow::UNSIGNED_INT_SAMPLER_2D => Some(glow::TEXTURE_2D),
        _ => None,
    }
}

#[derive(Clone, Copy)]
pub struct Texture {
    pub texture: glow::Texture,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Wrap {
    Repeat,
    Clamp,
}

const S3TC_DXT1: u32 = 0x83f1;
const S3TC_DXT3: u32 = 0x83f2;
const S3TC_DXT5: u32 = 0x83f3;

/// A DDS on the graphics card, with smaller copies made where it has none.
pub fn upload_dds(gl: &Gl, image: &DdsImage, wrap: Wrap) -> Result<Texture, String> {
    let cube = image.faces.len() == 6;
    let target = if cube {
        glow::TEXTURE_CUBE_MAP
    } else {
        glow::TEXTURE_2D
    };
    let (width, height) = (image.width, image.height);
    let full = width.max(height).ilog2() + 1;
    let given = image.faces[0].len() as u32;
    let block_format = match image.format {
        DdsFormat::Dxt1 => S3TC_DXT1,
        DdsFormat::Dxt3 => S3TC_DXT3,
        DdsFormat::Dxt5 => S3TC_DXT5,
        DdsFormat::Rgba => 0,
    };
    // The card takes blocks only as whole ones, and cannot shrink them itself.
    let native = image.format != DdsFormat::Rgba
        && gl
            .supported_extensions()
            .contains("GL_EXT_texture_compression_s3tc")
        && width % 4 == 0
        && height % 4 == 0
        && (given > 1 || full == 1);
    unsafe {
        let texture = gl.create_texture()?;
        gl.bind_texture(target, Some(texture));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        for (face, levels) in image.faces.iter().enumerate() {
            let to = if cube {
                glow::TEXTURE_CUBE_MAP_POSITIVE_X + face as u32
            } else {
                glow::TEXTURE_2D
            };
            for (level, data) in levels.iter().enumerate() {
                let (w, h) = (
                    level_side(width, level as u32),
                    level_side(height, level as u32),
                );
                let (level, across, down) = (level as i32, w as i32, h as i32);
                if native {
                    gl.compressed_tex_image_2d(
                        to,
                        level,
                        block_format as i32,
                        across,
                        down,
                        0,
                        data.len() as i32,
                        data,
                    );
                } else {
                    let decoded;
                    let pixels = if image.format == DdsFormat::Rgba {
                        data
                    } else {
                        decoded = decode_dxt(data, w, h, image.format);
                        &decoded
                    };
                    gl.tex_image_2d(
                        to,
                        level,
                        glow::RGBA8 as i32,
                        across,
                        down,
                        0,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        glow::PixelUnpackData::Slice(Some(pixels)),
                    );
                }
            }
        }
        let mut levels = given;
        if given == 1 && full > 1 {
            gl.generate_mipmap(target);
            levels = full;
        }
        gl.tex_parameter_i32(target, glow::TEXTURE_MAX_LEVEL, levels as i32 - 1);
        let filter = if levels > 1 {
            glow::LINEAR_MIPMAP_LINEAR
        } else {
            glow::LINEAR
        };
        sample(gl, target, filter, if cube { Wrap::Clamp } else { wrap });
        Ok(Texture {
            texture,
            width,
            height,
        })
    }
}

/// How the bound texture is read.
pub fn sample(gl: &Gl, target: u32, filter: u32, wrap: Wrap) {
    let larger = if filter == glow::NEAREST {
        glow::NEAREST
    } else {
        glow::LINEAR
    };
    let edge = match wrap {
        Wrap::Repeat => glow::REPEAT,
        Wrap::Clamp => glow::CLAMP_TO_EDGE,
    };
    for (name, value) in [
        (glow::TEXTURE_MIN_FILTER, filter),
        (glow::TEXTURE_MAG_FILTER, larger),
        (glow::TEXTURE_WRAP_S, edge),
        (glow::TEXTURE_WRAP_T, edge),
    ] {
        unsafe { gl.tex_parameter_i32(target, name, value as i32) }
    }
}

/// One pixel, for a texture that is missing.
pub fn plain_texture(gl: &Gl, rgba: [u8; 4], cube: bool) -> Result<Texture, String> {
    let image = DdsImage {
        width: 1,
        height: 1,
        format: DdsFormat::Rgba,
        faces: vec![vec![rgba.to_vec()]; if cube { 6 } else { 1 }],
    };
    upload_dds(gl, &image, Wrap::Repeat)
}

/// A texture without data, to draw into or to fill later.
pub fn empty_texture(
    gl: &Gl,
    format: u32,
    width: u32,
    height: u32,
    filter: u32,
) -> Result<glow::Texture, String> {
    unsafe {
        let texture = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.tex_storage_2d(glow::TEXTURE_2D, 1, format, width as i32, height as i32);
        sample(gl, glow::TEXTURE_2D, filter, Wrap::Clamp);
        Ok(texture)
    }
}

/// A colour texture and, if asked, a depth buffer to draw into.
pub struct Target {
    pub frame: glow::Framebuffer,
    pub colour: glow::Texture,
    depth: Option<glow::Renderbuffer>,
    pub width: i32,
    pub height: i32,
}

impl Target {
    pub fn new(gl: &Gl, width: u32, height: u32, depth: bool) -> Result<Self, String> {
        let colour = empty_texture(gl, glow::RGBA8, width, height, glow::LINEAR)?;
        let (width, height) = (width as i32, height as i32);
        unsafe {
            let frame = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(frame));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(colour),
                0,
            );
            let depth = if depth {
                let buffer = gl.create_renderbuffer()?;
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(buffer));
                gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, width, height);
                gl.framebuffer_renderbuffer(
                    glow::FRAMEBUFFER,
                    glow::DEPTH_ATTACHMENT,
                    glow::RENDERBUFFER,
                    Some(buffer),
                );
                Some(buffer)
            } else {
                None
            };
            Ok(Self {
                frame,
                colour,
                depth,
                width,
                height,
            })
        }
    }

    pub fn dispose(&self, gl: &Gl) {
        unsafe {
            gl.delete_framebuffer(self.frame);
            gl.delete_texture(self.colour);
            if let Some(depth) = self.depth {
                gl.delete_renderbuffer(depth);
            }
        }
    }
}

/// Bind what a pass draws into, all of it.
pub fn draw_into(gl: &Gl, target: &Target) {
    unsafe {
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.frame));
        gl.viewport(0, 0, target.width, target.height);
    }
}
