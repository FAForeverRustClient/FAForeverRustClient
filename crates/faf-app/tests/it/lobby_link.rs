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
    MapSearchPage, MapsPort, ProcessPort, RelayMsg,
};
use faf_app::{App, Ports};
use faf_domain::protocol::lobby_link::{LinkMessage, LAUNCH_ARGUMENT};
use faf_domain::protocol::map_reclaim::{MapReclaim, PropValue};
use faf_domain::protocol::vault_query::MapVaultQuery;
use faf_domain::state::settings::PreferenceList;
use faf_domain::state::{
    AuthCommand, ChangelogEvent, HostGameConfig, InstalledMap, LobbyCommand, LobbyEvent,
    LobbyPreset, MatchmakerMapPool, NavEvent, Player, PlayerCardEvent, SettingsCommand, Tab, Theme,
    VaultMap,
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

/// A maps folder with one map in it.
struct OneMap;

#[async_trait]
impl MapsPort for OneMap {
    async fn list_vault(&self) -> Result<Vec<VaultMap>, String> {
        Err("no vault".into())
    }
    async fn search_vault(&self, _query: MapVaultQuery) -> Result<MapSearchPage, String> {
        Err("no vault".into())
    }
    async fn list_installed(&self) -> Result<Vec<InstalledMap>, String> {
        Ok(Vec::new())
    }
    async fn list_matchmaker_pools(
        &self,
        _queue_name: String,
    ) -> Result<Vec<MatchmakerMapPool>, String> {
        Err("no pools".into())
    }
    async fn install_map(
        &self,
        _folder_name: String,
        _download_url: String,
    ) -> Result<Vec<InstalledMap>, String> {
        Err("no vault".into())
    }
    async fn uninstall_map(&self, _folder_name: String) -> Result<Vec<InstalledMap>, String> {
        Err("no vault".into())
    }
    async fn set_map_version_hidden(&self, _version_id: i32, _hidden: bool) -> Result<(), String> {
        Err("no vault".into())
    }
    async fn slopes(&self, folder_name: String) -> Result<std::path::PathBuf, String> {
        if folder_name != "scmp_009" {
            return Err("the map is not installed".into());
        }
        Ok(r"C:\cache\scmp_009.png".into())
    }
    async fn reclaim(&self, folder_name: String, _game_path: String) -> Result<MapReclaim, String> {
        if folder_name != "scmp_009" {
            return Err("the map is not installed".into());
        }
        Ok(MapReclaim {
            props: PropValue {
                mass: 37_525.34,
                energy: 333_853.7,
            },
            wrecks: PropValue {
                mass: 11_631.3,
                energy: 0.0,
            },
        })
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

/// A client logged in and connected, whose next game has a link to its lobby:
/// what the lobby says goes into the sender, what it hears comes out of the
/// receiver.
async fn linked_client(
    game: Arc<RunningGame>,
) -> (
    App,
    broadcast::Receiver<AppEvent>,
    mpsc::Sender<LinkMessage>,
    mpsc::Receiver<LinkMessage>,
) {
    let (say, from_lobby) = mpsc::channel(8);
    let (to_lobby, heard) = mpsc::channel(8);
    let ports = Ports {
        auth: Arc::new(FakeAuth {
            player: Player::new(7, "Ada"),
            delay: Duration::ZERO,
            fail_with: None,
        }),
        lobby: Arc::new(FakeLobby::default()),
        process: game,
        ice: Arc::new(LinkedAdapter {
            link: Mutex::new(Some(LobbyLink {
                from_lobby,
                to_lobby,
            })),
            to_lobby: Mutex::default(),
        }),
        maps: Arc::new(OneMap),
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
    (app, events, say, heard)
}

#[tokio::test]
async fn favourites_and_presets_are_the_same_in_the_lobby_and_here() {
    let game = Arc::new(RunningGame::default());
    let (app, mut events, say, mut heard) = linked_client(game.clone()).await;
    for command in [
        SettingsCommand::SetListMember {
            list: PreferenceList::FavoriteMaps,
            value: "scmp_009".into(),
            member: true,
        },
        SettingsCommand::SaveLobbyPreset {
            preset: LobbyPreset {
                name: "Cup".into(),
                setup: json!({ "options": { "Victory": "demoralization" } }).to_string(),
            },
        },
    ] {
        app.dispatch_and_wait(command.into()).await.unwrap();
    }
    app.dispatch(
        LobbyCommand::Host {
            config: HostGameConfig {
                title: "Finals".into(),
                mod_name: "faf".into(),
                visibility: "public".into(),
                map: "scmp_009".into(),
                password: None,
                enforce_rating_range: false,
                rating_min: None,
                rating_max: None,
                lobby_preset: Some("Cup".into()),
            },
        }
        .into(),
    )
    .await
    .unwrap();
    until_lobby(&mut events, "the game starting", |event| {
        matches!(event, LobbyEvent::InGame)
    })
    .await;

    say.send(LinkMessage::new(
        "Hello",
        json!({ "version": 1, "features": ["Favorites", "Presets", "UsePreset"] }),
    ))
    .await
    .unwrap();
    let cup = json!({ "name": "Cup", "setup": { "options": { "Victory": "demoralization" } } });
    assert_eq!(hear(&mut heard).await.kind, "Hello");
    assert_eq!(
        hear(&mut heard).await,
        LinkMessage::new("Favorites", json!({ "maps": ["scmp_009"] }))
    );
    assert_eq!(
        hear(&mut heard).await,
        LinkMessage::new("Presets", json!({ "presets": [cup] }))
    );
    assert_eq!(
        hear(&mut heard).await,
        LinkMessage::new("UsePreset", cup.clone())
    );

    // A change in the lobby comes back as the list it made, and nothing else:
    // the presets are in the same group of settings but stayed as they were.
    let ask = |kind: &str, payload| say.send(LinkMessage::new(kind, payload));
    ask(
        "SetFavorite",
        json!({ "map": "scmp_009", "favorite": false }),
    )
    .await
    .unwrap();
    assert_eq!(
        hear(&mut heard).await,
        LinkMessage::new("Favorites", json!({ "maps": [] }))
    );
    // Renamed: saved under the new name, then deleted under the old one.
    ask(
        "SavePreset",
        json!({ "name": "Final", "setup": cup["setup"] }),
    )
    .await
    .unwrap();
    ask("DeletePreset", json!({ "name": "Cup" })).await.unwrap();
    let both = hear(&mut heard).await;
    let names = |message: &LinkMessage| -> Vec<String> {
        let presets = message.payload["presets"].as_array().unwrap();
        presets
            .iter()
            .map(|preset| preset["name"].as_str().unwrap().to_string())
            .collect()
    };
    if names(&both) != ["Final"] {
        assert_eq!(names(&both), ["Cup", "Final"]);
        assert_eq!(names(&hear(&mut heard).await), ["Final"]);
    }

    // What makes no sense changes nothing and breaks nothing.
    ask("SavePreset", json!({ "name": "Broken", "setup": 5 }))
        .await
        .unwrap();
    ask("SetFavorite", json!({ "map": 5 })).await.unwrap();
    ask(
        "SetFavorite",
        json!({ "map": "SCMP_007", "favorite": true }),
    )
    .await
    .unwrap();
    assert_eq!(
        hear(&mut heard).await,
        LinkMessage::new("Favorites", json!({ "maps": ["scmp_007"] }))
    );
    assert!(heard.try_recv().is_err());
    game.kill();
}

#[tokio::test]
async fn the_lobby_is_answered_kept_up_to_date_and_can_open_a_profile() {
    let game = Arc::new(RunningGame::default());
    let (app, mut events, say, mut heard) = linked_client(game.clone()).await;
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
        json!([
            "OpenProfile",
            "OpenPatchnotes",
            "SetFavorite",
            "SavePreset",
            "DeletePreset",
            "GetMapReclaim",
            "GetMapSlopes",
            "GetAvatar"
        ])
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

    let ask = |map: &str| LinkMessage::new("GetMapReclaim", json!({ "map": map }));
    say.send(ask("scmp_009")).await.unwrap();
    assert_eq!(
        hear(&mut heard).await,
        LinkMessage::new(
            "MapReclaim",
            json!({
                "map": "scmp_009",
                "props": { "mass": 37525.0, "energy": 333854.0 },
                "wrecks": { "mass": 11631.0, "energy": 0.0 },
            })
        )
    );
    // An answer all the same, so the lobby can say that it is unknown.
    say.send(ask("not_here")).await.unwrap();
    assert_eq!(
        hear(&mut heard).await,
        LinkMessage::new("MapReclaim", json!({ "map": "not_here" }))
    );

    let ask = |map: &str| LinkMessage::new("GetMapSlopes", json!({ "map": map }));
    say.send(ask("scmp_009")).await.unwrap();
    assert_eq!(
        hear(&mut heard).await,
        LinkMessage::new(
            "MapSlopes",
            json!({ "map": "scmp_009", "file": "C:/cache/scmp_009.png" })
        )
    );
    say.send(ask("not_here")).await.unwrap();
    assert_eq!(
        hear(&mut heard).await,
        LinkMessage::new("MapSlopes", json!({ "map": "not_here" }))
    );

    // An answer as well for a player who wears none, and for a stranger.
    for name in ["Stormlord", "Nobody"] {
        say.send(LinkMessage::new("GetAvatar", json!({ "name": name })))
            .await
            .unwrap();
        assert_eq!(
            hear(&mut heard).await,
            LinkMessage::new("Avatar", json!({ "name": name }))
        );
    }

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
