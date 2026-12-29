//! The client's runtime and its real lobby connection against a local FAF:
//! the services of `e2e/compose.yaml`, in the versions FAF runs.
//!
//! Ignored by default, because it needs that stack. `node e2e/client-check.mjs`
//! signs the tokens and runs it.
//!
//! What is not real is the browser half of the sign-in: the stack has no Hydra,
//! so [`StackAuth`] hands out a token the runner signed with the stack's own
//! key. Everything the test does not look at is a fake port, and the API the
//! lobby client may ask for names is an address nothing listens on, so that
//! nothing here can reach the live services.
#![cfg(not(target_os = "android"))]

#[path = "e2e_stack/fake_game.rs"]
mod fake_game;

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use faf_app::infra::{fake_ports, LobbyClient, LobbyConfig, TokenStore};
use faf_app::ports::{AuthPort, AuthResult};
use faf_app::{App, Ports};
use faf_domain::state::{
    AuthCommand, AuthStatus, JoinState, LobbyCommand, LobbyStatus, Player, PlayerLobbyRating,
};
use faf_domain::AppState;
use serde::Deserialize;

use fake_game::{FakeGame, Match};

/// Room for `faf-uid`, which takes its time on a cold first run.
const PATIENCE: Duration = Duration::from_secs(40);

const NO_API: &str = "http://127.0.0.1:9";

#[derive(Clone, Deserialize)]
struct StackPlayer {
    id: i32,
    name: String,
    token: String,
}

struct StackAuth {
    player: StackPlayer,
    tokens: TokenStore,
}

#[async_trait]
impl AuthPort for StackAuth {
    async fn login(
        &self,
        _remember: bool,
        _link: &(dyn Fn(String) + Send + Sync),
    ) -> AuthResult<Player> {
        Ok(Player::new(self.player.id, self.player.name.clone()))
    }

    fn commit_session(&self) -> bool {
        self.tokens.set(self.player.token.clone());
        true
    }

    fn discard_pending_session(&self) {}

    async fn logout(&self) -> AuthResult<()> {
        self.tokens.clear();
        Ok(())
    }
}

fn required(name: &str) -> String {
    std::env::var(name)
        .unwrap_or_else(|_| panic!("{name} is not set; run `node e2e/client-check.mjs`"))
}

/// The players the runner signed tokens for: two that only sign in, then two
/// that play. The tests run side by side, and a second sign-in with an account
/// ends the first.
fn players() -> [StackPlayer; 4] {
    serde_json::from_str(&required("FAF_E2E_PLAYERS")).expect("FAF_E2E_PLAYERS is not readable")
}

/// Start a client, sign `player` in and connect it to the stack's lobby.
async fn sign_in(player: StackPlayer) -> App {
    sign_in_with(player, fake_ports()).await
}

/// [`sign_in`], with `ports` for everything that is not the lobby.
async fn sign_in_with(player: StackPlayer, ports: Ports) -> App {
    let tokens = TokenStore::new();
    let lobby = LobbyClient::new(
        LobbyConfig {
            ws_url: required("FAF_E2E_LOBBY_URL"),
            user_api_base: NO_API.into(),
            api_base: NO_API.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            uid_path: required("FAF_UID_PATH"),
        },
        tokens.clone(),
    );
    let (app, app_loop) = App::new(
        "e2e",
        Ports {
            auth: Arc::new(StackAuth { player, tokens }),
            lobby: Arc::new(lobby),
            ..ports
        },
    );
    tokio::spawn(app_loop.run());

    app.dispatch_and_wait(AuthCommand::Login { remember: false }.into())
        .await
        .expect("sign-in was refused");
    until(&app, "the signed-in player", |state| {
        state.auth.status == AuthStatus::LoggedIn
    })
    .await;
    app.dispatch(LobbyCommand::Connect.into())
        .await
        .expect("connect was refused");
    app
}

