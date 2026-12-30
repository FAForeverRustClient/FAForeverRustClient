# FAForever Client

A modular FAF (Supreme Commander: Forged Alliance Forever) client in **Rust**, with two
frontends on one core:

- the **native client** (`gpui-client/`, built with [GPUI](https://gpui.rs)): what the Windows
  installer carries from the release after 1.2.1 on, and a separate download for Linux;
- the **web client** (`src-tauri/` and `ui/`, Tauri and React, reusing the ForgeMapToolkit design
  system): the regular Linux packages and the Android app. Up to 1.2.1 it is also what the Windows
  installer starts by default.

Both show the same state and send the same commands. See
[`gpui-client/README.md`](gpui-client/README.md) for the native one.

Architecture is the contract: see [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).
One source of truth in Rust, a fully state-driven UI, no per-tab logic.

## Status

The unidirectional state loop is wired end-to-end and proven:

```
UI dispatch ─▶ Tauri command ─▶ service ─▶ event ─▶ reduce(AppState) ─▶ emit ─▶ store ─▶ UI
```

The native client runs the same loop without the Tauri command and the store: it dispatches to the
core and reads `AppState` directly.

The vertical slices that established the loop, each still the reference for its pattern:

- **session**: connection-status handshake.
- **auth**: login/logout via the **Port pattern** (`AuthPort`). Real provider `OAuthAuth`
  (FAF Ory Hydra, Authorization Code + PKCE); `FakeAuth` for tests/offline. State-driven
  login ↔ app routing. The login screen can remember the session using an OS-keyring
  refresh token and restore it silently on the next launch.
- **nav**: multi-tab shell; the active tab lives in `AppState` so the backend can drive
  navigation too.
- **settings**: persisted preferences (first: UI `theme`), loaded from disk on startup
  and saved on change via `SettingsPort` → `FileSettings`. The theme is type-safe across
  the boundary (a `Theme` enum) and applied as `<html data-theme>`. Four themes ship:
  `forgeDark` (default), `forgeLight`, `javaClient`, `pythonClient`: each a token set in
  `tokens.css`, so adding a theme touches no component.
- **lobby**: a live open-games list driven by a **streaming port** (`LobbyPort::connect`
  → snapshot stream → `GamesUpdated` events), with explicit `connect`/`disconnect`.
  Real provider `LobbyClient` (FAF lobby WebSocket protocol) is used for normal account
  sessions; `FakeLobby` remains available for offline mode. The connection flow is
  `GET user.faforever.com/lobby/access` → verified `wss://…/?verify=…` URL →
  `ask_session` → `auth` (token + `faf-uid` fingerprint) → `game_info`. The OAuth access
  token reaches the lobby via an in-memory `TokenStore`, never through `AppState`.

Everything since is the same shape, one slice plus service plus port each. 32 slices and 14
tabs today; `ls ui/src/features` and `crates/faf-domain/src/state/mod.rs` are the current
answer, and `docs/PROJECT_GUIDE.md` maps them:

- **play**: custom game browser and hosting, matchmaker with party and map pool vetoes,
  co-op, and Galactic War (a separate application this client only installs and starts).
- **chat**: IRC over a binary WebSocket, with reconnect after a suspend.
- **vault**: maps, mods, replays (vault, local and live spectate, with an analysis of the
  recorded commands), uploads, a 3D map view, and the Neroxis map generator.
- **community**: tournaments against FAF's own `faf-tournaments` service, leaderboards and
  player cards, clan management, moderation reports and reviews.
- **content**: news, a unit database, a training hub over a community catalogue kept in a Git
  repository, an events calendar built the same way, a link directory, and FAForever/fa's patch
  notes read in the client.
- **client**: settings with configurable game paths, notifications, a connectivity check,
  diagnostics, Discord presence, the web link, and client self-update from GitHub releases.
- **six languages** (`en`, `de`, `fr`, `ru`, `es`, `pl`): a missing translation falls back to
  English, and a missing key is a compile error. See `ui/src/i18n/`.

**CI** (`.github/workflows/ci.yml`) runs tests and clippy on Linux and Windows for the core and for
the native client, the frontend's lint, typecheck, tests and build, a 1v1 on a local FAF, an upgrade of
the Windows installer, an Android debug build, and checks that generated files are current.
[`docs/ci.md`](docs/ci.md) says which change runs what.

Env toggles for local dev, set in the terminal or in `.env.local` (copy `.env.example`):
- `FAF_FAKE_AUTH=1`: skip the browser login (offline fake auth)
- `FAF_FAKE_LOBBY=1` / `FAF_FAKE_CHAT=1`: keep either live service local while testing
- `FAF_FAKE_ROLES=ADMIN_KICK_SERVER,ADMIN_BROADCAST_MESSAGE`: comma-separated permission
  roles for the session, so role-gated UI can be built and screenshotted without holding
  the role. It reveals controls and authorises nothing: FAF still refuses every privileged
  call from an account that lacks the role. These two show the moderator tools in the
  player menu; the tournament service answers who the caller is per event instead.
- `TOURNEY_API_BASE=…`: point the tournament tab at a different faf-tournaments
  deployment, such as a local `node server.js`. Defaults to the live service.
- `FAF_REAL_LOBBY=1` / `FAF_REAL_CHAT=1`: legacy flags retained for existing launch scripts;
  live services are now the default for a real account session
- `FAF_ICE_ADAPTER_KIND`: overrides the Settings choice: `java` selects the
  production `faf-ice-adapter` (the default); `go` selects the experimental
  `faf-pioneer` backend.
- `FAF_UID_PATH`: optional path override for the `faf-uid` executable. `pnpm run tauri …`
  prepares the official helper in `natives/` automatically (<https://github.com/FAForever/uid/releases>);
  `FAF_UID_VERSION` can select a different release.
- `FAF_ICE_ADAPTER_JAR`: run this jar instead of the Java ICE adapter the client downloads itself
  (the newest [FAForever/java-ice-adapter](https://github.com/FAForever/java-ice-adapter) release,
  checked against the SHA-256 GitHub publishes for it, kept in the client's data folder under `ice_adapter/`)
- `FAF_JAVA_PATH`: override the Java 25+ executable. The client otherwise checks a bundled runtime, the official FAF Client installation, `JAVA_HOME`, then `PATH`.
- `FAF_ICE_ADAPTER_PATH`: run this executable instead of the `faf-pioneer` the client downloads itself
  (the highest numbered [FAForever/faf-pioneer](https://github.com/FAForever/faf-pioneer) release, pre-releases
  included, checked the same way, kept under `pioneer_adapter/`)
- `FAF_GAME_PATH`: path to `ForgedAlliance.exe` (its folder must hold `init_<mod>.lua`)
- `FAF_CLIENT_VERSION`: client version reported to the lobby (defaults to the crate version)
- `FAF_STATE_CENSUS=1` enables state size logging in release builds. Debug builds enable it by default. The first measurement runs two minutes after launch and repeats every 30 minutes.
- `FAF_LOG`: optional `tracing` filter for client diagnostics (for example
  `faf_app=debug,faforever_rust_client_lib=info,warn`); the default records client info and all warnings
- `FAF_ENVIRONMENT`: `production` (the default), `test` (`faforever.xyz`) or `local`
  (`faforever.localhost`, FAForever/gitops-stack run with `tilt up`). Moves every built-in FAF address to that
  domain, with a sign-in and cache of its own; wins over the choice under "For developers" on the sign-in
  screen. The variables below still replace single addresses. The stack must know this client's OAuth id (or
  set `FAF_OAUTH_CLIENT_ID`), and its names must resolve: its `create-hosts-file-content` prints the hosts file
  entries.
- `FAF_USER_API_BASE` / `FAF_API_BASE` / `FAF_HYDRA_BASE` / `FAF_LOBBY_URL`: endpoint overrides (e.g. staging)
- `FAF_REGION`: `ru` uses FAF's second set of addresses (`api.ru.faforever.com` and so on), for a network that
  cannot reach the usual ones; an endpoint override above still wins
- `FAF_WEB_LINK_URL`: where the web link connects (`docs/web-link.md`), such as a local web client's
  `ws://localhost:8098/api/link`. Defaults to `wss://webclient.faforever.com/api/link`.

These are the ones worth knowing. Single addresses, folders and download sources have overrides of
their own, each read where it is used: `grep -rn '"FAF_' crates src-tauri/src gpui-client/src`.

Packaged and development builds write daily `faforever-client.*.log` files to
the operating system's application log directory. At most seven files are
retained. Debug builds also mirror the structured log to the terminal; access
tokens, raw adapter output, local paths and network candidates are intentionally
excluded from these records.

## Layout

```
crates/
  faf-domain/   pure state + events + commands + reducer (no IO, no async)
  faf-app/      runtime loop, services, ports, infra
  faf-ipc/      generates ui/src/ipc/bindings.ts from the Rust types
gpui-client/    the native client, a Cargo workspace of its own on the same crates
src-tauri/      thin Tauri shell (commands + event forwarding), the Android project
                and the Windows installer's scripts
ui/             React frontend (ipc bridge, Zustand store, features); the native
                client reads its strings, colours, icons and map shaders from here
e2e/            a local FAF in Docker and the 1v1 played on it
scripts/        build and check scripts run through pnpm
changelog/      one snippet per pull request, combined into the release notes
vendor/         Valve's Steamworks library
docs/           ARCHITECTURE.md (the contract), PROJECT_GUIDE.md (the map),
                notes/ (dated research, not maintained). See docs/README.md.
```

## Develop

Prerequisites: Rust (stable), Node 24 (what CI uses), pnpm (via `corepack enable pnpm`), and the
Tauri prerequisites for your OS (on Windows: WebView2, already present on Win 10/11).
Dependency installation with npm or Yarn is intentionally rejected; use the pnpm
version pinned by `package.json`.

```bash
pnpm install                # frontend deps
pnpm run bindings           # regenerate ui/src/ipc/bindings.ts and initialState.ts from Rust
pnpm run tauri dev          # run the app (Vite + Tauri)
pnpm dev                    # the interface alone, in a browser, with made-up data
pnpm check                  # what CI would check for your changes
```

The native client is started from its own folder, and needs neither Node nor pnpm:

```bash
cd gpui-client
FAF_FAKE_AUTH=1 cargo run   # offline, with a local test account
```

[`docs/dev-tools.md`](docs/dev-tools.md) covers the browser mode, the inspector (F9) and session
recordings; [`CONTRIBUTING.md`](CONTRIBUTING.md) how a change gets in.

The Tauri command prepares the platform-specific helpers in the ignored `natives/`
directory, each pinned to a version and checked against a SHA-256 digest before it
is used: `faf-uid` for the anti-smurf fingerprint and a Java runtime for the Java ICE
adapter. Neither is committed. The ICE adapters themselves are downloaded by the client.
`pnpm run prepare:native` does the same on its own.

- `FAF_SKIP_UID_DOWNLOAD=1` skips its download for an offline or test run.
- `FAF_UID_PATH` points at a locally managed binary instead.
- Both are skipped when `FAF_FAKE_AUTH` is set without `FAF_REAL_LOBBY`, since nothing
  needs them in that mode.

Other commands:

```bash
cargo test                  # run Rust tests (reducer + loop)
pnpm run lint               # ESLint, including React Hooks rules
pnpm run typecheck          # tsc over the frontend
pnpm test                   # run frontend tests
pnpm run build              # build the frontend to ui/dist
```

### Android

The Android app is Tauri's mobile build of the same client, in its own Android project
`src-tauri/gen/android` (made once by `tauri android init`; its activity, manifest and
signing are ours). It needs JDK 17, the Android SDK with platform 36 and NDK 29.0.14206865, the
one the release workflow uses (`ANDROID_HOME`, and `NDK_HOME` pointing at that NDK), and the Rust
target:

```bash
rustup target add aarch64-linux-android        # x86_64-linux-android too for the emulator
pnpm exec tauri android build --apk --target aarch64
```

- `pnpm exec tauri`, not `pnpm run tauri`: the package script first downloads the desktop
  helpers (`faf-uid`, a Java runtime), which an Android build does not use.
- The release APK is signed with the keystore `ANDROID_KEYSTORE_PATH` names (with
  `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`), as the release
  workflow sets them from the `release` environment's secrets. The maintainers make that key and
  hold it: Android installs an update only with the installed app's key. Without it a build is signed with the
  standard debug key, for the builder's own devices only.
- On Android the TLS stack is rustls with Mozilla's roots (`crates/faf-app/Cargo.toml`), and the
  desktop-only parts (the tray, the single-instance and window-state plugins, the notification
  popup window) are behind `cfg(desktop)`. File and folder pickers are refused on Android: the
  system's picker hands back a content address, not a path. The app runs in landscape on phones
  (Android 16 lets a large screen rotate it): the page is the desktop one.
- The Android client is for watching replays and playing against the AI, and never connects
  to the FAF lobby: no matchmaker, no custom games, no hosting. That is decided at compile
  time. Not built for `target_os = "android"`: the lobby connection and the lobby service's
  online handlers (hosting, joining, the matchmaker, parties), the launcher's online
  preparation and the game's online launch, the ICE adapters and their connectivity check,
  and the upload of a recorded online game. `crates/faf-app/src/infra/no_lobby.rs` stands in
  for the ports, so no setting, flag or environment variable brings any of it back. The
  reason is in the state from startup, a request that needs the lobby is refused with it, and
  the Play tab says it. The web link and Galactic War are not offered there either.
- The game itself runs in an engine app the player installs and picks in Settings or before
  signing in: Play offline opens it for games against the AI, and Watch plays a replay in one that
  takes replays from the client. The same page shows the FAF versions it has installed and opens or
  shares its logs. [`docs/notes/android-game-launch.md`](docs/notes/android-game-launch.md) has the
  details.

## Conventions

When you add anything, follow [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) §8:

- New state → a **slice** + reducer + tests in `faf-domain/state/`.
- New capability → a **command + event(s)** + a **service** in `faf-app/services/`.
- New external system → a **`Port` trait** + an **`infra` impl** + a mock.
- New screen → a **`features/<tab>/`** folder in `ui/src` and a view in `gpui-client/src/views/`;
  either selects + dispatches, and composes the shared primitives.
- After changing cross-boundary types or a state default, run `pnpm run bindings`.

Never: mutate state outside a reducer; do IO outside `infra`; put logic in a component;
hand-write a cross-boundary type.

CI also enforces a few repository rules that no linter catches, including a ban on
em dashes across the whole tree. They are listed with the commands that reproduce
them in [`docs/PROJECT_GUIDE.md`](docs/PROJECT_GUIDE.md#9-repository-guardrails).

## Support the developers

If you enjoy the client, you can support its developers Seraphim-Noob and Nory on
[Ko-fi](https://ko-fi.com/rustclientdevs), or monthly on
[Patreon](https://www.patreon.com/cw/rustclientdevs). Contributions on either are split 50/50
between the two after fees. This is not a donation to FAForever itself. Patreon supporters
get a role on our Discord as a thank you, but no advantages in the client: it stays free and
the same for everyone.
