//! Native GPUI frontend for the FAForever Rust Client.
//!
//! Work in progress: see `README.md` in this folder for how the views sit on
//! the `faf-app` core. Run from this folder: `cargo run` (real sign-in) or
//! with `FAF_FAKE_AUTH=1` (fully offline).

// Release builds are window programs, as the Tauri shell's are, so Windows
// starts no console beside them. Debug builds keep the console for logs.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod avatar;
mod checkbox;
mod controls;
mod core;
mod countries;
mod datetime;
#[cfg(debug_assertions)]
mod dev;
mod diagnostics;
mod dialog_keys;
mod directory;
mod errors;
mod exit;
mod file_picker;
mod flags;
mod http;
mod i18n;
mod install_banner;
mod instance;
mod interface_scale;
mod local_save;
mod map3d;
mod map_bounds;
mod map_placeholder;
mod menu;
mod nav_history;
mod notice;
mod notifications;
#[cfg(windows)]
mod preread;
mod register;
mod reporting;
#[cfg(windows)]
mod resource_log;
mod rich_text;
mod scrollbars;
mod shell;
mod status_bar;
mod tab_keys;
mod text_scale;
mod theme;
mod tray;
mod updates;
mod urls;
mod vault_location;
mod views;
mod window_state;

use gpui_kit::*;

/// Main-thread time from process entry to the first ready screen render.
/// Includes asynchronous startup, not the time for remote content to arrive.
struct Startup {
    started: std::time::Instant,
    kit: std::time::Duration,
    core: std::time::Duration,
    attached: std::time::Instant,
    ready: std::cell::OnceCell<std::time::Instant>,
    first_frame: std::cell::Cell<Option<tokio::sync::watch::Sender<()>>>,
}
impl Global for Startup {}

/// The main window's title. Several development builds often run side by side,
/// so each says which it is by its file name: `faf-map-hover-2.exe` is
/// "map-hover-2 - FAForever Client". Releases, and a build still named as cargo
/// names it, carry the plain title.
fn window_title() -> String {
    const TITLE: &str = "FAForever Client";
    let build = cfg!(debug_assertions)
        .then(std::env::current_exe)
        .and_then(Result::ok)
        .and_then(|exe| Some(exe.file_stem()?.to_str()?.to_owned()))
        .filter(|name| name != env!("CARGO_PKG_NAME"));
    match build {
        Some(name) => format!("{} - {TITLE}", name.strip_prefix("faf-").unwrap_or(&name)),
        None => TITLE.to_owned(),
    }
}

