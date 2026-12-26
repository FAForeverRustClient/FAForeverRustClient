//! The sun's shadow map (`shadow.ts`). It covers what the camera sees nearby,
//! as the engine fits it, and holds two things: the depth, which the props
//! compare theirs with, and in green whether the ground is in the sun,
//! blurred, which is what the ground reads. So the ground throws shadows on
//! props but not on itself.

use std::rc::Rc;

use glow::HasContext as _;

use super::camera::CameraView;
use super::gl::{draw_into, empty_texture, uniforms, Gl, Program, Target};
use super::math::{
    add, common_corners, cross, dot, frustum_planes, multiply, normalised, orthographic, scaled,
    view_matrix, Mat4, Plane, Vec3,
};
use super::shaders::{BLUR_SHADOW, SCREEN_VERTEX};

const SIZE: u32 = 2048;
/// `ren_ShadowLOD`: from farther away the game draws no shadows.
const FARTHEST: f32 = 250.;
/// `ren_ShadowCoeff`: how much of the view they cover, in camera distances.
const REACH: f32 = 3.;

pub struct LightView {
    pub view: Mat4,
    pub projection: Mat4,
    pub matrix: Mat4,
    pub planes: [Plane; 6],
}

pub struct ShadowMap {
    gl: Rc<Gl>,
    pub depth: glow::Texture,
    sunlit: Target,
    half: Target,
    across: Program,
    down: Program,
}

impl ShadowMap {
    pub fn new(gl: &Rc<Gl>) -> Result<Self, String> {
        let sunlit = Target::new(gl, SIZE, SIZE, false)?;
        let half = Target::new(gl, SIZE, SIZE, false)?;
        let depth = empty_texture(gl, glow::DEPTH_COMPONENT24, SIZE, SIZE, glow::NEAREST)?;
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(sunlit.frame));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::DEPTH_ATTACHMENT,
                glow::TEXTURE_2D,
                Some(depth),
                0,
            );
        }
        let blur =
            |defines: &[&str]| Program::new(gl, "shadow-blur", SCREEN_VERTEX, BLUR_SHADOW, defines);
        Ok(Self {
            gl: gl.clone(),
            depth,
            sunlit,
            half,
            across: blur(&[])?,
            down: blur(&["DOWN"])?,
        })
    }

    /// Blurred, for the ground.
    pub fn ground(&self) -> glow::Texture {
        self.sunlit.colour
    }

    pub fn begin(&self) {
        draw_into(&self.gl, &self.sunlit);
        unsafe {
            self.gl.clear_color(1., 1., 1., 1.);
            self.gl.clear_depth_f32(1.);
            self.gl
                .clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
        }
    }

    pub fn finish(&self) {
        let gl = &self.gl;
        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.depth_mask(false);
        }
        for (program, from, to) in [
            (&self.across, &self.sunlit, &self.half),
            (&self.down, &self.half, &self.sunlit),
        ] {
            draw_into(gl, to);
            program.start().set(&uniforms! { Frame: from.colour });
            gl.draw_screen();
        }
        unsafe {
            gl.depth_mask(true);
            gl.enable(glow::DEPTH_TEST);
        }
    }
}

/// What the sun looks at, or `None` where the game would draw no shadows.
/// `min` and `max` bound the map.
pub fn light_view(camera: &CameraView, sun: Vec3, min: Vec3, max: Vec3) -> Option<LightView> {
    if camera.distance > FARTHEST {
        return None;
    }
    let far = REACH * camera.distance;
    let corners: [Vec3; 8] = std::array::from_fn(|i| {
        let depth = if i & 4 == 0 { camera.near } else { far };
        let side = |bit: usize, slope: f32| if i & bit == 0 { -slope } else { slope } * depth;
        let across = scaled(camera.right, side(1, camera.slope[0]));
        let up = scaled(camera.up, side(2, camera.slope[1]));
        add(
            add(add(camera.eye, scaled(camera.forward, depth)), across),
            up,
        )
    });
    let mut cut = camera.planes;
    let back = scaled(camera.forward, -1.);
    cut[5] = [
        back[0],
        back[1],
        back[2],
        dot(camera.forward, camera.eye) + far,
    ];
    let points = common_corners(corners, &cut, min, max);
    if points.is_empty() {
        return None;
    }
    let direction = normalised(sun);
    let towards = scaled(direction, -1.);
    let light_up = if direction[2].abs() > 0.99 {
        [0., 1., 0.]
    } else {
        [0., 0., -1.]
    };
    let right = normalised(cross(towards, light_up));
    let top = cross(right, towards);
    let view = view_matrix([0.; 3], right, top, towards);
    let range = |axis: Vec3| {
        points
            .iter()
            .map(|point| dot(*point, axis))
            .fold([f32::INFINITY, f32::NEG_INFINITY], |[low, high], at| {
                [low.min(at), high.max(at)]
            })
    };
    let [first, last] = range(towards);
    let projection = orthographic(range(right), range(top), [first - 25., last]);
    let matrix = multiply(&projection, &view);
    Some(LightView {
        view,
        projection,
        matrix,
        planes: frustum_planes(&matrix),
    })
}

#[cfg(test)]
mod tests {
    use super::super::camera::OrbitCamera;
    use super::*;

    #[test]
    fn the_sun_sees_what_the_camera_looks_at_and_only_from_nearby() {
        let mut camera = OrbitCamera::new([0., 0., 512., 512.], 20.);
        let (min, max) = ([0., 0., 0.], [512., 40., 512.]);
        let sun = [0.5, 0.7, 0.2];
        assert!(light_view(&camera.view(1.5), sun, min, max).is_none());
        camera.zoom_by(0.1);
        let light = light_view(&camera.view(1.5), sun, min, max).unwrap();
        let seen = super::super::math::box_visible(&light.planes, camera.target, camera.target);
        assert!(seen);
    }
}
