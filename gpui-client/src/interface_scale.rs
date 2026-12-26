//! Settings, Appearance, "Interface scale": the whole window zoomed, as the
//! standard client zooms its web view.
//!
//! The views are laid out in logical pixels, so the zoom goes where those
//! become pixels on screen: GPUI's Windows platform multiplies the display's
//! scale factor by it (`vendor/gpui-pre-windows/src/interface_zoom.rs`).
//! Input, text and layout all follow from that one number, and the window
//! keeps its size on screen; only what is inside it grows. Elsewhere the
//! setting has no effect yet, and Settings says so.

use std::cell::Cell;

use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};

/// Whether the setting zooms the native client on this system.
pub const SUPPORTED: bool = cfg!(windows);

/// The zoom a setting of `percent` gives.
// Only the Windows platform takes a zoom yet.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn zoom_of(percent: u16) -> f32 {
    f32::from(percent.clamp(50, 300)) / 100.
}

fn ui_scale(core: &Entity<Core>, cx: &App) -> u16 {
    core.read(cx)
        .read(|state| state.settings.appearance.ui_scale)
}

/// Before the first window opens, so it opens at the zoom already.
pub fn init(core: &Entity<Core>, cx: &App) {
    set(ui_scale(core, cx));
}

/// Follow the setting in the main window from now on.
pub fn follow(core: &Entity<Core>, window: AnyWindowHandle, cx: &mut App) {
    let applied = Cell::new(ui_scale(core, cx));
    // The settings may have loaded between `init` and the window opening.
    apply(window, cx);
    cx.subscribe(core, move |core, event: &StateChanged, cx| {
        if !event.touches(Slice::Settings) {
            return;
        }
        let percent = ui_scale(&core, cx);
        if applied.replace(percent) != percent {
            set(percent);
            apply(window, cx);
        }
    })
    .detach();
}

#[cfg(windows)]
fn set(percent: u16) {
    gpui_windows::set_interface_zoom(zoom_of(percent));
}

#[cfg(not(windows))]
fn set(_: u16) {}

#[cfg(windows)]
fn apply(window: AnyWindowHandle, cx: &mut App) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let _ = window.update(cx, |_, window, _| {
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return;
        };
        if let RawWindowHandle::Win32(win32) = handle.as_raw() {
            gpui_windows::apply_interface_zoom(win32.hwnd.get());
        }
    });
}

#[cfg(not(windows))]
fn apply(_: AnyWindowHandle, _: &mut App) {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::rust_2021::test;

    #[test]
    fn the_settings_percentages_become_zooms() {
        assert_eq!(zoom_of(100), 1.);
        assert_eq!(zoom_of(125), 1.25);
        assert_eq!(zoom_of(175), 1.75);
        assert_eq!(zoom_of(0), 0.5);
    }
}
