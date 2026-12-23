# The link to the custom game lobby

The lobby of a custom game and this client talk to each other while the lobby is
open: the lobby wears the client's theme and marks the player's friends and foes,
its players' profiles and the patchnotes open in the client, and favourite maps
are the same list on both sides.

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
| `Favorites` | client | the favourite maps, the whole list each time (`Told`) |
| `SetFavorite` | lobby | changes one entry of that list in the settings (`answer`) |
| `OpenProfile` | lobby | opens the player card (`answer`) |
| `OpenPatchnotes` | lobby | opens the notes of a game version in the Changelog tab |
| `Notice` | client | understood by the lobby, not sent yet |
| `State` | lobby | who sits where; sent to a client that names it, which this one doesn't yet |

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

## Adding a feature

Something the lobby is told is a case of `Told`: the event that changes it and the
message made from the state. Something the lobby asks for is a case in `answer`
and an entry in `UNDERSTOOD`. A new type doesn't raise `VERSION`, since each side
only sends what the other one named.
