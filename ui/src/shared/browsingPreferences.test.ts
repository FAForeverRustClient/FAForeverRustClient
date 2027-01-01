import { describe, expect, it } from "vitest";
import {
  clearLegacyBrowsingPreferences,
  DEFAULT_BROWSING_PREFERENCES,
  LEGACY_CUSTOM_GAMES_VIEW_KEY,
  LEGACY_LIVE_REPLAY_FILTERS_KEY,
  LEGACY_MATCHMAKER_FACTIONS_KEY,
  LEGACY_MATCHMAKER_QUEUES_KEY,
  MAX_VAULT_PAGE_SIZE,
  migrateLegacyBrowsingPreferences,
  MIN_DETAIL_PX,
  MIN_PARTY_CHAT_PX,
  normalizeBrowsingPreferences,
} from "./browsingPreferences";

function memoryStorage(initial: Record<string, string>) {
  const values = new Map(Object.entries(initial));
  return {
    values,
    getItem: (key: string) => values.get(key) ?? null,
    removeItem: (key: string) => void values.delete(key),
  };
}

describe("browsing preferences", () => {
  it("normalizes with the same bounds and canonical values as Rust", () => {
    const normalized = normalizeBrowsingPreferences({
      customGamesView: "list",
      replaysView: "list",
      liveReplayView: "list",
      customGamesBrowser: {
        sort: "host",
        sortReversed: true,
        hidePrivate: true,
        hideModded: true,
        hideUnranked: true,
        hideFoes: true,
        applyFilters: true,
        columnWidths: [10, 5000, 200, 200, 200, 200, 200],
        // A column twice and one missing: not an order.
        columnOrder: [0, 0, 2, 3, 4, 5],
        detailWidth: 40,
        detailHidden: false,
        rules: [
          { field: "title", constraint: "contains", value: "  no rush  " },
          { field: "title", constraint: "contains", value: "NO RUSH" },
          { field: "map", constraint: "equals", value: "" },
        ],
        allowRules: [
          { field: "mod", constraint: "contains", value: " roguelike " },
          { field: "mod", constraint: "contains", value: "ROGUELIKE" },
        ],
      },
      matchmakerUnselectedQueues: [" ladder_1v1 ", "LADDER_1V1", ""],
      matchmakerFactions: ["cybran", "unknown"],
      matchmakerChatWidth: 40,
      liveReplayFilters: {
        search: `  ${"x".repeat(250)}  `,
        gameType: " matchmaker ",
        featuredMod: " faf ",
        activePlayers: "04",
        maxPlayers: "999",
        hideModded: true,
        hideSinglePlayer: false,
        friendsOnly: true,
      },
      hostGame: {
        title: " Friday game ",
        featuredMod: " ",
        visibility: "FRIENDS",
        map: " scmp_009 ",
        passwordEnabled: true,
        password: " secret ",
        enforceRatingRange: true,
        ratingMin: 1500,
        ratingMax: 800,
      },
      hostCoop: {
        title: " Operation Ivy ",
        featuredMod: "coop",
        visibility: "public",
        map: " SCCA_Coop_A03.v0023 ",
        passwordEnabled: false,
        password: "",
        enforceRatingRange: false,
        ratingMin: 800,
        ratingMax: 1500,
      },
      favoriteMaps: [" Adaptive_Tabula.v0006 ", "adaptive_tabula.v0006", ""],
      favoriteMods: [" Eco_Graph ", "eco_graph", ""],
      whitelistedHosts: [" Nuggets ", "nuggets", "", "aurora"],
      mapVaultPreset: "  NEWEST  ",
      mapVaultSort: "  newest  ",
      modVaultSort: "",
      vaultPageSize: 5000,
      // A narrow one, a zero and a negative. Nothing is clamped any more: a
      // width is kept at whatever it was dragged to, narrow or wide. The two
      // that are not widths become zeros, which is how a column says it keeps
      // its designed width; dropping them would shift 9999 onto column three.
      replayListColumns: [10, 200, 0, -5, 9999],
      replayListOrder: [],
      liveReplayColumns: [],
      liveReplayOrder: [],
      coopBoardColumns: [],
      matchmakerRecentColumns: [],
      matchmakerRecentOrder: [],
      matchmakerInviteColumns: [],
      matchmakerInviteOrder: [],
      modVaultPreset: "  UI  ",
      modPresets: [
        { name: "  Replay watching  ", uids: ["  a  ", "A", "", "b"] },
        // An empty selection is a legitimate preset: "no mods at all".
        { name: "Vanilla", uids: [] },
        // Same name in a different case: the first one wins, matching Rust.
        { name: "REPLAY WATCHING", uids: ["z"] },
        { name: "   ", uids: ["c"] },
      ],
      searchPresets: [
        { list: "  replays.online  ", name: "  Gap 1800+  ", query: "  {\"map\":\"Dual Gap\"}  " },
        { list: "REPLAYS.ONLINE", name: "gap 1800+", query: "{\"map\":\"Duplicate\"}" },
        { list: "replays.local", name: "Gap 1800+", query: "{\"map\":\"Local Gap\"}" },
        { list: "replays.online", name: "   ", query: "{}" },
        { list: "replays.online", name: "Oversized", query: "x".repeat(8 * 1024 + 1) },
      ],
      leaderboardRatingColumns: ["deviation", "MEAN", "invalid_column"],
      leaderboardIncludeFormerNames: true,
      replayVaultPlayer: "  VindexNoob  ",
      replayChatChannel: "  ALLIES  ",
      replayChatTransfers: "hide",
      legacyStorageMigrated: true,
      rememberedFilters: {},
    });

    expect(normalized.favoriteMods).toEqual(["eco_graph"]);
    // Logins keep their spelling, lose their duplicates and are sorted, as
    // `normalize_logins` keeps them.
    expect(normalized.whitelistedHosts).toEqual(["aurora", "Nuggets"]);

    expect(normalized.replayListColumns).toEqual([10, 200, 0, 0, 9999]);
    expect(normalized.modPresets).toEqual([
      { name: "Replay watching", uids: ["a", "b"] },
      { name: "Vanilla", uids: [] },
    ]);
    expect(normalized.searchPresets).toEqual([
      { list: "replays.online", name: "Gap 1800+", query: "{\"map\":\"Dual Gap\"}" },
      { list: "replays.local", name: "Gap 1800+", query: "{\"map\":\"Local Gap\"}" },
    ]);
    expect(normalized.customGamesView).toBe("list");
    expect(normalized.replaysView).toBe("list");
    // Its own answer, not the vault's: the live tab is a different question.
    expect(normalized.liveReplayView).toBe("list");
    expect(normalized.matchmakerUnselectedQueues).toEqual(["ladder_1v1"]);
    expect(normalized.matchmakerFactions).toEqual(["Cybran"]);
    // Bounded like every other stored width, and by the same numbers Rust uses.
    expect(normalized.matchmakerChatWidth).toBe(MIN_PARTY_CHAT_PX);
    expect(normalized.customGamesBrowser).toMatchObject({
      sort: "host",
      sortReversed: true,
      hidePrivate: true,
      hideModded: true,
      hideUnranked: true,
      hideFoes: true,
      applyFilters: true,
      rules: [{ field: "title", constraint: "contains", value: "no rush" }],
      // The always-show rules are bounded the same way (#593).
      allowRules: [{ field: "mod", constraint: "contains", value: "roguelike" }],
    });
    expect([...normalized.liveReplayFilters.search]).toHaveLength(200);
    expect(normalized.liveReplayFilters.activePlayers).toBe("4");
    expect(normalized.liveReplayFilters.maxPlayers).toBe("");
    expect(normalized.hostGame).toMatchObject({
      title: "Friday game",
      featuredMod: "faf",
      visibility: "friends",
      map: "scmp_009",
      password: " secret ",
      ratingMin: 800,
      ratingMax: 1500,
    });
    // The co-op form goes through the same normalisation and stays its own
    // block: one dialog must never overwrite the other's remembered setup.
    expect(normalized.hostCoop).toMatchObject({
      title: "Operation Ivy",
      featuredMod: "coop",
      map: "SCCA_Coop_A03.v0023",
    });
    expect(normalized.favoriteMaps).toEqual(["adaptive_tabula.v0006"]);
    expect(normalized.mapVaultPreset).toBe("newest");
    expect(normalized.modVaultPreset).toBe("ui");
    expect(normalized.mapVaultSort).toBe("newest");
    expect(normalized.vaultPageSize).toBe(MAX_VAULT_PAGE_SIZE);
    expect(normalized.customGamesBrowser.columnWidths).toEqual([
      10,
      5000,
      200,
      200,
      200,
      200,
    ]);
    expect(normalized.customGamesBrowser.columnOrder).toEqual([]);
    expect(normalized.customGamesBrowser.detailWidth).toBe(MIN_DETAIL_PX);
    expect(normalized.leaderboardRatingColumns).toEqual(["mean", "deviation"]);
    expect(normalized.leaderboardIncludeFormerNames).toBe(true);
    expect(normalized.replayVaultPlayer).toBe("VindexNoob");
    expect(normalized.replayChatChannel).toBe("allies");
    expect(normalized.replayChatTransfers).toBe("hide");
  });

  it("does not remember a whisper's channel, whose army number means someone else next game", () => {
    const normalized = normalizeBrowsingPreferences({ ...DEFAULT_BROWSING_PREFERENCES, replayChatChannel: "3" });
    expect(normalized.replayChatChannel).toBe("");
  });

  it("keeps the my-maps preset, and still rejects anything unknown", () => {
    // The bug this pins: "mine" was missing from the whitelist, so every round
    // trip folded it to "recommended" and the tab snapped back at once.
    const withPreset = (mapVaultPreset: string) =>
      normalizeBrowsingPreferences({ ...DEFAULT_BROWSING_PREFERENCES, mapVaultPreset })
        .mapVaultPreset;
    expect(withPreset("  MINE  ")).toBe("mine");
    expect(withPreset("not-a-preset")).toBe("recommended");

    const withModPreset = (modVaultPreset: string) =>
      normalizeBrowsingPreferences({ ...DEFAULT_BROWSING_PREFERENCES, modVaultPreset })
        .modVaultPreset;
    expect(withModPreset("Mine")).toBe("mine");
    expect(withModPreset("not-a-preset")).toBe("all");
    expect(withModPreset("Recommended")).toBe("recommended");
    expect(DEFAULT_BROWSING_PREFERENCES.modVaultPreset).toBe("all");
  });

  it("merges all four legacy keys and rejects malformed values", () => {
    const storage = memoryStorage({
      [LEGACY_CUSTOM_GAMES_VIEW_KEY]: "list",
      [LEGACY_MATCHMAKER_QUEUES_KEY]: JSON.stringify(["2v2", "2V2"]),
      [LEGACY_MATCHMAKER_FACTIONS_KEY]: JSON.stringify(["aeon"]),
      [LEGACY_LIVE_REPLAY_FILTERS_KEY]: JSON.stringify({
        search: "Aurora",
        hideModded: true,
        injected: "ignored",
        friendsOnly: "not a boolean",
      }),
    });

    const migrated = migrateLegacyBrowsingPreferences(
      DEFAULT_BROWSING_PREFERENCES,
      storage,
    );
    expect(migrated.customGamesView).toBe("list");
    expect(migrated.matchmakerUnselectedQueues).toEqual(["2v2"]);
    expect(migrated.matchmakerFactions).toEqual(["Aeon"]);
    expect(migrated.liveReplayFilters.search).toBe("Aurora");
    expect(migrated.liveReplayFilters.hideModded).toBe(true);
    expect(migrated.liveReplayFilters.friendsOnly).toBe(false);
    expect(migrated.legacyStorageMigrated).toBe(true);
  });

  it("clears only the known compatibility keys", () => {
    const storage = memoryStorage({
      [LEGACY_CUSTOM_GAMES_VIEW_KEY]: "list",
      [LEGACY_MATCHMAKER_QUEUES_KEY]: "[]",
      [LEGACY_MATCHMAKER_FACTIONS_KEY]: "[]",
      [LEGACY_LIVE_REPLAY_FILTERS_KEY]: "{}",
      unrelated: "keep",
    });
    clearLegacyBrowsingPreferences(storage);
    expect(Object.fromEntries(storage.values)).toEqual({ unrelated: "keep" });
  });
});
