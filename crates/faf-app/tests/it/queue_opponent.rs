//! The notice that somebody near the player's rating is waiting in a
//! matchmaker queue (#340): when it comes, the search its button starts, and
//! when it goes again. Which rating counts as near is the tracker's business
//! and tested there.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use faf_app::infra::{fake_ports, FakeAuth, FakeLobby};
use faf_app::ports::{
    GameLaunchParams, GamePreparation, GameUpdaterPort, InstallPresence, LobbyUpdate,
    PreparationPhase, PreparationStep, ProcessPort, TrainingPort, UpdateProgress,
};
use faf_app::{App, Ports};
use faf_domain::state::settings::NotificationPreferencesPatch;
use faf_domain::state::{
    AuthCommand, ClientNotification, Game, JoinState, LessonPackage, LobbyCommand, LobbyStatus,
    MatchmakerQueue, MatchmakingState, NotificationAction, NotificationCommand, NotificationKind,
    PartyMember, PartyState, Player, PlayerLobbyRating, PlayerProfile, RatingRange,
    SettingsCommand, TrainingCatalogue, TrainingCommand, TrainingKind, TrainingResource,
    TutorialsCommand,
};
use faf_domain::{AppCommand, AppState};
use tokio::sync::mpsc;

use crate::support;

const ME: i32 = 7;
const BUDDY: i32 = 9;

/// The game slot, which an offline game takes without the lobby hearing of it.
#[derive(Default)]
struct GameSlot {
    taken: AtomicBool,
    live_launch: bool,
}

#[async_trait]
impl ProcessPort for GameSlot {
    fn supports_live_launch(&self) -> bool {
        self.live_launch
    }
    fn game_running(&self) -> bool {
        self.taken.load(Ordering::SeqCst)
    }
    async fn launch_game(&self, _params: GameLaunchParams) -> Result<(), String> {
        Err("no match is launched here".into())
    }
    async fn launch_offline(&self, _featured_mod: String, _map: String) -> Result<(), String> {
        self.taken.store(true, Ordering::SeqCst);
        Ok(())
    }
    async fn launch_replay(&self, _args: Vec<String>) -> Result<(), String> {
        Ok(())
    }
    fn kill(&self) {}
    async fn wait_for_exit(&self) {
        std::future::pending().await
    }
    fn set_paths(&self, _game_path: String, _replay_game_path: String) {}
    fn set_additional_arguments(&self, _arguments: Vec<String>) {}
    fn game_install_dir(&self) -> Option<PathBuf> {
        Some("FAForever".into())
    }
    fn replay_install_dir(&self) -> Option<PathBuf> {
        None
    }
    fn installs_present(&self) -> InstallPresence {
        InstallPresence::default()
    }
    fn install_path_is_present(&self, _path: &str) -> bool {
        true
    }
}

/// An updater that says what it is doing and never gets it done.
#[derive(Default)]
struct StuckUpdater(Mutex<Option<mpsc::Sender<UpdateProgress>>>);

#[async_trait]
impl GameUpdaterPort for StuckUpdater {
    async fn prepare(&self, _request: GamePreparation) -> mpsc::Receiver<UpdateProgress> {
        let (tx, rx) = mpsc::channel(1);
        let step = PreparationStep::indeterminate(PreparationPhase::Downloading, "Downloading");
        tx.send(UpdateProgress::Step(step)).await.unwrap();
        *self.0.lock().unwrap() = Some(tx);
        rx
    }
}

/// A catalogue of one lesson, which installs at once.
struct OneLesson;

#[async_trait]
impl TrainingPort for OneLesson {
    async fn list_catalogue(&self, _refresh: bool) -> Result<TrainingCatalogue, String> {
        Ok(TrainingCatalogue {
            resources: vec![TrainingResource {
                id: "lesson".into(),
                title: "Gunships against flak".into(),
                kind: TrainingKind::Lesson,
                lesson: Some(LessonPackage {
                    folder: "FAF_Lesson_Gunships_01".into(),
                    files: vec!["FAF_Lesson_Gunships_01_scenario.lua".into()],
                }),
                ..TrainingResource::default()
            }],
            ..TrainingCatalogue::default()
        })
    }
    async fn read_guide(&self, _url: String) -> Result<String, String> {
        Err("no guides here".into())
    }
    async fn read_recording(&self, _url: String) -> Result<String, String> {
        Err("no recordings here".into())
    }
    async fn install_lesson(&self, _lesson: LessonPackage) -> Result<(), String> {
        Ok(())
    }
}

