import type {
  BrowsingPreferences,
  BrowsingPreferencesPatch,
  CustomGameBrowserPreferences,
  CustomGameFilterRule,
  HostGamePreferences,
  LiveReplayFilters,
  ModPreset,
  SearchPreset,
} from "../ipc/bindings";

export const LEGACY_CUSTOM_GAMES_VIEW_KEY = "faf-custom-games-view";
export const LEGACY_MATCHMAKER_QUEUES_KEY = "faf-matchmaker-unselected-queues";
export const LEGACY_MATCHMAKER_FACTIONS_KEY = "faf-matchmaker-factions";
export const LEGACY_LIVE_REPLAY_FILTERS_KEY = "faf-live-replay-filters";

const MATCHMAKER_FACTIONS = ["UEF", "Aeon", "Cybran", "Seraphim"] as const;

// Same caps as faf-domain's settings slice.
const MAX_MOD_PRESETS = 64;
const MAX_MOD_PRESET_NAME_CHARS = 64;
const MAX_MODS_PER_PRESET = 512;
export const MAX_SEARCH_PRESETS_PER_LIST = 64;
const MAX_SEARCH_PRESETS_TOTAL = 256;
const MAX_SEARCH_PRESET_LIST_CHARS = 64;
export const MAX_SEARCH_PRESET_NAME_CHARS = 64;
const MAX_SEARCH_PRESET_QUERY_CHARS = 8 * 1024;
const LEGACY_KEYS = [
  LEGACY_CUSTOM_GAMES_VIEW_KEY,
  LEGACY_MATCHMAKER_QUEUES_KEY,
  LEGACY_MATCHMAKER_FACTIONS_KEY,
  LEGACY_LIVE_REPLAY_FILTERS_KEY,
] as const;

type LegacyStorage = Pick<Storage, "getItem" | "removeItem">;

/**
 * Column widths as a settings file may hold them. The twin of
 * `normalize_column_widths` in faf-domain's settings slice.
 *
 * A zero stays a zero rather than being dropped: it is how one column says it
 * keeps its designed width, and dropping it would shift every column after it
 * onto the wrong width. Anything that is not a number at all becomes a zero
 * for the same reason -- the position has to survive even when the value does
 * not. `MAX_TABLE_COLUMNS` is the bound on the list itself.
 */
const MAX_TABLE_COLUMNS = 16;

export function normalizeColumnWidths(widths: number[] | undefined): number[] {
  return (widths ?? []).slice(0, MAX_TABLE_COLUMNS).map((width) =>
    Number.isFinite(width) && width > 0
      ? Math.max(MIN_BROWSER_COLUMN_PX, Math.round(width))
      : 0,
  );
}

export const DEFAULT_LIVE_REPLAY_FILTERS: LiveReplayFilters = {
  search: "",
  gameType: "",
  featuredMod: "",
  activePlayers: "",
  maxPlayers: "",
  hideModded: false,
  hideSinglePlayer: false,
  hideUnranked: false,
  friendsOnly: false,
};

export const DEFAULT_HOST_GAME_PREFERENCES: HostGamePreferences = {
  title: "",
  featuredMod: "faf",
  visibility: "public",
  map: "",
  passwordEnabled: false,
  password: "",
  enforceRatingRange: false,
  ratingMin: 800,
  ratingMax: 1500,
};

export const DEFAULT_LEADERBOARD_RATING_COLUMNS = [
  "games",
  "updated",
] as const;

// No rating, no wins and no win rate. See VALID_LEADERBOARD_RATING_COLUMNS in
// the Rust twin for why each of the three left.
export const VALID_LEADERBOARD_RATING_COLUMNS = [
  "mean",
  "deviation",
  "games",
  "updated",
] as const;

export const VALID_MAP_VAULT_PRESETS = [
  "recommended",
  "favorites",
  // Kept even when signed out: the preset outlives the session it was chosen
  // in, and the tab decides whether it can be honoured.
  "mine",
  "rating",
  "newest",
  "played",
  "all",
] as const;

export const VALID_MOD_VAULT_PRESETS = [
  "recommended",
  "favorites",
  // See VALID_MAP_VAULT_PRESETS.
  "mine",
  "rating",
  "ui",
  "newest",
  "all",
] as const;

/**
 * Mirrors the consts of the same names in `faf_domain::state::settings`. The
 * backend normalizes anything it is handed, so these exist so the UI never
 * *offers* a value the backend would then quietly change underneath it.
 */
