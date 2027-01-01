import { describe, expect, it } from "vitest";
import {
  advancedReplayFilterCount,
  ALL_TIME_AFTER,
  EMPTY_REPLAY_QUERY,
  isRecentBound,
  isoDaysAgo,
  parseSlot,
  personalReplayQuery,
} from "./replayQuery";

describe("parseSlot (#791)", () => {
  it("reads a lobby slot and treats anything else as any slot", () => {
    expect(parseSlot("8")).toBe(8);
    expect(parseSlot(" 16 ")).toBe(16);
    expect(parseSlot("")).toBeNull();
    expect(parseSlot("0")).toBeNull();
    expect(parseSlot("17")).toBeNull();
    expect(parseSlot("2.5")).toBeNull();
    expect(parseSlot("-3")).toBeNull();
  });
});

describe("advancedReplayFilterCount", () => {
  it("counts logical hidden filters without double-counting ranges", () => {
    expect(advancedReplayFilterCount(EMPTY_REPLAY_QUERY)).toBe(0);
    expect(advancedReplayFilterCount({
      ...EMPTY_REPLAY_QUERY,
      host: "TestPlayer",
      replayId: "27437947",
      minRating: 1000,
      maxRating: 2000,
      mapMinPlayers: 4,
      mapMaxPlayers: 8,
    })).toBe(3);
  });

  it("counts game mode, rating and date once each", () => {
    expect(advancedReplayFilterCount({
      ...EMPTY_REPLAY_QUERY,
      leaderboards: ["1v1"],
      minRating: 1000,
      after: "2026-01-01",
      before: "2026-08-11",
    })).toBe(3);
  });

  it("counts the player's slot, which sits under More filters (#791)", () => {
    expect(advancedReplayFilterCount({ ...EMPTY_REPLAY_QUERY, playerSlot: 8 })).toBe(1);
    expect(advancedReplayFilterCount({ ...EMPTY_REPLAY_QUERY, playerSlot: null })).toBe(0);
  });

  it("counts the lobby title, which sits under More filters", () => {
    expect(advancedReplayFilterCount({ ...EMPTY_REPLAY_QUERY, title: "Cup" })).toBe(1);
    expect(advancedReplayFilterCount({ ...EMPTY_REPLAY_QUERY, title: "  " })).toBe(0);
  });

  it("counts each hidden slider once", () => {
    expect(advancedReplayFilterCount({
      ...EMPTY_REPLAY_QUERY,
      minDurationMinutes: 5,
      minPlayers: 4,
      mapMaxSizeKm: 10,
      minReviewScore: 3,
    })).toBe(4);
  });

  it("counts game type and co-op mode separately and ignores pagination", () => {
    expect(advancedReplayFilterCount({
      ...EMPTY_REPLAY_QUERY,
      featuredMods: ["fafbeta"],
      pageSize: 100,
    })).toBe(1);
    expect(advancedReplayFilterCount({
      ...EMPTY_REPLAY_QUERY,
      leaderboards: ["1v1"],
      featuredMods: ["coop", "fafbeta"],
    })).toBe(2);
  });
});

describe("personalReplayQuery", () => {
  it("starts with the signed-in player's newest replays", () => {
    expect(personalReplayQuery("TestPlayer", "2023-08-18")).toEqual({
      ...EMPTY_REPLAY_QUERY,
      player: "TestPlayer",
      exactPlayer: true,
      after: "2023-08-18",
    });
  });

  it("falls back to the public feed when no account is available", () => {
    expect(personalReplayQuery("", "2023-08-18")).toEqual(EMPTY_REPLAY_QUERY);
  });
});

describe("the date floor toggle", () => {
  it("gives the landing query a visible bound", () => {
    const query = personalReplayQuery("TestPlayer", isoDaysAgo(365));
    // The landing page is the recent past, and says so in the date field.
    expect(query.after).not.toBe("");
  });

  it("expresses all-time as a bound older than any replay", () => {
    // Saved searches carry this value, so it has to keep meaning all of history.
    expect(ALL_TIME_AFTER).not.toBe("");
    expect(Number(ALL_TIME_AFTER.slice(0, 4))).toBeLessThan(2011);
  });

  it("only lights up for a bound that actually limits the search", () => {
    expect(isRecentBound(isoDaysAgo(365))).toBe(true);
    expect(isRecentBound(ALL_TIME_AFTER)).toBe(false);
    // The regression: "All replays" clears `after`, and the toggle used to
    // read that as "recent" and highlight itself while searching all history.
    expect(isRecentBound(EMPTY_REPLAY_QUERY.after)).toBe(false);
  });
});
