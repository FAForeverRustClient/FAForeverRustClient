//! What this client and the lobby of a custom game do together, over the link in
//! `faf_domain::protocol::lobby_link`.
//!
//! The lobby opens the link with `Hello`, naming the message types it
//! understands. The client answers with its own, and from then on keeps the
//! lobby up to date, until that says `Goodbye` because it closed or the game
//! started.
//!
//! To add a feature: something the lobby is told goes into [`Told`], and
//! something it asks for into [`answer`] and [`UNDERSTOOD`]. The lobby's side is
//! the game's `lua/ui/lobby/customlobby/client/CustomLobbyClientFeatures.lua`.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use faf_domain::protocol::lobby_link::{LinkMessage, VERSION};
use faf_domain::state::{
    ChangelogCommand, ChangelogEvent, ChangelogSection, NavCommand, PlayerCardCommand,
    SettingsEvent, SocialEvent, Tab,
};
use faf_domain::{AppEvent, AppState};
use serde_json::{json, Value};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;

use crate::ports::LobbyLink;
use crate::runtime::{run_command, EventSink, ServiceCtx};
use crate::sync::LockExt;

/// The types this client understands, besides `Hello` and `Goodbye`.
const UNDERSTOOD: [&str; 2] = ["OpenProfile", "OpenPatchnotes"];

/// How long the patchnotes wait for the list of the releases.
const RELEASES_TIMEOUT: Duration = Duration::from_secs(20);

/// Where the launcher hands over the link to the game it started.
pub struct LobbyLinkContext {
    links: mpsc::UnboundedSender<LobbyLink>,
    started: Mutex<Option<mpsc::UnboundedReceiver<LobbyLink>>>,
}

impl Default for LobbyLinkContext {
    fn default() -> Self {
        let (links, started) = mpsc::unbounded_channel();
        Self {
            links,
            started: Mutex::new(Some(started)),
        }
    }
}

impl LobbyLinkContext {
    /// Talk to the lobby of a game that was just started, from now on.
    pub(crate) fn follow(&self, link: LobbyLink) {
        let _ = self.links.send(link);
    }
}

/// Start the task that talks to the lobbies. Called once from the runtime loop.
pub fn spawn(ctx: Arc<ServiceCtx>, sink: EventSink) {
    let Some(links) = ctx.lobby_link.started.lock_or_recover().take() else {
        return;
    };
    tokio::spawn(run(links, ctx, sink));
}

async fn run(mut links: mpsc::UnboundedReceiver<LobbyLink>, ctx: Arc<ServiceCtx>, sink: EventSink) {
    let mut next = links.recv().await;
    while let Some(link) = next {
        // One game at a time: the next one takes over from this one.
        next = tokio::select! {
            () = talk(link, &ctx, &sink) => links.recv().await,
            newer = links.recv() => newer,
        };
    }
}

/// What the lobby is kept up to date with.
#[derive(Clone, Copy)]
enum Told {
    Theme,
    Relations,
}

impl Told {
    const ALL: [Self; 2] = [Self::Theme, Self::Relations];

    /// What an event changes, if it is something the lobby is told.
    fn changed_by(event: &AppEvent) -> Option<Self> {
        match event {
            AppEvent::Settings(SettingsEvent::ThemeChanged { .. }) => Some(Self::Theme),
            AppEvent::Social(
                SocialEvent::RelationsUpdated { .. } | SocialEvent::RelationSet { .. },
            ) => Some(Self::Relations),
            _ => None,
        }
    }

    fn message(self, state: &AppState) -> LinkMessage {
        match self {
            Self::Theme => LinkMessage::new("Theme", json!({ "theme": state.settings.theme })),
            Self::Relations => LinkMessage::new(
                "Relations",
                json!({ "friends": state.social.friends, "foes": state.social.foes }),
            ),
        }
    }
}