/// A signed-in player rated 1500 everywhere, in front of empty queues.
struct Client {
    app: App,
    lobby: FakeLobby,
}

impl Client {
    async fn start() -> Self {
        Self::start_on(fake_ports()).await
    }

    async fn start_on(ports: Ports) -> Self {
        let lobby = FakeLobby::default();
        let app = support::start(Ports {
            auth: Arc::new(FakeAuth {
                player: Player::new(ME, "Ada"),
                delay: Duration::ZERO,
                fail_with: None,
            }),
            lobby: Arc::new(lobby.clone()),
            ..ports
        });
        let client = Self { app, lobby };
        client.sign_in().await;
        client
    }

    /// One whom the lobby has told that `ladder1v1` has an opponent.
    async fn with_an_offer() -> Self {
        let client = Self::start().await;
        client.queue("ladder1v1", 1, 1).await;
        assert_eq!(client.offers(), ["ladder1v1"]);
        client
    }

    async fn sign_in(&self) {
        self.run(AuthCommand::Login { remember: false }).await;
        self.connect().await;
    }

    async fn connect(&self) {
        self.app
            .dispatch(LobbyCommand::Connect.into())
            .await
            .unwrap();
        support::until(&self.app, "the fake's own queues", |state| {
            !state.lobby.matchmaker_queues.is_empty()
        })
        .await;
        let ratings = ["ladder_1v1", "tmm_2v2", "tmm_4v4_full_share"];
        self.push(LobbyUpdate::PlayersSeen(vec![
            PlayerProfile {
                id: ME,
                login: "Ada".into(),
                ratings: ratings
                    .map(|leaderboard| PlayerLobbyRating {
                        leaderboard: leaderboard.into(),
                        rating: 1_350,
                        mean: 1_500.0,
                        deviation: 50.0,
                        games_played: 100,
                    })
                    .into(),
                ..Default::default()
            },
            PlayerProfile {
                id: BUDDY,
                login: "Buddy".into(),
                ..Default::default()
            },
        ]))
        .await;
        for (name, team_size) in [("ladder1v1", 1), ("tmm2v2", 2), ("tmm4v4", 4)] {
            self.queue(name, team_size, 0).await;
        }
    }

    async fn run(&self, command: impl Into<AppCommand>) {
        self.app.dispatch_and_wait(command.into()).await.unwrap();
    }

    async fn push(&self, update: LobbyUpdate) {
        support::eventually("room for an update", || {
            self.lobby.push_update(update.clone())
        })
        .await;
    }

    /// Say that `players` are waiting in a queue, each on their own and near
    /// the player, and wait until the client has taken it in.
    async fn queue(&self, name: &str, team_size: i32, players: i32) {
        let near = RatingRange {
            min: 1_300,
            max: 1_700,
        };
        self.push(LobbyUpdate::MatchmakerQueues(vec![MatchmakerQueue {
            queue_name: name.into(),
            team_size,
            num_players: players,
            queue_pop_time_seconds: 90,
            queue_pops_at: String::new(),
            boundary_80s: vec![near; players as usize],
            boundary_75s: Vec::new(),
        }]))
        .await;
        support::until(&self.app, "the queue update", |state| {
            state
                .lobby
                .matchmaker_queues
                .iter()
                .any(|queue| queue.queue_name == name && queue.num_players == players)
        })
        .await;
    }

    async fn party(&self, owner_id: i32, members: &[i32]) {
        let party = PartyState {
            owner_id: Some(owner_id),
            members: members
                .iter()
                .map(|&player_id| PartyMember {
                    player_id,
                    name: format!("Player{player_id}"),
                    factions: Vec::new(),
                })
                .collect(),
        };
        self.push(LobbyUpdate::Party(party.clone())).await;
        support::until(&self.app, "the party", |state| state.lobby.party == party).await;
    }

    async fn set(&self, patch: NotificationPreferencesPatch) {
        self.run(SettingsCommand::PatchNotifications {
            patch: Box::new(patch),
        })
        .await;
    }

    /// Join a custom game, and wait until the client is `there` with it.
    async fn join_a_game(&self, there: impl Fn(&JoinState) -> bool) {
        self.lobby.hold_join_answers();
        let join = LobbyCommand::Join {
            id: 1,
            password: None,
            replace_mods: false,
        };
        self.app.dispatch(join.into()).await.unwrap();
        support::until(&self.app, "the join", |state| there(&state.lobby.join)).await;
    }