export const MAX_BROWSER_COLUMNS = 6;
/**
 * One pixel, which is not a usable column and is not meant to be.
 *
 * There is no ceiling, and this is as close to no floor as the stored format
 * allows: a column is dragged to whatever width somebody wants, including
 * none, unless its list gives it a floor on screen (a column of buttons, say;
 * see `fitColumns`). One rather than zero because zero already means "no
 * width stored, use the designed one", so a column dragged shut has to stay
 * distinguishable from one nobody has touched.
 *
 * No counterpart in `faf_domain` any more, unlike the bounds below. A `u32`
 * that is not zero is already at least one, so the backend has nothing left to
 * enforce; this side still does, because a hand-edited settings file reaches
 * it as JSON and can hold a negative or a fraction.
 */
export const MIN_BROWSER_COLUMN_PX = 1;
export const MIN_DETAIL_PX = 220;
export const MAX_DETAIL_PX = 720;
export const MIN_PARTY_CHAT_PX = 260;
export const MAX_PARTY_CHAT_PX = 900;
export const MIN_VAULT_PAGE_SIZE = 12;
export const MAX_VAULT_PAGE_SIZE = 200;

/** The page size a vault list uses when the setting is left at its default. */
export const DEFAULT_VAULT_PAGE_SIZE = 36;

export const DEFAULT_BROWSING_PREFERENCES: BrowsingPreferences = {
  // Tiles, except the live tab's table. Mirrors `BrowsingPreferences::default`
  // in the Rust settings.
  customGamesView: "tiles",
  replaysView: "tiles",
  liveReplayView: "list",
  customGamesBrowser: {
    sort: "players",
    sortReversed: false,
    hidePrivate: false,
    hideModded: false,
    hideUnranked: false,
    hideFoes: false,
    applyFilters: false,
    rules: [],
    allowRules: [],
    columnWidths: [],
    columnOrder: [],
    detailWidth: 0,
    detailHidden: false,
  },
  matchmakerUnselectedQueues: [],
  matchmakerFactions: [...MATCHMAKER_FACTIONS],
  matchmakerChatWidth: 0,
  liveReplayFilters: { ...DEFAULT_LIVE_REPLAY_FILTERS },
  hostGame: { ...DEFAULT_HOST_GAME_PREFERENCES },
  hostCoop: { ...DEFAULT_HOST_GAME_PREFERENCES },
  favoriteMaps: [],
  favoriteMods: [],
  whitelistedHosts: [],
  mapVaultPreset: "recommended",
  modVaultPreset: "recommended",
  mapVaultSort: "",
  modVaultSort: "",
  vaultPageSize: 0,
  replayListColumns: [],
  replayListOrder: [],
  liveReplayColumns: [],
  liveReplayOrder: [],
  coopBoardColumns: [],
  matchmakerRecentColumns: [],
  matchmakerRecentOrder: [],
  matchmakerInviteColumns: [],
  matchmakerInviteOrder: [],
  modPresets: [],
  lobbyPresets: [],
  searchPresets: [],
  leaderboardRatingColumns: [...DEFAULT_LEADERBOARD_RATING_COLUMNS],
  leaderboardIncludeFormerNames: false,
  replayVaultPlayer: "",
  replayChatChannel: "",
  replayChatTransfers: "show",
  legacyStorageMigrated: false,
  rememberedFilters: {},
};

