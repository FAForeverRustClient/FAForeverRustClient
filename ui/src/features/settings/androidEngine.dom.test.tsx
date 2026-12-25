// @vitest-environment happy-dom

import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { en } from "../../i18n/catalog/en";
import { sentCommands } from "../../testing/mounted";
import { LoginView } from "../auth/LoginView";
import { InstallBanner } from "../shell/InstallBanner";
import { DiagnosticsSettingsSection } from "./DiagnosticsSettingsSection";
import { GameAppSettings } from "./GameAppSettings";
import { clearSettingsRequest, pendingSettingsRequest } from "./settingsNavigation";

const shell = vi.hoisted(() => ({
  gameAppStatus: vi.fn(),
  gameAppCandidates: vi.fn(),
  shareGameLogs: vi.fn(),
  readLatestLog: vi.fn(),
}));

vi.mock("../../ipc/client");
vi.mock("../../ipc/native", () => ({ native: shell }));
vi.mock("../../shared/platform", async (original) => ({
  ...await original<typeof import("../../shared/platform")>(),
  runsOnAndroid: () => true,
}));

it("targets Paths from the missing engine banner", async () => {
  shell.gameAppStatus.mockResolvedValue({ state: "notChosen" });
  render(<InstallBanner />);
  await userEvent.click(await screen.findByRole("button", { name: en["shell.install.settings"] }));
  expect(pendingSettingsRequest()).toBe("paths");
  expect(sentCommands()).toContainEqual({ kind: "Nav", command: { type: "select", payload: { tab: "settings" } } });
  clearSettingsRequest();
});

it.each([true, false])("only suggests scfa-re by default (installed: %s)", async (installed) => {
  shell.gameAppStatus.mockResolvedValue({ state: "notChosen" });
  const engine = { packageName: "dev.draiget.scfare", label: "SCFA", known: true, contract: false };
  const other = { packageName: "org.example.other", label: "Other", known: false, contract: true };
  shell.gameAppCandidates.mockResolvedValue(installed ? [engine, other] : [other]);
  render(<GameAppSettings />);
  await userEvent.click(await screen.findByRole("button", { name: en["gameApp.choose"] }));
  const showAll = await screen.findByRole("checkbox", { name: en["gameApp.showAll"] });
  expect(Boolean(screen.queryByText("SCFA"))).toBe(installed);
  expect(screen.queryByText("Other")).toBeNull();
  await userEvent.click(showAll);
  expect(screen.getByText("Other")).toBeTruthy();
});

it("lists the apps again when the player comes back from installing one", async () => {
  shell.gameAppStatus.mockResolvedValue({ state: "notChosen" });
  shell.gameAppCandidates.mockResolvedValue([]);
  render(<GameAppSettings />);
  await userEvent.click(await screen.findByRole("button", { name: en["gameApp.choose"] }));
  expect(await screen.findByText(en["gameApp.noApps"])).toBeTruthy();
  shell.gameAppCandidates.mockResolvedValue([
    { packageName: "dev.draiget.scfare", label: "SCFA", known: true, contract: true },
  ]);
  act(() => { document.dispatchEvent(new Event("visibilitychange")); });
  expect(await screen.findByText("SCFA")).toBeTruthy();
  expect(screen.queryByText(en["gameApp.noApps"])).toBeNull();
});

it("opens the engine picker from the signed-out screen", async () => {
  shell.gameAppStatus.mockResolvedValue({ state: "notChosen" });
  shell.gameAppCandidates.mockResolvedValue([]);
  render(<LoginView />);
  await userEvent.click(await screen.findByRole("button", { name: en["gameApp.choose"] }));
  expect(await screen.findByRole("dialog", { name: en["gameApp.pickTitle"] })).toBeTruthy();
});

it("distinguishes the build from installed FAF versions", async () => {
  shell.gameAppStatus.mockResolvedValue({
    state: "noContract", label: "Engine", packageName: "dev.draiget.scfare",
    versionName: "aade4c8df", gameVersions: [3841, 3845],
  });
  render(<GameAppSettings />);
  expect(await screen.findByText("Installed FAF versions 3841, 3845")).toBeTruthy();
  expect(screen.getByText("Engine app version aade4c8df")).toBeTruthy();
  expect(screen.getByText(en["gameApp.state.noContract"])).toBeTruthy();
});

it("requests game logs only on demand and keeps sharing separate from preview", async () => {
  shell.readLatestLog.mockResolvedValueOnce(null);
  shell.shareGameLogs.mockResolvedValueOnce(true);
  render(<DiagnosticsSettingsSection />);
  expect(shell.readLatestLog).not.toHaveBeenCalled();
  await userEvent.click(screen.getAllByRole("button", { name: en["settings.diagnostics.viewLatest"] })[0]);
  expect(shell.readLatestLog).toHaveBeenCalledWith("game");
  expect(await screen.findByText(en["settings.diagnostics.noLogs"])).toBeTruthy();
  expect(shell.shareGameLogs).not.toHaveBeenCalled();
  await userEvent.click(screen.getByRole("button", { name: en["gameApp.shareLogs"] }));
  expect(shell.shareGameLogs).toHaveBeenCalledTimes(1);
  await waitFor(() => expect(screen.queryByText(en["settings.diagnostics.noLogs"])).toBeNull());
});

it("says that there are no logs yet when there is nothing to share", async () => {
  shell.shareGameLogs.mockReset().mockResolvedValueOnce(false);
  render(<DiagnosticsSettingsSection />);
  await userEvent.click(screen.getByRole("button", { name: en["gameApp.shareLogs"] }));
  expect(await screen.findByText(en["settings.diagnostics.noLogs"])).toBeTruthy();
  expect(screen.queryByRole("button", { name: en["common.retry"] })).toBeNull();
});

it("keeps the focus on the pressed button while a log is read, and reads one at a time", async () => {
  let answer: (value: null) => void = () => undefined;
  shell.readLatestLog.mockReset().mockReturnValueOnce(new Promise((resolve) => { answer = resolve; }));
  render(<DiagnosticsSettingsSection />);
  const view = screen.getAllByRole("button", { name: en["settings.diagnostics.viewLatest"] })[0];
  await userEvent.click(view);
  expect(view.getAttribute("aria-disabled")).toBe("true");
  expect(document.activeElement).toBe(view);
  await userEvent.click(view);
  expect(shell.readLatestLog).toHaveBeenCalledTimes(1);
  answer(null);
  await waitFor(() => expect(view.getAttribute("aria-disabled")).toBe("false"));
});
