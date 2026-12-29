//! Where the main window was, how big, and whether it was maximised, restored
//! on the next start, as the Tauri shell does with `tauri-plugin-window-state`
//! (size, position and maximised; not visibility or fullscreen).
//!
//! A saved position is used only while some attached display still covers
//! enough of it to grab the window; otherwise the window opens centred on the
//! primary display. A display that was unplugged costs the position and
//! nothing else, rather than opening the window where nobody can see it.
//!
//! Beside the classic client (the shared Windows installer) the window opens
//! where that one was last, if it ran more recently: switching clients does
//! not move the window.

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

/// The classic client's window as `tauri-plugin-window-state` saves it: the
/// outer position and the inner size, in screen pixels.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq)]
struct ClassicWindow {
    maximized: bool,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl ClassicWindow {
    fn decode(text: &str) -> Option<Self> {
        let state: serde_json::Value = serde_json::from_str(text).ok()?;
        let window = state.get("main")?;
        let maximized = window.get("maximized")?.as_bool()?;
        // Maximising moves `x` and `y` to the display's corner; the place
        // to go back to is kept beside them.
        let (x, y) = if maximized {
            ("prev_x", "prev_y")
        } else {
            ("x", "y")
        };
        let place = |name: &str| i32::try_from(window.get(name)?.as_i64()?).ok();
        let length = |name: &str| u32::try_from(window.get(name)?.as_u64()?).ok();
        let window = Self {
            maximized,
            x: place(x)?,
            y: place(y)?,
            width: length("width")?,
            height: length("height")?,
        };
        (window.width > 0 && window.height > 0).then_some(window)
    }

    /// In GPUI's units: the inner size, and a position it puts half the
    /// frame's width and height outside of, all divided by the display scale.
    fn to_saved(self, scale: f32, frame: (i32, i32)) -> Saved {
        Saved {
            maximized: self.maximized,
            x: (self.x + frame.0 / 2) as f32 / scale,
            y: (self.y + frame.1 / 2) as f32 / scale,
            width: self.width as f32 / scale,
            height: self.height as f32 / scale,
        }
    }
}

/// The classic client's window, when that client was used after `native` was
/// written: the first start after an update that replaced it.
#[cfg(windows)]
fn classic_window(native: Option<&std::path::Path>) -> Option<Saved> {
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::HiDpi::{
        AdjustWindowRectExForDpi, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
    };
    use windows::Win32::UI::WindowsAndMessaging::{WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW};

    // A development build runs beside an installed client and keeps to itself.
    if cfg!(debug_assertions) {
        return None;
    }
    let path = dirs::config_dir()?
        .join(crate::diagnostics::APP_IDENTIFIER)
        .join(".window-state.json");
    let written = |path: &std::path::Path| std::fs::metadata(path).and_then(|file| file.modified());
    let classic = written(&path).ok()?;
    if native
        .and_then(|path| written(path).ok())
        .is_some_and(|native| native >= classic)
    {
        return None;
    }
    let window = ClassicWindow::decode(&std::fs::read_to_string(&path).ok()?)?;
    let center = POINT {
        x: window.x.saturating_add_unsigned(window.width / 2),
        y: window.y.saturating_add_unsigned(window.height / 2),
    };
    let (mut dpi, mut dpi_y) = (0, 0);
    let mut frame = RECT::default();
    // SAFETY: plain queries; every pointer is to a local that outlives them.
    unsafe {
        let monitor = MonitorFromPoint(center, MONITOR_DEFAULTTONEAREST);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y).ok()?;
        AdjustWindowRectExForDpi(
            &mut frame,
            WS_OVERLAPPEDWINDOW,
            false,
            WINDOW_EX_STYLE::default(),
            dpi,
        )
        .ok()?;
    }
    let frame = (frame.right - frame.left, frame.bottom - frame.top);
    Some(window.to_saved(dpi as f32 / 96., frame))
}

#[cfg(not(windows))]
fn classic_window(_native: Option<&std::path::Path>) -> Option<Saved> {
    None
}

fn state_path() -> Option<PathBuf> {
    crate::diagnostics::client_dir().map(|dir| dir.join(STATE_FILE))
}

/// The bounds to open the main window with.
pub fn initial_bounds(cx: &App) -> WindowBounds {
    let fallback = Bounds::centered(None, size(px(DEFAULT_SIZE.0), px(DEFAULT_SIZE.1)), cx);
    let path = state_path();
    let saved = classic_window(path.as_deref()).or_else(|| {
        let text = std::fs::read_to_string(path?).ok()?;
        Saved::decode(&text)
    });
    let displays: Vec<Bounds<Pixels>> = cx
        .displays()
        .iter()
        .map(|display| display.bounds())
        .collect();
    let chosen = choose(saved, &displays, fallback);
    tracing::debug!(?saved, ?displays, ?chosen, "window bounds at start");
    chosen
}

/// The display `bounds` are on. GPUI opens a window on the primary display
/// unless told otherwise, and centres one whose bounds are on another.
pub fn display_of(bounds: WindowBounds, cx: &App) -> Option<DisplayId> {
    let center = bounds.get_bounds().center();
    cx.displays()
        .iter()
        .find(|display| display.bounds().contains(&center))
        .map(|display| display.id())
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
    fn the_classic_clients_window_is_read() {
        let text = |maximized: bool| {
            format!(
                r#"{{"main":{{"width":1868,"height":1264,"x":178,"y":47,"prev_x":200,
                "prev_y":60,"maximized":{maximized},"visible":true}}}}"#
            )
        };
        let window = ClassicWindow::decode(&text(false)).expect("a window");
        // At 150 %, with a frame 22 pixels wide and 56 high.
        assert_eq!(
            window.to_saved(1.5, (22, 56)),
            Saved {
                maximized: false,
                x: 126.,
                y: 50.,
                width: 1868. / 1.5,
                height: 1264. / 1.5,
            }
        );
        // Maximised: the place it goes back to, not the display's corner.
        let window = ClassicWindow::decode(&text(true)).expect("a window");
        assert_eq!((window.maximized, window.x, window.y), (true, 200, 60));

        assert_eq!(ClassicWindow::decode("{}"), None);
        assert_eq!(ClassicWindow::decode("not json"), None);
        assert_eq!(
            ClassicWindow::decode(&text(false).replace("1868", "0")),
            None
        );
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
