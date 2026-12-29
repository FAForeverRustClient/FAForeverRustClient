//! Leaderboard API boundary.

use async_trait::async_trait;
use faf_domain::state::{
    League, LeagueSeason, PlayerRatings, RatingDistribution, RatingDistributionQuery,
    RatingLeaderboard, RatingPage, RatingQuery, SeasonLeaderboard,
};

#[async_trait]
pub trait LeaderboardPort: Send + Sync {
    async fn list_rating_leaderboards(&self) -> Result<Vec<RatingLeaderboard>, String>;
    async fn list_leagues(&self) -> Result<Vec<League>, String>;
    async fn list_ratings(&self, query: &RatingQuery) -> Result<RatingPage, String>;
    /// What these players are rated on every board, for the columns beside the
    /// one being ranked. One request per hundred rows the API will return.
    async fn list_player_ratings(&self, player_ids: &[i32]) -> Result<Vec<PlayerRatings>, String>;
    async fn list_seasons(&self, league_id: i32) -> Result<Vec<LeagueSeason>, String>;
    async fn list_season_leaderboard(&self, season_id: i32) -> Result<SeasonLeaderboard, String>;

    /// Bucketed rating distribution across one rating board, plus the signed-in
    /// player's rating and rank on that board when available.
    async fn load_rating_distribution(
        &self,
        query: &RatingDistributionQuery,
        _own_player_id: Option<i32>,
    ) -> Result<RatingDistribution, String> {
        Ok(RatingDistribution {
            leaderboard: query.leaderboard.clone(),
            active_only: query.active_only,
            ..RatingDistribution::default()
        })
    }

    /// The board list stored by [`Self::store_catalog`] on an earlier run,
    /// shown while a fresh one loads. Adapters without a cache have none.
    async fn cached_catalog(&self) -> Option<(u32, (Vec<RatingLeaderboard>, Vec<League>))> {
        None
    }
    async fn store_catalog(&self, _boards: &[RatingLeaderboard], _leagues: &[League]) {}
    /// A stored page for `query`. Only plain browsing is kept: an adapter
    /// answers `None` for a player search or a date range.
    async fn cached_ratings(&self, _query: &RatingQuery) -> Option<(u32, RatingPage)> {
        None
    }
    async fn store_ratings(&self, _query: &RatingQuery, _page: &RatingPage) {}
    /// A stored public rating histogram (without account-specific marks).
    async fn cached_distribution(
        &self,
        _query: &RatingDistributionQuery,
    ) -> Option<(u32, RatingDistribution)> {
        None
    }
    async fn store_distribution(
        &self,
        _query: &RatingDistributionQuery,
        _distribution: &RatingDistribution,
    ) {
    }
    /// A stored list of seasons for `league_id`, shown while a fresh one loads.
    async fn cached_seasons(&self, _league_id: i32) -> Option<Vec<LeagueSeason>> {
        None
    }
    async fn store_seasons(&self, _league_id: i32, _seasons: &[LeagueSeason]) {}
    /// A stored season leaderboard for `season_id`. Completed past seasons are
    /// immutable and can be served directly without hitting the API again.
    async fn cached_season_leaderboard(&self, _season_id: i32) -> Option<(u32, SeasonLeaderboard)> {
        None
    }
    async fn store_season_leaderboard(&self, _season_id: i32, _leaderboard: &SeasonLeaderboard) {}
}