    /// The queues the player is offered to search in, newest first.
    fn offers(&self) -> Vec<String> {
        self.app.with_state(offers_in)
    }

    /// Wait for the offers to go, with nothing said about their queues.
    async fn offers_go(&self, when: &str) {
        support::until(&self.app, &format!("the offer go {when}"), |state| {
            offers_in(state).is_empty()
        })
        .await;
    }

    /// Nobody is told about a waiting opponent, and a search asked for all the
    /// same is refused: its match could not be launched, which would cost the
    /// opponent their game too.
    async fn neither_offers_nor_searches(&self, when: &str) {
        self.queue("ladder1v1", 1, 1).await;
        assert!(self.offers().is_empty(), "an offer {when}");
        let search = LobbyCommand::StartSearch {
            queue_names: vec!["ladder1v1".into()],
        };
        self.app.dispatch(search.into()).await.unwrap();
        support::until(&self.app, &format!("the search refused {when}"), |state| {
            let mut notices = state.notifications.items.iter();
            notices.any(|notice| notice.title == "Could not start the search")
        })
        .await;
        self.app
            .with_state(|state| assert_eq!(state.lobby.matchmaking, MatchmakingState::Idle));
    }
}

fn offers_in(state: &AppState) -> Vec<String> {
    notices(state)
        .filter_map(|notice| match &notice.action {
            Some(NotificationAction::StartSearch { queue_name }) => Some(queue_name.clone()),
            _ => None,
        })
        .collect()
}

/// A lobby or a running game with these players in it.
fn game_with(players: &[&str]) -> Game {
    let players = players.iter().map(|login| login.to_string()).collect();
    Game {
        id: 500,
        title: "Somebody's game".into(),
        host: "Host".into(),
        players: 2,
        max_players: 4,
        map: "Theta Passage".into(),
        mod_name: "faf".into(),
        average_rating: 1_000,
        rating_type: "global".into(),
        password_protected: false,
        visibility: "public".into(),
        game_type: "custom".into(),
        launched_at: None,
        hosted_at: None,
        rating_min: None,
        rating_max: None,
        enforce_rating_range: false,
        teams: BTreeMap::from([("1".into(), players)]),
        sim_mods: Default::default(),
    }
}

fn notices(state: &AppState) -> impl Iterator<Item = &ClientNotification> {
    state
        .notifications
        .items
        .iter()
        .filter(|item| item.kind == NotificationKind::QueueOpponent)
}

#[tokio::test]
async fn a_waiting_opponent_is_offered_until_the_player_searches_too() {
    let client = Client::with_an_offer().await;
    // What the button sends.
    client
        .run(LobbyCommand::StartSearch {
            queue_names: client.offers(),
        })
        .await;
    support::until(&client.app, "the search", |state| {
        state.lobby.matchmaking
            == MatchmakingState::Searching {
                queue_names: vec!["ladder1v1".into()],
            }
    })
    .await;
    client.offers_go("once the player searches").await;
}

#[tokio::test]
async fn an_offer_goes_when_its_button_would_not_work_any_more() {
    let client = Client::with_an_offer().await;
    client
        .push(LobbyUpdate::Matchmaking(MatchmakingState::Searching {
            queue_names: vec!["tmm2v2".into()],
        }))
        .await;
    client.offers_go("with a search in another queue").await;

    let client = Client::with_an_offer().await;
    client
        .join_a_game(|join| matches!(join, JoinState::Joining { .. }))
        .await;
    client.offers_go("when a custom game is joined").await;

    let client = Client::with_an_offer().await;
    client.party(BUDDY, &[BUDDY, ME]).await;
    client.offers_go("in somebody else's party").await;

    let client = Client::with_an_offer().await;
    client.party(ME, &[ME, BUDDY]).await;
    client.offers_go("when the party outgrows the queue").await;

    let client = Client::with_an_offer().await;
    client.run(LobbyCommand::Disconnect).await;
    client.offers_go("with the connection").await;
}

