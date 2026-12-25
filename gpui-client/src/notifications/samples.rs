//! Local notification examples covering every [`NotificationKind`], for the
//! Settings preview and delivery test dialog.
//!
//! Ports `ui/src/features/notifications/notificationSamples.ts`.

use faf_domain::state::{
    ClientNotification, LiveReplayTarget, NotificationAction, NotificationKind,
    NotificationPreferences, ReviewKind, ReviewTarget,
};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::i18n::{t, t_args};

use super::presentation::NotificationArtwork;

/// Every [`NotificationKind`] in the exact order shown in the test dialog.
pub const ALL_NOTIFICATION_KINDS: [NotificationKind; 29] = [
    NotificationKind::MatchFound,
    NotificationKind::DraftTurn,
    NotificationKind::PrivateMessage,
    NotificationKind::Mention,
    NotificationKind::FriendOnline,
    NotificationKind::FriendOffline,
    NotificationKind::FriendPlaying,
    NotificationKind::FriendJoinedGame,
    NotificationKind::NewCustomGame,
    NotificationKind::GameFull,
    NotificationKind::GameLaunched,
    NotificationKind::ReviewReminder,
    NotificationKind::EventReminder,
    NotificationKind::ReplayAvailable,
    NotificationKind::PartyInvite,
    NotificationKind::ReportSubmitted,
    NotificationKind::ServerNotice,
    NotificationKind::ServerWarning,
    NotificationKind::MapGenerated,
    NotificationKind::GameCacheAlert,
    NotificationKind::GameInstall,
    NotificationKind::ClientUpdate,
    NotificationKind::StreamLive,
    NotificationKind::QueueOpponent,
    NotificationKind::MapPoolReleased,
    NotificationKind::UploadFinished,
    NotificationKind::AvatarRestored,
    NotificationKind::WebLink,
    NotificationKind::Error,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestScenario {
    Normal,
    Burst,
    Long,
    MissingArt,
    Repeat,
}

pub const ALL_SCENARIOS: [TestScenario; 5] = [
    TestScenario::Normal,
    TestScenario::Burst,
    TestScenario::Long,
    TestScenario::MissingArt,
    TestScenario::Repeat,
];

impl TestScenario {
    pub fn label(self) -> String {
        let key = match self {
            Self::Normal => "notifications.test.scenario.normal",
            Self::Burst => "notifications.test.scenario.burst",
            Self::Long => "notifications.test.scenario.long",
            Self::MissingArt => "notifications.test.scenario.missingArt",
            Self::Repeat => "notifications.test.scenario.repeat",
        };
        t(key)
    }
}

#[derive(Debug, Clone)]
pub struct SampleCard {
    pub item: ClientNotification,
    pub artwork: Option<NotificationArtwork>,
}

enum SampleImage {
    None,
    Avatar,
    Map,
}

struct SampleSpec {
    title: &'static str,
    body: Option<&'static str>,
    image: SampleImage,
}

fn spec_for(kind: NotificationKind) -> SampleSpec {
    match kind {
        NotificationKind::MatchFound => SampleSpec {
            title: "notifications.msg.matchFound.title",
            body: Some("notifications.msg.matchFound.body"),
            image: SampleImage::None,
        },
        NotificationKind::DraftTurn => SampleSpec {
            title: "notifications.msg.draftTurn.title",
            body: Some("notifications.msg.draftTurn.body"),
            image: SampleImage::None,
        },
        NotificationKind::PrivateMessage => SampleSpec {
            title: "notifications.msg.privateMessage.title",
            body: None,
            image: SampleImage::Avatar,
        },
        NotificationKind::Mention => SampleSpec {
            title: "notifications.msg.mention.title",
            body: None,
            image: SampleImage::Avatar,
        },
        NotificationKind::FriendOnline => SampleSpec {
            title: "notifications.msg.friendOnline.title",
            body: Some("notifications.msg.friendOnline.body"),
            image: SampleImage::Avatar,
        },
        NotificationKind::FriendOffline => SampleSpec {
            title: "notifications.msg.friendOffline.title",
            body: Some("notifications.msg.friendOffline.body"),
            image: SampleImage::Avatar,
        },
        NotificationKind::FriendPlaying => SampleSpec {
            title: "notifications.msg.friendPlaying.title",
            body: Some("notifications.msg.friendPlaying.body"),
            image: SampleImage::Map,
        },
        NotificationKind::FriendJoinedGame => SampleSpec {
            title: "notifications.msg.friendJoinedGame.title",
            body: Some("notifications.msg.friendJoinedGame.body"),
            image: SampleImage::Map,
        },
        NotificationKind::NewCustomGame => SampleSpec {
            title: "notifications.msg.newCustomGame.title",
            body: Some("notifications.msg.newCustomGame.body"),
            image: SampleImage::Map,
        },
        NotificationKind::GameFull => SampleSpec {
            title: "notifications.msg.gameFull.title",
            body: Some("notifications.msg.gameFull.body"),
            image: SampleImage::Map,
        },
        NotificationKind::GameLaunched => SampleSpec {
            title: "notifications.msg.gameLaunched.title",
            body: Some("notifications.msg.gameLaunched.body"),
            image: SampleImage::None,
        },
        NotificationKind::ReviewReminder => SampleSpec {
            title: "notifications.msg.reviewReminder.title",
            body: Some("notifications.msg.reviewReminder.body"),
            image: SampleImage::Map,
        },
        NotificationKind::EventReminder => SampleSpec {
            title: "notifications.test.eventReminder",
            body: None,
            image: SampleImage::None,
        },
        NotificationKind::ReplayAvailable => SampleSpec {
            title: "notifications.msg.friendReplayReady.title",
            body: Some("notifications.msg.friendReplayReady.body"),
            image: SampleImage::Map,
        },
        NotificationKind::PartyInvite => SampleSpec {
            title: "notifications.msg.partyInvite.title",
            body: Some("notifications.msg.partyInvite.body"),
            image: SampleImage::Avatar,
        },
        NotificationKind::ReportSubmitted => SampleSpec {
            title: "notifications.msg.reportSubmitted.title",
            body: Some("notifications.msg.reportSubmitted.body"),
            image: SampleImage::None,
        },
        NotificationKind::ServerNotice => SampleSpec {
            title: "notifications.msg.serverInfo.title",
            body: None,
            image: SampleImage::None,
        },
        NotificationKind::ServerWarning => SampleSpec {
            title: "notifications.msg.serverWarning.title",
            body: None,
            image: SampleImage::None,
        },
        NotificationKind::MapGenerated => SampleSpec {
            title: "notifications.msg.mapReady.title",
            body: None,
            image: SampleImage::Map,
        },
        NotificationKind::GameCacheAlert => SampleSpec {
            title: "notifications.msg.gameCacheAlert.title",
            body: None,
            image: SampleImage::None,
        },
        NotificationKind::GameInstall => SampleSpec {
            title: "notifications.msg.linuxRuntimeMissing.title",
            body: None,
            image: SampleImage::None,
        },
        NotificationKind::ClientUpdate => SampleSpec {
            title: "notifications.msg.clientUpdate.title",
            body: Some("notifications.msg.clientUpdate.body"),
            image: SampleImage::None,
        },
        NotificationKind::StreamLive => SampleSpec {
            title: "settings.notifications.streamLive",
            body: None,
            image: SampleImage::None,
        },
        NotificationKind::QueueOpponent => SampleSpec {
            title: "notifications.msg.queueOpponent.title",
            body: Some("notifications.msg.queueOpponent.body"),
            image: SampleImage::None,
        },
        NotificationKind::MapPoolReleased => SampleSpec {
            title: "notifications.msg.newMapPool.title",
            body: Some("notifications.msg.newMapPool.body"),
            image: SampleImage::None,
        },
        NotificationKind::UploadFinished => SampleSpec {
            title: "notifications.msg.mapPublished.title",
            body: Some("notifications.msg.mapPublished.body"),
            image: SampleImage::None,
        },
        NotificationKind::AvatarRestored => SampleSpec {
            title: "notifications.msg.avatarRestored.title",
            body: Some("notifications.msg.avatarRestored.body"),
            image: SampleImage::Avatar,
        },
        NotificationKind::WebLink => SampleSpec {
            title: "notifications.msg.webLinkSearch.title",
            body: Some("notifications.msg.webLinkSearch.body"),
            image: SampleImage::None,
        },
        NotificationKind::Error => SampleSpec {
            title: "notifications.msg.replayFailed.title",
            body: None,
            image: SampleImage::None,
        },
    }
}

fn sample_action(kind: NotificationKind) -> Option<NotificationAction> {
    let chat = NotificationAction::OpenChat {
        channel: "notification-test".into(),
    };
    let game = NotificationAction::OpenGame { game_id: 0 };
    let settings = NotificationAction::OpenSettings {
        section: Some("notifications".into()),
    };
    let live_target = || LiveReplayTarget {
        uid: 0,
        mod_name: "faf".into(),
        map: "notification-test".into(),
    };
    match kind {
        NotificationKind::MatchFound | NotificationKind::MapPoolReleased => {
            Some(NotificationAction::OpenMatchmaking)
        }
        NotificationKind::QueueOpponent => Some(NotificationAction::StartSearch {
            queue_name: "notification-test".into(),
        }),
        NotificationKind::DraftTurn => Some(NotificationAction::OpenTournamentDraft {
            tournament_id: "notification-test".into(),
        }),
        NotificationKind::PrivateMessage
        | NotificationKind::Mention
        | NotificationKind::FriendOnline => Some(chat),
        NotificationKind::FriendPlaying => Some(NotificationAction::WatchLiveWhenReady {
            target: live_target(),
        }),
        NotificationKind::FriendJoinedGame | NotificationKind::NewCustomGame => Some(game),
        NotificationKind::GameFull => Some(NotificationAction::FocusGame),
        NotificationKind::ReviewReminder => Some(NotificationAction::OpenReview {
            target: ReviewTarget {
                kind: ReviewKind::Game,
                id: 0,
                name: String::new(),
            },
        }),
        NotificationKind::EventReminder => Some(NotificationAction::OpenEvent {
            occurrence_id: "notification-test".into(),
        }),
        NotificationKind::ReplayAvailable => Some(NotificationAction::WatchLive {
            target: live_target(),
        }),
        NotificationKind::PartyInvite => {
            Some(NotificationAction::AcceptPartyInvite { player_id: 0 })
        }
        NotificationKind::GameCacheAlert | NotificationKind::GameInstall => Some(settings),
        NotificationKind::ClientUpdate => Some(NotificationAction::UpdateClient),
        NotificationKind::StreamLive => Some(NotificationAction::OpenStream {
            url: "https://www.twitch.tv/faflive".into(),
        }),
        NotificationKind::FriendOffline
        | NotificationKind::GameLaunched
        | NotificationKind::ReportSubmitted
        | NotificationKind::ServerNotice
        | NotificationKind::ServerWarning
        | NotificationKind::MapGenerated
        | NotificationKind::UploadFinished
        | NotificationKind::AvatarRestored
        | NotificationKind::WebLink
        | NotificationKind::Error => None,
    }
}

/// Build one synthetic notification card for `kind`, `id`, and `scenario`.
pub fn sample_notification(
    kind: NotificationKind,
    id: impl Into<String>,
    scenario: TestScenario,
) -> SampleCard {
    let spec = spec_for(kind);
    let player = t("notifications.test.player");
    let game_name = t("notifications.test.game");
    let params: [(&str, &str); 14] = [
        ("login", &player),
        ("host", &player),
        ("sender", &player),
        ("first", &player),
        ("players", &player),
        ("title", &game_name),
        ("game", &game_name),
        ("name", &game_name),
        ("tournament", &game_name),
        ("queue", "1v1"),
        ("queues", "1 vs 1"),
        ("count", "1"),
        ("teamSize", "1"),
        ("version", "0.0.0"),
    ];
    let badge = t("notifications.test.badge");
    let title = format!("[{badge}] {}", t_args(spec.title, &params));
    let base_body = spec
        .body
        .map(|key| t_args(key, &params))
        .unwrap_or_else(|| t("notifications.test.message"));
    let body = if scenario == TestScenario::Long {
        std::iter::repeat_n(base_body.as_str(), 6)
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        base_body
    };
    let created_at = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "2026-01-01T00:00:00Z".into());
    let artwork = if scenario == TestScenario::MissingArt {
        Some(NotificationArtwork::Missing)
    } else {
        match spec.image {
            SampleImage::Map => Some(NotificationArtwork::MapGenPlaceholder),
            SampleImage::Avatar => Some(NotificationArtwork::FafLogo),
            SampleImage::None => None,
        }
    };
    SampleCard {
        item: ClientNotification {
            id: id.into(),
            kind,
            title,
            body,
            created_at,
            read: false,
            action: sample_action(kind),
            text: None,
        },
        artwork,
    }
}

