import type { Player } from "../../ipc/bindings";

/**
 * Twin of `Player::has_role`: FAF writes the same permission with and without
 * Spring's `ROLE_` in front, in either case.
 */
function hasRole(player: Player | null, role: string): boolean {
  return (
    player?.roles.some((held) => held.trim().replace(/^(ROLE_|role_)/, "").toUpperCase() === role) ??
    false
  );
}

/**
 * Whether the lobby server lets this account close another player's game or
 * connection. It only decides what the menus show: the server checks again.
 */
export function mayKickPlayers(player: Player | null): boolean {
  return hasRole(player, "ADMIN_KICK_SERVER");
}

/** The same for a message to everybody connected to FAF. */
export function mayBroadcastToAll(player: Player | null): boolean {
  return hasRole(player, "ADMIN_BROADCAST_MESSAGE");
}
