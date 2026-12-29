// Run the client's own sign-in and lobby code against the local stack:
// `node e2e/client-check.mjs`. The test is crates/faf-app/tests/e2e_stack.rs.
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { accessToken, LOBBY_URL } from "./stack.mjs";

const ROOT = dirname(dirname(fileURLToPath(import.meta.url)));
const UID_NAMES = { win32: "faf-uid.exe", darwin: "faf-uid-macos" };
// From FAF's test data. The second is a friend of the first; the last two play.
const PLAYERS = [
  { id: 1, name: "test" },
  { id: 2, name: "Dostya" },
  { id: 5, name: "postman" },
  { id: 8, name: "ipv6" },
];

const uidPath = process.env.FAF_UID_PATH ?? join(ROOT, "natives", UID_NAMES[process.platform] ?? "faf-uid");
if (existsSync(uidPath)) {
  const { status } = spawnSync(
    "cargo",
    ["test", "-p", "faf-app", "--test", "e2e_stack", "--", "--ignored", ...process.argv.slice(2)],
    {
      cwd: ROOT,
      stdio: "inherit",
      env: {
        ...process.env,
        FAF_UID_PATH: uidPath,
        FAF_E2E_LOBBY_URL: LOBBY_URL,
        FAF_E2E_PLAYERS: JSON.stringify(PLAYERS.map((player) => ({ ...player, token: accessToken(player.id) }))),
      },
    },
  );
  process.exitCode = status ?? 1;
} else {
  console.error(`${uidPath} is missing. Get it with: node scripts/ensure-faf-uid.mjs`);
  process.exitCode = 1;
}
