//! The little linear algebra the 3D view needs (`math.ts`). Matrices are
//! column major, as OpenGL takes them. The game's world has x to the east, y
//! up and z to the south, which is a right-handed space, so nothing is
//! mirrored anywhere.

pub type Vec3 = [f32; 3];
pub type Mat4 = [f32; 16];
/// a·x + b·y + c·z + d, positive on the inside.
pub type Plane = [f32; 4];

pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn subtract(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn scaled(a: Vec3, by: f32) -> Vec3 {
    a.map(|part| part * by)
}

pub fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(a: Vec3) -> f32 {
    let length = dot(a, a).sqrt();
    if length == 0. {
        1.
    } else {
        length
    }
}

pub fn normalised(a: Vec3) -> Vec3 {
    scaled(a, 1. / length(a))
}

pub fn multiply(a: &Mat4, b: &Mat4) -> Mat4 {
    std::array::from_fn(|at| {
        let (column, row) = (at / 4, at % 4);
        (0..4).map(|k| a[k * 4 + row] * b[column * 4 + k]).sum()
    })
}

/// World to view space for an eye whose axes are `right`, `up` and `-forward`.
pub fn view_matrix(eye: Vec3, right: Vec3, up: Vec3, forward: Vec3) -> Mat4 {
    [
        right[0],
        up[0],
        -forward[0],
        0.,
        right[1],
        up[1],
        -forward[1],
        0.,
        right[2],
        up[2],
        -forward[2],
        0.,
        -dot(right, eye),
        -dot(up, eye),
        dot(forward, eye),
        1.,
    ]
}

/// `slope_x` and `slope_y` are the tangents of half the angles of view.
pub fn perspective(slope_x: f32, slope_y: f32, near: f32, far: f32) -> Mat4 {
    let mut out = [0.; 16];
    out[0] = 1. / slope_x;
    out[5] = 1. / slope_y;
    out[10] = (far + near) / (near - far);
    out[11] = -1.;
    out[14] = 2. * far * near / (near - far);
    out
}

/// Left and right, bottom and top, near and far.
pub fn orthographic(x: [f32; 2], y: [f32; 2], z: [f32; 2]) -> Mat4 {
    let mut out = [0.; 16];
    out[0] = 2. / (x[1] - x[0]);
    out[5] = 2. / (y[1] - y[0]);
    out[10] = 2. / (z[0] - z[1]);
    out[12] = (x[0] + x[1]) / (x[0] - x[1]);
    out[13] = (y[0] + y[1]) / (y[0] - y[1]);
    out[14] = (z[0] + z[1]) / (z[0] - z[1]);
    out[15] = 1.;
    out
}

/// The six sides of what a view-projection shows.
pub fn frustum_planes(m: &Mat4) -> [Plane; 6] {
    std::array::from_fn(|side| {
        let (axis, sign) = (side / 2, if side % 2 == 0 { 1. } else { -1. });
        let plane: Plane = std::array::from_fn(|i| m[i * 4 + 3] + sign * m[i * 4 + axis]);
        let length = length([plane[0], plane[1], plane[2]]);
        plane.map(|part| part / length)
    })
}

pub fn box_visible(planes: &[Plane], min: Vec3, max: Vec3) -> bool {
    planes.iter().all(|plane| {
        let far: Vec3 = std::array::from_fn(|i| if plane[i] > 0. { max[i] } else { min[i] });
        dot([plane[0], plane[1], plane[2]], far) + plane[3] >= 0.
    })
}

/// Corner i of a box or a view has bit 0 for right, 1 for top, 2 for far.
const FACES: [[usize; 4]; 6] = [
    [0, 1, 3, 2],
    [4, 5, 7, 6],
    [0, 1, 5, 4],
    [2, 3, 7, 6],
    [0, 2, 6, 4],
    [1, 3, 7, 5],
];

/// The corners of what a box and a view have in common: the faces of the view,
/// cut by the sides of the box, and the faces of the box, cut by the view.
pub fn common_corners(view: [Vec3; 8], planes: &[Plane], min: Vec3, max: Vec3) -> Vec<Vec3> {
    let sides: [Plane; 6] = [
        [1., 0., 0., -min[0]],
        [-1., 0., 0., max[0]],
        [0., 1., 0., -min[1]],
        [0., -1., 0., max[1]],
        [0., 0., 1., -min[2]],
        [0., 0., -1., max[2]],
    ];
    let corners: [Vec3; 8] = std::array::from_fn(|i| {
        std::array::from_fn(|axis| {
            if i >> axis & 1 == 1 {
                max[axis]
            } else {
                min[axis]
            }
        })
    });
    FACES
        .iter()
        .flat_map(|face| clip(face.map(|i| view[i]).to_vec(), &sides))
        .chain(
            FACES
                .iter()
                .flat_map(|face| clip(face.map(|i| corners[i]).to_vec(), planes)),
        )
        .collect()
}

fn clip(mut points: Vec<Vec3>, planes: &[Plane]) -> Vec<Vec3> {
    for plane in planes {
        let side = |p: Vec3| dot([plane[0], plane[1], plane[2]], p) + plane[3];
        let mut kept = Vec::with_capacity(points.len() + 1);
        for (i, &point) in points.iter().enumerate() {
            let next = points[(i + 1) % points.len()];
            let (here, there) = (side(point), side(next));
            if here >= 0. {
                kept.push(point);
            }
            if (here >= 0.) != (there >= 0.) {
                kept.push(add(
                    point,
                    scaled(subtract(next, point), here / (here - there)),
                ));
            }
        }
        points = kept;
    }
    points
}
