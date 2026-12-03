// @vitest-environment happy-dom

import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { RebuiltEngineSettings } from "./RebuiltEngineSettings";
import { seedStore, sentCommands } from "../../testing/mounted";
import { en } from "../../i18n/catalog/en";
import { failOnConsoleError } from "../../testing/consoleGuard";

const nativeMock = vi.hoisted(() => ({ openRebuiltEngineFolder: vi.fn().mockResolvedValue(undefined) }));
vi.mock("../../ipc/client");
vi.mock("../../ipc/native", () => ({ native: nativeMock }));
failOnConsoleError();

it("sends transactional enable on switch, allows cancel while busy, and supports check/install/rollback", async () => {
  const user = userEvent.setup();
  seedStore((state) => ({
    ...state,
    settings: {
      ...state.settings,
      game: {
        ...state.settings.game,
        engineKind: "classic",
        rebuiltEngineArch: "x64",
        rebuiltEngineChannel: "release",
      },
    },
    rebuiltEngine: {
      status: { type: "idle" },
      installed: null,
      latestTag: null,
      canRollback: false,
    },
  }));

  render(<RebuiltEngineSettings />);

  await waitFor(() => {
    expect(sentCommands()).toContainEqual({
      kind: "RebuiltEngine",
      command: { type: "refreshInstalled" },
    });
  });

  const engineSelect = screen.getByLabelText<HTMLSelectElement>(en["settings.game.engineKind"]);
  await user.selectOptions(engineSelect, "rebuilt");

  expect(sentCommands()).toContainEqual({
    kind: "RebuiltEngine",
    command: { type: "enable", payload: { arch: "x64", channel: "release" } },
  });

  act(() => {
    seedStore((state) => ({
      ...state,
      rebuiltEngine: {
        ...state.rebuiltEngine,
        status: { type: "checking" },
      },
    }));
  });

  expect(engineSelect.disabled).toBe(true);
  await user.click(await screen.findByRole("button", { name: en["settings.game.rebuiltEngine.cancel"] }));
  expect(sentCommands()).toContainEqual({
    kind: "RebuiltEngine",
    command: { type: "cancel" },
  });

  act(() => {
    seedStore((state) => ({
      ...state,
      settings: {
        ...state.settings,
        game: {
          ...state.settings.game,
          engineKind: "rebuilt",
        },
      },
      rebuiltEngine: {
        status: { type: "ready" },
        installed: {
          tag: "2026.12.001",
          arch: "x64",
          channel: "release",
          testedGameVersions: [3840],
          oldestGameVersion: 3800,
          latestGameVersion: 3840,
        },
        latestTag: "2026.12.002",
        canRollback: true,
      },
    }));
  });

  await user.click(await screen.findByRole("button", { name: en["settings.game.rebuiltEngine.check"] }));
  expect(sentCommands()).toContainEqual({
    kind: "RebuiltEngine",
    command: { type: "checkForUpdates" },
  });

  await user.click(screen.getByRole("button", { name: en["settings.game.rebuiltEngine.install"] }));
  expect(sentCommands()).toContainEqual({
    kind: "RebuiltEngine",
    command: { type: "installOrUpdate" },
  });

  await user.click(screen.getByRole("button", { name: en["settings.game.rebuiltEngine.rollback"] }));
  expect(sentCommands()).toContainEqual({
    kind: "RebuiltEngine",
    command: { type: "rollback" },
  });

  await user.click(screen.getByRole("button", { name: en["settings.game.rebuiltEngine.openFolder"] }));
  expect(nativeMock.openRebuiltEngineFolder).toHaveBeenCalledTimes(1);
});
