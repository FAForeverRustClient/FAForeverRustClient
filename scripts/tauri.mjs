// `pnpm run tauri ...`: prepare the native helpers, then hand over to the
// Tauri CLI. For `tauri dev` it first reads `.env.local`, so a developer's
// paths and toggles are set once instead of in every new terminal. A variable
// already set in the terminal wins over the file. A build never reads it:
// nothing personal may decide what a build contains.
import { spawn, spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const args = process.argv.slice(2);
const envFile = resolve(root, ".env.local");

if (args[0] === "dev" && existsSync(envFile)) {
  const before = new Set(Object.keys(process.env));
  process.loadEnvFile(envFile);
  // The names only: a value can be a secret.
  const added = Object.keys(process.env).filter((name) => !before.has(name));
  console.log(`[env] .env.local set ${added.length > 0 ? added.join(", ") : "nothing new"}`);
}

const prepared = spawnSync("pnpm run prepare:native", { cwd: root, shell: true, stdio: "inherit" });
if (prepared.status !== 0) process.exit(prepared.status ?? 1);

const child = spawn(process.execPath, [resolve(root, "node_modules/@tauri-apps/cli/tauri.js"), ...args], {
  stdio: "inherit",
});
// Ctrl+C reaches the whole console group; wait for the CLI to stop the app.
process.on("SIGINT", () => {});
process.on("SIGTERM", () => child.kill("SIGTERM"));
child.on("exit", (code, signal) => process.exit(code ?? (signal ? 1 : 0)));
