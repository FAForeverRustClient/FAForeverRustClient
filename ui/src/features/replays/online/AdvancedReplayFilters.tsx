import { useId } from "react";
import { Button } from "../../../design-system/Button";
import type { ReplayQuery } from "../../../ipc/bindings";
import { MultiSelect, type MultiSelectOption } from "../../../design-system/MultiSelect";
import { ReplayTagFilter } from "../ReplayTagsDialog";
import { RangeSlider } from "../../../design-system/RangeSlider";
import { SearchInput } from "../../../design-system/SearchPanel";
import { factionOptions } from "../../../shared/factions";
import { kilometres } from "../../../shared/mapPresentation";
import type { MessageKey } from "../../../i18n";
import { useTranslation } from "../../../i18n/useTranslation";
import { ReplaySlotField } from "../SlotPositionsInfo";
import { NumberRangeFields, integerRangeError } from "../../../design-system/NumberRangeFields";
import { ReplayFilterGroup, ReplayDateField } from "../ReplayFilterGroup";
import { ALL_TIME_AFTER, COOP_FEATURED_MOD, isRecentBound, isoDaysAgo } from "../../../shared/replayQuery";

/** The host dialog's game types, in its order. */
const GAME_TYPES: { id: string; label: MessageKey }[] = [
  { id: "faf", label: "lobby.host.mod.faf" },
  { id: "fafbeta", label: "lobby.host.mod.fafbeta" },
  { id: "fafdevelop", label: "lobby.host.mod.fafdevelop" },
  { id: "nomads", label: "lobby.host.mod.nomads" },
];

import { SHORT_GAME_MINUTES } from "../replayPresets";

export type ReplayFilterCategory = "match" | "players" | "map" | "replay";
const CATEGORIES: readonly [ReplayFilterCategory, MessageKey][] = [
  ["match", "replays.filters.group.match"], ["players", "replays.filters.group.players"],
  ["map", "replays.filters.group.map"], ["replay", "replays.filters.group.replay"],
];

/** Explicit hidden filters only, counted once each in the owning category. */
export function replayCategoryCounts(q: ReplayQuery): Record<ReplayFilterCategory, number> {
  return {
    match: [q.featuredMods.some((mod) => mod !== COOP_FEATURED_MOD), q.victoryConditions.length > 0,
      (isRecentBound(q.after) && q.after !== isoDaysAgo(365)) || q.before !== "", q.title.trim() !== "", q.host !== "",
      (q.minDurationMinutes !== null && q.minDurationMinutes !== SHORT_GAME_MINUTES) || q.maxDurationMinutes !== null].filter(Boolean).length,
    players: [q.minRating !== null || q.maxRating !== null, q.minPlayers !== null || q.maxPlayers !== null,
      q.mapMinPlayers !== null || q.mapMaxPlayers !== null, q.playerSlot != null, q.factions.length > 0].filter(Boolean).length,
    map: [q.mapMinSizeKm !== null || q.mapMaxSizeKm !== null, q.mapAuthor !== "", q.rankedMapOnly].filter(Boolean).length,
    replay: [q.minReviewScore !== null || q.maxReviewScore !== null, (q.replayIds ?? []).length > 0].filter(Boolean).length,
  };
}

const MIN_RATING = -1000;
const MAX_RATING = 4000;
const MAX_DURATION_MINUTES = 60;
const MAX_MAP_SIZE_KM = 40;
const MAX_MAP_PLAYERS = 16;

export function replayCountRangeErrors(form: ReplayQuery) {
  return {
    playerCount: integerRangeError(form.minPlayers, form.maxPlayers, 1, MAX_MAP_PLAYERS),
    mapSlots: integerRangeError(form.mapMinPlayers, form.mapMaxPlayers, 2, MAX_MAP_PLAYERS),
  };
}

const VICTORY_OPTION_KEYS: { value: string; label: MessageKey }[] = [
  { value: "DEMORALIZATION", label: "replays.filters.victory.assassination" },
  { value: "DOMINATION", label: "replays.filters.victory.supremacy" },
  { value: "ERADICATION", label: "replays.filters.victory.annihilation" },
  { value: "SANDBOX", label: "replays.filters.victory.sandbox" },
];

interface Props {
  form: ReplayQuery;
  /** Featured mod technical names from the API, for the mod filter below. */
  featuredMods: string[];
  set: <K extends keyof ReplayQuery>(key: K, value: ReplayQuery[K]) => void;
  setRange: (
    lowKey: keyof ReplayQuery,
    highKey: keyof ReplayQuery,
    low: number | null,
    high: number | null,
  ) => void;
  /** Every tag the reader has put on a replay (#324). */
  tagOptions: string[];
  selectedTags: string[];
  onTags: (tags: string[]) => void;
  category: ReplayFilterCategory;
  onCategory: (category: ReplayFilterCategory) => void;
  invalidDraftCategory?: ReplayFilterCategory;
}

