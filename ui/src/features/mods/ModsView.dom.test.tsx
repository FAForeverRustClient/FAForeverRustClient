// @vitest-environment happy-dom

import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { resetFilterMemoryForTests } from "../../shared/filterMemory";
import { failOnConsoleError } from "../../testing/consoleGuard";
import { applyEvent, clearSentCommands, seedStore, sentCommands } from "../../testing/mounted";
import { ModsView } from "./ModsView";

vi.mock("../../ipc/client");
failOnConsoleError();
beforeEach(resetFilterMemoryForTests);
afterEach(resetFilterMemoryForTests);

it("debounces the mod type and typed search together", () => {
  vi.useFakeTimers();
  try {
    render(<ModsView />);
    fireEvent.click(screen.getByRole("button", { name: "All mods" }));
    const ui = screen.getByRole("checkbox", { name: "UI" });
    const sim = screen.getByRole("checkbox", { name: "SIM" });
    const input = screen.getByRole("searchbox", { name: "Mod" });
    clearSentCommands();
    fireEvent.change(input, { target: { value: "draft" } });
    act(() => { vi.advanceTimersByTime(900); });
    fireEvent.click(sim);
    expect(ui).toHaveProperty("disabled", true);
    expect(sim).toHaveProperty("checked", false);
    act(() => { vi.advanceTimersByTime(999); });
    expect(searches()).toEqual([]);
    act(() => { vi.advanceTimersByTime(1); });
    expect(searches()).toMatchObject([{ modType: "ui", search: "draft", page: 1, recommended: false }]);
    fireEvent.change(input, { target: { value: "pending" } });
    fireEvent.click(screen.getByRole("button", { name: "Clear" }));
    act(() => { vi.advanceTimersByTime(1000); });
    expect(searches()).toHaveLength(2);
  } finally { cleanup(); vi.useRealTimers(); }
});

function searches() {
  return sentCommands().flatMap(({ kind, command }) =>
    kind === "Mods" && command.type === "searchVault" ? [command.payload.query] : []);
}

it("keeps both date bounds when switching which mod date to search", async () => {
  const user = userEvent.setup();
  render(<ModsView />);
  await user.click(screen.getByRole("button", { name: "All mods" }));
  await user.click(screen.getByRole("button", { name: "More filters" }));
  const period = within(screen.getByRole("group", { name: "Period" }));
  const from = period.getByLabelText("From");
  const to = period.getByLabelText("To");
  const updated = period.getByRole("button", { name: "Updated", pressed: true });
  const uploaded = period.getByRole("button", { name: "Uploaded", pressed: false });
  fireEvent.change(from, { target: { value: "2026-10-01" } });
  fireEvent.change(to, { target: { value: "2026-10-31" } });
  clearSentCommands();

  await user.click(uploaded);
  expect(from).toHaveProperty("value", "2026-10-01");
  expect(to).toHaveProperty("value", "2026-10-31");
  expect(searches()).toEqual([]);
  await user.click(screen.getByRole("button", { name: "Search" }));
  await user.click(updated);
  await user.click(screen.getByRole("button", { name: "Search" }));
  expect(searches()).toMatchObject([false, true].map((dateFieldUpdated) => ({
    dateFieldUpdated, after: "2026-10-01", before: "2026-10-31",
  })));
});

it("hides type filters in recommendations and restores them when searching all mods", async () => {
  const user = userEvent.setup();
  render(<ModsView />);
  expect(screen.getByRole("button", { name: "All mods", pressed: true })).toBeTruthy();
  expect(screen.getByRole("checkbox", { name: "UI" })).toBeTruthy();
  expect(screen.getByRole("checkbox", { name: "SIM" })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "All mods" }));
  await user.click(screen.getByRole("checkbox", { name: "SIM" }));
  await user.click(screen.getByRole("button", { name: "Search" }));
  clearSentCommands();
  await user.click(screen.getByRole("button", { name: "Featured" }));
  const [query] = searches();
  expect(query).toMatchObject({ recommended: true, modType: "" });
  expect(screen.queryByRole("checkbox", { name: "UI" })).toBeNull();
  expect(screen.queryByRole("checkbox", { name: "SIM" })).toBeNull();
  const action = () => screen.queryByRole("button", { name: "Search all mods" });
  applyEvent({ kind: "Mods", event: { type: "vaultSearching" } });
  expect(action()).toBeNull();
  applyEvent({ kind: "Mods", event: { type: "vaultSearched", payload: {
    query, mods: [], totalRecords: 0, totalPages: 1,
  } } });
  expect(searches()).toHaveLength(1);
  expect(screen.getByText("No matching mods in recommendations")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Search all mods" }));
  expect(searches()).toEqual([query, { ...query, recommended: false, modType: "ui" }]);
  expect(screen.getByRole("button", { name: "All mods", pressed: true })).toBeTruthy();
  expect(screen.getByRole("checkbox", { name: "UI" })).toHaveProperty("checked", true);
  expect(screen.getByRole("checkbox", { name: "SIM" })).toHaveProperty("checked", false);
  expect(action()).toBeNull();
});

