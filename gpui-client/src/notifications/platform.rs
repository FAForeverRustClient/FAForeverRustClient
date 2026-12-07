//! Windows API integration for notifications: taskbar flashing
//! (`FlashWindowEx`), monitor enumeration (`EnumDisplayMonitors` +
//! `GetMonitorInfoW`), non-activating desktop popup window positioning, and
//! Windows Action Center balloon fallback (`Shell_NotifyIconW` `NIF_INFO`).
//!
//! Uses only the `windows` crate already depended on by `faf-gpui`. Non-Windows
//! platforms fall back to safe no-ops.

use gpui_kit::Window;

use crate::i18n::t_args;

/// One attached display, matching `NotificationDisplay` plus its work-area
/// geometry for desktop popup placement.
#[derive(Debug, Clone, PartialEq)]
pub struct NotificationDisplay {
    pub name: String,
    pub primary: bool,
    pub work_origin: (i32, i32),
    pub work_size: (u32, u32),
    pub scale: f64,
}

/// Human-readable display label: turns Windows `\\.\DISPLAY2` into
/// `Display 2` (translated), leaving any other shape untouched.
pub fn display_label(name: &str) -> String {
    let upper = name.to_ascii_uppercase();
    if let Some(pos) = upper.rfind("DISPLAY") {
        let digits = &name[pos + "DISPLAY".len()..];
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            return t_args(
                "settings.notifications.displayNumber",
                &[("number", digits)],
            );
        }
    }
    name.to_string()
}

/// Flash the main window's taskbar entry until the window comes to the front.
pub fn flash_taskbar(window: &Window) {
    #[cfg(windows)]
    imp::flash_taskbar(window);
    #[cfg(not(windows))]
    let _ = window;
}

