//! The client core, started the way the Tauri shell starts it.
//!
//! `faf-app` stays the single source of truth: views read `AppState` through
//! [`Core::read`] and change it only by dispatching commands. A background task
//! turns the core's event stream into [`StateChanged`] notifications on the
//! GPUI side, naming the slices that changed, so a view refreshes only when
//! something it shows did.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use faf_app::App as CoreApp;
use faf_domain::state::replays::{LocalReplay, ReplayEvent};
use faf_domain::state::{AppState, AuthCommand, SessionCommand, SettingsCommand, SettingsEvent};
use faf_domain::{AppCommand, AppEvent};
use gpui_kit::*;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;

/// The parts of `AppState` a view can ask to be told about: one per
/// `AppEvent` variant, so a view never needs this file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Slice {
    Session,
    Auth,
    Nav,
    Notifications,
    Chat,
    Clan,
    Coop,
    Lobby,
    Replays,
    Maps,
    MapGenerator,
    Mods,
    Leaderboard,
    PlayerCard,
    Reporting,
    Reviews,
    Social,
    Streams,
    Tourney,
    Training,
    Tutorials,
    Changelog,
    UnitHistory,
    Events,
    Uploads,
    GalacticWar,
    LinuxRuntime,
    Guides,
    ClientUpdate,
    Install,
    Settings,
    Connectivity,
    /// The event stream fell behind; every view should refresh.
    All,
}

/// Exhaustive on purpose: a new `AppEvent` variant does not compile until it
/// has a slice here.
fn slice_of(event: &AppEvent) -> Slice {
    match event {
        AppEvent::Session(_) => Slice::Session,
        AppEvent::Auth(_) => Slice::Auth,
        AppEvent::Nav(_) => Slice::Nav,
        AppEvent::Notifications(_) => Slice::Notifications,
        AppEvent::Chat(_) => Slice::Chat,
        AppEvent::Clan(_) => Slice::Clan,
        AppEvent::Coop(_) => Slice::Coop,
        AppEvent::Lobby(_) => Slice::Lobby,
        AppEvent::Replays(_) => Slice::Replays,
        AppEvent::Maps(_) => Slice::Maps,
        AppEvent::MapGenerator(_) => Slice::MapGenerator,
        AppEvent::Mods(_) => Slice::Mods,
        AppEvent::Leaderboard(_) => Slice::Leaderboard,
        AppEvent::PlayerCard(_) => Slice::PlayerCard,
        AppEvent::Reporting(_) => Slice::Reporting,
        AppEvent::Reviews(_) => Slice::Reviews,
        AppEvent::Social(_) => Slice::Social,
        AppEvent::Streams(_) => Slice::Streams,
        AppEvent::Tourney(_) => Slice::Tourney,
        AppEvent::Training(_) => Slice::Training,
        AppEvent::Tutorials(_) => Slice::Tutorials,
        AppEvent::Changelog(_) => Slice::Changelog,
        AppEvent::UnitHistory(_) => Slice::UnitHistory,
        AppEvent::Events(_) => Slice::Events,
        AppEvent::Uploads(_) => Slice::Uploads,
        AppEvent::GalacticWar(_) => Slice::GalacticWar,
        AppEvent::LinuxRuntime(_) => Slice::LinuxRuntime,
        AppEvent::Guides(_) => Slice::Guides,
        AppEvent::ClientUpdate(_) => Slice::ClientUpdate,
        AppEvent::Install(_) => Slice::Install,
        AppEvent::Settings(_) => Slice::Settings,
        AppEvent::Connectivity(_) => Slice::Connectivity,
    }
}

/// Emitted by [`Core`] once per batch of backend events.
pub struct StateChanged(pub BTreeSet<Slice>);

impl StateChanged {
    pub fn touches(&self, slice: Slice) -> bool {
        self.0.contains(&slice) || self.0.contains(&Slice::All)
    }
}

/// The changes a hidden view has not drawn yet. It holds every slice it is
/// told about and gives them back once, as one [`StateChanged`], when the
/// view is shown, so the view's own handler stays the only list of the
/// slices it reads.
#[derive(Default)]
pub struct HeldChanges(BTreeSet<Slice>);

impl HeldChanges {
    pub fn hold(&mut self, event: &StateChanged) {
        self.0.extend(event.0.iter().copied());
    }

