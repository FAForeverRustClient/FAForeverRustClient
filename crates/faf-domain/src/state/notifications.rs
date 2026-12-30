//! Actionable client notifications retained in backend-owned state.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum NotificationKind {
    MatchFound,
    PrivateMessage,
    Mention,
    FriendOnline,
    FriendOffline,
    FriendPlaying,
    FriendJoinedGame,
    NewCustomGame,
    GameFull,
    GameLaunched,
    ReviewReminder,
    /// A calendar event the player asked to be reminded about is coming up.
    EventReminder,
    /// The signed-in captain's next pick in a tournament draft.
    DraftTurn,
    ReplayAvailable,
    PartyInvite,
    ReportSubmitted,
    /// An operational message authored by the FAF lobby server.
    ServerNotice,
    /// A non-fatal server notice that still requires attention.
    ServerWarning,
    /// A generated map finished building. Worth surfacing because generation is
    /// slow and usually kicked off in the background by a lobby join, so the
    /// user is very likely looking at something else when it completes.
    MapGenerated,
    /// Game file cache exceeded user-configured threshold size.
    GameCacheAlert,
    /// Something about the local Forged Alliance install changed or needs
    /// explaining: a path the client refused and what it used instead.
    ///
    /// Not [`Self::Error`], because nothing failed, and not
    /// [`Self::GameCacheAlert`], which is specifically about disk use. It keeps
    /// in the notification centre like the rest of the operational messages: a
    /// setting the user has just changed does not need the screen taken away
    /// from them to be told about it.
    GameInstall,
    /// A newer client release exists. The banner says so too, but the banner
    /// lives at the top of one workspace and this survives a tab change.
    ClientUpdate,
    /// One of FAF's own channels started broadcasting.
    ///
    /// Not on the operating-system list below, deliberately. A stream runs for
    /// hours and nothing about it expires, so taking the screen away from
    /// somebody mid-game to mention one would be exactly the interruption the
    /// request asked to avoid.
    StreamLive,
    /// Somebody near the player's rating is waiting in a matchmaker queue the
    /// player could join right away.
    ///
    /// On for every queue unless switched off: see
    /// `NotificationPreferences::queue_opponent`.
    QueueOpponent,
    /// A matchmaker queue was given a new map pool since the last login
    /// (#406). On for every queue unless one is switched off: see
    /// `NotificationPreferences::map_pool_muted_queues`.
    MapPoolReleased,
    /// A map or mod publish finished after its dialog was hidden. Closing the
    /// dialog does not stop a publish, so this is the only place its outcome
    /// can still be read.
    UploadFinished,
    /// The avatar the player chose last stopped being theirs (a rotational
    /// tournament avatar went to the next winner) and the client put the one
    /// before it back. Said once, so the change is not a mystery.
    AvatarRestored,
    /// The web client did something on this computer: started or stopped a
    /// search, or joined a game. Said every time, so a search nobody at this
    /// desk started is never a mystery, and so a player who did not turn the
    /// link on for themselves finds out that it is on.
    WebLink,
    Error,
}

