//! The dome around the map, its planets and its thin clouds (`sky.ts`). A map
//! file older than version 58 has no sky; the engine then makes this one from
//! the map's size and its water.

use std::borrow::Cow;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::rc::Rc;

use faf_domain::native::MapScene;
use faf_domain::protocol::scmap_scene::{MapCirrusLayer, MapSky};
use glow::HasContext as _;

use super::assets::Assets;
use super::camera::CameraView;
use super::gl::{bytes_of, bytes_of_words, sample, uniforms, Gl, Program, Wrap};
use super::shaders::{
    ATMOSPHERE_FRAGMENT, BELOW_FRAGMENT, CIRRUS_FRAGMENT, DOME_VERTEX, PLANET_FRAGMENT,
    PLANET_VERTEX, SCREEN_VERTEX,
};

const HORIZON_LOOKUP: &str = "/textures/environment/horizonLookup.dds";
const CIRRUS: &str = "/textures/environment/cirrus001_512.dds";
const DEFAULT_START_ANGLE: f32 = 1.256_637_1;

pub struct SkyPaths {
    pub clamped: Vec<String>,
    pub repeated: Vec<String>,
}

pub fn texture_paths(scene: &MapScene) -> SkyPaths {
    let mut clamped = vec![HORIZON_LOOKUP.to_owned()];
    let clouds = match &scene.sky {
        Some(sky) => {
            clamped.extend([sky.albedo.clone(), sky.glow.clone()]);
            sky.cirrus.clone()
        }
        None => CIRRUS.to_owned(),
    };
    SkyPaths {
        clamped,
        repeated: vec![clouds],
    }
}

/// `CWldTerrainRes::LoadOrDeriveSkyDome` of the engine, for a map without a
/// sky of its own. The radius really is measured over the map's width and
/// height above the ground, not over its two sides.
fn sky_of(scene: &MapScene, low: f32, high: f32) -> Cow<'_, MapSky> {
    if let Some(sky) = &scene.sky {
        return Cow::Borrowed(sky);
    }
    let position = [
        scene.width as f32 / 2.,
        (low + high) / 2.,
        scene.height as f32 / 2.,
    ];
    let radius = position[0].hypot(low - position[1]) / DEFAULT_START_ANGLE.cos();
    let layer = |frequency, speed, direction| MapCirrusLayer {
        frequency,
        speed,
        direction,
    };
    Cow::Owned(MapSky {
        position,
        horizon_height: if scene.water.present {
            scene.water.elevation
        } else {
            low
        },
        scale: radius,
        start_angle: DEFAULT_START_ANGLE,
        segments_around: 16,
        segments_up: 6,
        zenith_height: radius * 0.1536,
        horizon_colour: [0.81, 0.74, 0.64],
        zenith_colour: [0.26, 0.46, 0.59],
        glow_multiplier: 0.,
        albedo: String::new(),
        glow: String::new(),
        planets: Vec::new(),
        cirrus_multiplier: 1.8,
        cirrus_colour: [1.39, 0.76, 0.49],
        cirrus: CIRRUS.into(),
        cirrus_layers: vec![
            layer([0.00428, 0.00301], 0.55, [0.53288, -0.84619]),
            layer([0.00191, 0.00164], 0.09, [0.96638, 0.25713]),
            layer([0.00119, 0.006], 0.15, [0.15816, 0.98741]),
            layer([0.00264, 0.0011], 0.3, [-0.59482, -0.80386]),
        ],
    })
}

pub struct Sky {
    gl: Rc<Gl>,
    sky: MapSky,
    dome: (glow::VertexArray, i32),
    planets: glow::VertexArray,
    below: Program,
    atmosphere: Program,
    cirrus: Program,
    planet: Program,
    glow: Program,
}

impl Sky {
    pub fn new(gl: &Rc<Gl>, scene: &MapScene, low: f32, high: f32) -> Result<Self, String> {
        let sky = sky_of(scene, low, high).into_owned();
        Ok(Self {
            dome: dome(gl, &sky)?,
            planets: planets(gl, &sky)?,
            below: Program::new(gl, "below-the-sky", SCREEN_VERTEX, BELOW_FRAGMENT, &[])?,
            atmosphere: Program::new(gl, "sky", DOME_VERTEX, ATMOSPHERE_FRAGMENT, &[])?,
            cirrus: Program::new(gl, "clouds", DOME_VERTEX, CIRRUS_FRAGMENT, &[])?,
            planet: Program::new(gl, "planet", PLANET_VERTEX, PLANET_FRAGMENT, &[])?,
            glow: Program::new(gl, "planet-glow", PLANET_VERTEX, PLANET_FRAGMENT, &["GLOW"])?,
            gl: gl.clone(),
            sky,
        })
    }

