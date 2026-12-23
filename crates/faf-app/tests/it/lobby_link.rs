//! The lobby of a custom game and this client talk over the game's GPGNet
//! connection. These pin who speaks first, that the lobby only hears what it
//! says it understands, and that it hears of a change while it is open.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use faf_app::infra::{fake_ports, FakeAuth, FakeLobby};
use faf_app::ports::{
    ConnectivitySession, GameLaunchParams, IceParams, IcePort, InstallPresence, LobbyLink,
    ProcessPort, RelayMsg,
};
use faf_app::Ports;
use faf_domain::protocol::lobby_link::{LinkMessage, LAUNCH_ARGUMENT};
use faf_domain::state::{
    AuthCommand, ChangelogEvent, LobbyCommand, LobbyEvent, NavEvent, Player, PlayerCardEvent,
    SettingsCommand, Tab, Theme,
};
use faf_domain::AppEvent;
use serde_json::json;
use tokio::sync::{broadcast, mpsc, Notify};

use crate::support;

/// A game that runs until the test ends, and keeps what it was started with.
#[derive(Default)]
struct RunningGame {
    arguments: Mutex<Vec<String>>,
    exited: Notify,
}

#[async_trait]
impl ProcessPort for RunningGame {
    fn supports_live_launch(&self) -> bool {
        true
    }
    async fn launch_game(&self, params: GameLaunchParams) -> Result<(), String> {
        *self.arguments.lock().unwrap() = params.args;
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

/// An adapter that has a link to the lobby, for the test to be the lobby of.
struct LinkedAdapter {
    link: Mutex<Option<LobbyLink>>,
    // Held so the adapter's side of the relay to the lobby stays open.
    to_lobby: Mutex<Option<mpsc::Sender<RelayMsg>>>,
}

#[async_trait]
impl IcePort for LinkedAdapter {
    async fn start(&self, _params: IceParams) -> Result<ConnectivitySession, String> {
        let (to_lobby_tx, to_lobby) = mpsc::channel::<RelayMsg>(8);
        let (from_lobby, _) = mpsc::channel::<RelayMsg>(8);
        *self.to_lobby.lock().unwrap() = Some(to_lobby_tx);
        Ok(ConnectivitySession {
            game_port: 1,
            to_lobby,
            from_lobby,
            late_failure: None,
        })
    }
    fn stop(&self) {}
    fn take_lobby_link(&self) -> Option<LobbyLink> {
        self.link.lock().unwrap().take()
    }
}

/// The next message the lobby hears.
async fn hear(lobby: &mut mpsc::Receiver<LinkMessage>) -> LinkMessage {
    tokio::time::timeout(Duration::from_secs(5), lobby.recv())
        .await
        .expect("the client said nothing")
        .expect("the client closed the link")
}

async fn until_lobby(
    events: &mut broadcast::Receiver<AppEvent>,
    what: &str,
    done: impl Fn(&LobbyEvent) -> bool,
) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match events.recv().await {
                Ok(AppEvent::Lobby(event)) if done(&event) => return,
                Ok(AppEvent::Lobby(LobbyEvent::LaunchFailed { reason })) => {
                    panic!("the launch failed: {reason}")
                }
                _ => {}
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("never saw {what}"));
}

#[tokio::test]
async fn the_lobby_is_answered_kept_up_to_date_and_can_open_a_profile() {
    let lobby = FakeLobby::default();
    let game = Arc::new(RunningGame::default());
    let (say, from_lobby) = mpsc::channel(8);
    let (to_lobby, mut heard) = mpsc::channel(8);
    let ports = Ports {
        auth: Arc::new(FakeAuth {
            player: Player::new(7, "Ada"),
            delay: Duration::ZERO,
            fail_with: None,
        }),
        lobby: Arc::new(lobby.clone()),
        process: game.clone(),
        ice: Arc::new(LinkedAdapter {
            link: Mutex::new(Some(LobbyLink {
                from_lobby,
                to_lobby,
            })),
            to_lobby: Mutex::default(),
        }),
        ..fake_ports()
    };
    let app = support::start(ports);
    let mut events = app.subscribe();

    app.dispatch_and_wait(AuthCommand::Login { remember: false }.into())
        .await
        .unwrap();
    app.dispatch(LobbyCommand::Connect.into()).await.unwrap();
    until_lobby(&mut events, "the lobby connecting", |event| {
        matches!(event, LobbyEvent::Connected)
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
    until_lobby(&mut events, "the game starting", |event| {
        matches!(event, LobbyEvent::InGame)
    })
    .await;
    assert!(
        game.arguments
            .lock()
            .unwrap()
            .iter()
            .any(|argument| argument == LAUNCH_ARGUMENT),
        "the lobby has to know that it can open the link"
    );

    // Nothing before the lobby's `Hello`: an older one never sends it.
    app.dispatch_and_wait(
        SettingsCommand::SetTheme {
            theme: Theme::JavaClient,
        }
        .into(),
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(heard.try_recv().is_err());

    // Only the types the lobby names, so no `Relations` here.
    say.send(LinkMessage::new(
        "Hello",
        json!({ "version": 1, "features": ["Theme"] }),
    ))
    .await
    .unwrap();
    let hello = hear(&mut heard).await;
    assert_eq!(hello.kind, "Hello");
    assert_eq!(
        hello.payload["features"],
        json!(["OpenProfile", "OpenPatchnotes", "SetFavorite"])
    );
    assert_eq!(
        hear(&mut heard).await,
        LinkMessage::new("Theme", json!({ "theme": "javaClient" }))
    );

    app.dispatch_and_wait(
        SettingsCommand::SetTheme {
            theme: Theme::ForgeLight,
        }
        .into(),
    )
    .await
    .unwrap();
    assert_eq!(
        hear(&mut heard).await,
        LinkMessage::new("Theme", json!({ "theme": "forgeLight" }))
    );

    say.send(LinkMessage::new(
        "OpenProfile",
        json!({ "id": 12, "name": "Grace" }),
    ))
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(AppEvent::PlayerCard(PlayerCardEvent::Loading { login })) =
                events.recv().await
            {
                assert_eq!(login, "Grace");
                return;
            }
        }
    })
    .await
    .expect("the profile never opened");

    say.send(LinkMessage::new(
        "OpenPatchnotes",
        json!({ "version": 3605 }),
    ))
    .await
    .unwrap();
    let mut on_the_tab = false;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match events.recv().await {
                Ok(AppEvent::Nav(NavEvent::TabSelected { tab })) => {
                    on_the_tab = tab == Tab::Changelog;
                }
                Ok(AppEvent::Changelog(ChangelogEvent::EntryLoadFailed { reason })) => {
                    // Offline there are only the notes bundled with the client.
                    assert!(reason.contains("3605"), "{reason}");
                    return;
                }
                _ => {}
            }
        }
    })
    .await
    .expect("the patchnotes never opened");
    assert!(on_the_tab, "the patchnotes are on a tab of their own");

    // The game started: nobody there takes a message now.
    say.send(LinkMessage::new("Goodbye", json!({})))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    app.dispatch_and_wait(
        SettingsCommand::SetTheme {
            theme: Theme::ForgeDark,
        }
        .into(),
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(heard.try_recv().is_err());
    game.kill();
}
