// @vitest-environment happy-dom
//
// The moderator tools in the player menu: only an account that holds the role
// sees them, only while the lobby that carries them is connected, and nothing
// is sent before the question is answered.

import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { LobbyStatus, ModeratorAction, PlayerProfile } from "../../ipc/bindings";
import { failOnConsoleError } from "../../testing/consoleGuard";
import { clearSentCommands, seedStore, sentCommands } from "../../testing/mounted";
import { usePlayerMenu } from "../hooks/usePlayerMenu";

vi.mock("../../ipc/client");

failOnConsoleError();

const KICK = ["Kick from game", "Kick from FAF"];
const BROADCAST = "Broadcast message";
const BOTH_ROLES = ["ADMIN_KICK_SERVER", "ADMIN_BROADCAST_MESSAGE"];

const profile = (id: number, login: string): PlayerProfile => ({
  id,
  login,
  globalRating: 1500,
  ratings: [],
  country: "de",
  clan: "",
  avatarUrl: "",
  avatarTooltip: "",
});

function Harness({ name }: { name: string }) {
  const { openPlayerMenu, playerMenu } = usePlayerMenu();
  return (
    <>
      <span onContextMenu={(event) => openPlayerMenu(name, event)}>{name}</span>
      {playerMenu}
    </>
  );
}

function openMenu(name: string, roles: string[], status: LobbyStatus = "connected") {
  seedStore((state) => ({
    ...state,
    auth: { ...state.auth, player: { id: 1, name: "Me", roles } },
    lobby: { ...state.lobby, status },
    social: { ...state.social, players: [profile(1, "Me"), profile(7, "Alice")] },
  }));
  render(<Harness name={name} />);
  fireEvent.contextMenu(screen.getByText(name));
  clearSentCommands();
}

/** The moderator entries on screen, in order. */
const tools = () =>
  screen
    .getAllByRole("menuitem")
    .map((item) => item.textContent ?? "")
    .filter((label) => [...KICK, BROADCAST].includes(label));

const moderated = (action: ModeratorAction) => [
  { kind: "Lobby", command: { type: "moderate", payload: { action } } },
];

describe("the moderator tools", () => {
  it.each([
    ["nobody without a role", "Alice", [], "connected", []],
    ["who may kick", "Alice", ["ROLE_ADMIN_KICK_SERVER"], "connected", KICK],
    ["who may broadcast", "Alice", ["ADMIN_BROADCAST_MESSAGE"], "connected", [BROADCAST]],
    ["who may do both", "Alice", BOTH_ROLES, "connected", [...KICK, BROADCAST]],
    ["a moderator on their own name", "Me", BOTH_ROLES, "connected", [BROADCAST]],
    ["a moderator on somebody offline", "Bob", BOTH_ROLES, "connected", [BROADCAST]],
    ["nobody without a lobby connection", "Alice", BOTH_ROLES, "disconnected", []],
  ] as Array<[string, string, string[], LobbyStatus, string[]]>)(
    "are shown to %s",
    (_, name, roles, status, expected) => {
      openMenu(name, roles, status);
      expect(tools()).toEqual(expected);
    },
  );

  it.each([
    ["Kick from game", "Kick Alice from the game?", { type: "closeGame", payload: { playerId: 7 } }],
    ["Kick from FAF", "Kick Alice from FAF?", { type: "disconnect", payload: { playerId: 7 } }],
  ] as Array<[string, string, ModeratorAction]>)(
    "ask before %s, and send nothing on Cancel",
    async (label, question, action) => {
      const user = userEvent.setup();
      openMenu("Alice", BOTH_ROLES);

      await user.click(screen.getByRole("menuitem", { name: label }));
      const cancelled = screen.getByRole("dialog", { name: question });
      await user.click(within(cancelled).getByRole("button", { name: "Cancel" }));
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(sentCommands()).toEqual([]);

      fireEvent.contextMenu(screen.getByText("Alice"));
      await user.click(screen.getByRole("menuitem", { name: label }));
      const asked = screen.getByRole("dialog", { name: question });
      await user.click(within(asked).getByRole("button", { name: label }));
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(sentCommands()).toEqual(moderated(action));
    },
  );

  it("send a broadcast once there is something in it, and Enter does not send it", async () => {
    const user = userEvent.setup();
    openMenu("Alice", BOTH_ROLES);
    await user.click(screen.getByRole("menuitem", { name: BROADCAST }));

    const send = screen.getByRole<HTMLButtonElement>("button", { name: "Send to everybody" });
    const field = screen.getByRole("textbox", { name: "Message" });
    expect(send.disabled).toBe(true);
    await user.type(field, "  ");
    expect(send.disabled).toBe(true);

    await user.type(field, "Restart at noon.{Enter}Back in ten minutes.");
    expect(sentCommands()).toEqual([]);
    await user.click(send);

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(sentCommands()).toEqual(
      moderated({ type: "broadcast", payload: { message: "Restart at noon.\nBack in ten minutes." } }),
    );
  });
});
