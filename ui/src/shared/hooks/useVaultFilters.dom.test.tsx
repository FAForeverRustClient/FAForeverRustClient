// @vitest-environment happy-dom
import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useVaultFilters, useVaultSearch } from "./useVaultFilters";

vi.mock("../../ipc/client");
afterEach(cleanup);
type Filter = { search: string; sort: "rating" | "name" };

describe("shared vault filter ownership", () => {
  it("keeps draft edits through paging and sort changes until explicitly applied", () => {
    const { result } = renderHook(() => useVaultFilters<Filter, "all" | "recommended">({
      initial: { search: "old", sort: "rating" }, initialPage: 3,
      memoryKey: "test.vault", preset: "recommended",
    }));
    act(() => result.current.setFilter("search", "new"));
    expect(result.current.applied.search).toBe("old");
    act(() => result.current.applySort("name"));
    expect(result.current.draft.search).toBe("new");
    expect(result.current.applied).toEqual({ search: "old", sort: "name" });
    expect(result.current.page).toBe(1);
    act(() => result.current.setPage(2));
    expect(result.current.applied.search).toBe("old");
    act(() => result.current.applySearch());
    expect(result.current.applied.search).toBe("new");
    expect(result.current.page).toBe(1);
  });

  it("preserves a restored sort on mount and resets every field together", () => {
    const { result } = renderHook(() => useVaultFilters<Filter, "all" | "recommended">({
      initial: { search: "saved", sort: "name" }, initialPage: 2,
      memoryKey: "test.vault.reset", preset: "recommended",
    }));
    expect(result.current.applied.sort).toBe("name");
    act(() => result.current.selectPreset("all"));
    expect(result.current.preset).toBe("all");
    expect(result.current.page).toBe(1);
    act(() => result.current.selectPreset("recommended"));
    expect(result.current.draft.sort).toBe("name");
    expect(result.current.applied.sort).toBe("name");
    act(() => result.current.reset({ search: "", sort: "rating" }));
    expect(result.current.applied).toEqual(result.current.draft);
    expect(result.current.applied.search).toBe("");
    expect(result.current.page).toBe(1);
  });

  it("visits with the opening query and searches for every later one", () => {
    const search = vi.fn();
    const visit = vi.fn();
    const { rerender } = renderHook(({ query }) => useVaultSearch(query, false, search, visit), {
      initialProps: { query: { page: 1 } },
    });
    expect(visit).toHaveBeenCalledExactlyOnceWith({ page: 1 });
    expect(search).not.toHaveBeenCalled();
    // Equal, but a new query object: asked for again.
    rerender({ query: { page: 1 } });
    expect(search).toHaveBeenCalledExactlyOnceWith({ page: 1 });
    expect(visit).toHaveBeenCalledTimes(1);
  });

  it("sends only changed server queries, with local presets answering from the catalogue", () => {
    const search = vi.fn();
    const query = { page: 1 };
    const { rerender } = renderHook(({ local, query }) => useVaultSearch(query, local, search, search), {
      initialProps: { local: true, query },
    });
    expect(search).not.toHaveBeenCalled();
    rerender({ local: false, query });
    expect(search).toHaveBeenCalledTimes(1);
    rerender({ local: false, query });
    expect(search).toHaveBeenCalledTimes(1);
    rerender({ local: false, query: { page: 2 } });
    expect(search).toHaveBeenLastCalledWith({ page: 2 });
  });
});

it("restores a saved search and keeps its sort when the category preference arrives", () => {
  const { result, rerender } = renderHook(({ preset }: { preset: "all" | "recommended" }) => useVaultFilters<Filter, "all" | "recommended">({
    initial: { search: "", sort: "rating" }, initialPage: 4, memoryKey: "test.saved.vault", preset,
  }), { initialProps: { preset: "recommended" } });
  act(() => result.current.restore({ search: "Saved", sort: "rating" }, "all"));
  rerender({ preset: "all" });
  expect(result.current.draft).toEqual({ search: "Saved", sort: "rating" });
  expect(result.current.applied).toEqual(result.current.draft);
  expect(result.current.page).toBe(1);
});

it("keeps pending edits across page and sort, validates and cancels when unmounted", () => {
  vi.useFakeTimers();
  try {
    const { result, unmount } = renderHook(() => useVaultFilters<Filter, "all">({
      initial: { search: "old", sort: "rating" }, initialPage: 3,
      memoryKey: "test.debounce", preset: "all", canApply: (f) => f.search !== "invalid",
    }));
    act(() => result.current.setFilter("search", "invalid"));
    act(() => { vi.advanceTimersByTime(1000); });
    expect(result.current.applied.search).toBe("old");
    act(() => result.current.setFilter("search", "valid"));
    act(() => { vi.advanceTimersByTime(500); });
    act(() => result.current.applySort("name"));
    act(() => result.current.setPage(2));
    act(() => { vi.advanceTimersByTime(499); });
    expect(result.current.applied.search).toBe("old");
    act(() => { vi.advanceTimersByTime(1); });
    expect(result.current.applied).toEqual({ search: "valid", sort: "name" });
    expect(result.current.page).toBe(1);
    act(() => result.current.setFilter("search", "other"));
    unmount();
    expect(vi.getTimerCount()).toBe(0);
  } finally { cleanup(); vi.useRealTimers(); }
});
