// Packs the native client (`gpui-client/`) into the Windows installer.
//
//   cargo build --release --locked --manifest-path gpui-client/Cargo.toml
//   pnpm run prepare:native
//   node scripts/bundle-native-client.mjs [--bundles nsis] [more tauri bundle options]
//
// Tauri's bundler packs whatever executable lies under the name of the package
// in src-tauri, without building it. The native client goes there under the
// classic client's name, so an update replaces that client in place. The
// folder is one of its own: a copy into `target/release` would write into
// Cargo's build of the classic client.
//
// The installers end up in `target/native-installer/release/bundle`.
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

if (process.platform !== "win32") throw new Error("The native client's installer is built on Windows.");

const root = fileURLToPath(new URL("..", import.meta.url));
const gpuiTarget = process.env.CARGO_TARGET_DIR ?? join(root, "gpui-client", "target");
const native = join(gpuiTarget, "release", "faf-gpui.exe");
if (!existsSync(native)) throw new Error(`Build the native client first, ${native} is missing.`);

const target = join(root, "target", "native-installer");
const release = join(target, "release");
rmSync(join(release, "bundle"), { recursive: true, force: true });
mkdirSync(release, { recursive: true });
copyFileSync(native, join(release, "faforever-rust-client.exe"));

const { status, error } = spawnSync(process.execPath, [
  join(root, "node_modules", "@tauri-apps", "cli", "tauri.js"), "bundle", "--ci",
  "--config", "src-tauri/tauri.native-installer.conf.json", ...process.argv.slice(2),
], { cwd: root, stdio: "inherit", env: { ...process.env, CARGO_TARGET_DIR: target } });
if (error) throw error;
process.exit(status ?? 1);
