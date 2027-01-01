// @vitest-environment happy-dom
//
// The online replay search form against paging. Changing the results per page
// and turning a page both re-run the executed query; filters typed into the
// form but not searched for yet must survive that, and a new search must still
// replace the form with what was actually searched.

import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { AppCommand, ReplayQuery } from "../../../ipc/bindings";
import { failOnConsoleError } from "../../../testing/consoleGuard";
import { applyEvent, clearSentCommands, seedStore, sentCommands } from "../../../testing/mounted";
import { ALL_TIME_AFTER, EMPTY_REPLAY_QUERY, isoDaysAgo } from "../../../shared/replayQuery";
import { ReplaysView } from "../ReplaysView";

vi.mock("../../../ipc/client");

failOnConsoleError();

const executed: ReplayQuery = { ...EMPTY_REPLAY_QUERY, title: "searched" };

function mountVault() {
  seedStore((state) => ({
    ...state,
    replays: { ...state.replays, vault: [], vaultStatus: { type: "ready" }, vaultQuery: executed },
  }));
  render(<ReplaysView />);
  clearSentCommands();
}

/** The backend's answer to a vault search: the query it ran, now on screen. */
function answer(query: ReplayQuery) {
  applyEvent({
    kind: "Replays",
    event: {
      type: "vaultLoaded",
      payload: { replays: [], query, hasMore: false, totalPages: 3, totalRecords: 0 },
    },
  });
}

const searches = () =>
  sentCommands().flatMap((command: AppCommand) =>
    command.kind === "Replays" && command.command.type === "searchVault"
      ? [command.command.payload.query]
      : [],
  );

// The lobby title is under "More filters": opened first where it is closed.
const titleField = () => {
  const shown = screen.queryByRole<HTMLInputElement>("searchbox", { name: "Game title" });
  if (shown) return shown;
  fireEvent.click(screen.getByRole("button", { name: /More filters/ }));
  return screen.getByRole<HTMLInputElement>("searchbox", { name: "Game title" });
};

describe("Online replay search and paging", () => {
  it("sorts the results while preserving the map being typed for the next search", async () => {
    const user = userEvent.setup();
    mountVault();
    const map = screen.getByRole("searchbox", { name: "Map" });
    await user.type(map, "Twin");
    await user.selectOptions(screen.getByRole("combobox", { name: "Sort by" }), "duration");
    const sorted = { ...executed, sortBy: "duration" as const, page: 1 };
    expect(searches()).toEqual([sorted]);
    answer(sorted);
    expect(map).toHaveProperty("value", "Twin");
    await user.type(map, "{Enter}");
    expect(searches()).toEqual([sorted, { ...sorted, map: "Twin" }]);
  });

  it("keeps unsubmitted filters when the results per page change", async () => {
    const user = userEvent.setup();
    mountVault();
    await user.clear(titleField());
    await user.type(titleField(), "draft");

    await user.selectOptions(screen.getByRole("combobox", { name: "Results per page" }), "100");

    // The page size applies to the search on screen, not to the draft.
    expect(searches()).toEqual([{ ...executed, pageSize: 100, page: 1 }]);
    answer({ ...executed, pageSize: 100, page: 1 });
    expect(titleField().value).toBe("draft");
  });

  it("keeps unsubmitted filters when a page is turned", async () => {
    const user = userEvent.setup();
    mountVault();
    await user.clear(titleField());
    await user.type(titleField(), "draft");

    answer({ ...executed, page: 2 });

    expect(titleField().value).toBe("draft");
  });

  it("submits the kept draft with the new page size", async () => {
    const user = userEvent.setup();
    mountVault();
    await user.clear(titleField());
    await user.type(titleField(), "draft");
    await user.selectOptions(screen.getByRole("combobox", { name: "Results per page" }), "25");
    answer({ ...executed, pageSize: 25, page: 1 });
    clearSentCommands();

    await user.type(titleField(), "{Enter}");

    expect(searches()).toEqual([{ ...executed, title: "draft", pageSize: 25, page: 1 }]);
  });

  it("still takes over a search whose filters changed", async () => {
    const user = userEvent.setup();
    mountVault();
    await user.clear(titleField());
    await user.type(titleField(), "draft");

    answer({ ...executed, title: "from elsewhere" });

    expect(titleField().value).toBe("from elsewhere");
  });
});

