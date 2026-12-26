//! The map's textures and meshes (`assets.ts`), by their game path. They
//! arrive in batches while the map is already on the screen; until one is
//! there, what needs it is left out.

use std::collections::HashMap;

use super::files::{DdsImage, ScmMesh};
use super::gl::{upload_dds, Gl, Texture, Wrap};

pub enum Asset {
    Picture(DdsImage, Wrap),
    Mesh(ScmMesh),
}

pub fn key_of(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

#[derive(Default)]
pub struct Assets {
    textures: HashMap<String, Texture>,
    meshes: HashMap<String, ScmMesh>,
}

impl Assets {
    pub fn take(&mut self, gl: &Gl, batch: Vec<(String, Asset)>) -> Result<(), String> {
        for (path, asset) in batch {
            match asset {
                Asset::Picture(image, wrap) => {
                    let texture = upload_dds(gl, &image, wrap)?;
                    self.textures.insert(path, texture);
                }
                Asset::Mesh(mesh) => {
                    self.meshes.insert(path, mesh);
                }
            }
        }
        Ok(())
    }

    pub fn texture(&self, path: &str) -> Option<Texture> {
        self.textures.get(&key_of(path)).copied()
    }

    /// A mesh, once: whoever asks keeps what it makes of it.
    pub fn take_mesh(&mut self, path: &str) -> Option<ScmMesh> {
        self.meshes.remove(&key_of(path))
    }
}
