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

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use faf_domain::protocol::lobby_link::{LinkMessage, VERSION};
use faf_domain::protocol::map_reclaim::PropValue;
use faf_domain::state::settings::PreferenceList;
use faf_domain::state::{
    ChangelogCommand, ChangelogEvent, ChangelogSection, LobbyPreset, NavCommand, PlayerCardCommand,
    SettingsCommand, SettingsEvent, SocialEvent, Tab,
};
use faf_domain::{AppEvent, AppState};
use serde_json::{json, Value};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;

use crate::ports::LobbyLink;
use crate::runtime::{run_command, EventSink, ServiceCtx};
use crate::sync::LockExt;

/// The types this client understands, besides `Hello` and `Goodbye`.
const UNDERSTOOD: [&str; 8] = [
    "OpenProfile",
    "OpenPatchnotes",
    "SetFavorite",
    "SavePreset",
    "DeletePreset",
    "GetMapReclaim",
    "GetMapSlopes",
    "GetAvatar",
];

/// How long the patchnotes wait for the list of the releases.
const RELEASES_TIMEOUT: Duration = Duration::from_secs(20);

/// Where the launcher hands over the link to the game it started.
pub struct LobbyLinkContext {
    links: mpsc::UnboundedSender<LobbyLink>,
    started: Mutex<Option<mpsc::UnboundedReceiver<LobbyLink>>>,
    preset: Mutex<Option<String>>,
}

impl Default for LobbyLinkContext {
    fn default() -> Self {
        let (links, started) = mpsc::unbounded_channel();
        Self {
            links,
            started: Mutex::new(Some(started)),
            preset: Mutex::default(),
        }
    }
}

impl LobbyLinkContext {
    /// The game that is hosted next starts with this preset, or with none.
    pub(crate) fn start_with(&self, preset: Option<String>) {
        *self.preset.lock_or_recover() = preset;
    }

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
    Favorites,
    Presets,
}

impl Told {
    const ALL: [Self; 4] = [Self::Theme, Self::Relations, Self::Favorites, Self::Presets];

    /// What an event may change of what the lobby is told.
    fn changed_by(event: &AppEvent) -> &'static [Self] {
        match event {
            AppEvent::Settings(SettingsEvent::ThemeChanged { .. }) => &[Self::Theme],
            AppEvent::Social(
                SocialEvent::RelationsUpdated { .. } | SocialEvent::RelationSet { .. },
            ) => &[Self::Relations],
            AppEvent::Settings(SettingsEvent::BrowsingChanged { .. }) => {
                &[Self::Favorites, Self::Presets]
            }
            // All settings at once, when they are read from the disk.
            AppEvent::Settings(SettingsEvent::Loaded { .. }) => &Self::ALL,
            _ => &[],
        }
    }

    fn message(self, state: &AppState) -> LinkMessage {
        match self {
            Self::Theme => LinkMessage::new("Theme", json!({ "theme": state.settings.theme })),
            Self::Relations => LinkMessage::new(
                "Relations",
                json!({ "friends": state.social.friends, "foes": state.social.foes }),
            ),
            Self::Favorites => LinkMessage::new(
                "Favorites",
                json!({ "maps": state.settings.browsing.favorite_maps }),
            ),
            Self::Presets => {
                let presets = &state.settings.browsing.lobby_presets;
                let presets: Vec<Value> = presets.iter().filter_map(preset_json).collect();
                LinkMessage::new("Presets", json!({ "presets": presets }))
            }
        }
    }
}

/// A preset as the lobby gets it.
fn preset_json(preset: &LobbyPreset) -> Option<Value> {
    Some(json!({ "name": preset.name, "setup": preset.setup_json()? }))
}