    /// Whether a held change touched `slice`.
    pub fn touches(&self, slice: Slice) -> bool {
        self.0.contains(&slice) || self.0.contains(&Slice::All)
    }

    /// Everything held since the last call, or `None` when nothing changed.
    pub fn take(&mut self) -> Option<StateChanged> {
        (!self.0.is_empty()).then(|| StateChanged(std::mem::take(&mut self.0)))
    }
}

/// Versioned, immutable snapshot of local replays shared with views without
/// holding `AppState`'s read lock during searches, sorting, or rendering.
#[derive(Default)]
pub(crate) struct LocalReplayLibrary {
    pub revision: u64,
    pub entries: Vec<Arc<LocalReplay>>,
    pub by_uid: HashMap<i32, usize>,
}

impl LocalReplayLibrary {
    pub(crate) fn from_slice(revision: u64, replays: &[LocalReplay]) -> Self {
        Self::from_entries(revision, replays.iter().cloned().map(Arc::new).collect())
    }

    fn from_entries(revision: u64, entries: Vec<Arc<LocalReplay>>) -> Self {
        let mut by_uid = HashMap::with_capacity(entries.len());
        for (ix, replay) in entries.iter().enumerate() {
            if let Some(uid) = replay.uid {
                by_uid.entry(uid).or_insert(ix);
            }
        }
        Self {
            revision,
            entries,
            by_uid,
        }
    }

    // Mirror the domain reducer: a download replaces a matching path and
    // moves to the front. Other records keep their identity and order.
    fn replace_path(&self, path: &str, replacement: Option<&LocalReplay>) -> Self {
        let mut entries =
            Vec::with_capacity(self.entries.len() + usize::from(replacement.is_some()));
        if let Some(replay) = replacement {
            entries.push(Arc::new(replay.clone()));
        }
        entries.extend(self.entries.iter().filter(|r| r.path != path).cloned());
        Self::from_entries(self.revision.wrapping_add(1), entries)
    }

    // Only the event bridge writes. Retain the old Arc until after unlocking
    // so dropping a large, superseded library cannot block a UI reader.
    fn update(slot: &Mutex<Arc<Self>>, build: impl FnOnce(&Self) -> Self) {
        let current = slot.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let next = Arc::new(build(&current));
        *slot.lock().unwrap_or_else(|p| p.into_inner()) = next;
    }
}

/// The GPUI-side handle on the core. One per process, held as an entity so
/// views can subscribe to [`StateChanged`].
pub struct Core {
    app: Arc<CoreApp>,
    pub directory: crate::directory::Directory,
    local_replays: Arc<Mutex<Arc<LocalReplayLibrary>>>,
    delivery_errors: mpsc::UnboundedSender<String>,
    startup_in_progress: bool,
    startup_error: Option<String>,
    /// The inspector's end of the core, and the recording it may show.
    #[cfg(debug_assertions)]
    pub dev: crate::dev::Tap,
    _bridge: Task<()>,
    _delivery_bridge: Task<()>,
}

impl EventEmitter<StateChanged> for Core {}

pub struct CommandDeliveryFailed(pub String);
impl EventEmitter<CommandDeliveryFailed> for Core {}

pub struct StartupChanged;
impl EventEmitter<StartupChanged> for Core {}

impl Core {
    /// Read from the authoritative state. Copy out what you need; do not hold
    /// the closure open or do IO in it, every emitter waits for it.
    pub fn read<T>(&self, read: impl FnOnce(&AppState) -> T) -> T {
        #[cfg(debug_assertions)]
        let read = match self.dev.read(read) {
            Ok(value) => return value,
            Err(read) => read,
        };
        self.app.with_state(read)
    }

