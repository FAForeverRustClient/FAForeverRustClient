//! The game's camera (`camera.ts`): a point on the ground it looks at, and how
//! much of the world fits across the screen there, which the game calls the
//! zoom. The fog, the levels of detail and the fading of decals are all
//! measured in it.

use std::f32::consts::{FRAC_PI_2, PI};

use super::math::{
    add, cross, dot, frustum_planes, multiply, perspective, scaled, subtract, view_matrix, Mat4,
    Plane, Vec3,
};

const NEAR_ZOOM: f32 = 5.;
const NEAR_VIEW_DEGREES: f32 = 65.;
const FAR_VIEW_DEGREES: f32 = 60.;
const LOWEST_PITCH: f32 = 0.05;
const STEEPEST_PITCH: f32 = FRAC_PI_2 - 0.001;
/// The share of the way to the ground's height gone in one frame.
const SETTLING: f32 = 0.2;
/// How far the view goes up from where the point looked at is in its middle.
const HIGHEST_LIFT: f32 = 1.2;

/// What one frame is drawn with.
pub struct CameraView {
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    pub zoom: f32,
    pub distance: f32,
    pub view: Mat4,
    pub projection: Mat4,
    pub view_projection: Mat4,
    pub planes: [Plane; 6],
    pub slope: [f32; 2],
    pub near: f32,
}

impl CameraView {
    /// How much of the world fits across the screen where `point` is.
    pub fn width_at(&self, point: Vec3) -> f32 {
        2. * self.slope[0] * dot(subtract(point, self.eye), self.forward)
    }
}

pub struct OrbitCamera {
    /// The west, north, east and south end of what it moves over.
    sides: [f32; 4],
    ground: f32,
    pub target: Vec3,
    zoom: f32,
    /// Radians: 0 looks north.
    heading: f32,
    /// Radians below the horizon, seen from the eye to `target`.
    pitch: f32,
    /// Radians the view is raised from there, to look over the horizon.
    lift: f32,
}

impl OrbitCamera {
    pub fn new(sides: [f32; 4], ground: f32) -> Self {
        let mut camera = Self {
            sides,
            ground,
            target: [0.; 3],
            zoom: 0.,
            heading: 0.,
            pitch: 0.,
            lift: 0.,
        };
        camera.reset();
        camera
    }

    /// Back to the whole map, seen from the south.
    pub fn reset(&mut self) {
        let [x0, z0, x1, z1] = self.sides;
        self.target = [(x0 + x1) / 2., self.ground, (z0 + z1) / 2.];
        self.zoom = self.longest() * 1.15;
        self.heading = 0.;
        self.pitch = 0.9;
        self.lift = 0.;
    }

    fn longest(&self) -> f32 {
        let [x0, z0, x1, z1] = self.sides;
        (x1 - x0).max(z1 - z0)
    }

    fn max_zoom(&self) -> f32 {
        self.longest() * 2.
    }

    /// Turn around the point looked at, by a share of the screen. Once the eye
    /// is as low as it goes, it stays there and looks up instead.
    pub fn turn(&mut self, dx: f32, dy: f32) {
        self.heading += dx * PI;
        let angle = self.pitch - self.lift + dy * PI;
        self.pitch = if dy < 0. {
            angle.max(LOWEST_PITCH).min(self.pitch)
        } else {
            angle.max(self.pitch).min(STEEPEST_PITCH)
        };
        self.lift = (self.pitch - angle).clamp(0., HIGHEST_LIFT);
    }

    /// Move over the ground, by a share of the screen's width.
    pub fn shove(&mut self, dx: f32, dy: f32) {
        let (sin, cos) = self.heading.sin_cos();
        self.shift(
            (-dx * cos + dy * sin) * self.zoom,
            (-dx * sin - dy * cos) * self.zoom,
        );
    }

    /// Move over the ground, in ogrids.
    pub fn shift(&mut self, x: f32, z: f32) {
        let [x0, z0, x1, z1] = self.sides;
        self.target[0] = (self.target[0] + x).clamp(x0, x1);
        self.target[2] = (self.target[2] + z).clamp(z0, z1);
    }

    /// The point looked at sinks and climbs with the ground it is moved over.
    pub fn settle(&mut self, ground: f32) {
        let away = ground - self.target[1];
        self.target[1] = if away.abs() < 0.01 {
            ground
        } else {
            self.target[1] + away * SETTLING
        };
    }

    /// Raised until the eye is out of the ground `height_at` describes; it goes
    /// on looking the same way.
    pub fn clear(&mut self, height_at: impl Fn(f32, f32) -> f32) {
        for _ in 0..60 {
            let view = self.view(1.);
            let eye = view.eye;
            if eye[1] > height_at(eye[0], eye[2]) + (view.distance * 0.05).min(1.)
                || self.pitch >= STEEPEST_PITCH
            {
                return;
            }
            let raised = (self.pitch + 0.02).min(STEEPEST_PITCH);
            if self.lift > 0. {
                self.lift = (self.lift + raised - self.pitch).min(HIGHEST_LIFT);
            }
            self.pitch = raised;
        }
    }

