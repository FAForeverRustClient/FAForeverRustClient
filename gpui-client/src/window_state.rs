//! Where the main window was, how big, and whether it was maximised, restored
//! on the next start, as the Tauri shell does with `tauri-plugin-window-state`
//! (size, position and maximised; not visibility or fullscreen).
//!
//! A saved position is used only while some attached display still covers
//! enough of it to grab the window; otherwise the window opens centred on the
//! primary display. A display that was unplugged costs the position and
//! nothing else, rather than opening the window where nobody can see it.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::*;

const STATE_FILE: &str = "native-window";
const DEFAULT_SIZE: (f32, f32) = (1280., 800.);
const MIN_SIZE: (f32, f32) = (800., 500.);
/// How much of the window a display must cover for the saved position to
/// count: enough to see and drag the title bar.
const MIN_VISIBLE: (f32, f32) = (120., 60.);
/// Moves and resizes arrive many times a second while dragging; the file is
/// written once they stop.
const SAVE_DELAY: Duration = Duration::from_millis(500);

/// A saved window: its restore bounds and whether it was maximised.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Saved {
    maximized: bool,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Saved {
    fn from_bounds(bounds: WindowBounds) -> Self {
        let (maximized, rect) = match bounds {
            WindowBounds::Windowed(rect) => (false, rect),
            WindowBounds::Maximized(rect) | WindowBounds::Fullscreen(rect) => (true, rect),
        };
        Self {
            maximized,
            x: f32::from(rect.origin.x),
            y: f32::from(rect.origin.y),
            width: f32::from(rect.size.width),
            height: f32::from(rect.size.height),
        }
    }

    fn encode(&self) -> String {
        let state = if self.maximized {
            "maximized"
        } else {
            "windowed"
        };
        format!(
            "{state} {} {} {} {}",
            self.x, self.y, self.width, self.height
        )
    }

    fn decode(text: &str) -> Option<Self> {
        let mut parts = text.split_whitespace();
        let maximized = match parts.next()? {
            "maximized" => true,
            "windowed" => false,
            _ => return None,
        };
        let mut number = || parts.next()?.parse::<f32>().ok().filter(|n| n.is_finite());
        let saved = Self {
            maximized,
            x: number()?,
            y: number()?,
            width: number()?,
            height: number()?,
        };
        (saved.width > 0. && saved.height > 0.).then_some(saved)
    }

    fn rect(&self) -> Bounds<Pixels> {
        Bounds::new(
            point(px(self.x), px(self.y)),
            size(
                px(self.width.max(MIN_SIZE.0)),
                px(self.height.max(MIN_SIZE.1)),
            ),
        )
    }
}

/// Whether some display covers enough of `rect` to see and drag the window.
fn visible_on(rect: Bounds<Pixels>, displays: &[Bounds<Pixels>]) -> bool {
    displays.iter().any(|display| {
        let left = f32::from(rect.origin.x).max(f32::from(display.origin.x));
        let top = f32::from(rect.origin.y).max(f32::from(display.origin.y));
        let right = f32::from(rect.origin.x + rect.size.width)
            .min(f32::from(display.origin.x + display.size.width));
        let bottom = f32::from(rect.origin.y + rect.size.height)
            .min(f32::from(display.origin.y + display.size.height));
        right - left >= MIN_VISIBLE.0 && bottom - top >= MIN_VISIBLE.1
    })
}

/// What to open the window with, given what was saved and the displays now
/// attached. `fallback` is the centred default.
fn choose(
    saved: Option<Saved>,
    displays: &[Bounds<Pixels>],
    fallback: Bounds<Pixels>,
) -> WindowBounds {
    let Some(saved) = saved else {
        return WindowBounds::Windowed(fallback);
    };
    let rect = if visible_on(saved.rect(), displays) {
        saved.rect()
    } else {
        fallback
    };
    if saved.maximized {
        WindowBounds::Maximized(rect)
    } else {
        WindowBounds::Windowed(rect)
    }
}

