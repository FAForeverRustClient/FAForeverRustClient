//! The server learns that a game ended after it learned how.
//!
//! The game's last messages, the results among them, pass through the ICE
//! adapter, and can still be in there when the process is gone already. The
//! server takes nothing more from a player whose `GameState Ended` it has, so
//! a report that overtakes the results leaves the match unrated.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use faf_app::infra::{fake_ports, FakeAuth, FakeLobby};
use faf_app::ports::{
    ConnectivitySession, GameLaunchParams, IceParams, IcePort, InstallPresence, ProcessPort,
    RelayMsg,
};
use faf_app::{App, Ports};
use faf_domain::state::{AuthCommand, JoinState, LobbyCommand, LobbyStatus, Player};
use tokio::sync::{mpsc, Notify};

use crate::support;

/// A game and its adapter: the test says when the one exits, and what the
/// other still has to pass on.
#[derive(Default)]
struct Game {
    exited: Notify,
    to_lobby: Mutex<Option<mpsc::Sender<RelayMsg>>>,
}

impl Game {
    fn relay(&self) -> mpsc::Sender<RelayMsg> {
        let sender = self.to_lobby.lock().unwrap().clone();
        sender.expect("the adapter was started")
    }
}

fn message(command: &str) -> RelayMsg {
    RelayMsg {
        command: command.into(),
        args: vec![],
    }
}

#[async_trait]
impl IcePort for Game {
    async fn start(&self, _params: IceParams) -> Result<ConnectivitySession, String> {
        let (to_lobby_tx, to_lobby) = mpsc::channel(64);
        let (from_lobby, _) = mpsc::channel(1);
        *self.to_lobby.lock().unwrap() = Some(to_lobby_tx);
        Ok(ConnectivitySession {
            game_port: 1,
            to_lobby,
            from_lobby,
            late_failure: None,
        })
    }

    fn stop(&self) {
        self.to_lobby.lock().unwrap().take();
    }
}

#[async_trait]
impl ProcessPort for Game {
    fn supports_live_launch(&self) -> bool {
        true
    }
    async fn launch_game(&self, _params: GameLaunchParams) -> Result<(), String> {
        Ok(())
    }
    async fn launch_offline(&self, _featured_mod: String, _map: String) -> Result<(), String> {
        Ok(())
    }
    async fn launch_replay(&self, _args: Vec<String>) -> Result<(), String> {
        Ok(())
    }
    fn kill(&self) {
        self.exited.notify_one();
    }
    async fn wait_for_exit(&self) {
        self.exited.notified().await;
    }
    fn set_paths(&self, _game_path: String, _replay_game_path: String) {}
    fn set_additional_arguments(&self, _arguments: Vec<String>) {}
    fn game_install_dir(&self) -> Option<PathBuf> {
        Some(PathBuf::from("C:/fake-fa-install"))
    }
    fn replay_install_dir(&self) -> Option<PathBuf> {
        None
    }
    fn installs_present(&self) -> InstallPresence {
        InstallPresence::default()
    }
}

async fn in_game() -> (App, FakeLobby, Arc<Game>) {
    let lobby = FakeLobby::default();
    let game = Arc::new(Game::default());
    let app = support::start(Ports {
        auth: Arc::new(FakeAuth {
            player: Player::new(7, "Ada"),
            delay: Duration::ZERO,
            fail_with: None,
        }),
        lobby: Arc::new(lobby.clone()),
        process: game.clone(),
        ice: game.clone(),
        ..fake_ports()
    });
    app.dispatch_and_wait(AuthCommand::Login { remember: false }.into())
        .await
        .unwrap();
    app.dispatch(LobbyCommand::Connect.into()).await.unwrap();
    support::until(&app, "the lobby and its games", |state| {
        state.lobby.status == LobbyStatus::Connected
            && state.lobby.games.iter().any(|game| game.id == 1)
    })
    .await;
    app.dispatch(
        LobbyCommand::Join {
            id: 1,
            password: None,
            replace_mods: false,
        }
        .into(),
    )
    .await
    .unwrap();
    support::until(&app, "the game starting", |state| {
        state.lobby.join == JoinState::InGame
    })
    .await;
    (app, lobby, game)
}

fn sent(lobby: &FakeLobby) -> Vec<String> {
    let relays = lobby.game_relays().into_iter();
    relays.map(|(command, _)| command).collect()
}

async fn until_ended(lobby: &FakeLobby) {
    support::eventually("the end of the game reaching the server", || {
        sent(lobby).iter().any(|command| command == "GameState")
    })
    .await;
}

#[tokio::test]
async fn results_still_in_the_adapter_at_the_exit_reach_the_server_first() {
    let (_app, lobby, game) = in_game().await;
    let relay = game.relay();

    relay.send(message("GameResult")).await.unwrap();
    game.exited.notify_one();
    // Late, as from an adapter that is still reading what the game wrote.
    tokio::time::sleep(Duration::from_millis(50)).await;
    relay.send(message("JsonStats")).await.unwrap();
    relay.send(message("GameEnded")).await.unwrap();

    until_ended(&lobby).await;
    assert_eq!(
        sent(&lobby),
        ["GameResult", "JsonStats", "GameEnded", "GameState"]
    );
}

#[tokio::test]
async fn an_adapter_that_never_falls_silent_does_not_hold_the_seat() {
    let (app, lobby, game) = in_game().await;
    let relay = game.relay();
    let chatter = tokio::spawn(async move {
        while relay.send(message("IceMsg")).await.is_ok() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });

    game.exited.notify_one();

    until_ended(&lobby).await;
    support::until(&app, "the client out of the game", |state| {
        state.lobby.join == JoinState::Idle
    })
    .await;
    chatter.abort();
}

#[tokio::test]
async fn an_adapter_that_is_gone_before_the_game_leaves_the_exit_to_be_reported() {
    let (_app, lobby, game) = in_game().await;
    game.stop();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(sent(&lobby).is_empty(), "the game is still running");

    game.exited.notify_one();

    until_ended(&lobby).await;
}
