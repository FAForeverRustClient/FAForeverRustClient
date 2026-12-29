import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, posix, relative, sep } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { detectChecks, selectChecks } from "./ci-changes.mjs";

const all = { rust: true, frontend: true, bindings: true, conformance: true, gpui: true, installer: true };
const docs = { rust: false, frontend: false, bindings: false, conformance: false, gpui: false, installer: false };
const ui = { ...docs, frontend: true };

test("documentation and snippets retain only the always-on workflow guards", () => {
  assert.deepEqual(selectChecks(["README.md", "docs/ci.md", "changelog/snippets/fix.667.md"]), docs);
});

test("the concurrency doc runs the Rust test that checks its generated tables", () => {
  assert.deepEqual(selectChecks(["docs/CONCURRENCY.md"]), { ...docs, rust: true });
  assert.deepEqual(selectChecks(["docs/ci.md", "docs/CONCURRENCY.md", "ui/src/App.tsx"]), { ...ui, rust: true });
});

test("UI changes skip Rust compilation but generated contracts are still verified", () => {
  assert.deepEqual(selectChecks(["docs/ci.md", "ui/src/App.tsx", "ui/src/styles/app.css"]), ui);
  // The native client embeds the public folder, so that builds it as well.
  assert.deepEqual(selectChecks(["ui/src/App.tsx", "ui/public/icon.png"]), { ...ui, gpui: true });
  assert.deepEqual(selectChecks(["ui/name\nwith newline.ts"]), ui);
  for (const generated of ["bindings.ts", "initialState.ts"]) {
    assert.deepEqual(selectChecks([`ui/src/ipc/${generated}`]), { ...ui, bindings: true });
  }
  assert.deepEqual(selectChecks(["ui/src/ipc/client.ts"]), ui);
  for (const fixture of ["reducer-conformance.json", "reducer-conformance-helpers.json", "reducer-conformance-orderings.json"]) {
    assert.deepEqual(selectChecks([`ui/src/store/__fixtures__/${fixture}`]), { ...ui, conformance: true });
  }
});

test("Rust sources run every check but the installer, including Markdown fixtures", () => {
  for (const path of [
    "crates/faf-domain/src/protocol/fixtures/changelog.md", "crates/faf-app/src/lib.rs",
    "crates/faf-domain/tests/conformance_fixtures.rs", "src-tauri/src/commands.rs",
  ]) {
    assert.deepEqual(selectChecks([path]), { ...all, installer: false }, path);
  }
  // The updater starts the installer. The order of the paths does not matter.
  for (const path of [
    "crates/faf-app/src/infra/client_update.rs", "crates/faf-app/src/infra/client_update/installer.rs",
  ]) {
    assert.deepEqual(selectChecks([path, "crates/faf-app/src/lib.rs"]), all, path);
    assert.deepEqual(selectChecks(["crates/faf-app/src/lib.rs", path]), all, path);
  }
});

test("manifests, packaging and unknown paths run every check", () => {
  for (const path of [
    "crates/faf-app/Cargo.toml", "src-tauri/tauri.conf.json", "src-tauri/tauri.native-installer.conf.json",
    "src-tauri/windows/native-installer.nsh", "scripts/bundle-native-client.mjs",
    "Cargo.lock", ".cargo/config.toml", "package.json", "pnpm-lock.yaml", "pnpm-workspace.yaml",
    "scripts/ci-changes.mjs", ".github/workflows/ci.yml", "vite.config.ts", "vendor/new.json",
    "docs/build-input.json", "new-directory/source.ts", "ui-other/source.ts", "docs/README.md.rs",
  ]) {
    assert.deepEqual(selectChecks(["docs/ci.md", path]), all, path);
  }
  assert.deepEqual(selectChecks([]), all);
});

test("the native client's changes build it alone", () => {
  assert.deepEqual(selectChecks(["gpui-client/src/shell.rs"]), { ...docs, gpui: true });
  assert.deepEqual(selectChecks(["gpui-client/src/main.rs"]), { ...docs, gpui: true });
  assert.deepEqual(selectChecks(["gpui-client/Cargo.lock"]), { ...docs, gpui: true, installer: true });
  assert.deepEqual(selectChecks(["gpui-client/build.rs"]), { ...docs, gpui: true, installer: true });
  assert.deepEqual(selectChecks(["gpui-client/vendor/gpui-pre-windows/build.rs"]), { ...docs, gpui: true, installer: true });
  assert.deepEqual(selectChecks(["gpui-client/src/shell.rs", "crates/faf-app/src/lib.rs"]), { ...all, installer: false });
});

test("web files the native client embeds build it too", () => {
  for (const path of [
    "ui/src/i18n/catalog/en.ts", "ui/src/design-system/tokens.css", "ui/public/flags/de.png",
    "ui/src/features/nav/tabs.tsx", "ui/src/shared/chatEmoticons.ts",
  ]) {
    assert.deepEqual(selectChecks([path]), { ...ui, gpui: true }, path);
  }
  assert.deepEqual(selectChecks(["ui/src/features/chat/ChatView.tsx"]), ui);
});