#[tokio::test]
async fn an_offer_goes_when_an_offline_game_starts() {
    let games: [AppCommand; 3] = [
        AuthCommand::LaunchOfflineGame.into(),
        TutorialsCommand::Launch { tutorial_id: 1 }.into(),
        TrainingCommand::LaunchLesson {
            resource_id: "lesson".into(),
        }
        .into(),
    ];
    for game in games {
        let slot = Arc::new(GameSlot::default());
        let client = Client::start_on(Ports {
            process: slot.clone(),
            training: Arc::new(OneLesson),
            ..fake_ports()
        })
        .await;
        client.run(TutorialsCommand::Load).await;
        client.run(TrainingCommand::Load).await;
        client.queue("ladder1v1", 1, 1).await;
        assert_eq!(client.offers(), ["ladder1v1"]);
        client.run(game.clone()).await;
        assert!(slot.game_running(), "{game:?} did not start");
        // At once: the lobby has nothing to say about it.
        assert!(client.offers().is_empty(), "{game:?}");
    }
}

#[tokio::test]
async fn an_offer_goes_with_the_last_opponent() {
    let client = Client::with_an_offer().await;
    // Another queue's update leaves it alone.
    client.queue("tmm2v2", 2, 1).await;
    assert_eq!(client.offers(), ["ladder1v1"]);
    client.queue("ladder1v1", 1, 0).await;
    assert!(client.offers().is_empty());
}

#[tokio::test]
async fn a_team_queue_says_how_many_of_its_players_are_there() {
    for (players, key, body) in [
        (
            5,
            "notifications.msg.queueTeamGame",
            "5 of 8 players are searching for a 4 vs 4 game, at least one of them near your rating.",
        ),
        // Enough players, none of them matched yet: no "9 of 8".
        (
            9,
            "notifications.msg.queueOpponent",
            "9 players near your rating are waiting in 4 vs 4.",
        ),
    ] {
        let client = Client::start().await;
        client.queue("tmm4v4", 4, players).await;
        let notice = client.app.with_state(|state| notices(state).next().cloned());
        let notice = notice.expect("a notice");
        assert_eq!(notice.body, body);
        let text = notice.text.expect("a catalogue entry");
        assert_eq!(text.key, key);
        assert_eq!(text.params["teamSize"], "4");
    }
}

/// The button only starts what the player can start.
#[tokio::test]
async fn nothing_is_offered_to_somebody_who_could_not_join() {
    // Somebody else leads the party.
    let client = Client::start().await;
    client.party(BUDDY, &[BUDDY, ME]).await;
    client.queue("tmm2v2", 2, 2).await;
    assert!(client.offers().is_empty());

    // The player leads, and the two of them fit into a 2 vs 2 only.
    let client = Client::start().await;
    client.party(ME, &[ME, BUDDY]).await;
    client.queue("ladder1v1", 1, 1).await;
    assert!(client.offers().is_empty());
    client.queue("tmm2v2", 2, 2).await;
    assert_eq!(client.offers(), ["tmm2v2"]);

    // Already searching, in another queue.
    let client = Client::start().await;
    client
        .push(LobbyUpdate::Matchmaking(MatchmakingState::Searching {
            queue_names: vec!["tmm2v2".into()],
        }))
        .await;
    client.queue("ladder1v1", 1, 1).await;
    assert!(client.offers().is_empty());
}

/// The Start button is locked then, too, and the server would refuse.
#[tokio::test]
async fn nothing_is_offered_while_somebody_of_the_party_is_in_a_game() {
    let running = |players: &[&str]| LobbyUpdate::LiveGames(vec![game_with(players)]);
    let open = |game| LobbyUpdate::GamesChanged {
        upserted: vec![game],
        removed: Vec::new(),
    };
    let match_lobby = Game {
        game_type: "matchmaker".into(),
        ..game_with(&["Ada", "Buddy"])
    };
    for (games, offered) in [
        (running(&["Host", "Buddy"]), false),
        (running(&["Host", "Ada"]), false),
        (open(game_with(&["Host", "Buddy"])), false),
        (running(&["Host", "Stranger"]), true),
        // The lobby of a match that was called off can stay listed.
        (open(match_lobby.clone()), true),
        (
            open(Game {
                launched_at: Some(1),
                ..match_lobby
            }),
            false,
        ),
    ] {
        let client = Client::start().await;
        client.party(ME, &[ME, BUDDY]).await;
        client.push(games.clone()).await;
        client.queue("tmm2v2", 2, 2).await;
        assert_eq!(!client.offers().is_empty(), offered, "{games:?}");
    }

    // Without a party it is about the player alone.
    let client = Client::start().await;
    client.push(running(&["Host", "Ada"])).await;
    client.queue("ladder1v1", 1, 1).await;
    assert!(client.offers().is_empty());

    let client = Client::start().await;
    client.party(ME, &[ME, BUDDY]).await;
    client.queue("tmm2v2", 2, 2).await;
    assert_eq!(client.offers(), ["tmm2v2"]);
    client.push(running(&["Host", "Buddy"])).await;
    client.offers_go("when a party member starts to play").await;
}

