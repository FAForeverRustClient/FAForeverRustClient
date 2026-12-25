//! Notification tone, action labels, and artwork resolution.
//!
//! Ports `ui/src/features/notifications/notificationPresentation.tsx` and
//! `ui/src/features/notifications/notificationArtwork.tsx`.

use std::sync::{Arc, OnceLock};

use faf_domain::protocol::map_generator::is_generated_map;
use faf_domain::state::maps::base_folder_name;
use faf_domain::state::{AppState, ClientNotification, NotificationAction, NotificationKind};
use gpui_kit::http_client::Url;
use gpui_kit::{Image, ImageFormat, ImageSource};

use crate::i18n::t;

/// Visual accent tone for a notification card, dot, or desktop logo mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotificationTone {
    #[default]
    Default,
    Server,
    Warning,
    Error,
}

pub fn notification_tone(item: &ClientNotification) -> NotificationTone {
    match item.kind {
        NotificationKind::Error => NotificationTone::Error,
        NotificationKind::ServerWarning | NotificationKind::GameCacheAlert => {
            NotificationTone::Warning
        }
        NotificationKind::ServerNotice => NotificationTone::Server,
        _ => NotificationTone::Default,
    }
}

/// The line/button label saying what clicking the action does, kept only where
/// clicking is not simply "show me this tab".
pub fn action_label(action: Option<&NotificationAction>) -> Option<String> {
    let key = match action? {
        NotificationAction::AcceptPartyInvite { .. } => "notifications.action.acceptPartyInvite",
        NotificationAction::WatchLive { .. } => "notifications.action.watchLive",
        NotificationAction::WatchLiveWhenReady { .. } => "notifications.action.watchLiveWhenReady",
        NotificationAction::OpenStream { .. } => "notifications.action.openStream",
        NotificationAction::FocusGame => "notifications.action.focusGame",
        NotificationAction::OpenGame { .. } => "notifications.action.openGame",
        NotificationAction::OpenReview { .. } => "notifications.action.openReview",
        NotificationAction::UpdateClient => "notifications.action.updateClient",
        NotificationAction::OpenTournamentDraft { .. } => "notifications.action.openDraft",
        // Labelled: the click joins a matchmaker queue.
        NotificationAction::StartSearch { .. } => "notifications.action.startSearch",
        NotificationAction::OpenChat { .. }
        | NotificationAction::OpenMatchmaking
        | NotificationAction::OpenCustomGames
        | NotificationAction::OpenSettings { .. }
        | NotificationAction::OpenEvent { .. } => return None,
    };
    Some(t(key))
}

/// The label of the quieter button that switches this event off. Only the
/// notice about somebody else's search has it: it is on without having been
/// asked for, so the way out belongs on the card itself.
pub fn mute_label(action: Option<&NotificationAction>) -> Option<String> {
    matches!(action, Some(NotificationAction::StartSearch { .. }))
        .then(|| t("notifications.action.muteQueueOpponent"))
}

/// Whether `url` points at `twitch.tv` or a subdomain of it.
pub fn is_twitch_url(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url.trim()) else {
        return false;
    };
    parsed.host_str().is_some_and(|host| {
        let host = host.to_ascii_lowercase();
        host == "twitch.tv" || host.ends_with(".twitch.tv")
    })
}

/// Artwork shown beside a notification: either a validated HTTPS URL or one of
/// the client's bundled local assets (for generated maps and test samples).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationArtwork {
    Remote(String),
    MapGenPlaceholder,
    FafLogo,
    /// Deliberately broken asset used by the `missingArt` test scenario.
    Missing,
}

impl NotificationArtwork {
    /// Convert into a GPUI `ImageSource`, returning `None` for the `Missing`
    /// scenario so the card drops the artwork column cleanly.
    pub fn image_source(&self) -> Option<ImageSource> {
        match self {
            Self::Remote(url) => Some(ImageSource::from(url.clone())),
            Self::MapGenPlaceholder => Some(ImageSource::from(mapgen_placeholder_image())),
            Self::FafLogo => Some(ImageSource::from(faf_logo_svg_image())),
            Self::Missing => None,
        }
    }
}

fn mapgen_placeholder_image() -> Arc<Image> {
    static ART: OnceLock<Arc<Image>> = OnceLock::new();
    ART.get_or_init(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!("../../../ui/public/assets/mapgen-placeholder.png").to_vec(),
        ))
    })
    .clone()
}

fn faf_logo_svg_image() -> Arc<Image> {
    static ART: OnceLock<Arc<Image>> = OnceLock::new();
    ART.get_or_init(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Svg,
            include_bytes!("../../../ui/public/assets/faflogo.svg").to_vec(),
        ))
    })
    .clone()
}

/// The bundled FAF logo SVG bytes, for monochrome tinting in desktop cards.
pub const FAF_LOGO_SVG: &[u8] = include_bytes!("../../../ui/public/assets/faflogo.svg");

