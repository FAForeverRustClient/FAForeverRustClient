# Contributing

## Before you start

Work starts from an issue that a maintainer (SeraphimNoob01 / TimMasalme or
NoryGit) opened, or that SeraphimNoob01 confirmed in writing in the issue.
Please wait for that before writing code, so nobody's work is wasted.

## Setting up

You need Rust (rustup reads `rust-toolchain.toml`), Node 24 (`.nvmrc`), pnpm
through `corepack enable pnpm`, and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/) for your system.

```bash
pnpm install
pnpm dev                # the interface alone, in a browser, with made-up data
pnpm run tauri dev      # the whole web client
cd gpui-client && cargo run    # the native client
```

There are two frontends on one core. [`gpui-client/README.md`](gpui-client/README.md) says which
platform ships which, and the rules the native one follows.

Copy `.env.example` to `.env.local` for your own paths and toggles.
[`docs/dev-tools.md`](docs/dev-tools.md) covers the browser mode, the inspector
and session recordings. [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) is the
contract the code follows, [`docs/PROJECT_GUIDE.md`](docs/PROJECT_GUIDE.md) the
map of where things go.

## Before you push

```bash
pnpm check              # the checks CI would pick for this change
pnpm check --quick      # the same without clippy, cargo test and the build
```

To run the quick one on every push: `git config core.hooksPath .githooks`.

## The pull request

- **Changelog:** a change players notice gets one line in
  `changelog/snippets/<category>.<pr>.md`. See
  [`changelog/README.md`](changelog/README.md).
- **Dependencies:** a new one is explained in the pull request: what it does and
  why nothing here does it already, who publishes it and what else they publish,
  its licence, and how many dependencies it brings.
- **Commits:** only people author them. No `Co-authored-by:` or other
  attribution line for an AI assistant or a bot; CI refuses them.
