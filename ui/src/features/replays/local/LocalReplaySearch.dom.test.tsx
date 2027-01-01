// @vitest-environment happy-dom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { failOnConsoleError } from "../../../testing/consoleGuard";
import { LocalReplaySearch } from "./LocalReplaySearch";
import { EMPTY_LOCAL_REPLAY_QUERY } from "./localReplayQuery";

vi.mock("../../../ipc/client");
failOnConsoleError();

describe("Local replay search groups", () => {
  it("keeps local mode visible and retains the other local query fields in their groups", async () => {
    const user = userEvent.setup();
    const onSearch = vi.fn();
    render(<LocalReplaySearch initialQuery={EMPTY_LOCAL_REPLAY_QUERY} self="TestPlayer" featuredMods={["faf"]} onSearch={onSearch} />);
    const mode = screen.getByRole("combobox", { name: "Game mode" });
    expect(mode.closest(".vault-search-query")).not.toBeNull();
    const exact = screen.getByRole("checkbox", { name: "Exact player name" });
    expect(exact.closest(".replay-query-player")?.contains(screen.getByRole("searchbox", { name: "Player" }))).toBe(true);
    await user.click(exact);
    await user.selectOptions(mode, "coop");
    expect(screen.getByRole("button", { name: "More filters" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "More filters" }));
    const match = within(screen.getByRole("region", { name: "Match" }));
    const players = within(screen.getByRole("region", { name: "Players" }));
    const replay = within(screen.getByRole("region", { name: "Replay" }));
    expect(screen.queryByRole("region", { name: "Map" })).toBeNull();
    const range = within(match.getByRole("group", { name: "Date played" }));
    fireEvent.change(range.getByLabelText("From"), { target: { value: "2026-10-01" } });
    fireEvent.change(range.getByLabelText("To"), { target: { value: "2026-10-31" } });
    await user.type(match.getByRole("searchbox", { name: "Simulation mod" }), "MyMod");
    await user.type(players.getByRole("textbox", { name: "Slot" }), "12");
    await user.type(replay.getByRole("searchbox", { name: "Recorder" }), "Caster");
    await user.click(replay.getByRole("checkbox", { name: "Watchable files only" }));
    expect(onSearch).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Search" }));
    expect(onSearch).toHaveBeenCalledWith({ ...EMPTY_LOCAL_REPLAY_QUERY, gameMode: "coop", exactPlayer: false, after: "2026-10-01", before: "2026-10-31", simMod: "MyMod", playerSlot: 12, recorder: "Caster", onlyWatchable: true });
  });
});

it("does not apply a reversed date range and applies once corrected", () => {
  vi.useFakeTimers();
  try {
    const onSearch = vi.fn();
    render(<LocalReplaySearch initialQuery={EMPTY_LOCAL_REPLAY_QUERY} self="TestPlayer" featuredMods={[]} onSearch={onSearch} />);
    fireEvent.click(screen.getByRole("button", { name: "More filters" }));
    const range = within(screen.getByRole("group", { name: "Date played" }));
    fireEvent.change(range.getByLabelText("From"), { target: { value: "2026-10-31" } });
    fireEvent.change(range.getByLabelText("To"), { target: { value: "2026-10-01" } });
    act(() => { vi.advanceTimersByTime(1000); });
    expect(onSearch).not.toHaveBeenCalled();
    expect(screen.getByRole("status")).toBeTruthy();
    fireEvent.change(range.getByLabelText("To"), { target: { value: "2026-11-01" } });
    act(() => { vi.advanceTimersByTime(999); });
    expect(onSearch).not.toHaveBeenCalled();
    act(() => { vi.advanceTimersByTime(1); });
    expect(onSearch).toHaveBeenCalledExactlyOnceWith({ ...EMPTY_LOCAL_REPLAY_QUERY, after: "2026-10-31", before: "2026-11-01" });
  } finally { cleanup(); vi.useRealTimers(); }
});
