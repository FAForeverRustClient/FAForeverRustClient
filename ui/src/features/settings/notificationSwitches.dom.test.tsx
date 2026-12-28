// @vitest-environment happy-dom

import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { NotificationsSettingsSection } from "./NotificationsSettingsSection";
import { SettingsSectionScope } from "./SettingControls";
import { sectionMatches } from "./settingsSearch";
import type { NotificationPreferences } from "../../ipc/bindings";
import { useAppStore } from "../../store/store";
import { en } from "../../i18n/catalog/en";
import { applyEvent, clearSentCommands, seedStore, sentCommands } from "../../testing/mounted";
import { failOnConsoleError } from "../../testing/consoleGuard";

const nativeMock = vi.hoisted(() => ({
  listNotificationSounds: vi.fn<() => Promise<string[]>>(() => Promise.resolve([])),
  notificationDisplays: vi.fn(() => Promise.resolve([])),
  selectFile: vi.fn<() => Promise<string | null>>(() => Promise.resolve(null)),
  importNotificationSound: vi.fn<(path: string) => Promise<string>>(() => Promise.resolve("")),
}));
vi.mock("../../ipc/client");
vi.mock("../../ipc/native", () => ({ native: nativeMock }));
vi.mock("../notifications/notificationSound", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../notifications/notificationSound")>();
  return { ...actual, playNotificationSound: vi.fn() };
});
failOnConsoleError();

async function mountNotifications() {
  seedStore(state => ({ ...state, settings: { ...state.settings, notifications: {
    ...state.settings.notifications, enabled: true, sound: true, desktop: true,
    friendOnline: false, friendOffline: false, friendPlaying: false,
    newCustomGames: false, newCustomGamesFriendsOnly: true,
  } } }));
  await act(async () => {
    render(<SettingsSectionScope section="notifications"><NotificationsSettingsSection /></SettingsSectionScope>);
    await Promise.resolve();
  });
}

it.each([
  ["settings.notifications.draftTurn", "draftTurn"],
  ["settings.notifications.friendOnline", "friendOnline"],
  ["settings.notifications.friendOffline", "friendOffline"],
  ["settings.notifications.friendPlaying", "friendPlaying"],
  ["settings.notifications.newGames", "newCustomGames"],
] as const)("changes the off notification %s in both directions", async (label, field) => {
  await mountNotifications();
  const user = userEvent.setup();
  const input = screen.getByRole<HTMLInputElement>("checkbox", { name: en[label] });
  expect(input.disabled).toBe(false);
  expect(input.checked).toBe(false);
  await user.click(input);
  expect(sentCommands()).toEqual([{ kind: "Settings", command: { type: "patchNotifications", payload: { patch: { [field]: true } } } }]);
  applyEvent({ kind: "Settings", event: { field: "notifications", value: {
    ...useAppStore.getState().state.settings.notifications, [field]: true,
  } } });
  expect(input.checked).toBe(true);
  clearSentCommands();
  await user.click(input);
  expect(sentCommands()).toEqual([{ kind: "Settings", command: { type: "patchNotifications", payload: { patch: { [field]: false } } } }]);
});

async function checkHint(user: ReturnType<typeof userEvent.setup>, label: string, hint: string) {
  const icon = screen.getByRole("button", { name: `ⓘ ${label}` });
  expect(screen.queryByText(hint)).toBeNull();
  await user.hover(icon);
  const tooltip = screen.getByRole("tooltip");
  expect(tooltip.textContent).toBe(hint);
  expect(icon.getAttribute("aria-describedby")).toBe(tooltip.id);
  await user.unhover(icon);
  expect(screen.queryByRole("tooltip")).toBeNull();
}