export function normalizeBrowsingPreferences(
  preferences: BrowsingPreferences,
): BrowsingPreferences {
  const selectedFactions = MATCHMAKER_FACTIONS.filter((canonical) =>
    preferences.matchmakerFactions.some(
      (candidate) => asciiLower(candidate.trim()) === asciiLower(canonical),
    ),
  );
  const selectedColumns = VALID_LEADERBOARD_RATING_COLUMNS.filter((canonical) =>
    (preferences.leaderboardRatingColumns ?? []).some(
      (candidate) => asciiLower(candidate.trim()) === asciiLower(canonical),
    ),
  );
  return {
    ...preferences,
    replaysView: preferences.replaysView === "list" ? "list" : "tiles",
    liveReplayView: preferences.liveReplayView === "list" ? "list" : "tiles",
    customGamesBrowser: normalizeCustomGamesBrowser(preferences.customGamesBrowser),
    matchmakerUnselectedQueues: normalizeLabels(
      preferences.matchmakerUnselectedQueues,
      64,
      128,
    ),
    matchmakerFactions:
      selectedFactions.length > 0 ? [...selectedFactions] : [...MATCHMAKER_FACTIONS],
    // Zero means "the designed width", so it passes through untouched;
    // anything else is bounded, matching `BrowsingPreferences::normalized`.
    matchmakerChatWidth: preferences.matchmakerChatWidth
      ? clampInteger(preferences.matchmakerChatWidth, MIN_PARTY_CHAT_PX, MAX_PARTY_CHAT_PX, 0)
      : 0,
    liveReplayFilters: {
      ...preferences.liveReplayFilters,
      search: truncateTrimmed(preferences.liveReplayFilters.search, 200),
      // Room for several choices: these hold comma-separated lists now.
      gameType: truncateTrimmed(preferences.liveReplayFilters.gameType, 256),
      featuredMod: truncateTrimmed(preferences.liveReplayFilters.featuredMod, 512),
      activePlayers: normalizePlayerCount(preferences.liveReplayFilters.activePlayers),
      maxPlayers: normalizePlayerCount(preferences.liveReplayFilters.maxPlayers),
    },
    hostGame: normalizeHostGamePreferences(preferences.hostGame),
    hostCoop: normalizeHostGamePreferences(preferences.hostCoop),
    favoriteMaps: normalizeLabels(preferences.favoriteMaps ?? [], 512, 256).map(asciiLower),
    favoriteMods: normalizeLabels(preferences.favoriteMods ?? [], 512, 256).map(asciiLower),
    whitelistedHosts: normalizeLogins(preferences.whitelistedHosts ?? [], 256),
    mapVaultPreset: normalizeMapVaultPreset(preferences.mapVaultPreset),
    modVaultPreset: normalizeModVaultPreset(preferences.modVaultPreset),
    mapVaultSort: truncateTrimmed(preferences.mapVaultSort ?? "", 32),
    modVaultSort: truncateTrimmed(preferences.modVaultSort ?? "", 32),
    // Zero means "the designed default", so it passes through untouched;
    // anything else is bounded, matching `BrowsingPreferences::normalized`.
    vaultPageSize:
      preferences.vaultPageSize
        ? clampInteger(preferences.vaultPageSize, MIN_VAULT_PAGE_SIZE, MAX_VAULT_PAGE_SIZE, 0)
        : 0,
    replayListColumns: normalizeColumnWidths(preferences.replayListColumns),
    replayListOrder: normalizeTableOrder(preferences.replayListOrder),
    liveReplayColumns: normalizeColumnWidths(preferences.liveReplayColumns),
    liveReplayOrder: normalizeTableOrder(preferences.liveReplayOrder),
    coopBoardColumns: normalizeColumnWidths(preferences.coopBoardColumns),
    matchmakerRecentColumns: normalizeColumnWidths(preferences.matchmakerRecentColumns),
    matchmakerRecentOrder: normalizeTableOrder(preferences.matchmakerRecentOrder),
    matchmakerInviteColumns: normalizeColumnWidths(preferences.matchmakerInviteColumns),
    matchmakerInviteOrder: normalizeTableOrder(preferences.matchmakerInviteOrder),
    modPresets: normalizeModPresets(preferences.modPresets ?? []),
    // Checked where they are saved, by the backend; nothing here writes them.
    lobbyPresets: preferences.lobbyPresets ?? [],
    searchPresets: normalizeSearchPresets(preferences.searchPresets ?? []),
    leaderboardRatingColumns:
      selectedColumns.length > 0 ? [...selectedColumns] : [...DEFAULT_LEADERBOARD_RATING_COLUMNS],
    replayVaultPlayer: truncateTrimmed(preferences.replayVaultPlayer ?? "", 64),
    replayChatChannel: normalizeReplayChatChannel(preferences.replayChatChannel),
    replayChatTransfers:
      preferences.replayChatTransfers === "hide" || preferences.replayChatTransfers === "only"
        ? preferences.replayChatTransfers
        : "show",
  };
}

/**
 * `all`, `allies` or every channel. Twin of the `replay_chat_channel` match in
 * `BrowsingPreferences::normalized`: a whisper's channel is an army number,
 * which names somebody else in the next replay, so it is not kept.
 */
function normalizeReplayChatChannel(channel: string | undefined): string {
  const normalized = asciiLower((channel ?? "").trim());
  return normalized === "all" || normalized === "allies" ? normalized : "";
}

