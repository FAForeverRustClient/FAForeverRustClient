# FAF Rust Client: Architecture

> **Status:** Active implementation. The core loop and primary client features are operational.
> **Stack:** Rust core with two frontends: the native GPUI client (`gpui-client/`), and the web client, a Tauri shell with a React frontend reusing the ForgeMapToolkit design system.
> **Prime directive:** one source of truth, fully state-driven UI, no per-tab logic drift, no refactoring storms.

This document is the contract for how the client is built. If a change violates a rule here, change the rule on purpose (with a PR to this file): don't quietly break it.

---

## 1. Core principle: one unidirectional loop across the Tauri boundary

The entire client is a single, unidirectional data-flow loop. State lives in Rust. The frontend holds a **reactive projection** of it. There is exactly one way state changes. The diagram shows the web client; the native client runs the same loop inside one process, without the boundary and the mirror (§4.1).

```
        ┌────────────────────── Rust backend (authoritative) ───────────────────────┐
        │                                                                            │
  UI ──Command──▶ Dispatcher ──▶ Service (effects via Ports) ──yields──▶ Event(s) ─┐ │
  ▲                                                                                │ │
  │                                 ┌──────── pure reduce(state, event) ◀──────────┘ │
  │                                 ▼                                                 │
  │                           AppState  (THE single source of truth)                 │
  │                                 │                                                 │
  └──────── store mirror ◀──emit─── │ (the SAME Event, serialized to the frontend)    │
            (Zustand)                                                                 │
        └────────────────────────────────────────────────────────────────────────────┘
```

### Non-negotiable rules

1. **State changes only inside a pure reducer**, by applying an `Event`. Nothing else mutates `AppState`.
2. **Services never mutate state.** They perform side effects (IO) and *emit events*.
3. **The window receives revisioned `FrontendUpdate` values captured from Rust.** Smaller slices use authoritative replacements; settings use authoritative preference-group assignments. Explicitly listed data-heavy slices retain compact event deltas, whose frontend reducers are pinned by conformance tests (§3.6).
4. **Domain decisions belong in Rust.** Tabs select state and dispatch commands; presentation state stays local. Latency-sensitive per-keystroke rules may have frontend twins pinned by conformance fixtures.
5. **Command results return as events, not as `invoke` return values.** Direct native returns are reserved for snapshots and scoped desktop facilities such as file dialogs, notifications and window focus, centralized in `ui/src/ipc`.

This is Redux/Elm, but the store lives in Rust and the frontend store is its projection.

---

## 2. Crate structure (4-crate workspace)

We start lean. Internal module boundaries are real and enforced by review; crates are split out later only when a module earns its own compile boundary.

```
rust-client/
├─ Cargo.toml                 # workspace
├─ crates/
│  ├─ faf-domain/             # PURE. Zero IO, no tokio.
│  │   ├─ state/              #   one file per slice: session, chat, lobby, vault, social, settings
│  │   ├─ events.rs           #   AppEvent = enum of per-domain event enums
│  │   ├─ commands.rs         #   AppCommand = enum of per-domain command enums
│  │   ├─ reducer.rs          #   reduce(&mut AppState, &AppEvent): pure, total, tested
│  │   ├─ frontend.rs         #   what the web client's mirror is sent for each event (§3.5)
│  │   └─ protocol/           #   wire DTOs + encode/decode, one module per format or protocol. Pure.
│  │
│  ├─ faf-app/                # ALL async + IO lives here.
│  │   ├─ ports/              #   external-boundary traits; `ports/mod.rs` is canonical
│  │   ├─ infra/              #   concrete Port impls (the ONLY place with real IO)
│  │   ├─ services/           #   business logic, one module per feature
│  │   └─ runtime/            #   Dispatcher, event bus (broadcast), the reduce loop, lifecycle
│  │
│  └─ faf-ipc/                # specta contracts: domain/shell DTOs + owned TS export
│
├─ src-tauri/                 # thin Tauri binary: run() assembles commands.rs, startup.rs
│                             #   (builds faf-app, forwards every update -> emit()),
│                             #   window.rs + navigation.rs, tray.rs. ~no logic.
│
├─ gpui-client/               # the native client: a Cargo workspace of its own on
│                             #   faf-app + faf-domain, views per tab, no logic of its own
│
└─ ui/src/                    # React frontend (ForgeMapToolkit design system)
   ├─ design-system/          #   reused primitives + CSS tokens (tokens.css, primitives.css)
   ├─ ipc/                    #   generated types + typed client/native bridges
   ├─ shared/                 #   what two features both need: components/ hooks/ rules/ format/
   ├─ store/                  #   Zustand store + reducers/<slice>.ts (twins of faf-domain state/)
   └─ features/<tab>/         #   container (selectors + dispatch) + view (primitives only);
                              #   a module: imports shared/, never a sibling feature
```