fn main() {
    let started = std::time::Instant::now();
    // Before any other thread starts, and before anything reads a variable.
    #[cfg(debug_assertions)]
    dev::load_env();
    // Before anything else: this process may be the Steam status helper the
    // launcher starts beside a game, which is not a client and must not reach
    // the single-instance check (as in `src-tauri/src/lib.rs`).
    let arguments = command_line();
    if let Some(code) = faf_app::infra::steam_presence::run_helper_if_asked(&arguments) {
        std::process::exit(code);
    }
    // `--register-handlers` and `--unregister-handlers` change the
    // registration for links and replays and exit (`register.rs`).
    if let Some(code) = register::run_if_asked(&arguments) {
        std::process::exit(code);
    }
    // The classic client is installed beside this one and is the one in use.
    if faf_app::infra::client_choice::enter_native(&arguments)
        == faf_app::infra::client_choice::Entry::PassedOn
    {
        return;
    }
    let diagnostics = start_diagnostics();
    // A second start hands its replay file or `faf://` link to the running
    // client and exits.
    let instance = match instance::claim(&arguments) {
        instance::Start::First(instance) => instance,
        instance::Start::Handed => return,
    };
    // Only the primary instance holds `native-client.running` and marks
    // startup so concurrent launches cannot invert the two locks or sleep on
    // every replay/link handoff.
    faf_app::infra::client_choice::claim_running(faf_domain::native::ClientKind::Native);

    // Let settings and session restoration run alongside graphics setup.
    let preparing = std::time::Instant::now();
    let (first_frame, drawn) = tokio::sync::watch::channel(());
    let attach = core::prepare(drawn);
    let preparation = preparing.elapsed();
    let application = gpui_kit::application().with_assets(gpui_kit::assets::Assets);
    // Remote pictures need a client; without one GPUI shows every `img(url)`
    // as its fallback.
    let picture_cache = faf_app::infra::cache_dir()
        .ok()
        .and_then(|root| http::disk::DiskCache::new(root.join("gpui-pictures")).ok());
    let (application, scheduler) = match http::ImageClient::new(picture_cache.clone()) {
        Ok(client) => {
            let scheduler = client.scheduler.clone();
            (
                application.with_http_client(std::sync::Arc::new(client)),
                Some(scheduler),
            )
        }
        Err(error) => {
            tracing::warn!(%error, "remote pictures are off: no HTTP client");
            (application, None)
        }
    };
    application.run(move |cx| {
        gpui_kit::init(cx);
        dialog_keys::install(cx);
        // The identity the installer gives the client's shortcuts, set before
        // the first window: the taskbar then shows this client on the pinned
        // icon instead of beside it. A development build stays apart.
        #[cfg(all(windows, not(debug_assertions)))]
        cx.set_app_identity(diagnostics::APP_IDENTIFIER, "FAForever Client");
        let kit = std::time::Instant::now();
        if let Some(scheduler) = scheduler {
            cx.set_global(scheduler);
        }
        if let Some(cache) = picture_cache {
            cx.set_global(cache);
        }
        http::pictures::install(cx);
        #[cfg(windows)]
        resource_log::start(cx);
        local_save::install(cx);
        // After the kit, so its rem follows the web client's scale.
        text_scale::install(cx);
        // Held for the process lifetime so shutdown flushes the log.
        cx.set_global(DiagnosticsHolder(diagnostics));
        theme::custom::install_startup(cx);
        // A development override of the language the shell picks:
        // `FAF_LANG=de cargo run`.
        if let Ok(language) = std::env::var("FAF_LANG") {
            i18n::set_language(&language);
        }
        let (core, runtime) = attach(cx);
        let attached = std::time::Instant::now();
        cx.set_global(Startup {
            started,
            kit: (kit - started) - preparation,
            core: preparation + (attached - kit),
            attached,
            ready: Default::default(),
            first_frame: std::cell::Cell::new(Some(first_frame)),
        });
        // The runtime lives as long as the application does.
        cx.set_global(RuntimeHolder(Some(runtime)));
        instance.run(core.clone(), arguments, cx);
        exit::watch(core.clone(), cx);
        let core_for_close = core.clone();
        let core_for_tray = core.clone();

        // Where the window was when the client last ran, if a display still
        // shows it.
        interface_scale::init(&core, cx);
        let bounds = window_state::initial_bounds(cx);
        let display_id = window_state::display_of(bounds, cx);
        let (main_window, shell) = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(bounds),
                display_id,
                // The Tauri window's `min_inner_size`: below this the layouts have
                // nowhere left to fold to.
                window_min_size: Some(size(px(560.), px(480.))),
                titlebar: Some(TitlebarOptions {
                    title: Some(window_title().into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| shell::Shell::new(core, window, cx)),
        )
        .expect("open the main window");
        // The window exists even when the backend is offline. A secondary
        // launch or a successful socket write cannot confirm that.
        faf_app::infra::client_choice::native_started();
        window_state::track(main_window, shell, cx);
        interface_scale::follow(&core_for_close, main_window, cx);
        // The close button goes the way the tray's Quit does during a game.
        let close_core = core_for_close.clone();
        let _ = main_window.update(cx, |_, window, cx| {
            window.on_window_should_close(cx, move |_, cx| exit::on_window_close(&close_core, cx));
        });
        cx.activate(true);
        // Register the system tray icon after the main window is shown so
        // synchronous Explorer IPC (`Shell_NotifyIconW`) does not delay first paint.
        cx.defer(move |cx| {
            tray::install(core_for_tray, cx);
        });
    });
}

/// The command line, without panicking on an argument that is not valid
/// Unicode (`std::env::args` does): such an argument arrives with replacement
/// characters and is reported as a file that cannot be opened.
fn command_line() -> Vec<String> {
    std::env::args_os()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect()
}

/// The client log file and panic hook (`diagnostics.rs`), with the adapters'
/// log folder beside it as the Tauri shell sets it. Falls back to logging to
/// the terminal when the log folder cannot be opened.
fn start_diagnostics() -> Option<diagnostics::DiagnosticsGuard> {
    let started = diagnostics::log_directory().and_then(|dir| {
        let ice_dir = dir.join("iceAdapterLogs");
        if std::env::var_os("FAF_ICE_LOG_DIR").is_none()
            && std::fs::create_dir_all(&ice_dir).is_ok()
        {
            // Before any other thread starts: the core reads it for the
            // adapters and the connectivity check.
            std::env::set_var("FAF_ICE_LOG_DIR", &ice_dir);
        }
        diagnostics::init(&dir)
    });
    match started {
        Ok(guard) => Some(guard),
        Err(error) => {
            let _ = tracing_subscriber::fmt()
                .with_env_filter(
                    tracing_subscriber::EnvFilter::try_from_env("FAF_LOG").unwrap_or_else(|_| {
                        tracing_subscriber::EnvFilter::new("faf_app=info,faf_gpui=info,warn")
                    }),
                )
                .try_init();
            tracing::warn!(%error, "no client log file; logging to the terminal");
            None
        }
    }
}

struct DiagnosticsHolder(#[allow(dead_code)] Option<diagnostics::DiagnosticsGuard>);

impl Global for DiagnosticsHolder {}

struct RuntimeHolder(#[allow(dead_code)] Option<core::Runtime>);

impl Global for RuntimeHolder {}
