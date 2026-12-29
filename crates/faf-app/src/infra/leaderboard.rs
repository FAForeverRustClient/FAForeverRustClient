//! FAF Data API implementation for rating boards and competitive leagues.

use std::collections::HashMap;

use async_trait::async_trait;
use faf_domain::state::{
    build_distribution_buckets, is_retired_leaderboard, leaderboard_display_rank, BoardRating,
    LeaderboardEntry, LeaderboardTier, League, LeagueSeason, PlayerRatings, RatingDistribution,
    RatingDistributionQuery, RatingLeaderboard, RatingPage, RatingQuery, SeasonLeaderboard,
    RATING_DISTRIBUTION_THRESHOLDS,
};
use futures_util::{stream, StreamExt, TryStreamExt};
use serde_json::Value;

use crate::infra::env_or;
use crate::infra::jsonapi::{
    fetch_document, rel_target, rel_targets, resource_index, JsonApiDoc, JsonApiResource,
    ResourceIndex,
};
use crate::infra::league_keys::{division_key, subdivision_key};
use crate::ports::LeaderboardPort;

/// The most rows the API returns for one request, whatever `page[size]`
/// asks for. A larger size is clamped to this without a word, so anything
/// that needs more than a hundred rows has to page.
const API_PAGE_SIZE: usize = 100;
/// The most pages of one league season that are fetched: ten thousand placed
/// players, several times the largest season FAF has had. The cap is there
/// so a runaway page count cannot turn into a runaway number of requests.
const MAX_SEASON_PAGES: i32 = 100;
/// How many requests of one listing are in flight at once.
const PAGE_CONCURRENCY: usize = 6;
/// How many rows of a name search are worth one count query each.
const MAX_RANK_LOOKUPS: usize = 25;
/// Player ids resolved per request. One page's worth, because the rows an
/// `id=in=(...)` filter matches are paged like any other: a longer list came
/// back with its first hundred players and left the rest unnamed.
const ID_CHUNK_SIZE: usize = API_PAGE_SIZE;

#[derive(Debug, Clone)]
pub struct LeaderboardConfig {
    pub api_base: String,
}

impl LeaderboardConfig {
    pub fn faf() -> Self {
        Self {
            api_base: env_or("FAF_API_BASE", "https://api.faforever.com"),
        }
    }
}

pub struct LeaderboardClient {
    config: LeaderboardConfig,
    tokens: crate::infra::session::TokenStore,
    http: reqwest::Client,
}

#[derive(Debug, Clone, Default)]
struct RatingStats {
    rating: Option<i32>,
    mean: Option<f64>,
    deviation: Option<f64>,
    games_played: i32,
    won_games: Option<i32>,
    update_time: Option<String>,
}

#[derive(Debug, Clone)]
struct ResolvedPlayer {
    name: String,
    avatar_url: Option<String>,
    avatar_tooltip: Option<String>,
}

impl LeaderboardClient {
    pub fn new(config: LeaderboardConfig, tokens: crate::infra::session::TokenStore) -> Self {
        Self {
            config,
            tokens,
            http: super::http::shared_http_client(),
        }
    }

    pub fn faf(tokens: crate::infra::session::TokenStore) -> Self {
        Self::new(LeaderboardConfig::faf(), tokens)
    }

    fn token(&self) -> Result<String, String> {
        self.tokens.get().ok_or_else(|| "not logged in".to_string())
    }

    fn collection_url(&self, resource: &str) -> Result<url::Url, String> {
        url::Url::parse(&format!("{}/data/{resource}", self.config.api_base))
            .map_err(|error| format!("invalid API base: {error}"))
    }

    /// One page of `leaderboardRating` rows for a player filter, as
    /// `(player id, board rating)` pairs plus the API's own page count.
    async fn player_ratings_page(
        &self,
        filter: &str,
        page: i32,
        token: &str,
    ) -> Result<CrossRatingPage, String> {
        let mut url = self.collection_url("leaderboardRating")?;
        url.query_pairs_mut()
            .append_pair("filter", filter)
            .append_pair("include", "leaderboard")
            .append_pair("page[number]", &page.to_string())
            .append_pair("page[size]", "100")
            .append_pair("page[totals]", "yes");
        let doc = self.get_json(url, token).await?;
        Ok(CrossRatingPage {
            total_pages: meta_i32(&doc.meta, "totalPages").unwrap_or(1).max(1),
            rows: parse_cross_ratings(&doc),
        })
    }

    async fn get_json(&self, url: url::Url, token: &str) -> Result<JsonApiDoc, String> {
        fetch_document(&self.http, url, token).await
    }

    async fn resolve_players(
        &self,
        player_ids: &[i32],
        token: &str,
    ) -> Result<HashMap<i32, ResolvedPlayer>, String> {
        let ids = unique_ids(player_ids);
        // A whole league season is thousands of players, so the chunks go out
        // several at a time rather than one after another.
        let docs: Vec<JsonApiDoc> = stream::iter(ids.chunks(ID_CHUNK_SIZE).map(<[i32]>::to_vec))
            .map(|chunk| async move {
                let mut url = self.collection_url("player")?;
                url.query_pairs_mut()
                    .append_pair("filter", &format!("id=in=({})", csv_ids(&chunk)))
                    .append_pair("include", "avatarAssignments.avatar")
                    .append_pair("page[size]", &chunk.len().to_string());
                self.get_json(url, token).await
            })
            .buffer_unordered(PAGE_CONCURRENCY)
            .try_collect()
            .await?;
        let mut players = HashMap::new();
        for doc in &docs {
            let index = resource_index(&doc.included);
            players.extend(doc.data.iter().filter_map(|resource| {
                let (avatar_url, avatar_tooltip) = avatar_info(Some(resource), &index);
                Some((
                    resource.id.parse().ok()?,
                    ResolvedPlayer {
                        name: string_attr(resource, "login")?.to_string(),
                        avatar_url,
                        avatar_tooltip,
                    },
                ))
            }));
        }
        Ok(players)
    }

    async fn season_tiers(
        &self,
        season_id: i32,
        token: &str,
    ) -> Result<Vec<LeaderboardTier>, String> {
        let mut url = self.collection_url("leagueSeasonDivisionSubdivision")?;
        url.query_pairs_mut()
            .append_pair(
                "filter",
                &format!("leagueSeasonDivision.leagueSeason.id=={season_id}"),
            )
            .append_pair("include", "leagueSeasonDivision")
            .append_pair("page[size]", "1000");
        let doc = self.get_json(url, token).await?;
        Ok(parse_tiers(&doc))
    }

    /// Every placed player of a season, best first.
    ///
    /// This used to be one request asking for ten thousand rows. The API
    /// answers any `page[size]` above a hundred with a hundred, and because the
    /// rows are sorted from the top division down, the board, its division
    /// chart and its name search all saw the hundred best players of the
    /// season and nobody else: a league with no Bronze, no Silver, no Gold.
    ///
    /// So it pages. The first page carries the API's own page count, and the
    /// rest are asked for by number rather than by paging until a short page
    /// turns up, since a short page is not the end of the results here. They
    /// go out a few at a time and come back in order, because the order is
    /// the ranking. One failed page fails the board: a season with a stretch
    /// missing from its middle would rank everybody below the gap wrongly.
    async fn season_scores(
        &self,
        season_id: i32,
        token: &str,
    ) -> Result<Vec<RawSeasonEntry>, String> {
        let first = self.season_scores_page(season_id, 1, token).await?;
        let total_pages = meta_i32(&first.meta, "totalPages")
            .unwrap_or(1)
            .clamp(1, MAX_SEASON_PAGES);
        let rest: Vec<JsonApiDoc> = stream::iter(2..=total_pages)
            .map(|page| self.season_scores_page(season_id, page, token))
            .buffered(PAGE_CONCURRENCY)
            .try_collect()
            .await?;
        let mut entries = parse_raw_season_entries(&first);
        for doc in &rest {
            entries.extend(parse_raw_season_entries(doc));
        }
        Ok(entries)
    }

