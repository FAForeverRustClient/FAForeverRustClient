// @vitest-environment happy-dom
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import type { ChatUser } from "../../../ipc/bindings";
import { useAppStore } from "../../../store/store";
import { UserList } from "./UserList";

vi.mock("../../../ipc/client", () => ({ ipc: { send: vi.fn(), run: vi.fn(), onMessage: vi.fn() } }));

afterEach(cleanup);

const user = (name: string, away: boolean): ChatUser => ({ name, elevation: "", away });

it("counts only those who are here in the filter field, not the disconnected", () => {
  const { state } = useAppStore.getState();
  render(
    <UserList
      users={[user("Ada", false), user("Ben", false), user("Gone", true)]}
      self="Ada"
      social={state.social}
      openGames={[]}
      liveGames={[]}
      mapVault={state.maps.vault}
      preferences={state.settings.chat}
      onOpenConversation={() => {}}
      onContextMenu={() => {}}
      menuTarget={null}
    />,
  );
  expect(screen.getByRole("searchbox").getAttribute("placeholder")).toContain("2 users");
});
