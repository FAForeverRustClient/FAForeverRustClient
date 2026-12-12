// Added for the FAForever native client: an interface zoom on top of the
// display's scale factor, like zooming a web page. Not part of upstream GPUI.

use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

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

/// Re-read the zoom in an open window: it lays itself out again at once.
/// `hwnd` is the window's raw handle. Call on the thread that owns it.
pub fn apply_interface_zoom(hwnd: isize) {
    unsafe {
        SendMessageW(
            HWND(hwnd as *mut _),
            WM_GPUI_INTERFACE_ZOOM_CHANGED,
            Some(WPARAM(0)),
            Some(LPARAM(0)),
        );
    }
}
