# Documentation

Two kinds of document live here, and the difference matters more than the
filenames suggest.

## Living documents

Kept current. If the code and one of these disagree, that is a bug in the
document.

| Document | What it is |
|---|---|
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | The architecture contract: the layering rules, why they exist, and what is not allowed to cross which boundary. The README points every contributor here, and CI enforces parts of it. |
| [`PROJECT_GUIDE.md`](PROJECT_GUIDE.md) | The map: what each crate and directory is for, where to add a new state slice, command, port or screen, and one click traced end to end. |
| [`CONCURRENCY.md`](CONCURRENCY.md) | The overlap and cancellation contract per command key: what may run together, what is dropped or queued, what a cancel guarantees, which stale answers are discarded, and the test that pins each row. |
| [`STATE_UPDATES.md`](STATE_UPDATES.md) | How the web client is kept in step with the Rust state: which slices arrive whole, which as events, and how to check a change to that. |
| [`ci.md`](ci.md) | Which CI jobs a change runs, and why. |
| [`SMOKE_TEST.md`](SMOKE_TEST.md) | The checklist for a native build: joining, replays, tournaments and matchmaking against the real game and server, plus the log lines that carry the client's performance numbers. |
| [`design-philosophy.md`](design-philosophy.md) | Why the interface looks and behaves the way it does. |
| [`training-features.md`](training-features.md) | What the Training tab does, what it deliberately does not, and why. |
| [`training-catalogue.md`](training-catalogue.md) | The contract for the training library's published manifest: repository layout, the manifest format, and why it is a Git document rather than a service. |
| [`web-link.md`](web-link.md) | The web client steering this client: how the two are paired, what crosses the link, what a browser may ask for, and the deployment it runs through. [`web-link-protocol.json`](web-link-protocol.json) is the generated contract the web client tests against. |
| [`events-catalogue.md`](events-catalogue.md) | The same, for the community calendar the Events tab reads. Says which parts of that calendar the client already knows without being told. |
| [`streams.md`](streams.md) | Announcing FAF's Twitch stream: what a build needs for it and how to set it up. |
| [`vault-catalogue-cache.md`](vault-catalogue-cache.md) | The map and mod index kept on disk, and how it is brought up to date. |
| [`notifications-sounds.md`](notifications-sounds.md) | The notification sounds: what ships, how players add their own, how to change a default. |
| [`notification-testing.md`](notification-testing.md) | Previewing and testing notifications from the settings. |
| [`notes/android-game-launch.md`](notes/android-game-launch.md) | How the Android app starts the game in an engine app, and what the two exchange. In `notes/` because the code names that path. |
| [`dev-tools.md`](dev-tools.md) | The interface in a browser, the inspector, session recordings, local settings and `pnpm check`. |

The native client's documents are beside its code:
[`gpui-client/README.md`](../gpui-client/README.md),
[`BENCHMARKS.md`](../gpui-client/BENCHMARKS.md) and
[`vendor/README.md`](../gpui-client/vendor/README.md). The end-to-end tests are in
[`e2e/README.md`](../e2e/README.md), the release notes in
[`changelog/README.md`](../changelog/README.md).

[`development/`](development/) says where the game's patch notes from before the
published changelog come from, how they were imported, and how their pictures
are matched to units: [`historical-changelog.md`](development/historical-changelog.md),
[`early-changelog-sources.md`](development/early-changelog-sources.md) and
[`changelog-unit-icons.md`](development/changelog-unit-icons.md).
[`design/`](design/) holds one archived theme that nothing imports.

## Notes

[`notes/`](notes/) holds point-in-time work: research, audits, and drafts. They
were true when written and are **not** maintained afterwards. Each one carries
its date at the top. Read them for the reasoning that produced a decision, not
as a description of the client as it stands today.

| Note | Written | What it is |
|---|---|---|
| [`notes/feature-comparison.md`](notes/feature-comparison.md) | 2026-08-14 | Feature by feature comparison of this client against the Python and Java clients, as they stood then. |
| [`notes/feature-wishlist.md`](notes/feature-wishlist.md) | 2026-08-14 | Requests collected from players, with what has shipped since. |
| [`notes/neroxis-mapgen-comparison.md`](notes/neroxis-mapgen-comparison.md) | 2026-08-16 | How the map generator integration compares with the reference clients'. |
| [`notes/matchmaker-comparison.md`](notes/matchmaker-comparison.md) | 2026-10-01 | How the matchmaker's state compares with the Java and Python clients', difference by difference. |
| [`notes/tourney-migration.md`](notes/tourney-migration.md) | 2026-08-17 | Replacing the Challonge bridge with faf-tournaments: the decisions behind it. |
| [`notes/tourney-audit.md`](notes/tourney-audit.md) | 2026-08-18 | First audit of the tournament tab against the faf-tournaments service. |
| [`notes/tourney-features.md`](notes/tourney-features.md) | 2026-08-19 | What the tournament tab did then. Superseded by the inventory. |
| [`notes/tourney-inventory.md`](notes/tourney-inventory.md) | 2026-09-28 | The tournament tab against the tournament website, area by area and action by action. |
| [`notes/tourney-audit-2026-12.md`](notes/tourney-audit-2026-12.md) | 2026-12-11 | What faf-tournaments changed since November, and what the client does not have yet. |
| [`MAP_CATALOGUE_STATE.md`](MAP_CATALOGUE_STATE.md) | 2026-11-02 | How large the map and mod catalogues are on the way to the web client, and which of its files read which field. |
| [`notes/linux-support.md`](notes/linux-support.md) | 2026-09-10 | What was missing for Linux then. All of it has shipped. |
| [`notes/mobile-web-app.md`](notes/mobile-web-app.md) | 2026-09-26 | Proposal for a web client on phones. FAF's web client was built differently. |
| [`notes/faf-uid-service.md`](notes/faf-uid-service.md) | 2026-09-26 | The fingerprint service that proposal would have needed. |
| [`notes/moderation-request.md`](notes/moderation-request.md) | 2026-09-26 | What the moderators would have been asked about it. |
| [`notes/play-tab-showcase-draft.html`](notes/play-tab-showcase-draft.html) | 2026-08-14 | An early visual draft of the play tab. Never implemented as drawn. |

## Repository guardrails

CI enforces a handful of repository rules that no linter would catch. They are
listed in [`PROJECT_GUIDE.md`](PROJECT_GUIDE.md#9-repository-guardrails) with
the command that reproduces them locally, because a rule you can only discover
by pushing a red build is not a rule anybody can follow.
