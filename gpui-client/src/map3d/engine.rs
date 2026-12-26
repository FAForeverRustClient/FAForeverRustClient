//! The thread that draws a map. It owns the OpenGL context and the camera,
//! takes what the window's side asks for, and hands back finished pictures. A
//! second thread reads the map's files, so the picture keeps moving while the
//! details arrive.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use glow::HasContext as _;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use super::assets::Assets;
use super::context::Context;
use super::gl::Gl;
use super::renderer::{Shown, World, EVERYTHING};
use super::scene::{read, Loaded};

/// The game counts its time in ticks, ten a second.
const TICKS_PER_SECOND: f32 = 10.;
/// No more than sixty pictures a second.
const PACE: Duration = Duration::from_millis(16);
/// Pictures on their way at once: one shown, one waiting for its turn while the
/// next one
/// is drawn.
const AHEAD: u32 = 3;
/// Batches of files waiting to go to the graphics card.
const BATCHES: usize = 2;
/// A picture is copied from the graphics card and back for every frame, so a
/// very large one is drawn smaller and stretched.
const MOST_PIXELS: f32 = 2560. * 1440.;

pub enum Command {
    /// By a share of the picture's width.
    Turn(f32, f32),
    Shove(f32, f32),
    /// Nearer or farther, with the ground under a place, 0 to 1 across and
    /// down, staying there.
    ZoomAt(f32, [f32; 2]),
    Zoom(f32),
    Reset,
    Show(Shown),
    /// The size of the picture, in pixels.
    Resize([u32; 2]),
    /// A picture has arrived, so there is room for the next.
    Next,
}

pub enum Event {
    /// The map is there. `substitute`: its ground shader is not.
    Details {
        substitute: bool,
    },
    Ready,
    Picture(Picture),
    Failed(Failure),
}

pub struct Picture {
    pub size: [u32; 2],
    /// Blue first, from the top down.
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug)]
pub enum Failure {
    /// The graphics driver has no OpenGL that is new enough.
    NoOpenGl(String),
    /// The graphics card gave up.
    PictureLost(String),
    Other(String),
}

impl Failure {
    fn reason(&self) -> &str {
        match self {
            Self::NoOpenGl(reason) | Self::PictureLost(reason) | Self::Other(reason) => reason,
        }
    }
}

/// Drop the sender to stop it.
pub fn start(folder: String, game_path: String) -> (Sender<Command>, UnboundedReceiver<Event>) {
    let (commands, asked) = mpsc::channel();
    let (events, received) = unbounded_channel();
    let answers = events.clone();
    let spawned = thread::Builder::new().name("map-3d".into()).spawn(move || {
        if let Err(failure) = run(folder, game_path, &asked, &answers) {
            tracing::warn!(reason = failure.reason(), "the 3D view stopped");
            let _ = answers.send(Event::Failed(failure));
        }
    });
    if let Err(error) = spawned {
        let _ = events.send(Event::Failed(Failure::Other(error.to_string())));
    }
    (commands, received)
}

struct Wishes {
    shown: Shown,
    size: Option<[u32; 2]>,
    room: u32,
}

impl Wishes {
    fn follow(&mut self, command: Command, world: Option<&mut World>) {
        match command {
            Command::Show(shown) => self.shown = shown,
            Command::Resize(size) => self.size = Some(drawn_size(size)),
            Command::Next => self.room = (self.room + 1).min(AHEAD),
            moved => {
                let (Some(world), Some([width, height])) = (world, self.size) else {
                    return;
                };
                let camera = &mut world.camera;
                match moved {
                    Command::Turn(x, y) => camera.turn(x, y),
                    Command::Shove(x, y) => camera.shove(x, y),
                    Command::ZoomAt(factor, at) => {
                        camera.zoom_at(factor, at, width as f32 / height as f32);
                    }
                    Command::Zoom(factor) => camera.zoom_by(factor),
                    Command::Reset => camera.reset(),
                    Command::Show(_) | Command::Resize(_) | Command::Next => {}
                }
            }
        }
    }
}