it("keeps new-game and friends-only help available even when a switch is disabled", async () => {
  await mountNotifications();
  const user = userEvent.setup();
  const friendsOnly = screen.getByRole<HTMLInputElement>("checkbox", { name: en["settings.notifications.friendsGamesOnly"] });
  expect(friendsOnly.checked).toBe(true);
  expect(friendsOnly.disabled).toBe(true);
  await checkHint(user, en["settings.notifications.newGames"], en["settings.notifications.newGamesHint"]);
  await checkHint(user, en["settings.notifications.friendsGamesOnly"], en["settings.notifications.friendsGamesOnlyHint"]);
  await user.click(friendsOnly);
  expect(sentCommands()).toHaveLength(0);
  await user.click(screen.getByRole("checkbox", { name: en["settings.notifications.newGames"] }));
  applyEvent({ kind: "Settings", event: { field: "notifications", value: {
    ...useAppStore.getState().state.settings.notifications, newCustomGames: true,
  } } });
  expect(friendsOnly.disabled).toBe(false);
  await checkHint(user, en["settings.notifications.newGames"], en["settings.notifications.newGamesHint"]);
  await checkHint(user, en["settings.notifications.friendsGamesOnly"], en["settings.notifications.friendsGamesOnlyHint"]);
  clearSentCommands();
  await user.click(friendsOnly);
  expect(sentCommands()).toEqual([{ kind: "Settings", command: { type: "patchNotifications", payload: { patch: { newCustomGamesFriendsOnly: false } } } }]);
});

it("announces a lobby filling again by default, and can be switched off with full-lobby alerts on", async () => {
  await mountNotifications();
  const user = userEvent.setup();
  const repeats = screen.getByRole<HTMLInputElement>("checkbox", { name: en["settings.notifications.gameFullRepeats"] });
  expect(repeats.checked).toBe(true);
  expect(repeats.disabled).toBe(false);
  await checkHint(user, en["settings.notifications.gameFullRepeats"], en["settings.notifications.gameFullRepeatsHint"]);
  await user.click(repeats);
  expect(sentCommands()).toEqual([{ kind: "Settings", command: { type: "patchNotifications", payload: { patch: { gameFullRepeats: false } } } }]);
  applyEvent({ kind: "Settings", event: { field: "notifications", value: {
    ...useAppStore.getState().state.settings.notifications, gameFullRepeats: false, gameFull: false,
  } } });
  expect(repeats.checked).toBe(false);
  expect(repeats.disabled).toBe(true);
});

it("announces waiting opponents in every queue by default, and narrows that down to a list", async () => {
  const queue = (queueName: string, teamSize: number) => ({ queueName, teamSize, numPlayers: 0, queuePopTimeSeconds: 90, queuePopsAt: "", boundary80s: [], boundary75s: [] });
  await mountNotifications();
  act(() => applyEvent({ kind: "Lobby", event: { type: "matchmakerQueuesUpdated", payload: { queues: [queue("ladder1v1", 1), queue("tmm2v2", 2)] } } }));
  const user = userEvent.setup();
  const label = en["settings.notifications.queueOpponent"];
  const change = (patch: Partial<NotificationPreferences>) => act(() => applyEvent({ kind: "Settings", event: { field: "notifications", value: {
    ...useAppStore.getState().state.settings.notifications, ...patch,
  } } }));
  const sent = () => {
    const patches = [...sentCommands()];
    clearSentCommands();
    return patches;
  };
  const patched = (patch: Partial<NotificationPreferences>) => [{ kind: "Settings", command: { type: "patchNotifications", payload: { patch } } }];

  const onOff = screen.getByRole<HTMLInputElement>("checkbox", { name: label });
  expect(onOff.checked).toBe(true);
  await user.click(screen.getByRole("button", { name: new RegExp(`^${label}: `) }));
  const ladder = screen.getByRole<HTMLInputElement>("checkbox", { name: "1 vs 1" });
  const team = screen.getByRole<HTMLInputElement>("checkbox", { name: "2 vs 2" });
  expect([ladder.checked, team.checked]).toEqual([true, true]);

  await user.click(team);
  expect(sent()).toEqual(patched({ queueOpponentQueues: ["ladder1v1"] }));
  change({ queueOpponentQueues: ["ladder1v1"] });
  expect([ladder.checked, team.checked]).toEqual([true, false]);

  // Every queue ticked is stored as "all", so a queue added later counts too.
  await user.click(team);
  expect(sent()).toEqual(patched({ queueOpponentQueues: [] }));

  // The last tick taken away is the switch, and keeps the choice for later.
  await user.click(ladder);
  expect(sent()).toEqual(patched({ queueOpponent: false }));
  change({ queueOpponent: false });
  expect(onOff.checked).toBe(false);
  expect(screen.getByRole<HTMLButtonElement>("button", { name: new RegExp(`^${label}: `) }).disabled).toBe(true);
  await user.click(onOff);
  expect(sent()).toEqual(patched({ queueOpponent: true }));
});

