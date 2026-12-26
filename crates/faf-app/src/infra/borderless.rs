//! Forged Alliance in a borderless window that covers its monitor (#445).
//!
//! The game knows two modes: exclusive fullscreen, which alt-tabs badly, and
//! a window with a title bar and a frame. Players have long run a third-party
//! script between the two that takes the frame off the game's window and
//! stretches it over the screen, which is all a "borderless windowed" mode is.
//! This is that script, run by the client for the game it launched, so a new
//! player does not have to go and find one.
//!
//! It works on the window the game already has: Forged Alliance has to be set
//! to windowed in its own options. Exclusive fullscreen has no frame to take
//! off and is left alone, and so is a window that already is borderless and
//! fills its monitor.
//!
//! Only a window this helper took the frame off is ever maximized again, and
//! never one that is minimized, nor while another program is in front (#853).
//! A fullscreen game minimizes itself when it loses focus; the helper used to
//! find it frameless and smaller than the screen and maximize it, which
//! brought it back over whatever the player had switched to, within a second,
//! every time. Matchmaker games that ended right after the game logged
//! "Minimized" (#843) look like the same thing.
//!
//! The window is maximized once its frame is off, never stretched with
//! `SetWindowPos`. Forged Alliance lays its interface out again when it is
//! maximized, but not when another program resizes it: stretched, the 3D view
//! filled the screen while the interface stayed in the corner, at the size the
//! window had before (issue 847). Without a frame, a maximized window covers
//! its whole monitor, taskbar included.
//!
//! Over all screens (a second switch in Settings, Game), the maximized window is
//! then moved and sized to the area the screens share. It has to be maximized
//! first: a window that is stays so when it is resized, and the game lays its
//! interface out again for the new size, where it ignores the same resize of a
//! window that is not. After that it stops counting as maximized, because
//! Windows shows a maximized window that covers its monitor on that monitor
//! only. Screens of different heights leave a strip of the desktop free rather
//! than hide a part of the interface where no screen is, and the taskbar is
//! told to stay behind the game.
//!
//! The game builds its window more than once (the lobby, then the match, then
//! the score screen), and each time puts the frame back, so the window is
//! checked every second for as long as the game runs rather than once.
//!
//! A launch command (Settings, Game) puts a program of the player's own
//! between the client and the game, such as the wrapper.exe of a lobby
//! modification (#656). The process the client started is then that program
//! and the game's window belongs to a child of it, so the window is looked for
//! in the processes below it that run the game's own executable, and never in
//! that program itself, whose console window is not the game's.
//!
//! Windows only. On Linux the game is a Wine process whose windows belong to
//! the Wine server, and the window manager there has its own answer.

use std::path::Path;