/// Whether the user's event switch for `kind` is currently enabled.
pub fn sample_event_enabled(kind: NotificationKind, preferences: &NotificationPreferences) -> bool {
    match kind {
        NotificationKind::MatchFound => preferences.match_found,
        NotificationKind::DraftTurn => preferences.draft_turn,
        NotificationKind::PrivateMessage => preferences.private_messages,
        NotificationKind::Mention => preferences.mentions,
        NotificationKind::FriendOnline => preferences.friend_online,
        NotificationKind::FriendOffline => preferences.friend_offline,
        NotificationKind::FriendPlaying => preferences.friend_playing,
        NotificationKind::FriendJoinedGame => preferences.friend_joined_game,
        NotificationKind::NewCustomGame => preferences.new_custom_games,
        NotificationKind::GameFull => preferences.game_full,
        NotificationKind::GameLaunched => preferences.game_launched,
        NotificationKind::ReviewReminder => preferences.review_reminder,
        NotificationKind::PartyInvite => preferences.party_invites,
        NotificationKind::MapGenerated => preferences.map_generated,
        NotificationKind::StreamLive => preferences.stream_live,
        NotificationKind::QueueOpponent => preferences.queue_opponent,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n;

    #[test]
    fn all_29_kinds_produce_interpolated_samples_without_leftover_placeholders() {
        let _guard = i18n::lock_language();
        i18n::set_language("en");
        for kind in ALL_NOTIFICATION_KINDS {
            let sample = sample_notification(kind, "preview:test", TestScenario::Normal);
            assert!(
                !sample.item.title.contains('{'),
                "{kind:?} title has placeholder: {}",
                sample.item.title
            );
            assert!(
                !sample.item.body.contains('{'),
                "{kind:?} body has placeholder: {}",
                sample.item.body
            );
        }
    }
}