    /// Nearer below 1, farther above it.
    pub fn zoom_by(&mut self, factor: f32) {
        self.zoom = (self.zoom * factor).clamp(NEAR_ZOOM, self.max_zoom());
    }

    /// Zoom with the ground under a place on the screen, 0 to 1 across and
    /// down, staying under it, as the game does.
    pub fn zoom_at(&mut self, factor: f32, at: [f32; 2], aspect: f32) {
        let before = self.ground_at(at, aspect);
        self.zoom_by(factor);
        if let (Some(before), Some(after)) = (before, self.ground_at(at, aspect)) {
            self.shift(before[0] - after[0], before[1] - after[1]);
        }
    }

    fn ground_at(&self, at: [f32; 2], aspect: f32) -> Option<[f32; 2]> {
        let camera = self.view(aspect);
        let ray = add(
            camera.forward,
            add(
                scaled(camera.right, (at[0] * 2. - 1.) * camera.slope[0]),
                scaled(camera.up, (1. - at[1] * 2.) * camera.slope[1]),
            ),
        );
        if ray[1] >= -0.01 {
            return None;
        }
        let along = (self.target[1] - camera.eye[1]) / ray[1];
        Some([
            camera.eye[0] + ray[0] * along,
            camera.eye[2] + ray[2] * along,
        ])
    }

    pub fn view(&self, aspect: f32) -> CameraView {
        let share = (self.zoom / NEAR_ZOOM).ln() / (self.max_zoom() / NEAR_ZOOM).ln();
        let degrees =
            NEAR_VIEW_DEGREES + (FAR_VIEW_DEGREES - NEAR_VIEW_DEGREES) * share.clamp(0., 1.);
        let slope_x = (degrees.to_radians() / 2.).tan();
        let slope_y = slope_x / aspect;
        let distance = self.zoom / 2. / slope_x;
        let (sin, cos) = self.heading.sin_cos();
        let right = [cos, 0., sin];
        let towards =
            |below: f32| -> Vec3 { [sin * below.cos(), -below.sin(), -cos * below.cos()] };
        let forward = towards(self.pitch - self.lift);
        let up = cross(right, forward);
        let eye = add(self.target, scaled(towards(self.pitch), -distance));
        let near = (distance * 0.01).max(0.01);
        let view = view_matrix(eye, right, up, forward);
        let projection = perspective(slope_x, slope_y, near, distance + 17000.);
        let view_projection = multiply(&projection, &view);
        CameraView {
            eye,
            right,
            up,
            forward,
            zoom: self.zoom,
            distance,
            view,
            projection,
            view_projection,
            planes: frustum_planes(&view_projection),
            slope: [slope_x, slope_y],
            near,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stays_over_what_is_played_on() {
        let mut camera = OrbitCamera::new([128., 256., 896., 512.], 20.);
        assert_eq!(camera.target, [512., 20., 384.]);
        assert_eq!(camera.max_zoom(), 1536.);
        camera.shift(-5000., 5000.);
        assert_eq!(camera.target, [128., 20., 512.]);
    }

    #[test]
    fn zooming_keeps_the_ground_under_the_pointer() {
        let mut camera = OrbitCamera::new([0., 0., 512., 512.], 20.);
        camera.zoom_by(0.4);
        let at = [0.3, 0.6];
        let before = camera.ground_at(at, 1.6).unwrap();
        camera.zoom_at(0.5, at, 1.6);
        let after = camera.ground_at(at, 1.6).unwrap();
        assert!((before[0] - after[0]).abs() < 0.1, "{before:?} {after:?}");
        assert!((before[1] - after[1]).abs() < 0.1, "{before:?} {after:?}");
    }

    #[test]
    fn tilting_down_to_the_ground_goes_on_over_the_horizon() {
        let mut camera = OrbitCamera::new([0., 0., 512., 512.], 0.);
        camera.turn(0., -0.4);
        assert_eq!(camera.pitch, LOWEST_PITCH);
        assert!(camera.lift > 0.);
        assert!(camera.view(1.).forward[1] > 0.);
        camera.turn(0., 0.6);
        assert_eq!(camera.lift, 0.);
    }

    #[test]
    fn the_middle_of_the_picture_is_the_point_looked_at() {
        let camera = OrbitCamera::new([0., 0., 1024., 512.], 10.);
        let at = camera.ground_at([0.5, 0.5], 1.).unwrap();
        assert!((at[0] - 512.).abs() < 0.5 && (at[1] - 256.).abs() < 0.5);
        assert!((camera.view(1.).width_at(camera.target) - 1024. * 1.15).abs() < 0.5);
    }
}
