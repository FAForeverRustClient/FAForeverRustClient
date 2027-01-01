//! One module per tab, mirroring `ui/src/features/<tab>/`, plus the shared
//! sign-in view. Every tab already has its file: a change to one tab stays in
//! its own module, never this one or `shell.rs`.

use faf_domain::state::Tab;
use gpui_kit::*;

use crate::core::Core;

pub mod changelog;
pub mod chat;
pub mod contacts;
pub(crate) mod date_input;
pub mod events;
pub mod leaderboard;
pub mod links;
pub mod login;
pub mod map_3d;
pub mod map_zoom;
pub mod maps;
pub(in crate::views) mod moderation;
pub mod mods;
pub(in crate::views) mod multi_select;
pub mod news;
pub mod play;
mod player_menu;
pub mod replays;
pub(in crate::views) mod saved_searches;
pub(in crate::views) mod search_bar;
pub mod settings;
pub mod tournaments;
pub mod training;
pub(in crate::views) mod unit_pictures;
pub mod units;

/// Reuse only data the client already has. Hover never mounts a view,
/// changes a selection, or runs a catalogue search.
pub(crate) fn warm_tab(tab: Tab, core: &Entity<Core>, cx: &mut App) {
    use faf_domain::state::{
        LeaderboardCommand, LeaderboardMode, LeaderboardStatus, MapListStatus, MapsCommand,
        MapsSection, ModListStatus, ModsCommand, ModsSection, ReplayCommand, ReplaysSection,
    };
    let (urls, prefetch): (Vec<String>, Vec<faf_domain::AppCommand>) =
        core.read(cx).read(|state| {
            if state.session.offline_auth {
                return (Vec::new(), Vec::new());
            }
            let mut prefetch = Vec::new();
            let urls = match tab {
                Tab::Maps if state.nav.maps_section == MapsSection::Vault => {
                    if state.maps.vault_status == MapListStatus::Idle {
                        prefetch.push(MapsCommand::LoadVault.into());
                    }
                    state
                        .maps
                        .browse
                        .iter()
                        .take(16)
                        .filter_map(|map| {
                            play::maps::predicted_url(&map.folder_name, &map.thumbnail_url)
                        })
                        .collect()
                }
                Tab::Mods if state.nav.mods_section == ModsSection::Vault => {
                    if state.mods.vault_status == ModListStatus::Idle {
                        prefetch.push(ModsCommand::LoadVault.into());
                    }
                    state
                        .mods
                        .browse
                        .iter()
                        .take(16)
                        .filter_map(|item| crate::urls::upgraded_https(&item.thumbnail_url))
                        .collect()
                }
                Tab::Leaderboard => {
                    if state.leaderboard.catalog_status == LeaderboardStatus::Idle {
                        prefetch.push(LeaderboardCommand::LoadCatalog.into());
                    }
                    let board = &state.leaderboard;
                    let rows = match board.mode {
                        LeaderboardMode::Ratings => &board.rating_page.entries,
                        LeaderboardMode::Leagues => &board.season_entries,
                    };
                    rows.iter()
                        .take(28)
                        .filter_map(|row| row.avatar_url.clone())
                        .collect()
                }
                Tab::Replays => {
                    if state.maps.vault_status == MapListStatus::Idle {
                        prefetch.push(MapsCommand::LoadVault.into());
                    }
                    if state.replays.featured_mods.is_empty() {
                        prefetch.push(ReplayCommand::LoadFeaturedMods.into());
                    }
                    match state.nav.replays_section {
                        ReplaysSection::Online => state
                            .replays
                            .vault
                            .iter()
                            .take(16)
                            .filter_map(|replay| {
                                play::maps::predicted_url(&replay.map, &replay.map_thumbnail_url)
                            })
                            .collect(),
                        ReplaysSection::Live => state
                            .lobby
                            .live_games
                            .iter()
                            .take(16)
                            .filter_map(|game| play::maps::predicted_url(&game.map, ""))
                            .collect(),
                        ReplaysSection::Local => Vec::new(),
                    }
                }
                Tab::Play => state
                    .lobby
                    .games
                    .iter()
                    .take(16)
                    .filter_map(|game| play::maps::predicted_url(&game.map, ""))
                    .collect(),
                _ => Vec::new(),
            };
            (urls, prefetch)
        });
    for command in prefetch {
        core.read(cx).dispatch(command);
    }
    crate::http::pictures::warm(urls, cx);
}

/// The view for a tab, built once on its first visit. Exhaustive: a new
/// `Tab` variant does not compile until it has a view here. The arms are
/// kept apart by blank lines so changes to two tabs never touch adjacent lines.
pub fn build(tab: Tab, core: &Entity<Core>, window: &mut Window, cx: &mut App) -> AnyView {
    match tab {
        Tab::News => cx
            .new(|cx| news::NewsView::new(core.clone(), window, cx))
            .into(),

        Tab::Chat => cx
            .new(|cx| chat::ChatView::new(core.clone(), window, cx))
            .into(),

        Tab::Play => cx
            .new(|cx| play::PlayView::new(core.clone(), window, cx))
            .into(),

        Tab::Replays => cx
            .new(|cx| replays::ReplaysView::new(core.clone(), window, cx))
            .into(),

        Tab::Maps => cx
            .new(|cx| maps::MapsView::new(core.clone(), window, cx))
            .into(),

        Tab::Mods => cx
            .new(|cx| mods::ModsView::new(core.clone(), window, cx))
            .into(),

        Tab::Leaderboard => cx
            .new(|cx| leaderboard::LeaderboardView::new(core.clone(), window, cx))
            .into(),

        Tab::Tournaments => cx
            .new(|cx| tournaments::TournamentsView::new(core.clone(), window, cx))
            .into(),

        Tab::Events => cx
            .new(|cx| events::EventsView::new(core.clone(), window, cx))
            .into(),

        Tab::Training => cx
            .new(|cx| training::TrainingView::new(core.clone(), window, cx))
            .into(),

        Tab::Changelog => cx
            .new(|cx| changelog::ChangelogView::new(core.clone(), window, cx))
            .into(),

        Tab::Units => cx
            .new(|cx| units::UnitsView::new(core.clone(), window, cx))
            .into(),

        Tab::Links => cx
            .new(|cx| links::LinksView::new(core.clone(), window, cx))
            .into(),

        Tab::Settings => cx
            .new(|cx| settings::SettingsView::new(core.clone(), window, cx))
            .into(),
    }
}
