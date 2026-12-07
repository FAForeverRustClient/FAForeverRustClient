//! Native ICE backend for the rebuilt engine (`faf-re` `/nativenet`).
//!
//! Instead of spawning an external Java or Go ICE adapter process, `faf-re`
//! runs its own libjuice ICE agent inside the game process. The client's role
//! is only to:
//!
//! 1. Fetch `GET /ice/session/game/{id}` (waiting up to ~10s before launch so
//!    `forceRelay` is known for `/nativenetrelay`, with background retry on
//!    timeout).
//! 2. Listen on a local GPGNet TCP port (`/gpgnet 127.0.0.1:<port>`).
//! 3. Send `IceServers` and `CreateLobby` when the game reports `GameState Idle`.
//! 4. Forward `HostGame`, `JoinGame`, `ConnectToPeer` (preserving `offer`),
//!    `DisconnectFromPeer`, `IceMsg`, and game telemetry bidirectionally without
//!    rewriting addresses or dropping arguments.

use std::collections::{BTreeMap, VecDeque};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use faf_domain::protocol::gpgnet::{self, GpgArg, GpgMessage};
use faf_domain::state::{RelayPeer, RelaySnapshot, RelayStatus};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

use crate::infra::connectivity::IceSessionMemory;
use crate::infra::ice_java::{fetch_ice_servers_retrying, IceServers};
use crate::infra::session::TokenStore;
use crate::ports::{ConnectivitySession, IceParams, IcePort, RelayMsg};
use crate::sync::LockExt;

/// How long `NativeIce::start` waits for `GET /ice/session/game/{id}` before
/// launching the game without `/nativenetrelay` and continuing in the
/// background.
const PRELAUNCH_ICE_SERVERS_TIMEOUT: Duration = Duration::from_secs(10);

/// Maximum number of outbound GPGNet messages queued before the game connects.
const MAX_PENDING_OUTBOUND: usize = 1024;

#[derive(Debug, Clone, Default)]
struct NativeStatusState {
    running: bool,
    game_state: String,
    game_connected: bool,
    peers: BTreeMap<i32, RelayPeer>,
}

impl NativeStatusState {
    fn snapshot(&self) -> RelayStatus {
        if !self.running {
            return RelayStatus::Idle;
        }
        RelayStatus::Live {
            snapshot: RelaySnapshot {
                adapter_version: "native".to_string(),
                game_state: self.game_state.clone(),
                game_connected: self.game_connected,
                peers: self.peers.values().cloned().collect(),
            },
        }
    }
}

/// Built-in GPGNet bridge for `faf-re` `/nativenet`.
pub struct NativeIce {
    http: reqwest::Client,
    api_base: String,
    tokens: TokenStore,
    memory: IceSessionMemory,
    status: Arc<Mutex<NativeStatusState>>,
    stop_tx: Mutex<Option<watch::Sender<bool>>>,
    task: Mutex<Option<JoinHandle<()>>>,
}

impl NativeIce {
    pub fn new(api_base: impl Into<String>, tokens: TokenStore, memory: IceSessionMemory) -> Self {
        Self {
            http: crate::infra::http::shared_http_client(),
            api_base: api_base.into(),
            tokens,
            memory,
            status: Arc::new(Mutex::new(NativeStatusState::default())),
            stop_tx: Mutex::new(None),
            task: Mutex::new(None),
        }
    }

    pub fn faf(tokens: TokenStore, memory: IceSessionMemory) -> Self {
        let api_base = std::env::var("FAF_API_BASE")
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "https://api.faforever.com".to_string());
        Self::new(api_base, tokens, memory)
    }
}

