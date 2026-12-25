//! Draws an installed map the way the game does (`MapRenderer.ts`), pass by
//! pass in the order `WRenViewport` of the engine has them: the sky, the
//! ground's normals with the decals' over them, the shadow map, the lit
//! ground and its decals, the props, the water over a copy of all that, and
//! the glow on top.

use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::rc::Rc;

use faf_domain::native::MapScene;
use glow::HasContext as _;

use super::assets::Assets;
use super::border::Border;
use super::camera::{CameraView, OrbitCamera};
use super::decals::Decals;
use super::gl::{
    bytes_of, draw_into, plain_texture, uniforms, Gl, Program, Target, Uniform, Uniforms,
};
use super::ground::{Ground, NO_WATER};
use super::props::Props;
use super::scene::SceneData;
use super::shaders::{
    terrain_technique, DecalPass, ADD_GLOW, BLUR_GLOW, COPY_GLOW, FOG_GLSL, GROUND_VERTEX,
    SCREEN_VERTEX, SKIRT_VERTEX, WATER_FRAGMENT, WATER_MASK_FRAGMENT, WATER_VERTEX,
};
use super::shadow::{light_view, LightView, ShadowMap};
use super::sky::Sky;

const SAMPLES: i32 = 4;
/// `fog_OffsetMultiplier`: the fog keeps its distance from the camera.
const FOG_OFFSET: f32 = 1.01;
/// `Rasterizer_Bias_Decal`, -0.00001 of a depth between 0 and 1, and some
/// slope.
const DECAL_BIAS: f32 = -168.;

/// What the reader can switch off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub water: bool,
    pub decals: bool,
    pub props: bool,
    pub shadows: bool,
    pub fog: bool,
    pub sky: bool,
    pub glow: bool,
    pub border: bool,
}

pub const EVERYTHING: Shown = Shown {
    water: true,
    decals: true,
    props: true,
    shadows: true,
    fog: true,
    sky: true,
    glow: true,
    border: true,
};

/// What the frame is drawn into, at the picture's size.
struct Targets {
    /// Drawn into with several samples a pixel, then settled into `settled`.
    frame: glow::Framebuffer,
    buffers: [glow::Renderbuffer; 2],
    settled: Target,
    normals: Target,
    glow: [Target; 2],
    /// The finished picture, which the window's side reads.
    finished: Target,
}

impl Targets {
    fn new(gl: &Gl, width: u32, height: u32) -> Result<Self, String> {
        let settled = Target::new(gl, width, height, false)?;
        let normals = Target::new(gl, width, height, true)?;
        let half = || Target::new(gl, (width / 2).max(1), (height / 2).max(1), false);
        let glow = [half()?, half()?];
        let finished = Target::new(gl, width, height, false)?;
        unsafe {
            let frame = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(frame));
            let buffers = [gl.create_renderbuffer()?, gl.create_renderbuffer()?];
            for (buffer, format, place) in [
                (buffers[0], glow::RGBA8, glow::COLOR_ATTACHMENT0),
                (buffers[1], glow::DEPTH_COMPONENT24, glow::DEPTH_ATTACHMENT),
            ] {
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(buffer));
                gl.renderbuffer_storage_multisample(
                    glow::RENDERBUFFER,
                    SAMPLES,
                    format,
                    width as i32,
                    height as i32,
                );
                gl.framebuffer_renderbuffer(
                    glow::FRAMEBUFFER,
                    place,
                    glow::RENDERBUFFER,
                    Some(buffer),
                );
            }
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            if status != glow::FRAMEBUFFER_COMPLETE {
                return Err(format!(
                    "the graphics card refused the picture ({status:#x})"
                ));
            }
            Ok(Self {
                frame,
                buffers,
                settled,
                normals,
                glow,
                finished,
            })
        }
    }

    fn dispose(&self, gl: &Gl) {
        unsafe {
            gl.delete_framebuffer(self.frame);
            for buffer in self.buffers {
                gl.delete_renderbuffer(buffer);
            }
        }
        for target in [&self.settled, &self.normals, &self.finished]
            .into_iter()
            .chain(&self.glow)
        {
            target.dispose(gl);
        }
    }

    /// One value for each pixel, out of its samples. The frame stays bound.
    fn settle(&self, gl: &Gl) {
        let (width, height) = (self.settled.width, self.settled.height);
        unsafe {
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.frame));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.settled.frame));
            gl.blit_framebuffer(
                0,
                0,
                width,
                height,
                0,
                0,
                width,
                height,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.frame));
        }
    }
}

