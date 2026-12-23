//! The game's GPGNet port, held by the client while the Java adapter starts.
//!
//! Forged Alliance is launched with `/gpgnet 127.0.0.1:<port>` and connects to
//! that port once it has loaded, eleven to thirteen seconds later. The Java
//! adapter takes about two seconds to bind it. Waiting for the adapter before
//! launching the game put those two seconds in front of the whole load (#511),
//! so the game is launched at once on a port this client opens itself, and the
//! connection is passed through to the adapter's own GPGNet port when the game
//! makes it.
//!
//! The game therefore never finds the port closed, whatever the adapter is
//! doing: a slow JVM, or a retry on other ports (`spawn_on_free_ports`), only
//! makes the connection wait. What Forged Alliance does with a refused GPGNet
//! connection is engine behaviour no reference client relies on, and this
//! means nothing here has to.
//!
//! Loopback only, so no firewall prompt, and the bytes are passed through
//! untouched: GPGNet is the adapter's protocol, not this client's. The one
//! exception is the link to the lobby (`faf_domain::protocol::lobby_link`),
//! which uses the same connection: its messages are taken out on the way to the
//! adapter and put in, between two others, on the way to the game.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use faf_domain::protocol::gpgnet::{self, Decoded, GpgMessage};
use faf_domain::protocol::lobby_link::{self, LinkMessage};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio::task::{AbortHandle, JoinSet};

use crate::ports::LobbyLink;
use crate::sync::LockExt;

/// How long a connection the game made before the adapter was up waits,
/// once joined to the adapter, before anything goes through. Enough for the
/// adapter to record the new connection; see `pass_through`.
const ADAPTER_SETTLE: Duration = Duration::from_millis(100);

/// How many messages of the link wait for the other side. More than a lobby
/// says in a burst; what doesn't fit is dropped rather than holding up GPGNet.
const LINK_QUEUE: usize = 64;

/// A GPGNet port open for one game. Dropping it closes the port and every
/// connection through it.
pub(crate) struct GpgNetProxy {
    port: u16,
    adapter: watch::Sender<Option<u16>>,
    serving: AbortHandle,
    lobby_link: Mutex<Option<LobbyLink>>,
}

/// The proxy's ends of the link to the lobby, shared by the connections the
/// game makes, of which there is one at a time.
#[derive(Clone)]
struct LinkEnds {
    from_lobby: mpsc::Sender<LinkMessage>,
    to_lobby: Arc<tokio::sync::Mutex<mpsc::Receiver<LinkMessage>>>,
}

impl GpgNetProxy {
    /// Open a port for the game.
    pub(crate) async fn open() -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let (adapter, adapter_port) = watch::channel(None);
        let (from_lobby, link_from) = mpsc::channel(LINK_QUEUE);
        let (link_to, to_lobby) = mpsc::channel(LINK_QUEUE);
        let link = LinkEnds {
            from_lobby,
            to_lobby: Arc::new(tokio::sync::Mutex::new(to_lobby)),
        };
        let serving =
            tokio::spawn(serve(listener, adapter_port, link, Instant::now())).abort_handle();
        Ok(Self {
            port,
            adapter,
            serving,
            lobby_link: Mutex::new(Some(LobbyLink {
                from_lobby: link_from,
                to_lobby: link_to,
            })),
        })
    }

    /// The port the game is launched with.
    pub(crate) fn port(&self) -> u16 {
        self.port
    }

    /// The link to the lobby of the game that connects here, once.
    pub(crate) fn take_lobby_link(&self) -> Option<LobbyLink> {
        self.lobby_link.lock_or_recover().take()
    }

    /// Where to say which port the adapter's GPGNet server listens on, once
    /// it does. A connection the game made before that waits for it.
    pub(crate) fn adapter_port(&self) -> watch::Sender<Option<u16>> {
        self.adapter.clone()
    }
}