    async fn season_scores_page(
        &self,
        season_id: i32,
        page: i32,
        token: &str,
    ) -> Result<JsonApiDoc, String> {
        let mut url = self.collection_url("leagueSeasonScore")?;
        url.query_pairs_mut()
            .append_pair(
                "filter",
                &format!("(leagueSeason.id=={season_id};score=ge=0)"),
            )
            .append_pair(
                "sort",
                // The id last, so two players on the same score cannot trade
                // places between two page requests and turn up twice, or not
                // at all, on either side of a page boundary.
                "-leagueSeasonDivisionSubdivision.leagueSeasonDivision.divisionIndex,-leagueSeasonDivisionSubdivision.subdivisionIndex,-score,id",
            )
            .append_pair("page[number]", &page.to_string())
            .append_pair("page[size]", &API_PAGE_SIZE.to_string())
            .append_pair("page[totals]", "yes")
            .append_pair(
                "include",
                "leagueSeasonDivisionSubdivision.leagueSeasonDivision",
            );
        self.get_json(url, token).await
    }

    /// How many players stand above this rating on the board being queried.
    ///
    /// The same query with the name dropped, counted rather than listed: the
    /// set a rank is measured in is the board the search was made on, never
    /// the row or two the search returned.
    async fn players_rated_above(
        &self,
        query: &RatingQuery,
        rating: f64,
        token: &str,
    ) -> Result<i32, String> {
        let mut filters = rating_filters(query, PlayerFilter::Dropped);
        filters.push(format!("rating=gt={rating}"));
        let mut url = self.collection_url("leaderboardRating")?;
        url.query_pairs_mut()
            .append_pair("filter", &format!("({})", filters.join(";")))
            .append_pair("page[size]", "1")
            .append_pair("page[totals]", "yes");
        let doc = self.get_json(url, token).await?;
        total_records(&doc).ok_or_else(|| "no totals in the response".to_string())
    }

    async fn distribution_count(
        &self,
        population: &str,
        rating_filter: Option<&str>,
        token: &str,
    ) -> Result<i32, String> {
        let filter = rating_filter.map_or_else(
            || format!("({population})"),
            |clause| format!("({population};{clause})"),
        );
        let mut url = self.collection_url("leaderboardRating")?;
        url.query_pairs_mut()
            .append_pair("filter", &filter)
            .append_pair("page[size]", "1")
            .append_pair("page[totals]", "yes");
        let doc = self.get_json(url, token).await?;
        total_records(&doc).ok_or_else(|| "no totals in the response".to_string())
    }

    async fn own_board_rating(
        &self,
        board: &str,
        player_id: i32,
        token: &str,
    ) -> Result<Option<BoardStanding>, String> {
        // The marker is a comparison with the board, even for inactive players.
        let population = distribution_population(board, None);
        let mut url = self.collection_url("leaderboardRating")?;
        url.query_pairs_mut()
            .append_pair("filter", &format!("({population};player.id=={player_id})"))
            .append_pair("page[size]", "1");
        let doc = self.get_json(url, token).await?;
        Ok(doc.data.first().and_then(BoardStanding::parse))
    }

    /// Give the rows of a name search their real place on the board.
    ///
    /// A page of the board is a listing: the third row of the first page is
    /// the third best player, so counting positions is both right and free. A
    /// search for a name is not a listing, it is a lookup: it returns the one
    /// row that matched, and counting positions there tells every player they
    /// are first. So for a search, and only for a search, ask the board how
    /// many players stand above each row that came back.
    ///
    /// A count that fails leaves the position in place. The rank is then as
    /// wrong as it was before, which is still better than a tab that refuses
    /// to show the player who was searched for.
    async fn rank_searched_players(
        &self,
        page: &mut RatingPage,
        doc: &JsonApiDoc,
        query: &RatingQuery,
        token: &str,
    ) {
        if query.player.trim().is_empty() || page.entries.len() > MAX_RANK_LOOKUPS {
            return;
        }
        for (entry, resource) in page.entries.iter_mut().zip(doc.data.iter()) {
            let Some(rating) = f64_attr(resource, "rating") else {
                continue;
            };
            if let Ok(above) = self.players_rated_above(query, rating, token).await {
                entry.rank = above.saturating_add(1);
            }
        }
    }
}

/// Whether a query's player name narrows the rows, or is being counted past.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlayerFilter {
    Applied,
    Dropped,
}

/// The API filters a rating board's rows on: one board, a window of activity,
/// and optionally one player.
fn rating_filters(query: &RatingQuery, player: PlayerFilter) -> Vec<String> {
    let mut filters = vec![format!(
        "leaderboard.technicalName==\"{}\"",
        escape_filter_value(&query.leaderboard)
    )];
    if query.active_only {
        let cutoff = (chrono::Utc::now() - chrono::Duration::days(30))
            .format("%Y-%m-%dT%H:%M:%SZ")
            .to_string();
        filters.push(format!("updateTime=ge=\"{cutoff}\""));
    } else {
        if let Some(after) = query
            .updated_after
            .as_deref()
            .filter(|value| !value.is_empty())
        {
            filters.push(format!("updateTime=ge=\"{}\"", escape_filter_value(after)));
        }
        if let Some(before) = query
            .updated_before
            .as_deref()
            .filter(|value| !value.is_empty())
        {
            filters.push(format!("updateTime=le=\"{}\"", escape_filter_value(before)));
        }
    }
    if player == PlayerFilter::Applied && !query.player.trim().is_empty() {
        let name = escape_filter_value(query.player.trim());
        filters.push(if query.include_former_names {
            // `*` is the API's wildcard, and it goes inside the quotes. The
            // user's own `*` is dropped, so it cannot widen the search further.
            let part = name.replace('*', "");
            format!("(player.login==\"*{part}*\",player.names.name==\"*{part}*\")")
        } else {
            format!("player.login==\"{name}\"")
        });
    }
    filters
}

fn rating_filter(query: &RatingQuery, player: PlayerFilter) -> String {
    format!("({})", rating_filters(query, player).join(";"))
}

#[async_trait]
impl LeaderboardPort for LeaderboardClient {
    async fn list_rating_leaderboards(&self) -> Result<Vec<RatingLeaderboard>, String> {
        let token = self.token()?;
        let mut url = self.collection_url("leaderboard")?;
        url.query_pairs_mut()
            .append_pair("sort", "id")
            .append_pair("page[size]", "100");
        let doc = self.get_json(url, &token).await?;
        Ok(parse_rating_leaderboards(&doc))
    }

    async fn list_leagues(&self) -> Result<Vec<League>, String> {
        let token = self.token()?;
        let mut url = self.collection_url("league")?;
        url.query_pairs_mut()
            .append_pair("filter", "enabled==true")
            .append_pair("sort", "technicalName")
            .append_pair("page[size]", "100");
        let doc = self.get_json(url, &token).await?;
        Ok(parse_leagues(&doc))
    }

    async fn list_ratings(&self, query: &RatingQuery) -> Result<RatingPage, String> {
        let token = self.token()?;
        let mut url = self.collection_url("leaderboardRating")?;
        url.query_pairs_mut()
            .append_pair("filter", &rating_filter(query, PlayerFilter::Applied))
            .append_pair("sort", "-rating")
            .append_pair(
                "include",
                "player,player.avatarAssignments.avatar,leaderboard",
            )
            .append_pair("page[number]", &query.page.max(1).to_string())
            .append_pair("page[size]", &query.page_size.clamp(25, 1_000).to_string())
            .append_pair("page[totals]", "yes");
        let doc = self.get_json(url, &token).await?;
        let mut page = parse_rating_page(&doc, query);
        self.rank_searched_players(&mut page, &doc, query, &token)
            .await;
        Ok(page)
    }

