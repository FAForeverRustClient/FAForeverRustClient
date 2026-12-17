//! Leaderboards: FAF's statistical rating boards and competitive leagues.
//!
//! The legacy Python client is the reference for paged rating statistics;
//! the Java client is the reference for seasons, divisions and placement
//! progress. Both are represented in this slice so the frontend remains a
//! projection of authoritative application state.

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LeaderboardMode {
    #[default]
    Ratings,
    Leagues,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RatingLeaderboard {
    pub id: i32,
    /// The board's technical name. The UI names it from its catalogue
    /// (`leaderboardLabel`), so no display name travels with it.
    pub technical_name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct League {
    pub id: i32,
    /// The league's technical name (`1v1_league`, ...), which the UI names
    /// from its catalogue.
    pub technical_name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LeagueSeason {
    pub id: i32,
    pub league_id: i32,
    pub leaderboard_id: i32,
    /// What the UI words as "Season 12". There is no name beside it: the
    /// one this used to carry was English written here.
    pub season_number: i32,
    pub start_date: String,
    pub end_date: String,
    pub placement_games: i32,
    pub placement_games_returning_player: i32,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LeaderboardTier {
    /// The division's name key as the API sends it (`bronze`, `grandmaster`).
    ///
    /// An identifier the UI names from its catalogue, never a label. Empty
    /// when the API left the division out of the response.
    pub division: String,
    /// The subdivision's name key (`I`, `II`, ...), a Roman numeral the UI
    /// shows as sent.
    pub subdivision: String,
    /// Division index, then subdivision index. Unique within a season, which
    /// makes it the tier's identity as well as its order.
    pub division_order: i32,
    pub highest_score: i32,
    pub image_url: Option<String>,
    pub medium_image_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LeaderboardEntry {
    pub player_id: i32,
    pub rank: i32,
    pub player_name: String,
    /// Absolute URL of the player's selected avatar, when one is assigned.
    pub avatar_url: Option<String>,
    /// Hover tooltip or title of the player's selected avatar.
    pub avatar_tooltip: Option<String>,
    pub score: Option<i32>,
    pub rating: Option<i32>,
    pub mean: Option<f64>,
    pub deviation: Option<f64>,
    pub games_played: i32,
    pub won_games: Option<i32>,
    pub update_time: Option<String>,
    /// The placement's division name key (`bronze`, ...), as on
    /// [`LeaderboardTier::division`]. `None` on a rating board.
    pub division: Option<String>,
    /// The placement's subdivision name key (`I`, `II`, ...).
    pub subdivision: Option<String>,
    /// The tier this entry is placed in, the same number as its
    /// [`LeaderboardTier::division_order`].
    pub division_order: Option<i32>,
    pub highest_score: Option<i32>,
    pub division_image_url: Option<String>,
    pub division_medium_image_url: Option<String>,
    pub returning_player: Option<bool>,
}

/// One player's rating on one board, for the columns beside the board being
/// ranked.
///
/// The table used to show one board at a time and switch between them, which
/// left it with almost nothing in it once the win rate and the win count were
/// taken out: a rank, a name and a number. The thread's answer was to stop
/// switching, "display Global, 1v1, 2v2, 3v3, 4v4 in one view", and to let the
/// tabs decide which of those the ranking is by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BoardRating {
    /// The board's technical name, which is what the catalogue keys on.
    pub leaderboard: String,
    pub rating: i32,
    pub games_played: i32,
}

/// Every board one player appears on, as the second request answers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlayerRatings {
    pub player_id: i32,
    pub ratings: Vec<BoardRating>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RatingQuery {
    pub leaderboard: String,
    pub page: i32,
    pub page_size: i32,
    pub active_only: bool,
    pub updated_after: Option<String>,
    pub updated_before: Option<String>,
    pub player: String,
    /// Match `player` against former names as well as current logins, and as a
    /// part of the name rather than the whole of it (#299).
    ///
    /// Off, the search is the exact login it has always been. On, it answers
    /// "who was that", which is a list of candidates by nature: a released name
    /// can have passed through several accounts.
    pub include_former_names: bool,
}

impl Default for RatingQuery {
    fn default() -> Self {
        Self {
            leaderboard: "global".into(),
            page: 1,
            page_size: 100,
            active_only: true,
            updated_after: None,
            updated_before: None,
            player: String::new(),
            include_former_names: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RatingPage {
    pub entries: Vec<LeaderboardEntry>,
    pub page: i32,
    pub page_size: i32,
    pub total_pages: i32,
    pub total_results: Option<i32>,
}

impl Default for RatingPage {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            page: 1,
            page_size: 100,
            total_pages: 1,
            total_results: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SeasonLeaderboard {
    pub entries: Vec<LeaderboardEntry>,
    pub tiers: Vec<LeaderboardTier>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase")]
pub enum LeaderboardStatus {
    #[default]
    Idle,
    Loading,
    Ready,
    Failed {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LeaderboardState {
    pub mode: LeaderboardMode,
    pub rating_leaderboards: Vec<RatingLeaderboard>,
    pub leagues: Vec<League>,
    pub catalog_status: LeaderboardStatus,
    /// Unix seconds of the disk snapshot while it is displayed.
    #[serde(default)]
    #[specta(optional)]
    pub catalog_cached_at: Option<u32>,
    pub rating_query: RatingQuery,
    pub rating_page: RatingPage,
    pub ratings_status: LeaderboardStatus,
    /// Unix seconds of the disk snapshot while it is displayed.
    #[serde(default)]
    #[specta(optional)]
    pub ratings_cached_at: Option<u32>,
    /// What the players on the current page are rated on every other board.
    ///
    /// A second request, and its own slice of state, because it must not hold
    /// the page up: the ranked column is what the page is for, and the others
    /// fill in behind it. Cleared whenever a new page starts loading, so a
    /// stale row can never sit beside a fresh one.
    pub cross_ratings: Vec<PlayerRatings>,
    pub selected_league_id: Option<i32>,
    pub seasons: Vec<LeagueSeason>,
    pub seasons_status: LeaderboardStatus,
    pub selected_season_id: Option<i32>,
    pub season_entries: Vec<LeaderboardEntry>,
    pub tiers: Vec<LeaderboardTier>,
    pub season_status: LeaderboardStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase")]
pub enum LeaderboardEvent {
    #[serde(rename_all = "camelCase")]
    ModeChanged {
        mode: LeaderboardMode,
    },
    CatalogLoading,
    #[serde(rename_all = "camelCase")]
    CatalogLoaded {
        #[serde(default)]
        #[specta(optional)]
        cached_at: Option<u32>,
        rating_leaderboards: Vec<RatingLeaderboard>,
        leagues: Vec<League>,
    },
    #[serde(rename_all = "camelCase")]
    CatalogLoadFailed {
        reason: String,
    },
    #[serde(rename_all = "camelCase")]
    RatingsLoading {
        query: RatingQuery,
    },
    #[serde(rename_all = "camelCase")]
    RatingsLoaded {
        #[serde(default)]
        #[specta(optional)]
        cached_at: Option<u32>,
        query: RatingQuery,
        page: RatingPage,
    },
    #[serde(rename_all = "camelCase")]
    RatingsLoadFailed {
        reason: String,
    },
    /// The other boards for the page that is already on screen. Carries the
    /// query it answers, so a late reply for an abandoned page is dropped
    /// rather than drawn.
    #[serde(rename_all = "camelCase")]
    CrossRatingsLoaded {
        query: RatingQuery,
        ratings: Vec<PlayerRatings>,
    },
    #[serde(rename_all = "camelCase")]
    SeasonsLoading {
        league_id: i32,
    },
    #[serde(rename_all = "camelCase")]
    SeasonsLoaded {
        league_id: i32,
        seasons: Vec<LeagueSeason>,
    },
    #[serde(rename_all = "camelCase")]
    SeasonsLoadFailed {
        reason: String,
    },
    #[serde(rename_all = "camelCase")]
    SeasonLoading {
        season_id: i32,
    },
    #[serde(rename_all = "camelCase")]
    SeasonLoaded {
        season_id: i32,
        leaderboard: SeasonLeaderboard,
    },
    #[serde(rename_all = "camelCase")]
    SeasonLoadFailed {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase")]
pub enum LeaderboardCommand {
    #[serde(rename_all = "camelCase")]
    SetMode {
        mode: LeaderboardMode,
    },
    LoadCatalog,
    #[serde(rename_all = "camelCase")]
    LoadRatings {
        query: RatingQuery,
    },
    #[serde(rename_all = "camelCase")]
    SelectLeague {
        league_id: i32,
    },
    #[serde(rename_all = "camelCase")]
    SelectSeason {
        season_id: i32,
    },
}

pub fn reduce(state: &mut LeaderboardState, event: &LeaderboardEvent) {
    match event {
        LeaderboardEvent::ModeChanged { mode } => state.mode = *mode,
        LeaderboardEvent::CatalogLoading => {
            state.catalog_cached_at = None;
            state.catalog_status = LeaderboardStatus::Loading;
        }
        LeaderboardEvent::CatalogLoaded {
            cached_at,
            rating_leaderboards,
            leagues,
        } => {
            state.rating_leaderboards = rating_leaderboards.clone();
            state.leagues = leagues.clone();
            state.catalog_cached_at = *cached_at;
            state.catalog_status = LeaderboardStatus::Ready;
        }
        LeaderboardEvent::CatalogLoadFailed { reason } => {
            state.catalog_cached_at = None;
            state.catalog_status = LeaderboardStatus::Failed {
                reason: reason.clone(),
            };
        }
        LeaderboardEvent::RatingsLoading { query } => {
            state.rating_query = query.clone();
            state.ratings_cached_at = None;
            state.ratings_status = LeaderboardStatus::Loading;
            // The page being replaced took its other boards with it.
            state.cross_ratings.clear();
        }
        LeaderboardEvent::RatingsLoaded {
            query,
            page,
            cached_at,
        } => {
            state.rating_query = query.clone();
            state.rating_page = page.clone();
            state.ratings_cached_at = *cached_at;
            state.ratings_status = LeaderboardStatus::Ready;
        }
        LeaderboardEvent::RatingsLoadFailed { reason } => {
            state.ratings_cached_at = None;
            state.ratings_status = LeaderboardStatus::Failed {
                reason: reason.clone(),
            };
        }
        LeaderboardEvent::CrossRatingsLoaded { query, ratings } => {
            // Only for the page on screen. The second request outlives the
            // first whenever somebody pages on before it lands, and its answer
            // is about players who are no longer listed.
            if *query == state.rating_query {
                state.cross_ratings = ratings.clone();
            }
        }
        LeaderboardEvent::SeasonsLoading { league_id } => {
            state.selected_league_id = Some(*league_id);
            state.seasons_status = LeaderboardStatus::Loading;
            state.selected_season_id = None;
            state.seasons.clear();
            state.season_entries.clear();
            state.tiers.clear();
            // The board those entries belonged to is gone with them. Left at
            // `Loading`, a league with no seasons (or whose seasons fail)
            // never asks for a board, so nothing would ever end the spinner.
            state.season_status = LeaderboardStatus::Idle;
        }
        LeaderboardEvent::SeasonsLoaded { league_id, seasons } => {
            state.selected_league_id = Some(*league_id);
            state.seasons = seasons.clone();
            state.seasons_status = LeaderboardStatus::Ready;
        }
        LeaderboardEvent::SeasonsLoadFailed { reason } => {
            state.seasons_status = LeaderboardStatus::Failed {
                reason: reason.clone(),
            };
        }
        LeaderboardEvent::SeasonLoading { season_id } => {
            state.selected_season_id = Some(*season_id);
            state.season_status = LeaderboardStatus::Loading;
        }
        LeaderboardEvent::SeasonLoaded {
            season_id,
            leaderboard,
        } => {
            state.selected_season_id = Some(*season_id);
            state.season_entries = leaderboard.entries.clone();
            state.tiers = leaderboard.tiers.clone();
            state.season_status = LeaderboardStatus::Ready;
        }
        LeaderboardEvent::SeasonLoadFailed { reason } => {
            state.season_status = LeaderboardStatus::Failed {
                reason: reason.clone(),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rating_query_defaults_match_python_client() {
        let query = RatingQuery::default();
        assert_eq!(query.leaderboard, "global");
        assert_eq!(query.page, 1);
        assert_eq!(query.page_size, 100);
        assert!(query.active_only);
    }

    #[test]
    fn rating_load_keeps_query_and_page_together() {
        let mut state = LeaderboardState::default();
        let query = RatingQuery {
            page: 3,
            ..RatingQuery::default()
        };
        reduce(
            &mut state,
            &LeaderboardEvent::RatingsLoading {
                query: query.clone(),
            },
        );
        assert_eq!(state.rating_query.page, 3);
        reduce(
            &mut state,
            &LeaderboardEvent::RatingsLoaded {
                cached_at: None,
                query,
                page: RatingPage {
                    page: 3,
                    total_pages: 7,
                    ..RatingPage::default()
                },
            },
        );
        assert_eq!(state.rating_page.page, 3);
        assert_eq!(state.rating_page.total_pages, 7);
        assert_eq!(state.ratings_status, LeaderboardStatus::Ready);
    }

    #[test]
    fn changing_league_clears_stale_season_data() {
        let mut state = LeaderboardState {
            selected_season_id: Some(4),
            season_entries: vec![LeaderboardEntry {
                player_id: 1,
                rank: 1,
                player_name: "Commander".into(),
                avatar_url: None,
                avatar_tooltip: None,
                score: Some(100),
                rating: Some(1500),
                mean: None,
                deviation: None,
                games_played: 4,
                won_games: None,
                update_time: None,
                division: None,
                subdivision: None,
                division_order: None,
                highest_score: None,
                division_image_url: None,
                division_medium_image_url: None,
                returning_player: None,
            }],
            ..LeaderboardState::default()
        };
        reduce(
            &mut state,
            &LeaderboardEvent::SeasonsLoading { league_id: 8 },
        );
        assert_eq!(state.selected_league_id, Some(8));
        assert_eq!(state.selected_season_id, None);
        assert!(state.season_entries.is_empty());
    }
}