### Dependency direction (crate graph and architecture checks)

```
faf-domain   ← no workspace crate dependency; pure data/codec dependencies
faf-app      ← depends on faf-domain        (ports → domain, services → ports+domain, infra → ports)
faf-ipc      ← depends on faf-domain
src-tauri    ← depends on faf-app + faf-ipc
ui/          ← depends on generated faf-ipc TS bindings only
gpui-client  ← depends on faf-app + faf-domain (never on faf-ipc or src-tauri)
```

A service can **never** reach a socket or the filesystem directly: only through a `Port` trait. `infra` is the only module allowed to do real IO. This is what makes everything testable and stops coupling rot.

Services and infra share a crate, so the compiler does not enforce this; `scripts/check-architecture.mjs` does, for exactly what it checks: no `crate::infra` path in a service, no `std::fs`/`tokio::fs` in a service, no service calling another service's `handle` directly (that goes through `runtime::run_command`), no settings event emitted outside the settings service (that goes through `ctx.settings.merge_and_emit`), and no clock read (`SystemTime::now` and friends) in `faf-domain` outside test code. A passing check means those rules hold, not that every boundary in this document does.

### Why these 4 crates

- **`faf-domain`** is pure and independent of IO and async runtimes, so the reducer and protocol codecs: the bulk of the logic: are trivially unit-testable with zero setup.
- **`faf-app`** quarantines all async/IO. `ports`/`infra`/`services`/`runtime` are separate *modules* now; any can be promoted to its own crate later without moving logic.
- **`faf-ipc`** isolates the type-generation boundary so backend and frontend types can never drift (see §3.7).
- **`src-tauri`** stays thin: it's glue, not logic.

---

## 3. Shared state design (the core)

### 3.1 One state struct, composed of slices

```rust
// faf-domain/state/mod.rs
#[derive(Clone, Default, Serialize, specta::Type)]
pub struct AppState {
    pub session:  SessionState,
    pub auth:     AuthState,
    pub chat:     ChatState,
    pub lobby:    LobbyState,
    // …one field per module in `faf-domain/src/state/`
}
```

Each slice lives in its own file with its own reducer and tests. `AppState` is pure aggregation: it has no methods beyond dispatching `reduce` to slice reducers. **No god struct.**

### 3.2 Events: the only mutation, shared with the frontend

```rust
// faf-domain/events.rs
#[derive(Clone, Serialize, Deserialize, specta::Type)]
pub enum AppEvent {
    Session(SessionEvent),
    Auth(AuthEvent),
    Chat(ChatEvent),
    Lobby(LobbyEvent),
    // …one variant per state slice
}
```

Namespaced **enum-of-enums**, never one flat enum: this keeps the event surface from exploding as features land.

### 3.3 The reducer: pure and total

```rust
// faf-domain/reducer.rs
pub fn reduce(state: &mut AppState, event: &AppEvent) {
    match event {
        AppEvent::Session(e) => session::reduce(&mut state.session, e),
        AppEvent::Chat(e)    => chat::reduce(&mut state.chat, e),
        AppEvent::Lobby(e)   => lobby::reduce(&mut state.lobby, e),
        // …each slice reducer is pure and sees only its slice
    }
}
```

No IO, no async, no `Result`. Tested as plain `(state, event) -> state` assertions. **This single function is the entire mutation surface of the app.**

### 3.4 Services emit events; they never touch `AppState`

```rust
// crates/faf-app/src/services/streams.rs
pub async fn handle(cmd: StreamsCommand, ctx: &ServiceCtx, out: &EventSink) {
    match cmd {
        StreamsCommand::Check => check(ctx, out).await,
    }
}
```

