import { useMemo, useRef, useState } from "react";
import { useDebouncedSearch, dateRangeInvalid, hasIncompleteSearchDraft } from "../../../shared/hooks/useDebouncedSearch";
import { Button } from "../../../design-system/Button";
import { ReplaySearchBar } from "../ReplaySearchBar";
import { SearchInput } from "../../../design-system/SearchPanel";
import { ReplayTagFilter } from "../ReplayTagsDialog";
import { allReplayTags } from "../../../shared/rules/replayNotes";
import { isoDaysAgo } from "../../../shared/replayQuery";
import { useAppStore } from "../../../store/store";
import { RangeSlider } from "../../../design-system/RangeSlider";
import { localGameModes, type LocalGameMode } from "./localGameModes";
import {
  EMPTY_LOCAL_REPLAY_QUERY,
  localReplayAdvancedFilterCount,
  type LocalReplayQuery,
} from "./localReplayQuery";
import { activeLocalReplayPreset, SHORT_GAME_MINUTES } from "../replayPresets";
import { ReplaySavedSearches, type SavedSearchEntry } from "../ReplaySavedSearches";
import {
  decodeLocalReplayPreset,
  encodeLocalReplayPreset,
  LOCAL_REPLAY_PRESET_LIST,
  localPresetSignature,
  presetsForList,
  summarizeLocalReplayPreset,
} from "../savedReplaySearches";
import type { MessageKey } from "../../../i18n";
import { useTranslation } from "../../../i18n/useTranslation";
import { ReplayFilterGroup, ReplayDateField } from "../ReplayFilterGroup";
import { ReplaySlotField } from "../SlotPositionsInfo";

const STATUS_OPTIONS: Array<{ value: LocalReplayQuery["status"]; label: MessageKey }> = [
  { value: "all", label: "replays.search.status.all" },
  { value: "complete", label: "replays.search.status.complete" },
  { value: "incomplete", label: "replays.search.status.incomplete" },
  { value: "legacy", label: "replays.search.status.legacy" },
  { value: "broken", label: "replays.search.status.broken" },
];

const MIN_RATING = -1000;
const MAX_RATING = 4000;

interface Props {
  initialQuery: LocalReplayQuery;
  self: string;
  featuredMods: string[];
  onSearch: (query: LocalReplayQuery) => void;
}