impl Drop for GpgNetProxy {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

/// Accept the game's connections and pass each one through to the adapter.
///
/// The connections live in a `JoinSet` owned by this task, so stopping the
/// task closes them too.
async fn serve(
    listener: TcpListener,
    adapter_port: watch::Receiver<Option<u16>>,
    link: LinkEnds,
    opened: Instant,
) {
    let mut connections = JoinSet::new();
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            Some(_) = connections.join_next(), if !connections.is_empty() => continue,
        };
        let game = match accepted {
            Ok((game, _)) => game,
            Err(error) => {
                tracing::warn!(%error, "the game's GPGNet port could not accept a connection");
                continue;
            }
        };
        let adapter_port = adapter_port.clone();
        connections.spawn(pass_through(game, adapter_port, link.clone(), opened));
    }
}

/// One connection from the game, joined to the adapter's GPGNet server as
/// soon as that is known.
async fn pass_through(
    mut game: TcpStream,
    mut adapter_port: watch::Receiver<Option<u16>>,
    link: LinkEnds,
    opened: Instant,
) {
    let connected = Instant::now();
    let ahead_of_the_adapter = adapter_port.borrow().is_none();
    let Ok(port) = adapter_port
        .wait_for(Option::is_some)
        .await
        .map(|port| port.unwrap_or_default())
    else {
        // The adapter never came up; the launcher stops the game for that.
        return;
    };
    tracing::info!(
        milliseconds = opened.elapsed().as_millis() as u64,
        waited_for_the_adapter_ms = connected.elapsed().as_millis() as u64,
        "the game connected to GPGNet"
    );
    let mut adapter = match TcpStream::connect(("127.0.0.1", port)).await {
        Ok(adapter) => adapter,
        Err(error) => {
            tracing::warn!(%error, port, "the adapter's GPGNet port refused the game's connection");
            return;
        }
    };
    // GPGNet is a handful of small messages, each of which someone waits on.
    let _ = game.set_nodelay(true);
    let _ = adapter.set_nodelay(true);
    // The adapter reads a new connection before it has recorded it, and a
    // `GameState` handled in that moment throws and drops the connection,
    // which leaves the game on "Connecting…" (java-ice-adapter 3.3.16,
    // `GPGNetServer.GPGNetClient`). A game that was ahead of the adapter has
    // said `Idle` already, so it would arrive in that moment: it waits a
    // little first. `hand_over_the_game_connection` keeps the moment short.
    if ahead_of_the_adapter {
        tokio::time::sleep(ADAPTER_SETTLE).await;
    }
    let (from_game, to_game) = game.split();
    let (from_adapter, to_adapter) = adapter.split();
    let mut to_lobby = link.to_lobby.lock().await;
    if let Err(error) = tokio::try_join!(
        game_to_adapter(from_game, to_adapter, &link.from_lobby),
        adapter_to_game(from_adapter, to_game, &mut to_lobby),
    ) {
        tracing::debug!(%error, "the GPGNet connection ended");
    }
}

/// Cuts a GPGNet stream into its messages.
#[derive(Default)]
struct Frames {
    buffer: Vec<u8>,
    /// The stream is not GPGNet after all. It goes through as it is from
    /// there on: judging it is the adapter's business.
    unreadable: bool,
}

impl Frames {
    /// Adds what was read and gives back the bytes that can go on: all whole
    /// messages but those `taken` says it took.
    fn read(&mut self, bytes: &[u8], mut taken: impl FnMut(&GpgMessage) -> bool) -> Vec<u8> {
        self.buffer.extend_from_slice(bytes);
        let mut onward = Vec::with_capacity(self.buffer.len());
        let mut position = 0;
        while !self.unreadable {
            match gpgnet::decode(&self.buffer[position..]) {
                Decoded::Complete(message, length) => {
                    if !taken(&message) {
                        onward.extend_from_slice(&self.buffer[position..position + length]);
                    }
                    position += length;
                }
                Decoded::Incomplete => break,
                Decoded::Invalid(reason) => {
                    tracing::warn!(reason, "unreadable GPGNet; it goes through as it is");
                    self.unreadable = true;
                }
            }
        }
        self.buffer.drain(..position);
        if self.unreadable {
            onward.append(&mut self.buffer);
        }
        onward
    }
}

