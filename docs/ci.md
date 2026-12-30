# Continuous integration

CI keeps the existing check names so branch protection does not need to change.
Every pull request runs the dependency advisory/licence checks, commit author
checks and the frontend job's inexpensive policy checks. The frontend job also
keeps its production dependency audit on every run.

Expensive checks are selected by `scripts/ci-changes.mjs`:

| Changed files | Expensive checks |
| --- | --- |
| Only `README.md`, Markdown under `docs/` or `changelog/` | None |
| `docs/CONCURRENCY.md`, whose generated tables a Rust test checks | Rust |
| Only `ui/` plus the documentation above | Frontend typecheck, lint, tests and build |
| Files under `ui/` that the native client embeds or parses (`GPUI_INPUTS`: strings, tokens, icons, sounds, map shaders and a few more) | Frontend plus the native client |
| Generated `ui/src/ipc/bindings.ts` or `ui/src/ipc/initialState.ts` | Frontend plus bindings regeneration |
| Reducer conformance JSON fixtures | Frontend plus Rust fixture regeneration |
| Only `gpui-client/` | The native client; its build setup (`Cargo.toml`, `Cargo.lock`, `build.rs`) also the installer upgrade |
| Rust sources and tests under `crates/` or `src-tauri/` | All but the installer upgrade, unless the client updater changed |
| Anything else, including scripts, workflows and dependency manifests | All |

"Rust" stands for four jobs: tests and clippy on Linux, the same on Windows, the
1v1 on a local FAF ([`e2e/README.md`](../e2e/README.md)) and the Android debug
build. The installer upgrade installs the published 1.2.1 on a Windows runner,
upgrades it with the installer built from the change and checks the result.

This deliberately avoids maintaining a complete build dependency map. Unknown
paths run everything. In particular, Markdown fixtures inside Rust crates are
code inputs, not documentation. Pushes to `main` and `develop` always run all
checks, regardless of the changed paths.

The selector reads the complete local Git diff between the pull request's base
and the checked-out merge commit, with rename detection disabled. This covers
all commits in the pull request, both sides of a rename, deletions and changes
beyond GitHub's API file-list limits. Full checkout history makes both commits
available. Missing history, invalid event data or a failed selector job cause
the expensive checks to run instead of silently skipping them. Cancellation
still stops superseded runs.

Run the selector's focused regression checks without installing dependencies:

```sh
node --test scripts/ci-changes.node-test.mjs
```

`pnpm check` uses the same selector for the changes in a working tree.

Rust caches stay separate per job, and are saved on `develop` only: a pull
request restores develop's, and one of its own would push the shared ones out of
the repository's limit. Release builds use no shared cache. Compare successful
GitHub job/step timings on equivalent code changes before expanding the cache:
larger archives can cost more to restore and save, and caching project outputs
does not by itself prove that Cargo can reuse them on a fresh checkout.
