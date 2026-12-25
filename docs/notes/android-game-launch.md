# Starting the game on Android

The client targets [Draiget/scfa-re](https://github.com/Draiget/scfa-re).
[Android test builds](https://github.com/M3RT1N99/scfa-re/releases) come from
a fork of the same project. Both use `dev.draiget.scfare`. A build must include
[the Android launcher integration](https://github.com/Draiget/scfa-re/pull/756)
for the calls below. Older builds such as `aade4c8df` still open for offline play.

## Choosing the engine

The player installs the APK themselves and chooses it under **Settings → Paths**.
The client suggests only `dev.draiget.scfare`. **Show all apps** also lists
launchable apps so the player can find a fork with a different package name.
The manifest uses a package query and a launcher intent query for Android 11
and later. The client never downloads an engine or selects one automatically.

After the player accepts the warning, the client stores the package and
SHA-256 of its signing certificates. The package name alone confers no trust.
Upstream and test builds may have different signing keys. If the signer changes,
the player must choose the app again before the client queries or launches it.
On Android 9 and later a single signer can rotate keys with a verified signing
history. Multiple signers or older Android versions require the exact signer set.

## Android integration after 1.1.0

scfa-re authorizes `com.faforever.rustclient` with the 1.1.0 release signer
`01d2419f0b25b57c53dfaf214148f2574245690bf37a60774b7ac109b0c9d5a0`.
A debug client signed with another key receives no status row, token or logs.
The offline start uses the engine's launcher activity and needs no provider.

| Operation | Android interface |
|---|---|
| Read status | Query `content://dev.draiget.scfare.status/game_data` |
| Request a token or logs | Call `play_token` or `game_logs` on `content://dev.draiget.scfare.status` |
| Start a replay | Send `dev.draiget.scfare.action.PLAY` to `dev.draiget.scfare` for a result |
| Pass extras | Prefix each key with `dev.draiget.scfare.extra.` |

### Status

Read `game_running` (0 or 1) and the optional string `game_versions` from the
first row. scfa-re reports the active FAF version from `fa_path.lua`. An empty
string means no version is ready. The client also accepts a comma-separated
list. Hide the versions on a missing column, invalid value or refused query.
Show the APK's `versionName` separately. A status provider alone never
enables replay launch.

### Replay handoff

1. The player needs the game files, matching FAF version and map in scfa-re.
   The launcher does not install missing content.
2. Call `play_token` immediately before launch. The returned Bundle's `token`
   string is valid once for 60 seconds. A new request replaces it.
3. Set `TOKEN` (String), optionally `GAME_VERSION` (int) and `MAP` (lowercase
   folder hint) on the intent. The replay selects the map. Set the data to
   the client's `content://com.faforever.rustclient.fileprovider/…` URI and
   add `FLAG_GRANT_READ_URI_PERMISSION`. scfa-re copies up to 256 MiB into
   private storage. A loopback replay would use `LAUNCHER_ARGUMENTS` instead
   of a file, with just `/replay` and the loopback URL.
4. An early refusal returns `RESULT_FIRST_USER` with `failure` and `message`.
   Examples include `CALLER`, `BUSY`, `ARGUMENTS`, `NO_GAME_FILES` and `REPLAY`.
   The player activity returns `RESULT_OK` on normal completion. A successful
   handoff does not guarantee that the engine can load the replay or map.

### Game logs

Under **Settings → Diagnostics → Game logs**, both **View latest** and
**Share logs ZIP** call `game_logs` off the main thread on user request.
The Bundle contains a Parcelable `uri` with a temporary read grant or a
`message` explaining failure. A refused caller gets null. Copy the ZIP
immediately because the next request revokes the previous grant.

The client checks that the content URI belongs to the selected app. It
limits the ZIP to 64 MiB. Preview reads the first non-empty file among
`game.log`, `game.previous.log` and `scfa_diag.log`, of a longer one the last
64 MiB, scans it, removes the temporary copy and shows the last 512 KiB.
Sharing fetches a fresh ZIP and opens Android's chooser. Before its first game
the engine answers `No game logs yet.`, which the client shows as its own
sentence and not as a failure.

Logs may contain personal data. The client never uploads them automatically.
A shared ZIP stays in `cache/engine-logs/`, as the other app may still read
it. Copies older than a day are removed when the client starts, comes back to
the front or fetches logs again.

## What the client can start

- **Offline play** opens the selected app's start screen from sign-in or the
  profile menu. Set up a skirmish against the AI in the game. A lesson that
  requires a particular map cannot be started this way.
- **Watch** decodes local or vault replays to `.scfareplay`. The client accepts
  the `faf` featured mod and warns about missing simulation mods. It stages the
  replay in `cache/game-app-replay/` for the client's FileProvider.
- **Handoff** polls status every 0.5 seconds until the engine reports
  `game_running`, returns a result or the 60-second timeout expires. A refusal
  shows the engine's message and code. The client cannot end the game activity.
- **Launch rules** are checked by both `faf_app::ports::game_app` and
  `GameAppPlugin.kt`. Only `/replay` with a loopback URL is accepted as a
  launcher switch. No Android screen currently sends it. The Android client
  keeps hosting, joining, matchmaking and the lobby disabled as agreed in #784.
