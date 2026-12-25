//! An OpenGL context without a window to draw in: the 3D view draws into
//! textures of its own and hands the finished picture to GPUI. It belongs to
//! the thread that opened it, which is why the type is not `Send`.

#[cfg(windows)]
pub use windows_context::Context;

#[cfg(all(unix, not(target_os = "macos")))]
pub use egl_context::Context;

#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
pub use none::Context;

#[cfg(windows)]
mod windows_context {
    use windows::core::{s, w, PCSTR};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{GetDC, ReleaseDC, HDC};
    use windows::Win32::Graphics::OpenGL::{
        wglCreateContext, wglDeleteContext, wglGetProcAddress, wglMakeCurrent, ChoosePixelFormat,
        SetPixelFormat, HGLRC, PFD_SUPPORT_OPENGL, PFD_TYPE_RGBA, PIXELFORMATDESCRIPTOR,
    };
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW,
        RegisterClassW, CS_OWNDC, MSG, PM_REMOVE, WINDOW_EX_STYLE, WNDCLASSW, WS_OVERLAPPED,
    };

    /// `wglCreateContextAttribsARB`
    type CreateContext = unsafe extern "system" fn(HDC, HGLRC, *const i32) -> HGLRC;

    pub struct Context {
        window: HWND,
        device: HDC,
        context: HGLRC,
    }

    impl Context {
        pub fn new() -> Result<Self, String> {
            let text = |error: windows::core::Error| error.to_string();
            // Safety: a window of a class with the system's own procedure,
            // never shown, whose messages `pump` handles on this thread; the
            // calls after it only use what the ones before returned.
            unsafe {
                let instance = GetModuleHandleW(None).map_err(text)?;
                let class = w!("FafGpuiMap3d");
                RegisterClassW(&WNDCLASSW {
                    style: CS_OWNDC,
                    lpfnWndProc: Some(procedure),
                    hInstance: instance.into(),
                    lpszClassName: class,
                    ..Default::default()
                });
                let window = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    class,
                    w!("FAForever 3D map"),
                    WS_OVERLAPPED,
                    0,
                    0,
                    1,
                    1,
                    None,
                    None,
                    Some(instance.into()),
                    None,
                )
                .map_err(text)?;
                // From here on, dropping it gives everything back.
                let mut opened = Self {
                    window,
                    device: GetDC(Some(window)),
                    context: HGLRC::default(),
                };
                let format = PIXELFORMATDESCRIPTOR {
                    nSize: size_of::<PIXELFORMATDESCRIPTOR>() as u16,
                    nVersion: 1,
                    dwFlags: PFD_SUPPORT_OPENGL
                        | windows::Win32::Graphics::OpenGL::PFD_DRAW_TO_WINDOW,
                    iPixelType: PFD_TYPE_RGBA,
                    cColorBits: 32,
                    ..Default::default()
                };
                let chosen = ChoosePixelFormat(opened.device, &format);
                if chosen == 0 {
                    return Err("no pixel format for OpenGL".into());
                }
                SetPixelFormat(opened.device, chosen, &format).map_err(text)?;
                // The way to a modern context leads through an old one.
                opened.context = wglCreateContext(opened.device).map_err(text)?;
                wglMakeCurrent(opened.device, opened.context).map_err(text)?;
                let create = wglGetProcAddress(s!("wglCreateContextAttribsARB"))
                    .ok_or("the graphics driver has no modern OpenGL")?;
                let create: CreateContext = std::mem::transmute(create);
                // Version 4.3, core profile: the first that takes the
                // OpenGL ES 3 shaders of the web view as they are.
                let wanted = [0x2091, 4, 0x2092, 3, 0x9126, 1, 0];
                let modern = create(opened.device, HGLRC::default(), wanted.as_ptr());
                if modern.is_invalid() {
                    return Err("the graphics driver has no OpenGL 4.3".into());
                }
                wglMakeCurrent(opened.device, modern).map_err(text)?;
                let old = std::mem::replace(&mut opened.context, modern);
                let _ = wglDeleteContext(old);
                Ok(opened)
            }
        }

        pub fn functions(&self) -> glow::Context {
            // Safety: the context is current; OpenGL's oldest functions are
            // the library's own exports, the others come from the driver.
            unsafe {
                let library = LoadLibraryW(w!("opengl32.dll")).ok();
                glow::Context::from_loader_function_cstr(|name| {
                    let name = PCSTR(name.as_ptr().cast());
                    match wglGetProcAddress(name) {
                        // Some drivers answer with a small number for "no".
                        Some(found) if found as usize > 3 && found as usize != usize::MAX => {
                            found as *const _
                        }
                        _ => library
                            .and_then(|library| GetProcAddress(library, name))
                            .map_or(std::ptr::null(), |found| found as *const _),
                    }
                })
            }
        }

        /// Answer what the system sent to the window nobody sees.
        pub fn pump(&self) {
            let mut message = MSG::default();
            // Safety: takes the messages of this thread's own window.
            unsafe {
                while PeekMessageW(&mut message, Some(self.window), 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&message);
                }
            }
        }
    }

    impl Drop for Context {
        fn drop(&mut self) {
            // Safety: on the thread that made them, in reverse order.
            unsafe {
                let _ = wglMakeCurrent(HDC::default(), HGLRC::default());
                if !self.context.is_invalid() {
                    let _ = wglDeleteContext(self.context);
                }
                ReleaseDC(Some(self.window), self.device);
                let _ = DestroyWindow(self.window);
            }
        }
    }

    unsafe extern "system" fn procedure(
        window: HWND,
        message: u32,
        wparam: windows::Win32::Foundation::WPARAM,
        lparam: windows::Win32::Foundation::LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        // Safety: the default handling of every message.
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod egl_context {
    use khronos_egl as egl;

    type Library = egl::DynamicInstance<egl::EGL1_5>;

    /// Mesa's display without a window system.
    const PLATFORM_SURFACELESS: egl::Enum = 0x31dd;

    pub struct Context {
        library: Library,
        display: egl::Display,
        context: egl::Context,
    }

    impl Context {
        pub fn new() -> Result<Self, String> {
            let text = |error: egl::Error| error.to_string();
            // Safety: loads the system's EGL library, whose initialisers are
            // those of the graphics driver GPUI uses as well.
            let library = unsafe { Library::load_required() }.map_err(|e| e.to_string())?;
            // Safety: neither display takes a native handle.
            let displays = unsafe {
                [
                    library
                        .get_platform_display(
                            PLATFORM_SURFACELESS,
                            egl::DEFAULT_DISPLAY,
                            &[egl::ATTRIB_NONE],
                        )
                        .ok(),
                    library.get_display(egl::DEFAULT_DISPLAY),
                ]
            };
            let display = displays
                .into_iter()
                .flatten()
                .find(|display| library.initialize(*display).is_ok())
                .ok_or("no EGL display")?;
            library.bind_api(egl::OPENGL_API).map_err(text)?;
            let config = library
                .choose_first_config(
                    display,
                    &[
                        egl::RENDERABLE_TYPE,
                        egl::OPENGL_BIT,
                        egl::SURFACE_TYPE,
                        0,
                        egl::NONE,
                    ],
                )
                .map_err(text)?
                .ok_or("no EGL configuration for OpenGL")?;
            let context = library
                .create_context(
                    display,
                    config,
                    None,
                    &[
                        egl::CONTEXT_MAJOR_VERSION,
                        4,
                        egl::CONTEXT_MINOR_VERSION,
                        3,
                        egl::CONTEXT_OPENGL_PROFILE_MASK,
                        egl::CONTEXT_OPENGL_CORE_PROFILE_BIT,
                        egl::NONE,
                    ],
                )
                .map_err(text)?;
            let opened = Self {
                library,
                display,
                context,
            };
            opened
                .library
                .make_current(display, None, None, Some(context))
                .map_err(text)?;
            Ok(opened)
        }

        pub fn functions(&self) -> glow::Context {
            // Safety: the context is current.
            unsafe {
                glow::Context::from_loader_function(|name| {
                    self.library
                        .get_proc_address(name)
                        .map_or(std::ptr::null(), |found| found as *const _)
                })
            }
        }

        pub fn pump(&self) {}
    }

    impl Drop for Context {
        fn drop(&mut self) {
            // The display stays: another part of the client may use it.
            let _ = self.library.make_current(self.display, None, None, None);
            let _ = self.library.destroy_context(self.display, self.context);
        }
    }
}

#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
mod none {
    pub struct Context;

    impl Context {
        pub fn new() -> Result<Self, String> {
            Err("no OpenGL context on this system".into())
        }

        pub fn functions(&self) -> glow::Context {
            unreachable!("there is never a context")
        }

        pub fn pump(&self) {}
    }
}