it("shows help only over the info icon, never over the label or control", async () => {
  await mountNotifications();
  const user = userEvent.setup();
  for (const key of ["announce", "duration", "repeatCooldown", "historyLifetime"] as const) {
    const label = en[`settings.notifications.${key}`];
    await user.hover(screen.getByText(label));
    expect(screen.queryByRole("tooltip")).toBeNull();
    await user.hover(screen.getByLabelText(label));
    expect(screen.queryByRole("tooltip")).toBeNull();
    await checkHint(user, label, en[`settings.notifications.${key}Hint`]);
  }
  await checkHint(user, en["settings.notifications.sound.yours"], en["settings.notifications.sound.yoursHint"]);
  expect(sentCommands()).toHaveLength(0);
});

it("indexes hidden help and dismisses a clicked tooltip on window scroll", async () => {
  await mountNotifications();
  const label = en["settings.notifications.duration"];
  const hint = en["settings.notifications.durationHint"];
  const icon = screen.getByRole("button", { name: `ⓘ ${label}` });
  expect(sectionMatches("notifications", hint)).toBe(true);
  expect(sectionMatches("notifications", en["settings.notifications.deliveryHint"])).toBe(true);
  expect(screen.queryByText(hint)).toBeNull();
  await userEvent.setup().click(icon);
  expect(screen.getByRole("tooltip").textContent).toBe(hint);
  fireEvent.scroll(window);
  expect(screen.queryByRole("tooltip")).toBeNull();
});

it("opens help from the keyboard on the icon only and dismisses it with Escape", async () => {
  await mountNotifications();
  const label = en["settings.notifications.duration"];
  const icon = screen.getByRole("button", { name: `ⓘ ${label}` });
  fireEvent.focus(screen.getByLabelText(label));
  expect(screen.queryByRole("tooltip")).toBeNull();
  fireEvent.focus(icon);
  expect(screen.getByRole("tooltip").textContent).toBe(en["settings.notifications.durationHint"]);
  // Taken by the hint, so the back key's listener on the window never sees it.
  const onWindow = vi.fn();
  window.addEventListener("keydown", onWindow);
  fireEvent.keyDown(icon, { key: "Escape" });
  expect(screen.queryByRole("tooltip")).toBeNull();
  expect(onWindow).not.toHaveBeenCalled();
  // With no hint open, Escape is anybody's again.
  fireEvent.keyDown(icon, { key: "Escape" });
  expect(onWindow).toHaveBeenCalledTimes(1);
  window.removeEventListener("keydown", onWindow);
});

it("offers one shared popup duration control and saves a longer display time", async () => {
  await mountNotifications();
  const duration = screen.getByRole<HTMLInputElement>("spinbutton", { name: en["settings.notifications.duration"] });
  expect(duration.min).toBe("2");
  expect(duration.max).toBe("60");
  fireEvent.change(duration, { target: { value: "15" } });
  expect(sentCommands()).toEqual([{ kind: "Settings", command: { type: "patchNotifications", payload: { patch: { toastDurationSeconds: 15 } } } }]);
  applyEvent({ kind: "Settings", event: { field: "notifications", value: {
    ...useAppStore.getState().state.settings.notifications, toastDurationSeconds: 15,
  } } });
  fireEvent.blur(duration);
  expect(duration.value).toBe("15");
});