describe("Online replay search filter checkboxes", () => {
  it("keeps skip short, ranked games and exact name visible; recent remains in advanced", async () => {
    const user = userEvent.setup();
    mountVault();
    const hiddenCount = screen.getByRole("button", { name: /More filters/ }).textContent;
    const exact = screen.getByRole("checkbox", { name: "Exact player name" });
    const short = screen.getByRole("checkbox", { name: "Skip short games" });
    expect(screen.queryByRole("checkbox", { name: "Recent only" })).toBeNull();
    const ranked = screen.getByRole("checkbox", { name: "Ranked games only" });
    const quick = short.closest(".replay-query-quick");
    expect(quick?.contains(ranked)).toBe(true);
    expect(quick?.previousElementSibling).toBe(screen.getByRole("button", { name: "Search" }));
    expect(screen.queryByRole("checkbox", { name: "Ranked maps only" })).toBeNull();
    await user.click(exact);
    await user.click(short);
    await user.click(ranked);
    expect(screen.getByRole("button", { name: /More filters/ }).textContent).toBe(hiddenCount);
    expect(searches()).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Search" }));
    expect(searches()).toMatchObject([{ exactPlayer: !executed.exactPlayer, minDurationMinutes: 5, onlyRanked: true }]);
    await user.click(screen.getByRole("button", { name: /More filters/ }));
    const recent = screen.getByRole("checkbox", { name: "Recent only" });
    expect(screen.queryByRole("checkbox", { name: "Ranked maps only" })).toBeNull();
    expect(recent.closest(".replay-filter-group-match")).not.toBeNull();
    await user.click(recent);
    const match = within(screen.getByRole("region", { name: "Match" }));
    const date = within(match.getByRole("group", { name: "Date played" }));
    fireEvent.change(date.getByLabelText("To"), { target: { value: "2026-10-31" } });
    await user.click(screen.getByRole("button", { name: "Fewer filters" }));
    expect(screen.getByRole("button", { name: "More filters (2)" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Clear" }));
    expect(exact).toHaveProperty("checked", EMPTY_REPLAY_QUERY.exactPlayer);
    expect(ranked).toHaveProperty("checked", false);
    expect(short).toHaveProperty("checked", false);
    expect(screen.getByRole("button", { name: "More filters" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "More filters" }));
    expect(screen.getByRole("checkbox", { name: "Recent only" })).toHaveProperty("checked", false);
  });

  it("keeps the game mode visible and does not count it as a hidden filter", async () => {
    const user = userEvent.setup();
    mountVault();
    const mode = screen.getByRole("button", { name: "Game mode: Any mode" });
    expect(mode.closest(".vault-search-query")).not.toBeNull();
    expect(screen.queryByRole("region", { name: "Match" })).toBeNull();
    const hiddenCount = screen.getByRole("button", { name: /More filters/ }).textContent;
    await user.click(mode);
    await user.click(screen.getByRole("checkbox", { name: "Co-op" }));
    expect(searches()).toEqual([]);
    expect(screen.getByRole("button", { name: /More filters/ }).textContent).toBe(hiddenCount);
    await user.click(screen.getByRole("button", { name: "Search" }));
    expect(searches()).toMatchObject([{ featuredMods: ["coop"], page: 1 }]);
  });

  it("groups date, player count and map slots and submits independent typed bounds", async () => {
    const user = userEvent.setup();
    mountVault();
    await user.click(screen.getByRole("button", { name: /More filters/ }));
    const match = within(screen.getByRole("region", { name: "Match" }));
    expect(screen.queryByRole("region", { name: "Players" })).toBeNull();
    for (const name of ["Match", "Players", "Map", "Replay"]) {
      expect(screen.queryByRole("heading", { name })).toBeNull();
    }
    const dates = within(match.getByRole("group", { name: "Date played" }));
    fireEvent.change(dates.getByLabelText("From"), { target: { value: "2026-10-01" } });
    fireEvent.change(dates.getByLabelText("To"), { target: { value: "2026-10-31" } });
    await user.click(screen.getByRole("button", { name: /^Players/ }));
    const players = within(screen.getByRole("region", { name: "Players" }));
    const mapSlotsField = players.getByRole("group", { name: "Map slots" });
    const mapSlots = within(mapSlotsField);
    const playerCountField = players.getByRole("group", { name: "Players in the game" });
    const playerCount = within(playerCountField);
    expect(playerCountField.nextElementSibling).toBe(mapSlotsField);
    expect(screen.queryByRole("checkbox", { name: "Ranked maps only" })).toBeNull();
    await user.type(mapSlots.getByRole("spinbutton", { name: "Min" }), "12");
    await user.type(mapSlots.getByRole("spinbutton", { name: "Max" }), "16");
    await user.type(playerCount.getByRole("spinbutton", { name: "Min" }), "10");
    expect(mapSlots.getByRole("spinbutton", { name: "Min" })).toHaveProperty("value", "12");
    expect(mapSlots.getByRole("spinbutton", { name: "Max" })).toHaveProperty("value", "16");
    expect(searches()).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Search" }));
    expect(searches()).toMatchObject([{ after: "2026-10-01", before: "2026-10-31", mapMinPlayers: 12, mapMaxPlayers: 16, minPlayers: 10, maxPlayers: null }]);
  });

  it("prevents a crossed range from being searched even after collapsing filters", async () => {
    const user = userEvent.setup();
    mountVault();
    await user.click(screen.getByRole("button", { name: /More filters/ }));
    await user.click(screen.getByRole("button", { name: /^Players/ }));
    const slots = within(screen.getByRole("group", { name: "Map slots" }));
    await user.type(slots.getByRole("spinbutton", { name: "Min" }), "12");
    await user.type(slots.getByRole("spinbutton", { name: "Max" }), "4");
    expect(screen.getByText("Min cannot be greater than Max.")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Fewer filters" }));
    await user.click(screen.getByRole("button", { name: "Search" }));
    expect(searches()).toEqual([]);
    expect(screen.getByText("Min cannot be greater than Max.")).toBeTruthy();
    const max = screen.getByRole("group", { name: "Map slots" });
    await user.clear(within(max).getByRole("spinbutton", { name: "Max" }));
    await user.type(within(max).getByRole("spinbutton", { name: "Max" }), "16");
    await user.click(screen.getByRole("button", { name: "Search" }));
    expect(searches()).toMatchObject([{ mapMinPlayers: 12, mapMaxPlayers: 16 }]);
  });

  it("does not execute or save an out-of-range replay filter", async () => {
    const user = userEvent.setup();
    mountVault();
    await user.click(screen.getByRole("button", { name: /More filters/ }));
    await user.click(screen.getByRole("button", { name: /^Players/ }));
    const players = within(screen.getByRole("group", { name: "Players in the game" }));
    await user.type(players.getByRole("spinbutton", { name: "Min" }), "17");
    expect(screen.getByText("Enter a number from 1 to 16.")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Fewer filters" }));
    await user.click(screen.getByRole("button", { name: "All replays" }));
    expect(searches()).toEqual([]);
    expect(screen.getByText("Enter a number from 1 to 16.")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Saved searches" }));
    const dialog = within(screen.getByRole("dialog", { name: "Saved searches" }));
    await user.type(dialog.getByRole("textbox", { name: "Name of the saved search" }), "invalid");
    expect(dialog.getByRole("button", { name: "Save" })).toHaveProperty("disabled", true);
    expect(sentCommands().some((command) => command.kind === "Settings" && command.command.type === "saveSearchPreset")).toBe(false);
  });

  it("shows a real recent preset and preserves the legacy all-time query without a dummy date", async () => {
    const user = userEvent.setup();
    mountVault();
    await user.click(screen.getByRole("button", { name: /More filters/ }));
    const match = within(screen.getByRole("region", { name: "Match" }));
    const recent = screen.getByRole("checkbox", { name: "Recent only" });
    const from = within(match.getByRole("group", { name: "Date played" })).getByLabelText("From");
    fireEvent.change(from, { target: { value: "2016-01-01" } });
    expect(recent).toHaveProperty("checked", false);
    await user.click(recent);
    expect(from).toHaveProperty("value", isoDaysAgo(365));
    await user.click(recent);
    expect(from).toHaveProperty("value", "");
    await user.click(screen.getByRole("button", { name: "Search" }));
    expect(searches()).toMatchObject([{ after: ALL_TIME_AFTER }]);
  });

  it("keeps a single exact-name toggle and names the advanced text fields", async () => {
    const user = userEvent.setup();
    mountVault();
    for (const name of ["Player", "Map", "Replay ID"]) {
      expect(screen.getByRole("searchbox", { name })).toHaveProperty("placeholder", name);
    }
    const exact = screen.getByRole("checkbox", { name: "Exact player name" });
    const player = screen.getByRole("searchbox", { name: "Player" });
    expect(exact.closest(".replay-query-player")?.contains(player)).toBe(true);
    await user.click(screen.getByRole("button", { name: /More filters/ }));
    expect(screen.getAllByRole("checkbox", { name: "Exact player name" })).toHaveLength(1);
    expect(exact.closest(".vault-search-advanced")).toBeNull();
    expect(titleField()).toHaveProperty("placeholder", "Game title");
    await user.click(screen.getByRole("button", { name: /^Players/ }));
    const slot = screen.getByRole("textbox", { name: "Slot" });
    expect(slot).toHaveProperty("placeholder", "Slot");
    await user.type(slot, "8{Enter}");
    expect(searches()).toEqual([{ ...executed, playerSlot: 8, page: 1 }]);
  });

  it("keeps the best-reviewed shortcut in saved searches and applies its date, score and order", async () => {
    const user = userEvent.setup();
    mountVault();
    expect(screen.queryByRole("button", { name: "Best reviewed" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Saved searches" }));
    await user.click(screen.getByRole("button", { name: "Best reviewed" }));
    expect(searches()).toMatchObject([{ title: "searched", minReviewScore: 4, after: isoDaysAgo(1095), sortBy: "reviewScore", page: 1 }]);
    expect(screen.queryByRole("dialog", { name: "Saved searches" })).toBeNull();
  });

  it("keeps checkbox adjustments in the draft until Search", async () => {
    const user = userEvent.setup();
    mountVault();
    await user.click(screen.getByRole("button", { name: /More filters/ }));
    const exact = screen.getByRole("checkbox", { name: "Exact player name" });
    const short = screen.getByRole("checkbox", { name: "Skip short games" });
    expect(screen.getByRole("checkbox", { name: "Recent only" })).toBeDefined();
    expect((exact as HTMLInputElement).checked).toBe(executed.exactPlayer);
    expect((short as HTMLInputElement).checked).toBe(false);

    await user.click(short);

    expect(searches()).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Search" }));
    expect(searches()).toEqual([{ ...executed, minDurationMinutes: 5, page: 1 }]);
    expect((short as HTMLInputElement).checked).toBe(true);
  });
});

it("trails edits by a second, preserves a newer draft on the preceding response, and cancels on submit", () => {
  vi.useFakeTimers();
  try {
    mountVault();
    const map = screen.getByRole("searchbox", { name: "Map" });
    fireEvent.change(map, { target: { value: "one" } });
    act(() => { vi.advanceTimersByTime(900); });
    fireEvent.change(map, { target: { value: "two" } });
    act(() => { vi.advanceTimersByTime(999); });
    expect(searches()).toEqual([]);
    act(() => { vi.advanceTimersByTime(1); });
    expect(searches()).toEqual([{ ...executed, map: "two", page: 1 }]);
    fireEvent.change(map, { target: { value: "three" } });
    answer(searches()[0]);
    expect(map).toHaveProperty("value", "three");
    fireEvent.click(screen.getByRole("button", { name: "Search" }));
    act(() => { vi.advanceTimersByTime(1000); });
    expect(searches()).toEqual([{ ...executed, map: "two", page: 1 }, { ...executed, map: "three", page: 1 }]);
  } finally { cleanup(); vi.useRealTimers(); }
});

it("uses the newly requested sort when the filter timer fires before its reply", () => {
  vi.useFakeTimers();
  try {
    mountVault();
    fireEvent.change(screen.getByRole("searchbox", { name: "Map" }), { target: { value: "Twin" } });
    act(() => { vi.advanceTimersByTime(900); });
    fireEvent.change(screen.getByRole("combobox", { name: "Sort by" }), { target: { value: "duration" } });
    expect(searches()).toEqual([{ ...executed, sortBy: "duration", page: 1 }]);
    act(() => { vi.advanceTimersByTime(100); });
    expect(searches()).toEqual([{ ...executed, sortBy: "duration", page: 1 }, { ...executed, sortBy: "duration", map: "Twin", page: 1 }]);
  } finally { cleanup(); vi.useRealTimers(); }
});

it("keeps the compact result tools in the requested order without losing accessible names", () => {
  mountVault();
  const result = screen.getByRole("button", { name: "Game result" });
  const sort = screen.getByRole("combobox", { name: "Sort by" });
  const size = screen.getByRole("combobox", { name: "Results per page" });
  const tools = result.closest(".online-replay-view-bar-right")!;
  expect(Array.from(tools.children).map((child) => child.className)).toEqual([result.className, "vault-search-order", "online-replay-page-size", "replay-view-switch"]);
  expect(tools.textContent).not.toContain("Sort by");
  expect(size.closest("label")?.textContent).toContain("Results");
  expect(size.closest("label")?.textContent).not.toContain("Results per page");
  expect(sort.closest(".vault-search-order")?.querySelector("button")).toBeTruthy();
});

it("shows only the authoritative total and a clickable known final page", () => {
  mountVault();
  const respond = (query: ReplayQuery, totalPages: number | null, totalRecords: number | null, hasMore = false) =>
    applyEvent({ kind: "Replays", event: { type: "vaultLoaded", payload: { query, replays: [], totalPages, totalRecords, hasMore } } });
  respond(executed, 34, 1667);
  const count = screen.getByText("1667 replays");
  expect(count.tagName).toBe("STRONG");
  expect(count.parentElement?.querySelector("svg")).toBeTruthy();
  expect(screen.queryByText(/shown.*pages/)).toBeNull();
  const finalPage = screen.getByRole("button", { name: "Page 34" });
  expect(finalPage.textContent).toBe("34");
  fireEvent.click(finalPage);
  expect(searches()).toEqual([{ ...executed, page: 34 }]);
  respond({ ...executed, page: 34 }, 34, 1667);
  expect(screen.getAllByRole("button", { name: "Page 34" })).toHaveLength(1);
  expect(screen.getByRole("button", { name: "Page 34" }).getAttribute("aria-current")).toBe("page");
  respond({ ...executed, player: "Twin", page: 1 }, 1, 1);
  expect(screen.getByText("1 replay")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Page 34" })).toBeNull();
  respond({ ...executed, player: "Twin", page: 1 }, null, null, true);
  expect(screen.getByText("The total number of replays is unknown for this filter")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Page 34" })).toBeNull();
});

it("switches four advanced tabs without a request and preserves values and inline active counts", () => {
  vi.useFakeTimers();
  try {
    mountVault();
    fireEvent.click(screen.getByRole("button", { name: /More filters/ }));
    expect(screen.getByRole("button", { name: "Match (1)", pressed: true })).toBeTruthy();
    fireEvent.click(screen.getByRole("checkbox", { name: "Recent only" }));
    expect(screen.getByRole("button", { name: "Match (1)" })).toBeTruthy();
    fireEvent.change(titleField(), { target: { value: "draft" } });
    fireEvent.click(screen.getByRole("button", { name: "Players" }));
    const players = screen.getByRole("region", { name: "Players" });
    fireEvent.change(within(within(players).getByRole("group", { name: "Players in the game" })).getByRole("spinbutton", { name: "Min" }), { target: { value: "10" } });
    expect(screen.getByRole("button", { name: "Players (1)", pressed: true })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Map" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "Ranked maps only" }));
    const map = screen.getByRole("region", { name: "Map" });
    expect(within(map).getByRole("searchbox", { name: "Map author" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Map (1)", pressed: true })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Replay" }));
    expect(screen.getByRole("region", { name: "Replay" })).toBeTruthy();
    expect(screen.queryByRole("region", { name: "Map" })).toBeNull();
    expect(searches()).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Match (1)" }));
    expect(titleField().value).toBe("draft");
    act(() => { vi.advanceTimersByTime(999); });
    expect(searches()).toEqual([]);
    act(() => { vi.advanceTimersByTime(1); });
    expect(searches()).toMatchObject([{ title: "draft", minPlayers: 10, rankedMapOnly: true, after: isoDaysAgo(365) }]);
    fireEvent.click(screen.getByRole("button", { name: "Clear" }));
    expect(screen.getByRole("button", { name: "Match", pressed: true })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Players" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Map" })).toBeTruthy();
  } finally { cleanup(); vi.useRealTimers(); }
});
it("opens the hidden category with an invalid range on manual and automatic search", () => {
  vi.useFakeTimers();
  try {
    mountVault();
    fireEvent.click(screen.getByRole("button", { name: /More filters/ }));
    fireEvent.click(screen.getByRole("button", { name: "Players" }));
    const slots = within(screen.getByRole("group", { name: "Map slots" }));
    fireEvent.change(slots.getByRole("spinbutton", { name: "Min" }), { target: { value: "12" } });
    fireEvent.change(slots.getByRole("spinbutton", { name: "Max" }), { target: { value: "4" } });
    fireEvent.click(screen.getByRole("button", { name: "Replay" }));
    act(() => { vi.advanceTimersByTime(1000); });
    expect(searches()).toEqual([]);
    expect(screen.getByRole("button", { name: "Players (1)", pressed: true })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Map" }));
    fireEvent.click(screen.getByRole("button", { name: "Search" }));
    expect(searches()).toEqual([]);
    expect(screen.getByRole("region", { name: "Players" })).toBeTruthy();
  } finally { cleanup(); vi.useRealTimers(); }
});
