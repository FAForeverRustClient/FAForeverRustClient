//! The tray icon and its menu, as the Tauri shell has them
//! (`src-tauri/src/tray.rs`): restore the window, terminate a stuck or
//! running game without closing the client, or quit. A left click restores
//! the window.
//!
//! Windows only for now, on the Windows API through the `windows` crate GPUI
//! already uses: `tray-icon` would bring GTK for Linux, which GPUI does not
//! run. The other platforms start without a tray.
//!
//! The labels are English, as the Tauri tray's are: the catalogues have no
//! tray texts.

use gpui_kit::*;

use crate::core::Core;

#[cfg(windows)]
mod imp {
    use std::sync::OnceLock;

    use faf_domain::state::LobbyCommand;
    use gpui_kit::*;
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD,
        NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        GetCursorPos, PostMessageW, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow,
        TrackPopupMenu, HICON, HMENU, LR_DEFAULTCOLOR, MF_SEPARATOR, MF_STRING, TPM_RETURNCMD,
        TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WM_APP, WM_CONTEXTMENU, WM_LBUTTONUP, WM_NULL,
        WM_RBUTTONUP, WNDCLASSW, WS_OVERLAPPED,
    };

    use crate::core::Core;

    const TOOLTIP: &str = "FAForever Rust Client";
    const TOOLTIP_WAITING: &str = "FAForever Rust Client: closes when your game ends";
    const ICON_PNG: &[u8] = include_bytes!("../../src-tauri/icons/32x32.png");
    /// The message the shell sends the hidden window for clicks on the icon.
    const TRAY_MESSAGE: u32 = WM_APP + 1;
    const ICON_ID: u32 = 1;
    const MENU_OPEN: usize = 1;
    const MENU_TERMINATE: usize = 2;
    const MENU_QUIT: usize = 3;

    /// What the tray asks the client to do.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Request {
        Open,
        TerminateGame,
        Quit,
    }

    fn request_for(command: usize) -> Option<Request> {
        match command {
            MENU_OPEN => Some(Request::Open),
            MENU_TERMINATE => Some(Request::TerminateGame),
            MENU_QUIT => Some(Request::Quit),
            _ => None,
        }
    }

    /// Where the window procedure sends requests; the application's task
    /// acts on them.
    static REQUESTS: OnceLock<tokio::sync::mpsc::UnboundedSender<Request>> = OnceLock::new();
    /// The hidden window and the icon, for adding the icon again after
    /// Explorer restarts and for removing it at quit.
    static ICON: OnceLock<(isize, isize)> = OnceLock::new();
    static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();

    fn send(request: Request) {
        if let Some(sender) = REQUESTS.get() {
            let _ = sender.send(request);
        }
    }

    /// The tray icon's data for `hwnd` and `icon`.
    fn icon_data(hwnd: HWND, icon: HICON) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: ICON_ID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TRAY_MESSAGE,
            hIcon: icon,
            ..Default::default()
        };
        for (slot, unit) in data.szTip.iter_mut().zip(TOOLTIP.encode_utf16()) {
            *slot = unit;
        }
        data
    }

    fn add_icon() -> bool {
        let Some(&(hwnd, icon)) = ICON.get() else {
            return false;
        };
        let data = icon_data(HWND(hwnd as _), HICON(icon as _));
        // Safety: `data` is a fully initialised NOTIFYICONDATAW whose window
        // and icon handles live for the process.
        unsafe { Shell_NotifyIconW(NIM_ADD, &data).as_bool() }
    }

    /// Say in the tooltip whether the client closes when the game ends.
    pub fn set_waiting(waiting: bool) {
        let Some(&(hwnd, icon)) = ICON.get() else {
            return;
        };
        let mut data = icon_data(HWND(hwnd as _), HICON(icon as _));
        data.uFlags = NIF_TIP;
        data.szTip = [0; 128];
        let tip = if waiting { TOOLTIP_WAITING } else { TOOLTIP };
        for (slot, unit) in data.szTip.iter_mut().take(127).zip(tip.encode_utf16()) {
            *slot = unit;
        }
        // Safety: as in `add_icon`.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    /// Show a system notification from the tray icon. `false` without one.
    pub fn show_balloon(title: &str, body: &str) -> bool {
        let Some(&(hwnd, icon)) = ICON.get() else {
            return false;
        };
        let mut data = icon_data(HWND(hwnd as _), HICON(icon as _));
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_INFO;
        let last = data.szInfoTitle.len() - 1;
        for (slot, unit) in data.szInfoTitle[..last]
            .iter_mut()
            .zip(title.encode_utf16())
        {
            *slot = unit;
        }
        let last = data.szInfo.len() - 1;
        for (slot, unit) in data.szInfo[..last].iter_mut().zip(body.encode_utf16()) {
            *slot = unit;
        }
        // Safety: as in `add_icon`.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data).as_bool() }
    }

    fn remove_icon() {
        let Some(&(hwnd, icon)) = ICON.get() else {
            return;
        };
        let data = icon_data(HWND(hwnd as _), HICON(icon as _));
        // Safety: as in `add_icon`.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &data);
        }
    }

    /// Show the menu at the cursor and return the chosen entry.
    fn show_menu(hwnd: HWND) -> Option<Request> {
        // Safety: plain Win32 calls on a menu created and used here, owned
        // by the hidden window of this thread.
        unsafe {
            let menu: HMENU = CreatePopupMenu().ok()?;
            let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN, w!("Open client"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, MENU_TERMINATE, w!("Terminate game"));
            let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, w!("Quit"));
            let mut cursor = POINT::default();
            let _ = GetCursorPos(&mut cursor);
            // Without this the menu does not close when clicking elsewhere.
            let _ = SetForegroundWindow(hwnd);
            let chosen = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                cursor.x,
                cursor.y,
                None,
                hwnd,
                None,
            );
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyMenu(menu);
            request_for(chosen.0 as usize)
        }
    }

    extern "system" fn window_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if message == TRAY_MESSAGE {
            match (lparam.0 & 0xffff) as u32 {
                WM_LBUTTONUP => send(Request::Open),
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    if let Some(request) = show_menu(hwnd) {
                        send(request);
                    }
                }
                _ => {}
            }
            return LRESULT(0);
        }
        if TASKBAR_CREATED
            .get()
            .is_some_and(|&id| id != 0 && id == message)
        {
            // Explorer restarted and lost every tray icon.
            add_icon();
            return LRESULT(0);
        }
        // Safety: the default handling for every other message.
        unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
    }

    /// The hidden window the shell sends tray messages to, and the icon.
    fn create_icon() -> Option<(HWND, HICON)> {
        // Safety: registers a window class with a static procedure and
        // creates one never-shown window of it on this (the main) thread,
        // whose message loop GPUI runs; builds an icon from PNG bytes.
        unsafe {
            let instance = GetModuleHandleW(None).ok()?;
            let class = w!("FafGpuiTrayWindow");
            let window_class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassW(&window_class);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                w!("FAForever tray"),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )
            .ok()?;
            let _ = TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
            let icon =
                CreateIconFromResourceEx(ICON_PNG, true, 0x0003_0000, 32, 32, LR_DEFAULTCOLOR)
                    .ok()?;
            Some((hwnd, icon))
        }
    }

    pub fn install(core: Entity<Core>, cx: &mut App) {
        let Some((hwnd, icon)) = create_icon() else {
            tracing::warn!("no tray icon: the window or icon could not be created");
            return;
        };
        let _ = ICON.set((hwnd.0 as isize, icon.0 as isize));
        let (sender, mut requests) = tokio::sync::mpsc::unbounded_channel();
        let _ = REQUESTS.set(sender);
        if !add_icon() {
            tracing::warn!("no tray icon: the shell refused it");
            return;
        }
        tracing::info!("tray icon added");
        cx.on_app_quit(|_| async { remove_icon() }).detach();
        cx.spawn(async move |cx| {
            while let Some(request) = requests.recv().await {
                cx.update(|cx| match request {
                    Request::Open => crate::instance::raise_windows(cx),
                    Request::TerminateGame => core.read(cx).dispatch(LobbyCommand::TerminateGame),
                    Request::Quit => {
                        crate::exit::request_close(&core, crate::exit::Origin::Tray, cx)
                    }
                });
            }
        })
        .detach();
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
        use std::prelude::rust_2021::test;

        #[test]
        fn menu_entries_map_to_requests() {
            assert_eq!(request_for(MENU_OPEN), Some(Request::Open));
            assert_eq!(request_for(MENU_TERMINATE), Some(Request::TerminateGame));
            assert_eq!(request_for(MENU_QUIT), Some(Request::Quit));
            // Dismissing the menu returns 0.
            assert_eq!(request_for(0), None);
        }

        #[test]
        fn the_tooltip_fits() {
            let data = icon_data(HWND::default(), HICON::default());
            let tip: String = String::from_utf16_lossy(&data.szTip);
            assert!(tip.starts_with(TOOLTIP));
        }
    }
}

/// Show the tray icon. Without one (another platform, or the system refused),
/// the client runs as before.
pub fn install(core: Entity<Core>, cx: &mut App) {
    #[cfg(windows)]
    imp::install(core, cx);
    #[cfg(not(windows))]
    let _ = (core, cx);
}

/// Show a system notification from the tray icon (Settings, Notifications,
/// desktop style "System"). `false` when there is no tray icon.
pub fn show_balloon(title: &str, body: &str) -> bool {
    #[cfg(windows)]
    return imp::show_balloon(title, body);
    #[cfg(not(windows))]
    {
        let _ = (title, body);
        false
    }
}

/// Say in the tray's tooltip whether the client closes when the game ends.
pub fn set_waiting(waiting: bool) {
    #[cfg(windows)]
    imp::set_waiting(waiting);
    #[cfg(not(windows))]
    let _ = waiting;
}