/**
 * Mirrors `normalize_mod_presets` in faf-domain's settings slice: names are
 * compared case-insensitively and the first wins, and an empty selection stays,
 * because "no mods at all" is a preset someone deliberately saves.
 */
function normalizeModPresets(presets: ModPreset[]): ModPreset[] {
  const normalized: ModPreset[] = [];
  for (const preset of presets) {
    const name = truncateTrimmed(preset.name ?? "", MAX_MOD_PRESET_NAME_CHARS);
    if (!name || normalized.some((existing) => asciiLower(existing.name) === asciiLower(name))) {
      continue;
    }
    normalized.push({ name, uids: normalizeLabels(preset.uids ?? [], MAX_MODS_PER_PRESET, 128) });
    if (normalized.length === MAX_MOD_PRESETS) break;
  }
  return normalized;
}

/**
 * Mirrors `normalize_search_presets` in faf-domain's settings slice: names are
 * unique per list (case-insensitively, first wins), while separate lists may
 * each hold a preset of the same name.
 */
function normalizeSearchPresets(presets: SearchPreset[]): SearchPreset[] {
  const normalized: SearchPreset[] = [];
  for (const preset of presets) {
    const list = truncateTrimmed(preset.list ?? "", MAX_SEARCH_PRESET_LIST_CHARS);
    const name = truncateTrimmed(preset.name ?? "", MAX_SEARCH_PRESET_NAME_CHARS);
    const query = (preset.query ?? "").trim();
    if (
      !list ||
      !name ||
      !query ||
      [...query].length > MAX_SEARCH_PRESET_QUERY_CHARS ||
      normalized.some(
        (existing) =>
          asciiLower(existing.list) === asciiLower(list) &&
          asciiLower(existing.name) === asciiLower(name),
      )
    ) {
      continue;
    }
    const inList = normalized.filter(
      (existing) => asciiLower(existing.list) === asciiLower(list),
    ).length;
    if (inList >= MAX_SEARCH_PRESETS_PER_LIST) {
      continue;
    }
    normalized.push({ list, name, query });
    if (normalized.length === MAX_SEARCH_PRESETS_TOTAL) break;
  }
  return normalized;
}

function normalizeMapVaultPreset(preset: string | undefined): string {
  const normalized = asciiLower((preset ?? "").trim());
  return (VALID_MAP_VAULT_PRESETS as readonly string[]).includes(normalized)
    ? normalized
    : "recommended";
}

function normalizeModVaultPreset(preset: string | undefined): string {
  const normalized = asciiLower((preset ?? "").trim());
  return (VALID_MOD_VAULT_PRESETS as readonly string[]).includes(normalized)
    ? normalized
    : "recommended";
}

/** Twin of `normalize_rules` in `game_browser.rs`. */
function normalizeRules(candidates: readonly CustomGameFilterRule[]): CustomGameFilterRule[] {
  const rules: CustomGameFilterRule[] = [];
  for (const candidate of candidates) {
    const rule = { ...candidate, value: truncateTrimmed(candidate.value, 128) };
    if (
      !rule.value ||
      rules.some(
        (existing) =>
          existing.field === rule.field &&
          existing.constraint === rule.constraint &&
          asciiLower(existing.value) === asciiLower(rule.value),
      )
    ) {
      continue;
    }
    rules.push(rule);
    if (rules.length === 64) break;
  }
  return rules;
}

function normalizeCustomGamesBrowser(
  preferences: CustomGameBrowserPreferences,
): CustomGameBrowserPreferences {
  return {
    ...preferences,
    sortReversed: Boolean(preferences.sortReversed),
    hidePrivate: Boolean(preferences.hidePrivate),
    hideModded: Boolean(preferences.hideModded),
    hideUnranked: Boolean(preferences.hideUnranked),
    hideFoes: Boolean(preferences.hideFoes),
    applyFilters: Boolean(preferences.applyFilters),
    rules: normalizeRules(preferences.rules),
    allowRules: normalizeRules(preferences.allowRules ?? []),
    columnWidths: (preferences.columnWidths ?? [])
      .slice(0, MAX_BROWSER_COLUMNS)
      .map((width) =>
        Math.max(MIN_BROWSER_COLUMN_PX, Math.round(width)),
      ),
    columnOrder: normalizeColumnOrder(preferences.columnOrder),
    detailWidth: preferences.detailWidth
      ? clampInteger(preferences.detailWidth, MIN_DETAIL_PX, MAX_DETAIL_PX, 0)
      : 0,
    detailHidden: Boolean(preferences.detailHidden),
  };
}