it("adds an imported custom sound to the dropdown immediately and selects it in the requesting row", async () => {
  nativeMock.listNotificationSounds.mockReset().mockResolvedValueOnce([]).mockImplementationOnce(() => new Promise(() => undefined));
  nativeMock.selectFile.mockResolvedValueOnce("/tmp/horn.wav");
  nativeMock.importNotificationSound.mockResolvedValueOnce("horn.wav");
  await mountNotifications();
  const select = screen.getByRole<HTMLSelectElement>("combobox", {
    name: `Sound for ${en["settings.notifications.matchFound"]}`,
  });
  await act(async () => {
    fireEvent.change(select, { target: { value: "add-a-sound" } });
    await Promise.resolve();
    await Promise.resolve();
  });
  expect(sentCommands()).toContainEqual({
    kind: "Settings",
    command: { type: "patchNotifications", payload: { patch: { sounds: { matchFound: { custom: "horn.wav" } } } } },
  });
  applyEvent({
    kind: "Settings",
    event: {
      field: "notifications",
      value: {
        ...useAppStore.getState().state.settings.notifications,
        sounds: { ...useAppStore.getState().state.settings.notifications.sounds, matchFound: { custom: "horn.wav" } },
      },
    },
  });
  expect(select.value).toBe("custom:horn.wav");
  expect([...select.options].map((option) => option.textContent)).not.toContain("horn.wav (missing)");
});

it("does not overwrite a newer sound choice when an older file import finishes later", async () => {
  let resolveImport!: (stored: string) => void;
  nativeMock.listNotificationSounds.mockReset().mockResolvedValue([]);
  nativeMock.selectFile.mockResolvedValueOnce("/tmp/slow.wav");
  nativeMock.importNotificationSound.mockReturnValueOnce(
    new Promise<string>((resolve) => { resolveImport = resolve; }),
  );
  await mountNotifications();
  const select = screen.getByRole<HTMLSelectElement>("combobox", {
    name: `Sound for ${en["settings.notifications.matchFound"]}`,
  });
  await act(async () => {
    fireEvent.change(select, { target: { value: "add-a-sound" } });
    await Promise.resolve();
  });
  clearSentCommands();
  fireEvent.change(select, { target: { value: "ping" } });
  expect(sentCommands()).toEqual([
    { kind: "Settings", command: { type: "patchNotifications", payload: { patch: { sounds: { matchFound: "ping" } } } } },
  ]);
  clearSentCommands();
  await act(async () => {
    resolveImport("slow.wav");
    await Promise.resolve();
    await Promise.resolve();
  });
  expect(sentCommands()).toEqual([]);
});

it("explains disabled draft channels and preserves overrides when draft alerts are switched on", async () => {
  await mountNotifications();
  const label = en["settings.notifications.draftTurn"];
  const channel = label + ": " + en["settings.notifications.delivery.sound"];
  const reason = en["settings.notifications.enableEvent"];
  const input = screen.getByRole<HTMLInputElement>("checkbox", { name: channel + " (" + reason + ")" });
  expect(input.disabled).toBe(true);
  const preferences = useAppStore.getState().state.settings.notifications;
  applyEvent({ kind: "Settings", event: { field: "notifications", value: {
    ...preferences, draftTurn: true, delivery: { draftTurn: { sound: false, popup: null, desktop: null } },
  } } });
  const sound = screen.getByRole<HTMLInputElement>("checkbox", { name: channel });
  expect(sound.disabled).toBe(false);
  expect(sound.checked).toBe(false);
  const picker = screen.getByRole<HTMLSelectElement>("combobox", {
    name: en["settings.notifications.soundFor"].replace("{what}", label),
  });
  expect(picker.disabled).toBe(true);
  await userEvent.setup().click(sound);
  expect(sentCommands()).toEqual([{ kind: "Settings", command: { type: "patchNotifications",
    payload: { patch: { delivery: { events: { draftTurn: { sound: true } } } } } } }]);
});