/// What was in view when it was last worked out.
type Seen = ([f32; 16], i32, bool);

pub struct World {
    gl: Rc<Gl>,
    scene: MapScene,
    ground: Ground,
    pub camera: OrbitCamera,
    sky: Sky,
    decals: Decals,
    props: Props,
    border: Border,
    /// The map asks for a ground shader there is no port of.
    pub substitute: bool,
    normals_program: Program,
    colour_program: Program,
    sunlit_program: Program,
    skirt_program: Program,
    water_program: Program,
    water_mask_program: Program,
    copy_glow: Program,
    blur_glow: Program,
    add_glow: Program,
    decal_programs: HashMap<DecalPass, Program>,
    shadow: ShadowMap,
    surface: glow::VertexArray,
    white: glow::Texture,
    nothing: glow::Texture,
    no_cube: glow::Texture,
    targets: Option<Targets>,
    light: Option<LightView>,
    seen: Option<Seen>,
}

impl World {
    /// Once everything the ground needs is in `assets`.
    pub fn new(
        gl: &Rc<Gl>,
        scene: MapScene,
        mut data: SceneData,
        assets: &Assets,
    ) -> Result<Self, String> {
        let mut ground = Ground::new(gl, &scene, &mut data)?;
        ground.take_layers(&scene, &data, assets)?;
        let technique = terrain_technique(&scene.shader);
        let defines: Vec<&str> = technique.defines.iter().map(String::as_str).collect();
        let [x0, z0, x1, z1] = ground.playable;
        let middle = ground.height_at((x0 + x1) / 2., (z0 + z1) / 2.);
        let camera = OrbitCamera::new(ground.playable, middle);
        let screen = |name, fragment| Program::new(gl, name, SCREEN_VERTEX, fragment, &[]);
        let surface = unsafe {
            let surface = gl.create_vertex_array()?;
            gl.bind_vertex_array(Some(surface));
            let corners = [0., 0., 0., 1., 1., 0., 1., 1.];
            gl.filled_buffer(glow::ARRAY_BUFFER, bytes_of(&corners))?;
            gl.attribute(0, 2, 0, 0);
            gl.unbind_vertices();
            surface
        };
        Ok(Self {
            sky: Sky::new(gl, &scene, ground.low, ground.high)?,
            decals: Decals::new(gl, &scene, &ground)?,
            props: Props::new(gl, &scene, &data)?,
            border: Border::new(gl, &scene, ground.low, ground.high)?,
            substitute: technique.substitute,
            normals_program: Program::new(
                gl,
                "ground-normals",
                GROUND_VERTEX,
                &technique.normals(),
                &defines,
            )?,
            colour_program: Program::new(
                gl,
                "ground",
                GROUND_VERTEX,
                &technique.colour(),
                &defines,
            )?,
            sunlit_program: Program::new(
                gl,
                "ground-shadow",
                GROUND_VERTEX,
                "out vec4 outColor;
                 void main() { outColor = vec4(0.0, 1.0, 0.0, 1.0); }",
                &["SHADOW"],
            )?,
            skirt_program: Program::new(
                gl,
                "map-edge",
                SKIRT_VERTEX,
                &format!(
                    "{FOG_GLSL}
                     in float vDepth;
                     out vec4 outColor;
                     void main() {{ outColor = vec4(fogged(vec3(0.1), vDepth), 1.0); }}"
                ),
                &[],
            )?,
            water_program: Program::new(gl, "water", WATER_VERTEX, WATER_FRAGMENT, &[])?,
            water_mask_program: Program::new(
                gl,
                "water-mask",
                WATER_VERTEX,
                WATER_MASK_FRAGMENT,
                &[],
            )?,
            copy_glow: screen("glow-copy", COPY_GLOW)?,
            blur_glow: screen("glow-blur", BLUR_GLOW)?,
            add_glow: screen("glow", ADD_GLOW)?,
            decal_programs: HashMap::new(),
            shadow: ShadowMap::new(gl)?,
            surface,
            white: plain_texture(gl, [255; 4], false)?.texture,
            nothing: plain_texture(gl, [0; 4], false)?.texture,
            no_cube: plain_texture(gl, [0, 0, 0, 255], true)?.texture,
            targets: None,
            light: None,
            seen: None,
            camera,
            ground,
            scene,
            gl: gl.clone(),
        })
    }