export function ReplayGameTypeField({ form, featuredMods, set }: Pick<Props, "form" | "featuredMods" | "set">) {
  const { t } = useTranslation();
  // The host dialog's four, in its order, less any the vault does not list:
  // a type the vault has no games of is a filter that can only come back
  // empty. Until the list has loaded all four are offered.
  const gameTypeOptions: MultiSelectOption[] = GAME_TYPES
    .filter((type) => featuredMods.length === 0 || featuredMods.includes(type.id))
    .map((type) => ({ value: type.id, label: t(type.label) }));
  // The picker writes the one `featuredMods` list the query carries, keeping
  // what else is in it: the game-mode picker beside it puts co-op there.
  const pickFeatured = (picked: string[]) => {
    const own = new Set(gameTypeOptions.map((option) => option.value));
    set("featuredMods", [...form.featuredMods.filter((mod) => !own.has(mod)), ...picked]);
  };
  const picked = form.featuredMods.filter((mod) => gameTypeOptions.some((option) => option.value === mod));
  return (
    <>
      {/* "Game type" is what a game is, and the host dialog's four are all
          there are: FAF, its beta and develop balances, and Nomads (#343).
          The vault's other featured mods (Phantom-X, Murderparty and the
          like) are not offered: searching for them turned up no replays, and
          a filter that only comes back empty is worse than none. Sim mods
          such as Total Mayhem cannot be filtered on at all: the vault does
          not record which ones a game ran with. */}
      <div className="vault-field vault-search-mode search-panel-field">
        <MultiSelect
          label={t("lobby.host.gameType")}
          options={gameTypeOptions}
          selected={picked}
          onChange={pickFeatured}
        />
      </div>
    </>
  );
}

/**
 * How many replays a page holds, on the results line beside the view switch.
 *
 * It was a field of the search form, where it wrapped onto a row of its own on
 * most windows, and it is not a filter: it changes how the same results are
 * cut into pages. So it applies at once, to the search already on screen.
 */
export function ReplayPageSize({ value, onChange }: { value: number; onChange: (size: number) => void }) {
  const { t } = useTranslation();
  return (
    <label className="online-replay-page-size">
      <span className="muted">{t("replays.filters.resultsShort")}</span>
      <select
        className="vault-input"
        aria-label={t("replays.filters.resultsPerPage")}
        title={t("replays.filters.resultsPerPage")}
        value={value}
        onChange={(e) => onChange(Number(e.target.value))}
      >
        {/* 100 is the ceiling because it is the API's: a larger
            `page[size]` is rewritten server side without a word about it,
            so "200 per page" returned 100 rows and made the second half of
            every result set unreachable, the pager still counting in
            200s. */}
        {[25, 50, 100].map((size) => (
          <option key={size} value={size}>
            {size}
          </option>
        ))}
      </select>
    </label>
  );
}

