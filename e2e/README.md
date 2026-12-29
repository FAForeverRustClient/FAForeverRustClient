# End-to-end tests

A local FAF, as far as a 1v1 needs it: sign-in, matchmaker, game and rating.
Nothing here talks to the live servers.

Needs Docker with Compose, and Node.

- `node e2e/stack.mjs up` starts the stack and waits until every service answers.
- `node e2e/login-check.mjs` signs two test players in.
- `node e2e/client-check.mjs` does the same with the client's own runtime and
  lobby code (`crates/faf-app/tests/e2e_stack.rs`). It needs Rust and `faf-uid`:
  `node scripts/ensure-faf-uid.mjs`, or `FAF_UID_PATH` for a copy elsewhere.
  It also plays a 1v1: two clients search, are matched, launch, and are rated.
  Forged Alliance and the ICE adapter are a stand-in there
  (`e2e_stack/fake_game.rs`), so it says nothing about either.
- `node e2e/stack.mjs status` and `logs` show what is running.
- `node e2e/stack.mjs down` removes the stack and its data.

The lobby is at `ws://localhost:18003/`, which is what `FAF_LOBBY_URL` takes.

The versions are set in `compose.yaml`. `BROKER_VERSION`, `SERVER_VERSION`,
`GAME_SERVICE_VERSION`, `PLAYER_SERVICE_VERSION`, `RATING_SERVICE_VERSION` and
`DB_VERSION` replace one for a run. `DB_VERSION` has to be a tag that
FAForever/db has too, because the test data comes from there.

A match that is cut off, by stopping the test for instance, stays open on the
server for five minutes. `down` and `up` give a clean stack at once.

## In CI

`.github/workflows/e2e.yml` runs `client-check.mjs` on every pull request that
can change the Rust side, with the versions pinned in `compose.yaml`. Every
night it runs with the newest published versions instead, release candidates
included (`newest-versions.mjs`). When a night fails and the pull requests do
not, FAF changed something: the run's summary names the versions, and
`faf-services-log` holds what the services said.
