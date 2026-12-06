//! Runtime choice between the two connectivity backends.
//!
//! FAF has two ICE adapters: the long-standing Java `faf-ice-adapter`, which is
//! the production default, and the experimental Go faf-pioneer backend.
//!
//! Until now it was reachable only through `FAF_ICE_ADAPTER_KIND`, which meant
//! that in practice nobody knew the second adapter existed. This holds *both*
//! and dispatches per launch, so the Settings toggle takes effect on the next
//! game instead of requiring a restart.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use faf_domain::state::settings::EngineKind;
use faf_domain::state::{IceAdapter, RelayStatus};

use crate::infra::env_or;
use crate::ports::{ConnectivitySession, IceDebugWindows, IceParams, IcePort};
use crate::sync::LockExt;

/// Development override. When set, it wins over the stored preference: a
/// developer testing one backend should not have it silently swapped when
/// settings load.
const OVERRIDE_ENV: &str = "FAF_ICE_ADAPTER_KIND";

/// Read the override, if one is set. `None` means "use the preference".
pub(crate) fn adapter_override() -> Option<IceAdapter> {
    let raw = env_or(OVERRIDE_ENV, "");
    (!raw.is_empty()).then(|| parse_adapter(&raw))
}

/// Map the override's spelling onto a backend.
///
/// Anything unrecognised uses the production Java adapter. An explicit Go
/// spelling is required to select the experimental backend.
pub(crate) fn parse_adapter(raw: &str) -> IceAdapter {
    match raw.trim().to_ascii_lowercase().as_str() {
        "go" | "pioneer" | "faf-pioneer" => IceAdapter::Go,
        "exp_java" | "exp-java" | "expjava" => IceAdapter::ExpJava,
        _ => IceAdapter::Java,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunningBackend {
    Adapter(IceAdapter),
    Native,
}

pub struct SelectableIce {
    java: Arc<dyn IcePort>,
    exp_java: Arc<dyn IcePort>,
    go: Arc<dyn IcePort>,
    native: Option<Arc<dyn IcePort>>,
    /// The user's choice for joining. Ignored while [`adapter_override`]
    /// returns a value.
    preferred: Mutex<IceAdapter>,
    /// The user's choice for hosting, Java or Go. Ignored while
    /// [`adapter_override`] returns a value.
    preferred_host: Mutex<IceAdapter>,
    /// Whether native ICE (`/nativenet`) is enabled when running the rebuilt engine.
    native_network: Mutex<bool>,
    /// Current game engine kind; native ICE is only active for [`EngineKind::Rebuilt`].
    engine_kind: Mutex<EngineKind>,
    /// Which backend was last started, so [`IcePort::stop`] reaches the one
    /// that is actually running even if the preference changed meanwhile.
    running: Mutex<Option<RunningBackend>>,
}

impl SelectableIce {
    pub fn new(java: Arc<dyn IcePort>, exp_java: Arc<dyn IcePort>, go: Arc<dyn IcePort>) -> Self {
        Self {
            java,
            exp_java,
            go,
            native: None,
            preferred: Mutex::new(IceAdapter::default()),
            preferred_host: Mutex::new(IceAdapter::Java),
            native_network: Mutex::new(true),
            engine_kind: Mutex::new(EngineKind::default()),
            running: Mutex::new(None),
        }
    }

    pub fn with_native(mut self, native: Arc<dyn IcePort>) -> Self {
        self.native = Some(native);
        self
    }

    /// The backend a game starts on: the development override, else the
    /// hosting preference for a game this client hosted, else the joining
    /// preference, with `Dynamic` following the host's mark.
    fn selected(&self, params: &IceParams) -> IceAdapter {
        if let Some(adapter) = adapter_override() {
            return adapter.for_game(&params.game_title);
        }
        if params.hosted {
            return self.hosting_adapter();
        }
        self.preferred
            .lock_or_recover()
            .for_game(&params.game_title)
    }

    fn uses_native_network_for(&self, params: &IceParams) -> bool {
        self.uses_native_network() && self.selected(params) == IceAdapter::Java
    }

    fn backend(&self, adapter: IceAdapter) -> &Arc<dyn IcePort> {
        match adapter {
            // `for_game` never returns `Dynamic`; Java is the safe reading of
            // an undecided choice all the same.
            IceAdapter::Java | IceAdapter::Dynamic => &self.java,
            IceAdapter::ExpJava => &self.exp_java,
            IceAdapter::Go => &self.go,
        }
    }
}

#[async_trait]
impl IcePort for SelectableIce {
    async fn start(&self, params: IceParams) -> Result<ConnectivitySession, String> {
        if self.uses_native_network_for(&params) {
            if let Some(native) = &self.native {
                tracing::info!("starting native ICE backend (/nativenet)");
                let session = native
                    .start(params)
                    .await
                    .map_err(|error| format!("Native ICE could not start: {error}"))?;
                *self.running.lock_or_recover() = Some(RunningBackend::Native);
                return Ok(session);
            }
        }
        let adapter = self.selected(&params);
        tracing::info!(backend = adapter.label(), "starting selected ICE backend");
        // No fallback to the other backend, Pioneer is experimental. That is
        // this code's rule and not the player's concern, so the error leaves
        // it out and names only what failed.
        let session = self
            .backend(adapter)
            .start(params)
            .await
            .map_err(|error| format!("{} could not start: {error}", adapter.label()))?;
        // Only recorded on success: a failed start leaves nothing to stop, and
        // claiming otherwise would send a later `stop` to the wrong backend.
        *self.running.lock_or_recover() = Some(RunningBackend::Adapter(adapter));
        Ok(session)
    }

    fn stop(&self) {
        // Stop whichever one is up, not whichever one is currently preferred,
        // the user may have switched between starting a game and leaving it.
        match self.running.lock_or_recover().take() {
            Some(RunningBackend::Native) => {
                if let Some(native) = &self.native {
                    native.stop();
                }
            }
            Some(RunningBackend::Adapter(adapter)) => self.backend(adapter).stop(),
            // Nothing recorded: a start that failed part-way may still have
            // left a process behind, so stop all rather than guess.
            None => {
                self.java.stop();
                self.exp_java.stop();
                self.go.stop();
                if let Some(native) = &self.native {
                    native.stop();
                }
            }
        }
    }

    fn set_backend(&self, adapter: IceAdapter) {
        *self.preferred.lock_or_recover() = adapter;
    }

    fn set_host_backend(&self, adapter: IceAdapter) {
        *self.preferred_host.lock_or_recover() = adapter;
    }

    fn hosting_adapter(&self) -> IceAdapter {
        match adapter_override().unwrap_or_else(|| *self.preferred_host.lock_or_recover()) {
            IceAdapter::Go => IceAdapter::Go,
            IceAdapter::ExpJava => IceAdapter::ExpJava,
            _ => IceAdapter::Java,
        }
    }

    /// Pushed to all backends rather than only the selected one: the
    /// preference can change between this call and the next launch.
    fn set_debug_windows(&self, windows: IceDebugWindows) {
        self.java.set_debug_windows(windows);
        self.exp_java.set_debug_windows(windows);
        self.go.set_debug_windows(windows);
    }

    /// The same: both Java adapters are ice4j, and either may be next.
    fn set_allow_ipv6(&self, allow: bool) {
        self.java.set_allow_ipv6(allow);
        self.exp_java.set_allow_ipv6(allow);
    }

    fn set_native_network(&self, enabled: bool) {
        *self.native_network.lock_or_recover() = enabled;
    }

    fn set_engine_kind(&self, kind: EngineKind) {
        *self.engine_kind.lock_or_recover() = kind;
    }

    fn uses_native_network(&self) -> bool {
        adapter_override().is_none()
            && self.native.is_some()
            && *self.engine_kind.lock_or_recover() == EngineKind::Rebuilt
            && *self.native_network.lock_or_recover()
    }

    /// Asked of whichever backend is running. Pioneer has no status call, and
    /// saying so is more use than an empty table that looks like no peers.
    async fn relay_status(&self) -> RelayStatus {
        let running = *self.running.lock_or_recover();
        match running {
            Some(RunningBackend::Native) => match &self.native {
                Some(native) => native.relay_status().await,
                None => RelayStatus::Idle,
            },
            Some(RunningBackend::Adapter(IceAdapter::Go)) => RelayStatus::Unsupported {
                adapter: IceAdapter::Go,
            },
            Some(RunningBackend::Adapter(adapter)) => self.backend(adapter).relay_status().await,
            None => RelayStatus::Idle,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RelayMsg;
    use std::sync::atomic::{AtomicU32, Ordering};
    use tokio::sync::mpsc;

    #[derive(Default)]
    struct Counting {
        started: AtomicU32,
        stopped: AtomicU32,
        fail: bool,
    }

    #[async_trait]
    impl IcePort for Counting {
        async fn start(&self, _params: IceParams) -> Result<ConnectivitySession, String> {
            self.started.fetch_add(1, Ordering::SeqCst);
            if self.fail {
                return Err("no adapter".into());
            }
            let (_to_lobby_tx, to_lobby) = mpsc::channel::<RelayMsg>(1);
            let (from_lobby, _from_lobby_rx) = mpsc::channel::<RelayMsg>(1);
            Ok(ConnectivitySession {
                game_port: 1,
                to_lobby,
                from_lobby,
                native_network: false,
                force_relay: false,
                late_failure: None,
            })
        }
        fn stop(&self) {
            self.stopped.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn params() -> IceParams {
        titled("Friday 4v4")
    }

    fn titled(title: &str) -> IceParams {
        IceParams {
            player_id: 7,
            player_login: "Ada".into(),
            game_id: 1,
            init_mode: 0,
            game_title: title.into(),
            hosted: false,
        }
    }

    fn pair() -> (Arc<Counting>, Arc<Counting>, Arc<Counting>, SelectableIce) {
        let java = Arc::new(Counting::default());
        let exp_java = Arc::new(Counting::default());
        let go = Arc::new(Counting::default());
        let ice = SelectableIce::new(java.clone(), exp_java.clone(), go.clone());
        (java, exp_java, go, ice)
    }

    #[tokio::test]
    async fn java_is_the_default_backend() {
        let (java, _exp_java, go, ice) = pair();
        ice.start(params()).await.unwrap();
        assert_eq!(java.started.load(Ordering::SeqCst), 1);
        assert_eq!(go.started.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn dynamic_joins_a_marked_lobby_on_go_and_every_other_on_java() {
        let (java, exp_java, go, ice) = pair();
        ice.set_backend(IceAdapter::Dynamic);
        ice.start(titled("Friday 4v4 [go-adapter]")).await.unwrap();
        assert_eq!(go.started.load(Ordering::SeqCst), 1, "the host is on Go");
        ice.stop();
        ice.start(titled("Friday 4v4 [exp-java-adapter]"))
            .await
            .unwrap();
        assert_eq!(
            exp_java.started.load(Ordering::SeqCst),
            1,
            "the host is on Exp Java"
        );
        ice.stop();
        ice.start(titled("Friday 4v4")).await.unwrap();
        assert_eq!(java.started.load(Ordering::SeqCst), 1, "no mark, so Java");
        assert_eq!(go.started.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn an_explicit_choice_ignores_the_mark() {
        let (java, _exp_java, go, ice) = pair();
        ice.set_backend(IceAdapter::Java);
        ice.start(titled("Friday 4v4 [go-adapter]")).await.unwrap();
        assert_eq!(java.started.load(Ordering::SeqCst), 1);
        assert_eq!(go.started.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn hosting_has_its_own_choice() {
        let (_java, _exp_java, _go, ice) = pair();
        if adapter_override().is_some() {
            return;
        }
        assert_eq!(ice.hosting_adapter(), IceAdapter::Java, "the default");
        ice.set_backend(IceAdapter::Go);
        assert_eq!(
            ice.hosting_adapter(),
            IceAdapter::Java,
            "joining on Go says nothing about hosting"
        );
        ice.set_host_backend(IceAdapter::Go);
        assert_eq!(ice.hosting_adapter(), IceAdapter::Go);
        ice.set_host_backend(IceAdapter::ExpJava);
        assert_eq!(ice.hosting_adapter(), IceAdapter::ExpJava);
        ice.set_host_backend(IceAdapter::Dynamic);
        assert_eq!(
            ice.hosting_adapter(),
            IceAdapter::Java,
            "nobody to follow when hosting"
        );
    }

    #[tokio::test]
    async fn a_hosted_game_starts_on_the_hosting_choice() {
        // Joining on explicit Java while hosting on Go: the title carries the
        // mark, and the host's own game has to run on what the mark says.
        let (java, _exp_java, go, ice) = pair();
        if adapter_override().is_some() {
            return;
        }
        ice.set_backend(IceAdapter::Java);
        ice.set_host_backend(IceAdapter::Go);
        ice.start(IceParams {
            hosted: true,
            ..titled("Friday 4v4 [go-adapter]")
        })
        .await
        .unwrap();
        assert_eq!(go.started.load(Ordering::SeqCst), 1);
        assert_eq!(java.started.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn choosing_java_takes_effect_on_the_next_launch() {
        // The point of holding both: no restart.
        let (java, _exp_java, go, ice) = pair();
        ice.set_backend(IceAdapter::Java);
        ice.start(params()).await.unwrap();
        assert_eq!(java.started.load(Ordering::SeqCst), 1);
        assert_eq!(go.started.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn stop_reaches_the_backend_that_is_actually_running() {
        // Switching the preference mid-game must not leave the started
        // adapter alive while stopping an idle one.
        let (java, _exp_java, go, ice) = pair();
        ice.start(params()).await.unwrap();
        ice.set_backend(IceAdapter::Go);
        ice.stop();

        assert_eq!(java.stopped.load(Ordering::SeqCst), 1, "the running one");
        assert_eq!(go.stopped.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn stopping_without_a_started_backend_stops_both() {
        // A start that failed part-way may still have left a process behind.
        let (java, exp_java, go, ice) = pair();
        ice.stop();
        assert_eq!(java.stopped.load(Ordering::SeqCst), 1);
        assert_eq!(exp_java.stopped.load(Ordering::SeqCst), 1);
        assert_eq!(go.stopped.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_failed_default_start_does_not_fall_back_to_experimental_pioneer() {
        let java = Arc::new(Counting {
            fail: true,
            ..Counting::default()
        });
        let exp_java = Arc::new(Counting::default());
        let go = Arc::new(Counting::default());
        let ice = SelectableIce::new(java.clone(), exp_java.clone(), go.clone());

        let error = match ice.start(params()).await {
            Ok(_) => panic!("experimental fallback unexpectedly started"),
            Err(error) => error,
        };
        ice.stop();
        assert_eq!(java.started.load(Ordering::SeqCst), 1);
        assert_eq!(go.started.load(Ordering::SeqCst), 0);
        assert_eq!(java.stopped.load(Ordering::SeqCst), 1);
        assert_eq!(exp_java.stopped.load(Ordering::SeqCst), 1);
        assert_eq!(go.stopped.load(Ordering::SeqCst), 1);
        assert_eq!(error, "Java (faf-ice-adapter) could not start: no adapter");
    }

    #[tokio::test]
    async fn the_relay_status_comes_from_the_running_backend() {
        let (_java, _exp_java, _go, ice) = pair();
        assert_eq!(
            ice.relay_status().await,
            RelayStatus::Idle,
            "nothing running"
        );
        if adapter_override().is_some() {
            return;
        }
        ice.set_backend(IceAdapter::Go);
        ice.start(params()).await.unwrap();
        assert_eq!(
            ice.relay_status().await,
            RelayStatus::Unsupported {
                adapter: IceAdapter::Go
            }
        );
        ice.stop();
        assert_eq!(ice.relay_status().await, RelayStatus::Idle, "stopped");
    }

    #[test]
    fn the_override_spelling_is_forgiving() {
        assert_eq!(parse_adapter("go"), IceAdapter::Go);
        assert_eq!(parse_adapter("  GO "), IceAdapter::Go);
        assert_eq!(parse_adapter("pioneer"), IceAdapter::Go);
        assert_eq!(parse_adapter("faf-pioneer"), IceAdapter::Go);
        assert_eq!(parse_adapter("exp_java"), IceAdapter::ExpJava);
        assert_eq!(parse_adapter("exp-java"), IceAdapter::ExpJava);
        assert_eq!(parse_adapter("java"), IceAdapter::Java);
    }

    #[test]
    fn an_unrecognised_override_uses_the_production_backend() {
        for raw in ["", "golang", "rust", "  "] {
            assert_eq!(parse_adapter(raw), IceAdapter::Java, "{raw:?}");
        }
    }

    #[tokio::test]
    async fn rebuilt_engine_uses_native_when_enabled_and_falls_back_when_disabled() {
        if adapter_override().is_some() {
            return;
        }
        let java = Arc::new(Counting::default());
        let exp_java = Arc::new(Counting::default());
        let go = Arc::new(Counting::default());
        let native = Arc::new(Counting::default());
        let ice = SelectableIce::new(java.clone(), exp_java.clone(), go.clone())
            .with_native(native.clone());

        // Classic engine ignores native_network=true and uses Java.
        ice.set_engine_kind(EngineKind::Classic);
        ice.set_native_network(true);
        assert!(!ice.uses_native_network());
        ice.start(params()).await.unwrap();
        assert_eq!(java.started.load(Ordering::SeqCst), 1);
        assert_eq!(native.started.load(Ordering::SeqCst), 0);
        ice.stop();

        // Rebuilt engine with native_network=true and Dynamic/Java uses Native.
        ice.set_engine_kind(EngineKind::Rebuilt);
        assert!(ice.uses_native_network());
        ice.start(params()).await.unwrap();
        assert_eq!(native.started.load(Ordering::SeqCst), 1);
        ice.stop();
        assert_eq!(native.stopped.load(Ordering::SeqCst), 1);

        ice.set_backend(IceAdapter::Java);
        ice.start(params()).await.unwrap();
        assert_eq!(native.started.load(Ordering::SeqCst), 2);
        ice.stop();

        // Explicit Go / ExpJava or [go-adapter] Dynamic lobby bypasses Native.
        ice.set_backend(IceAdapter::Go);
        ice.start(params()).await.unwrap();
        assert_eq!(go.started.load(Ordering::SeqCst), 1);
        assert_eq!(native.started.load(Ordering::SeqCst), 2);
        ice.stop();

        ice.set_backend(IceAdapter::ExpJava);
        ice.start(params()).await.unwrap();
        assert_eq!(exp_java.started.load(Ordering::SeqCst), 1);
        assert_eq!(native.started.load(Ordering::SeqCst), 2);
        ice.stop();

        ice.set_backend(IceAdapter::Dynamic);
        ice.start(titled("4v4 [go-adapter]")).await.unwrap();
        assert_eq!(go.started.load(Ordering::SeqCst), 2);
        assert_eq!(native.started.load(Ordering::SeqCst), 2);
        ice.stop();

        // Rebuilt engine with native_network=false falls back to Java/Dynamic.
        ice.set_native_network(false);
        assert!(!ice.uses_native_network());
        ice.start(params()).await.unwrap();
        assert_eq!(java.started.load(Ordering::SeqCst), 2);
        ice.stop();
    }
}