    /// Every board these players appear on.
    ///
    /// The API answers this endpoint one page of a hundred rows at a time
    /// whatever `page[size]` asks for, and a page of a hundred players sits on
    /// five or six boards between them, so this is a handful of requests run
    /// together rather than one. They are asked for concurrently and folded
    /// into one answer; a request that fails takes only its own rows with it,
    /// because a missing column is a blank cell and not an error.
    async fn list_player_ratings(&self, player_ids: &[i32]) -> Result<Vec<PlayerRatings>, String> {
        if player_ids.is_empty() {
            return Ok(Vec::new());
        }
        let token = self.token()?;
        let ids = player_ids
            .iter()
            .map(i32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let filter = format!("player.id=in=({ids})");

        let first = self.player_ratings_page(&filter, 1, &token).await?;
        let mut rows = first.rows;
        // `total_pages` is the API's own count for the filter, so this asks
        // for exactly the pages that exist rather than paging until a short
        // one turns up: a short page is not the end of the results here.
        let mut pages = Vec::new();
        for page in 2..=first.total_pages.min(MAX_CROSS_RATING_PAGES) {
            pages.push(self.player_ratings_page(&filter, page, &token));
        }
        // A page that failed takes only its own rows with it: the columns
        // beside the ranked one are worth less than the page they would take
        // down with them.
        for answer in futures_util::future::join_all(pages)
            .await
            .into_iter()
            .flatten()
        {
            rows.extend(answer.rows);
        }

        let mut by_player: HashMap<i32, Vec<BoardRating>> = HashMap::new();
        for (player_id, rating) in rows {
            by_player.entry(player_id).or_default().push(rating);
        }
        Ok(by_player
            .into_iter()
            .map(|(player_id, mut ratings)| {
                // A stable order, so the same page redrawn twice puts the same
                // number in the same column.
                ratings.sort_by(|left, right| left.leaderboard.cmp(&right.leaderboard));
                PlayerRatings { player_id, ratings }
            })
            .collect())
    }

    async fn list_seasons(&self, league_id: i32) -> Result<Vec<LeagueSeason>, String> {
        let token = self.token()?;
        let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
        let mut url = self.collection_url("leagueSeason")?;
        url.query_pairs_mut()
            .append_pair(
                "filter",
                &format!("(league.id=={league_id};startDate=le=\"{now}\")"),
            )
            .append_pair("sort", "-startDate")
            .append_pair("include", "league,leaderboard")
            .append_pair("page[size]", "100");
        let doc = self.get_json(url, &token).await?;
        Ok(parse_seasons(&doc))
    }

    async fn list_season_leaderboard(&self, season_id: i32) -> Result<SeasonLeaderboard, String> {
        let token = self.token()?;
        let (tiers, scores) = tokio::join!(
            self.season_tiers(season_id, &token),
            self.season_scores(season_id, &token),
        );
        let tiers = tiers?;
        let raw = scores?;
        let player_ids: Vec<i32> = raw.iter().map(|entry| entry.player_id).collect();
        let players = self.resolve_players(&player_ids, &token).await?;
        Ok(SeasonLeaderboard {
            entries: build_season_entries(raw, &players),
            tiers,
        })
    }

    async fn load_rating_distribution(
        &self,
        query: &RatingDistributionQuery,
        own_player_id: Option<i32>,
    ) -> Result<RatingDistribution, String> {
        let token = self.token()?;
        let cutoff = query.active_only.then(|| {
            (chrono::Utc::now() - chrono::Duration::days(30))
                .format("%Y-%m-%dT%H:%M:%SZ")
                .to_string()
        });
        // Counts and rank use the same activity window.
        let population = distribution_population(&query.leaderboard, cutoff.as_deref());
        let population = population.as_str();

        let total = self.distribution_count(population, None, &token).await?;
        if total <= 0 {
            return Ok(RatingDistribution {
                leaderboard: query.leaderboard.clone(),
                active_only: query.active_only,
                total_players: 0,
                buckets: build_distribution_buckets(
                    0,
                    &RATING_DISTRIBUTION_THRESHOLDS
                        .iter()
                        .map(|&t| (t, 0))
                        .collect::<Vec<_>>(),
                ),
                own_player_id,
                own_rating: None,
                own_rank: None,
            });
        }

        let cumulative: Vec<(i32, i32)> = stream::iter(RATING_DISTRIBUTION_THRESHOLDS)
            .map(|threshold| {
                let token = token.as_str();
                async move {
                    let clause = distribution_threshold(threshold);
                    let count = self
                        .distribution_count(population, Some(&clause), token)
                        .await?;
                    Ok::<(i32, i32), String>((threshold, count))
                }
            })
            .buffer_unordered(PAGE_CONCURRENCY)
            .try_collect()
            .await?;

        let buckets = build_distribution_buckets(total, &cumulative);

        let (own_player_id, own_rating, own_rank) = if let Some(player_id) = own_player_id {
            match self
                .own_board_rating(&query.leaderboard, player_id, &token)
                .await
            {
                Ok(Some(standing)) => {
                    let rank = if standing.in_group(cutoff.as_deref()) {
                        let clause = format!("rating=gt={}", standing.rating);
                        self.distribution_count(population, Some(&clause), &token)
                            .await
                            .ok()
                            .map(|above| above.saturating_add(1).clamp(1, total))
                    } else {
                        None
                    };
                    (Some(player_id), Some(standing.rating.round() as i32), rank)
                }
                Ok(None) => (Some(player_id), None, None),
                Err(_) => (None, None, None),
            }
        } else {
            (None, None, None)
        };

        Ok(RatingDistribution {
            leaderboard: query.leaderboard.clone(),
            active_only: query.active_only,
            total_players: total,
            buckets,
            own_player_id,
            own_rating,
            own_rank,
        })
    }

    async fn cached_catalog(&self) -> Option<(u32, (Vec<RatingLeaderboard>, Vec<League>))> {
        super::response_cache::read(CACHE_KIND, CATALOG_KEY.into(), &self.config.api_base)
            .await
            .map(|cached| (cached.timestamp(), cached.value))
    }

    async fn store_catalog(&self, boards: &[RatingLeaderboard], leagues: &[League]) {
        let value = (boards.to_vec(), leagues.to_vec());
        super::response_cache::write(
            CACHE_KIND,
            CATALOG_KEY.into(),
            &self.config.api_base,
            value,
            CACHE_LIMIT,
        );
    }

    async fn cached_ratings(&self, query: &RatingQuery) -> Option<(u32, RatingPage)> {
        let key = ratings_cache_key(query)?;
        super::response_cache::read(CACHE_KIND, key, &self.config.api_base)
            .await
            .map(|cached| (cached.timestamp(), cached.value))
    }

    async fn store_ratings(&self, query: &RatingQuery, page: &RatingPage) {
        let Some(key) = ratings_cache_key(query) else {
            return;
        };
        super::response_cache::write(
            CACHE_KIND,
            key,
            &self.config.api_base,
            page.clone(),
            CACHE_LIMIT,
        );
    }

    async fn cached_distribution(
        &self,
        query: &RatingDistributionQuery,
    ) -> Option<(u32, RatingDistribution)> {
        let key = distribution_cache_key(query);
        super::response_cache::read(CACHE_KIND, key, &self.config.api_base)
            .await
            .map(|cached| (cached.timestamp(), cached.value))
    }

    async fn store_distribution(
        &self,
        query: &RatingDistributionQuery,
        distribution: &RatingDistribution,
    ) {
        super::response_cache::write(
            CACHE_KIND,
            distribution_cache_key(query),
            &self.config.api_base,
            distribution.without_own_player(),
            CACHE_LIMIT,
        );
    }

    async fn cached_seasons(&self, league_id: i32) -> Option<Vec<LeagueSeason>> {
        super::response_cache::read(
            CACHE_KIND,
            seasons_cache_key(league_id),
            &self.config.api_base,
        )
        .await
        .map(|cached| cached.value)
    }

    async fn store_seasons(&self, league_id: i32, seasons: &[LeagueSeason]) {
        super::response_cache::write(
            CACHE_KIND,
            seasons_cache_key(league_id),
            &self.config.api_base,
            seasons.to_vec(),
            CACHE_LIMIT,
        );
    }

    async fn cached_season_leaderboard(&self, season_id: i32) -> Option<(u32, SeasonLeaderboard)> {
        super::response_cache::read(
            CACHE_KIND,
            season_board_cache_key(season_id),
            &self.config.api_base,
        )
        .await
        .map(|cached| (cached.timestamp(), cached.value))
    }

    async fn store_season_leaderboard(&self, season_id: i32, leaderboard: &SeasonLeaderboard) {
        super::response_cache::write(
            CACHE_KIND,
            season_board_cache_key(season_id),
            &self.config.api_base,
            leaderboard.clone(),
            CACHE_LIMIT,
        );
    }
}

struct BoardStanding {
    rating: f64,
    updated: Option<chrono::DateTime<chrono::FixedOffset>>,
}

impl BoardStanding {
    fn parse(row: &JsonApiResource) -> Option<Self> {
        Some(Self {
            rating: f64_attr(row, "rating")?,
            updated: string_attr(row, "updateTime")
                .and_then(|time| chrono::DateTime::parse_from_rfc3339(time).ok()),
        })
    }