// Every web file the native client reads at build time, from its own source.
function gpuiInputs() {
  const root = fileURLToPath(new URL("..", import.meta.url));
  const crate = join(root, "gpui-client");
  const found = [];
  const repoPath = (from, literal) => relative(root, join(from, literal)).split(sep).join(posix.sep);
  const walk = (dir) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      else if (entry.name.endsWith(".rs")) {
        const text = readFileSync(path, "utf8");
        for (const match of text.matchAll(/include_(?:str|bytes)!\(\s*"([^"]+)"/g)) {
          found.push(repoPath(dirname(path), match[1]));
        }
      }
    }
  };
  walk(join(crate, "src"));
  const build = readFileSync(join(crate, "build.rs"), "utf8");
  for (const match of build.matchAll(/manifest_dir\.join\("([^"]+)"\)/g)) {
    // A folder, such as the flags: any file in it.
    found.push(`${repoPath(crate, match[1])}/any.png`);
  }
  const shaders = readFileSync(join(crate, "build", "shaders.rs"), "utf8");
  for (const match of shaders.matchAll(/const SOURCES: &str = "([^"]+)"/g)) {
    found.push(`${repoPath(crate, match[1])}/any.ts`);
  }
  return found.filter((path) => path.startsWith("ui/"));
}

test("every web file the native client embeds selects its build", () => {
  const inputs = gpuiInputs();
  assert.ok(inputs.length > 10, `only ${inputs.length} inputs found`);
  for (const path of inputs) {
    assert.equal(selectChecks([path]).gpui, true, path);
  }
});

test("pushes and invalid event data cannot suppress checks", () => {
  assert.deepEqual(detectChecks({ event: "push" }), all);
  assert.deepEqual(detectChecks({ event: "pull_request", base: "--help", head: "HEAD" }), all);
  assert.deepEqual(detectChecks({ event: "pull_request" }), all);
});

test("the real Git diff covers the whole PR, renames, deletions and large file lists", (t) => {
  const cwd = mkdtempSync(join(tmpdir(), "faf-ci-changes-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const git = (...args) => execFileSync("git", args, {
    cwd, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"],
  }).trim();
  // Tree objects exercise the real diff without creating commits or identities.
  git("init", "--quiet");
  const blob = git("hash-object", "-w", "--stdin");
  const tree = (paths) => {
    git("read-tree", "--empty");
    execFileSync("git", ["update-index", "-z", "--index-info"], {
      cwd, input: paths.map((path) => `100644 ${blob}\t${path}\0`).join(""),
      stdio: ["pipe", "pipe", "pipe"],
    });
    return git("write-tree");
  };
  const base = tree(["crates/old.rs", "ui/old.ts"]);
  const docsHead = tree(["docs/old.md", "ui/old.ts"]);
  const detect = (head, from = base) => detectChecks({ event: "pull_request", base: from, head, cwd });
  assert.deepEqual(detect(docsHead), all, "moving Rust into docs still checks its removed source");

  const docsBase = tree(["docs/readme.md"]);
  const uiHead = tree(["docs/readme.md", "ui/new.ts"]);
  const snippetHead = tree(["docs/readme.md", "ui/new.ts", "changelog/snippets/fix.667.md"]);
  assert.deepEqual(detect(snippetHead, docsBase), ui, "a later snippet must not hide earlier UI commits");
  const output = join(cwd, "workflow-outputs");
  execFileSync(process.execPath, [fileURLToPath(new URL("./ci-changes.mjs", import.meta.url))], {
    cwd, stdio: ["ignore", "pipe", "pipe"], env: {
      ...process.env, GITHUB_EVENT_NAME: "pull_request", CI_BASE_SHA: docsBase,
      CI_HEAD_SHA: snippetHead, GITHUB_OUTPUT: output,
    },
  });
  assert.equal(readFileSync(output, "utf8"), "rust=false\nfrontend=true\nbindings=false\nconformance=false\ngpui=false\ninstaller=false\n");
  const deletedHead = tree(["docs/readme.md"]);
  assert.deepEqual(detect(deletedHead, uiHead), ui, "deleted UI files still need frontend tests");

  const manyDocs = Array.from({ length: 350 }, (_, index) => `docs/${index}.md`);
  assert.deepEqual(detect(tree([...manyDocs, "crates/last.rs"]), docsBase), all);
  assert.deepEqual(detect(tree(["docs/name with spaces.md"]), docsBase), docs);
  // Git for Windows rejects control characters in index paths; Linux accepts them.
  if (process.platform !== "win32") {
    assert.deepEqual(detect(tree(["ui/name\nwith newline.ts"]), docsBase), ui);
  }
  assert.deepEqual(detect("f".repeat(40)), all, "unavailable history runs all checks");
});