/// Resolve the artwork for a live notification from `AppState`, mirroring
/// `notificationArtwork` in `ui/src/features/notifications/notificationArtwork.tsx`.
pub fn notification_artwork(
    item: &ClientNotification,
    state: &AppState,
) -> Option<NotificationArtwork> {
    let action = item.action.as_ref()?;
    match action {
        NotificationAction::OpenChat { channel } => {
            let avatar = state
                .social
                .players
                .iter()
                .find(|p| p.login.eq_ignore_ascii_case(channel))
                .map(|p| p.avatar_url.as_str())
                .filter(|url| !url.is_empty())?;
            validate_https_artwork(avatar).map(NotificationArtwork::Remote)
        }
        NotificationAction::OpenGame { game_id } => {
            let map = state
                .lobby
                .games
                .iter()
                .find(|g| g.id == *game_id)
                .map(|g| g.map.as_str())?;
            map_artwork(map, state)
        }
        NotificationAction::WatchLive { target }
        | NotificationAction::WatchLiveWhenReady { target } => map_artwork(&target.map, state),
        _ => None,
    }
}

fn map_artwork(map: &str, state: &AppState) -> Option<NotificationArtwork> {
    let folder = normalized_folder(map);
    if folder.is_empty() {
        return None;
    }
    if is_generated_map(&folder) {
        return Some(NotificationArtwork::MapGenPlaceholder);
    }
    // Check coop missions first if matching folder.
    if let Some(mission) = state
        .coop
        .missions
        .iter()
        .find(|m| m.map_folder_name.eq_ignore_ascii_case(&folder))
    {
        if let Some(url) = validate_https_artwork(&mission.thumbnail_url_small) {
            return Some(NotificationArtwork::Remote(url));
        }
    }
    // Check vault map records.
    let base = base_folder_name(&folder);
    if let Some(vault_map) = state.maps.vault.iter().find(|m| {
        m.folder_name.eq_ignore_ascii_case(&folder)
            || base_folder_name(&m.folder_name) == base
            || m.display_name.eq_ignore_ascii_case(map.trim())
    }) {
        if let Some(url) = validate_https_artwork(&vault_map.thumbnail_url) {
            return Some(NotificationArtwork::Remote(url));
        }
    }
    // Fall back to the canonical preview service URL (also used for base-game maps).
    preview_service_url(&folder).map(NotificationArtwork::Remote)
}

fn normalized_folder(name: &str) -> String {
    let mut parts = name
        .trim()
        .rsplit(['/', '\\'])
        .filter(|part| !part.is_empty());
    let last = parts.next().unwrap_or_default().to_lowercase();
    if let Some(stem) = last.strip_suffix("_scenario.lua") {
        return parts
            .next()
            .map(str::to_lowercase)
            .unwrap_or_else(|| stem.to_owned());
    }
    last.strip_suffix(".zip")
        .or_else(|| last.strip_suffix(".fafmap"))
        .map(str::to_owned)
        .unwrap_or(last)
}

fn preview_service_url(folder: &str) -> Option<String> {
    let mut url = Url::parse("https://content.faforever.com/maps/previews/small/").ok()?;
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .push(&format!("{folder}.png"));
    Some(url.into())
}

fn validate_https_artwork(raw: &str) -> Option<String> {
    let parsed = Url::parse(raw.trim()).ok()?;
    (parsed.scheme() == "https" && parsed.username().is_empty() && parsed.password().is_none())
        .then(|| parsed.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::state::Game;

    #[test]
    fn base_game_and_vault_maps_resolve_to_preview_service_https() {
        let mut state = AppState::default();
        state.lobby.games.push(Game {
            id: 7,
            title: String::new(),
            host: String::new(),
            players: 1,
            max_players: 2,
            map: "scmp_009".into(),
            mod_name: "faf".into(),
            average_rating: 0,
            rating_type: "global".into(),
            password_protected: false,
            visibility: "public".into(),
            game_type: "custom".into(),
            launched_at: None,
            hosted_at: None,
            rating_min: None,
            rating_max: None,
            enforce_rating_range: false,
            teams: Default::default(),
            sim_mods: Default::default(),
        });
        let item = ClientNotification {
            id: "g".into(),
            kind: NotificationKind::FriendJoinedGame,
            title: String::new(),
            body: String::new(),
            created_at: String::new(),
            read: false,
            action: Some(NotificationAction::OpenGame { game_id: 7 }),
            text: None,
        };
        assert_eq!(
            notification_artwork(&item, &state),
            Some(NotificationArtwork::Remote(
                "https://content.faforever.com/maps/previews/small/scmp_009.png".into()
            ))
        );

        state.lobby.games[0].map = "setons_clutch.v0002".into();
        assert_eq!(
            notification_artwork(&item, &state),
            Some(NotificationArtwork::Remote(
                "https://content.faforever.com/maps/previews/small/setons_clutch.v0002.png".into()
            ))
        );
    }

    #[test]
    fn action_labels_match_web_policy() {
        assert!(action_label(Some(&NotificationAction::OpenMatchmaking)).is_none());
        assert!(mute_label(Some(&NotificationAction::OpenMatchmaking)).is_none());
        let search = NotificationAction::StartSearch {
            queue_name: "ladder1v1".into(),
        };
        assert!(action_label(Some(&search)).is_some());
        assert!(mute_label(Some(&search)).is_some());
        assert!(action_label(Some(&NotificationAction::OpenChat {
            channel: "#aeolus".into()
        }))
        .is_none());
        assert!(action_label(Some(&NotificationAction::AcceptPartyInvite {
            player_id: 1
        }))
        .is_some());
        assert!(action_label(Some(&NotificationAction::OpenGame { game_id: 1 })).is_some());
        assert!(action_label(Some(&NotificationAction::FocusGame)).is_some());
        assert!(is_twitch_url("https://www.twitch.tv/faflive"));
        assert!(!is_twitch_url("https://example.com/twitch.tv"));
    }
}
