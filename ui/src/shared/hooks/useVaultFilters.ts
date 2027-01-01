import { useEffect, useState } from "react";
import { useDebouncedSearch } from "./useDebouncedSearch";
import { useRememberFilter } from "../filterMemory";

/** Draft fields change freely; only an applied snapshot owns results and paging. */
export function useVaultFilters<F extends { sort: string }, P extends string>({
  initial, initialPage, memoryKey, preset: initialPreset, canApply, chooseApplyPreset,
}: {
  initial: F;
  initialPage: number;
  memoryKey: string;
  preset: P;
  canApply?: (filters: F) => boolean;
  chooseApplyPreset?: (filters: F, preset: P) => P;
}) {
  const [preset, setPreset] = useState(initialPreset);
  const [draft, setDraft] = useState(initial);
  const [applied, updateApplied] = useState(initial);
  const [page, updatePage] = useState(initialPage);
  useRememberFilter(memoryKey, applied);

  const apply = () => {
    if (canApply && !canApply(draft)) return;
    const nextPreset = chooseApplyPreset?.(draft, preset) ?? preset;
    setPreset(nextPreset);
    if (JSON.stringify(draft) !== JSON.stringify(applied)) updateApplied(draft);
    updatePage(1);
  };

  const debounce = useDebouncedSearch(() => {
    if (JSON.stringify(draft) !== JSON.stringify(applied)) apply();
  });

  const setFilter = <K extends keyof F>(key: K, value: F[K]) => {
    setDraft((previous) => ({ ...previous, [key]: value }));
    debounce.schedule();
  };
  const patchDraft = (patch: Partial<F>) => {
    setDraft((previous) => ({ ...previous, ...patch }));
    debounce.schedule();
  };

  // Category, page and sort keep the unsaved draft and apply immediately
  // to the last executed query; the pending edit retains its own deadline.
  const selectPreset = (category: P) => {
    setPreset(category);
    updatePage(1);
  };

  const setPage: typeof updatePage = (page) => {
    updatePage(page);
  };
  const setApplied: typeof updateApplied = (filters) => {
    debounce.cancel();
    updateApplied(filters);
  };

  const applySearch = () => {
    debounce.cancel();
    apply();
  };

  const applySort = (sort: F["sort"]) => {
    setDraft((previous) => ({ ...previous, sort }));
    updateApplied((previous) => ({ ...previous, sort }));
    updatePage(1);
  };

  const reset = (filters: F) => {
    debounce.cancel();
    setDraft(filters);
    updateApplied(filters);
    updatePage(1);
  };

  const restore = (filters: F, category: P) => {
    setPreset(category);
    reset(filters);
  };

  return { preset, selectPreset, draft, setFilter, patchDraft, applied, setApplied, page, setPage, applySearch, applySort, reset, restore };
}

/**
 * Local catalogue presets never send a server search. Callers supply stable search functions.
 *
 * The query a tab opens with is a visit, which may keep the page already held; every query
 * after it was asked for by the player and always searches.
 */
export function useVaultSearch<Q>(query: Q, local: boolean, search: (query: Q) => void, visit: (query: Q) => void) {
  const [opening] = useState(query);
  useEffect(() => {
    if (local) return;
    if (query === opening) visit(query);
    else search(query);
  }, [local, opening, query, search, visit]);
}