/// Everything the game says, but for what the lobby says to this client.
async fn game_to_adapter(
    mut game: impl AsyncRead + Unpin,
    mut adapter: impl AsyncWrite + Unpin,
    from_lobby: &mpsc::Sender<LinkMessage>,
) -> std::io::Result<()> {
    let mut frames = Frames::default();
    let mut chunk = vec![0; 8 * 1024];
    loop {
        let read = game.read(&mut chunk).await?;
        if read == 0 {
            break;
        }
        let onward = frames.read(&chunk[..read], |message| {
            if message.command != lobby_link::COMMAND {
                return false;
            }
            match LinkMessage::from_gpgnet(message) {
                Ok(message) => {
                    if from_lobby.try_send(message).is_err() {
                        tracing::debug!("nobody takes the lobby's messages; one was dropped");
                    }
                }
                Err(reason) => tracing::warn!(%reason, "unreadable message from the lobby"),
            }
            true
        });
        adapter.write_all(&onward).await?;
    }
    adapter.write_all(&frames.buffer).await?;
    adapter.shutdown().await
}

/// Everything the adapter says, and between its messages those to the lobby.
async fn adapter_to_game(
    mut adapter: impl AsyncRead + Unpin,
    mut game: impl AsyncWrite + Unpin,
    to_lobby: &mut mpsc::Receiver<LinkMessage>,
) -> std::io::Result<()> {
    let mut frames = Frames::default();
    let mut chunk = vec![0; 8 * 1024];
    loop {
        // Both can be given up half-way without losing anything.
        let read = tokio::select! {
            read = adapter.read(&mut chunk) => read?,
            Some(message) = to_lobby.recv(), if !frames.unreadable => {
                for part in message.to_gpgnet() {
                    game.write_all(&gpgnet::encode(&part)).await?;
                }
                continue;
            }
        };
        if read == 0 {
            break;
        }
        game.write_all(&frames.read(&chunk[..read], |_| false))
            .await?;
    }
    game.write_all(&frames.buffer).await?;
    game.shutdown().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::protocol::gpgnet::GpgArg;
    use serde_json::json;

    /// The adapter's side: answers what it reads with `reply`.
    async fn adapter_answering(reply: &'static [u8]) -> (u16, tokio::task::JoinHandle<Vec<u8>>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let answering = tokio::spawn(async move {
            let (mut game, _) = listener.accept().await.unwrap();
            let mut heard = vec![0; 4];
            game.read_exact(&mut heard).await.unwrap();
            game.write_all(reply).await.unwrap();
            heard
        });
        (port, answering)
    }

    #[tokio::test]
    async fn a_game_that_connects_before_the_adapter_is_up_waits_for_it() {
        let proxy = GpgNetProxy::open().await.unwrap();
        let mut game = TcpStream::connect(("127.0.0.1", proxy.port()))
            .await
            .expect("the port is open before the adapter exists");
        game.write_all(b"Idle").await.unwrap();

        // The adapter comes up afterwards, on a port of its own.
        tokio::time::sleep(Duration::from_millis(100)).await;
        let (port, adapter) = adapter_answering(b"CreateLobby").await;
        proxy.adapter_port().send(Some(port)).unwrap();

        let mut answer = vec![0; b"CreateLobby".len()];
        tokio::time::timeout(Duration::from_secs(5), game.read_exact(&mut answer))
            .await
            .expect("the adapter's answer reaches the game")
            .unwrap();
        assert_eq!(answer, b"CreateLobby");
        assert_eq!(
            adapter.await.unwrap(),
            b"Idle",
            "what the game said before is not lost"
        );
    }

    /// The adapter records a new connection a moment after it accepts it,
    /// and what reaches it before then is lost with the connection.
    #[tokio::test]
    async fn what_a_waiting_game_said_reaches_the_adapter_only_after_it_settles() {
        let proxy = GpgNetProxy::open().await.unwrap();
        let mut game = TcpStream::connect(("127.0.0.1", proxy.port()))
            .await
            .unwrap();
        game.write_all(b"Idle").await.unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;

        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let adapter = tokio::spawn(async move {
            let (mut game, _) = listener.accept().await.unwrap();
            let accepted = Instant::now();
            let mut heard = vec![0; 4];
            game.read_exact(&mut heard).await.unwrap();
            (heard, accepted.elapsed())
        });
        proxy.adapter_port().send(Some(port)).unwrap();

        let (heard, after) = tokio::time::timeout(Duration::from_secs(5), adapter)
            .await
            .expect("what the game said goes through in the end")
            .unwrap();
        assert_eq!(heard, b"Idle");
        // Half, as the adapter's side may see the connection a little late.
        assert!(
            after >= ADAPTER_SETTLE / 2,
            "the game's `Idle` reached the adapter {after:?} after it accepted"
        );
    }

    #[tokio::test]
    async fn a_game_that_connects_after_the_adapter_is_up_goes_straight_through() {
        let proxy = GpgNetProxy::open().await.unwrap();
        let (port, adapter) = adapter_answering(b"ok").await;
        proxy.adapter_port().send(Some(port)).unwrap();

        let mut game = TcpStream::connect(("127.0.0.1", proxy.port()))
            .await
            .unwrap();
        game.write_all(b"Idle").await.unwrap();
        let mut answer = vec![0; 2];
        tokio::time::timeout(Duration::from_secs(5), game.read_exact(&mut answer))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(answer, b"ok");
        assert_eq!(adapter.await.unwrap(), b"Idle");
    }

    /// Reads one message, however the bytes arrive.
    async fn next_message(stream: &mut TcpStream) -> GpgMessage {
        let mut buffer = Vec::new();
        loop {
            if let Decoded::Complete(message, length) = gpgnet::decode(&buffer) {
                assert_eq!(length, buffer.len(), "one message at a time");
                return message;
            }
            buffer.push(stream.read_u8().await.unwrap());
        }
    }

    #[tokio::test]
    async fn the_lobbys_messages_stay_here_and_ours_reach_it_between_the_adapters() {
        let proxy = GpgNetProxy::open().await.unwrap();
        let mut link = proxy.take_lobby_link().expect("the first to ask gets it");
        assert!(proxy.take_lobby_link().is_none(), "and nobody after them");
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        proxy.adapter_port().send(Some(port)).unwrap();
        let mut game = TcpStream::connect(("127.0.0.1", proxy.port()))
            .await
            .unwrap();
        let (mut adapter, _) = listener.accept().await.unwrap();

        let state = |state: &str| GpgMessage::new("GameState", vec![GpgArg::Str(state.into())]);
        let hello = r#"{"type":"Hello","payload":{"version":1}}"#;
        let mut said = gpgnet::encode(&state("Idle"));
        said.extend(gpgnet::encode(&GpgMessage::new(
            lobby_link::COMMAND,
            vec![GpgArg::Str(hello.into())],
        )));
        said.extend(gpgnet::encode(&state("Lobby")));
        // cut in the middle of the lobby's message
        let (first, second) = said.split_at(60);
        game.write_all(first).await.unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;
        game.write_all(second).await.unwrap();

        assert_eq!(next_message(&mut adapter).await, state("Idle"));
        assert_eq!(next_message(&mut adapter).await, state("Lobby"));
        assert_eq!(
            link.from_lobby.recv().await,
            Some(LinkMessage::new("Hello", json!({ "version": 1 })))
        );

        // half a message of the adapter's is no place for one of ours
        let host = GpgMessage::new("HostGame", vec![GpgArg::Str("scmp_009".into())]);
        let ours = LinkMessage::new("Theme", json!({ "theme": "forgeDark" }));
        let bytes = gpgnet::encode(&host);
        adapter.write_all(&bytes[..10]).await.unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;
        link.to_lobby.send(ours.clone()).await.unwrap();
        assert_eq!([next_message(&mut game).await], ours.to_gpgnet()[..]);
        adapter.write_all(&bytes[10..]).await.unwrap();
        assert_eq!(next_message(&mut game).await, host);
    }

    #[tokio::test]
    async fn closing_the_proxy_closes_the_games_connection() {
        let proxy = GpgNetProxy::open().await.unwrap();
        let mut game = TcpStream::connect(("127.0.0.1", proxy.port()))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(proxy);

        let mut byte = [0; 1];
        let read = tokio::time::timeout(Duration::from_secs(5), game.read(&mut byte))
            .await
            .expect("the connection is closed, not left waiting");
        assert!(matches!(read, Ok(0) | Err(_)));
    }
}