/// Talk to one lobby until its game is over.
async fn talk(mut link: LobbyLink, ctx: &Arc<ServiceCtx>, sink: &EventSink) {
    let mut events = sink.subscribe();
    let mut understood: Vec<String> = Vec::new();
    let mut heard: HashMap<String, Value> = HashMap::new();
    let mut preset = ctx.lobby_link.preset.lock_or_recover().take();
    // One after the other: a preset that is renamed is saved and then deleted.
    let (changes, mut queue) = mpsc::unbounded_channel::<SettingsCommand>();
    let (queue_ctx, queue_sink) = (ctx.clone(), sink.clone());
    tokio::spawn(async move {
        while let Some(change) = queue.recv().await {
            run_command(change.into(), &queue_ctx, &queue_sink).await;
        }
    });
    loop {
        let tell: &[Told] = tokio::select! {
            said = link.from_lobby.recv() => match said {
                None => return,
                Some(said) if said.kind == "Hello" => {
                    understood = features(&said.payload);
                    heard.clear();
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
                    answer(said, &link.to_lobby, &changes, ctx, sink);
                    &[]
                }
            },
            event = events.recv() => match event {
                Ok(event) => Told::changed_by(&event),
                // Whatever was missed, the state has it.
                Err(RecvError::Lagged(_)) => &Told::ALL,
                Err(RecvError::Closed) => return,
            },
        };
        for told in tell {
            let message = sink.with_state(|state| told.message(state));
            // Empty until the lobby's `Hello`, so nothing goes out before it. An
            // event can be about something else in the same group of settings.
            if !understood.contains(&message.kind)
                || heard.get(&message.kind) == Some(&message.payload)
            {
                continue;
            }
            heard.insert(message.kind.clone(), message.payload.clone());
            if link.to_lobby.send(message).await.is_err() {
                return;
            }
        }
        // What the player picked when hosting, once the lobby can take it.
        if understood.iter().any(|kind| kind == "UsePreset") {
            if let Some(name) = preset.take() {
                let picked = sink.with_state(|state| {
                    let presets = &state.settings.browsing.lobby_presets;
                    presets
                        .iter()
                        .find(|preset| preset.name == name)
                        .and_then(preset_json)
                });
                let Some(picked) = picked else {
                    tracing::warn!(name, "the preset this game was hosted with is gone");
                    continue;
                };
                let message = LinkMessage::new("UsePreset", picked);
                if link.to_lobby.send(message).await.is_err() {
                    return;
                }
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
fn answer(
    said: LinkMessage,
    to_lobby: &mpsc::Sender<LinkMessage>,
    changes: &mpsc::UnboundedSender<SettingsCommand>,
    ctx: &Arc<ServiceCtx>,
    sink: &EventSink,
) {
    let text = |key: &str| {
        let value = said.payload.get(key).and_then(Value::as_str);
        value.map(String::from)
    };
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
        "SetFavorite" => {
            let favorite = said.payload.get("favorite").and_then(Value::as_bool);
            let (Some(map), Some(favorite)) = (text("map"), favorite) else {
                tracing::warn!("the lobby changed a favourite without saying which or how");
                return;
            };
            let _ = changes.send(SettingsCommand::SetListMember {
                list: PreferenceList::FavoriteMaps,
                value: map,
                member: favorite,
            });
        }
        "SavePreset" => {
            let setup = said.payload.get("setup").filter(|setup| setup.is_object());
            let (Some(name), Some(setup)) = (text("name"), setup) else {
                tracing::warn!("the lobby saved a preset without a name or a setup");
                return;
            };
            let preset = LobbyPreset {
                name,
                setup: setup.to_string(),
            };
            let _ = changes.send(SettingsCommand::SaveLobbyPreset { preset });
        }
        "DeletePreset" => {
            let Some(name) = text("name") else {
                tracing::warn!("the lobby deleted a preset without a name");
                return;
            };
            let _ = changes.send(SettingsCommand::DeleteLobbyPreset { name });
        }
        "GetMapReclaim" => {
            let Some(map) = text("map") else {
                tracing::warn!("the lobby asked for the reclaim of no map");
                return;
            };
            let (ctx, to_lobby) = (ctx.clone(), to_lobby.clone());
            let game_path = sink.with_state(|state| state.settings.game_path.clone());
            tokio::spawn(async move {
                let mut payload = json!({ "map": map });
                match ctx.ports.maps.reclaim(map, game_path).await {
                    Ok(reclaim) => {
                        let amounts = |value: PropValue| json!({ "mass": value.mass.round(), "energy": value.energy.round() });
                        payload["props"] = amounts(reclaim.props);
                        payload["wrecks"] = amounts(reclaim.wrecks);
                    }
                    Err(error) => tracing::info!(%error, "no reclaim of the lobby's map"),
                }
                let _ = to_lobby.send(LinkMessage::new("MapReclaim", payload)).await;
            });
        }
        "GetMapSlopes" => {
            let Some(map) = text("map") else {
                tracing::warn!("the lobby asked for the slopes of no map");
                return;
            };
            let (ctx, to_lobby) = (ctx.clone(), to_lobby.clone());
            tokio::spawn(async move {
                let mut payload = json!({ "map": map });
                match ctx.ports.maps.slopes(map).await {
                    Ok(file) => {
                        payload["file"] = json!(file.to_string_lossy().replace('\\', "/"));
                    }
                    Err(error) => tracing::info!(%error, "no slopes of the lobby's map"),
                }
                let _ = to_lobby.send(LinkMessage::new("MapSlopes", payload)).await;
            });
        }
        "GetAvatar" => {
            let Some(name) = text("name") else {
                tracing::warn!("the lobby asked for the avatar of nobody");
                return;
            };
            // The server tells every client what a player picked, here or in the API.
            let url = sink.with_state(|state| {
                let player = state.social.player(&name);
                player.map(|player| player.avatar_url.clone())
            });
            let (ctx, to_lobby) = (ctx.clone(), to_lobby.clone());
            tokio::spawn(async move {
                let mut payload = json!({ "name": name });
                if let Some(url) = url.filter(|url| !url.is_empty()) {
                    match ctx.ports.player_card.avatar_image(&url).await {
                        Ok(file) => {
                            payload["file"] = json!(file.to_string_lossy().replace('\\', "/"));
                        }
                        Err(error) => tracing::info!(%error, url, "no avatar for the lobby"),
                    }
                }
                let _ = to_lobby.send(LinkMessage::new("Avatar", payload)).await;
            });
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
