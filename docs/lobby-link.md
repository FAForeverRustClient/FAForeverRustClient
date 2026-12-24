# The link to the custom game lobby

The lobby of a custom game and this client talk to each other while the lobby is
open: the lobby wears the client's theme and marks the player's friends and foes,
its players' profiles and the patchnotes open in the client, favourite maps and
lobby presets are the same list on both sides, a game can be hosted with one of
those presets, and the lobby shows the players' avatars, what its map has to reclaim and where units
can go.

## What crosses it

Every message is JSON, `{ "type": <name>, "payload": <object> }`, on the GPGNet
connection between the game and the client. The game's side of the contract, with
what each type carries, is in the game repository at
`lua/ui/lobby/customlobby/readme.md`.

| Type | From | Here |
|---|---|---|
| `Hello` | both | the lobby opens the link; the client answers with its version and `UNDERSTOOD` |
| `Goodbye` | lobby | the lobby closed or the game started; the client says nothing more |
| `Theme`, `Relations` | client | after the `Hello` and again on every change (`Told`) |
| `Favorites`, `Presets` | client | the favourite maps and the lobby presets, the whole list each time (`Told`) |
| `UsePreset` | client | the preset picked in the host dialog, once per game |
| `SetFavorite`, `SavePreset`, `DeletePreset` | lobby | change one entry of those lists in the settings (`answer`) |
| `OpenProfile` | lobby | opens the player card (`answer`) |
| `OpenPatchnotes` | lobby | opens the notes of a game version in the Changelog tab |
| `GetMapReclaim` | lobby | asks what a map has to reclaim, which only its `.scmap` says and the game's Lua can't read (`answer`) |
| `MapReclaim` | client | the answer: the map's props and wrecks, or neither for a map that hides its layout or can't be read |
| `GetMapSlopes` | lobby | asks for a picture of the ground units can and can't cross, painted like the slope view of FAF's map editor (`answer`) |
| `MapSlopes` | client | the answer: the picture's file in the client's cache, or none for a map that hides its layout or can't be read |
| `GetAvatar` | lobby | asks what a player wears, once they sit down (`answer`) |
| `Avatar` | client | the answer: the image's file in the client's cache, or none. The address is the one in the player directory, which the server keeps current whether the avatar was picked over the lobby protocol or in the API |
| `Notice` | client | understood by the lobby, not sent yet |

Only what is between a player and their own client goes this way. What a lobby is
(map, options, seats, connections) the game tells the server, whose
[game service](https://github.com/FAForever/faf-game-service) makes the game list,
the rejoin and the rehost of it. Don't add such things here.

A client that knows the link starts a custom game with `/lobbylink`, and says
nothing before the lobby's `Hello`. An older lobby or client therefore never gets
a message it would misread.

The game reads its GPGNet connection into a buffer of 4096 bytes and drops it over
what doesn't fit. A long message to the lobby therefore goes in small parts
(`LinkMessage::to_gpgnet`).

## Where it is

| Part | File |
|---|---|
| The messages | `crates/faf-domain/src/protocol/lobby_link.rs` |
| Taking them off the GPGNet connection, and putting ours on it between two of the adapter's | `crates/faf-app/src/infra/gpgnet_proxy.rs` |
| What the two do together | `crates/faf-app/src/services/lobby_link.rs` |

Only the Java adapters have the link: their games connect to this client's own
GPGNet port. FAF Pioneer opens that port itself, so a game on it has none
(`IcePort::take_lobby_link` answers `None`) and is started without the argument.

## Presets

`browsing.lobby_presets` holds them (`state/settings/lobby_presets.rs`). A setup is
kept as the JSON the lobby wrote: which options a game has is the game's business.
They are made in the lobby. The host dialog picks one, and `LobbyLinkContext::start_with`
keeps it until the lobby of that game opens its link. The dialog also copies the picked
one as text and takes one over from such a text (`lobbyPresetText.ts`), so everyone who
hosts a game of a tournament has the same setup.

## Adding a feature

Something the lobby is told is a case of `Told`: the event that changes it and the
message made from the state. Something the lobby asks for is a case in `answer`
and an entry in `UNDERSTOOD`. A new type doesn't raise `VERSION`, since each side
only sends what the other one named.
