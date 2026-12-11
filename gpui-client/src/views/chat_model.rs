use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use faf_domain::protocol::lobby::party_chat_channel;
use faf_domain::state::{
    AppState, ChatChannel, ChatMessageKind, ChatNameColors, ChatStatus, ChatUser, LobbyStatus,
    PlayerProfile, Tab, DEFAULT_CHANNEL,
};

use super::game_card::{displayed_rating, game_presence_index, GamePresence};

pub(super) struct ChannelSummary {
    pub name: String,
    pub unread: u32,
    pub mentions: u32,
    pub pinned: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct DisplayPreferences {
    pub show_joins_parts: bool,
    pub show_timestamps: bool,
    pub use_24_hour_time: bool,
    pub colored_names: bool,
    pub roster_width: u16,
    pub font_size: u16,
    pub sender_width: u16,
    pub name_colors: ChatNameColors,
    pub visible_limit: usize,
}

impl Default for DisplayPreferences {
    fn default() -> Self {
        Self::from_state(&AppState::default())
    }
}

impl DisplayPreferences {
    fn from_state(state: &AppState) -> Self {
        let chat = &state.settings.chat;
        Self {
            show_joins_parts: chat.show_joins_parts,
            show_timestamps: chat.show_timestamps,
            use_24_hour_time: chat.use_24_hour_time,
            colored_names: chat.colored_names,
            roster_width: chat.roster_width.clamp(200, 600),
            font_size: chat.font_size.clamp(11, 24),
            sender_width: chat.sender_width.clamp(60, 300),
            name_colors: chat.name_colors.clone(),
            visible_limit: usize::from(chat.visible_message_limit.clamp(50, 500)),
        }
    }
}

#[derive(Default)]
pub(super) struct ChatModel {
    pub status: ChatStatus,
    pub showing: bool,
    pub channels: Vec<ChannelSummary>,
    pub active: ChatChannel,
    pub username: String,
    pub preferences: DisplayPreferences,
    pub visible_messages: Vec<usize>,
    /// Case-insensitive index from user name to `active.users` index for O(1) lookup.
    pub users_by_name: HashMap<String, usize>,
    /// Index from `msgid` to `active.messages` index for O(1) reply-quote lookup.
    pub msgid_index: HashMap<String, usize>,
    pub people: HashMap<String, Person>,
    /// The whole player directory, keyed by lowercase login. Shared with the
    /// next model unless the social or auth state changed: a chat line must
    /// not copy thousands of profiles.
    pub profiles: Rc<HashMap<String, PlayerProfile>>,
    /// Who is in which game. Rebuilt only for lobby changes.
    pub presences: Rc<HashMap<String, GamePresence>>,
    /// The lobby inputs the rest of the model depends on (accounts are known
    /// only while connected; the party room is pinned). While they hold, a
    /// lobby change touches only `presences` and the peer's game.
    lobby_connected: bool,
    party_room: Option<String>,
    pub collapsed_groups: HashSet<String>,
    pub peer: Option<Peer>,
    pub hover_panels: bool,
    pub hover_open_delay_ms: u16,
    pub hover_close_delay_ms: u16,
}

#[derive(Default)]
pub(super) struct Person {
    pub friend: bool,
    pub foe: bool,
    pub staff: bool,
    pub clan: String,
    pub country: String,
    pub avatar_url: String,
    pub avatar_tooltip: String,
    pub note: Option<String>,
    pub has_account: bool,
    pub rating: Option<i32>,
}

pub(super) struct Peer {
    pub online: Option<bool>,
    pub game: Option<GamePresence>,
}

/// What a rebuild may take over from the model before it.
#[derive(Default)]
pub(super) struct Reuse {
    pub profiles: Option<Rc<HashMap<String, PlayerProfile>>>,
    pub presences: Option<Rc<HashMap<String, GamePresence>>>,
}

impl ChatModel {
    #[cfg(test)]
    pub fn from_state(state: &AppState, board: &str) -> Self {
        Self::rebuild(state, board, Reuse::default())
    }