    /// Cheap, consistent snapshot of the local replay library. Updating it
    /// happens on the event bridge thread outside `AppState`'s lock.
    pub(crate) fn local_replays(&self) -> Arc<LocalReplayLibrary> {
        #[cfg(debug_assertions)]
        if self.dev.playing() {
            return self
                .read(|state| Arc::new(LocalReplayLibrary::from_slice(0, &state.replays.local)));
        }
        self.local_replays
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Send a command. Results come back as state changes, never as a value.
    pub fn dispatch(&self, command: impl Into<AppCommand>) {
        let command = command.into();
        #[cfg(debug_assertions)]
        {
            self.dev.feed().command(&command);
            if self.dev.playing() {
                return;
            }
        }
        if let Err(reason) = self.app.try_dispatch(command) {
            tracing::warn!(%reason, "command not dispatched");
            let _ = self.delivery_errors.send(reason);
        }
    }

    /// Send a command and finish once its service effect has, as the web
    /// client's `settle` does: for a repeated read that must not overlap the
    /// last one. The result still comes back as state changes.
    pub fn dispatch_and_wait(
        &self,
        command: impl Into<AppCommand>,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let command = command.into();
        self.dispatch_prepared(move |_| Some(command))
    }

    /// Build a queued patch from current state when its turn arrives, after
    /// preceding writes have completed. Release the read lock before dispatch.
    pub fn dispatch_from_state_and_wait(
        &self,
        build: impl FnOnce(&AppState) -> Option<AppCommand> + Send + 'static,
    ) -> impl std::future::Future<Output = Result<(), String>> + Send + 'static {
        self.dispatch_prepared(move |app| app.with_state(build))
    }

    fn dispatch_prepared(
        &self,
        build: impl FnOnce(&CoreApp) -> Option<AppCommand> + Send + 'static,
    ) -> impl std::future::Future<Output = Result<(), String>> + Send + 'static {
        let app = self.app.clone();
        let delivery_errors = self.delivery_errors.clone();
        #[cfg(debug_assertions)]
        let (feed, playing) = (self.dev.feed(), self.dev.playing());
        async move {
            #[cfg(debug_assertions)]
            if playing {
                return Ok(());
            }
            let Some(command) = build(&app) else {
                return Ok(());
            };
            #[cfg(debug_assertions)]
            feed.command(&command);
            let result = app.dispatch_and_wait(command).await;
            if let Err(reason) = &result {
                let _ = delivery_errors.send(reason.clone());
            }
            result
        }
    }

    /// Tell the views what changed.
    pub(crate) fn announce(&mut self, changed: BTreeSet<Slice>, cx: &mut Context<Self>) {
        let event = StateChanged(changed);
        if event.touches(Slice::Social) {
            self.directory.invalidate();
        }
        if event.touches(Slice::Maps) {
            crate::map_bounds::invalidate();
        }
        cx.emit(event);
    }

    /// A copy of the real state, also while a recording is on screen.
    #[cfg(debug_assertions)]
    pub fn live_state(&self) -> AppState {
        self.app.snapshot()
    }

    pub fn startup_error(&self) -> Option<&str> {
        self.startup_error.as_deref()
    }

    pub fn retry_startup(&mut self, cx: &mut Context<Self>) {
        if self.startup_in_progress {
            return;
        }
        self.startup_in_progress = true;
        self.startup_error = None;
        cx.emit(StartupChanged);
        let app = self.app.clone();
        cx.spawn(async move |this, cx| {
            let result = bootstrap(&app).await;
            let _ = this.update(cx, |core, cx| core.finish_startup(result, cx));
        })
        .detach();
    }

    fn finish_startup(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        self.startup_in_progress = false;
        self.startup_error = result.err();
        cx.emit(StartupChanged);
    }

    /// Whether the running game's window is in front (`App::game_is_focused`).
    pub fn game_is_focused(&self) -> bool {
        self.app.game_is_focused()
    }

    /// Bring the running game's window to the front (`App::focus_game`).
    pub fn focus_game(&self) -> Result<(), String> {
        self.app.focus_game()
    }

    /// Flash the running game's taskbar entry (`App::request_game_attention`).
    pub fn request_game_attention(&self) {
        self.app.request_game_attention();
    }

    /// Whether a game, an offline game or a lesson still needs the client: what
    /// closing during a game protects (`exit.rs`).
    pub fn game_active(&self) -> bool {
        self.app
            .with_state(|state| matches!(state.lobby.join, faf_domain::state::JoinState::InGame))
            || self.app.game_running()
            || self.app.lesson_result_pending()
    }

    /// Whether the installer of an update has been started. It replaces this
    /// program, so the client has to leave (`exit.rs`).
    #[cfg(windows)]
    pub fn update_started(&self) -> bool {
        self.app.with_state(|state| {
            matches!(
                state.client_update.status,
                faf_domain::state::ClientUpdateStatus::Installing
            )
        })
    }

    /// Whether the last game's replay is still being uploaded.
    pub fn replay_upload_pending(&self) -> bool {
        self.app.replay_upload_pending()
    }

    /// Delete the generated maps nobody kept, at exit (`App::sweep_generated_maps`).
    pub fn sweep_generated_maps(
        &self,
    ) -> impl std::future::Future<Output = Result<usize, String>> + 'static {
        let app = self.app.clone();
        async move { app.sweep_generated_maps().await }
    }
}

