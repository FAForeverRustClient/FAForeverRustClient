// Added for the FAForever native client: an interface zoom on top of the
// display's scale factor, like zooming a web page. Not part of upstream GPUI.

use std::sync::atomic::{AtomicU32, Ordering};

use gpui_util::ResultExt;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::WM_GPUI_INTERFACE_ZOOM_CHANGED;

/// The zoom as `f32` bits; 1.0 until the client sets one.
static ZOOM: AtomicU32 = AtomicU32::new(0x3f80_0000);

/// The interface zoom every window multiplies its display scale by.
pub(crate) fn zoom() -> f32 {
    f32::from_bits(ZOOM.load(Ordering::Relaxed))
}

/// Set the interface zoom (1.0 is none). Windows opened afterwards use it;
/// pass an open window's handle to [`apply_interface_zoom`] to redraw it.
pub fn set_interface_zoom(zoom: f32) {
    let zoom = if zoom.is_finite() {
        zoom.clamp(0.5, 3.0)
    } else {
        1.0
    };
    ZOOM.store(zoom.to_bits(), Ordering::Relaxed);
}

/// Queue a layout update at the latest zoom for an open window.
/// `hwnd` is the window's raw handle. Call on the thread that owns it.
pub fn apply_interface_zoom(hwnd: isize) {
    // The caller is inside a GPUI window update. A synchronous resize would re-enter
    // GPUI while the app is borrowed, leaving its viewport and drawing scale
    // stale even though Windows has already rescaled mouse coordinates.
    unsafe {
        PostMessageW(
            Some(HWND(hwnd as *mut _)),
            WM_GPUI_INTERFACE_ZOOM_CHANGED,
            WPARAM(0),
            LPARAM(0),
        )
        .log_err();
    }
}