`check` calls `ctx.ports.streams.list_live().await` and emits `StreamsEvent::Loaded` or `StreamsEvent::LoadFailed`. Service handlers return `()`; domain failures are events, not a handler `Result`.

Testable with a **mock `Ports`** and an event-capturing `EventSink`: no network, no Tauri.

### 3.5 The runtime loop (faf-app/runtime)

```
commands in (mpsc) ──▶ Dispatcher routes to Service
                          Service drives Ports, emits Events (broadcast)
                              ├─▶ reduce(&mut AppState, &event)     (authoritative state)
                              └─▶ broadcast event to src-tauri ──▶ emit("app://event")
```

The ordinary backend subscriber stream remains `AppEvent`. For the window, `EventSink::emit` captures an authoritative `FrontendUpdate` under the same state guard as reduction and revision assignment. Reading the slice later in the shell would mislabel newer state with an older revision. Data-heavy slices instead retain their original event, which the shell moves into a compact update without duplicating its payload. `faf-domain/src/frontend.rs` exhaustively decides which path every event uses; adding a state slice or event requires an explicit decision. See [State updates](STATE_UPDATES.md) for the current boundary and payload tradeoffs.

Which commands may run together is declared in one table,
`faf-app/runtime/command_policy.rs`. For every command it names a lane
(ordinary, or priority for releases and navigation) and an admission rule:

- concurrent;
- single-flight on a key: a second command of that kind while one runs is dropped;
- serial on a key: commands of that kind run one after another, in dispatch order;
- latest on a key: a newer read cancels its predecessor future;
- service-guarded: the service holds a guard over part of the command or across
  commands (the lobby and chat sockets, the join slot, sign-in, settings), named in
  the table so it is still the whole story.

The match is exhaustive, so a new command does not compile until its policy is
chosen. `CommandAdmission` enforces it where a command leaves its queue, and
`runtime::run_command` applies it when one service starts another's command.
`docs/CONCURRENCY.md` generates its lane, admission, key, guard and start/release tables from the exhaustive policy matches. A normal library test rejects drift and names the regeneration command. Prose records cancellation guarantees, runtime exceptions and the tests that pin them.

Where a slice's policy splits its commands into a set, the type carries the set
rather than three lists kept in step. `TourneyCommand` is an untagged pair of
`TourneyRead` and `TourneyWrite` (the wire format is the inner enums' own
`{ type, payload }`): the table says `TourneyCommand::Write(_)` is serial on
`Key::TourneyWrite`, and the service's router and write handler match the halves
exhaustively, with no fallback arm.

`Latest` admission cancels an older future, but services still own response and commit ordering. Concurrent reads and work that outlives its caller use `LatestRequest` generations or `NewestAnswer` tickets in `faf-app/runtime/policies.rs` so stale successes and failures cannot overwrite newer results. Replay details, replay analysis and unit-history selections also have runtime-specific read slots outside `ServiceGuard`.

Each service owns an operational context (its generations, locks and
cancellation tokens) defined in its own module with private fields; `ServiceCtx`
holds one per service. What another service needs is a named method on the
owner's context, so a cross-domain dependency is visible where it is used.

### 3.6 Frontend mirror

The immutable update router is `ui/src/store/reducer.ts`. It assigns Rust-produced state for migrated slices and applies preference-group assignments without normalizing them again. Only explicitly retained compact deltas reach slice reducers under `ui/src/store/reducers/`. Rust exports their names as `DELTA_EVENT_KINDS`, and the architecture check rejects replica reducers outside that list. `ui/src/App.tsx` assembles `RevisionedMirror`, connects its hydrate/apply callbacks to `useAppStore`, subscribes through `ipc.onMessage`, and requests the initial snapshot after subscription. `ui/src/ipc/client.ts` owns the single `app://event` listener carrying generated `FrontendMessage` values.

One ordinary delta subscription and one reducer keep the slices mirrored. A separate,
normally idle snapshot channel repairs the mirror if the bounded backend broadcast
receiver ever lags; it is a recovery path, not a second source of mutations. Tabs
only select state and dispatch typed commands. `RevisionedMirror` also verifies that
ordinary event revisions are contiguous. It buffers an event that crosses a gap,
coalesces concurrent recovery requests, replaces the mirror from a fresh snapshot,
and only then drains contiguous buffered events. An out-of-order delta is never
applied to a state that may have missed an earlier mutation.

