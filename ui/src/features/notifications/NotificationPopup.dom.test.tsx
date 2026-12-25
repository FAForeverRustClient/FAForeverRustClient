// @vitest-environment happy-dom
import { act, fireEvent, render } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { NotificationPopup } from "./NotificationPopup";
import type { NotificationPopupBatch } from "../../ipc/native";
import "../../testing/mounted";

const bridge = vi.hoisted(() => ({
  listener: null as ((batch: NotificationPopupBatch) => void) | null,
  snapshot: vi.fn<() => Promise<NotificationPopupBatch>>(),
  size: vi.fn(() => Promise.resolve()),
  painted: vi.fn(() => Promise.resolve()),
  interact: vi.fn(() => Promise.resolve()),
}));
vi.mock("../../ipc/native", () => ({ native: {
  onNotificationPopup: (listener: (batch: NotificationPopupBatch) => void) => {
    bridge.listener = listener; return Promise.resolve(() => { bridge.listener = null; });
  },
  notificationPopupSnapshot: bridge.snapshot,
  notificationPopupSize: bridge.size,
  notificationPopupPainted: bridge.painted,
  notificationPopupInteract: bridge.interact,
} }));

afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); });

const batch = (revision: number, body: string): NotificationPopupBatch => ({ revision,
  cards: [{ id: "match", title: "Match found", body, tone: "", actionLabel: null }],
  theme: "forgeDark", dismissLabel: "Dismiss notification", durationSeconds: 60, heldPreviewIds: [],
});
beforeEach(() => {
  vi.clearAllMocks();
  bridge.snapshot.mockResolvedValue(batch(1, "Ready"));
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
});
it("renders remote message text as text and sends only the clicked id and interaction", async () => {
  bridge.snapshot.mockResolvedValue(batch(1, "<img src=x onerror=alert(1)>"));
  const view = render(<NotificationPopup />);
  await act(async () => {});
  expect(view.container.querySelector("img")).toBeNull();
  expect(view.container.textContent).toContain("<img src=x onerror=alert(1)>");
  // No action button: the card itself does what it is about.
  fireEvent.click(view.container.querySelector(".desktop-notification-main")!);
  expect(bridge.interact).toHaveBeenCalledWith("match", "activate");
  expect(view.queryByRole("button", { name: "Dismiss notification" })).toBeNull();
});
it("dismisses from the card and acts from the action button, each reachable by keyboard", async () => {
  const next = batch(1, "A game with friends");
  next.cards[0].actionLabel = "View game";
  bridge.snapshot.mockResolvedValue(next);
  const view = render(<NotificationPopup />);
  await act(async () => {});
  const user = userEvent.setup();
  await user.tab();
  expect(view.getByRole("button", { name: "Match found. Dismiss notification" })).toBe(document.activeElement);
  await user.keyboard("{Enter}");
  expect(bridge.interact).toHaveBeenLastCalledWith("match", "dismiss");
  await user.tab();
  expect(view.getByRole("button", { name: "View game" })).toBe(document.activeElement);
  await user.keyboard("{Enter}");
  expect(bridge.interact).toHaveBeenLastCalledWith("match", "activate");
  expect(bridge.interact).toHaveBeenCalledTimes(2);
});
it("switches the event off from a card that offers it", async () => {
  const next = batch(1, "Somebody is waiting");
  Object.assign(next.cards[0], { actionLabel: "Join the search", muteLabel: "Don't tell me again" });
  bridge.snapshot.mockResolvedValue(next);
  const view = render(<NotificationPopup />);
  await act(async () => {});
  fireEvent.click(view.getByRole("button", { name: "Don't tell me again" }));
  expect(bridge.interact.mock.calls).toEqual([["match", "mute"]]);
});
it("shows why an action failed inside the card that was clicked", async () => {
  bridge.interact.mockImplementationOnce(() => Promise.reject(new Error("No running game is available")));
  const view = render(<NotificationPopup />);
  await act(async () => {});
  fireEvent.click(view.container.querySelector(".desktop-notification-main")!);
  await act(async () => { await Promise.resolve(); });
  const card = view.container.querySelector(".desktop-notification")!;
  expect(card.querySelector("[role=alert]")?.textContent).toContain("No running game is available");
});
it("drops the artwork column when the artwork fails to load", async () => {
  bridge.snapshot.mockResolvedValue({ ...batch(1, "Ready"), cards: [{ id: "full", title: "Game full", body: "Ready", tone: "", actionLabel: null, imageUrl: "https://example.invalid/map.png" }] });
  const view = render(<NotificationPopup />);
  await act(async () => {});
  const main = view.container.querySelector(".desktop-notification-main")!;
  expect(main.classList.contains("has-art")).toBe(true);
  fireEvent.error(main.querySelector("img")!);
  expect(main.classList.contains("has-art")).toBe(false);
  expect(main.querySelector("img")).toBeNull();
  expect(main.firstElementChild?.classList.contains("desktop-notification-text")).toBe(true);
});
it("reports a batch as drawn only after two animation frames, separately from its size", async () => {
  const frames: FrameRequestCallback[] = [];
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => frames.push(callback));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  render(<NotificationPopup />);
  await act(async () => {});
  // Layout alone is reported at once; a page that is not drawn never gets further.
  expect(bridge.size).toHaveBeenCalledWith(1, expect.any(Number));
  expect(bridge.painted).not.toHaveBeenCalled();
  act(() => { frames.shift()!(0); });
  expect(bridge.painted).not.toHaveBeenCalled();
  act(() => { frames.shift()!(16); });
  expect(bridge.painted).toHaveBeenCalledWith(1);
});
it("does not overwrite a newer live update with a delayed startup snapshot", async () => {
  let resolve!: (batch: NotificationPopupBatch) => void;
  bridge.snapshot.mockReturnValue(new Promise((done) => { resolve = done; }));
  const view = render(<NotificationPopup />);
  await act(async () => {});
  act(() => { bridge.listener?.(batch(2, "New arrival")); });
  await act(async () => { resolve(batch(1, "Old snapshot")); await Promise.resolve(); });
  expect(view.container.textContent).toContain("New arrival");
  expect(view.container.textContent).not.toContain("Old snapshot");
});

it("keeps a held test card visible without pausing a live card's expiry", async () => {
  vi.useFakeTimers();
  const next = batch(1, "Real match");
  next.cards.push({ ...next.cards[0], id: "preview:test:0", title: "Test match" });
  next.heldPreviewIds = ["preview:test:0"];
  bridge.snapshot.mockResolvedValue(next);
  render(<NotificationPopup />);
  await act(async () => {});
  await act(async () => { await vi.advanceTimersByTimeAsync(60000); });
  expect(bridge.interact).toHaveBeenCalledWith("match", "expire");
  expect(bridge.interact).not.toHaveBeenCalledWith("preview:test:0", "expire");
});

it("applies a longer duration to a desktop card that is already visible", async () => {
  vi.useFakeTimers();
  bridge.snapshot.mockResolvedValue({ ...batch(1, "Ready"), durationSeconds: 5 });
  render(<NotificationPopup />);
  await act(async () => {});
  await act(async () => { await vi.advanceTimersByTimeAsync(4000); });
  act(() => { bridge.listener?.({ ...batch(2, "Ready"), durationSeconds: 15 }); });
  await act(async () => { await vi.advanceTimersByTimeAsync(14999); });
  expect(bridge.interact).not.toHaveBeenCalled();
  await act(async () => { await vi.advanceTimersByTimeAsync(1); });
  expect(bridge.interact).toHaveBeenCalledWith("match", "expire");
});
