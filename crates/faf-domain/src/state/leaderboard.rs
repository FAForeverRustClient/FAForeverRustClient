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

/// Standard inclusive lower bounds (in rating points) used to bucket a
/// rating board into uniform 100-point bands from `0` to `2400`, flanked by
/// `< 0` and `2400+` open-ended tails.
pub const RATING_DISTRIBUTION_THRESHOLDS: [i32; 25] = [
    0, 100, 200, 300, 400, 500, 600, 700, 800, 900, 1000, 1100, 1200, 1300, 1400, 1500, 1600, 1700,
    1800, 1900, 2000, 2100, 2200, 2300, 2400,
];

/// Which rating board and activity window a distribution histogram describes.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RatingDistributionQuery {
    pub leaderboard: String,
    pub active_only: bool,
}

/// One rating bracket of a rating board's player distribution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RatingDistributionBucket {
    /// Inclusive lower rating bound (`None` for the lowest open-ended tail).
    pub min_rating: Option<i32>,
    /// Exclusive upper rating bound (`None` for the highest open-ended tail).
    pub max_rating: Option<i32>,
    /// Players whose rating falls in this bracket.
    pub count: i32,
}

impl RatingDistributionBucket {
    /// Whether `rating` belongs to this bracket.
    pub fn contains(&self, rating: i32) -> bool {
        self.min_rating.is_none_or(|lo| rating >= lo)
            && self.max_rating.is_none_or(|hi| rating < hi)
    }
}

/// Player distribution across rating brackets for one rating leaderboard.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RatingDistribution {
    pub leaderboard: String,
    pub active_only: bool,
    pub total_players: i32,
    pub buckets: Vec<RatingDistributionBucket>,
    /// Account that `own_rating` and `own_rank` belong to, so a cached copy
    /// or an account switch can never attribute one player's mark to another.
    #[serde(default)]
    #[specta(optional)]
    pub own_player_id: Option<i32>,
    #[serde(default)]
    #[specta(optional)]
    pub own_rating: Option<i32>,
    #[serde(default)]
    #[specta(optional)]
    pub own_rank: Option<i32>,
}

impl RatingDistribution {
    /// Strip account-specific fields before persisting to a shared disk cache.
    pub fn without_own_player(&self) -> Self {
        Self {
            own_player_id: None,
            own_rating: None,
            own_rank: None,
            ..self.clone()
        }
    }

    /// Bucket index containing `rating`, if any.
    pub fn bucket_index_for(&self, rating: i32) -> Option<usize> {
        self.buckets
            .iter()
            .position(|bucket| bucket.contains(rating))
    }

    /// Estimated median rating interpolated linearly across the 50th-percentile
    /// bucket. Open-ended tails have no known width to interpolate across.
    pub fn estimated_median_rating(&self) -> Option<i32> {
        if self.total_players <= 0 || self.buckets.is_empty() {
            return None;
        }
        let target = self.total_players as f64 * 0.5;
        let mut seen = 0.0_f64;
        for bucket in &self.buckets {
            let count = bucket.count.max(0) as f64;
            if seen + count >= target && count > 0.0 {
                let frac = ((target - seen) / count).clamp(0.0, 1.0);
                let estimate = match (bucket.min_rating, bucket.max_rating) {
                    (Some(lo), Some(hi)) => lo as f64 + (hi - lo) as f64 * frac,
                    _ => return None,
                };
                return Some(estimate.round() as i32);
            }
            seen += count;
        }
        None
    }

    /// Percentage of the ladder at or above `rank` (for example rank 150 of
    /// 10,000 is `1.5`), clamped into `(0.0, 100.0]`.
    pub fn top_percent(&self, rank: i32) -> Option<f64> {
        if self.total_players <= 0 || rank <= 0 {
            return None;
        }
        let pct = (rank as f64 / self.total_players as f64) * 100.0;
        Some(pct.clamp(0.01, 100.0))
    }

    /// Cumulative share of players with ratings at or above `bucket_index`
    /// (inclusive), as a percentage in `[0.0, 100.0]`.
    pub fn bucket_top_percent(&self, bucket_index: usize) -> Option<f64> {
        if self.total_players <= 0 || bucket_index >= self.buckets.len() {
            return None;
        }
        let at_or_above: i64 = self.buckets[bucket_index..]
            .iter()
            .map(|b| i64::from(b.count.max(0)))
            .sum();
        if at_or_above <= 0 {
            return Some(0.0);
        }
        let pct = (at_or_above as f64 / self.total_players as f64) * 100.0;
        Some(pct.clamp(0.0, 100.0))
    }
}