async fn until(app: &App, what: &str, done: impl Fn(&AppState) -> bool) {
    let deadline = tokio::time::Instant::now() + PATIENCE;
    while !app.with_state(&done) {
        assert!(
            tokio::time::Instant::now() < deadline,
            "never saw {what}; the lobby is {:?}, notifications: {:?}",
            app.with_state(|state| state.lobby.status),
            app.with_state(|state| state.notifications.items.clone()),
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn is_online(state: &AppState, player: &StackPlayer) -> bool {
    state
        .social
        .players
        .iter()
        .any(|seen| seen.id == player.id && seen.login == player.name)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the local FAF stack: node e2e/client-check.mjs"]
async fn two_clients_sign_in_and_see_each_other() {
    let [first, second, ..] = players();
    let (one, two) = tokio::join!(sign_in(first.clone()), sign_in(second.clone()));

    for app in [&one, &two] {
        until(app, "a connected lobby", |state| {
            state.lobby.status == LobbyStatus::Connected
        })
        .await;
        until(app, "the 1v1 queue", |state| {
            state
                .lobby
                .matchmaker_queues
                .iter()
                .any(|queue| queue.queue_name == "ladder1v1" && queue.team_size == 1)
        })
        .await;
        until(app, "both players online", |state| {
            is_online(state, &first) && is_online(state, &second)
        })
        .await;
    }
    // The test data makes the second player a friend of the first.
    until(&one, "the friend list", |state| {
        state.social.is_friend(&second.name)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the local FAF stack: node e2e/client-check.mjs"]
async fn a_token_the_stack_did_not_sign_is_refused() {
    let [mut player, ..] = players();
    let signature = player.token.rfind('.').expect("a token has a signature") + 1;
    player.token.replace_range(signature.., &"A".repeat(342));

    let app = sign_in(player).await;
    until(&app, "the refusal", |state| {
        state
            .notifications
            .items
            .iter()
            .any(|item| format!("{item:?}").contains("Invalid access token provided"))
    })
    .await;
    app.with_state(|state| assert_ne!(state.lobby.status, LobbyStatus::Connected));
}

/// The leaderboard the stack's 1v1 queue rates on, by FAF's test data.
const LEADERBOARD: &str = "global";

fn rating_of(state: &AppState, player: &StackPlayer) -> Option<PlayerLobbyRating> {
    state
        .social
        .players
        .iter()
        .find(|seen| seen.id == player.id)?
        .ratings
        .iter()
        .find(|rating| rating.leaderboard == LEADERBOARD)
        .cloned()
}

/// The rating once the lobby has sent the player: what a player without a game
/// starts from when there is none yet.
async fn known_rating(app: &App, player: &StackPlayer) -> PlayerLobbyRating {
    until(app, "the player before the match", |state| {
        is_online(state, player)
    })
    .await;
    app.with_state(|state| rating_of(state, player))
        .unwrap_or_else(|| PlayerLobbyRating {
            leaderboard: LEADERBOARD.into(),
            rating: 0,
            mean: 1500.0,
            deviation: 500.0,
            games_played: 0,
        })
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the local FAF stack: node e2e/client-check.mjs"]
async fn a_ladder_match_is_played_and_rated() {
    let [.., first, second] = players();
    let game = Match::new();
    let (one, two) = tokio::join!(
        sign_in_with(first.clone(), FakeGame::ports(&game)),
        sign_in_with(second.clone(), FakeGame::ports(&game)),
    );
    let clients = [(&one, &first), (&two, &second)];

    let mut before = Vec::new();
    for (app, player) in clients {
        until(app, "a connected lobby", |state| {
            state.lobby.status == LobbyStatus::Connected
        })
        .await;
        before.push(known_rating(app, player).await);
    }
    // The lower rated one wins, so that match after match on the same stack
    // keeps the two close enough for the matchmaker to pair them.
    let winner = usize::from(before[1].mean < before[0].mean);

    for (app, _) in clients {
        app.dispatch(
            LobbyCommand::StartSearch {
                queue_names: vec!["ladder1v1".into()],
            }
            .into(),
        )
        .await
        .expect("the search was refused");
    }

    for (app, _) in clients {
        until(app, "the match in progress", |state| {
            state.lobby.join == JoinState::InGame
                && state
                    .lobby
                    .live_games
                    .iter()
                    .any(|live| Some(live.id) == game.id())
        })
        .await;
    }

    game.finish(clients[winner].1.id);
    let mut rated = Vec::new();
    for (index, (app, player)) in clients.into_iter().enumerate() {
        until(app, "the end of the match", |state| {
            state.lobby.join == JoinState::Idle
        })
        .await;
        until(app, "the new rating", |state| {
            rating_of(state, player)
                .is_some_and(|rating| rating.games_played == before[index].games_played + 1)
        })
        .await;
        let after = app
            .with_state(|state| rating_of(state, player))
            .expect("a rating that was just seen");
        println!(
            "game {:?}, {}: {:.1}/{:.1} -> {:.1}/{:.1}",
            game.id(),
            player.name,
            before[index].mean,
            before[index].deviation,
            after.mean,
            after.deviation
        );
        assert_eq!(after.mean > before[index].mean, index == winner);
        assert_eq!(after.mean < before[index].mean, index != winner);
        rated.push(after);
    }

    // Again from the database, as the next sign-in will read it.
    for (app, _) in clients {
        app.dispatch(LobbyCommand::Disconnect.into())
            .await
            .expect("disconnect was refused");
    }
    let again = tokio::join!(sign_in(first.clone()), sign_in(second.clone()));
    for (app, player, rated) in [
        (&again.0, &first, &rated[0]),
        (&again.1, &second, &rated[1]),
    ] {
        until(app, "the same rating after a new sign-in", |state| {
            rating_of(state, player).is_some_and(|stored| {
                stored.games_played == rated.games_played
                    && (stored.mean - rated.mean).abs() < 0.01
                    && (stored.deviation - rated.deviation).abs() < 0.01
            })
        })
        .await;
    }
}