    fn in_group(&self, cutoff: Option<&str>) -> bool {
        cutoff.is_none_or(|at| {
            self.updated
                .zip(chrono::DateTime::parse_from_rfc3339(at).ok())
                .is_some_and(|(updated, start)| updated >= start)
        })
    }
}

fn distribution_population(board: &str, cutoff: Option<&str>) -> String {
    let mut population = format!(
        "leaderboard.technicalName==\"{}\"",
        escape_filter_value(board)
    );
    if let Some(at) = cutoff {
        population.push_str(&format!(";updateTime=ge=\"{at}\""));
    }
    population
}

// The leaderboard displays ratings rounded to the nearest integer. Negative
// half points round away from zero, so -0.5 still belongs below zero.
fn distribution_threshold(threshold: i32) -> String {
    let comparison = if threshold == 0 { "gt" } else { "ge" };
    format!("rating={comparison}={}", f64::from(threshold) - 0.5)
}

fn distribution_cache_key(query: &RatingDistributionQuery) -> String {
    format!(
        "distribution-v2 {} active {}",
        query.leaderboard, query.active_only
    )
}

/// Stored boards: the board list, browsed rating pages, distributions, league
/// seasons, season leaderboards, and cached player rating journals.
const CACHE_KIND: &str = "leaderboard";
const CATALOG_KEY: &str = "catalog";
const CACHE_LIMIT: usize = 96;

fn seasons_cache_key(league_id: i32) -> String {
    format!("seasons {league_id}")
}

fn season_board_cache_key(season_id: i32) -> String {
    format!("season-board {season_id}")
}

/// The key a browsed page is stored under, or `None` for a player search
/// or a date range: those are one person's question, not a page to keep.
fn ratings_cache_key(query: &RatingQuery) -> Option<String> {
    let browsing = query.player.trim().is_empty()
        && query.updated_after.is_none()
        && query.updated_before.is_none();
    browsing.then(|| {
        format!(
            "ratings {} page {} of {} active {}",
            query.leaderboard,
            query.page.max(1),
            query.page_size.clamp(25, 1_000),
            query.active_only
        )
    })
}

fn string_attr<'a>(resource: &'a JsonApiResource, name: &str) -> Option<&'a str> {
    resource.attributes.get(name).and_then(Value::as_str)
}

fn i32_attr(resource: &JsonApiResource, name: &str) -> Option<i32> {
    resource
        .attributes
        .get(name)
        .and_then(Value::as_i64)
        .and_then(|value| i32::try_from(value).ok())
}

fn f64_attr(resource: &JsonApiResource, name: &str) -> Option<f64> {
    resource.attributes.get(name).and_then(Value::as_f64)
}

fn bool_attr(resource: &JsonApiResource, name: &str) -> Option<bool> {
    resource.attributes.get(name).and_then(Value::as_bool)
}

fn avatar_info(
    resource: Option<&JsonApiResource>,
    index: &ResourceIndex<'_>,
) -> (Option<String>, Option<String>) {
    let Some(resource) = resource else {
        return (None, None);
    };
    let assignment = rel_targets(&resource.relationships, "avatarAssignments")
        .into_iter()
        .filter_map(|key| index.get(&key).copied())
        .find(|assignment| bool_attr(assignment, "selected").unwrap_or(false));
    let avatar = assignment
        .and_then(|assignment| rel_target(&assignment.relationships, "avatar"))
        .and_then(|key| index.get(&key).copied());
    let url = avatar
        .and_then(|avatar| string_attr(avatar, "url"))
        .filter(|url| !url.trim().is_empty())
        .map(str::to_string)
        .or_else(|| {
            resource
                .attributes
                .get("avatarUrl")
                .and_then(Value::as_str)
                .filter(|url| !url.trim().is_empty())
                .map(str::to_string)
        });
    let tooltip = avatar
        .and_then(|avatar| string_attr(avatar, "tooltip"))
        .filter(|tooltip| !tooltip.trim().is_empty())
        .map(str::to_string);
    (url, tooltip)
}

/// Put a list of boards in the order the client presents them.
///
/// The API sorts leaderboards by id and leagues by technical name, neither of
/// which is an order a reader recognises. Everything this client can name goes
/// first, solo before team, and the rest keep the order the server sent, which
/// is the only one they have.
fn sort_by_display_order<T>(items: &mut [T], technical_name: impl Fn(&T) -> &str) {
    items.sort_by_key(|item| leaderboard_display_rank(technical_name(item)).unwrap_or(usize::MAX));
}