    /// Something of the map has arrived since the last frame.
    pub fn changed(&mut self) {
        self.seen = None;
    }

    /// Draw one frame. `time` is in the game's ticks, ten a second.
    pub fn draw(
        &mut self,
        shown: Shown,
        [width, height]: [u32; 2],
        time: f32,
        assets: &mut Assets,
    ) -> Result<(), String> {
        let gl = self.gl.clone();
        let stale = self
            .targets
            .as_ref()
            .filter(|known| {
                (known.settled.width, known.settled.height) == (width as i32, height as i32)
            })
            .is_none();
        if stale {
            if let Some(old) = self.targets.take() {
                old.dispose(&gl);
            }
        }
        let targets = match self.targets.take() {
            Some(targets) => targets,
            None => Targets::new(&gl, width, height)?,
        };
        let drawn = self.draw_into(&targets, shown, time, assets);
        self.targets = Some(targets);
        drawn
    }

    fn draw_into(
        &mut self,
        targets: &Targets,
        shown: Shown,
        time: f32,
        assets: &mut Assets,
    ) -> Result<(), String> {
        let gl = self.gl.clone();
        let (width, height) = (targets.settled.width, targets.settled.height);
        let [x, _, z] = self.camera.target;
        // Over water the game looks at its surface, not at the bed.
        let ground = self.ground.height_at(x, z);
        self.camera.settle(if self.scene.water.present {
            ground.max(self.scene.water.elevation)
        } else {
            ground
        });
        self.camera.clear(|x, z| self.ground.height_at(x, z));
        let camera = self.camera.view(width as f32 / height as f32);
        self.look_around(&camera, shown, width, assets)?;

        let scene_light = &self.scene.light;
        let fog_on = shown.fog && scene_light.fog_end > scene_light.fog_start;
        let fog_at = |distance: f32| {
            if fog_on {
                distance + FOG_OFFSET * camera.distance
            } else {
                0.
            }
        };
        let view = uniforms! {
            View: camera.view,
            Projection: camera.projection,
            Time: time,
        };
        let fog = uniforms! {
            FogColor: scene_light.fog_colour,
            FogStart: fog_at(scene_light.fog_start),
            FogEnd: fog_at(scene_light.fog_end),
        };
        let fogged = [&view[..], &fog[..]].concat();
        let ramp = assets
            .texture(&self.scene.water.ramp)
            .map_or(self.nothing, |ramp| ramp.texture);
        let light_matrix = self
            .light
            .as_ref()
            .map_or(camera.view, |light| light.matrix);
        let mut lit = self.ground.layers.clone();
        lit.extend(fogged.iter().cloned());
        lit.extend(uniforms! {
            WaterRampSampler: ramp,
            ShadowSampler: if self.light.is_some() { self.shadow.ground() } else { self.white },
            ShadowMatrix: light_matrix,
            ShadowsEnabled: self.light.is_some(),
            CameraPosition: camera.eye,
            LightingMultiplier: scene_light.multiplier,
            SunDirection: scene_light.sun_direction,
            SunAmbience: scene_light.sun_ambience,
            SunColor: scene_light.sun_colour,
            ShadowFillColor: scene_light.shadow_fill,
            SpecularColor: scene_light.specular,
            HeightScale: self.scene.height_scale,
            WaterShown: shown.water,
            NormalBuffer: targets.normals.colour,
        });
        let mut props = fogged.clone();
        props.extend(uniforms! {
            cameraPos: camera.eye,
            surfaceElevation: if shown.water { self.ground.water_elevation } else { NO_WATER },
            abyssElevation: self.ground.abyss_elevation,
            sunDirection: scene_light.sun_direction,
            sunDiffuse: scene_light.sun_colour,
            sunAmbient: scene_light.sun_ambience,
            shadowFill: scene_light.shadow_fill,
            lightMultiplier: scene_light.multiplier,
            WaterRampSampler: ramp,
            ShadowDepth: if self.light.is_some() { self.shadow.depth } else { self.white },
            ShadowMatrix: light_matrix,
            ShadowsEnabled: self.light.is_some(),
        });
        let mut framed = view.to_vec();
        framed.extend(uniforms! { sunDirection: scene_light.sun_direction });

        self.draw_shadow_map(time, shown.props, assets)?;

        // The normals, the ground's own and then the decals'. The pass must
        // not read the buffer it writes, so it goes without `NormalBuffer`.
        let without_normals = &lit[..lit.len() - 1];
        draw_into(&gl, &targets.normals);
        unsafe {
            gl.clear_color(0.5, 0.5, 0.5, 0.5);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
        }
        self.ground
            .draw(self.normals_program.start().set(without_normals));
        if shown.decals {
            self.draw_decals(DecalPass::Normals, without_normals, assets)?;
        }

        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(targets.frame));
            gl.viewport(0, 0, width, height);
            gl.clear_color(0., 0., 0., 0.);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
        }
        if shown.sky {
            self.sky.draw(&camera, time, assets);
        }
        self.ground.draw(self.colour_program.start().set(&lit));
        if shown.decals {
            for pass in [
                DecalPass::GlowMask,
                DecalPass::Albedo,
                DecalPass::AlbedoXp,
                DecalPass::Glow,
            ] {
                self.draw_decals(pass, &lit, assets)?;
            }
        }
        unsafe { gl.color_mask(true, true, true, false) };
        self.skirt_program.start().set(&fogged);
        self.ground.draw_skirt();
        unsafe { gl.color_mask(true, true, true, true) };

        if shown.border {
            self.border.draw(&framed, assets)?;
        }
        if shown.props {
            self.props.draw(false, &props, assets)?;
        }
        if shown.water && self.scene.water.present {
            self.draw_water(&camera, targets, &fogged, assets);
            if shown.decals {
                self.draw_decals(DecalPass::WaterAlbedo, &lit, assets)?;
            }
        }
        if shown.props {
            self.props.draw(true, &props, assets)?;
        }
        self.finish(targets, shown.glow);
        Ok(())
    }

    /// Work out again what is in view, if the camera or the map has changed.
    fn look_around(
        &mut self,
        camera: &CameraView,
        shown: Shown,
        width: i32,
        assets: &mut Assets,
    ) -> Result<(), String> {
        let now = (camera.view_projection, width, shown.shadows);
        if self.seen == Some(now) {
            return Ok(());
        }
        self.seen = Some(now);
        let (scene, ground) = (&self.scene, &mut self.ground);
        let [x0, z0, x1, z1] = ground.playable;
        self.light = shown
            .shadows
            .then(|| {
                light_view(
                    camera,
                    scene.light.sun_direction,
                    [x0, ground.low, z0],
                    [x1, ground.high + 8., z1],
                )
            })
            .flatten();
        ground.choose_step(camera.zoom, width as f32);
        ground.look(&camera.planes);
        self.decals.look(camera, ground);
        self.props.look(
            camera,
            self.light.as_ref().map(|light| &light.planes),
            assets,
        )
    }

    fn draw_shadow_map(&mut self, time: f32, props: bool, assets: &Assets) -> Result<(), String> {
        let Some(light) = &self.light else {
            return Ok(());
        };
        let view = uniforms! {
            View: light.view,
            Projection: light.projection,
            Time: time,
        };
        self.shadow.begin();
        unsafe {
            self.gl.enable(glow::DEPTH_TEST);
            self.gl.depth_func(glow::LEQUAL);
        }
        if props {
            self.props.draw_shadows(&view, assets)?;
        }
        self.ground.draw(self.sunlit_program.start().set(&view));
        self.shadow.finish();
        Ok(())
    }

    fn draw_decals(
        &mut self,
        pass: DecalPass,
        values: &[Uniform],
        assets: &Assets,
    ) -> Result<(), String> {
        if !self.decals.has(pass) {
            return Ok(());
        }
        let gl = &self.gl;
        let program = match self.decal_programs.entry(pass) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(room) => {
                let defines: &[&str] = if pass == DecalPass::WaterAlbedo {
                    &["DECAL", "ON_WATER"]
                } else {
                    &["DECAL"]
                };
                let program = Program::new(gl, "decal", GROUND_VERTEX, &pass.fragment(), defines)?;
                room.insert(program)
            }
        };
        unsafe {
            gl.depth_mask(false);
            gl.enable(glow::POLYGON_OFFSET_FILL);
            gl.polygon_offset(0., DECAL_BIAS);
            if pass == DecalPass::GlowMask {
                gl.disable(glow::BLEND);
            } else {
                gl.enable(glow::BLEND);
                if pass == DecalPass::Glow {
                    gl.blend_func(glow::ONE, glow::ONE);
                } else {
                    gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                }
                match pass {
                    DecalPass::Normals => gl.color_mask(true, true, false, false),
                    DecalPass::Glow => gl.color_mask(false, false, false, true),
                    _ => gl.color_mask(true, true, true, false),
                }
            }
        }
        self.decals.draw(
            pass,
            program.start().set(values),
            &self.ground,
            assets,
            self.nothing,
        );
        unsafe {
            gl.color_mask(true, true, true, true);
            gl.disable(glow::BLEND);
            gl.disable(glow::POLYGON_OFFSET_FILL);
            gl.depth_mask(true);
        }
        Ok(())
    }

    fn draw_water(
        &self,
        camera: &CameraView,
        targets: &Targets,
        shared: &[Uniform],
        assets: &Assets,
    ) {
        const MOVEMENTS: [&str; 4] = [
            "normal1Movement",
            "normal2Movement",
            "normal3Movement",
            "normal4Movement",
        ];
        const SAMPLERS: [&str; 4] = [
            "NormalSampler0",
            "NormalSampler1",
            "NormalSampler2",
            "NormalSampler3",
        ];
        let gl = &self.gl;
        let water = &self.scene.water;
        let mut place = shared.to_vec();
        place.extend(uniforms! {
            WaterElevation: water.elevation,
            TerrainScale: [1. / self.scene.width as f32, 1. / self.scene.height as f32],
            Playable: self.ground.playable,
            ViewPosition: camera.eye,
            normalRepeatRate: water.waves.iter().map(|wave| wave.repeat).collect::<Vec<_>>(),
        });
        place.extend(
            MOVEMENTS
                .into_iter()
                .zip(&water.waves)
                .map(|(name, wave)| (name, wave.movement.into())),
        );
        let waves: Uniforms = SAMPLERS
            .into_iter()
            .zip(&water.waves)
            .map(|(name, wave)| {
                let texture = assets.texture(&wave.texture);
                (
                    name,
                    texture.map_or(self.nothing, |wave| wave.texture).into(),
                )
            })
            .collect();
        let sky = assets
            .texture(&water.cube)
            .map_or(self.no_cube, |cube| cube.texture);
        unsafe {
            gl.depth_mask(false);
            gl.color_mask(false, false, false, true);
            gl.depth_func(glow::LESS);
            self.water_mask_program.start().set(&place);
            gl.bind_vertex_array(Some(self.surface));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.color_mask(true, true, true, true);
            gl.depth_func(glow::LEQUAL);
            targets.settle(gl);

            gl.color_mask(true, true, true, false);
            self.water_program
                .start()
                .set(&place)
                .set(&waves)
                .set(&uniforms! {
                    SkySampler: sky,
                    RefractionSampler: targets.settled.colour,
                    UtilitySamplerC: self.ground.water_map,
                    waterColor: water.surface_colour,
                    waterLerp: water.colour_lerp,
                    refractionScale: water.refraction_scale,
                    skyreflectionAmount: water.sky_reflection,
                    waveCrestThreshold: 1.,
                    waveCrestColor: [1., 1., 1.],
                    SunShininess: water.sun_shininess,
                    SunDirection: water.sun_direction,
                    SunColor: water.sun_colour.map(|part| part * water.sun_reflection),
                });
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.color_mask(true, true, true, true);
            gl.depth_mask(true);
        }
        gl.unbind_vertices();
    }

    fn finish(&self, targets: &Targets, glow_on: bool) {
        let gl = &self.gl;
        let [first, second] = &targets.glow;
        targets.settle(gl);
        unsafe { gl.disable(glow::DEPTH_TEST) };
        let into = |target: &Target, program: &Program, values: &[Uniform]| {
            draw_into(gl, target);
            program.start().set(values);
            gl.draw_screen();
        };
        if glow_on {
            into(
                first,
                &self.copy_glow,
                &uniforms! {
                    Frame: targets.settled.colour,
                    GlowCopyAdd: self.scene.light.bloom,
                },
            );
            let texel = [1. / first.width as f32, 1. / first.height as f32];
            for _ in 0..2 {
                into(
                    second,
                    &self.blur_glow,
                    &uniforms! { Frame: first.colour, Texel: [texel[0], 0.] },
                );
                into(
                    first,
                    &self.blur_glow,
                    &uniforms! { Frame: second.colour, Texel: [0., texel[1]] },
                );
            }
        }
        into(
            &targets.finished,
            &self.add_glow,
            &uniforms! {
                Frame: targets.settled.colour,
                Glow: first.colour,
                GlowOn: glow_on,
            },
        );
        unsafe { gl.enable(glow::DEPTH_TEST) };
    }

    /// The finished picture's pixels, blue first and from the top down, as
    /// GPUI takes them.
    pub fn read(&self) -> Vec<u8> {
        let Some(targets) = &self.targets else {
            return Vec::new();
        };
        let (width, height) = (targets.finished.width, targets.finished.height);
        let row = width as usize * 4;
        let mut pixels = vec![0; row * height as usize];
        unsafe {
            self.gl
                .bind_framebuffer(glow::FRAMEBUFFER, Some(targets.finished.frame));
            self.gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
            self.gl.read_pixels(
                0,
                0,
                width,
                height,
                glow::BGRA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut pixels)),
            );
        }
        // OpenGL's first row is the lowest.
        let (upper, lower) = pixels.split_at_mut(row * (height as usize / 2));
        for (above, below) in upper
            .chunks_exact_mut(row)
            .zip(lower.chunks_exact_mut(row).rev())
        {
            above.swap_with_slice(below);
        }
        pixels
    }
}