    pub fn rebuild(state: &AppState, board: &str, reuse: Reuse) -> Self {
        let chat = &state.chat;
        let active = chat.channel(&chat.active_channel);
        let username = if chat.username.is_empty() {
            state
                .auth
                .player
                .as_ref()
                .map_or("", |player| player.name.as_str())
        } else {
            &chat.username
        };
        let friends = name_set(&state.social.friends);
        let foes = name_set(&state.social.foes);
        let staff = name_set(&state.social.staff);
        let muted = name_set(&state.settings.chat.muted_players);
        let notes_by_id: HashMap<i32, &str> = state
            .settings
            .social
            .player_notes
            .iter()
            .filter(|entry| !entry.note.trim().is_empty())
            .map(|entry| (entry.player_id, entry.note.as_str()))
            .collect();
        let preferences = DisplayPreferences::from_state(state);
        let social_known =
            state.lobby.status == LobbyStatus::Connected && !state.social.players.is_empty();
        let profiles = reuse.profiles.unwrap_or_else(|| {
            Rc::new(
                state
                    .social
                    .players
                    .iter()
                    .map(|profile| (profile.login.to_ascii_lowercase(), profile.clone()))
                    .collect(),
            )
        });
        let presences = reuse
            .presences
            .unwrap_or_else(|| Rc::new(presence_index(state)));
        let mut people = HashMap::new();
        let peer = active
            .filter(|channel| channel.is_private())
            .map(|channel| {
                let peer_name = &channel.name;
                let peer_key = peer_name.to_ascii_lowercase();
                let on_chat = chat
                    .channels
                    .iter()
                    .filter(|channel| !channel.is_private())
                    .any(|channel| {
                        channel
                            .users
                            .iter()
                            .any(|user| user.name.eq_ignore_ascii_case(peer_name))
                    });
                let directory_ready = state.lobby.status == LobbyStatus::Connected
                    && state
                        .social
                        .players
                        .iter()
                        .any(|player| !player.login.eq_ignore_ascii_case(username));
                Peer {
                    online: if on_chat || profiles.contains_key(&peer_key) {
                        Some(true)
                    } else if directory_ready {
                        Some(false)
                    } else {
                        None
                    },
                    game: presences.get(&peer_key).cloned(),
                }
            });
        let mut visible_messages = Vec::new();
        let mut users_by_name = HashMap::new();
        let mut msgid_index = HashMap::new();
        if let Some(channel) = active {
            users_by_name.reserve(channel.users.len());
            for (ix, user) in channel.users.iter().enumerate() {
                users_by_name
                    .entry(user.name.to_ascii_lowercase())
                    .or_insert(ix);
            }
            for (ix, line) in channel.messages.iter().enumerate() {
                if !line.msgid.is_empty() {
                    msgid_index.entry(line.msgid.clone()).or_insert(ix);
                }
            }
            for name in channel
                .users
                .iter()
                .map(|user| user.name.as_str())
                .chain(
                    channel
                        .messages
                        .iter()
                        .map(|message| message.sender.as_str()),
                )
                .chain(std::iter::once(username))
                .filter(|name| !name.is_empty())
            {
                let key = name.to_ascii_lowercase();
                people.entry(key.clone()).or_insert_with(|| {
                    let profile = profiles.get(&key);
                    Person {
                        friend: friends.contains(&key),
                        foe: foes.contains(&key),
                        staff: staff.contains(&key),
                        clan: profile.map_or_else(String::new, |p| p.clan.clone()),
                        country: profile.map_or_else(String::new, |p| p.country.clone()),
                        avatar_url: profile.map_or_else(String::new, |p| p.avatar_url.clone()),
                        avatar_tooltip: profile
                            .map_or_else(String::new, |p| p.avatar_tooltip.clone()),
                        note: profile
                            .and_then(|p| notes_by_id.get(&p.id))
                            .map(|note| (*note).to_owned()),
                        has_account: !social_known || profile.is_some(),
                        rating: displayed_rating(profile, board),
                    }
                });
            }
            visible_messages.extend(channel.messages.iter().enumerate().filter_map(
                |(ix, line)| {
                    let sender = line.sender.to_ascii_lowercase();
                    ((preferences.show_joins_parts || line.kind != ChatMessageKind::Info)
                        && !(state.settings.chat.hide_foe_messages && foes.contains(&sender))
                        && !muted.contains(&sender))
                    .then_some(ix)
                },
            ));
        }
        let party_room = party_chat_channel(
            &state.lobby.party,
            &state.social,
            state.auth.player.as_ref(),
        );
        let lobby_connected = state.lobby.status == LobbyStatus::Connected;
        Self {
            lobby_connected,
            party_room: party_room.clone(),
            status: chat.status,
            showing: state.nav.active_tab == Tab::Chat,
            channels: chat
                .channels
                .iter()
                .map(|channel| ChannelSummary {
                    name: channel.name.clone(),
                    unread: channel.unread,
                    mentions: channel.unread_mentions,
                    pinned: channel.name.eq_ignore_ascii_case(DEFAULT_CHANNEL)
                        || party_room
                            .as_ref()
                            .is_some_and(|name| channel.name.eq_ignore_ascii_case(name)),
                })
                .collect(),
            active: active.cloned().unwrap_or_default(),
            username: username.to_owned(),
            preferences,
            visible_messages,
            users_by_name,
            msgid_index,
            people,
            profiles,
            presences,
            collapsed_groups: name_set(&state.settings.chat.hidden_roster_categories),
            peer,
            hover_panels: state.settings.appearance.hover_panels,
            hover_open_delay_ms: state.settings.appearance.hover_open_delay_ms,
            hover_close_delay_ms: state.settings.appearance.hover_close_delay_ms,
        }
    }

