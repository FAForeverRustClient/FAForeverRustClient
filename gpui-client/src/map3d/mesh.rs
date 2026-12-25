//! A mesh of the game on the graphics card (`scm.ts`): position, normal,
//! tangent, binormal and two texture coordinates, at the locations 0 to 5.

use glow::HasContext as _;

use super::files::{ScmMesh, SCM_VERTEX_BYTES};
use super::gl::Gl;

pub struct Mesh {
    pub vertices: glow::VertexArray,
    pub index_count: i32,
    pub radius: f32,
}

impl Mesh {
    pub fn new(gl: &Gl, mesh: &ScmMesh) -> Result<Self, String> {
        unsafe {
            let vertices = gl.create_vertex_array()?;
            gl.bind_vertex_array(Some(vertices));
            gl.filled_buffer(glow::ARRAY_BUFFER, &mesh.vertices)?;
            for (location, (size, offset)) in [(3, 0), (3, 12), (3, 24), (3, 36), (2, 48), (2, 56)]
                .into_iter()
                .enumerate()
            {
                gl.attribute(location as u32, size, SCM_VERTEX_BYTES, offset);
            }
            gl.filled_buffer(glow::ELEMENT_ARRAY_BUFFER, &mesh.indices)?;
            gl.unbind_vertices();
            Ok(Self {
                vertices,
                index_count: mesh.index_count,
                radius: mesh.radius,
            })
        }
    }
}