#[tokio::test]
async fn beside_another_game_nothing_is_offered_and_no_search_starts() {
    let offline = GameSlot::default();
    offline.taken.store(true, Ordering::SeqCst);
    let client = Client::start_on(Ports {
        process: Arc::new(offline),
        ..fake_ports()
    })
    .await;
    client
        .neither_offers_nor_searches("during an offline game")
        .await;

    let client = Client::start().await;
    client
        .join_a_game(|join| matches!(join, JoinState::Joining { .. }))
        .await;
    client
        .neither_offers_nor_searches("while joining a custom game")
        .await;

    let client = Client::start_on(Ports {
        process: Arc::new(GameSlot {
            live_launch: true,
            ..GameSlot::default()
        }),
        updater: Arc::new(StuckUpdater::default()),
        ..fake_ports()
    })
    .await;
    client
        .join_a_game(|join| matches!(join, JoinState::Preparing { .. }))
        .await;
    client
        .neither_offers_nor_searches("while a custom game is prepared")
        .await;
}

/// The pause is about the player, whichever connection the next opponent is
/// heard of on.
#[tokio::test]
async fn a_new_connection_does_not_end_the_pause() {
    let client = Client::with_an_offer().await;
    client.run(LobbyCommand::Disconnect).await;
    support::until(&client.app, "the connection end", |state| {
        state.lobby.status == LobbyStatus::Disconnected
    })
    .await;
    client.connect().await;
    client.queue("ladder1v1", 1, 1).await;
    assert!(client.offers().is_empty());

    client.run(AuthCommand::Logout).await;
    support::until(&client.app, "the connection end", |state| {
        state.lobby.status == LobbyStatus::Disconnected
    })
    .await;
    client.sign_in().await;
    client.queue("ladder1v1", 1, 1).await;
    assert!(client.offers().is_empty());
}

#[tokio::test]
async fn only_the_queues_the_player_picked_are_offered() {
    let client = Client::start().await;
    client
        .set(NotificationPreferencesPatch {
            queue_opponent_queues: Some(vec!["tmm2v2".into()]),
            ..Default::default()
        })
        .await;
    client.queue("ladder1v1", 1, 1).await;
    assert!(client.offers().is_empty());
    client.queue("tmm2v2", 2, 2).await;
    assert_eq!(client.offers(), ["tmm2v2"]);
}

#[tokio::test]
async fn dont_tell_me_again_switches_it_off_and_says_where_it_is() {
    let client = Client::with_an_offer().await;
    client.run(NotificationCommand::MuteQueueOpponent).await;
    client.app.with_state(|state| {
        assert!(!state.settings.notifications.queue_opponent);
        let left: Vec<_> = notices(state).collect();
        assert_eq!(left.len(), 1);
        assert_eq!(
            left[0].action,
            Some(NotificationAction::OpenSettings {
                section: Some("notifications".into())
            })
        );
    });

    // Switched off before the first one, so no pause hides the difference.
    let client = Client::start().await;
    client
        .set(NotificationPreferencesPatch {
            queue_opponent: Some(false),
            ..Default::default()
        })
        .await;
    client.queue("ladder1v1", 1, 1).await;
    assert!(client.offers().is_empty());
}

#[tokio::test]
async fn changing_notification_settings_retires_only_muted_offers_immediately() {
    let client = Client::with_an_offer().await;
    client
        .set(NotificationPreferencesPatch {
            queue_opponent_queues: Some(vec!["LADDER1v1".into()]),
            ..Default::default()
        })
        .await;
    assert_eq!(client.offers(), ["ladder1v1"]);
    client
        .set(NotificationPreferencesPatch {
            queue_opponent_queues: Some(vec!["tmm2v2".into()]),
            ..Default::default()
        })
        .await;
    assert!(client.offers().is_empty());

    let client = Client::with_an_offer().await;
    client
        .set(NotificationPreferencesPatch {
            queue_opponent: Some(false),
            ..Default::default()
        })
        .await;
    assert!(client.offers().is_empty());
}
