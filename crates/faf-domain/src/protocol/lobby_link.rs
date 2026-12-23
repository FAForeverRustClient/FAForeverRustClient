//! The messages between this client and the lobby of a custom game it started.
//!
//! Both sides send `{ "type": <name>, "payload": <object> }` as JSON over the
//! GPGNet connection the game has to the client anyway:
//!
//! - the lobby sends the GPGNet command [`COMMAND`] with the JSON as its one
//!   argument. It is for this client alone and must not go on to the adapter,
//!   which would pass it to the server;
//! - the client sends `ConnectToPeer(COMMAND, <json>, <left>)`, the one command
//!   with a text in it that the engine hands to the lobby while that is open. The
//!   game reads into a buffer of 4096 bytes and drops the connection over what
//!   doesn't fit, so a long text goes in parts, each saying how many are left.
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

/// The most of a text in one command. Commands of 2.5 kB still broke the game's
/// connection when several came at once, whole hundreds of 2 kB did not.
const MAX_PART_BYTES: usize = 1_000;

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

    /// The GPGNet messages that carry this one to the lobby, to be sent in a row.
    pub fn to_gpgnet(&self) -> Vec<GpgMessage> {
        let json = serde_json::json!({ "type": self.kind, "payload": self.payload }).to_string();
        let mut parts = Vec::new();
        let mut rest = json.as_str();
        while rest.len() > MAX_PART_BYTES {
            // A part is read as a text of its own, so no character is cut.
            let mut end = MAX_PART_BYTES;
            while !rest.is_char_boundary(end) {
                end -= 1;
            }
            let (part, after) = rest.split_at(end);
            parts.push(part);
            rest = after;
        }
        parts.push(rest);
        let last = parts.len() - 1;
        parts
            .into_iter()
            .enumerate()
            .map(|(index, part)| {
                GpgMessage::new(
                    "ConnectToPeer",
                    vec![
                        GpgArg::Str(COMMAND.into()),
                        GpgArg::Str(part.into()),
                        GpgArg::Int((last - index) as i32),
                    ],
                )
            })
            .collect()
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
        let messages = LinkMessage::new("Theme", json!({ "theme": "forgeDark" })).to_gpgnet();
        let [message] = messages.as_slice() else {
            panic!("a short one is not cut");
        };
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
    fn a_long_message_goes_in_parts_the_game_can_take() {
        let friends = vec!["Jürgen"; 2_000];
        let message = LinkMessage::new("Relations", json!({ "friends": friends }));
        let parts = message.to_gpgnet();
        let mut whole = String::new();
        for (index, part) in parts.iter().enumerate() {
            assert!(super::super::gpgnet::encode(part).len() <= 2048);
            assert_eq!(part.args[2], GpgArg::Int((parts.len() - 1 - index) as i32));
            let GpgArg::Str(text) = &part.args[1] else {
                panic!("a part is a text");
            };
            whole.push_str(text);
        }
        assert!(parts.len() > 1);
        assert_eq!(
            serde_json::from_str::<LinkMessage>(&whole).unwrap(),
            message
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
