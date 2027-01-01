// Changes to the result order and page operate on the last executed query.
// Keep unsubmitted text and filters in this form until the next search.
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type MutableRefObject } from "react";
import { useDebouncedSearch, dateRangeInvalid } from "../../../shared/hooks/useDebouncedSearch";
import type { RatingLeaderboard, ReplayQuery } from "../../../ipc/bindings";
import { Button } from "../../../design-system/Button";
import { ReplaySearchBar } from "../ReplaySearchBar";
import {
  advancedReplayFilterCount,
  ALL_TIME_AFTER,
  EMPTY_REPLAY_QUERY,
  isoDaysAgo,
} from "../../../shared/replayQuery";
import { AdvancedReplayFilters, replayCategoryCounts, replayCountRangeErrors, type ReplayFilterCategory } from "./AdvancedReplayFilters";
import { replayGameModes, selectedGameModes, withGameModes } from "./replayGameModes";
import { activeReplayPreset, SHORT_GAME_MINUTES } from "../replayPresets";
import { ReplaySavedSearches, type SavedSearchEntry } from "../ReplaySavedSearches";
import {
  decodeOnlineReplayPreset,
  type DecodedOnlineReplayPreset,
  encodeOnlineReplayPreset,
  ONLINE_REPLAY_PRESET_LIST,
  onlinePresetSignature,
  presetsForList,
  summarizeOnlineReplayPreset,
} from "../savedReplaySearches";
import { FriendReplayPicker } from "./FriendReplayPicker";
import { MultiSelect } from "../../../design-system/MultiSelect";
import { useAppStore } from "../../../store/store";
import { allReplayTags, gameReplayNotes, replayIdsTagged } from "../../../shared/rules/replayNotes";
import "../../../design-system/search-panel.css";
import { useTranslation } from "../../../i18n/useTranslation";

/** The Java client's show-room categories, as one-click presets. */
type Preset = "newest" | "highestRated" | "own";

interface Props {
  /** Featured mod technical names from the API. */
  featuredMods: string[];
  /**
   * The API's rating boards, which are what a replay's rating changes name.
   * Not the league list: those are a different resource with different
   * technical names, and a search for one of those matches nothing.
   */
  leaderboards: RatingLeaderboard[];
  /** Logged-in player, for the "My replays" preset. */
  self: string;
  /** Logins from `social.friends`, for the friends picker beside it. */
  friends: string[];
  /** Executed query (or the first query about to execute) when this form mounts. */
  initialQuery: ReplayQuery;
  onSearch: (query: ReplayQuery) => void;
  latestOrder?: () => Pick<ReplayQuery, "sortBy" | "sortDescending" | "pageSize">;
  cancelPendingRef?: MutableRefObject<(() => void) | null>;
}

/** A query's filters, without the result order or pagination. */
function filtersKey(query: ReplayQuery): string {
  return JSON.stringify({ ...query, page: 0, pageSize: 0, sortBy: undefined, sortDescending: undefined });
}