This is an explicit tradeoff, not a permanent assumption. Run
`pnpm measure:state-sync [snapshot.json]` to measure serialized snapshot size and
frontend JSON cost. The checked-in conformance fixture is useful for a repeatable
lower-bound measurement, but it is not representative of a populated chat, vault,
or replay session. Do not replace delta reduction with snapshot-per-event delivery
until a captured live snapshot has been measured at realistic event rates.

### 3.7 Type safety across the boundary: kills the #1 refactor source

The owned exporter in `crates/faf-ipc` uses plain `specta`, `specta-serde` and `specta-typescript`. `cargo run -p faf-ipc --bin export-bindings` writes `ui/src/ipc/bindings.ts` from `AppCommand`, `AppEvent`, `AppState` and registered domain/shell DTOs, including the native bridge and snapshot envelope types. The same export writes `ui/src/ipc/initialState.ts` from `AppState::default()`. CI checks generated output for drift. There is no `tauri-specta` integration.

Type generation does not generate behaviour. The remaining compact-delta reducers and selected latency-sensitive rule helpers are hand-written twins, pinned for covered scenarios by Rust-produced conformance fixtures. Migrated slices instead receive the result of Rust's behavior directly. UI-owned presentation types and local draft state remain hand-written. Conformance scenarios exercise every event variant; generated ordering tests continue to exercise the slices that still have replica reducers.

---

## 4. Frontend / UI integration (ForgeMapToolkit design system + Zustand)

This section describes the web client; §4.1 the native one.

The ForgeMapToolkit design system is the **view layer only**.

- **`design-system/`**: existing tokens + primitives lifted in as-is (`tokens.css`, `primitives.css`, primitive components). It stays a pure presentation library.
- **A feature is a folder, not a class:** `features/<tab>/` owns its view and focused
  subcomponents. Small features may colocate selection and presentation in one file;
  larger features extract dedicated components and pure helpers as they grow, and
  split into sub-folders along the tab's own sub-destinations once one level stops
  being readable (`lobby/matchmaker/`, `replays/live/`).
- **A feature is a module:** it imports from the foundation directories and from
  itself, never from a sibling feature. What two features both need moves down into
  `shared/` (sorted by kind: `components/`, `hooks/`, `rules/`, `format/`).
  `scripts/check-architecture.mjs` enforces this; the handful of real cross-feature
  dependencies are allow-listed there with the reason for each. `shell/` and `nav/`
  compose every tab and are exempt.
  - Feature views select backend state and dispatch typed commands.
  - Presentational subcomponents receive data and callbacks through props and compose
    design-system primitives.
  - Mature multi-view features keep their workspace shell small and give each tab,
    advanced form, and reusable card/detail family its own module.
  - Feature-specific CSS lives beside its feature; the global stylesheet is reserved
    for shell layout, shared patterns, and cross-feature responsive rules.
  - There are **no "element classes."** Composition of primitives only. This structurally prevents "too many classes for simple UI elements."
- **One IPC boundary + one ordinary event stream** for the entire app, plus the
  snapshot-only lag recovery described above. `ipc/client.ts` owns typed domain
  commands and events; `ipc/native.ts` owns narrow desktop facilities such as file
  dialogs, notifications, external URLs and window focus. Features never import
  Tauri packages directly. `pnpm run architecture` enforces both this rule and the
  Rust service/infra dependency direction in CI.
- **Store:** Zustand slices mirror the backend slices. The root reducer is only an
  event router; each domain owns its pure frontend slice reducer (§3.6).
- Routing uses the typed `TABS` and `TAB_ORDER` registry in `ui/src/features/nav/tabs.tsx`; `AppShell` renders the active view selected by `state.nav.activeTab`. There is no `tabRoutes` registry.

Net effect: restyle freely without touching logic; add a tab without touching any other tab.

### 4.1 The native client

`gpui-client/` is a second frontend, not a second client: the same `faf-app` core, the same commands, the same `AppState`. Three things differ from the web client:

