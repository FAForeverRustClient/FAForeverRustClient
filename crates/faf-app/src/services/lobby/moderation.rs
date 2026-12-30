//! The moderator tools: closing a player's game or connection, and a message
//! to everybody connected.
//!
//! The pages offer them to an account that holds the role, and the server
//! decides. It answers neither what it did nor what it refused, so all this
//! client can report is that a request did not leave it. A broadcast is its
//! own answer: the server shows it to its sender as well.

use faf_domain::state::ModeratorAction;

use crate::runtime::{EventSink, ServiceCtx};
use crate::services::notifications;

/// Send a moderator action: `LobbyCommand::Moderate`.
pub(super) fn moderate(action: ModeratorAction, ctx: &ServiceCtx, out: &EventSink) {
    let action = match action {
        ModeratorAction::Broadcast { message } => {
            let message = message.trim();
            // The server drops an empty one as well.
            if message.is_empty() {
                return;
            }
            ModeratorAction::Broadcast {
                message: message.to_owned(),
            }
        }
        other => other,
    };
    // What a moderator did to somebody else belongs in their own log: the
    // client shows no trace of it afterwards.
    match &action {
        ModeratorAction::CloseGame { player_id } => {
            tracing::info!(player_id, "asking the server to close a player's game");
        }
        ModeratorAction::Disconnect { player_id } => {
            tracing::info!(player_id, "asking the server to disconnect a player");
        }
        ModeratorAction::Broadcast { .. } => {
            tracing::info!("asking the server to send a message to everybody");
        }
    }
    if let Err(error) = ctx.ports.lobby.moderate(action) {
        notifications::add_required_failure(
            out,
            notifications::Text::new("notifications.msg.moderatorActionFailed")
                .with_cause(error.cause()),
            "Moderator action not sent",
            error.reason(),
            None,
        );
    }
}