/// Keep the main window of the game borderless for as long as the process
/// `pid` runs. Returns at once: the work happens on a thread of its own that
/// ends with the game.
///
/// `through` is `None` when `pid` is the game itself, and the game's executable
/// when `pid` is a launch command that runs it: the game is then the process
/// below `pid` started from that executable.
///
/// `all_screens` spreads the window over every monitor instead of the one it
/// is on, where their arrangement allows it.
pub fn start(pid: u32, through: Option<&Path>, all_screens: bool) {
    #[cfg(windows)]
    {
        let game_file = through.map(|game| {
            game.file_name()
                .map(|name| name.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        });
        let spawned = std::thread::Builder::new()
            .name("fa-borderless".into())
            .spawn(move || system::keep_borderless(pid, game_file.as_deref(), all_screens));
        if let Err(error) = spawned {
            tracing::warn!(%error, "could not start the borderless window helper");
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (through, all_screens);
        tracing::info!(pid, "a borderless game window is only applied on Windows");
    }
}

/// Look up only this launcher's live game or a matching child of its wrapper.
/// Merely announcing a notification never activates the window.
pub fn game_attention(
    pid: u32,
    executable: &Path,
    focus: bool,
    flash: bool,
) -> Result<bool, String> {
    #[cfg(windows)]
    {
        system::game_attention(pid, executable, focus, flash)
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, executable, focus, flash);
        Err("Game window activation is unavailable on this platform".into())
    }
}

#[cfg(windows)]
mod system {
    use crate::infra::process_list::all as all_processes;
    use crate::infra::windows_process::Process;

    type Handle = isize;
    type Hwnd = isize;

    #[repr(C)]
    #[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct MonitorInfo {
        size: u32,
        monitor: Rect,
        work: Rect,
        flags: u32,
    }

    /// From `winuser.h`.
    const GWL_STYLE: i32 = -16;
    const GW_OWNER: u32 = 4;
    const WS_CAPTION: isize = 0x00C0_0000;
    const WS_THICKFRAME: isize = 0x0004_0000;
    const WS_MINIMIZEBOX: isize = 0x0002_0000;
    const WS_MAXIMIZEBOX: isize = 0x0001_0000;
    const WS_MAXIMIZE: isize = 0x0100_0000;
    const WS_SYSMENU: isize = 0x0008_0000;
    const FRAME: isize = WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_FRAMECHANGED: u32 = 0x0020;
    const SWP_NOOWNERZORDER: u32 = 0x0200;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SW_MAXIMIZE: i32 = 3;
    const SW_RESTORE: i32 = 9;

    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> Hwnd;
        fn SetForegroundWindow(window: Hwnd) -> i32;
        fn ShowWindow(window: Hwnd, command: i32) -> i32;
        fn IsIconic(window: Hwnd) -> i32;
        fn IsZoomed(window: Hwnd) -> i32;
        fn FlashWindowEx(info: *const FlashInfo) -> i32;
        fn EnumWindows(callback: extern "system" fn(Hwnd, isize) -> i32, param: isize) -> i32;
        fn GetWindowThreadProcessId(window: Hwnd, process_id: *mut u32) -> u32;
        fn IsWindowVisible(window: Hwnd) -> i32;
        fn GetWindow(window: Hwnd, command: u32) -> Hwnd;
        fn GetWindowLongPtrW(window: Hwnd, index: i32) -> isize;
        fn SetWindowLongPtrW(window: Hwnd, index: i32, value: isize) -> isize;
        fn GetWindowRect(window: Hwnd, rect: *mut Rect) -> i32;
        fn MonitorFromWindow(window: Hwnd, flags: u32) -> Handle;
        fn GetMonitorInfoW(monitor: Handle, info: *mut MonitorInfo) -> i32;
        fn EnumDisplayMonitors(
            context: Handle,
            clip: *const Rect,
            callback: extern "system" fn(Handle, Handle, *mut Rect, isize) -> i32,
            param: isize,
        ) -> i32;
        fn SetWindowPos(
            window: Hwnd,
            insert_after: Hwnd,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            flags: u32,
        ) -> i32;
    }

    pub(super) fn keep_borderless(pid: u32, game_file: Option<&str>, all_screens: bool) {
        let Ok(game) = Process::open(pid) else {
            tracing::warn!(
                pid,
                "could not open the game process to make its window borderless"
            );
            return;
        };
        // The windows this helper took the frame off. The game builds a new
        // one for the lobby, the match and the score screen, so this grows by
        // a handle or two per game; a handle Windows reuses for another of the
        // game's windows is still the game's.
        let mut unframed: Vec<Hwnd> = Vec::new();
        while game.still_running_after(1_000) {
            // Asked again every time: a launch command starts the game a
            // moment after it starts itself.
            let pids = match game_file {
                None => vec![pid],
                Some(file) => games_below(pid, file),
            };
            if let Some(window) = main_window(&pids) {
                if in_front(&pids)
                    && make_borderless(window, unframed.contains(&window), all_screens)
                {
                    unframed.push(window);
                }
            }
        }
    }

    /// Whether one of the game's processes owns the window in front. Showing a
    /// window maximized also activates it, so nothing is done to the game's
    /// window while the player is looking at something else.
    fn in_front(pids: &[u32]) -> bool {
        // Sound: a null foreground window makes the second call fail and
        // leaves the pid at zero; otherwise a handle Windows just returned and
        // a valid out pointer.
        let mut owner = 0u32;
        unsafe {
            let foreground = GetForegroundWindow();
            if foreground != 0 {
                GetWindowThreadProcessId(foreground, &mut owner);
            }
        }
        owner != 0 && pids.contains(&owner)
    }

    /// The processes below `pid` that run `game_file`. A process keeps the id
    /// of a parent that has exited, and Windows hands that id out again, so a
    /// process below only counts when it is the game.
    fn games_below(pid: u32, game_file: &str) -> Vec<u32> {
        let processes = all_processes();
        let mut below = vec![pid];
        let mut next = 0;
        while next < below.len() {
            let parent = below[next];
            for process in &processes {
                if process.parent == parent && !below.contains(&process.id) {
                    below.push(process.id);
                }
            }
            next += 1;
        }
        processes
            .iter()
            .filter(|process| {
                process.id != pid && process.file == game_file && below.contains(&process.id)
            })
            .map(|process| process.id)
            .collect()
    }

    struct Search<'a> {
        pids: &'a [u32],
        found: Hwnd,
    }

    extern "system" fn visit(window: Hwnd, param: isize) -> i32 {
        // Sound: `param` is the address of the `Search` that `main_window`
        // keeps alive for the whole of the `EnumWindows` call.
        let search = unsafe { &mut *(param as *mut Search<'_>) };
        let mut owner_pid = 0u32;
        // Sound: a window handle Windows just handed us and a valid out pointer.
        unsafe { GetWindowThreadProcessId(window, &mut owner_pid) };
        // The game's own top-level window: visible, and not a dialog it owns.
        let main = search.pids.contains(&owner_pid)
            && unsafe { IsWindowVisible(window) } != 0
            && unsafe { GetWindow(window, GW_OWNER) } == 0;
        if main {
            search.found = window;
            0
        } else {
            1
        }
    }

    #[repr(C)]
    struct FlashInfo {
        size: u32,
        window: Hwnd,
        flags: u32,
        count: u32,
        timeout: u32,
    }

    pub(super) fn game_attention(
        pid: u32,
        executable: &std::path::Path,
        focus: bool,
        flash: bool,
    ) -> Result<bool, String> {
        let game = Process::open(pid).map_err(|_| "The game process has ended")?;
        if !game.still_running_after(0) {
            return Err("The game process has ended".into());
        }
        let file = executable
            .file_name()
            .ok_or("The game executable is unavailable")?
            .to_string_lossy()
            .to_lowercase();
        // A wrapper has a different filename; descendant discovery also works
        // when the launcher process is the game itself.
        let mut pids = games_below(pid, &file);
        if all_processes()
            .iter()
            .any(|p| p.id == pid && p.file == file)
        {
            pids.push(pid);
        }
        // Whether the game is in front is a question about the process, not
        // about one of its windows (#779). Forged Alliance can own more than
        // one visible top-level window (a second monitor's, the lobby's), and
        // `main_window` returns the first in z-order, which need not be the
        // one in front: a lobby the player was looking at then counted as
        // "not focused", and its "game full" popped up over it. The Java
        // client asks the same way (`getFocusedWindowProcessId`).
        let mut foreground_pid = 0u32;
        // SAFETY: a window handle Windows just handed us (or null, for which
        // the call fails and leaves the pid at zero) and a valid out pointer.
        let foreground = unsafe { GetForegroundWindow() };
        if foreground != 0 {
            unsafe { GetWindowThreadProcessId(foreground, &mut foreground_pid) };
        }
        let focused = foreground_pid != 0 && pids.contains(&foreground_pid);
        if !focus && !flash {
            return Ok(focused);
        }
        let window = main_window(&pids).ok_or("The running game's window is unavailable")?;
        // SAFETY: window belongs to the checked live launcher process tree.
        unsafe {
            if focus {
                if IsIconic(window) != 0 {
                    ShowWindow(window, 9);
                }
                if SetForegroundWindow(window) == 0 {
                    return Err("Windows did not allow the game to take focus".into());
                }
            } else if flash && !focused {
                let info = FlashInfo {
                    size: std::mem::size_of::<FlashInfo>() as u32,
                    window,
                    flags: 3 | 12,
                    count: 3,
                    timeout: 0,
                };
                FlashWindowEx(&info);
            }
            Ok(focused)
        }
    }

    fn main_window(pids: &[u32]) -> Option<Hwnd> {
        if pids.is_empty() {
            return None;
        }
        let mut search = Search { pids, found: 0 };
        // Sound: the callback only dereferences `param` during this call.
        unsafe { EnumWindows(visit, &mut search as *mut Search<'_> as isize) };
        (search.found != 0).then_some(search.found)
    }

    /// The smallest window the game starts in.
    const SMALLEST: (i32, i32) = (1024, 768);

    impl Rect {
        fn width(&self) -> i32 {
            self.right - self.left
        }

        fn height(&self) -> i32 {
            self.bottom - self.top
        }

        fn area(&self) -> i64 {
            i64::from(self.width()) * i64::from(self.height())
        }
    }

    /// The area one window can cover on all `screens` with no part of it where
    /// no screen is: the height a row of them shares, the width a stack of
    /// them shares, or all of a grid. `None` for a single screen and for any
    /// other arrangement, which leaves the window on one monitor.
    fn shared_area(screens: &[Rect]) -> Option<Rect> {
        if screens.len() < 2 {
            return None;
        }
        let around = Rect {
            left: screens.iter().map(|s| s.left).min()?,
            top: screens.iter().map(|s| s.top).min()?,
            right: screens.iter().map(|s| s.right).max()?,
            bottom: screens.iter().map(|s| s.bottom).max()?,
        };
        let within = Rect {
            left: screens.iter().map(|s| s.left).max()?,
            top: screens.iter().map(|s| s.top).max()?,
            right: screens.iter().map(|s| s.right).min()?,
            bottom: screens.iter().map(|s| s.bottom).min()?,
        };
        let row = Rect {
            top: within.top,
            bottom: within.bottom,
            ..around
        };
        let stack = Rect {
            left: within.left,
            right: within.right,
            ..around
        };
        // Screens never overlap, so these add up only without a gap.
        let gapless_row = screens.iter().map(Rect::width).sum::<i32>() == row.width();
        let gapless_stack = screens.iter().map(Rect::height).sum::<i32>() == stack.height();
        let area = if gapless_row && row.height() > 0 {
            row
        } else if gapless_stack && stack.width() > 0 {
            stack
        } else if screens.iter().map(Rect::area).sum::<i64>() == around.area() {
            around
        } else {
            return None;
        };
        (area.width() >= SMALLEST.0 && area.height() >= SMALLEST.1).then_some(area)
    }

    extern "system" fn collect_screen(
        _monitor: Handle,
        _context: Handle,
        rect: *mut Rect,
        param: isize,
    ) -> i32 {
        // Sound: `param` is the address of the vector `screens` keeps alive for
        // the whole of the `EnumDisplayMonitors` call, and `rect` is valid
        // for the length of this callback.
        unsafe { (*(param as *mut Vec<Rect>)).push(*rect) };
        1
    }

    fn screens() -> Vec<Rect> {
        let mut found: Vec<Rect> = Vec::new();
        // Sound: the callback only dereferences `param` during this call.
        unsafe {
            EnumDisplayMonitors(
                0,
                std::ptr::null(),
                collect_screen,
                &mut found as *mut Vec<Rect> as isize,
            )
        };
        found
    }

    /// Take the frame off `window` and maximize it, or maximize it again if
    /// `ours` (this helper took its frame off before) and the game restored
    /// it. Returns whether the frame came off now.
    ///
    /// A minimized window is left minimized, and a frameless window that is
    /// not `ours` is exclusive fullscreen or the player's own borderless
    /// setup, and is left alone (#853).
    fn make_borderless(window: Hwnd, ours: bool, all_screens: bool) -> bool {
        // Sound: every call below takes the window handle found above and
        // plain values or pointers to locals; a window that closed meanwhile
        // makes them fail, which is harmless.
        unsafe {
            if IsIconic(window) != 0 {
                return false;
            }
            let style = GetWindowLongPtrW(window, GWL_STYLE);
            let framed = style & FRAME != 0;
            if !framed && !ours {
                return false;
            }
            let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
            let mut info = MonitorInfo {
                size: std::mem::size_of::<MonitorInfo>() as u32,
                monitor: Rect::default(),
                work: Rect::default(),
                flags: 0,
            };
            if monitor == 0 || GetMonitorInfoW(monitor, &mut info) == 0 {
                return false;
            }
            let screen = info.monitor;
            let mut current = Rect::default();
            GetWindowRect(window, &mut current);
            let spread = all_screens.then(|| shared_area(&screens())).flatten();
            if !framed && current == spread.unwrap_or(screen) {
                return false;
            }
            if framed {
                SetWindowLongPtrW(window, GWL_STYLE, style & !FRAME);
                SetWindowPos(
                    window,
                    0,
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER,
                );
            }
            // A window maximized with its frame keeps that frame's smaller
            // area until it is maximized again, so it is restored first.
            if IsZoomed(window) != 0 {
                ShowWindow(window, SW_RESTORE);
            }
            ShowWindow(window, SW_MAXIMIZE);
            if let Some(area) = spread {
                // One pixel off, for the move below.
                SetWindowPos(
                    window,
                    0,
                    area.left,
                    area.top + 1,
                    area.width(),
                    area.height(),
                    SWP_NOZORDER | SWP_NOOWNERZORDER,
                );
                // Windows shows a maximized window that covers its monitor on
                // that monitor alone. The game has its new size by now, so the
                // window can stop counting as maximized, but Windows only
                // shows the rest of it once it moves after that.
                let style = GetWindowLongPtrW(window, GWL_STYLE);
                SetWindowLongPtrW(window, GWL_STYLE, style & !WS_MAXIMIZE);
                SetWindowPos(
                    window,
                    0,
                    area.left,
                    area.top,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER,
                );
                taskbar::keep_behind(window);
            }
            framed
        }
    }

    /// Windows puts the taskbar behind a window that covers a whole monitor,
    /// which one spread over screens of different heights does not.
    mod taskbar {
        use super::Hwnd;
        use std::ffi::c_void;

        #[repr(C)]
        struct Guid(u32, u16, u16, [u8; 8]);

        /// `CLSID_TaskbarList` and `IID_ITaskbarList2`, from `shobjidl.h`.
        const TASKBAR_LIST: Guid = Guid(
            0x56FD_F344,
            0xFD6D,
            0x11D0,
            [0x95, 0x8A, 0x00, 0x60, 0x97, 0xC9, 0xA0, 0x90],
        );
        const TASKBAR_LIST_2: Guid = Guid(
            0x602D_4995,
            0xB13A,
            0x429B,
            [0xA6, 0x6E, 0x19, 0x35, 0xE4, 0x4F, 0x43, 0x17],
        );
        const CLSCTX_INPROC_SERVER: u32 = 1;
        const COINIT_APARTMENTTHREADED: u32 = 2;

        /// `ITaskbarList2`, with the methods nothing here calls as plain
        /// pointers that keep the others in their place.
        #[repr(C)]
        struct Methods {
            query_interface: *const c_void,
            add_ref: *const c_void,
            release: unsafe extern "system" fn(*mut List) -> u32,
            init: unsafe extern "system" fn(*mut List) -> i32,
            add_tab: *const c_void,
            delete_tab: *const c_void,
            activate_tab: *const c_void,
            set_active_alt: *const c_void,
            mark_fullscreen: unsafe extern "system" fn(*mut List, Hwnd, i32) -> i32,
        }

        #[repr(C)]
        struct List {
            methods: *const Methods,
        }

        #[link(name = "ole32")]
        extern "system" {
            fn CoInitializeEx(reserved: *mut c_void, model: u32) -> i32;
            fn CoUninitialize();
            fn CoCreateInstance(
                class: *const Guid,
                outer: *const c_void,
                context: u32,
                interface: *const Guid,
                object: *mut *mut List,
            ) -> i32;
        }

        /// Ask the taskbar to stay behind `window` while it is in front.
        /// Without an answer the taskbar covers a strip of the game.
        pub(super) fn keep_behind(window: Hwnd) {
            // Sound: COM is set up on this thread for exactly these calls, the
            // object is used only when it was created, through the layout
            // `shobjidl.h` gives it, and released once.
            unsafe {
                if CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED) < 0 {
                    return;
                }
                let mut list: *mut List = std::ptr::null_mut();
                let created = CoCreateInstance(
                    &TASKBAR_LIST,
                    std::ptr::null(),
                    CLSCTX_INPROC_SERVER,
                    &TASKBAR_LIST_2,
                    &mut list,
                );
                if created >= 0 && !list.is_null() {
                    let methods = &*(*list).methods;
                    if (methods.init)(list) >= 0 {
                        (methods.mark_fullscreen)(list, window, 1);
                    }
                    (methods.release)(list);
                }
                CoUninitialize();
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{shared_area, Rect};

        fn screen(left: i32, top: i32, width: i32, height: i32) -> Rect {
            Rect {
                left,
                top,
                right: left + width,
                bottom: top + height,
            }
        }

        #[test]
        fn a_row_shares_the_height_every_screen_shows() {
            let screens = [screen(0, 0, 3440, 1440), screen(-2560, 109, 2560, 1440)];
            assert_eq!(shared_area(&screens), Some(screen(-2560, 109, 6000, 1331)));
            let equal = [
                screen(0, 0, 1920, 1080),
                screen(1920, 0, 1920, 1080),
                screen(-1920, 0, 1920, 1080),
            ];
            assert_eq!(shared_area(&equal), Some(screen(-1920, 0, 5760, 1080)));
        }

        #[test]
        fn a_stack_shares_its_width_and_a_grid_is_covered_whole() {
            let stack = [screen(0, 0, 2560, 1440), screen(320, -1080, 1920, 1080)];
            assert_eq!(shared_area(&stack), Some(screen(320, -1080, 1920, 2520)));
            let grid = [
                screen(0, 0, 1920, 1080),
                screen(1920, 0, 1920, 1080),
                screen(0, 1080, 1920, 1080),
                screen(1920, 1080, 1920, 1080),
            ];
            assert_eq!(shared_area(&grid), Some(screen(0, 0, 3840, 2160)));
        }

        #[test]
        fn other_arrangements_stay_on_one_monitor() {
            assert_eq!(shared_area(&[screen(0, 0, 1920, 1080)]), None);
            // Side by side, but sharing less height than the game needs.
            let offset = [screen(0, 0, 1920, 1080), screen(1920, 700, 1920, 1080)];
            assert_eq!(shared_area(&offset), None);
            let corner = [
                screen(0, 0, 1920, 1080),
                screen(1920, 0, 1920, 1080),
                screen(0, 1080, 1920, 1080),
            ];
            assert_eq!(shared_area(&corner), None);
        }
    }
}
