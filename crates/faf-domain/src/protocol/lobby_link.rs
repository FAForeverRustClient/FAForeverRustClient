//! The messages between this client and the lobby of a custom game it started.
//!
//! Both sides send `{ "type": <name>, "payload": <object> }` as JSON over the
//! GPGNet connection the game has to the client anyway:
//!
//! - the lobby sends the GPGNet command [`COMMAND`] with the JSON as its one
//!   argument. It is for this client alone and must not go on to the adapter,
//!   which would pass it to the server;
//! - the client sends `ConnectToPeer(COMMAND, <json>, 0)`, the one command with
//!   a text in it that the engine hands to the lobby while that is open.
//!
//! The lobby only opens the link in a game started with [`LAUNCH_ARGUMENT`],
//! with a `Hello`, and the client only speaks once it has heard that `Hello`.
//! So neither an older lobby nor an older client ever gets a message it would
//! misread. The lobby's side, and what each type carries, is in the game's
//! `lua/ui/lobby/customlobby/client/`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::gpgnet::{GpgArg, GpgMessage};

/// The GPGNet command of the lobby's messages, and the address of the client's.
pub const COMMAND: &str = "LobbyLink";

/// Tells the lobby that the client that started the game knows the link.
pub const LAUNCH_ARGUMENT: &str = "/lobbylink";

/// The version of the messages. New types don't raise it: each side names the
/// types it understands in its `Hello`.
pub const VERSION: u32 = 1;

/// One message, in either direction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkMessage {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub payload: Value,
}

impl LinkMessage {
    pub fn new(kind: impl Into<String>, payload: Value) -> Self {
        Self {
            kind: kind.into(),
            payload,
        }
    }

    /// The GPGNet message that carries this one to the lobby.
    pub fn to_gpgnet(&self) -> GpgMessage {
        let json = serde_json::json!({ "type": self.kind, "payload": self.payload });
        GpgMessage::new(
            "ConnectToPeer",
            vec![
                GpgArg::Str(COMMAND.into()),
                GpgArg::Str(json.to_string()),
                GpgArg::Int(0),
            ],
        )
    }

    /// What the lobby said in a GPGNet message with the command [`COMMAND`].
    pub fn from_gpgnet(message: &GpgMessage) -> Result<Self, String> {
        match message.args.first() {
            Some(GpgArg::Str(json)) => serde_json::from_str(json).map_err(|e| e.to_string()),
            _ => Err("no text in it".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_message_to_the_lobby_travels_as_a_peer_with_the_links_name() {
        let message = LinkMessage::new("Theme", json!({ "theme": "forgeDark" })).to_gpgnet();
        assert_eq!(message.command, "ConnectToPeer");
        assert_eq!(message.args[0], GpgArg::Str("LobbyLink".into()));
        assert_eq!(message.args[2], GpgArg::Int(0));
        let GpgArg::Str(text) = &message.args[1] else {
            panic!("the message is a text");
        };
        assert_eq!(
            serde_json::from_str::<Value>(text).unwrap(),
            json!({ "type": "Theme", "payload": { "theme": "forgeDark" } })
        );
    }

    #[test]
    fn what_the_lobby_says_is_read_from_its_json() {
        let said = GpgMessage::new(
            COMMAND,
            vec![GpgArg::Str(
                r#"{"type":"Hello","payload":{"version":1}}"#.into(),
            )],
        );
        assert_eq!(
            LinkMessage::from_gpgnet(&said),
            Ok(LinkMessage::new("Hello", json!({ "version": 1 })))
        );
        assert!(LinkMessage::from_gpgnet(&GpgMessage::new(COMMAND, vec![])).is_err());
    }
}