- **No mirror.** Views read `AppState` through `Core::read` and dispatch commands to the core directly. `src/core.rs` turns the event stream into `StateChanged` notifications that name the changed slices, so a view redraws only for what it shows. When it falls behind the stream, every view refreshes. Neither `faf-ipc`, the generated bindings nor the reducer twins are involved.
- **No second copy of a rule.** Where the web client has a TypeScript twin of a domain rule for speed, the native client calls the Rust original.
- **Shared sources, not shared code.** Colours and lengths come from `ui/src/design-system/tokens.css`, strings from `ui/src/i18n/catalog/`, icons and map shaders from `ui/src` too, read at build time. `GPUI_INPUTS` in `scripts/ci-changes.mjs` lists them, and a change to one builds the native client in CI.

What the core lacks for either frontend is added to the core, never worked around in a view. The working rules are in [`gpui-client/README.md`](../gpui-client/README.md).

---

## 5. External boundaries → Ports

Each external system is a `Port` trait in `faf-app/ports`, implemented in
`faf-app/infra`, and mockable in tests. The canonical, compile-checked list is
the [`Ports` bundle in `crates/faf-app/src/ports/mod.rs`](../crates/faf-app/src/ports/mod.rs).
Do not duplicate that list here: adding a port must update the bundle, while a
hand-maintained documentation table can silently drift.

A broad system is several traits cut by capability rather than one wide trait
(`ports/replay.rs`, `ports/tourney.rs`). The real adapter and the offline fake
implement them all and one instance fills every slot, so state written through
one is read through another; a test double implements only the trait it
exercises and takes the fake for the rest.

Read-only request ports may use `ports::RequestError` when the frontend can act
on the distinction between expired authentication, temporary unavailability,
missing resources, rejected input and an unexpected client/response failure. The
co-op path is the reference vertical slice. `infra::jsonapi::fetch_document_typed`
preserves the category; the older `fetch_document` wrapper intentionally remains
for adapters whose state and UI still accept only a sentence. Do not mechanically
migrate those ports until the category produces a real recovery action.

Long-lived/complex protocols (lobby, ICE) are each modeled as an **explicit state machine** inside their service, isolated and unit-tested.

The lobby socket is a transport for several domain slices, not the owner of those
slices. `services::lobby::connect` owns the connection lifecycle and
`handle_update` demultiplexes one `LobbyUpdate` at a time into lobby, social, and
notification events. Keep new server-pushed messages in
that named update boundary rather than growing the `LobbyCommand::Connect` arm.

---

## 6. Risks & how the design prevents refactoring storms

| Risk (past pain) | Structural prevention |
|---|---|
| BE/FE type drift | `specta` types and initial-state exports are CI-gated; hand-written reducer/rule twins have conformance coverage. |
| God state struct | `AppState` = slices, each its own file + reducer; aggregation only. |
| Event/command enum explosion | Namespaced enum-of-enums per domain; never one flat enum. |
| Services coupling to IO | `ports` traits + DI; services can't see `infra`. The workspace graph isolates crates; `scripts/check-architecture.mjs` checks service/infra imports and selected IO patterns within `faf-app`. |
| Per-tab logic drift | Tabs = select + dispatch only; one IPC module; logic lives in services. |
| Long-lived protocol complexity | Lobby/ICE modeled as explicit, isolated, unit-tested state machines. |
| Subprocess fragility (ICE, game) | Behind `ProcessPort`; lifecycle owned by launcher service; mockable. |
| "Invoke returns data" sprawl | State changes flow only as events; direct returns limited to pure queries. |
| Untestable async glue | Pure reducer + pure codecs + mockable ports = the bulk is testable without IO. |

---

## 7. Implementation history

The milestones below summarize the completed initial rollout. Current contracts are defined by §§1–6 and the linked source, rather than the historical feature and type shapes in this sequence.

### Phase 1: design (this document). Done.

### Phase 2: prove the loop end-to-end with one piece of state. Done.

1. **Workspace skeleton:** `faf-domain`, `faf-app`, `faf-ipc`, `src-tauri`, `ui/`. Everything compiles, empty.
2. **One slice:** `SessionState { backend_version: String, status: ConnectionStatus }`. Define `SessionEvent`, `SessionCommand`, and the pure slice `reduce`: **with unit tests**.
3. **Runtime loop:** `Dispatcher` (mpsc) + event `broadcast` + reduce step. One trivial `session` service handling a `Hello` command, emitting `BackendReady { version }`.
4. **Owned specta exporter:** export TS bindings; `src-tauri` forwards every `AppEvent` to `emit("app://event")`.
5. **Frontend loop:** typed IPC module + single `listen` hook + Zustand store with the `session` slice + mirror reducer. Status bar driven entirely by state.
6. **Prove it:** app start → FE dispatches `Hello` → service emits `BackendReady` → reducer updates Rust `AppState` → same event emits to FE → store updates → status bar renders. One closed, fully-typed loop, tested at the reducer level.