/**
 * The list's column order, kept only when it is exactly one of each column.
 * Twin of the `column_order` check in `CustomGameBrowserPreferences::normalized`.
 */
export function normalizeColumnOrder(order: number[] | undefined): number[] {
  const values = normalizeTableOrder(order);
  return values.length === MAX_BROWSER_COLUMNS ? values : [];
}

/**
 * Any table's column order: one of each column from zero up, or nothing.
 * Twin of `normalize_column_order` in faf-domain's settings slice.
 */
export function normalizeTableOrder(order: number[] | undefined): number[] {
  const values = order ?? [];
  const sorted = [...values].sort((left, right) => left - right);
  const complete = values.length <= MAX_TABLE_COLUMNS && sorted.every((value, index) => value === index);
  return complete ? [...values] : [];
}

function normalizeHostGamePreferences(
  preferences: HostGamePreferences,
): HostGamePreferences {
  // `null` is an open end and stays one; a number is bounded, and a pair the
  // wrong way round is swapped. Twin of `HostGamePreferences::normalized`.
  const bound = (rating: number | null) => (rating === null ? null : clampInteger(rating, -9999, 9999, 0));
  let minimum = bound(preferences.ratingMin);
  let maximum = bound(preferences.ratingMax);
  if (minimum !== null && maximum !== null && minimum > maximum) {
    [minimum, maximum] = [maximum, minimum];
  }
  return {
    ...preferences,
    title: truncateTrimmed(preferences.title, 128),
    featuredMod: truncateTrimmed(preferences.featuredMod, 128) || "faf",
    visibility: asciiLower(preferences.visibility.trim()) === "friends" ? "friends" : "public",
    map: truncateTrimmed(preferences.map, 256),
    password: [...preferences.password].slice(0, 25).join(""),
    ratingMin: minimum,
    ratingMax: maximum,
  };
}

export function parseLiveReplayFilters(value: unknown): LiveReplayFilters {
  return parseLegacyLiveReplayFilters(value, DEFAULT_LIVE_REPLAY_FILTERS);
}

/**
 * What the one-time browser-storage migration writes: the four values it read
 * and the marker, and nothing else. A patch rather than the whole group, so a
 * preference changed while the migration's command is in flight is not
 * overwritten with the value it had when the migration started.
 */
export type LegacyBrowsingMigration = Required<
  Pick<
    BrowsingPreferences,
    | "customGamesView"
    | "matchmakerUnselectedQueues"
    | "matchmakerFactions"
    | "liveReplayFilters"
    | "legacyStorageMigrated"
  >
> &
  BrowsingPreferencesPatch;

export function migrateLegacyBrowsingPreferences(
  current: BrowsingPreferences,
  storage: LegacyStorage,
): LegacyBrowsingMigration {
  let customGamesView = current.customGamesView;
  let matchmakerUnselectedQueues = current.matchmakerUnselectedQueues;
  let matchmakerFactions = current.matchmakerFactions;
  let liveReplayFilters = current.liveReplayFilters;

  try {
    const storedView = storage.getItem(LEGACY_CUSTOM_GAMES_VIEW_KEY);
    if (storedView === "tiles" || storedView === "list") customGamesView = storedView;
    matchmakerUnselectedQueues = readStringArray(
      storage.getItem(LEGACY_MATCHMAKER_QUEUES_KEY),
      matchmakerUnselectedQueues,
    );
    matchmakerFactions = readStringArray(
      storage.getItem(LEGACY_MATCHMAKER_FACTIONS_KEY),
      matchmakerFactions,
    );
    const storedFilters = readJson(storage.getItem(LEGACY_LIVE_REPLAY_FILTERS_KEY));
    if (storedFilters !== null) {
      liveReplayFilters = parseLegacyLiveReplayFilters(storedFilters, liveReplayFilters);
    }
  } catch {
    // Browser storage can be unavailable in hardened webviews. Marking the
    // migration complete prevents every feature from falling back to it.
  }

  const normalized = normalizeBrowsingPreferences({
    ...current,
    customGamesView,
    matchmakerUnselectedQueues,
    matchmakerFactions,
    liveReplayFilters,
    legacyStorageMigrated: true,
  });
  return {
    customGamesView: normalized.customGamesView,
    matchmakerUnselectedQueues: normalized.matchmakerUnselectedQueues,
    matchmakerFactions: normalized.matchmakerFactions,
    liveReplayFilters: normalized.liveReplayFilters,
    legacyStorageMigrated: true,
  };
}