export function LocalReplaySearch({
  initialQuery,
  self,
  featuredMods,
  onSearch,
}: Props) {
  const { t } = useTranslation();
  const [draft, setForm] = useState(initialQuery);
  const form = { ...draft, sortBy: initialQuery.sortBy, sortDescending: initialQuery.sortDescending };
  const [advanced, setAdvanced] = useState(false);
  const formRef = useRef<HTMLFormElement>(null);
  const debounce = useDebouncedSearch(() => {
    if (JSON.stringify(form) !== JSON.stringify(initialQuery)) runSearch(form);
  });

  const replayNotes = useAppStore((state) => state.state.settings.social.replayNotes);
  const searchPresets = useAppStore((state) => state.state.settings.browsing.searchPresets);
  const tagOptions = useMemo(() => allReplayTags(replayNotes), [replayNotes]);
  const set = <K extends keyof LocalReplayQuery>(key: K, value: LocalReplayQuery[K]) =>
    { setForm((current) => ({ ...current, [key]: value })); debounce.schedule(); };

  const setRange = (low: number | null, high: number | null) =>
    { setForm((current) => ({ ...current, minRating: low, maxRating: high })); debounce.schedule(); };

  const runSearch = (query: LocalReplayQuery, checkDraft = true) => {
    debounce.cancel();
    if (dateRangeInvalid(query.after, query.before) || (checkDraft && hasIncompleteSearchDraft(formRef.current))) { setAdvanced(true); return; }
    onSearch(query);
  };
  const apply = (query: LocalReplayQuery) => {
    setForm(query);
    runSearch(query, false);
  };

  /**
   * A preset changes what it is about and leaves the rest of the form alone.
   *
   * The three of them used to be built from `EMPTY_LOCAL_REPLAY_QUERY`, so
   * pressing one after setting a map, a rating range and a status threw all of
   * it away. `player`, `exactPlayer` and `after` are the fields they disagree
   * about; each returns the ones it does not set to their default, so
   * switching between presets is still clean.
   */
  const applyPreset = (fields: Partial<LocalReplayQuery>) =>
    apply({
      ...form,
      player: EMPTY_LOCAL_REPLAY_QUERY.player,
      exactPlayer: EMPTY_LOCAL_REPLAY_QUERY.exactPlayer,
      playerSlot: EMPTY_LOCAL_REPLAY_QUERY.playerSlot,
      after: EMPTY_LOCAL_REPLAY_QUERY.after,
      ...fields,
    });

  const submit = (event: React.FormEvent) => {
    event.preventDefault();
    runSearch(form);
  };

  const allFilterCount = localReplayAdvancedFilterCount(form);
  const hiddenFilterCount = allFilterCount - Number(form.gameMode !== "") - Number(form.exactPlayer !== EMPTY_LOCAL_REPLAY_QUERY.exactPlayer);
  const mobileFilterCount = allFilterCount + Number(Boolean(form.map.trim())) + Number(Boolean(form.replayId.trim()));
  const preset = activeLocalReplayPreset(form, self);
  const savedEntries: SavedSearchEntry<LocalReplayQuery>[] = [];
  for (const saved of presetsForList(searchPresets, LOCAL_REPLAY_PRESET_LIST)) {
    const decoded = decodeLocalReplayPreset(saved.query);
    if (!decoded) continue;
    savedEntries.push({
      name: saved.name,
      saved: saved.query,
      summary: summarizeLocalReplayPreset(decoded),
      signature: localPresetSignature(decoded),
      value: decoded,
    });
  }

  const canClear = Boolean(form.player || form.map || form.replayId || allFilterCount
    || initialQuery.player || initialQuery.map || initialQuery.replayId || localReplayAdvancedFilterCount(initialQuery));
  const reset = () => apply({ ...EMPTY_LOCAL_REPLAY_QUERY, sortBy: form.sortBy, sortDescending: form.sortDescending });

  return (
    <ReplaySearchBar
      formRef={formRef}
      form={form}
      invalid={dateRangeInvalid(form.after, form.before)}
      set={set}
      onSubmit={submit}
      expanded={advanced}
      onToggle={() => setAdvanced((current) => !current)}
      count={hiddenFilterCount}
      mobileCount={mobileFilterCount}
      onExactPlayerChange={(value) => set("exactPlayer", value)}
      gameMode={(
        <label className="replay-query-mode-select">
          <span className="search-panel-label">{t("replays.search.gameMode")}</span>
          <select className="search-panel-control" aria-label={t("replays.search.gameMode")} value={form.gameMode} onChange={(event) => set("gameMode", event.target.value as LocalGameMode)}>
            {localGameModes().map((mode) => <option value={mode.id} key={mode.id}>{mode.label}</option>)}
          </select>
        </label>
      )}
      onClear={canClear ? reset : undefined}
      scopes={(
        <>
          <Button
            type="button"
            className={preset !== "own" ? "active" : ""}
            aria-pressed={preset !== "own"}
            onClick={() => applyPreset({})}
          >
            {t("replays.search.preset.newest")}
          </Button>
          <Button
            type="button"
            className={preset === "own" ? "active" : ""}
            aria-pressed={preset === "own"}
            disabled={!self}
            onClick={() => applyPreset({ player: self, exactPlayer: true })}
          >
            {t("replays.search.preset.myReplays")}
          </Button>
          <span className="spacer" />
          <ReplaySavedSearches
            shortcut={{ label: t("replays.search.preset.lastYear"), run: () => applyPreset({ after: isoDaysAgo(365) }) }}
            list={LOCAL_REPLAY_PRESET_LIST}
            entries={savedEntries}
            currentSignature={localPresetSignature(form)}
            encodeCurrent={() => encodeLocalReplayPreset(form)}
            saveBlockedReason={dateRangeInvalid(form.after, form.before) ? t("designSystem.dateRange.order") : undefined}
            onApply={apply}
          />
        </>
      )}
    >
      <div className="replay-filter-groups">
        <ReplayFilterGroup group="match">
          <ReplayDateField from={form.after} to={form.before} onFromChange={(value) => set("after", value)} onToChange={(value) => set("before", value)} />
          <SearchInput label={t("replays.search.gameTitle")} value={form.title} onChange={(event) => set("title", event.target.value)} />
          <SearchInput label={t("replays.search.mod")} list="local-replay-mod-options" value={form.mod} onChange={(event) => set("mod", event.target.value)} />
          <datalist id="local-replay-mod-options">
            {featuredMods.map((mod) => <option value={mod} key={mod} />)}
          </datalist>
          <SearchInput label={t("replays.search.simMod")} value={form.simMod} onChange={(event) => set("simMod", event.target.value)} />
          <label className="search-panel-check replay-filter-check" title={t("replays.search.hideShortHint", { minutes: SHORT_GAME_MINUTES })}>
            <input type="checkbox" checked={form.minDurationMinutes === SHORT_GAME_MINUTES} onChange={(event) => set("minDurationMinutes", event.target.checked ? SHORT_GAME_MINUTES : null)} />
            {t("replays.search.hideShort")}
          </label>
        </ReplayFilterGroup>

        <ReplayFilterGroup group="players">
          <RangeSlider label={t("replays.search.rating")} min={MIN_RATING} max={MAX_RATING} step={50} low={form.minRating} high={form.maxRating} onChange={setRange} />
          <ReplaySlotField value={form.playerSlot} onChange={(slot) => set("playerSlot", slot)} />
        </ReplayFilterGroup>

        <ReplayFilterGroup group="replay">
          <div className="replay-filter-related">
            <label className="search-panel-field">
              <span className="search-panel-label">{t("replays.search.status")}</span>
              <select className="search-panel-control" value={form.status} onChange={(event) => set("status", event.target.value as LocalReplayQuery["status"])}>
                {STATUS_OPTIONS.map((option) => <option value={option.value} key={option.value}>{t(option.label)}</option>)}
              </select>
            </label>
            <label className="search-panel-check">
              <input type="checkbox" checked={form.onlyWatchable} onChange={(event) => set("onlyWatchable", event.target.checked)} />
              {t("replays.search.watchableOnly")}
            </label>
          </div>
          <SearchInput label={t("replays.search.recorder")} value={form.recorder} onChange={(event) => set("recorder", event.target.value)} />
          <SearchInput label={t("replays.search.noteOrTag")} value={form.note} onChange={(event) => set("note", event.target.value)} />
          <ReplayTagFilter options={tagOptions} selected={form.tags} onChange={(tags) => set("tags", tags)} />
        </ReplayFilterGroup>
      </div>
    </ReplaySearchBar>
  );
}