/// `Ok` once nobody looks any more.
fn run(
    folder: String,
    game_path: String,
    asked: &Receiver<Command>,
    answers: &UnboundedSender<Event>,
) -> Result<(), Failure> {
    let context = Context::new().map_err(Failure::NoOpenGl)?;
    let gl = Gl::new(context.functions()).map_err(Failure::NoOpenGl)?;
    let (batches, files) = mpsc::sync_channel(BATCHES);
    thread::Builder::new()
        .name("map-3d-files".into())
        .spawn(move || read(&folder, &game_path, &batches))
        .map_err(|error| Failure::Other(error.to_string()))?;

    let mut assets = Assets::default();
    let mut scene = None;
    let mut world: Option<World> = None;
    let mut wishes = Wishes {
        shown: EVERYTHING,
        size: None,
        room: AHEAD,
    };
    let mut reading = true;
    let mut last = Instant::now();
    let began = Instant::now();
    loop {
        context.pump();
        let idle = world.is_none() || wishes.room == 0 || wishes.size.is_none();
        if idle {
            match asked.recv_timeout(PACE) {
                Ok(command) => wishes.follow(command, world.as_mut()),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        } else {
            // Not with the wait above: on Windows it takes twice as long.
            thread::sleep(PACE.saturating_sub(last.elapsed()));
        }
        loop {
            match asked.try_recv() {
                Ok(command) => wishes.follow(command, world.as_mut()),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }

        while reading {
            match files.try_recv() {
                Ok(Loaded::Scene(read)) => scene = Some(*read),
                Ok(Loaded::Assets(batch)) => {
                    assets.take(&gl, batch).map_err(Failure::Other)?;
                    if let Some(world) = &mut world {
                        world.changed();
                        // One batch, then a picture: it keeps moving.
                        break;
                    }
                }
                Ok(Loaded::Ground) => {
                    let Some((scene, data)) = scene.take() else {
                        continue;
                    };
                    let made = World::new(&gl, scene, data, &assets).map_err(Failure::Other)?;
                    let substitute = made.substitute;
                    world = Some(made);
                    let _ = answers.send(Event::Details { substitute });
                }
                Ok(Loaded::Everything) => {
                    reading = false;
                    let _ = answers.send(Event::Ready);
                }
                Ok(Loaded::Failed(reason)) => return Err(Failure::Other(reason)),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    return Err(Failure::Other("the map could not be read".into()))
                }
            }
        }

        if let (Some(world), Some(size)) = (&mut world, wishes.size) {
            if wishes.room > 0 && last.elapsed() >= PACE {
                last = Instant::now();
                let time = began.elapsed().as_secs_f32() * TICKS_PER_SECOND;
                world
                    .draw(wishes.shown, size, time, &mut assets)
                    .map_err(Failure::Other)?;
                let pixels = world.read();
                // Safety: the context is current on this thread.
                let error = unsafe { gl.get_error() };
                if matches!(error, glow::OUT_OF_MEMORY | glow::CONTEXT_LOST) {
                    return Err(Failure::PictureLost(format!("OpenGL error {error:#x}")));
                }
                debug_assert_eq!(error, glow::NO_ERROR, "OpenGL error {error:#x}");
                wishes.room -= 1;
                if answers
                    .send(Event::Picture(Picture { size, pixels }))
                    .is_err()
                {
                    return Ok(());
                }
            }
        }
    }
}

/// The size the picture is drawn at, for one this large on the screen.
fn drawn_size(size: [u32; 2]) -> [u32; 2] {
    let pixels = size[0] as f32 * size[1] as f32;
    let share = (MOST_PIXELS / pixels.max(1.)).sqrt().min(1.);
    size.map(|side| ((side as f32 * share).round() as u32).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_very_large_picture_is_drawn_smaller_in_the_same_shape() {
        assert_eq!(drawn_size([1200, 800]), [1200, 800]);
        let [width, height] = drawn_size([3840, 2160]);
        assert_eq!([width, height], [2560, 1440]);
    }

    /// Draws a map of this computer: `MAP3D_FOLDER`, `MAP3D_GAME`, and
    /// `MAP3D_OUT` for the picture.
    #[test]
    #[ignore = "needs an installed map and a graphics card"]
    fn draws_an_installed_map() {
        let env = |name| std::env::var(name).unwrap_or_default();
        let zooms: Vec<f32> = env("MAP3D_ZOOM")
            .split(',')
            .filter_map(|zoom| zoom.parse().ok())
            .collect();
        let (commands, mut events) = start(env("MAP3D_FOLDER"), env("MAP3D_GAME"));
        commands.send(Command::Resize([1600, 900])).unwrap();
        let mut pictures = 0;
        let mut ready = None;
        while let Some(event) = events.blocking_recv() {
            match event {
                Event::Failed(failure) => panic!("{failure:?}"),
                Event::Details { substitute } => println!("details, substitute {substitute}"),
                Event::Ready => {
                    ready = Some(Instant::now());
                    pictures = 0;
                    for zoom in &zooms {
                        commands.send(Command::Zoom(*zoom)).unwrap();
                    }
                }
                Event::Picture(picture) => {
                    let _ = commands.send(Command::Next);
                    pictures += 1;
                    let Some(ready) = ready else { continue };
                    if pictures == 120 {
                        println!("120 pictures in {:?}", ready.elapsed());
                        let [width, height] = picture.size;
                        let mut file = format!("P6 {width} {height} 255\n").into_bytes();
                        file.extend(
                            picture
                                .pixels
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .flat_map(|pixel| [pixel[2], pixel[1], pixel[0]]),
                        );
                        std::fs::write(env("MAP3D_OUT"), file).unwrap();
                        return;
                    }
                }
            }
        }
    }
}