export function clearLegacyBrowsingPreferences(storage: LegacyStorage): void {
  try {
    LEGACY_KEYS.forEach((key) => storage.removeItem(key));
  } catch {
    // A confirmed backend migration is sufficient; inaccessible stale keys
    // are inert because the persisted marker prevents another compatibility read.
  }
}

function parseLegacyLiveReplayFilters(
  value: unknown,
  fallback: LiveReplayFilters,
): LiveReplayFilters {
  if (!value || typeof value !== "object" || Array.isArray(value)) return { ...fallback };
  const saved = value as Record<string, unknown>;
  const stringValue = (key: keyof LiveReplayFilters): string =>
    typeof saved[key] === "string" ? saved[key] : String(fallback[key]);
  const booleanValue = (key: keyof LiveReplayFilters): boolean =>
    typeof saved[key] === "boolean" ? saved[key] : Boolean(fallback[key]);
  return normalizeBrowsingPreferences({
    ...DEFAULT_BROWSING_PREFERENCES,
    liveReplayFilters: {
      search: stringValue("search"),
      gameType: stringValue("gameType"),
      featuredMod: stringValue("featuredMod"),
      activePlayers: stringValue("activePlayers"),
      maxPlayers: stringValue("maxPlayers"),
      hideModded: booleanValue("hideModded"),
      hideSinglePlayer: booleanValue("hideSinglePlayer"),
      hideUnranked: booleanValue("hideUnranked"),
      friendsOnly: booleanValue("friendsOnly"),
    },
  }).liveReplayFilters;
}

function readStringArray(raw: string | null, fallback: string[]): string[] {
  if (raw === null) return fallback;
  const value = readJson(raw);
  return Array.isArray(value) && value.every((item) => typeof item === "string")
    ? value
    : fallback;
}

function readJson(raw: string | null): unknown {
  if (raw === null) return null;
  try {
    return JSON.parse(raw) as unknown;
  } catch {
    return null;
  }
}

function truncateTrimmed(value: string, maxCharacters: number): string {
  return [...value.trim()].slice(0, maxCharacters).join("");
}

// A comma-separated list since the live filters became multi-select: each
// count is checked on its own, and one bad entry drops only itself. Twin of
// `normalize_player_count` in crates/faf-domain/src/state/settings/live_replays.rs.
function normalizePlayerCount(value: string): string {
  const counts: string[] = [];
  for (const part of value.split(",")) {
    const trimmed = part.trim();
    if (!/^\d+$/.test(trimmed)) continue;
    const count = Number(trimmed);
    if (!Number.isInteger(count) || count < 1 || count > 64) continue;
    if (!counts.includes(String(count))) counts.push(String(count));
  }
  return counts.join(",");
}

function clampInteger(value: number, minimum: number, maximum: number, fallback: number): number {
  return Number.isFinite(value)
    ? Math.min(maximum, Math.max(minimum, Math.trunc(value)))
    : fallback;
}

function normalizeLabels(values: string[], limit: number, maxCharacters: number): string[] {
  const normalized: string[] = [];
  for (const raw of values) {
    const value = truncateTrimmed(raw, maxCharacters);
    if (
      !value ||
      normalized.some((existing) => asciiLower(existing) === asciiLower(value))
    ) {
      continue;
    }
    normalized.push(value);
    if (normalized.length === limit) break;
  }
  return normalized;
}

/**
 * Logins as `normalize_logins` keeps them: trimmed, in their own spelling,
 * one per player whatever the case, at most 64 characters, sorted.
 */
function normalizeLogins(values: string[], limit: number): string[] {
  const normalized: string[] = [];
  for (const raw of values) {
    const login = raw.trim();
    if (!login || login.length > 64) continue;
    if (!normalized.some((existing) => asciiLower(existing) === asciiLower(login))) {
      normalized.push(login);
    }
    if (normalized.length === limit) break;
  }
  return normalized.sort((left, right) => {
    const a = asciiLower(left);
    const b = asciiLower(right);
    return a < b ? -1 : a > b ? 1 : 0;
  });
}

function asciiLower(value: string): string {
  return value.replace(/[A-Z]/g, (character) => character.toLowerCase());
}