    pub fn draw(&self, camera: &CameraView, time: f32, assets: &Assets) {
        let (gl, sky) = (&self.gl, &self.sky);
        let Some(lookup) = assets.texture(HORIZON_LOOKUP) else {
            return;
        };
        let draw_dome = || unsafe {
            gl.bind_vertex_array(Some(self.dome.0));
            gl.draw_elements(glow::TRIANGLES, self.dome.1, glow::UNSIGNED_SHORT, 0);
        };
        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.depth_mask(false);
            gl.color_mask(true, true, true, false);

            self.below.start().set(&uniforms! {
                ViewRight: camera.right,
                ViewUp: camera.up,
                ViewForward: camera.forward,
                Slope: camera.slope,
                HorizonColor: sky.horizon_colour,
            });
            gl.draw_screen();
            self.atmosphere.start().set(&uniforms! {
                ViewProjection: camera.view_projection,
                HorizonLookup: lookup.texture,
                HorizonBegin: sky.horizon_height,
                HorizonEnd: sky.horizon_height + sky.zenith_height,
                HorizonColor: sky.horizon_colour,
                SkyColor: sky.zenith_colour,
            });
            gl.bind_texture(glow::TEXTURE_2D, Some(lookup.texture));
            sample(gl, glow::TEXTURE_2D, glow::NEAREST, Wrap::Clamp);
            draw_dome();

            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            let count = sky.planets.len() as i32;
            if let (true, Some(albedo), Some(glowing)) = (
                count > 0,
                assets.texture(&sky.albedo),
                assets.texture(&sky.glow),
            ) {
                let place = uniforms! {
                    ViewProjection: camera.view_projection,
                    ViewRight: camera.right,
                    ViewUp: camera.up,
                };
                gl.bind_vertex_array(Some(self.planets));
                self.planet
                    .start()
                    .set(&place)
                    .set(&uniforms! { PlanetSampler: albedo.texture });
                gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, count);
                gl.disable(glow::BLEND);
                gl.color_mask(false, false, false, true);
                self.glow.start().set(&place).set(&uniforms! {
                    PlanetSampler: glowing.texture,
                    GlowMultiplier: sky.glow_multiplier,
                });
                gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, count);
                gl.color_mask(true, true, true, false);
                gl.enable(glow::BLEND);
            }

            if let Some(clouds) = assets.texture(&sky.cirrus) {
                let mut layers = Vec::new();
                let mut directions = Vec::new();
                for layer in &sky.cirrus_layers {
                    let [x, z] = layer.direction;
                    let length = match x.hypot(z) {
                        0. => 1.,
                        length => length,
                    };
                    let (x, z) = (x / length, z / length);
                    layers.extend(layer.frequency);
                    layers.extend([layer.speed * x, layer.speed * z]);
                    directions.extend([x, z]);
                }
                self.cirrus.start().set(&uniforms! {
                    ViewProjection: camera.view_projection,
                    Time: time,
                    Cirrus: layers,
                    CirrusDirection: directions,
                    CirrusSampler: clouds.texture,
                    CirrusMultiplier: sky.cirrus_multiplier,
                    CirrusColor: sky.cirrus_colour,
                });
                draw_dome();
            }

            gl.unbind_vertices();
            gl.disable(glow::BLEND);
            gl.color_mask(true, true, true, true);
            gl.depth_mask(true);
            gl.enable(glow::DEPTH_TEST);
        }
    }
}

fn dome(gl: &Gl, sky: &MapSky) -> Result<(glow::VertexArray, i32), String> {
    let around = sky.segments_around.clamp(3, 250) as u16;
    let rows = sky.segments_up.clamp(1, 250) as u16;
    let step = (FRAC_PI_2 - sky.start_angle) / f32::from(rows);
    let radius = sky.scale / sky.start_angle.cos();
    let base = radius * sky.start_angle.sin();
    let [x, y, z] = sky.position;
    let level = y + sky.horizon_height - base;
    let mut corners = Vec::new();
    for row in 0..rows {
        let (sin, cos) = (sky.start_angle + f32::from(row) * step).sin_cos();
        for column in 0..=around {
            let theta = f32::from(column) / f32::from(around) * TAU;
            corners.extend([
                x + theta.cos() * cos * radius,
                sin * radius + level,
                z + theta.sin() * cos * radius,
                theta,
            ]);
        }
    }
    let top = (corners.len() / 4) as u16;
    corners.extend([x, radius + level, z, 0.]);
    let mut indices: Vec<u16> = Vec::new();
    for row in 0..rows {
        for column in 0..around {
            let at = row * (around + 1) + column;
            let above = at + around + 1;
            if row == rows - 1 {
                indices.extend([at, at + 1, top]);
            } else {
                indices.extend([at, at + 1, above, above, at + 1, above + 1]);
            }
        }
    }
    unsafe {
        let vertices = gl.create_vertex_array()?;
        gl.bind_vertex_array(Some(vertices));
        gl.filled_buffer(glow::ARRAY_BUFFER, bytes_of(&corners))?;
        gl.attribute(0, 3, 16, 0);
        gl.attribute(1, 1, 16, 12);
        gl.filled_buffer(glow::ELEMENT_ARRAY_BUFFER, bytes_of_words(&indices))?;
        gl.unbind_vertices();
        Ok((vertices, indices.len() as i32))
    }
}

fn planets(gl: &Gl, sky: &MapSky) -> Result<glow::VertexArray, String> {
    let values: Vec<f32> = sky
        .planets
        .iter()
        .flat_map(|planet| {
            let [x, y, z] = planet.position;
            let ([w, h], [a, b, c, d]) = (planet.scale, planet.uv);
            [x, y, z, planet.rotation, w, h, a, b, c, d]
        })
        .collect();
    unsafe {
        let vertices = gl.create_vertex_array()?;
        gl.bind_vertex_array(Some(vertices));
        gl.filled_buffer(glow::ARRAY_BUFFER, bytes_of(&values))?;
        for (location, size, offset) in [(0, 4, 0), (1, 2, 16), (2, 4, 24)] {
            gl.attribute(location, size, 40, offset);
            gl.vertex_attrib_divisor(location, 1);
        }
        gl.unbind_vertices();
        Ok(vertices)
    }
}