/// The tokio runtime the core runs on. Kept alive for the life of the process.
pub struct Runtime(#[allow(dead_code)] tokio::runtime::Runtime);

/// Start the settings load and wait until the settings have been read: their
/// `Loaded` event, or the end of the whole load where events were missed.
///
/// The load goes on past that point with the game cache's scan and the
/// client update check, which can take minutes where GitHub does not answer.
/// Sign-in needs neither, as in the Tauri shell (`startup.rs`); the core
/// finishes the load whether or not anything still waits for it.
async fn settings_read(app: &CoreApp) -> Result<(), String> {
    // Subscribed before the load starts, so its `Loaded` cannot be missed.
    let mut events = app.subscribe_shared();
    let load = app.dispatch_and_wait(SettingsCommand::Load.into());
    tokio::pin!(load);
    loop {
        tokio::select! {
            result = &mut load => return result,
            event = events.recv() => match event.as_deref() {
                Ok(AppEvent::Settings(SettingsEvent::Loaded { .. })) => return Ok(()),
                Ok(_) => {}
                Err(_) => return load.await,
            },
        }
    }
}

async fn bootstrap(app: &CoreApp) -> Result<(), String> {
    // Load persisted settings and restore any saved sign-in before announcing
    // readiness so the login screen is not shown while a session restores.
    settings_read(app).await?;
    if let Err(reason) = app.dispatch_and_wait(AuthCommand::Restore.into()).await {
        tracing::warn!(%reason, "could not restore the startup sign-in");
    }
    app.dispatch_and_wait(SessionCommand::Hello.into()).await
}

#[cfg(test)]
pub fn start(cx: &mut gpui_kit::App) -> (Entity<Core>, Runtime) {
    let (_, drawn) = tokio::sync::watch::channel(());
    prepare(drawn)(cx)
}

/// Start the backend before graphics initialization. Its event bridge queues
/// changes until the UI can attach, even if a session restores immediately.
pub fn prepare(
    drawn: tokio::sync::watch::Receiver<()>,
) -> impl FnOnce(&mut gpui_kit::App) -> (Entity<Core>, Runtime) {
    // The environment first: the ports read their addresses as they are built.
    let environment = faf_app::infra::environment::load();
    tracing::info!(?environment, "FAF environment");
    // The player's region too, so its setting is read before the loop loads
    // the settings.
    let settings =
        faf_app::infra::settings_file::load_sync(&faf_app::infra::settings_file::resolve_path());
    let region = faf_app::infra::region::choose(settings.general.region);
    tracing::info!(?region, "FAF addresses");
    // GitHubUpdates captures the installer choice when ports_from_env runs.
    // On Windows this client is the one the release's installer carries; on
    // Linux it is an archive that no installer may replace.
    if !cfg!(windows) {
        faf_app::infra::offer_no_installers();
    }
    prepare_with_ports(faf_app::infra::ports_from_env, Some(drawn))
}

#[cfg(test)]
pub(crate) fn start_with_ports(
    ports: impl FnOnce() -> faf_app::Ports,
    cx: &mut gpui_kit::App,
) -> (Entity<Core>, Runtime) {
    prepare_with_ports(ports, None)(cx)
}

fn prepare_with_ports(
    ports: impl FnOnce() -> faf_app::Ports,
    drawn: Option<tokio::sync::watch::Receiver<()>>,
) -> impl FnOnce(&mut gpui_kit::App) -> (Entity<Core>, Runtime) {
    let mut builder = tokio::runtime::Builder::new_multi_thread();
    // Debug vault requests can also exceed 1 MiB on the worker, which
    // has a separate stack from the Windows message loop.
    #[cfg(all(windows, debug_assertions))]
    builder.thread_stack_size(4 * 1024 * 1024);
    let runtime = builder
        .enable_all()
        .thread_name("faf-core")
        .build()
        .expect("start the tokio runtime");
    let _entered = runtime.enter();

    let (app, mut app_loop) = CoreApp::new(env!("CARGO_PKG_VERSION"), ports());
    if let Some(mut drawn) = drawn {
        app_loop.defer_startup_maintenance(drawn.clone());
        runtime.spawn(async move {
            let _ = drawn.changed().await;
            faf_app::infra::prefetch_ice_adapters();
        });
    }
    let app = Arc::new(app);

    let (tx, mut rx) = mpsc::unbounded_channel::<Slice>();
    let mut events = app.subscribe_shared();
    runtime.spawn(app_loop.run());
    let local_replays =
        Arc::new(Mutex::new(Arc::new(app.with_state(|state| {
            LocalReplayLibrary::from_slice(1, &state.replays.local)
        }))));
    let local_replays_bridge = Arc::clone(&local_replays);
    let lag_app = app.clone();
    #[cfg(debug_assertions)]
    let dev = crate::dev::Tap::new(app.snapshot());
    #[cfg(debug_assertions)]
    let (feed, missed) = (dev.feed(), app.clone());
    runtime.spawn(async move {
        loop {
            let slice = match events.recv().await {
                Ok(event) => {
                    #[cfg(debug_assertions)]
                    feed.event(event.clone());
                    if let AppEvent::Replays(replay_event) = event.as_ref() {
                        match replay_event {
                            ReplayEvent::LocalLoaded { replays } => {
                                LocalReplayLibrary::update(&local_replays_bridge, |current| {
                                    LocalReplayLibrary::from_slice(
                                        current.revision.wrapping_add(1),
                                        replays,
                                    )
                                });
                            }
                            ReplayEvent::LocalDeleted { path } => {
                                LocalReplayLibrary::update(&local_replays_bridge, |current| {
                                    current.replace_path(path, None)
                                });
                            }
                            ReplayEvent::VaultDownloaded { replay, .. } => {
                                LocalReplayLibrary::update(&local_replays_bridge, |current| {
                                    current.replace_path(&replay.path, Some(replay))
                                });
                            }
                            _ => {}
                        }
                    }
                    slice_of(&event)
                }
                Err(RecvError::Lagged(_)) => {
                    #[cfg(debug_assertions)]
                    feed.snapshot(missed.snapshot());
                    let replays = lag_app.with_state(|state| state.replays.local.clone());
                    LocalReplayLibrary::update(&local_replays_bridge, |current| {
                        LocalReplayLibrary::from_entries(
                            current.revision.wrapping_add(1),
                            replays.into_iter().map(Arc::new).collect(),
                        )
                    });
                    Slice::All
                }
                Err(RecvError::Closed) => break,
            };
            if tx.send(slice).is_err() {
                break;
            }
        }
    });

    let startup_app = app.clone();
    let startup = runtime.spawn(async move { bootstrap(&startup_app).await });
    drop(_entered);
    move |cx| {
        let (delivery_errors, mut errors) = mpsc::unbounded_channel::<String>();
        let core = cx.new(|cx: &mut Context<Core>| {
            // Every queued event is folded into one notification per wake-up.
            let bridge = cx.spawn(async move |this, cx| {
                while let Some(first) = rx.recv().await {
                    let mut changed = BTreeSet::from([first]);
                    while let Ok(next) = rx.try_recv() {
                        changed.insert(next);
                    }
                    if this
                        .update(cx, |core, cx| core.announce(changed, cx))
                        .is_err()
                    {
                        break;
                    }
                }
            });
            let delivery_bridge = cx.spawn(async move |this, cx| {
                while let Some(mut reason) = errors.recv().await {
                    while let Ok(next) = errors.try_recv() {
                        reason = next;
                    }
                    if this
                        .update(cx, |_, cx| cx.emit(CommandDeliveryFailed(reason)))
                        .is_err()
                    {
                        break;
                    }
                }
            });
            Core {
                app,
                directory: Default::default(),
                local_replays,
                delivery_errors,
                startup_in_progress: true,
                startup_error: None,
                #[cfg(debug_assertions)]
                dev,
                _bridge: bridge,
                _delivery_bridge: delivery_bridge,
            }
        });
        core.update(cx, |_, cx| {
            cx.spawn(async move |this, cx| {
                let result = startup.await.unwrap_or_else(|error| Err(error.to_string()));
                let _ = this.update(cx, |core, cx| core.finish_startup(result, cx));
            })
            .detach();
        });
        (core, Runtime(runtime))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::state::ConnectionStatus;
    use std::prelude::rust_2021::test;

    #[tokio::test]
    async fn bootstrap_publishes_readiness_or_reports_a_delivery_failure() {
        let (app, app_loop) = CoreApp::new("0.0.0", faf_app::infra::fake_ports());
        let task = tokio::spawn(app_loop.run());
        bootstrap(&app).await.expect("bootstrap");
        assert_eq!(
            app.with_state(|state| state.session.status),
            ConnectionStatus::Connected
        );
        task.abort();
        let _ = task.await;
        assert!(bootstrap(&app).await.is_err());
    }

    type Answer<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

    /// A first start whose settings load reads at once and then never ends:
    /// writing the file stands in for the cache scan and the update check
    /// that follow it. Written out rather than with `async_trait`, which this
    /// crate does not depend on.
    struct EndlessLoad(Arc<tokio::sync::Notify>);

    impl faf_app::ports::SettingsPort for EndlessLoad {
        fn load<'a, 'b>(&'a self) -> Answer<'b, Option<faf_domain::state::SettingsState>>
        where
            'a: 'b,
            Self: 'b,
        {
            Box::pin(std::future::ready(None))
        }

        fn save<'a, 's, 'b>(
            &'a self,
            _: &'s faf_domain::state::SettingsState,
        ) -> Answer<'b, Result<(), String>>
        where
            'a: 'b,
            's: 'b,
            Self: 'b,
        {
            self.0.notify_one();
            Box::pin(std::future::pending())
        }
    }

    #[tokio::test]
    async fn sign_in_waits_for_the_settings_but_not_for_the_rest_of_their_load() {
        let saving = Arc::new(tokio::sync::Notify::new());
        let (app, app_loop) = CoreApp::new(
            "1.0.0",
            faf_app::Ports {
                settings: Arc::new(EndlessLoad(saving.clone())),
                ..faf_app::infra::fake_ports()
            },
        );
        let task = tokio::spawn(app_loop.run());
        let mut events = app.subscribe_shared();
        let patience = std::time::Duration::from_secs(5);
        tokio::time::timeout(patience, bootstrap(&app))
            .await
            .expect("startup waited for the whole settings load")
            .expect("bootstrap");
        assert_eq!(
            app.with_state(|state| state.session.status),
            ConnectionStatus::Connected
        );
        let mut loaded = false;
        while let Ok(event) = events.try_recv() {
            match &*event {
                AppEvent::Settings(SettingsEvent::Loaded { .. }) => loaded = true,
                AppEvent::Auth(_) | AppEvent::Session(_) => {
                    assert!(loaded, "signed in before the settings were read")
                }
                _ => {}
            }
        }
        assert!(loaded);
        tokio::time::timeout(patience, saving.notified())
            .await
            .expect("the load goes on without anyone waiting for it");
        task.abort();
    }

    #[test]
    fn held_changes_collect_until_taken_once() {
        let mut held = HeldChanges::default();
        assert!(held.take().is_none());
        held.hold(&StateChanged([Slice::Lobby].into()));
        held.hold(&StateChanged([Slice::Settings].into()));
        assert!(held.touches(Slice::Lobby));
        assert!(!held.touches(Slice::Maps));
        let taken = held.take().expect("held changes");
        assert!(taken.touches(Slice::Lobby) && taken.touches(Slice::Settings));
        assert!(!held.touches(Slice::Lobby));
        assert!(held.take().is_none());
        // A full refresh counts as a change to every slice.
        held.hold(&StateChanged([Slice::All].into()));
        assert!(held.touches(Slice::Maps));
    }

    #[test]
    #[ignore = "opens a desktop window for manual checks with in-memory services"]
    fn offline_native_smoke() {
        gpui_kit::application()
            .with_assets(gpui_kit::assets::Assets)
            .run(|cx| {
                gpui_kit::init(cx);
                crate::theme::Tokens::load("forgeDark").install(cx);
                let (core, runtime) = start_with_ports(faf_app::infra::fake_ports, cx);
                let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
                let (window, _) = gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        titlebar: Some(TitlebarOptions {
                            title: Some("FAForever offline smoke".into()),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    cx,
                    |window, cx| cx.new(|cx| crate::shell::Shell::new(core, window, cx)),
                )
                .expect("open offline window");
                let _ = window.update(cx, |_, window, cx| {
                    window.on_window_should_close(cx, |_, cx| {
                        cx.quit();
                        true
                    });
                });
                cx.spawn(async move |cx| {
                    let _runtime = runtime;
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(240))
                        .await;
                    cx.update(|cx| cx.quit());
                })
                .detach();
                cx.activate(true);
            });
    }
}