#[async_trait]
impl IcePort for NativeIce {
    async fn start(&self, params: IceParams) -> Result<ConnectivitySession, String> {
        self.stop();

        let token = self
            .tokens
            .get()
            .ok_or_else(|| "not signed in to fetch ICE servers".to_string())?;

        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .map_err(|e| format!("failed to bind native GPGNet port: {e}"))?;
        let game_port = listener
            .local_addr()
            .map_err(|e| format!("failed to read bound GPGNet port: {e}"))?
            .port();

        let (servers_tx, servers_rx) = mpsc::channel::<Vec<Value>>(4);
        let prelaunch = tokio::time::timeout(
            PRELAUNCH_ICE_SERVERS_TIMEOUT,
            fetch_ice_servers_retrying(&self.http, &self.api_base, &token, params.game_id),
        )
        .await;

        let (force_relay, needs_background_fetch) = match prelaunch {
            Ok(Ok(IceServers {
                servers,
                force_relay,
            })) => {
                self.memory.remember_servers(params.game_id, &servers);
                let _ = servers_tx.send(servers).await;
                (force_relay, false)
            }
            Ok(Err(reason)) => {
                tracing::warn!(
                    game_id = params.game_id,
                    %reason,
                    "pre-launch ICE server fetch failed; retrying in background"
                );
                (false, true)
            }
            Err(_) => {
                tracing::warn!(
                    game_id = params.game_id,
                    timeout_secs = PRELAUNCH_ICE_SERVERS_TIMEOUT.as_secs(),
                    "pre-launch ICE server fetch timed out; launching without /nativenetrelay and retrying in background"
                );
                (false, true)
            }
        };

        let (to_lobby_tx, to_lobby_rx) = mpsc::channel::<RelayMsg>(128);
        let (from_lobby_tx, from_lobby_rx) = mpsc::channel::<RelayMsg>(128);
        let (stop_tx, stop_rx) = watch::channel(false);

        *self.status.lock_or_recover() = NativeStatusState {
            running: true,
            game_state: String::new(),
            game_connected: false,
            peers: BTreeMap::new(),
        };

        if needs_background_fetch {
            let http = self.http.clone();
            let api_base = self.api_base.clone();
            let memory = self.memory.clone();
            let game_id = params.game_id;
            let mut bg_stop = stop_rx.clone();
            tokio::spawn(async move {
                background_fetch_servers(
                    http,
                    api_base,
                    token,
                    game_id,
                    memory,
                    servers_tx,
                    &mut bg_stop,
                )
                .await;
            });
        } else {
            drop(servers_tx);
        }

        let status = Arc::clone(&self.status);
        let handle = tokio::spawn(async move {
            run_gpgnet_bridge(
                listener,
                params,
                to_lobby_tx,
                from_lobby_rx,
                servers_rx,
                status,
                stop_rx,
            )
            .await;
        });

        *self.stop_tx.lock_or_recover() = Some(stop_tx);
        *self.task.lock_or_recover() = Some(handle);

        Ok(ConnectivitySession {
            game_port,
            to_lobby: to_lobby_rx,
            from_lobby: from_lobby_tx,
            native_network: true,
            force_relay,
            late_failure: None,
        })
    }

    fn stop(&self) {
        if let Some(tx) = self.stop_tx.lock_or_recover().take() {
            let _ = tx.send(true);
        }
        if let Some(handle) = self.task.lock_or_recover().take() {
            handle.abort();
        }
        *self.status.lock_or_recover() = NativeStatusState::default();
    }

    async fn relay_status(&self) -> RelayStatus {
        self.status.lock_or_recover().snapshot()
    }
}

async fn background_fetch_servers(
    http: reqwest::Client,
    api_base: String,
    token: String,
    game_id: i32,
    memory: IceSessionMemory,
    servers_tx: mpsc::Sender<Vec<Value>>,
    stop_rx: &mut watch::Receiver<bool>,
) {
    loop {
        if *stop_rx.borrow() {
            return;
        }
        match fetch_ice_servers_retrying(&http, &api_base, &token, game_id).await {
            Ok(IceServers { servers, .. }) => {
                memory.remember_servers(game_id, &servers);
                let _ = servers_tx.send(servers).await;
                return;
            }
            Err(reason) => {
                tracing::warn!(game_id, %reason, "background ICE server fetch failed; retrying");
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                    _ = stop_rx.changed() => {
                        if *stop_rx.borrow() {
                            return;
                        }
                    }
                }
            }
        }
    }
}