fn parse_rating_leaderboards(doc: &JsonApiDoc) -> Vec<RatingLeaderboard> {
    let mut boards: Vec<RatingLeaderboard> = doc
        .data
        .iter()
        .filter_map(|resource| {
            let id = resource.id.parse().ok()?;
            let technical_name = string_attr(resource, "technicalName")?.to_string();
            // A queue nobody can play is not a leaderboard anybody can climb.
            if is_retired_leaderboard(&technical_name) {
                return None;
            }
            Some(RatingLeaderboard {
                id,
                technical_name,
                // A `descriptionKey` is a translation lookup, not prose. The
                // Java client resolves it through its localization bundle;
                // displaying its last segment here produced "Description".
                description: string_attr(resource, "description")
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect();
    sort_by_display_order(&mut boards, |board| board.technical_name.as_str());
    boards
}

fn parse_leagues(doc: &JsonApiDoc) -> Vec<League> {
    let mut leagues: Vec<League> = doc
        .data
        .iter()
        .filter_map(|resource| {
            let id = resource.id.parse().ok()?;
            let technical_name = string_attr(resource, "technicalName")?.to_string();
            if is_retired_leaderboard(&technical_name) {
                return None;
            }
            Some(League {
                id,
                technical_name,
                description: string_attr(resource, "description")
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect();
    sort_by_display_order(&mut leagues, |league| league.technical_name.as_str());
    leagues
}

fn parse_seasons(doc: &JsonApiDoc) -> Vec<LeagueSeason> {
    let now = chrono::Utc::now();
    doc.data
        .iter()
        .filter_map(|resource| {
            let id = resource.id.parse().ok()?;
            let league_id = rel_target(&resource.relationships, "league")?
                .1
                .parse()
                .ok()?;
            let leaderboard_id = rel_target(&resource.relationships, "leaderboard")?
                .1
                .parse()
                .ok()?;
            let season_number = i32_attr(resource, "seasonNumber").unwrap_or_default();
            let start_date = string_attr(resource, "startDate")
                .unwrap_or_default()
                .to_string();
            let end_date = string_attr(resource, "endDate")
                .unwrap_or_default()
                .to_string();
            let active = chrono::DateTime::parse_from_rfc3339(&start_date)
                .ok()
                .zip(chrono::DateTime::parse_from_rfc3339(&end_date).ok())
                .is_some_and(|(start, end)| now >= start && now <= end);
            Some(LeagueSeason {
                id,
                league_id,
                leaderboard_id,
                season_number,
                start_date,
                end_date,
                placement_games: i32_attr(resource, "placementGames").unwrap_or_default(),
                placement_games_returning_player: i32_attr(
                    resource,
                    "placementGamesReturningPlayer",
                )
                .unwrap_or_default(),
                active,
            })
        })
        .collect()
}

fn parse_rating_stats(resource: &JsonApiResource) -> RatingStats {
    RatingStats {
        rating: f64_attr(resource, "rating").map(|value| value.round() as i32),
        mean: f64_attr(resource, "mean"),
        deviation: f64_attr(resource, "deviation"),
        games_played: i32_attr(resource, "totalGames").unwrap_or_default(),
        won_games: i32_attr(resource, "wonGames"),
        update_time: string_attr(resource, "updateTime").map(str::to_string),
    }
}

/// The rows of one cross-board page, and how many pages the filter has.
struct CrossRatingPage {
    total_pages: i32,
    rows: Vec<(i32, BoardRating)>,
}

/// A cap on how far the cross-board fetch will page.
///
/// A hundred players on six boards is six pages. Ten is room for a page of
/// players who are each on more boards than FAF currently has, and a ceiling
/// on what one page turn can cost if the filter ever matches more than it
/// should.
const MAX_CROSS_RATING_PAGES: i32 = 10;

/// `(player id, rating)` for every row in a cross-board page.
///
/// Rows whose board or player cannot be resolved are dropped: the board's
/// technical name is what the column is keyed on, and a rating belonging to
/// nobody has no cell to sit in.
fn parse_cross_ratings(doc: &JsonApiDoc) -> Vec<(i32, BoardRating)> {
    let index = resource_index(&doc.included);
    let mut rows = Vec::with_capacity(doc.data.len());
    for resource in &doc.data {
        let Some(player_id) = rel_target(&resource.relationships, "player")
            .and_then(|(_, id)| id.parse::<i32>().ok())
        else {
            continue;
        };
        let Some(leaderboard) = rel_target(&resource.relationships, "leaderboard")
            .and_then(|key| index.get(&key).copied())
            .and_then(|board| string_attr(board, "technicalName"))
            .map(str::to_string)
        else {
            continue;
        };
        let stats = parse_rating_stats(resource);
        let Some(rating) = stats.rating else {
            continue;
        };
        rows.push((
            player_id,
            BoardRating {
                leaderboard,
                rating,
                games_played: stats.games_played,
            },
        ));
    }
    rows
}

fn parse_rating_page(doc: &JsonApiDoc, query: &RatingQuery) -> RatingPage {
    let index = resource_index(&doc.included);
    let page = meta_i32(&doc.meta, "number").unwrap_or(query.page.max(1));
    let page_size = meta_i32(&doc.meta, "limit").unwrap_or(query.page_size);
    let mut entries = Vec::with_capacity(doc.data.len());
    for (offset, resource) in doc.data.iter().enumerate() {
        let player_key = rel_target(&resource.relationships, "player");
        let player = player_key.as_ref().and_then(|key| index.get(key).copied());
        let player_id = player_key
            .as_ref()
            .and_then(|(_, id)| id.parse().ok())
            .unwrap_or_default();
        let stats = parse_rating_stats(resource);
        let (avatar_url, avatar_tooltip) = avatar_info(player, &index);
        entries.push(LeaderboardEntry {
            player_id,
            rank: (page - 1) * page_size + offset as i32 + 1,
            // Empty when the API left the player out; the UI says so in the
            // reader's language.
            player_name: player
                .and_then(|value| string_attr(value, "login"))
                .unwrap_or_default()
                .to_string(),
            avatar_url,
            avatar_tooltip,
            score: None,
            rating: stats.rating,
            mean: stats.mean,
            deviation: stats.deviation,
            games_played: stats.games_played,
            won_games: stats.won_games,
            update_time: stats.update_time,
            division: None,
            subdivision: None,
            division_order: None,
            highest_score: None,
            division_image_url: None,
            division_medium_image_url: None,
            returning_player: None,
        });
    }
    let total_pages = meta_i32(&doc.meta, "totalPages").unwrap_or(1).max(1);
    let total_results = total_records(doc);
    RatingPage {
        entries,
        page,
        page_size,
        total_pages,
        total_results,
    }
}

/// How many rows the whole query matched, whichever name the API gave it.
fn total_records(doc: &JsonApiDoc) -> Option<i32> {
    ["totalRecords", "totalResults", "totalElements"]
        .into_iter()
        .find_map(|key| meta_i32(&doc.meta, key))
}

fn meta_i32(meta: &Value, key: &str) -> Option<i32> {
    meta.get("page")?
        .get(key)?
        .as_i64()
        .and_then(|value| i32::try_from(value).ok())
}

fn resolve_tier(resource: &JsonApiResource, index: &ResourceIndex<'_>) -> Option<LeaderboardTier> {
    let division =
        rel_target(&resource.relationships, "leagueSeasonDivision").and_then(|key| index.get(&key));
    // Identifiers, not labels: the UI names a division from its catalogue,
    // and an empty one (the API left the division out) as well.
    let division_name = division
        .and_then(|value| string_attr(value, "nameKey"))
        .map(division_key)
        .unwrap_or_default();
    let subdivision = string_attr(resource, "nameKey")
        .map(subdivision_key)
        .unwrap_or_default();
    let division_index = division
        .and_then(|value| i32_attr(value, "divisionIndex"))
        .unwrap_or_default();
    let subdivision_index = i32_attr(resource, "subdivisionIndex").unwrap_or_default();
    Some(LeaderboardTier {
        division: division_name,
        subdivision,
        division_order: division_index * 1_000 + subdivision_index,
        highest_score: i32_attr(resource, "highestScore").unwrap_or_default(),
        // Keep the full image for the season-position card. Compact table
        // treatments explicitly use `mediumImageUrl` and should not upscale
        // the small badge returned by the API.
        image_url: string_attr(resource, "imageUrl")
            .or_else(|| string_attr(resource, "mediumImageUrl"))
            .or_else(|| string_attr(resource, "smallImageUrl"))
            .map(str::to_string),
        medium_image_url: string_attr(resource, "mediumImageUrl")
            .or_else(|| string_attr(resource, "imageUrl"))
            .or_else(|| string_attr(resource, "smallImageUrl"))
            .map(str::to_string),
    })
}

fn parse_tiers(doc: &JsonApiDoc) -> Vec<LeaderboardTier> {
    let index = resource_index(&doc.included);
    let mut tiers: Vec<_> = doc
        .data
        .iter()
        .filter_map(|resource| resolve_tier(resource, &index))
        .collect();
    tiers.sort_by_key(|tier| tier.division_order);
    tiers
}

#[derive(Debug)]
struct RawSeasonEntry {
    player_id: i32,
    score: i32,
    games_played: i32,
    returning_player: bool,
    tier: Option<LeaderboardTier>,
}

fn parse_raw_season_entries(doc: &JsonApiDoc) -> Vec<RawSeasonEntry> {
    let index = resource_index(&doc.included);
    doc.data
        .iter()
        .map(|resource| {
            let tier = rel_target(&resource.relationships, "leagueSeasonDivisionSubdivision")
                .and_then(|key| index.get(&key))
                .and_then(|subdivision| resolve_tier(subdivision, &index));
            RawSeasonEntry {
                player_id: i32_attr(resource, "loginId").unwrap_or_default(),
                score: i32_attr(resource, "score").unwrap_or_default(),
                games_played: i32_attr(resource, "gameCount").unwrap_or_default(),
                returning_player: bool_attr(resource, "returningPlayer").unwrap_or(false),
                tier,
            }
        })
        .collect()
}

fn build_season_entries(
    raw: Vec<RawSeasonEntry>,
    players: &HashMap<i32, ResolvedPlayer>,
) -> Vec<LeaderboardEntry> {
    let mut entries: Vec<_> = raw
        .into_iter()
        .map(|entry| LeaderboardEntry {
            player_id: entry.player_id,
            rank: 0,
            // Empty for a player the lookup did not return; the UI words it.
            player_name: players
                .get(&entry.player_id)
                .map(|player| player.name.clone())
                .unwrap_or_default(),
            avatar_url: players
                .get(&entry.player_id)
                .and_then(|player| player.avatar_url.clone()),
            avatar_tooltip: players
                .get(&entry.player_id)
                .and_then(|player| player.avatar_tooltip.clone()),
            score: Some(entry.score),
            rating: None,
            mean: None,
            deviation: None,
            games_played: entry.games_played,
            won_games: None,
            update_time: None,
            division: entry.tier.as_ref().map(|tier| tier.division.clone()),
            subdivision: entry.tier.as_ref().map(|tier| tier.subdivision.clone()),
            division_order: entry.tier.as_ref().map(|tier| tier.division_order),
            highest_score: entry.tier.as_ref().map(|tier| tier.highest_score),
            division_image_url: entry.tier.as_ref().and_then(|tier| tier.image_url.clone()),
            division_medium_image_url: entry
                .tier
                .as_ref()
                .and_then(|tier| tier.medium_image_url.clone()),
            returning_player: Some(entry.returning_player),
        })
        .collect();
    entries.sort_by(|left, right| {
        right
            .division_order
            .unwrap_or(-1)
            .cmp(&left.division_order.unwrap_or(-1))
            .then_with(|| {
                right
                    .score
                    .unwrap_or_default()
                    .cmp(&left.score.unwrap_or_default())
            })
    });
    for (index, entry) in entries.iter_mut().enumerate() {
        entry.rank = index as i32 + 1;
    }
    entries
}

fn escape_filter_value(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn unique_ids(ids: &[i32]) -> Vec<i32> {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    ids
}

fn csv_ids(ids: &[i32]) -> String {
    ids.iter().map(i32::to_string).collect::<Vec<_>>().join(",")
}

#[derive(Debug, Clone, Default)]
pub struct FakeLeaderboard;

fn fake_entry(player_id: i32, rank: i32, name: &str, rating: i32) -> LeaderboardEntry {
    LeaderboardEntry {
        player_id,
        rank,
        player_name: name.into(),
        avatar_url: None,
        avatar_tooltip: None,
        score: None,
        rating: Some(rating),
        mean: Some(rating as f64 + 500.0),
        deviation: Some(500.0),
        games_played: 180 - rank * 7,
        won_games: Some(95 - rank * 3),
        update_time: Some("2026-08-01T12:00:00Z".into()),
        division: None,
        subdivision: None,
        division_order: None,
        highest_score: None,
        division_image_url: None,
        division_medium_image_url: None,
        returning_player: None,
    }
}

#[async_trait]
impl LeaderboardPort for FakeLeaderboard {
    async fn list_rating_leaderboards(&self) -> Result<Vec<RatingLeaderboard>, String> {
        Ok(vec![
            RatingLeaderboard {
                id: 1,
                technical_name: "global".into(),
                description: "All ranked games".into(),
            },
            RatingLeaderboard {
                id: 2,
                technical_name: "ladder_1v1".into(),
                description: "Ranked one versus one".into(),
            },
            RatingLeaderboard {
                id: 3,
                technical_name: "tmm_2v2".into(),
                description: "Team matchmaker".into(),
            },
        ])
    }

    async fn list_leagues(&self) -> Result<Vec<League>, String> {
        Ok(vec![League {
            id: 1,
            technical_name: "1v1_league".into(),
            description: "Seasonal competitive ladder".into(),
        }])
    }

    async fn list_player_ratings(&self, player_ids: &[i32]) -> Result<Vec<PlayerRatings>, String> {
        Ok(player_ids
            .iter()
            .map(|player_id| PlayerRatings {
                player_id: *player_id,
                ratings: vec![
                    BoardRating {
                        leaderboard: "global".into(),
                        rating: 1_500 + player_id * 10,
                        games_played: 420,
                    },
                    BoardRating {
                        leaderboard: "ladder_1v1".into(),
                        rating: 1_400 + player_id * 10,
                        games_played: 98,
                    },
                ],
            })
            .collect())
    }

    async fn list_ratings(&self, query: &RatingQuery) -> Result<RatingPage, String> {
        let names = [
            "TestPlayer",
            "Jip",
            "Voodoo",
            "Techno",
            "Nomander",
            "Deribus",
        ];
        let entries = names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                fake_entry(
                    index as i32 + 1,
                    index as i32 + 1,
                    name,
                    2100 - index as i32 * 95,
                )
            })
            .collect();
        Ok(RatingPage {
            entries,
            page: query.page,
            page_size: query.page_size,
            total_pages: 1,
            total_results: Some(names.len() as i32),
        })
    }

    async fn list_seasons(&self, league_id: i32) -> Result<Vec<LeagueSeason>, String> {
        Ok(vec![LeagueSeason {
            id: 10,
            league_id,
            leaderboard_id: 2,
            season_number: 12,
            start_date: "2026-07-01T00:00:00Z".into(),
            end_date: "2026-09-30T23:59:59Z".into(),
            placement_games: 10,
            placement_games_returning_player: 5,
            active: true,
        }])
    }

    async fn list_season_leaderboard(&self, _season_id: i32) -> Result<SeasonLeaderboard, String> {
        let tiers = vec![
            LeaderboardTier {
                division: "silver".into(),
                subdivision: "III".into(),
                division_order: 2003,
                highest_score: 1000,
                image_url: None,
                medium_image_url: None,
            },
            LeaderboardTier {
                division: "gold".into(),
                subdivision: "I".into(),
                division_order: 3001,
                highest_score: 1600,
                image_url: None,
                medium_image_url: None,
            },
        ];
        let mut entries = vec![
            fake_entry(1, 1, "TestPlayer", 2050),
            fake_entry(2, 2, "Jip", 1920),
            fake_entry(3, 3, "Voodoo", 1810),
        ];
        for (index, entry) in entries.iter_mut().enumerate() {
            entry.score = Some(1500 - index as i32 * 170);
            let tier = if index == 2 { &tiers[0] } else { &tiers[1] };
            entry.division = Some(tier.division.clone());
            entry.subdivision = Some(tier.subdivision.clone());
            entry.division_order = Some(tier.division_order);
            entry.highest_score = Some(tier.highest_score);
            entry.returning_player = Some(false);
        }
        Ok(SeasonLeaderboard { entries, tiers })
    }

    async fn load_rating_distribution(
        &self,
        query: &RatingDistributionQuery,
        own_player_id: Option<i32>,
    ) -> Result<RatingDistribution, String> {
        let (center, sigma, scale) = match query.leaderboard.as_str() {
            "ladder_1v1" => (880.0_f64, 410.0_f64, 2400.0_f64),
            "tmm_2v2" => (1020.0_f64, 380.0_f64, 1900.0_f64),
            _ => (960.0_f64, 430.0_f64, 4800.0_f64),
        };
        let mult = if query.active_only { 1.0 } else { 2.4 };
        let mut buckets = Vec::with_capacity(RATING_DISTRIBUTION_THRESHOLDS.len() + 1);
        let mut total = 0_i32;
        let density = |mid: f64| -> i32 {
            let z = (mid - center) / sigma;
            let raw = (scale * mult * 0.095) * (-0.5 * z * z).exp();
            raw.round().max(0.0) as i32
        };

        let low = density(-120.0).max(12);
        total += low;
        buckets.push(faf_domain::state::RatingDistributionBucket {
            min_rating: None,
            max_rating: Some(RATING_DISTRIBUTION_THRESHOLDS[0]),
            count: low,
        });
        for window in RATING_DISTRIBUTION_THRESHOLDS.windows(2) {
            let lo = window[0];
            let hi = window[1];
            let count = density((lo + hi) as f64 * 0.5);
            total += count;
            buckets.push(faf_domain::state::RatingDistributionBucket {
                min_rating: Some(lo),
                max_rating: Some(hi),
                count,
            });
        }
        let high = density(2500.0).max(4);
        total += high;
        buckets.push(faf_domain::state::RatingDistributionBucket {
            min_rating: Some(*RATING_DISTRIBUTION_THRESHOLDS.last().expect("non-empty")),
            max_rating: None,
            count: high,
        });

        let own_rating = own_player_id.map(|id| match query.leaderboard.as_str() {
            "ladder_1v1" => 1400 + (id % 20) * 10,
            "tmm_2v2" => 1320 + (id % 20) * 10,
            _ => 1500 + (id % 20) * 10,
        });
        let own_rank = own_rating.map(|rating| {
            let above: i32 = buckets
                .iter()
                .filter(|b| b.min_rating.is_some_and(|lo| lo > rating))
                .map(|b| b.count)
                .sum();
            above.saturating_add(1).min(total.max(1))
        });

        Ok(RatingDistribution {
            leaderboard: query.leaderboard.clone(),
            active_only: query.active_only,
            total_players: total,
            buckets,
            own_player_id: own_rating.and(own_player_id),
            own_rating,
            own_rank,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_all_python_style_rating_statistics() {
        let doc: JsonApiDoc = serde_json::from_value(json!({
            "data": [{
                "type": "leaderboardRating",
                "id": "1",
                "attributes": {
                    "rating": 1600.9,
                    "mean": 2100.25,
                    "deviation": 499.35,
                    "totalGames": 90,
                    "wonGames": 54,
                    "updateTime": "2026-08-01T12:00:00Z"
                },
                "relationships": { "player": { "data": { "type": "player", "id": "501" } } }
            }],
            "included": [
                {
                    "type": "player", "id": "501",
                    "attributes": { "login": "Nomander" },
                    "relationships": {
                        "avatarAssignments": { "data": [{ "type": "avatarAssignment", "id": "9001" }] }
                    }
                },
                {
                    "type": "avatarAssignment", "id": "9001",
                    "attributes": { "selected": true },
                    "relationships": { "avatar": { "data": { "type": "avatar", "id": "7001" } } }
                },
                {
                    "type": "avatar", "id": "7001",
                    "attributes": {
                        "url": "https://content.example/avatar.png",
                        "tooltip": "FAF Champion"
                    }
                }
            ],
            "meta": { "page": { "number": 2, "limit": 100, "totalPages": 4, "totalRecords": 340 } }
        }))
        .unwrap();
        let query = RatingQuery {
            page: 2,
            ..RatingQuery::default()
        };
        let page = parse_rating_page(&doc, &query);
        assert_eq!(page.entries[0].rank, 101);
        assert_eq!(page.entries[0].player_id, 501);
        assert_eq!(
            page.entries[0].avatar_url.as_deref(),
            Some("https://content.example/avatar.png")
        );
        assert_eq!(
            page.entries[0].avatar_tooltip.as_deref(),
            Some("FAF Champion")
        );
        assert_eq!(page.entries[0].rating, Some(1601));
        assert_eq!(page.entries[0].mean, Some(2100.25));
        assert_eq!(page.entries[0].won_games, Some(54));
        assert_eq!(page.total_pages, 4);
        assert_eq!(page.total_results, Some(340));
    }

    #[test]
    fn localization_keys_are_not_presented_as_descriptions() {
        let doc: JsonApiDoc = serde_json::from_value(json!({
            "data": [{
                "type": "leaderboard", "id": "1",
                "attributes": {
                    "technicalName": "global",
                    "nameKey": "leaderboard.global.name",
                    "descriptionKey": "leaderboard.global.description"
                }
            }, {
                "type": "leaderboard", "id": "2",
                "attributes": {
                    "technicalName": "community_queue",
                    "nameKey": "Community Queue",
                    "description": "A directly supplied explanation."
                }
            }]
        }))
        .unwrap();

        let parsed = parse_rating_leaderboards(&doc);
        assert_eq!(parsed[0].description, "");
        assert_eq!(parsed[1].description, "A directly supplied explanation.");
    }

    #[test]
    fn leagues_are_listed_by_technical_name_in_the_queues_order() {
        let doc: JsonApiDoc = serde_json::from_value(json!({
            "data": [
                {
                    "type": "league", "id": "1",
                    "attributes": {
                        "technicalName": "1v1_league",
                        "nameKey": "leaderboard.1v1_league.name"
                    }
                },
                {
                    "type": "league", "id": "2",
                    "attributes": {
                        "technicalName": "2v2_league",
                        "nameKey": "leaderboard.2v2_league.name"
                    }
                },
                {
                    "type": "league", "id": "3",
                    "attributes": {
                        "technicalName": "4v4_full_share_league",
                        "nameKey": "leaderboard.4v4_full_share_league.name"
                    }
                },
                {
                    "type": "league", "id": "4",
                    "attributes": {
                        "technicalName": "4v4_share_until_death_league",
                        "nameKey": "leaderboard.4v4_share_until_death_league.name"
                    }
                }
            ]
        }))
        .unwrap();

        let parsed = parse_leagues(&doc);
        // The names are the UI's to write; what arrives is the identifier.
        let names: Vec<_> = parsed
            .iter()
            .map(|league| league.technical_name.as_str())
            .collect();
        assert_eq!(
            names,
            ["1v1_league", "2v2_league", "4v4_full_share_league"],
            "the no-share league is a season nobody can enter, so it is not listed"
        );
    }

    #[test]
    fn parses_season_metadata_and_tiers() {
        let seasons: JsonApiDoc = serde_json::from_value(json!({
            "data": [{
                "type": "leagueSeason", "id": "7",
                "attributes": { "seasonNumber": 3, "startDate": "2020-01-01T00:00:00Z", "endDate": "2030-01-01T00:00:00Z", "placementGames": 10, "placementGamesReturningPlayer": 5 },
                "relationships": {
                    "league": { "data": { "type": "league", "id": "2" } },
                    "leaderboard": { "data": { "type": "leagueLeaderboard", "id": "9" } }
                }
            }]
        })).unwrap();
        let parsed = parse_seasons(&seasons);
        assert_eq!(parsed[0].season_number, 3);
        assert_eq!(parsed[0].leaderboard_id, 9);

        let tiers: JsonApiDoc = serde_json::from_value(json!({
            "data": [{
                "type": "leagueSeasonDivisionSubdivision", "id": "5",
                "attributes": { "nameKey": "III", "subdivisionIndex": 3, "highestScore": 1200, "imageUrl": "https://example.invalid/bronze-full.png", "mediumImageUrl": "https://example.invalid/bronze-medium.png", "smallImageUrl": "https://example.invalid/bronze.png" },
                "relationships": { "leagueSeasonDivision": { "data": { "type": "leagueSeasonDivision", "id": "4" } } }
            }],
            "included": [{ "type": "leagueSeasonDivision", "id": "4", "attributes": { "nameKey": "Bronze", "divisionIndex": 1 } }]
        })).unwrap();
        let parsed = parse_tiers(&tiers);
        // Name keys as the API sent them, for the UI to name.
        assert_eq!(parsed[0].division, "bronze");
        assert_eq!(parsed[0].subdivision, "III");
        assert_eq!(parsed[0].division_order, 1003);
        assert_eq!(parsed[0].highest_score, 1200);
        assert_eq!(
            parsed[0].image_url.as_deref(),
            Some("https://example.invalid/bronze-full.png")
        );
        assert_eq!(
            parsed[0].medium_image_url.as_deref(),
            Some("https://example.invalid/bronze-medium.png")
        );
    }

    #[test]
    fn season_rank_respects_division_before_score() {
        let raw = vec![
            RawSeasonEntry {
                player_id: 1,
                score: 1500,
                games_played: 10,
                returning_player: false,
                tier: Some(LeaderboardTier {
                    division: "silver".into(),
                    subdivision: "I".into(),
                    division_order: 2001,
                    highest_score: 1600,
                    image_url: None,
                    medium_image_url: None,
                }),
            },
            RawSeasonEntry {
                player_id: 2,
                score: 900,
                games_played: 10,
                returning_player: false,
                tier: Some(LeaderboardTier {
                    division: "gold".into(),
                    subdivision: "III".into(),
                    division_order: 3003,
                    highest_score: 1000,
                    image_url: None,
                    medium_image_url: None,
                }),
            },
        ];
        let players = HashMap::from([
            (
                1,
                ResolvedPlayer {
                    name: "Silver".into(),
                    avatar_url: None,
                    avatar_tooltip: None,
                },
            ),
            (
                2,
                ResolvedPlayer {
                    name: "Gold".into(),
                    avatar_url: Some("https://content.example/gold.png".into()),
                    avatar_tooltip: Some("Gold Champion".into()),
                },
            ),
        ]);
        let entries = build_season_entries(raw, &players);
        assert_eq!(entries[0].player_name, "Gold");
        assert_eq!(
            entries[0].avatar_url.as_deref(),
            Some("https://content.example/gold.png")
        );
        assert_eq!(entries[0].avatar_tooltip.as_deref(), Some("Gold Champion"));
        assert_eq!(entries[0].rank, 1);
        assert_eq!(entries[0].division.as_deref(), Some("gold"));
        assert_eq!(entries[0].subdivision.as_deref(), Some("III"));
    }

    #[test]
    fn filter_values_are_escaped() {
        assert_eq!(escape_filter_value("a\\\"b"), "a\\\\\\\"b");
    }

    #[test]
    fn a_searched_player_is_ranked_against_the_board_and_not_the_result() {
        let query = RatingQuery {
            leaderboard: "ladder_1v1".into(),
            player: "TheWarRaven".into(),
            active_only: false,
            ..RatingQuery::default()
        };

        let listed = rating_filter(&query, PlayerFilter::Applied);
        assert!(listed.contains("leaderboard.technicalName==\"ladder_1v1\""));
        assert!(listed.contains("player.login==\"TheWarRaven\""));

        // The count behind the rank keeps the board and drops the name. One
        // row came back, and numbering it by position said "1" about a player
        // who is nowhere near the top.
        let counted = rating_filter(&query, PlayerFilter::Dropped);
        assert!(counted.contains("leaderboard.technicalName==\"ladder_1v1\""));
        assert!(!counted.contains("player.login"));
    }

    #[test]
    fn former_names_widen_the_player_search_to_a_part_of_any_name() {
        let former = rating_filter(
            &RatingQuery {
                player: "farms*".into(),
                include_former_names: true,
                ..RatingQuery::default()
            },
            PlayerFilter::Applied,
        );
        assert!(
            former.contains(r#"(player.login=="*farms*",player.names.name=="*farms*")"#),
            "{former}"
        );
    }

    #[test]
    fn the_chosen_window_of_activity_survives_into_that_count() {
        let query = RatingQuery {
            player: "Nomander".into(),
            active_only: true,
            ..RatingQuery::default()
        };
        let counted = rating_filter(&query, PlayerFilter::Dropped);
        assert!(counted.contains("updateTime=ge="));
        assert!(!counted.contains("player.login"));

        let all_time = RatingQuery {
            active_only: false,
            updated_after: Some("2026-01-01T00:00:00Z".into()),
            ..query
        };
        let counted = rating_filter(&all_time, PlayerFilter::Dropped);
        assert!(counted.contains("updateTime=ge=\"2026-01-01T00:00:00Z\""));
    }

    #[test]
    fn totals_are_read_under_whichever_name_the_api_used() {
        let doc: JsonApiDoc = serde_json::from_value(json!({
            "data": [],
            "meta": { "page": { "totalElements": 12 } }
        }))
        .unwrap();
        assert_eq!(total_records(&doc), Some(12));
    }

    #[test]
    fn inactive_rating_is_visible_but_only_ranked_in_eligible_groups() {
        let doc: JsonApiDoc = serde_json::from_value(json!({
            "data": [
                {"type":"leaderboardRating","id":"1","attributes":{
                    "rating":1234.75,"updateTime":"2026-01-01T01:00:00+01:00"
                }},
                {"type":"leaderboardRating","id":"2","attributes":{"rating":0.0}}
            ]
        }))
        .unwrap();
        let standing = BoardStanding::parse(&doc.data[0]).unwrap();
        assert_eq!(standing.rating, 1234.75);
        assert!(standing.in_group(None));
        assert!(standing.in_group(Some("2026-01-01T00:00:00Z")));
        assert!(!standing.in_group(Some("2026-01-01T00:00:01Z")));
        let undated = BoardStanding::parse(&doc.data[1]).unwrap();
        assert!(undated.in_group(None));
        assert!(!undated.in_group(Some("2026-01-01T00:00:00Z")));
    }

    #[test]
    fn distribution_uses_the_selected_population_and_displayed_rating() {
        let board = r#"leaderboard.technicalName=="global""#;
        assert_eq!(distribution_population("global", None), board);
        assert_eq!(
            distribution_population("global", Some("2026-01-01T00:00:00Z")),
            format!(r#"{board};updateTime=ge="2026-01-01T00:00:00Z""#)
        );
        assert_eq!(distribution_threshold(0), "rating=gt=-0.5");
        assert_eq!(distribution_threshold(100), "rating=ge=99.5");
        assert_eq!(distribution_threshold(2400), "rating=ge=2399.5");
    }

    #[tokio::test]
    async fn fake_rating_distribution_matches_population_and_own_rank() {
        let fake = FakeLeaderboard;
        let query = RatingDistributionQuery {
            leaderboard: "global".into(),
            active_only: true,
        };
        let dist = fake
            .load_rating_distribution(&query, Some(42))
            .await
            .expect("fake distribution");
        let sum: i32 = dist.buckets.iter().map(|b| b.count).sum();
        assert_eq!(sum, dist.total_players);
        assert!(dist.total_players > 100);
        assert_eq!(dist.own_player_id, Some(42));
        assert!(dist.own_rating.is_some());
        assert!(dist
            .own_rank
            .is_some_and(|r| r >= 1 && r <= dist.total_players));
        assert!(dist.estimated_median_rating().is_some());
    }
}