it("defaults to all mods and places the four categories in the requested order", () => {
  seedStore((state) => ({ ...state, auth: { ...state.auth, status: "loggedIn", player: { id: 7, name: "Tester", roles: [] } } }));
  render(<ModsView />);
  const all = screen.getByRole("button", { name: "All mods", pressed: true });
  const row = all.parentElement!;
  const buttons = Array.from(row.querySelectorAll("button")).slice(0, 4);
  expect(buttons.map((button) => button.textContent?.trim())).toEqual(["All mods", "Featured", "My mods", "Favorites"]);
  expect(screen.getByRole("checkbox", { name: "UI" })).toBeTruthy();
  expect(screen.getByRole("checkbox", { name: "SIM" })).toBeTruthy();
  const visit = sentCommands().find((command) => command.kind === "Mods" && command.command.type === "visitVault");
  expect(visit).toMatchObject({ command: { payload: { query: { recommended: false } } } });
});
it("respects an explicitly stored recommendations category", () => {
  seedStore((state) => ({ ...state, settings: { ...state.settings, browsing: { ...state.settings.browsing, modVaultPreset: "recommended" } } }));
  render(<ModsView />);
  expect(screen.getByRole("button", { name: "Featured", pressed: true })).toBeTruthy();
  expect(screen.queryByRole("checkbox", { name: "UI" })).toBeNull();
  expect(screen.queryByRole("checkbox", { name: "SIM" })).toBeNull();
});

it("returns to the all-mods default when filter memory is disabled", () => {
  seedStore((state) => ({
    ...state,
    settings: { ...state.settings, general: { ...state.settings.general, filterMemory: "never" }, browsing: { ...state.settings.browsing, modVaultPreset: "recommended" } },
  }));
  const { unmount } = render(<ModsView />);
  clearSentCommands();
  unmount();
  const patch = sentCommands().find((command) => command.kind === "Settings" && command.command.type === "patchBrowsing");
  expect(patch).toMatchObject({ command: { payload: { patch: { modVaultPreset: "all" } } } });
});

it("keeps result count, sorting and refresh adjacent in the vault summary", () => {
  render(<ModsView />);
  const visit = sentCommands().find((command) => command.kind === "Mods" && command.command.type === "visitVault");
  if (visit?.kind !== "Mods" || visit.command.type !== "visitVault") throw new Error("Missing initial vault request");
  const query = visit.command.payload.query;
  applyEvent({ kind: "Mods", event: { type: "vaultSearched", payload: {
    query, totalRecords: 466, totalPages: 13,
    mods: [{ modId: 1, versionId: 1, displayName: "Example", author: "Tester", uploader: "Tester", uploaderId: 7, uid: "example", version: "1", description: "", filename: "example.zip", modType: "ui", ranked: true, recommended: false, ratingTenths: 40, reviews: 1, createdAt: "", updatedAt: "", downloadUrl: "", thumbnailUrl: "" }],
  } } });
  const sort = screen.getByRole("combobox", { name: "Sort by" });
  const refresh = screen.getByRole("button", { name: "Refresh" });
  const row = sort.closest(".mods-summary")!;
  expect(Array.from(row.children).map((child) => child.className)).toEqual(["mods-summary-count", "mods-summary-sort", refresh.className]);
  expect(row.querySelector(".mods-summary-count")?.textContent).toContain("466");
  clearSentCommands();
  fireEvent.change(sort, { target: { value: "rating" } });
  expect(searches()).toMatchObject([{ ...query, sortBy: "rating", sortDescending: true, page: 1 }]);
  fireEvent.click(refresh);
  expect(searches()).toHaveLength(2);
  expect(searches()[1]).toEqual(searches()[0]);
});