### Phase 3: first real feature (auth). Done.

Validated the "mechanical addition" claim by building the **auth** slice end-to-end and,
in doing so, the pieces Phase 2 stubbed:

- **Ports/infra layer** (`faf-app/ports/auth.rs`, `faf-app/infra/auth.rs`): an `AuthPort`
  trait with a `FakeAuth` impl, injected via a `Ports` bundle on `ServiceCtx`. The real
  OAuth2 provider lands later behind the same trait: service/slice/UI unchanged.
- **Concurrent dispatch**: the loop spawns each command handler so a slow effect (login)
  never blocks other commands; state mutation still funnels through the single `emit`.
- **State-driven routing**: the UI picks login vs. the active destination purely from `auth.status`: no
  router logic in components.
- **Mockability**: auth service tested (success + failure) by swapping the port, no IO.

### Phase 4: navigation + streaming lobby. Done.

Added the **nav** and **lobby** slices, exercising two things Phases 2–3 hadn't:

- **Streaming port** (`LobbyPort::connect` → `mpsc::Receiver<Vec<Game>>`): the first
  *server-push* boundary, vs. auth's request/response. The lobby service forwards each
  snapshot as a `GamesUpdated` event in a long-lived loop: which, thanks to per-command
  task spawning, never blocks other commands. This is the pattern chat/IRC/live-replay reuse.
- **Navigation in the source of truth**: `nav.activeTab` lives in `AppState`, changed via
  the same command→event loop. Deliberate: it lets backend logic drive the view (e.g.
  "joined a game → switch tab") and survives reconnects. Ephemeral widget state (hover, an
  open dropdown) still belongs in components, not here.
- **Multi-tab shell**: `AppShell` renders a `TabBar` + active-tab content as a pure switch
  on `nav.activeTab`. Adding a tab = add a `Tab` variant + a feature folder; no other tab changes.

### Phase 5+: remaining features as mechanical additions.

Each feature = *new slice + new service + new port impl*. None can introduce spaghetti: a service can't touch state, a tab can't touch logic.

- **CI + bindings-drift check. Done.** `.github/workflows/ci.yml` runs `cargo test`, `cargo clippy -D warnings`, `tsc --noEmit`, `vite build`, and a job that regenerates `ui/src/ipc/bindings.ts` and the store's initial state (`ui/src/ipc/initialState.ts`, from `AppState::default()`) and fails on any diff: the type-drift guard, enforced.
- **Real OAuth2. Done.** `faf-app/infra/oauth.rs` (`OAuthAuth`) implements `AuthPort` against FAF's Ory Hydra (Authorization Code + PKCE, loopback redirect listener, token exchange, keyring storage, `/me` lookup). `FakeAuth` stays for tests/offline (`FAF_FAKE_AUTH=1`). Service, slice and UI were untouched: the "swap the infra" claim, proven.
- **Real lobby protocol + disconnect/cancellation. Done.** `faf-app/infra/lobby_ws.rs` (`LobbyClient`) speaks the FAF lobby WebSocket protocol (`ask_session`→`auth`→`game_info`) behind `LobbyPort`, aggregating `game_info` into the open-games list. `LobbyPort` gained `disconnect()` and the slice a `Disconnect` command, retiring the Phase-4 debt; cancellation is a `CancellationToken` shared between `connect` and `disconnect`, exercised by both fakes and the real client. The shared `TokenStore` (`infra/session.rs`) carries the OAuth access token from auth to the lobby without ever entering `AppState`. Lobby auth's anti-smurf `unique_id` is produced by running FAF's official `faf-uid` executable (`FAF_UID_PATH`) with the server-issued session: we invoke the binary rather than reproducing its encryption. `LobbyClient` is selected automatically for account sessions; `FakeLobby` remains available through `FAF_FAKE_LOBBY=1` or the fully offline `FAF_FAKE_AUTH=1` mode.

