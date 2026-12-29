//! A stand-in for Forged Alliance and the ICE adapter in front of it.
//!
//! It says what the game says in a matchmaker lobby (`AutolobbyController.lua`,
//! `UserSync.lua` in FAForever/fa), and reads team and start spot from the
//! command line the client built, as the game does. It simulates nothing: the
//! test decides when the match ends and who won. What the players would tell
//! each other directly goes through the [`Match`] they share.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use faf_app::infra::fake_ports;
use faf_app::ports::{
    ConnectivitySession, GameLaunchParams, IceParams, IcePort, InstallPresence, ProcessPort,
    RelayMsg,
};
use faf_app::Ports;
use serde_json::{json, Value};
use tokio::sync::{mpsc, watch};

#[derive(Clone)]
struct Seat {
    team: i32,
    start_spot: i32,
    faction: i32,
}

/// One match, as its players' games see it.
pub struct Match {
    id: watch::Sender<Option<i32>>,
    seats: watch::Sender<BTreeMap<i32, Seat>>,
    winner: watch::Sender<Option<i32>>,
}

impl Match {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            id: watch::Sender::new(None),
            seats: watch::Sender::new(BTreeMap::new()),
            winner: watch::Sender::new(None),
        })
    }

    /// The server's id for the match, once a game was started for it.
    pub fn id(&self) -> Option<i32> {
        *self.id.borrow()
    }

    /// End the match with a win for this player.
    pub fn finish(&self, winner: i32) {
        self.winner.send_replace(Some(winner));
    }

    /// The seats by start spot, which is how the game numbers its armies.
    fn armies(&self) -> Vec<(i32, Seat)> {
        let mut armies: Vec<_> = self.seats.borrow().clone().into_iter().collect();
        armies.sort_by_key(|(_, seat)| seat.start_spot);
        armies
    }
}

type Link = (mpsc::Sender<RelayMsg>, mpsc::Receiver<RelayMsg>);

/// One player's game.
pub struct FakeGame {
    played: Arc<Match>,
    /// What the adapter opened and the game has not picked up yet.
    link: Mutex<Option<Link>>,
    running: Arc<watch::Sender<bool>>,
}

impl FakeGame {
    /// Fake ports whose game plays in `played`.
    pub fn ports(played: &Arc<Match>) -> Ports {
        let game = Arc::new(Self {
            played: played.clone(),
            link: Mutex::new(None),
            running: Arc::new(watch::Sender::new(false)),
        });
        Ports {
            ice: game.clone(),
            process: game,
            ..fake_ports()
        }
    }
}

#[async_trait]
impl IcePort for FakeGame {
    async fn start(&self, _params: IceParams) -> Result<ConnectivitySession, String> {
        let (to_lobby, from_game) = mpsc::channel(64);
        let (from_lobby, to_game) = mpsc::channel(64);
        *self.link.lock().unwrap() = Some((to_lobby, to_game));
        Ok(ConnectivitySession {
            game_port: 1,
            to_lobby: from_game,
            from_lobby,
            late_failure: None,
        })
    }

    fn stop(&self) {}
}

#[async_trait]
impl ProcessPort for FakeGame {
    fn supports_live_launch(&self) -> bool {
        true
    }

    fn game_running(&self) -> bool {
        *self.running.borrow()
    }

    async fn launch_game(&self, params: GameLaunchParams) -> Result<(), String> {
        let link = self.link.lock().unwrap().take();
        let link = link.ok_or("the game was started without an adapter")?;
        let seat = Seat {
            team: number_after(&params.args, "/team")?,
            start_spot: number_after(&params.args, "/startspot")?,
            faction: faction(&params.args)?,
        };
        let expected = number_after(&params.args, "/players")? as usize;
        self.played.id.send_replace(Some(params.game_id));
        self.running.send_replace(true);

        let (played, running) = (self.played.clone(), self.running.clone());
        tokio::spawn(async move {
            play(&played, params.player_id, seat, expected, link).await;
            running.send_replace(false);
        });
        Ok(())
    }

    async fn wait_for_exit(&self) {
        let _ = self.running.subscribe().wait_for(|running| !running).await;
    }

