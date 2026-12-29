//! Auth slice: the player's identity / login lifecycle.
//!
//! Like every slice it owns its [state](AuthState), [events](AuthEvent),
//! [commands](AuthCommand) and pure [`reduce`]. How a login is actually performed
//! (OAuth, browser redirect, token exchange) lives behind a port in `faf-app`;
//! none of that leaks in here.

use serde::{Deserialize, Serialize};
use specta::Type;

/// FAF's permission role for organising tournaments.
///
/// The name the API's `ChallongeController` guards its write routes with
/// (`@Secured("ROLE_TOURNAMENT_DIRECTOR")`), held by the `faf_tournament_directors`
/// user group.
pub const ROLE_TOURNAMENT_DIRECTOR: &str = "TOURNAMENT_DIRECTOR";

/// The permission the lobby server asks for before it closes somebody's game
/// or their connection (`command_admin` in its `lobbyconnection.py`).
pub const ROLE_KICK_PLAYERS: &str = "ADMIN_KICK_SERVER";

/// The permission the lobby server asks for before it passes a message on to
/// everybody connected.
///
/// The Java client shows its broadcast entry for `WRITE_MESSAGE` instead,
/// which is not what the server checks: the server drops the message of an
/// account that holds that one alone, and says nothing about it.
pub const ROLE_BROADCAST: &str = "ADMIN_BROADCAST_MESSAGE";

/// An authenticated FAF player. Grows later (country, avatar, ratings…).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Player {
    // FAF player ids are database serials, comfortably within i32: and specta
    // forbids i64 across the JS boundary (precision loss). If an id ever needs
    // 64 bits, it crosses the boundary as a string, deliberately.
    pub id: i32,
    pub name: String,
    /// Permission roles the identity provider reports for this session.
    ///
    /// **These gate visibility, never access.** Every privileged operation is
    /// authorised server-side; an empty list here means "we could not read the
    /// roles", not "this player may do nothing". Hiding a control the server
    /// would refuse anyway is a courtesy, so being wrong costs a confusing
    /// screen: not a security hole. Anything that treated this as an
    /// authorisation decision would be trusting a value the client itself
    /// decoded.
    pub roles: Vec<String>,
}

impl Player {
    /// A player with no known roles: the ordinary case, and what every caller
    /// that has no role information should construct.
    pub fn new(id: i32, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            roles: Vec::new(),
        }
    }

    /// Whether this session reports `role`.
    ///
    /// Deliberately lenient: FAF spells the same permission `ADMIN_MAP` in the
    /// database and `ROLE_ADMIN_MAP` in Spring's authority form, and the token
    /// claim is passed through verbatim by the infrastructure in between. Since
    /// this only decides whether a button is drawn, accepting both spellings is
    /// better than silently hiding a control from someone who holds the role.
    pub fn has_role(&self, role: &str) -> bool {
        self.roles
            .iter()
            .any(|held| normalise_role(held).eq_ignore_ascii_case(normalise_role(role)))
    }

    /// Whether this session may create and manage tournaments.
    pub fn is_tournament_director(&self) -> bool {
        self.has_role(ROLE_TOURNAMENT_DIRECTOR)
    }

    /// Whether this session may close another player's game or connection.
    pub fn may_kick_players(&self) -> bool {
        self.has_role(ROLE_KICK_PLAYERS)
    }

    /// Whether this session may send a message to everybody connected.
    pub fn may_broadcast(&self) -> bool {
        self.has_role(ROLE_BROADCAST)
    }
}