async fn run_gpgnet_bridge(
    listener: TcpListener,
    params: IceParams,
    to_lobby: mpsc::Sender<RelayMsg>,
    mut from_lobby: mpsc::Receiver<RelayMsg>,
    mut servers_rx: mpsc::Receiver<Vec<Value>>,
    status: Arc<Mutex<NativeStatusState>>,
    mut stop_rx: watch::Receiver<bool>,
) {
    let mut latest_servers: Option<Vec<Value>> = None;
    let mut pending_outbound: VecDeque<GpgMessage> = VecDeque::new();
    let mut idle_sent = false;
    let mut ice_servers_sent = false;

    // Drain any already-buffered initial IceServers before accepting.
    while let Ok(servers) = servers_rx.try_recv() {
        latest_servers = Some(servers);
    }

    loop {
        if *stop_rx.borrow() {
            break;
        }

        tokio::select! {
            accept = listener.accept() => {
                match accept {
                    Ok((stream, _)) => {
                        let _ = stream.set_nodelay(true);
                        {
                            let mut st = status.lock_or_recover();
                            st.game_connected = true;
                        }
                        let should_continue = handle_game_connection(
                            stream,
                            &params,
                            &to_lobby,
                            &mut from_lobby,
                            &mut servers_rx,
                            &mut latest_servers,
                            &mut pending_outbound,
                            &mut idle_sent,
                            &mut ice_servers_sent,
                            &status,
                            &mut stop_rx,
                        ).await;
                        {
                            let mut st = status.lock_or_recover();
                            st.game_connected = false;
                        }
                        if !should_continue {
                            break;
                        }
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "native GPGNet accept failed");
                        break;
                    }
                }
            }
            maybe_servers = servers_rx.recv() => {
                if let Some(servers) = maybe_servers {
                    latest_servers = Some(servers);
                }
            }
            maybe_msg = from_lobby.recv() => {
                match maybe_msg {
                    Some(msg) => {
                        if pending_outbound.len() >= MAX_PENDING_OUTBOUND {
                            pending_outbound.pop_front();
                        }
                        pending_outbound.push_back(relay_to_gpg(&msg));
                    }
                    None => break,
                }
            }
            _ = stop_rx.changed() => {
                if *stop_rx.borrow() {
                    break;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_game_connection(
    mut stream: TcpStream,
    params: &IceParams,
    to_lobby: &mpsc::Sender<RelayMsg>,
    from_lobby: &mut mpsc::Receiver<RelayMsg>,
    servers_rx: &mut mpsc::Receiver<Vec<Value>>,
    latest_servers: &mut Option<Vec<Value>>,
    pending_outbound: &mut VecDeque<GpgMessage>,
    idle_sent: &mut bool,
    ice_servers_sent: &mut bool,
    status: &Arc<Mutex<NativeStatusState>>,
    stop_rx: &mut watch::Receiver<bool>,
) -> bool {
    let mut read_buf: Vec<u8> = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];

    while let Some(msg) = pending_outbound.pop_front() {
        if send_gpg(&mut stream, &msg).await.is_err() {
            return true;
        }
    }

    loop {
        if *stop_rx.borrow() {
            return false;
        }

        tokio::select! {
            read = stream.read(&mut chunk) => {
                match read {
                    Ok(0) => return true,
                    Ok(n) => {
                        read_buf.extend_from_slice(&chunk[..n]);
                        let drained = gpgnet::drain(&mut read_buf);
                        for msg in drained.messages {
                            update_status_from_game(status, &msg);
                            let is_idle = msg.command == "GameState"
                                && matches!(msg.args.first(), Some(GpgArg::Str(s)) if s == "Idle");

                            if to_lobby.send(gpg_to_relay(&msg)).await.is_err() {
                                return false;
                            }

                            if is_idle && !*idle_sent {
                                *idle_sent = true;
                                if let Some(servers) = latest_servers.as_ref() {
                                    if send_gpg(&mut stream, &build_ice_servers_msg(servers)).await.is_err() {
                                        return true;
                                    }
                                    *ice_servers_sent = true;
                                }
                                let create_lobby = build_create_lobby_msg(
                                    params.init_mode,
                                    &params.player_login,
                                    params.player_id,
                                );
                                if send_gpg(&mut stream, &create_lobby).await.is_err() {
                                    return true;
                                }
                            }
                        }
                        if let Some(reason) = drained.invalid {
                            tracing::warn!(reason, "invalid GPGNet frame from game");
                            return true;
                        }
                    }
                    Err(e) => {
                        tracing::debug!(error = %e, "native GPGNet read closed");
                        return true;
                    }
                }
            }
            maybe_servers = servers_rx.recv() => {
                if let Some(servers) = maybe_servers {
                    *latest_servers = Some(servers.clone());
                    if *idle_sent {
                        if send_gpg(&mut stream, &build_ice_servers_msg(&servers)).await.is_err() {
                            return true;
                        }
                        *ice_servers_sent = true;
                    }
                }
            }
            maybe_msg = from_lobby.recv() => {
                match maybe_msg {
                    Some(msg) => {
                        update_status_from_lobby(status, &msg);
                        if send_gpg(&mut stream, &relay_to_gpg(&msg)).await.is_err() {
                            return true;
                        }
                    }
                    None => return false,
                }
            }
            _ = stop_rx.changed() => {
                if *stop_rx.borrow() {
                    return false;
                }
            }
        }
    }
}

async fn send_gpg(stream: &mut TcpStream, msg: &GpgMessage) -> std::io::Result<()> {
    let bytes = gpgnet::encode(msg);
    stream.write_all(&bytes).await?;
    stream.flush().await
}

fn update_status_from_game(status: &Arc<Mutex<NativeStatusState>>, msg: &GpgMessage) {
    let mut st = status.lock_or_recover();
    if msg.command == "GameState" {
        if let Some(GpgArg::Str(state)) = msg.args.first() {
            st.game_state = state.clone();
        }
    }
}

fn update_status_from_lobby(status: &Arc<Mutex<NativeStatusState>>, msg: &RelayMsg) {
    let mut st = status.lock_or_recover();
    match msg.command.as_str() {
        "JoinGame" => {
            // JoinGame [login, host_id]
            let login = msg
                .args
                .first()
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if let Some(peer_id) = msg.args.get(1).and_then(Value::as_i64).map(|v| v as i32) {
                st.peers.entry(peer_id).or_insert_with(|| RelayPeer {
                    player_id: peer_id,
                    login,
                    state: "connecting".to_string(),
                    connected: false,
                    local_candidate: String::new(),
                    remote_candidate: String::new(),
                });
            }
        }
        "ConnectToPeer" => {
            // ConnectToPeer [login, peer_id, offer]
            let login = msg
                .args
                .first()
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if let Some(peer_id) = msg.args.get(1).and_then(Value::as_i64).map(|v| v as i32) {
                st.peers.entry(peer_id).or_insert_with(|| RelayPeer {
                    player_id: peer_id,
                    login,
                    state: "connecting".to_string(),
                    connected: false,
                    local_candidate: String::new(),
                    remote_candidate: String::new(),
                });
            }
        }
        "DisconnectFromPeer" => {
            if let Some(peer_id) = msg.args.first().and_then(Value::as_i64).map(|v| v as i32) {
                st.peers.remove(&peer_id);
            }
        }
        "IceMsg" => {
            if let Some(peer_id) = msg.args.first().and_then(Value::as_i64).map(|v| v as i32) {
                if let Some(peer) = st.peers.get_mut(&peer_id) {
                    peer.state = "exchanging".to_string();
                }
            }
        }
        _ => {}
    }
}

pub(crate) fn build_ice_servers_msg(servers: &[Value]) -> GpgMessage {
    GpgMessage::new(
        "IceServers",
        vec![GpgArg::Str(json!({ "servers": servers }).to_string())],
    )
}

pub(crate) fn build_create_lobby_msg(
    init_mode: i32,
    player_login: &str,
    player_id: i32,
) -> GpgMessage {
    GpgMessage::new(
        "CreateLobby",
        vec![
            GpgArg::Int(init_mode),
            GpgArg::Int(0),
            GpgArg::Str(player_login.to_string()),
            GpgArg::Int(player_id),
            GpgArg::Int(1),
        ],
    )
}

pub(crate) fn gpg_to_relay(msg: &GpgMessage) -> RelayMsg {
    RelayMsg {
        command: msg.command.clone(),
        args: msg
            .args
            .iter()
            .map(|arg| match arg {
                GpgArg::Int(n) => json!(*n),
                GpgArg::Str(s) => Value::String(s.clone()),
            })
            .collect(),
    }
}

pub(crate) fn relay_to_gpg(msg: &RelayMsg) -> GpgMessage {
    GpgMessage::new(
        msg.command.clone(),
        msg.args
            .iter()
            .map(|arg| match arg {
                Value::Number(n) => {
                    if let Some(i) = n.as_i64() {
                        GpgArg::Int(i as i32)
                    } else if let Some(u) = n.as_u64() {
                        GpgArg::Int(u as i32)
                    } else {
                        GpgArg::Str(n.to_string())
                    }
                }
                Value::Bool(b) => GpgArg::Int(i32::from(*b)),
                Value::String(s) => GpgArg::Str(s.clone()),
                other => GpgArg::Str(other.to_string()),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_and_gpg_conversion_preserves_connect_to_peer_offer_and_ice_msg() {
        let lobby_connect = RelayMsg {
            command: "ConnectToPeer".into(),
            args: vec![json!("Peer"), json!(42), json!(1)],
        };
        let gpg = relay_to_gpg(&lobby_connect);
        assert_eq!(gpg.command, "ConnectToPeer");
        assert_eq!(
            gpg.args,
            vec![GpgArg::Str("Peer".into()), GpgArg::Int(42), GpgArg::Int(1),]
        );
        assert_eq!(gpg_to_relay(&gpg), lobby_connect);

        let game_ice = GpgMessage::new(
            "IceMsg",
            vec![GpgArg::Int(42), GpgArg::Str(r#"{"type":"offer"}"#.into())],
        );
        let relay = gpg_to_relay(&game_ice);
        assert_eq!(relay.command, "IceMsg");
        assert_eq!(relay.args, vec![json!(42), json!(r#"{"type":"offer"}"#)]);
        assert_eq!(relay_to_gpg(&relay), game_ice);
    }

    #[test]
    fn create_lobby_and_ice_servers_match_native_contract() {
        let lobby = build_create_lobby_msg(1, "Ada", 77);
        assert_eq!(lobby.command, "CreateLobby");
        assert_eq!(
            lobby.args,
            vec![
                GpgArg::Int(1),
                GpgArg::Int(0),
                GpgArg::Str("Ada".into()),
                GpgArg::Int(77),
                GpgArg::Int(1),
            ]
        );

        let servers = build_ice_servers_msg(&[json!({"urls": ["stun:stun.faforever.com:3478"]})]);
        assert_eq!(servers.command, "IceServers");
        assert_eq!(servers.args.len(), 1);
        let GpgArg::Str(payload) = &servers.args[0] else {
            panic!("expected string payload");
        };
        let parsed: Value = serde_json::from_str(payload).unwrap();
        assert_eq!(
            parsed["servers"][0]["urls"][0],
            "stun:stun.faforever.com:3478"
        );
    }

    #[tokio::test]
    async fn gpgnet_bridge_sends_ice_servers_and_create_lobby_on_idle_and_forwards_ice_msg() {
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();

        let (to_lobby_tx, mut to_lobby_rx) = mpsc::channel(16);
        let (from_lobby_tx, from_lobby_rx) = mpsc::channel(16);
        let (servers_tx, servers_rx) = mpsc::channel(4);
        let (stop_tx, stop_rx) = watch::channel(false);
        let status = Arc::new(Mutex::new(NativeStatusState {
            running: true,
            ..Default::default()
        }));

        servers_tx
            .send(vec![json!({"urls": ["stun:127.0.0.1:3478"]})])
            .await
            .unwrap();

        let params = IceParams {
            player_id: 7,
            player_login: "Ada".into(),
            game_id: 99,
            init_mode: 0,
            game_title: "Test".into(),
            hosted: true,
        };

        let task = tokio::spawn(run_gpgnet_bridge(
            listener,
            params,
            to_lobby_tx,
            from_lobby_rx,
            servers_rx,
            Arc::clone(&status),
            stop_rx,
        ));

        let mut game = TcpStream::connect(SocketAddr::from(([127, 0, 0, 1], port)))
            .await
            .unwrap();
        let idle = GpgMessage::new("GameState", vec![GpgArg::Str("Idle".into())]);
        game.write_all(&gpgnet::encode(&idle)).await.unwrap();

        let relayed_idle = to_lobby_rx.recv().await.unwrap();
        assert_eq!(relayed_idle.command, "GameState");
        assert_eq!(relayed_idle.args, vec![json!("Idle")]);

        // Read IceServers and CreateLobby from the bridge.
        let mut buf = Vec::new();
        let mut received = Vec::new();
        let mut tmp = [0u8; 1024];
        while received.len() < 2 {
            let n = game.read(&mut tmp).await.unwrap();
            assert!(n > 0);
            buf.extend_from_slice(&tmp[..n]);
            received.extend(gpgnet::drain(&mut buf).messages);
        }
        assert_eq!(received[0].command, "IceServers");
        assert_eq!(received[1].command, "CreateLobby");

        // Forward ConnectToPeer from lobby -> game with offer int preserved.
        from_lobby_tx
            .send(RelayMsg {
                command: "ConnectToPeer".into(),
                args: vec![json!("Bob"), json!(12), json!(1)],
            })
            .await
            .unwrap();
        let mut received2 = Vec::new();
        while received2.is_empty() {
            let n = game.read(&mut tmp).await.unwrap();
            assert!(n > 0);
            buf.extend_from_slice(&tmp[..n]);
            received2.extend(gpgnet::drain(&mut buf).messages);
        }
        assert_eq!(received2[0].command, "ConnectToPeer");
        assert_eq!(received2[0].args[2], GpgArg::Int(1));

        let _ = stop_tx.send(true);
        let _ = task.await;
    }
}