/// Talk to one lobby until its game is over.
async fn talk(mut link: LobbyLink, ctx: &Arc<ServiceCtx>, sink: &EventSink) {
    let mut events = sink.subscribe();
    let mut understood: Vec<String> = Vec::new();
    loop {
        let tell: &[Told] = tokio::select! {
            said = link.from_lobby.recv() => match said {
                None => return,
                Some(said) if said.kind == "Hello" => {
                    understood = features(&said.payload);
                    tracing::info!(?understood, "the lobby opened its link to this client");
                    let hello = json!({
                        "version": VERSION,
                        "client": format!("FAF Client {}", ctx.backend_version),
                        "features": UNDERSTOOD,
                    });
                    if link.to_lobby.send(LinkMessage::new("Hello", hello)).await.is_err() {
                        return;
                    }
                    &Told::ALL
                }
                // In the game nobody takes our messages any more.
                Some(said) if said.kind == "Goodbye" => {
                    understood.clear();
                    &[]
                }
                Some(said) => {
                    answer(said, ctx, sink);
                    &[]
                }
            },
            event = events.recv() => match event {
                Ok(event) => match Told::changed_by(&event) {
                    Some(Told::Theme) => &[Told::Theme],
                    Some(Told::Relations) => &[Told::Relations],
                    None => &[],
                },
                // Whatever was missed, the state has it.
                Err(RecvError::Lagged(_)) => &Told::ALL,
                Err(RecvError::Closed) => return,
            },
        };
        for told in tell {
            let message = sink.with_state(|state| told.message(state));
            // Empty until the lobby's `Hello`, so nothing goes out before it.
            if understood.contains(&message.kind) && link.to_lobby.send(message).await.is_err() {
                return;
            }
        }
    }
}

/// The types the lobby says it understands.
fn features(hello: &Value) -> Vec<String> {
    let named = hello.get("features").and_then(Value::as_array);
    named
        .into_iter()
        .flatten()
        .filter_map(|feature| feature.as_str().map(String::from))
        .collect()
}

/// Do what the lobby asks for.
fn answer(said: LinkMessage, ctx: &Arc<ServiceCtx>, sink: &EventSink) {
    match said.kind.as_str() {
        "OpenProfile" => {
            let Some(login) = said.payload.get("name").and_then(Value::as_str) else {
                tracing::warn!("the lobby asked for a profile without a name");
                return;
            };
            let id = said.payload.get("id").and_then(Value::as_i64);
            let command = PlayerCardCommand::Open {
                player_id: id.and_then(|id| i32::try_from(id).ok()),
                login: login.to_string(),
            };
            let (ctx, sink) = (ctx.clone(), sink.clone());
            tokio::spawn(async move { run_command(command.into(), &ctx, &sink).await });
        }
        "OpenPatchnotes" => {
            let Some(version) = said.payload.get("version").and_then(Value::as_i64) else {
                tracing::warn!("the lobby asked for patchnotes without a version");
                return;
            };
            let (ctx, sink) = (ctx.clone(), sink.clone());
            tokio::spawn(async move { open_patchnotes(version.to_string(), &ctx, &sink).await });
        }
        kind => tracing::debug!(kind, "the lobby sent something this client doesn't know"),
    }
}

/// Go to the Changelog tab and open the notes of a game version there.
async fn open_patchnotes(id: String, ctx: &Arc<ServiceCtx>, sink: &EventSink) {
    let mut events = sink.subscribe();
    let tab = NavCommand::Select {
        tab: Tab::Changelog,
    };
    let section = NavCommand::SelectChangelogSection {
        section: ChangelogSection::Game,
    };
    run_command(section.into(), ctx, sink).await;
    run_command(tab.into(), ctx, sink).await;

    let listed = || sink.with_state(|state| state.changelog.release(&id).is_some());
    if !listed() {
        run_command(ChangelogCommand::Load.into(), ctx, sink).await;
        // The tab loads the list as well when it opens, and only one of the two
        // loads runs. If that one isn't ours, its end is still to come.
        let loaded = async {
            while !listed() {
                match events.recv().await {
                    Ok(AppEvent::Changelog(
                        ChangelogEvent::Loaded { .. } | ChangelogEvent::LoadFailed { .. },
                    ))
                    | Err(RecvError::Closed) => return,
                    _ => {}
                }
            }
        };
        let _ = tokio::time::timeout(RELEASES_TIMEOUT, loaded).await;
    }
    run_command(ChangelogCommand::Select { id }.into(), ctx, sink).await;
}