export function AdvancedReplayFilters({ form, featuredMods, set, setRange, tagOptions, selectedTags, onTags, category, onCategory, invalidDraftCategory }: Props) {
  const { t } = useTranslation();
  const prefix = useId();
  const counts = replayCategoryCounts(form);
  const victoryOptions: MultiSelectOption[] = VICTORY_OPTION_KEYS.map(
    (option) => ({ value: option.value, label: t(option.label) }),
  );
  const boundsLabels = { lowLabel: t("maps.view.slots.min"), highLabel: t("maps.view.slots.max") };
  const errors = replayCountRangeErrors(form);
  const errorMessage = (error: "bounds" | "order" | null, min: number) => error === "bounds"
    ? t("replays.filters.countBounds", { min, max: MAX_MAP_PLAYERS })
    : error === "order" ? t("replays.filters.countOrder") : undefined;
  return (
    <div className="replay-filter-groups replay-filter-groups-online">
      <div className="search-panel-secondary replay-filter-tabs" role="group" aria-label={t("replays.search.moreFilters")}>
        {CATEGORIES.map(([key, label]) => (
          <Button key={key} className={category === key ? "active" : ""} aria-pressed={category === key} aria-controls={`${prefix}-${key}`} onClick={() => onCategory(key)}>
            {t(label)}{counts[key] > 0 && ` (${counts[key]})`}
          </Button>
        ))}
      </div>
      <ReplayFilterGroup group="match" hideHeading hidden={category !== "match"} panelId={`${prefix}-match`}>
        <ReplayGameTypeField form={form} featuredMods={featuredMods} set={set} />
        <MultiSelect label={t("replays.filters.victoryCondition")} options={victoryOptions} selected={form.victoryConditions} onChange={(value) => set("victoryConditions", value)} />
        <ReplayDateField from={form.after === ALL_TIME_AFTER ? "" : form.after} to={form.before} onFromChange={(value) => set("after", value)} onToChange={(value) => set("before", value)}>
          <label className="search-panel-check" title={t("replays.search.recentOnlyHint")}>
            <input type="checkbox" checked={form.after === isoDaysAgo(365)} onChange={(event) => set("after", event.target.checked ? isoDaysAgo(365) : ALL_TIME_AFTER)} />
            {t("replays.search.recentOnly")}
          </label>
        </ReplayDateField>

        <div className="replay-filter-match-tail">
          <div className="replay-filter-pair replay-filter-game-meta">
            <SearchInput label={t("replays.search.gameTitle")} value={form.title} title={t("replays.search.titleTooltip")} onChange={(event) => set("title", event.target.value)} />
            <SearchInput label={t("replays.filters.host")} value={form.host} onChange={(event) => set("host", event.target.value)} />
          </div>
          <RangeSlider
            label={t("replays.filters.duration")}
            min={0}
            max={MAX_DURATION_MINUTES}
            step={1}
            low={form.minDurationMinutes}
            high={form.maxDurationMinutes}
            format={(value) => `${value} min`}
            onChange={(low, high) => setRange("minDurationMinutes", "maxDurationMinutes", low, high)}
          />
        </div>
      </ReplayFilterGroup>

      <ReplayFilterGroup group="players" hideHeading hidden={category !== "players"} panelId={`${prefix}-players`}>
        <RangeSlider label={t("replays.search.ratingPerPlayer")} min={MIN_RATING} max={MAX_RATING} step={50} low={form.minRating} high={form.maxRating} onChange={(low, high) => setRange("minRating", "maxRating", low, high)} />
        <div className="replay-filter-pair replay-filter-counts">
          <NumberRangeFields label={t("replays.filters.playerCount")} {...boundsLabels} min={1} max={MAX_MAP_PLAYERS} low={form.minPlayers} high={form.maxPlayers} onLow={(value) => set("minPlayers", value)} onHigh={(value) => set("maxPlayers", value)} constrainOrder errorMessage={errorMessage(errors.playerCount, 1)} />
          <NumberRangeFields label={t("replays.filters.mapSlots")} {...boundsLabels} min={2} max={MAX_MAP_PLAYERS} low={form.mapMinPlayers} high={form.mapMaxPlayers} onLow={(value) => set("mapMinPlayers", value)} onHigh={(value) => set("mapMaxPlayers", value)} constrainOrder errorMessage={errorMessage(errors.mapSlots, 2)} />
        </div>
        <div className="replay-filter-pair replay-filter-slot-faction">
          <ReplaySlotField value={form.playerSlot ?? null} onChange={(slot) => set("playerSlot", slot)} />
          <MultiSelect label={t("replays.filters.faction")} options={factionOptions()} selected={form.factions.map(String)} onChange={(value) => set("factions", value.map(Number))} />
        </div>
        {hasLocalFilter(form) && <p className="muted vault-search-note">{t("replays.filters.localFilterNote")}</p>}
      </ReplayFilterGroup>

      <ReplayFilterGroup group="map" hideHeading hidden={category !== "map"} panelId={`${prefix}-map`}>
        <div className="replay-filter-pair replay-filter-map-meta">
          <RangeSlider label={t("replays.filters.mapSize")} min={0} max={MAX_MAP_SIZE_KM} step={1} low={form.mapMinSizeKm} high={form.mapMaxSizeKm} format={kilometres} onChange={(low, high) => setRange("mapMinSizeKm", "mapMaxSizeKm", low, high)} />
          <SearchInput label={t("replays.filters.mapAuthor")} value={form.mapAuthor} onChange={(event) => set("mapAuthor", event.target.value)} />
        </div>
        <label className="search-panel-check replay-filter-check">
          <input type="checkbox" checked={form.rankedMapOnly} onChange={(event) => set("rankedMapOnly", event.target.checked)} />
          {t("replays.filters.rankedMapsOnly")}
        </label>
      </ReplayFilterGroup>

      <ReplayFilterGroup group="replay" hideHeading hidden={category !== "replay"} panelId={`${prefix}-replay`}>
        <div className="replay-filter-pair replay-filter-replay-meta">
          <RangeSlider label={t("replays.filters.reviewScore")} min={0} max={5} step={0.5} low={form.minReviewScore} high={form.maxReviewScore} format={(value) => `${value}?`} onChange={(low, high) => setRange("minReviewScore", "maxReviewScore", low, high)} />
          <ReplayTagFilter options={tagOptions} selected={selectedTags} onChange={onTags} />
        </div>
      </ReplayFilterGroup>

      {invalidDraftCategory === category && <span className="search-number-range-error" role="status">{t("replays.filters.invalidDraft")}</span>}
    </div>
  );
}

/** Mirrors `ReplayQuery::has_local_filter`: the API cannot count players in a match. */
function hasLocalFilter(q: ReplayQuery): boolean {
  return q.minPlayers !== null || q.maxPlayers !== null;
}
