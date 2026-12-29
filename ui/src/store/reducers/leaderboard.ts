import type { LeaderboardEvent, LeaderboardState } from "../../ipc/bindings";

export function reduceLeaderboard(
  state: LeaderboardState,
  event: LeaderboardEvent,
): LeaderboardState {
  switch (event.type) {
    case "modeChanged":
      return { ...state, mode: event.payload.mode };
    case "catalogLoading":
      return { ...state, catalogCachedAt: null, catalogStatus: { type: "loading" } };
    case "catalogLoaded":
      return {
        ...state,
        ratingLeaderboards: event.payload.ratingLeaderboards,
        leagues: event.payload.leagues,
        catalogCachedAt: event.payload.cachedAt ?? null,
        catalogStatus: { type: "ready" },
      };
    case "catalogLoadFailed":
      return {
        ...state,
        catalogCachedAt: null,
        catalogStatus: { type: "failed", payload: { reason: event.payload.reason } },
      };
    case "ratingsLoading":
      return {
        ...state,
        ratingQuery: event.payload.query,
        ratingsCachedAt: null,
        ratingsStatus: { type: "loading" },
        // The page being replaced took its other boards with it.
        crossRatings: [],
      };
    case "ratingsLoaded":
      return {
        ...state,
        ratingQuery: event.payload.query,
        ratingPage: event.payload.page,
        ratingsCachedAt: event.payload.cachedAt ?? null,
        ratingsStatus: { type: "ready" },
      };
    case "ratingsLoadFailed":
      return {
        ...state,
        ratingsCachedAt: null,
        ratingsStatus: { type: "failed", payload: { reason: event.payload.reason } },
      };
    case "crossRatingsLoaded":
      // Only for the page on screen: the second request outlives the first
      // whenever somebody pages on before it lands.
      return event.payload.query === state.ratingQuery
        || JSON.stringify(event.payload.query) === JSON.stringify(state.ratingQuery)
        ? { ...state, crossRatings: event.payload.ratings }
        : state;
    case "seasonsLoading":
      return {
        ...state,
        selectedLeagueId: event.payload.leagueId,
        seasons: [],
        seasonsStatus: { type: "loading" },
        selectedSeasonId: null,
        seasonEntries: [],
        tiers: [],
        seasonStatus: { type: "idle" },
      };
    case "seasonsLoaded":
      return {
        ...state,
        selectedLeagueId: event.payload.leagueId,
        seasons: event.payload.seasons,
        seasonsStatus: { type: "ready" },
      };
    case "seasonsLoadFailed":
      return {
        ...state,
        seasonsStatus: { type: "failed", payload: { reason: event.payload.reason } },
      };
    case "seasonLoading":
      return {
        ...state,
        selectedSeasonId: event.payload.seasonId,
        seasonStatus: { type: "loading" },
      };
    case "seasonLoaded":
      return {
        ...state,
        selectedSeasonId: event.payload.seasonId,
        seasonEntries: event.payload.leaderboard.entries,
        tiers: event.payload.leaderboard.tiers,
        seasonStatus: { type: "ready" },
      };
    case "seasonLoadFailed":
      return {
        ...state,
        seasonStatus: { type: "failed", payload: { reason: event.payload.reason } },
      };
    case "distributionLoading": {
      const query = event.payload.query;
      const same = state.distributionQuery?.leaderboard === query.leaderboard
        && state.distributionQuery.activeOnly === query.activeOnly;
      return {
        ...state,
        distributionQuery: query,
        distribution: same ? state.distribution : null,
        distributionCachedAt: same ? state.distributionCachedAt : null,
        distributionStatus: { type: "loading" },
      };
    }
    case "distributionLoaded":
      return {
        ...state,
        distributionQuery: {
          leaderboard: event.payload.distribution.leaderboard,
          activeOnly: event.payload.distribution.activeOnly,
        },
        distribution: event.payload.distribution,
        distributionCachedAt: event.payload.cachedAt ?? null,
        distributionStatus: event.payload.cachedAt == null ? { type: "ready" } : { type: "loading" },
      };
    case "distributionLoadFailed":
      return {
        ...state,
        distributionStatus: { type: "failed", payload: { reason: event.payload.reason } },
      };
  }
}