impl NotificationKind {
    /// Whether this kind may leave the client and become an operating-system
    /// notification.
    ///
    /// The client used to mirror its whole notification stream to the OS, so a
    /// friend coming online, a review reminder and a report receipt all pushed
    /// a toast over whatever the user was doing. That is not what an OS
    /// notification is for. It interrupts; the notification centre does not,
    /// and it is still there when the user comes back.
    ///
    /// So the test for this list is narrow, and it is not "is this important".
    /// It is: **is somebody or something waiting on an answer that expires?**
    ///
    /// - [`Self::MatchFound`]: the queue popped and the timer is running.
    /// - [`Self::PartyInvite`]: another player is sitting there waiting.
    /// - [`Self::GameLaunched`]: the game is up and the lobby is holding.
    /// - [`Self::MapGenerated`]: generation is slow, which is exactly why the
    ///   user tabbed away, and a lobby join is blocked until it finishes.
    /// - [`Self::EventReminder`]: the player asked to be told before a thing
    ///   starts, and being told after it started is the one failure a reminder
    ///   has. It is also the only kind on this list the player opted into one
    ///   at a time.
    /// - [`Self::GameFull`]: the lobby is complete and about to launch. It is
    ///   off unless the player switched it on, and the reason to switch it on
    ///   is to sit in a filling lobby with the client in the background: kept
    ///   to the notification centre, it only ever reached the one person it
    ///   cannot help, the one already looking at the client.
    /// - [`Self::QueueOpponent`]: the same reasoning. It exists for somebody
    ///   waiting with the client in the background for an opponent to turn up,
    ///   it comes at most once in half an hour, and the opponent it announces
    ///   stops waiting the moment somebody else takes them.
    /// - [`Self::PrivateMessage`] and [`Self::Mention`]: a player wrote to the
    ///   user or named them and is waiting for an answer, which is worth little
    ///   once they have given up. The Java client shows both as its corner
    ///   popup by default. Only lines addressed to the user count, the channel
    ///   already in front of them with the client focused announces nothing
    ///   (`notificationGate.ts`), and a burst of pings is held to the repeat
    ///   cooldown.
    ///
    /// Everything else fails that test, including the loud-sounding ones. An
    /// error, a server notice, a cache warning and a new client version are all
    /// worth reading; none of them is worth taking the screen away from
    /// somebody mid-game, and all of them keep.
    ///
    /// Users who preferred the old behaviour can have it back with
    /// `settings.notifications.desktop_all_kinds`; this list is what the switch
    /// means when it is off, which is the default.
    pub fn raises_os_notification(self) -> bool {
        matches!(
            self,
            Self::MatchFound
                | Self::PartyInvite
                | Self::GameLaunched
                | Self::MapGenerated
                | Self::EventReminder
                | Self::DraftTurn
                | Self::GameFull
                | Self::QueueOpponent
                | Self::PrivateMessage
                | Self::Mention
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "type",
    content = "payload",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum NotificationAction {
    OpenChat {
        channel: String,
    },
    OpenMatchmaking,
    /// Search in one matchmaker queue, on the notice that somebody near the
    /// player's rating is waiting in it.
    StartSearch {
        queue_name: String,
    },
    /// Return to the live game owned by this client. Never accepts a process id.
    FocusGame,
    OpenGame {
        game_id: i32,
    },
    OpenReview {
        target: crate::state::ReviewTarget,
    },
    OpenCustomGames,
    AcceptPartyInvite {
        player_id: i32,
    },
    WatchLive {
        target: super::LiveReplayTarget,
    },
    /// Start a live replay as soon as the five-minute delay lets it (#653):
    /// on the notice that refused it for being too early.
    WatchLiveWhenReady {
        target: super::LiveReplayTarget,
    },
    OpenSettings {
        section: Option<String>,
    },
    /// Open the calendar on one occurrence's detail panel.
    #[serde(rename_all = "camelCase")]
    OpenEvent {
        occurrence_id: String,
    },
    OpenTournamentDraft {
        tournament_id: String,
    },
    /// Open a live stream in the browser.
    ///
    /// The URL travels with the action rather than being rebuilt from a channel
    /// name, because the notification may outlive the broadcast it is about and
    /// the link it offered should still be the link it offered. The frontend
    /// validates it as an ordinary HTTPS address before opening it, the way it
    /// does every other address the backend hands it.
    OpenStream {
        url: String,
    },
    /// Download the client release on offer and install it (#682), or install
    /// it straight away when it is already downloaded. Opening Settings, as
    /// this notice used to, landed on a page with no download button on it.
    UpdateClient,
    /// Show the log of a game that crashed. A file name in the client's game
    /// log folder, never a path.
    OpenGameLog {
        file_name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClientNotification {
    pub id: String,
    pub kind: NotificationKind,
    pub title: String,
    pub body: String,
    pub created_at: String,
    pub read: bool,
    pub action: Option<NotificationAction>,
    /// The catalog entry this notification is written from, when it has one.
    /// `title` and `body` stay the English text, for the OS notification
    /// before the UI has a language and for anything that reads them raw; the
    /// UI shows this translated instead (#458).
    pub text: Option<NotificationText>,
}

/// A notification's text as a catalog key and the values it is filled with.
///
/// The UI looks up `<key>.title` and `<key>.body` and fills each with
/// `params`. A side the catalog has no entry for falls back to the English
/// `title` or `body`, so a server-supplied reason is still shown as sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NotificationText {
    pub key: String,
    pub params: BTreeMap<String, String>,
    /// What a failure's `reason` parameter means, where the backend knows it:
    /// the UI says the cause in its own sentence rather than reading it out of
    /// the reason's wording. Absent from notifications saved before it existed.
    #[serde(default)]
    pub cause: Option<crate::state::FailureCause>,
}

impl NotificationText {
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            params: BTreeMap::new(),
            cause: None,
        }
    }

    pub fn with(mut self, name: impl Into<String>, value: impl ToString) -> Self {
        self.params.insert(name.into(), value.to_string());
        self
    }

    /// The failure's cause, for the UI to say plainly. See [`Self::cause`].
    pub fn with_cause(mut self, cause: crate::state::FailureCause) -> Self {
        self.cause = Some(cause);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NotificationState {
    pub items: Vec<ClientNotification>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase")]
pub enum NotificationEvent {
    Added { notification: ClientNotification },
    Read { id: String },
    ReadMany { ids: Vec<String> },
    Dismissed { id: String },
    Cleared,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase")]
pub enum NotificationCommand {
    MarkRead {
        id: String,
    },
    MarkReadMany {
        ids: Vec<String>,
    },
    Dismiss {
        id: String,
    },
    Clear,
    /// "Don't tell me again" on a [`NotificationKind::QueueOpponent`] notice:
    /// switch that event off, and say where it is switched on again.
    MuteQueueOpponent,
}

pub fn reduce(state: &mut NotificationState, event: &NotificationEvent) {
    match event {
        NotificationEvent::Added { notification } => {
            state.items.retain(|item| item.id != notification.id);
            state.items.insert(0, notification.clone());
            state.items.truncate(50);
        }
        NotificationEvent::Read { id } => {
            if let Some(item) = state.items.iter_mut().find(|item| &item.id == id) {
                item.read = true;
            }
        }
        NotificationEvent::ReadMany { ids } => {
            for item in state.items.iter_mut().filter(|item| ids.contains(&item.id)) {
                item.read = true;
            }
        }
        NotificationEvent::Dismissed { id } => state.items.retain(|item| &item.id != id),
        NotificationEvent::Cleared => state.items.clear(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str) -> ClientNotification {
        ClientNotification {
            id: id.into(),
            kind: NotificationKind::Mention,
            title: "Mention".into(),
            body: "hello".into(),
            created_at: "now".into(),
            read: false,
            action: None,
            text: None,
        }
    }

    #[test]
    fn notifications_are_newest_first_and_bounded() {
        let mut state = NotificationState::default();
        for index in 0..55 {
            reduce(
                &mut state,
                &NotificationEvent::Added {
                    notification: item(&index.to_string()),
                },
            );
        }
        assert_eq!(state.items.len(), 50);
        assert_eq!(state.items[0].id, "54");
    }

    #[test]
    fn read_dismiss_and_clear_are_idempotent() {
        let mut state = NotificationState::default();
        reduce(
            &mut state,
            &NotificationEvent::Added {
                notification: item("1"),
            },
        );
        reduce(&mut state, &NotificationEvent::Read { id: "1".into() });
        assert!(state.items[0].read);
        reduce(&mut state, &NotificationEvent::Dismissed { id: "1".into() });
        reduce(&mut state, &NotificationEvent::Dismissed { id: "1".into() });
        reduce(&mut state, &NotificationEvent::Cleared);
        assert!(state.items.is_empty());
    }

    #[test]
    fn a_batch_read_marks_only_the_named_entries() {
        let mut state = NotificationState::default();
        for id in ["1", "2", "3"] {
            reduce(
                &mut state,
                &NotificationEvent::Added {
                    notification: item(id),
                },
            );
        }
        reduce(
            &mut state,
            &NotificationEvent::ReadMany {
                ids: vec!["1".into(), "3".into(), "unknown".into()],
            },
        );
        let read: Vec<_> = state
            .items
            .iter()
            .map(|item| (item.id.as_str(), item.read))
            .collect();
        assert_eq!(read, [("3", true), ("2", false), ("1", true)]);
    }

    #[test]
    fn only_the_kinds_somebody_is_waiting_on_leave_the_client() {
        for kind in [
            NotificationKind::MatchFound,
            NotificationKind::PartyInvite,
            NotificationKind::GameLaunched,
            NotificationKind::MapGenerated,
            NotificationKind::EventReminder,
            NotificationKind::DraftTurn,
            NotificationKind::GameFull,
            NotificationKind::QueueOpponent,
            NotificationKind::PrivateMessage,
            NotificationKind::Mention,
        ] {
            assert!(kind.raises_os_notification(), "{kind:?} expires");
        }

        // The ones that read as urgent and are not: all of these keep until the
        // user looks at the client again, and none is worth taking the screen
        // away from somebody mid-game.
        for kind in [
            NotificationKind::Error,
            NotificationKind::ServerWarning,
            NotificationKind::ServerNotice,
            NotificationKind::GameCacheAlert,
            NotificationKind::GameInstall,
            NotificationKind::ClientUpdate,
            NotificationKind::UploadFinished,
            NotificationKind::AvatarRestored,
            NotificationKind::WebLink,
            NotificationKind::FriendOnline,
            NotificationKind::FriendOffline,
            NotificationKind::FriendPlaying,
            NotificationKind::NewCustomGame,
            NotificationKind::ReviewReminder,
            NotificationKind::ReplayAvailable,
            NotificationKind::ReportSubmitted,
        ] {
            assert!(!kind.raises_os_notification(), "{kind:?} keeps");
        }
    }
}