- **Settings + theming (central UI system). Done.** A `settings` slice: the first *persisted* slice: holds the UI `theme` (a typed `Theme` enum, so the frontend can't pick an invalid theme). New `SettingsPort` + `FileSettings` (JSON in the OS config dir) persist it; `SettingsCommand::Load` runs at startup, `SetTheme` persists on change. The service shows the persistence pattern: it emits the event (single reduce chokepoint), then reads the *post-reduce* slice back via `EventSink::with_state` and hands it to the port: services still never mutate state, and unrelated slices are not cloned. The frontend projects `settings.theme` onto `<html data-theme>`; every component reads semantic CSS variables only, so the four shipped themes (`forgeDark`/`forgeLight`/`javaClient`/`pythonClient`) are pure token sets in `tokens.css`. A `Button` primitive centralizes control structure, and a dependency-free CI gate forbids hardcoded hex in component CSS. This is the contract that means a new design system never revisits a component file.

- **Tournaments. Done, and rebuilt once.** The first *role-gated write* surface, and the
  clearest demonstration of what the port boundary is for. It shipped against FAF's Challonge
  bridge (`ChallongeController` forwarding `/challonge/**` with FAF's own key), and was later
  repointed at `faf-tournaments`, the tournament team's own service, without the slice's
  *shape* changing: `TourneyPort` (since split by capability into the `Tourney*Port` traits)
  replaced `TournamentsPort`, `infra/tourney.rs` replaced the
  Challonge form encoding, and the service's read/write policies carried over untouched.

  Three conventions come out of it, and all three generalise:

  1. **A role in the client is visibility, never authorisation.** `Player::roles` is read
     from the identity token's `ext.roles` *without verifying the signature*, and can be
     overridden entirely by `FAF_FAKE_ROLES`. Both are sound because the value only decides
     whether a control is drawn: the server validates the token properly and answers 403
     regardless. Anything that treated a client-side role as permission would be trusting a
     value the client itself decoded.

     The tournament service goes one better and simply tells the client who it is: every
     `GET /api/t/{id}` carries a `viewer` block naming this account's entry, its team and
     whether it organises the event. That is taken as given rather than re-derived from the
     FAF id, because the server authorises every write against the same answer, and a second
     opinion computed here could only ever disagree with the one that counts.
  2. **A write reloads rather than patches.** Confirming a score advances the winner along
     the bracket, eliminates the loser and can finish the tournament outright, none of which
     is in the response. So the service re-reads the list and the open event after every
     mutation. Writes are serial in the command policy (`Key::TourneyWrite`) and detail reads carry a generation
     token (`TourneyContext::detail_generation`), because command order is not response order.
  3. **The server's refusal is the best error message available.** `faf-tournaments` answers
     400 and 403 with a sentence written for the player: which rating gate they missed, when
     check-in opens, how many replay ids are still wanted. `infra/tourney.rs` passes it
     through verbatim rather than mapping it to a category and losing it.

- **Entrants are FAF players, not strings. Done.** Challonge modelled an entrant as free
  text, which is why no FAF tournament tool has ever shown an avatar or a rating next to a
  bracket row; the client worked around it by smuggling the account id through Challonge's
  255-character `misc` field. `faf-tournaments` carries `fafId` as a first-class field, so
  the workaround is gone and the capability stayed: avatars, ratings, the player card and
  private messages all follow from the entry itself.

  Third-party markup never enters the state. Tournament descriptions, chat posts and rules
  pages are organiser-authored HTML, and they are reduced to plain text at the boundary by
  `protocol::markup` before they reach `AppState`. The Java client renders such content in a
  `WebView` it already treats as untrusted; here it would land in the client's own document.

- **Training hub. Done.** The tutorials tab became **Training**: a discovery and routing
  layer over FAF's training material rather than one more list of it. Documented in
  `docs/training-features.md`, including what was deliberately left out.

  Three conventions come out of it that are worth stating here:

  1. **A rule that runs on every keystroke may have a frontend twin, and the twin is
     pinned in the same change.** The library filter and the two form validators run per
     character typed, which a command round trip would make feel like the network. They
     live in `ui/src/shared/rules/trainingRules.ts` and are pinned by the `trainingFilters` and
     `trainingFormProblems` cases in the conformance fixture, recorded from the Rust
     functions rather than from anyone's reading of them. Everything not per-keystroke
     (which resources are recommended, in what order, and the composed text of a post)
     stays in Rust and reaches the view through the slice.
  2. **Personalisation reads state other tabs already loaded.** `profile_from_state` folds
     a rating, the recent maps, modes and factions out of `auth`, the matchmaker profile
     and the local replay archive. Nothing is fetched for the sake of a recommendation,
     which is what stops the hub being blank for the first seconds of every visit. It is
     also why the guard against reading a *stranger's* open player card exists: that slot
     is filled by clicking a name in chat.
  3. **The client composes; the player posts.** A replay review request and a content
     submission are both written here as a forum post, shown in full, and sent by the
     player. Neither crosses a port, because FAF has no endpoint for either, and posting
     in someone's name is not a thing this client does. What it removes is the part that
     actually stops people: find the channel, find the template, dig the replay id out of
     a file name.

  A fourth is a boundary correction rather than a new rule. Leniency belongs to the wire
  DTO, not to the state: the catalogue manifest is hand-edited, so every field of it
  defaults, but that is expressed by `ManifestDoc` in `infra/training.rs` rather than by
  `#[serde(default)]` on `TrainingResource`, which would have made every field optional in
  the generated TypeScript and pushed a hand-edited file's tolerance into every component
  that reads a resource.

  One thing `specta_serde` refuses outright, discovered here and worth knowing before
  reaching for it: `#[serde(alias = "…")]` on a type that crosses the boundary fails the
  bindings export, because an alias widens the deserialize-only input shape. A value
  renamed on the wire is migrated at the persistence boundary instead (see
  `infra/settings_file.rs`, where `Tab::Tutorials` becoming `Tab::Training` is translated
  on the way in: a settings document that fails to parse yields defaults for *everything*,
  so an unrecognised value would have cost the player every other setting in the file).

- **Catalogue maintenance, and a second identity. Done.** The training catalogue lives in
  its own Git repository, so the `guides` slice maintains it from inside the client:
  submissions are GitHub issues, verdicts are commits. Two things about it are new to this
  codebase and generalise.

  1. **A port may authenticate as somebody other than the FAF account.** `GuidesPort` writes
     as a GitHub identity, obtained through the device flow and kept in the OS keyring beside
     the FAF refresh token. That is why it is a separate port from `TrainingPort`, which only
     reads the published document and needs no credentials: the two halves of one feature
     have different auth, and folding them together would have given the read path a reason
     to hold a token it never needs.
  2. **Authorisation stays entirely server-side, and here the server is GitHub.** The accept
     and decline controls appear for anyone signed in; a commit from a non-collaborator is
     refused by GitHub and that sentence is shown verbatim. So the maintainer list is the
     repository's collaborator list, the audit trail is the commit log, and the client holds
     no notion of who a trainer is. This is the same rule as `Player::roles`, taken to its
     conclusion: the client never even computes an opinion to be wrong about.

  A third point is about shape rather than policy. A submission's issue body is written by
  the client and read back by it: a filled-in GitHub issue form, one `### ` heading per
  field, the same shape GitHub writes for the repository's own issue form. There is no
  JSON in it and no id; the id is derived from the title. Because the client authored the
  form, accepting is a *copy* rather than a rewrite, which is what makes a one-press
  accept honest rather than a form that reopens everything the author already answered.
  Headings inside the guide text are part of the guide, not field boundaries.

The initial rollout is complete: chat, vaults, launcher/ICE, replays, social features and the updater are implemented. The milestones above are implementation history, not pending work. Current changes follow the contracts and tests described above rather than this old rollout order.

---

## 8. Conventions (quick reference)

- New state? → add a **slice** + its reducer + tests in `faf-domain/state/`.
- New backend capability? → add a **command + event(s)** + a **service** in `faf-app/services/`.
- New external system? → add a **`Port` trait** + an **`infra` impl** + a **mock** for tests.
- New screen? → add a **`features/<tab>/`** folder in `ui/src` and a view in `gpui-client/src/views/`; either selects + dispatches, and composes the shared primitives.
- Never: mutate state outside a reducer; do IO outside `infra`; put logic in a component; hand-write a cross-boundary type.
