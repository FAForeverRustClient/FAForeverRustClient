// @vitest-environment happy-dom
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { InstalledMap } from "../../ipc/bindings";
import { useAppStore } from "../../store/store";
import { View3dButton } from "./View3dButton";

vi.mock("../../ipc/client", () => ({ ipc: { send: vi.fn(), run: vi.fn(), onMessage: vi.fn() } }));

const before = useAppStore.getState();

function withInstalled(...folders: string[]) {
  const { state } = useAppStore.getState();
  useAppStore.setState({
    state: {
      ...state,
      maps: {
        ...state.maps,
        installedStatus: { type: "ready" },
        installed: folders.map((folderName) => ({ folderName, displayName: folderName }) as InstalledMap),
      },
    },
  });
}

afterEach(() => {
  cleanup();
  useAppStore.setState(before, true);
});

describe("the button into the 3D view", () => {
  it.each([
    ["an installed map", "Balmy.v0001"],
    ["one a game names in other letters", "balmy.V0001"],
    ["one a game names without its version", "balmy"],
    ["a map of the game itself", "SCMP_009"],
  ])("is there for %s", (_name, folderName) => {
    withInstalled("Balmy.v0001");
    render(<View3dButton folderName={folderName} title="Balmy" />);
    expect(screen.getByRole("button", { name: /Balmy/ })).toBeTruthy();
  });

  it.each(["balm", "elsewhere.v0002", ""])("is not there for a map that is not installed (%j)", (folderName) => {
    withInstalled("Balmy.v0001");
    render(<View3dButton folderName={folderName} title="Balmy" />);
    expect(screen.queryByRole("button")).toBeNull();
  });
});
