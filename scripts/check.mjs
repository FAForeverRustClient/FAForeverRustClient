// `pnpm check`: what CI checks on a pull request, run on this machine before
// pushing. It looks at what differs from develop, uncommitted and new files
// included, and picks the same checks CI would pick (`ci-changes.mjs`).
//
//   pnpm check            the checks this change needs
//   pnpm check --quick    leaves out the slow ones: clippy, cargo test, vite build
//   pnpm check --all      every check, whatever changed
//   pnpm check --list     say what would run, and run nothing
//   pnpm check --base X   compare with X instead of origin/develop
//   pnpm check --jobs N   cargo build jobs (default 1, see PROJECT_GUIDE section 9)
//
// Left to CI, because they need the network or another platform: `pnpm audit`,
// `cargo audit`, `cargo deny`, the Android build and the other OS's Rust run.
import { execFileSync, spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

import { selectChecks } from "./ci-changes.mjs";

const root = resolve(import.meta.dirname, "..");

const node = (...args) => [process.execPath, ...args];
const tool = (path, ...args) => node(`node_modules/${path}`, ...args);

/**
 * The checks to run, in lanes. Lanes run at the same time, the steps inside
 * one after another: everything cargo does shares one target directory and
 * would only wait for its lock.
 */
export function planLanes(selected, { quick = false } = {}) {
  const policy = [
    { name: "architecture", command: node("scripts/check-architecture.mjs") },
    { name: "text rules", command: node("scripts/check-text-rules.mjs") },
    { name: "changelog snippets", command: node("scripts/changelog.mjs", "verify") },
    { name: "untranslated strings", command: node("scripts/i18n-scan.mjs", "--list", "--max", "0") },
    { name: "script tests", command: node("--test", "scripts/ci-changes.node-test.mjs", "scripts/check.node-test.mjs", "e2e/newest-versions.node-test.mjs") },
  ];
  const lanes = [policy];
  if (selected.frontend) {
    lanes.push([{ name: "typecheck", command: tool("typescript/bin/tsc", "--noEmit") }]);
    lanes.push([{ name: "eslint", command: tool("eslint/bin/eslint.js", ".", "--max-warnings", "0") }]);
    const tests = [{ name: "vitest", command: tool("vitest/vitest.mjs", "run") }];
    if (!quick) tests.push({ name: "vite build", command: tool("vite/bin/vite.js", "build") });
    lanes.push(tests);
  }
  const cargo = [];
  if (selected.rust) cargo.push({ name: "cargo fmt", command: ["cargo", "fmt", "--all", "--", "--check"] });
  if (selected.bindings && !quick) {
    cargo.push({
      name: "bindings",
      command: ["cargo", "run", "-q", "-p", "faf-ipc", "--bin", "export-bindings"],
      generates: ["ui/src/ipc/bindings.ts", "ui/src/ipc/initialState.ts"],
    });
  }
  if (selected.conformance && !quick) {
    cargo.push({
      name: "reducer fixtures",
      command: ["cargo", "test", "-p", "faf-domain", "--test", "conformance_fixtures"],
      generates: [
        "ui/src/store/__fixtures__/reducer-conformance.json",
        "ui/src/store/__fixtures__/reducer-conformance-helpers.json",
        "ui/src/store/__fixtures__/reducer-conformance-orderings.json",
      ],
    });
  }
  if (selected.rust && !quick) {
    cargo.push({
      name: "clippy",
      command: ["cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings", "-D", "clippy::print_stderr"],
    });
    cargo.push({ name: "cargo test", command: ["cargo", "test", "--workspace", "--all-targets"] });
  }
  if (cargo.length > 0) lanes.push(cargo);
  return lanes;
}

function git(...args) {
  return execFileSync("git", args, {
    cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024, stdio: ["ignore", "pipe", "ignore"],
  });
}

/** Everything that differs from where this branch left `base`, or null when git cannot say. */
function changedPaths(base) {
  for (const ref of base ? [base] : ["origin/develop", "develop"]) {
    try {
      const fork = git("merge-base", ref, "HEAD").trim();
      const changed = git("diff", "--name-only", "--no-renames", "-z", fork, "--");
      const added = git("ls-files", "--others", "--exclude-standard", "-z");
      return [...new Set(`${changed}\0${added}`.split("\0").filter(Boolean))];
    } catch {
      if (base) throw new Error(`cannot compare with "${base}": git does not know that ref`);
    }
  }
  return null;
}

function contents(paths) {
  return paths.map((path) => {
    try {
      return readFileSync(resolve(root, path), "utf8");
    } catch {
      return null;
    }
  });
}

/** The two ends of a long output: the first failures, and the tool's own summary. */
export function shortened(text, ends = 40) {
  const lines = text.trimEnd().split("\n");
  if (lines.length <= ends * 2 + 1) return lines.join("\n");
  return [...lines.slice(0, ends), `... ${lines.length - ends * 2} lines left out ...`, ...lines.slice(-ends)].join("\n");
}

/** Run one step, holding its output back until it has something to complain about. */
function run(step, env) {
  const started = performance.now();
  const before = contents(step.generates ?? []);
  return new Promise((done) => {
    const [command, ...args] = step.command;
    const child = spawn(command, args, { cwd: root, env, stdio: ["ignore", "pipe", "pipe"] });
    const output = [];
    child.stdout.on("data", (chunk) => output.push(chunk));
    child.stderr.on("data", (chunk) => output.push(chunk));
    let settled = false;
    const finish = (code, note = "") => {
      if (settled) return;
      settled = true;
      const after = contents(step.generates ?? []);
      const stale = (step.generates ?? []).filter((_, index) => before[index] !== after[index]);
      const ok = code === 0 && stale.length === 0;
      const seconds = ((performance.now() - started) / 1000).toFixed(1);
      console.log(`${ok ? "  ok  " : " FAIL "} ${step.name} (${seconds}s)`);
      if (code !== 0) console.log(`${shortened(Buffer.concat(output).toString("utf8"))}${note}\n`);
      if (stale.length > 0) console.log(`Out of date, now regenerated, commit it: ${stale.join(", ")}\n`);
      done({ name: step.name, ok });
    };
    child.on("error", (error) => finish(1, `\n${error.message}`));
    child.on("close", (code) => finish(code ?? 1));
  });
}

async function main() {
  const { values } = parseArgs({
    options: {
      all: { type: "boolean", default: false },
      quick: { type: "boolean", default: false },
      list: { type: "boolean", default: false },
      base: { type: "string" },
      jobs: { type: "string" },
    },
  });
  const paths = values.all ? null : changedPaths(values.base);
  const selected = selectChecks(paths ?? []);
  const lanes = planLanes(selected, values);
  console.log(paths === null
    ? "Every check:"
    : `${paths.length} changed file${paths.length === 1 ? "" : "s"}:`);
  if (values.list) {
    for (const step of lanes.flat()) console.log(`  ${step.name}`);
    return;
  }

  const env = { ...process.env };
  if (values.jobs) env.CARGO_BUILD_JOBS = values.jobs;
  else env.CARGO_BUILD_JOBS ??= "1";
  const results = await Promise.all(lanes.map(async (lane) => {
    const done = [];
    for (const step of lane) done.push(await run(step, env));
    return done;
  }));
  const failed = results.flat().filter((result) => !result.ok);
  if (failed.length > 0) {
    console.log(`\n${failed.length} failed: ${failed.map((result) => result.name).join(", ")}`);
    process.exitCode = 1;
  } else {
    console.log("\nAll clean.");
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  main().catch((error) => {
    console.error(error.message);
    process.exitCode = 1;
  });
}