fn normalise_role(role: &str) -> &str {
    let trimmed = role.trim();
    trimmed
        .strip_prefix("ROLE_")
        .or_else(|| trimmed.strip_prefix("role_"))
        .unwrap_or(trimmed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum AuthStatus {
    #[default]
    LoggedOut,
    LoggingIn,
    LoggedIn,
    Failed,
}

/// Where the active shell session came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum AuthMode {
    /// FAF OAuth: a real account, and the only mode that reaches the server.
    #[default]
    Account,
    /// The local, credential-free UI test path of a development build.
    Test,
    /// No account at all: the client opened on what it has on this disk.
    ///
    /// Deliberately not a fabricated player. Nothing signed in, so nothing is
    /// claimed about who is at the keyboard, and the shell offers only the
    /// parts of itself that never ask the server a question. What that leaves
    /// is the local replay archive, which is the reason the mode exists: a
    /// player who cannot sign in, whether their account is gone, banned or
    /// simply not reachable right now, can still watch the games on their own
    /// machine.
    Offline,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AuthState {
    pub status: AuthStatus,
    pub player: Option<Player>,
    pub error: Option<String>,
    pub mode: AuthMode,
    /// The address a browser sign-in waits on, while it waits.
    ///
    /// Shown on the login screen with a Copy button: a browser that never
    /// opened (no default browser, a launcher that failed quietly) leaves the
    /// player a way in through any browser on this machine. It is the
    /// public authorize address; the secret half of the exchange never
    /// leaves the client. Cleared by everything that ends the attempt.
    pub sign_in_link: Option<String>,
    /// A signed-in player's "Play offline" that is setting the game up first,
    /// while it does.
    ///
    /// FAF's copy of the game only exists once the client has patched it,
    /// which used to happen only when somebody played or watched a game. A
    /// player who signed in on a fresh machine and asked for an offline game
    /// was refused, although the client could fetch the files right then.
    /// Now it does, and this is what the status bar shows while it runs.
    pub offline_game: Option<OfflineGamePreparation>,
}

/// One step of setting the game up for an offline start. See
/// [`AuthState::offline_game`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OfflineGamePreparation {
    /// What the updater is doing now, in its own words.
    pub detail: String,
    /// A measured share, when the step has one.
    pub progress: Option<u8>,
}

/// The only way [`AuthState`] changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase")]
pub enum AuthEvent {
    LoginStarted,
    /// The browser sign-in is waiting on `url`. Only meaningful while a
    /// sign-in is in progress; a late one after it ended is ignored.
    SignInLinkReady {
        url: String,
    },
    LoggedIn {
        player: Player,
    },
    TestLoggedIn {
        player: Player,
    },
    /// The shell opened without an account. See [`AuthMode::Offline`].
    WentOffline,
    /// The lobby server refused this account because it is banned (#488).
    ///
    /// The session carries on as an offline one, which is what
    /// [`AuthMode::Offline`] was made for: the local replay archive stays, and
    /// everything that asks FAF a question (the lobby, chat, the vaults,
    /// reviews) goes away, as it does in the Java client once it reads the
    /// ban. `message` is the server's reason, kept as the session's error.
    Banned {
        message: String,
    },
    LoginFailed {
        message: String,
    },
    LoggedOut,
    /// The offline game is being set up before it starts. Replaces the step
    /// before it. See [`AuthState::offline_game`].
    OfflineGamePreparing {
        detail: String,
        progress: Option<u8>,
    },
    /// Setting the offline game up ended, however it ended.
    OfflineGamePreparationEnded,
}

impl AuthEvent {
    /// A new sign-in attempt or authentication outcome ends the lifetime of
    /// the previous account's in-memory activity. Socket reconnects do not.
    pub fn resets_account_activity(&self) -> bool {
        match self {
            Self::SignInLinkReady { .. }
            | Self::OfflineGamePreparing { .. }
            | Self::OfflineGamePreparationEnded => false,
            Self::LoginStarted
            | Self::LoggedIn { .. }
            | Self::TestLoggedIn { .. }
            | Self::WentOffline
            | Self::Banned { .. }
            | Self::LoginFailed { .. }
            | Self::LoggedOut => true,
        }
    }
}

/// What the UI can ask the auth service to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase")]
pub enum AuthCommand {
    /// Start the browser login and optionally retain the refresh token for the
    /// next client start.
    Login {
        remember: bool,
    },
    /// Cancel an in-flight browser login attempt and return to logged-out state.
    CancelLogin,
    /// Try a previously remembered refresh token. No-op when none is stored.
    Restore,
    /// Open the client without signing in, on local files only.
    PlayOffline,
    /// Start Forged Alliance on its own, into its own menu, without signing
    /// in: the Java client's "Play Offline" (#397). Skirmish against the AI
    /// needs no server. A failure is reported as a failed login, which is what
    /// the login screen it is started from shows.
    ///
    /// A signed-in player whose install has no FAF files yet gets them first:
    /// the same featured-mod update an online game runs, narrated in
    /// [`AuthState::offline_game`] and stopped by [`Self::CancelOfflineGame`].
    /// Signed out, it is refused with how to get them.
    LaunchOfflineGame,
    /// Stop setting the offline game up. The game is not started afterwards.
    CancelOfflineGame,
    LoginTest,
    Logout,
    LogoutTest,
}

/// Pure reducer for the auth slice.
pub fn reduce(state: &mut AuthState, event: &AuthEvent) {
    match event {
        AuthEvent::LoginStarted => {
            state.status = AuthStatus::LoggingIn;
            state.player = None;
            state.error = None;
            state.sign_in_link = None;
        }
        AuthEvent::SignInLinkReady { url } => {
            if state.status == AuthStatus::LoggingIn {
                state.sign_in_link = Some(url.clone());
            }
            return;
        }
        AuthEvent::LoggedIn { player } => {
            state.status = AuthStatus::LoggedIn;
            state.player = Some(player.clone());
            state.error = None;
            state.mode = AuthMode::Account;
        }
        AuthEvent::TestLoggedIn { player } => {
            state.status = AuthStatus::LoggedIn;
            state.player = Some(player.clone());
            state.error = None;
            state.mode = AuthMode::Test;
        }
        AuthEvent::WentOffline => {
            // No player, and none invented: an offline session is nobody. The
            // status is what the shell routes on, so it is the same
            // `LoggedIn` every other session uses; `mode` is what says which
            // of the client is actually available.
            state.status = AuthStatus::LoggedIn;
            state.player = None;
            state.error = None;
            state.mode = AuthMode::Offline;
        }
        AuthEvent::Banned { message } => {
            state.status = AuthStatus::LoggedIn;
            state.player = None;
            state.error = Some(message.clone());
            state.mode = AuthMode::Offline;
        }
        AuthEvent::LoginFailed { message } => {
            state.status = AuthStatus::Failed;
            state.player = None;
            state.error = Some(message.clone());
        }
        AuthEvent::LoggedOut => {
            state.status = AuthStatus::LoggedOut;
            state.player = None;
            state.error = None;
            state.mode = AuthMode::Account;
        }
        // Neither has anything to do with a sign-in attempt, so the link of
        // one in progress stays.
        AuthEvent::OfflineGamePreparing { detail, progress } => {
            state.offline_game = Some(OfflineGamePreparation {
                detail: detail.clone(),
                progress: *progress,
            });
            return;
        }
        AuthEvent::OfflineGamePreparationEnded => {
            state.offline_game = None;
            return;
        }
    }
    // Every event but the link itself ends or restarts the attempt it was for.
    if !matches!(event, AuthEvent::LoginStarted) {
        state.sign_in_link = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player() -> Player {
        Player::new(7, "Commander")
    }

    fn player_with_roles(roles: &[&str]) -> Player {
        Player {
            roles: roles.iter().map(|role| (*role).to_string()).collect(),
            ..player()
        }
    }

    #[test]
    fn the_sign_in_link_lives_only_as_long_as_the_attempt() {
        let link = || AuthEvent::SignInLinkReady {
            url: "https://hydra.example/oauth2/auth?state=x".into(),
        };
        let mut s = AuthState::default();
        reduce(&mut s, &link());
        assert_eq!(s.sign_in_link, None, "no attempt, no link");

        for ending in [
            AuthEvent::LoggedIn { player: player() },
            AuthEvent::LoginFailed {
                message: "timed out".into(),
            },
            AuthEvent::LoggedOut,
            AuthEvent::WentOffline,
        ] {
            let mut s = AuthState::default();
            reduce(&mut s, &AuthEvent::LoginStarted);
            reduce(&mut s, &link());
            assert!(s.sign_in_link.is_some());
            reduce(&mut s, &ending);
            assert_eq!(s.sign_in_link, None, "{ending:?} ends the attempt");
        }

        let mut s = AuthState::default();
        reduce(&mut s, &AuthEvent::LoginStarted);
        reduce(&mut s, &link());
        reduce(&mut s, &AuthEvent::LoginStarted);
        assert_eq!(s.sign_in_link, None, "a new attempt waits for its own link");
    }

    #[test]
    fn offline_game_preparation_shows_its_step_and_leaves_the_session_alone() {
        let mut s = AuthState::default();
        reduce(&mut s, &AuthEvent::LoggedIn { player: player() });
        let before = s.clone();
        reduce(
            &mut s,
            &AuthEvent::OfflineGamePreparing {
                detail: "Downloading ForgedAlliance.exe".into(),
                progress: Some(40),
            },
        );
        assert_eq!(
            s.offline_game,
            Some(OfflineGamePreparation {
                detail: "Downloading ForgedAlliance.exe".into(),
                progress: Some(40),
            })
        );
        assert_eq!(s.player, before.player);
        reduce(&mut s, &AuthEvent::OfflineGamePreparationEnded);
        assert_eq!(s, before);
        assert!(!AuthEvent::OfflineGamePreparationEnded.resets_account_activity());
    }

    #[test]
    fn a_player_without_roles_holds_none() {
        assert!(!player().is_tournament_director());
        assert!(!player().has_role("ADMIN_MAP"));
    }

    #[test]
    fn a_held_role_is_recognised() {
        assert!(player_with_roles(&["USER", "TOURNAMENT_DIRECTOR"]).is_tournament_director());
    }

    #[test]
    fn both_spellings_of_the_same_role_match() {
        // FAF writes `TOURNAMENT_DIRECTOR` in the database and
        // `ROLE_TOURNAMENT_DIRECTOR` in Spring's authority form; whichever the
        // token carries must unlock the same UI.
        for spelling in [
            "TOURNAMENT_DIRECTOR",
            "ROLE_TOURNAMENT_DIRECTOR",
            "tournament_director",
            "  TOURNAMENT_DIRECTOR  ",
        ] {
            assert!(
                player_with_roles(&[spelling]).is_tournament_director(),
                "{spelling} should be recognised"
            );
        }
    }

    #[test]
    fn a_different_role_does_not_unlock_another() {
        let player = player_with_roles(&["ADMIN_MAP", "WRITE_AVATAR"]);
        assert!(!player.is_tournament_director());
        assert!(player.has_role("ADMIN_MAP"));
    }

    #[test]
    fn the_moderator_tools_follow_the_roles_the_server_asks_for() {
        let rights = |roles: &[&str]| {
            let player = player_with_roles(roles);
            (player.may_kick_players(), player.may_broadcast())
        };
        assert_eq!(rights(&[]), (false, false));
        assert_eq!(rights(&["ADMIN_KICK_SERVER"]), (true, false));
        assert_eq!(rights(&["ROLE_ADMIN_KICK_SERVER"]), (true, false));
        assert_eq!(rights(&["ADMIN_BROADCAST_MESSAGE"]), (false, true));
        assert_eq!(rights(&["ROLE_ADMIN_BROADCAST_MESSAGE"]), (false, true));
        // What the Java client asks for, and the server does not.
        assert_eq!(rights(&["ROLE_WRITE_MESSAGE"]), (false, false));
        assert_eq!(rights(&["ADMIN_ACCOUNT_BAN"]), (false, false));
    }

    #[test]
    fn login_started_clears_error_and_marks_pending() {
        let mut s = AuthState {
            status: AuthStatus::Failed,
            player: None,
            error: Some("boom".into()),
            ..Default::default()
        };
        reduce(&mut s, &AuthEvent::LoginStarted);
        assert_eq!(s.status, AuthStatus::LoggingIn);
        assert_eq!(s.error, None);
    }

    #[test]
    fn logged_in_stores_player() {
        let mut s = AuthState::default();
        reduce(&mut s, &AuthEvent::LoggedIn { player: player() });
        assert_eq!(s.status, AuthStatus::LoggedIn);
        assert_eq!(s.player, Some(player()));
    }

    #[test]
    fn login_failed_records_message_and_drops_player() {
        let mut s = AuthState {
            status: AuthStatus::LoggingIn,
            player: Some(player()),
            error: None,
            ..Default::default()
        };
        reduce(
            &mut s,
            &AuthEvent::LoginFailed {
                message: "invalid credentials".into(),
            },
        );
        assert_eq!(s.status, AuthStatus::Failed);
        assert_eq!(s.player, None);
        assert_eq!(s.error.as_deref(), Some("invalid credentials"));
    }

    #[test]
    fn logged_out_resets() {
        let mut s = AuthState {
            status: AuthStatus::LoggedIn,
            player: Some(player()),
            error: None,
            ..Default::default()
        };
        reduce(&mut s, &AuthEvent::LoggedOut);
        assert_eq!(s, AuthState::default());
    }

    #[test]
    fn going_offline_opens_the_shell_with_nobody_signed_in() {
        let mut s = AuthState {
            status: AuthStatus::Failed,
            player: None,
            error: Some("the server did not answer".into()),
            ..Default::default()
        };
        reduce(&mut s, &AuthEvent::WentOffline);
        assert_eq!(s.status, AuthStatus::LoggedIn);
        assert_eq!(s.mode, AuthMode::Offline);
        assert_eq!(s.player, None);
        assert_eq!(s.error, None);
    }

    #[test]
    fn a_ban_turns_the_session_into_an_offline_one_that_says_why() {
        let mut s = AuthState::default();
        reduce(
            &mut s,
            &AuthEvent::LoggedIn {
                player: Player::new(1, "speed2"),
            },
        );
        reduce(
            &mut s,
            &AuthEvent::Banned {
                message: "You are banned from FAF forever.".into(),
            },
        );
        assert_eq!(s.status, AuthStatus::LoggedIn);
        assert_eq!(s.mode, AuthMode::Offline);
        assert_eq!(s.player, None);
        assert_eq!(s.error.as_deref(), Some("You are banned from FAF forever."));

        // Signing out from there is an ordinary sign-out.
        reduce(&mut s, &AuthEvent::LoggedOut);
        assert_eq!(s, AuthState::default());
    }

    #[test]
    fn leaving_an_offline_session_resets_the_mode() {
        let mut s = AuthState::default();
        reduce(&mut s, &AuthEvent::WentOffline);
        reduce(&mut s, &AuthEvent::LoggedOut);
        assert_eq!(s, AuthState::default());
    }

    #[test]
    fn test_login_marks_session_as_test_mode() {
        let mut s = AuthState::default();
        reduce(&mut s, &AuthEvent::TestLoggedIn { player: player() });
        assert_eq!(s.status, AuthStatus::LoggedIn);
        assert_eq!(s.mode, AuthMode::Test);
    }
}
