# Development tools

What helps while working on the client. None of it is in a build: the code is
in `ui/src/dev`, and `main.tsx` only loads it under Vite's dev server. The native
client has the same inspector (F9), recordings and `.env.local` in its debug
builds, from `gpui-client/src/dev`; a recording made in either plays in both. See
[`gpui-client/README.md`](../gpui-client/README.md#development-tools).

## The interface in a browser

```bash
pnpm dev                # then open http://localhost:5173
```

Without the desktop shell the page gets a stand-in backend with made-up data,
so interface work needs no Rust build and no login. The address picks what it
starts with, and the inspector can switch later:

| Address | State |
|---|---|
| `/` or `/?scenario=lobby` | Signed in, with games, chat, players, maps and replays |
| `/?scenario=empty` | Signed in, every main list loaded and empty |
| `/?scenario=login` | The sign-in screen |

The stand-in answers tab changes, most settings, signing in and out, and chat.
Everything else is sent and stays unanswered, which the inspector marks, so a
tab whose data no scenario holds stays empty or loading. For more, use
`FAF_FAKE_AUTH=1 pnpm run tauri dev`, which runs the real services against
fakes. Nothing is saved: a reload starts over.

A new scenario goes into `ui/src/dev/scenarios.ts`. It is typed against the
generated bindings, so it cannot fall behind the Rust state unnoticed.

## The inspector (F9)

In the browser and in `pnpm run tauri dev`, F9 opens a panel with the last 500
commands, updates and snapshots. Selecting one shows its payload and which
paths of the state it changed. With nothing selected it shows the current
state, one slice at a time. It sees `ipc/client.ts` and the store, not the
calls in `ipc/native.ts`.

## Recordings

**Record** in the inspector keeps the current state and everything after it, up
to 20,000 entries. **Stop recording**, then save or copy it. In the browser
mode, **Open recording** plays it back at its own pace, faster, or one entry at
a time. Recorded commands are listed, never carried out.

The file is made for a bug report, so people are taken out before it exists:
account names, clans, account ids and game ids are replaced, the same one
always by the same stand-in, chat and other written text becomes x's, and
tokens, passwords, addresses and home folders are removed. That goes by field
name (`ui/src/dev/redact.ts`), so **read a recording through before sharing
it**, and add a new personal field there when the state gains one.

A recording holds the state as its client version had it. One made before the
state changed shape may not play in a newer client.

## Local settings

Copy `.env.example` to `.env.local`. `pnpm run tauri dev` reads it, a variable
set in the terminal wins over it, and a build never reads it.

## Checking before a push

```bash
pnpm check              # what CI would run for the changes against develop
pnpm check --quick      # without clippy, cargo test, generated files and the build
pnpm check --list       # only say what would run
```

`--all`, `--base <ref>` and `--jobs <n>` are described in `scripts/check.mjs`,
with the few checks that are left to CI. To run the quick one on every push:
`git config core.hooksPath .githooks`.