fn state_path() -> Option<PathBuf> {
    crate::diagnostics::client_dir().map(|dir| dir.join(STATE_FILE))
}

/// The bounds to open the main window with.
pub fn initial_bounds(cx: &App) -> WindowBounds {
    let fallback = Bounds::centered(None, size(px(DEFAULT_SIZE.0), px(DEFAULT_SIZE.1)), cx);
    let saved = state_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| Saved::decode(&text));
    let displays: Vec<Bounds<Pixels>> = cx
        .displays()
        .iter()
        .map(|display| display.bounds())
        .collect();
    let chosen = choose(saved, &displays, fallback);
    tracing::debug!(?saved, ?displays, ?chosen, "window bounds at start");
    chosen
}

/// Save the window's bounds whenever it is moved, resized, maximised or
/// restored, once the changes stop.
pub fn track<V: 'static>(window: AnyWindowHandle, view: Entity<V>, cx: &mut App) {
    let pending: Rc<RefCell<Option<Task<()>>>> = Rc::default();
    let _ = window.update(cx, |_, window, cx| {
        view.update(cx, |_, cx| {
            cx.observe_window_bounds(window, move |_, window, cx| {
                let saved = Saved::from_bounds(window.window_bounds());
                let executor = cx.background_executor().clone();
                let task = cx.background_executor().spawn(async move {
                    // Replaced, and so cancelled, by the next change within the
                    // delay.
                    executor.timer(SAVE_DELAY).await;
                    if let Some(path) = state_path() {
                        if let Err(error) = std::fs::write(&path, saved.encode()) {
                            tracing::debug!(%error, "could not save the window position");
                        }
                    }
                });
                *pending.borrow_mut() = Some(task);
            })
            .detach();
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    #[test]
    fn saved_state_round_trips() {
        let saved = Saved {
            maximized: true,
            x: -1920.,
            y: 40.5,
            width: 1600.,
            height: 900.,
        };
        assert_eq!(Saved::decode(&saved.encode()), Some(saved));
        assert_eq!(Saved::decode("windowed 1 2 nan 4"), None);
        assert_eq!(Saved::decode("sideways 1 2 3 4"), None);
        assert_eq!(Saved::decode("windowed 1 2 0 4"), None);
        assert_eq!(Saved::decode(""), None);
    }

    #[test]
    fn a_position_off_every_display_falls_back() {
        let fallback = rect(320., 140., 1280., 800.);
        let displays = [rect(0., 0., 1920., 1080.)];
        // Last seen on a second monitor to the left, now unplugged.
        let unplugged = Saved::decode("windowed -1800 100 1200 700");
        assert_eq!(
            choose(unplugged, &displays, fallback),
            WindowBounds::Windowed(fallback)
        );
        // On the remaining display: kept.
        let kept = Saved::decode("windowed 100 100 1200 700");
        assert_eq!(
            choose(kept, &displays, fallback),
            WindowBounds::Windowed(rect(100., 100., 1200., 700.))
        );
        // Barely a sliver showing is not enough to grab.
        let sliver = Saved::decode("windowed 1880 100 1200 700");
        assert_eq!(
            choose(sliver, &displays, fallback),
            WindowBounds::Windowed(fallback)
        );
    }

    #[test]
    fn maximized_is_kept_and_tiny_sizes_grow() {
        let fallback = rect(0., 0., 1280., 800.);
        let displays = [rect(0., 0., 2560., 1440.)];
        let saved = Saved::decode("maximized 10 10 300 200");
        assert_eq!(
            choose(saved, &displays, fallback),
            WindowBounds::Maximized(rect(10., 10., MIN_SIZE.0, MIN_SIZE.1))
        );
        assert_eq!(
            choose(None, &displays, fallback),
            WindowBounds::Windowed(fallback)
        );
    }
}
