//! A recorded update laid over a state, as `applyEvent` in
//! `ui/src/store/reducer.ts` does it: a whole slice replaces the old one, a
//! delta goes through the reducer.

use faf_domain::frontend::{FrontendUpdate, SettingsUpdate};
use faf_domain::state::SettingsState;
use faf_domain::{reduce, AppEvent, AppState};

pub fn apply(state: &mut AppState, update: &FrontendUpdate) {
    use FrontendUpdate as U;
    macro_rules! whole {
        ($value:expr => $($field:ident).+) => {
            state.$($field).+.clone_from($value)
        };
    }
    macro_rules! delta {
        ($kind:ident, $event:expr) => {
            reduce(state, &AppEvent::$kind((**$event).clone()))
        };
    }
    match update {
        U::Session(value) => whole!(value => session),
        U::Auth(value) => whole!(value => auth),
        U::AccountSession(value) => {
            state.auth.clone_from(&value.auth);
            state.chat.clone_from(&value.chat);
            state.notifications.clone_from(&value.notifications);
        }
        U::Nav(value) => whole!(value => nav),
        U::Notifications(value) => whole!(value => notifications),
        U::Clan(value) => whole!(value => clan),
        U::Reporting(value) => whole!(value => reporting),
        U::Reviews(value) => whole!(value => reviews),
        U::Streams(value) => whole!(value => streams),
        U::Tutorials(value) => whole!(value => tutorials),
        U::GalacticWar(value) => whole!(value => galactic_war),
        U::LinuxRuntime(value) => whole!(value => linux_runtime),
        U::Install(value) => whole!(value => install),
        U::Connectivity(value) => whole!(value => connectivity),
        U::Settings(value) => settings(&mut state.settings, value),
        U::Chat(event) => delta!(Chat, event),
        U::Lobby(event) => delta!(Lobby, event),
        U::Replays(event) => delta!(Replays, event),
        U::Maps(event) => delta!(Maps, event),
        U::Mods(event) => delta!(Mods, event),
        U::Social(event) => delta!(Social, event),
        U::Tourney(event) => delta!(Tourney, event),
        U::Changelog(event) => delta!(Changelog, event),
        U::UnitHistory(event) => delta!(UnitHistory, event),
        U::ClientUpdate(event) => delta!(ClientUpdate, event),
        U::Guides(event) => delta!(Guides, event),
        U::Uploads(event) => delta!(Uploads, event),
        U::Training(event) => delta!(Training, event),
        U::PlayerCard(event) => delta!(PlayerCard, event),
        U::Leaderboard(event) => delta!(Leaderboard, event),
        U::MapGenerator(event) => delta!(MapGenerator, event),
        U::Events(event) => delta!(Events, event),
        U::Coop(event) => delta!(Coop, event),
    }
}

fn settings(state: &mut SettingsState, update: &SettingsUpdate) {
    use SettingsUpdate as S;
    match update {
        S::All(value) => state.clone_from(value),
        S::Theme(value) => state.theme.clone_from(value),
        S::GamePath(value) => state.game_path.clone_from(value),
        S::ReplayGamePath(value) => state.replay_game_path.clone_from(value),
        S::Paths(value) => state.paths.clone_from(value),
        S::General(value) => state.general.clone_from(value),
        S::Appearance(value) => state.appearance.clone_from(value),
        S::Social(value) => state.social.clone_from(value),
        S::Notifications(value) => state.notifications.clone_from(value),
        S::Chat(value) => state.chat.clone_from(value),
        S::Game(value) => state.game.clone_from(value),
        S::Discord(value) => state.discord.clone_from(value),
        S::WebLink(value) => state.web_link.clone_from(value),
        S::Connectivity(value) => state.connectivity.clone_from(value),
        S::Debug(value) => state.debug.clone_from(value),
        S::Updates(value) => state.updates.clone_from(value),
        S::Browsing(value) => state.browsing.clone_from(value),
        S::Events(value) => state.events.clone_from(value),
        S::KeptGeneratedMaps(value) => state.kept_generated_maps.clone_from(value),
        S::MapGenerator(value) => state.map_generator.clone_from(value),
        S::MatchmakerVetoes(value) => state.matchmaker_vetoes.clone_from(value),
        S::MapPoolsSeen(value) => state.map_pools_seen.clone_from(value),
        S::AvatarHistory(value) => state.avatar_history.clone_from(value),
        S::CacheInfo(value) => state.cache_info.clone_from(value),
    }
}