export function VaultSearch({ featuredMods, leaderboards, self, friends, initialQuery, onSearch, latestOrder, cancelPendingRef }: Props) {
  const { t } = useTranslation();
  const [form, setForm] = useState<ReplayQuery>(initialQuery);
  // The tags picked in the filters, kept beside the form because the query
  // only carries what they stand for: the ids of the games tagged with them.
  const [pickedTags, setPickedTags] = useState<string[]>([]);
  const replayNotes = useAppStore((state) => state.state.settings.social.replayNotes);
  const searchPresets = useAppStore((state) => state.state.settings.browsing.searchPresets);
  // Only the tags on games: a tag that is only on files without a game id
  // stands for no game the vault could be asked for, and picking it would
  // search everything instead.
  const tagOptions = useMemo(() => allReplayTags(gameReplayNotes(replayNotes)), [replayNotes]);
  // Shown only while the ids they produced are still in the form, so a
  // cleared or preset search does not keep claiming a tag filter.
  const selectedTags = (form.replayIds ?? []).length > 0 ? pickedTags : [];
  const pickTags = (tags: string[]) => {
    debounce.schedule();
    setPickedTags(tags);
    setForm((current) => ({ ...current, replayIds: replayIdsTagged(replayNotes, tags), page: 1 }));
  };
  const [advanced, setAdvanced] = useState(false);
  const [category, setCategory] = useState<ReplayFilterCategory>("match");
  const [invalidDraftCategory, setInvalidDraftCategory] = useState<ReplayFilterCategory>();
  const [advancedDraftVersion, setAdvancedDraftVersion] = useState(0);

  // Only when the executed query really changed, not every time the parent
  // hands over a fresh object with the same contents in it. The memo upstream
  // rebuilds `initialQuery` whenever anything it depends on moves, and this
  // effect used to answer that by throwing away whatever was half typed into
  // the form: set a rating range, have the store update for an unrelated
  // reason, watch the slider snap back.
  //
  // Nor when only the paging moved. Turning a page or changing the results per
  // page re-runs the executed query, and resetting the form to it threw away
  // filters the user had set but not searched for yet.
  const formRef = useRef<HTMLFormElement>(null);
  const ownSentFilters = useRef<string | null>(null);
  const debounce = useDebouncedSearch(() => {
    if (filtersKey(form) !== (ownSentFilters.current ?? appliedFilters.current)) runSearch({ ...form, ...latestOrder?.(), page: 1 });
  });
  const cancelPending = debounce.cancel;
  useLayoutEffect(() => {
    if (!cancelPendingRef) return;
    cancelPendingRef.current = cancelPending;
    return () => { cancelPendingRef.current = null; };
  }, [cancelPendingRef, cancelPending]);
  const appliedQuery = useRef(JSON.stringify(initialQuery));
  const appliedFilters = useRef(filtersKey(initialQuery));
  useEffect(() => {
    const incoming = JSON.stringify(initialQuery);
    if (incoming === appliedQuery.current) return;
    appliedQuery.current = incoming;
    const incomingFilters = filtersKey(initialQuery);
    if (incomingFilters === appliedFilters.current || incomingFilters === ownSentFilters.current) {
      appliedFilters.current = incomingFilters;
      if (incomingFilters === ownSentFilters.current) ownSentFilters.current = null;
      setForm((current) => ({
        ...current,
        pageSize: initialQuery.pageSize,
        sortBy: initialQuery.sortBy,
        sortDescending: initialQuery.sortDescending,
      }));
      return;
    }
    cancelPending();
    ownSentFilters.current = null;
    appliedFilters.current = incomingFilters;
    setForm(initialQuery);
  }, [initialQuery, cancelPending]);

  // `page` is not part of the form: a new search always starts at page 1, and
  // paging is driven from the executed query instead.
  const set = <K extends keyof ReplayQuery>(key: K, value: ReplayQuery[K]) =>
    { setInvalidDraftCategory(undefined); setForm((f) => ({ ...f, [key]: value, page: 1 })); debounce.schedule(); };

  const setRange = (
    lowKey: keyof ReplayQuery,
    highKey: keyof ReplayQuery,
    low: number | null,
    high: number | null,
  ) => { setInvalidDraftCategory(undefined); setForm((f) => ({ ...f, [lowKey]: low, [highKey]: high, page: 1 })); debounce.schedule(); };

  const runSearch = (query: ReplayQuery, checkDraft = true) => {
    debounce.cancel();
    const invalidCounts = Object.values(replayCountRangeErrors(query)).some(Boolean);
    const invalidDate = dateRangeInvalid(query.after === ALL_TIME_AFTER ? "" : query.after, query.before);
    const invalidInput = checkDraft ? formRef.current?.querySelector('[data-search-draft-invalid="true"], input:invalid') : null;
    if (invalidCounts || invalidDate || invalidInput) {
      const target = invalidDate ? "match" : invalidCounts ? "players" : invalidInput?.closest<HTMLElement>("[data-replay-category]")?.dataset.replayCategory as ReplayFilterCategory | undefined;
      setCategory(target ?? category);
      setInvalidDraftCategory(!invalidDate && !invalidCounts ? target ?? category : undefined);
      setAdvanced(true);
      return;
    }
    setInvalidDraftCategory(undefined);
    ownSentFilters.current = filtersKey(query);
    onSearch(query);
  };
  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    runSearch({ ...form, page: 1 });
  };

  const reset = () => {
    setPickedTags([]);
    setAdvancedDraftVersion((version) => version + 1);
    setCategory("match");
    const query = { ...EMPTY_REPLAY_QUERY, sortBy: form.sortBy, sortDescending: form.sortDescending, pageSize: form.pageSize };
    setForm(query);
    runSearch(query, false);
  };

  /**
   * A preset changes what it is about and leaves everything else alone.
   *
   * It used to rebuild the whole query from `EMPTY_REPLAY_QUERY`, so pressing
   * "All replays" after setting a rating range, a map and three factions threw
   * all of it away. The fields below are the ones the presets disagree
   * about; each preset sets its own and returns the others to their default,
   * so switching between them is still clean, and a map filter set beforehand
   * survives.
   */
  const applyPreset = (preset: Preset) => {
    const base: ReplayQuery = {
      ...form,
      player: EMPTY_REPLAY_QUERY.player,
      exactPlayer: EMPTY_REPLAY_QUERY.exactPlayer,
      // The slot narrows the name, so it goes where the name goes.
      playerSlot: EMPTY_REPLAY_QUERY.playerSlot,
      minReviewScore: EMPTY_REPLAY_QUERY.minReviewScore,
      after: EMPTY_REPLAY_QUERY.after,
      page: 1,
    };
    const query: ReplayQuery =
      preset === "own"
        ? {
            ...base,
            player: self,
            exactPlayer: true,
            // Explicit, for the same reason `personalReplayQuery` is: one
            // year, shown in the date field and switched off with "Recent
            // only". Left empty, an exact login would search all of history.
            after: isoDaysAgo(365),
          }
        : preset === "highestRated"
          ? {
              ...base,
              sortBy: "reviewScore",
              sortDescending: true,
              minReviewScore: 4,
              // An explicit bound, from when the backend silently floored a
              // filtered search to three months: almost nobody reviews a
              // replay, so "best reviewed" was really "best reviewed since
              // May" and returned a handful of results. The backend floors
              // nothing now; three years keeps the preset about the recent
              // game, and the date shows up in the form.
              after: isoDaysAgo(365 * 3),
            }
          : base;
    setForm(query);
    runSearch(query);
  };

  const gameModes = replayGameModes(leaderboards);
  const rangeErrors = replayCountRangeErrors(form);
  const invalidCounts = Boolean(rangeErrors.playerCount || rangeErrors.mapSlots);
  const invalidCountMessage = rangeErrors.playerCount === "bounds"
    ? t("replays.filters.countBounds", { min: 1, max: 16 })
    : rangeErrors.mapSlots === "bounds" ? t("replays.filters.countBounds", { min: 2, max: 16 })
      : invalidCounts ? t("replays.filters.countOrder") : undefined;
  const allFilterCount = advancedReplayFilterCount(form);
  const hiddenFilterCount = Object.values(replayCategoryCounts(form)).reduce((total, count) => total + count, 0);
  const mobileFilterCount = allFilterCount + Number(Boolean(form.map.trim())) + Number(Boolean(form.replayId.trim()));
  const preset = activeReplayPreset(form, self);
  const savedEntries: SavedSearchEntry<DecodedOnlineReplayPreset>[] = [];
  for (const saved of presetsForList(searchPresets, ONLINE_REPLAY_PRESET_LIST)) {
    const decoded = decodeOnlineReplayPreset(saved.query, replayNotes, form.pageSize);
    if (!decoded) continue;
    savedEntries.push({
      name: saved.name,
      saved: saved.query,
      summary: summarizeOnlineReplayPreset(decoded, leaderboards),
      signature: onlinePresetSignature(decoded.query, decoded.tags),
      value: decoded,
    });
  }

  const canClear = Boolean(form.player || form.map || form.replayId || allFilterCount
    || initialQuery.player || initialQuery.map || initialQuery.replayId || advancedReplayFilterCount(initialQuery));

  return (
    <ReplaySearchBar
      formRef={formRef}
      keepAdvancedMounted
      form={form}
      set={set}
      onSubmit={submit}
      expanded={advanced}
      onToggle={() => setAdvanced((current) => !current)}
      count={hiddenFilterCount}
      mobileCount={mobileFilterCount}
      invalid={invalidCounts || dateRangeInvalid(form.after === ALL_TIME_AFTER ? "" : form.after, form.before)}
      onExactPlayerChange={(value) => set("exactPlayer", value)}
      quickFilters={(
        <>
          <label className="search-panel-check" title={t("replays.search.hideShortHint", { minutes: SHORT_GAME_MINUTES })}>
            <input type="checkbox" checked={form.minDurationMinutes === SHORT_GAME_MINUTES} onChange={(event) => set("minDurationMinutes", event.target.checked ? SHORT_GAME_MINUTES : null)} />
            {t("replays.search.hideShort")}
          </label>
          <label className="search-panel-check">
            <input type="checkbox" checked={form.onlyRanked} onChange={(event) => set("onlyRanked", event.target.checked)} />
            {t("replays.filters.rankedGamesOnly")}
          </label>
        </>
      )}
      gameMode={(
        <MultiSelect
          layout="inline"
          label={t("replays.search.gameMode")}
          anyLabel={t("replays.search.mode.any")}
          options={gameModes.map((mode) => ({ value: mode.id, label: mode.label }))}
          selected={selectedGameModes(form)}
          onChange={(modes) => { setForm((current) => withGameModes(current, modes)); debounce.schedule(); }}
        />
      )}
      onClear={canClear ? reset : undefined}
      scopes={(
        <>
          <Button
            type="button"
            className={preset !== "own" ? "active" : ""}
            aria-pressed={preset !== "own"}
            onClick={() => applyPreset("newest")}
          >
            {t("replays.search.preset.newest")}
          </Button>
          <Button
            type="button"
            className={preset === "own" ? "active" : ""}
            aria-pressed={preset === "own"}
            disabled={!self}
            onClick={() => applyPreset("own")}
          >
            {t("replays.search.preset.myReplays")}
          </Button>
          {/* Beside "My replays", because it is the same scope for somebody
              else. Typing a full FAF login by hand every time was the whole
              complaint. See `FriendReplayPicker`. */}
          <FriendReplayPicker
            friends={friends}
            current={form.player}
            onPick={(login) => {
              const query: ReplayQuery = {
                ...form,
                player: login,
                exactPlayer: true,
                // The same explicit, visible bound "My replays" sets, which
                // "Recent only" switches off.
                after: isoDaysAgo(365),
                page: 1,
              };
              setForm(query);
              runSearch(query);
            }}
          />
          <span className="spacer" />
          <ReplaySavedSearches
            shortcut={{ label: t("replays.search.preset.bestReviewed"), run: () => applyPreset("highestRated") }}
            list={ONLINE_REPLAY_PRESET_LIST}
            entries={savedEntries}
            currentSignature={onlinePresetSignature(form, selectedTags)}
            encodeCurrent={() => encodeOnlineReplayPreset(form, selectedTags)}
            saveBlockedReason={invalidCountMessage ?? (dateRangeInvalid(form.after === ALL_TIME_AFTER ? "" : form.after, form.before) ? t("designSystem.dateRange.order") : undefined)}
            onApply={({ query, tags }) => {
              setPickedTags(tags);
              setAdvancedDraftVersion((version) => version + 1);
              setForm(query);
              runSearch(query, false);
            }}
          />
        </>
      )}
    >
      <AdvancedReplayFilters
        key={advancedDraftVersion}
        form={form}
        featuredMods={featuredMods}
        set={set}
        setRange={setRange}
        tagOptions={tagOptions}
        selectedTags={selectedTags}
        onTags={pickTags}
        category={category}
        onCategory={setCategory}
        invalidDraftCategory={invalidDraftCategory}
      />
    </ReplaySearchBar>
  );
}