/// Enumerate attached displays with their names, primary flag, work areas
/// (excluding taskbars), and DPI scale factors.
pub fn enumerate_displays() -> Vec<NotificationDisplay> {
    #[cfg(windows)]
    {
        imp::enumerate_displays()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// The native handle of a window, for [`place_popup_window`].
pub fn native_handle(window: &Window) -> Option<isize> {
    #[cfg(windows)]
    return imp::native_handle(window);
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

/// Mark a GPUI desktop popup window as non-activating (`WS_EX_NOACTIVATE`),
/// topmost, and off the taskbar, and place it at exact physical coordinates
/// without stealing focus.
///
/// Call it outside any GPUI update: `SetWindowPos` delivers the window's move
/// and resize messages at once, and GPUI handles those by borrowing the
/// application, which an update already holds.
pub fn place_popup_window(hwnd: isize, x: i32, y: i32, width: u32, height: u32) {
    #[cfg(windows)]
    imp::place_popup_window(hwnd, x, y, width, height);
    #[cfg(not(windows))]
    let _ = (hwnd, x, y, width, height);
}

/// Send an OS-level notification (used when `DesktopNotificationStyle::System`
/// is chosen or when the custom popup window cannot be shown).
/// Shown from the client's tray icon (`tray.rs`), so no second icon appears.
/// Returns `true` if the OS accepted the request.
pub fn send_system_notification(title: &str, body: &str) -> bool {
    crate::tray::show_balloon(title, body)
}

#[cfg(windows)]
mod imp {
    use gpui_kit::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWM_WINDOW_CORNER_PREFERENCE,
    };
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
    };
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::WindowsAndMessaging::{
        FlashWindowEx, GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, FLASHWINFO, FLASHW_ALL,
        FLASHW_TIMERNOFG, GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST, MONITORINFOF_PRIMARY,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_SHOWWINDOW, WS_BORDER, WS_CAPTION, WS_DLGFRAME,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_THICKFRAME,
    };

    use super::NotificationDisplay;

    fn hwnd_of(window: &Window) -> Option<HWND> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return None;
        };
        Some(HWND(win32.hwnd.get() as _))
    }

    pub fn flash_taskbar(window: &Window) {
        let Some(hwnd) = hwnd_of(window) else {
            return;
        };
        let info = FLASHWINFO {
            cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
            hwnd,
            dwFlags: FLASHW_ALL | FLASHW_TIMERNOFG,
            uCount: 0,
            dwTimeout: 0,
        };
        // Safety: `hwnd` belongs to a live window of this process and `info`
        // is fully initialised.
        unsafe {
            let _ = FlashWindowEx(&info);
        }
    }

    pub fn native_handle(window: &Window) -> Option<isize> {
        hwnd_of(window).map(|hwnd| hwnd.0 as isize)
    }

    pub fn place_popup_window(hwnd: isize, x: i32, y: i32, width: u32, height: u32) {
        let hwnd = HWND(hwnd as _);
        // Safety: updates extended styles and physical placement of our own
        // live popup HWND without activating it.
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let desired = ex
                | (WS_EX_NOACTIVATE.0 as isize)
                | (WS_EX_TOOLWINDOW.0 as isize)
                | (WS_EX_TOPMOST.0 as isize);
            if desired != ex {
                let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, desired);
            }
            // GPUI creates its pop-up windows with style 0, which Windows reads
            // as an overlapped window with a caption and a thin border. GPUI
            // keeps the caption's top edge when it hides the title bar, so a
            // light line ran along the popup's top and a border shadow down its
            // sides. A plain WS_POPUP has no frame at all; SWP_FRAMECHANGED
            // below makes Windows measure the window again.
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let frame = (WS_CAPTION.0 | WS_BORDER.0 | WS_DLGFRAME.0 | WS_THICKFRAME.0) as isize;
            let plain = (style & !frame) | WS_POPUP.0 as isize;
            if plain != style {
                let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, plain);
            }
            // Windows 11 frames every top-level window with a rounded
            // one-pixel border, which outlines the whole transparent popup
            // around its cards. Turn the frame off; the cards draw their own.
            // Windows 10 knows neither attribute and leaves the window as is.
            let no_border = DWMWA_COLOR_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                (&raw const no_border).cast(),
                std::mem::size_of_val(&no_border) as u32,
            );
            let square: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_DONOTROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const square).cast(),
                std::mem::size_of_val(&square) as u32,
            );
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                width as i32,
                height as i32,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            );
        }
    }

    pub fn enumerate_displays() -> Vec<NotificationDisplay> {
        unsafe extern "system" fn callback(
            monitor: HMONITOR,
            _hdc: HDC,
            _rect: *mut RECT,
            lparam: LPARAM,
        ) -> BOOL {
            let list = &mut *(lparam.0 as *mut Vec<NotificationDisplay>);
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(monitor, &mut info.monitorInfo).as_bool() {
                let end = info
                    .szDevice
                    .iter()
                    .position(|&u| u == 0)
                    .unwrap_or(info.szDevice.len());
                let name = String::from_utf16_lossy(&info.szDevice[..end]);
                let work = info.monitorInfo.rcWork;
                let width = work.right.saturating_sub(work.left).max(1) as u32;
                let height = work.bottom.saturating_sub(work.top).max(1) as u32;
                let mut dpi_x: u32 = 96;
                let mut dpi_y: u32 = 96;
                let scale = if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y)
                    .is_ok()
                    && dpi_x > 0
                {
                    f64::from(dpi_x) / 96.0
                } else {
                    1.0
                };
                list.push(NotificationDisplay {
                    name,
                    primary: (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0,
                    work_origin: (work.left, work.top),
                    work_size: (width, height),
                    scale,
                });
            }
            BOOL(1)
        }

        let mut displays = Vec::new();
        // Safety: `displays` outlives the synchronous `EnumDisplayMonitors` call.
        unsafe {
            let _ = EnumDisplayMonitors(
                None,
                None,
                Some(callback),
                LPARAM(&mut displays as *mut Vec<NotificationDisplay> as isize),
            );
        }
        displays
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n;

    #[test]
    fn formats_windows_display_names() {
        let _guard = i18n::lock_language();
        i18n::set_language("en");
        assert_eq!(display_label(r"\\.\DISPLAY2"), "Display 2");
        assert_eq!(display_label("DP-1"), "DP-1");
    }
}
