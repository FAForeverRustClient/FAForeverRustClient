//! An installed map in 3D, drawn the way the game draws it: the native half of
//! the web client's `ui/src/shared/map3d`, with the same shaders
//! (`build/shaders.rs`). `views/map_3d.rs` is what the reader sees; `engine.rs`
//! is the thread that draws; the rest are the passes.

mod assets;
mod border;
mod camera;
mod context;
mod decals;
mod engine;
mod files;
mod gl;
mod ground;
mod math;
mod mesh;
mod props;
mod renderer;
mod scene;
mod shaders;
mod shadow;
mod sky;

pub use engine::{start, Command, Event, Failure, Picture};
pub use renderer::{Shown, EVERYTHING};