/// Convert `total` and ascending `(threshold, count_with_rating_ge_threshold)`
/// pairs into non-negative rating buckets whose counts sum to `total`.
///
/// Enforces monotonic cumulative counts so concurrent ladder updates between
/// count requests never yield negative bucket sizes.
pub fn build_distribution_buckets(
    total: i32,
    cumulative_ge: &[(i32, i32)],
) -> Vec<RatingDistributionBucket> {
    let total = total.max(0);
    if cumulative_ge.is_empty() {
        return vec![RatingDistributionBucket {
            min_rating: None,
            max_rating: None,
            count: total,
        }];
    }
    let mut pairs: Vec<(i32, i32)> = cumulative_ge.to_vec();
    pairs.sort_by_key(|(threshold, _)| *threshold);

    let mut monotonic = Vec::with_capacity(pairs.len());
    let mut ceiling = total;
    for (threshold, count) in pairs {
        let clamped = count.clamp(0, ceiling);
        monotonic.push((threshold, clamped));
        ceiling = clamped;
    }

    let mut buckets = Vec::with_capacity(monotonic.len() + 1);
    let (first_t, first_ge) = monotonic[0];
    buckets.push(RatingDistributionBucket {
        min_rating: None,
        max_rating: Some(first_t),
        count: (total - first_ge).max(0),
    });
    for window in monotonic.windows(2) {
        let (lo, lo_ge) = window[0];
        let (hi, hi_ge) = window[1];
        buckets.push(RatingDistributionBucket {
            min_rating: Some(lo),
            max_rating: Some(hi),
            count: (lo_ge - hi_ge).max(0),
        });
    }
    let (last_t, last_ge) = *monotonic.last().expect("non-empty");
    buckets.push(RatingDistributionBucket {
        min_rating: Some(last_t),
        max_rating: None,
        count: last_ge.max(0),
    });
    buckets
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
    #[serde(default)]
    #[specta(optional)]
    pub distribution_query: Option<RatingDistributionQuery>,
    #[serde(default)]
    #[specta(optional)]
    pub distribution: Option<RatingDistribution>,
    #[serde(default)]
    pub distribution_status: LeaderboardStatus,
    /// Unix seconds of the disk snapshot while a cached distribution is shown.
    #[serde(default)]
    #[specta(optional)]
    pub distribution_cached_at: Option<u32>,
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
    #[serde(rename_all = "camelCase")]
    DistributionLoading {
        query: RatingDistributionQuery,
    },
    #[serde(rename_all = "camelCase")]
    DistributionLoaded {
        #[serde(default)]
        #[specta(optional)]
        cached_at: Option<u32>,
        distribution: RatingDistribution,
    },
    #[serde(rename_all = "camelCase")]
    DistributionLoadFailed {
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
    LoadDistribution {
        query: RatingDistributionQuery,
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
        LeaderboardEvent::DistributionLoading { query } => {
            if state.distribution_query.as_ref() != Some(query) {
                state.distribution = None;
                state.distribution_cached_at = None;
            }
            state.distribution_query = Some(query.clone());
            state.distribution_status = LeaderboardStatus::Loading;
        }
        LeaderboardEvent::DistributionLoaded {
            cached_at,
            distribution,
        } => {
            state.distribution_query = Some(RatingDistributionQuery {
                leaderboard: distribution.leaderboard.clone(),
                active_only: distribution.active_only,
            });
            state.distribution = Some(distribution.clone());
            state.distribution_cached_at = *cached_at;
            state.distribution_status = if cached_at.is_some() {
                LeaderboardStatus::Loading
            } else {
                LeaderboardStatus::Ready
            };
        }
        LeaderboardEvent::DistributionLoadFailed { reason } => {
            state.distribution_status = LeaderboardStatus::Failed {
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

    #[test]
    fn distribution_buckets_enforce_monotonicity_and_preserve_total() {
        // Deliberately non-monotonic cumulative counts (e.g. ladder moved by 2
        // players between requests) must never produce negative buckets.
        let buckets = build_distribution_buckets(100, &[(0, 95), (500, 98), (1000, 40), (1500, 5)]);
        assert_eq!(buckets.len(), 5);
        assert_eq!(buckets[0].min_rating, None);
        assert_eq!(buckets[0].max_rating, Some(0));
        assert_eq!(buckets[0].count, 5);
        assert_eq!(buckets[1].count, 0);
        assert_eq!(buckets[2].count, 55);
        assert_eq!(buckets[3].count, 35);
        assert_eq!(buckets[4].min_rating, Some(1500));
        assert_eq!(buckets[4].max_rating, None);
        assert_eq!(buckets[4].count, 5);
        let sum: i32 = buckets.iter().map(|b| b.count).sum();
        assert_eq!(sum, 100);
    }

    #[test]
    fn distribution_does_not_invent_a_median_inside_an_open_tail() {
        for above in [0, 100] {
            let dist = RatingDistribution {
                total_players: 100,
                buckets: build_distribution_buckets(100, &[(0, above), (2400, above)]),
                ..RatingDistribution::default()
            };
            assert_eq!(dist.estimated_median_rating(), None);
        }
    }

    #[test]
    fn distribution_helpers_locate_bucket_median_and_percentile() {
        let dist = RatingDistribution {
            leaderboard: "global".into(),
            active_only: true,
            total_players: 100,
            buckets: build_distribution_buckets(100, &[(0, 95), (500, 75), (1000, 25), (1500, 5)]),
            own_player_id: Some(7),
            own_rating: Some(1200),
            own_rank: Some(10),
        };
        assert_eq!(dist.bucket_index_for(-50), Some(0));
        assert_eq!(dist.bucket_index_for(0), Some(1));
        assert_eq!(dist.bucket_index_for(1200), Some(3));
        assert_eq!(dist.bucket_index_for(2100), Some(4));
        assert_eq!(dist.estimated_median_rating(), Some(750));
        assert_eq!(dist.top_percent(10), Some(10.0));
        assert_eq!(dist.bucket_top_percent(3), Some(25.0));
        let scrubbed = dist.without_own_player();
        assert_eq!(scrubbed.own_player_id, None);
        assert_eq!(scrubbed.own_rating, None);
        assert_eq!(scrubbed.own_rank, None);
    }
}
