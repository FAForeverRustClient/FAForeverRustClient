// Two repository rules that are about characters rather than code, shared by
// the CI frontend job and `pnpm check` so the two cannot drift apart:
//
// - no em dash (U+2014) in source or project documentation
// - no hex colour in component CSS: theming lives in tokens.css alone
//
// Usage: node scripts/check-text-rules.mjs
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

const EM_DASH_SCOPE = /^(?:crates|ui\/src|src-tauri\/src|docs|\.github)\//;
const TOKENS = "ui/src/design-system/tokens.css";
const HEX_COLOUR = /#[0-9a-fA-F]{3,8}\b/;

/** What `source`, the text of the file at `path`, breaks: one message per line. */
export function textViolations(path, source) {
  const emDash = EM_DASH_SCOPE.test(path);
  const colours = path.startsWith("ui/src/") && path.endsWith(".css") && path !== TOKENS;
  if (!emDash && !colours) return [];
  const found = [];
  source.split("\n").forEach((line, index) => {
    if (emDash && line.includes("\u2014")) {
      found.push(`${path}:${index + 1}: em dash; use the punctuation the sentence wants`);
    }
    if (colours && HEX_COLOUR.test(line)) {
      found.push(`${path}:${index + 1}: hardcoded hex colour; use a CSS variable from tokens.css`);
    }
  });
  return found;
}

/** Tracked files and new ones not ignored, as they are in the working tree. */
function repositoryFiles(cwd) {
  return execFileSync("git", ["ls-files", "-z", "--cached", "--others", "--exclude-standard"], {
    cwd, encoding: "utf8", maxBuffer: 64 * 1024 * 1024,
  }).split("\0").filter(Boolean);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const root = resolve(import.meta.dirname, "..");
  const violations = [];
  for (const path of new Set(repositoryFiles(root))) {
    let bytes;
    try {
      bytes = readFileSync(resolve(root, path));
    } catch {
      continue; // Deleted in the working tree and not staged yet.
    }
    if (bytes.includes(0)) continue; // Binary.
    violations.push(...textViolations(path, bytes.toString("utf8")));
  }
  for (const violation of violations) console.error(violation);
  if (violations.length > 0) process.exit(1);
  console.log("Text rules are clean.");
}