    /// Take a lobby change: who is in which game. `false` when the change
    /// reaches further (the connection or the party room) and the model has
    /// to be rebuilt instead.
    pub fn sync_presences(&mut self, state: &AppState) -> bool {
        let party_room = party_chat_channel(
            &state.lobby.party,
            &state.social,
            state.auth.player.as_ref(),
        );
        if self.lobby_connected != (state.lobby.status == LobbyStatus::Connected)
            || self.party_room != party_room
        {
            return false;
        }
        self.presences = Rc::new(presence_index(state));
        if let Some(peer) = &mut self.peer {
            peer.game = self
                .presences
                .get(&self.active.name.to_ascii_lowercase())
                .cloned();
        }
        true
    }

    pub fn can_send(&self) -> bool {
        self.status == ChatStatus::Connected && !self.active.name.is_empty()
    }

    pub fn person(&self, name: &str) -> Option<&Person> {
        self.people.get(&name.to_ascii_lowercase())
    }

    pub fn profile(&self, name: &str) -> Option<&PlayerProfile> {
        self.profiles.get(&name.to_ascii_lowercase())
    }

    pub fn presence(&self, name: &str) -> Option<&GamePresence> {
        self.presences.get(&name.to_ascii_lowercase())
    }

    pub fn user(&self, name: &str) -> Option<&ChatUser> {
        let &ix = self.users_by_name.get(&name.to_ascii_lowercase())?;
        self.active.users.get(ix)
    }

    pub fn message_by_msgid(
        &self,
        msgid: &str,
    ) -> Option<(usize, &faf_domain::state::ChatMessage)> {
        if msgid.is_empty() {
            return None;
        }
        let &ix = self.msgid_index.get(msgid)?;
        self.active.messages.get(ix).map(|msg| (ix, msg))
    }
}

fn presence_index(state: &AppState) -> HashMap<String, GamePresence> {
    game_presence_index(&state.lobby.games, &state.lobby.live_games, now_seconds())
}

fn name_set(names: &[String]) -> HashSet<String> {
    names.iter().map(|name| name.to_ascii_lowercase()).collect()
}

pub(super) fn now_seconds() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs() as u32)
}

#[cfg(test)]
mod tests {
    use super::{ChatModel, Reuse};
    use faf_domain::state::{AppState, LobbyStatus};
    use std::rc::Rc;

    #[test]
    fn a_lobby_change_updates_presences_until_the_connection_changes() {
        let mut state = AppState::default();
        let mut model = ChatModel::from_state(&state, "global");
        let profiles = model.profiles.clone();
        assert!(model.sync_presences(&state));
        assert!(Rc::ptr_eq(&profiles, &model.profiles));

        state.lobby.status = LobbyStatus::Connected;
        assert!(
            !model.sync_presences(&state),
            "accounts become known on connect, so the model is rebuilt"
        );
    }

    #[test]
    fn a_rebuild_shares_what_it_is_given() {
        let state = AppState::default();
        let first = ChatModel::from_state(&state, "global");
        let next = ChatModel::rebuild(
            &state,
            "global",
            Reuse {
                profiles: Some(first.profiles.clone()),
                presences: None,
            },
        );
        assert!(Rc::ptr_eq(&first.profiles, &next.profiles));
        assert!(!Rc::ptr_eq(&first.presences, &next.presences));
    }
}