    fn kill(&self) {
        self.running.send_replace(false);
    }

    async fn launch_offline(&self, _featured_mod: String, _map: String) -> Result<(), String> {
        Err("this game only plays matches".into())
    }

    async fn launch_replay(&self, _args: Vec<String>) -> Result<(), String> {
        Err("this game only plays matches".into())
    }

    fn set_paths(&self, _game_path: String, _replay_game_path: String) {}

    fn set_additional_arguments(&self, _arguments: Vec<String>) {}

    /// Only asked whether there is one: nothing is installed or read.
    fn game_install_dir(&self) -> Option<PathBuf> {
        Some(PathBuf::from("fake-forged-alliance"))
    }

    fn replay_install_dir(&self) -> Option<PathBuf> {
        None
    }

    fn installs_present(&self) -> InstallPresence {
        InstallPresence::default()
    }
}

fn number_after(args: &[String], flag: &str) -> Result<i32, String> {
    args.iter()
        .position(|argument| argument == flag)
        .and_then(|at| args.get(at + 1)?.parse().ok())
        .ok_or_else(|| format!("no usable {flag} in the game's arguments: {args:?}"))
}

fn faction(args: &[String]) -> Result<i32, String> {
    ["/uef", "/aeon", "/cybran", "/seraphim"]
        .iter()
        .position(|flag| args.iter().any(|argument| argument == flag))
        .map(|index| index as i32 + 1)
        .ok_or_else(|| format!("no faction in the game's arguments: {args:?}"))
}

/// From the lobby to the last result. Returns when the game would exit, also
/// when the client is gone; the client reports `GameState Ended` itself then.
async fn play(played: &Match, me: i32, seat: Seat, expected: usize, link: Link) -> Option<()> {
    let (to_lobby, mut from_lobby) = link;
    let say = |command: &str, args: Vec<Value>| {
        let message = RelayMsg {
            command: command.into(),
            args,
        };
        let to_lobby = to_lobby.clone();
        async move { to_lobby.send(message).await.ok() }
    };

    say("GameState", vec![json!("Idle")]).await?;
    say("GameState", vec![json!("Lobby")]).await?;

    // Counted from the start: about one time in fifty the message broker
    // delivers a peer before the `HostGame` that was sent ahead of it.
    let (mut hosting, mut peers) = (None, 0);
    while hosting.is_none() || (hosting == Some(true) && peers + 1 < expected) {
        match from_lobby.recv().await?.command.as_str() {
            "HostGame" => hosting = Some(true),
            "JoinGame" => hosting = Some(false),
            "ConnectToPeer" => peers += 1,
            _ => {}
        }
    }
    let hosting = hosting == Some(true);
    played.seats.send_modify(|seats| {
        seats.insert(me, seat);
    });
    let mut seats = played.seats.subscribe();
    seats.wait_for(|seats| seats.len() == expected).await.ok()?;
    let armies = played.armies();
    for (peer, _) in armies.iter().filter(|(player, _)| *player != me) {
        say("EstablishedPeer", vec![json!(peer.to_string())]).await?;
    }
    if hosting {
        for (index, (player, seat)) in armies.iter().enumerate() {
            for (key, value) in [
                ("Team", seat.team),
                ("Army", index as i32 + 1),
                ("StartSpot", seat.start_spot),
                ("Faction", seat.faction),
            ] {
                say(
                    "PlayerOption",
                    vec![json!(player), json!(key), json!(value)],
                )
                .await?;
            }
        }
    }
    say("GameState", vec![json!("Launching")]).await?;

    let mut result = played.winner.subscribe();
    let winner = (*result.wait_for(Option::is_some).await.ok()?)?;
    for (index, (player, _)) in armies.iter().enumerate() {
        let outcome = if *player == winner {
            "victory 10"
        } else {
            "defeat -10"
        };
        say("GameResult", vec![json!(index + 1), json!(outcome)]).await?;
    }
    // Gone at once, with nothing between the last result and the exit: the
    // results have to reach the server first all the same.
    say("GameEnded", vec![]).await
}
