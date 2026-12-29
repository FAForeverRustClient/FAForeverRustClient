use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use faf_domain::protocol::lobby::party_chat_channel;
use faf_domain::state::{
    AppState, ChatChannel, ChatMessage, ChatMessageKind, ChatNameColors, ChatStatus, ChatUser,
    LobbyStatus, PlayerProfile, Tab, DEFAULT_CHANNEL,
};

use super::game_card::{displayed_rating, game_presence, GamePresence};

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
    // Same positions as active.messages, including filtered and historical rows.
    pub prepared: Vec<super::messages::Line>,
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
    pub profiles: Rc<crate::directory::Profiles>,
    /// Who is in which game. Rebuilt only for lobby changes.
    pub presences: Rc<crate::directory::Games>,
    presence_time: u32,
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
    pub profiles: Option<Rc<crate::directory::Profiles>>,
    pub presences: Option<Rc<crate::directory::Games>>,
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
        let muted = name_set(&state.settings.chat.muted_players);
        let preferences = DisplayPreferences::from_state(state);
        let profiles = reuse.profiles.unwrap_or_else(|| {
            crate::directory::Profiles::snapshot(
                &Default::default(),
                &state.social.players,
                &Rc::default(),
            )
        });
        let presences = reuse.presences.unwrap_or_else(|| {
            crate::directory::Directory::default()
                .games(&state.lobby.games, &state.lobby.live_games)
        });
        let presence_time = now_seconds();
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
                            .any(|user| !user.away && user.name.eq_ignore_ascii_case(peer_name))
                    });
                let directory_ready = state.lobby.status == LobbyStatus::Connected
                    && state
                        .social
                        .players
                        .iter()
                        .any(|player| !player.login.eq_ignore_ascii_case(username));
                Peer {
                    online: if on_chat || profiles.get(&peer_key).is_some() {
                        Some(true)
                    } else if directory_ready {
                        Some(false)
                    } else {
                        None
                    },
                    game: presences
                        .find(&peer_key)
                        .map(|(game, live)| game_presence(game, live, &peer_key, presence_time)),
                }
            });
        let directory = Directory::new(state, &profiles, board);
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
                if let std::collections::hash_map::Entry::Vacant(entry) = people.entry(key) {
                    let person = directory.person(entry.key());
                    entry.insert(person);
                }
            }
            let lines = LineFilter {
                show_joins_parts: preferences.show_joins_parts,
                hide_foe_messages: state.settings.chat.hide_foe_messages,
                foes: &directory.foes,
                muted: &muted,
            };
            visible_messages.extend(
                channel
                    .messages
                    .iter()
                    .enumerate()
                    .filter_map(|(ix, line)| lines.shows(line).then_some(ix)),
            );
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
            prepared: (0..active.map_or(0, |c| c.messages.len()))
                .map(|_| Default::default())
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
            presence_time,
            collapsed_groups: name_set(&state.settings.chat.hidden_roster_categories),
            peer,
            hover_panels: state.settings.appearance.hover_panels,
            hover_open_delay_ms: state.settings.appearance.hover_open_delay_ms,
            hover_close_delay_ms: state.settings.appearance.hover_close_delay_ms,
        }
    }

    pub fn reuse_lines(&mut self, old: &mut Self) {
        if self.active.name != old.active.name {
            return;
        }
        for (i, (line, previous)) in self
            .active
            .messages
            .iter()
            .zip(&old.active.messages)
            .enumerate()
        {
            if line == previous {
                self.prepared[i] = std::mem::take(&mut old.prepared[i]);
                if self.preferences.use_24_hour_time != old.preferences.use_24_hour_time {
                    self.prepared[i].reset_time();
                }
            }
        }
    }

    /// None requires a full rebuild (connection or party room changed).
    /// Otherwise report whether a game or its replay availability changed.
    pub fn sync_presences(
        &mut self,
        state: &AppState,
        directory: &crate::directory::Directory,
    ) -> Option<bool> {
        let party_room = party_chat_channel(
            &state.lobby.party,
            &state.social,
            state.auth.player.as_ref(),
        );
        if self.lobby_connected != (state.lobby.status == LobbyStatus::Connected)
            || self.party_room != party_room
        {
            return None;
        }
        let next = directory.games(&state.lobby.games, &state.lobby.live_games);
        let now = now_seconds();
        if Rc::ptr_eq(&next, &self.presences)
            && (self.presence_time == now
                || next.live.iter().all(|game| {
                    use super::game_card::is_live_replay_delayed;
                    is_live_replay_delayed(game.launched_at, self.presence_time)
                        == is_live_replay_delayed(game.launched_at, now)
                }))
        {
            return Some(false);
        }
        self.presences = next;
        self.presence_time = now;
        if let Some(peer) = &mut self.peer {
            let name = &self.active.name;
            peer.game = self
                .presences
                .find(&name.to_ascii_lowercase())
                .map(|(game, live)| game_presence(game, live, name, self.presence_time));
        }
        Some(true)
    }

    /// Take a chat change that added lines to the active channel (perhaps
    /// evicting old ones), changed its roster, or touched other channels'
    /// counters. Copies the new lines alone and indexes only them, and makes
    /// entries only for people not seen before, instead of copying the
    /// channel and everyone's entry again. `None`, with the model
    /// untouched, when the change is anything else: another channel, an
    /// edit, reactions, a topic, earlier history or a new name; the model is
    /// then rebuilt.
    pub fn sync_channel(
        &mut self,
        state: &AppState,
        board: &str,
        lobby: Option<&crate::directory::Directory>,
    ) -> Option<Synced> {
        let chat = &state.chat;
        let channel = chat.channel(&chat.active_channel)?;
        let username = if chat.username.is_empty() {
            state
                .auth
                .player
                .as_ref()
                .map_or("", |player| player.name.as_str())
        } else {
            &chat.username
        };
        // A private conversation's peer status reads every other roster.
        if channel.name != self.active.name
            || channel.is_private()
            || chat.status != self.status
            || username != self.username
            || channel.topic != self.active.topic
            || channel.history_exhausted != self.active.history_exhausted
            || channel.reactions != self.active.reactions
            || chat.channels.len() != self.channels.len()
            || chat
                .channels
                .iter()
                .zip(&self.channels)
                .any(|(next, summary)| next.name != summary.name)
        {
            return None;
        }
        let diff = diff_lines(&self.active.messages, &channel.messages)?;
        // Check the channel before refreshing presences. A rejected mixed
        // update leaves both projections untouched for the full rebuild.
        if let Some(directory) = lobby {
            self.sync_presences(state, directory)?;
        }
        let roster = channel.users != self.active.users;

        let evicted = diff.keep.iter().any(|keep| !keep);
        if evicted {
            let mut keep = diff.keep.iter();
            self.prepared
                .retain(|_| *keep.next().expect("one flag per line"));
            let mut keep = diff.keep.iter();
            self.active
                .messages
                .retain(|_| *keep.next().expect("one flag per line"));
        }
        let first_new = self.active.messages.len();
        self.active
            .messages
            .extend_from_slice(&channel.messages[diff.first_added..]);
        self.prepared
            .resize_with(self.active.messages.len(), Default::default);

        let foes = name_set(&state.social.foes);
        let muted = name_set(&state.settings.chat.muted_players);
        let lines = LineFilter {
            show_joins_parts: self.preferences.show_joins_parts,
            hide_foe_messages: state.settings.chat.hide_foe_messages,
            foes: &foes,
            muted: &muted,
        };
        let messages = &self.active.messages;
        // Positions shift when lines leave, so the two indexes are worked out
        // again then; that is still only the lines, not the people.
        let indexed_from = if evicted {
            self.msgid_index.clear();
            self.visible_messages.clear();
            0
        } else {
            first_new
        };
        for (ix, line) in messages.iter().enumerate().skip(indexed_from) {
            if !line.msgid.is_empty() {
                self.msgid_index.entry(line.msgid.clone()).or_insert(ix);
            }
            if lines.shows(line) {
                self.visible_messages.push(ix);
            }
        }
        if roster {
            // Joins land anywhere in the sorted roster, so the lookup is made
            // again; entries for those who left stay until the next rebuild.
            self.active.users.clone_from(&channel.users);
            self.users_by_name.clear();
            self.users_by_name.reserve(self.active.users.len());
            for (ix, user) in self.active.users.iter().enumerate() {
                self.users_by_name
                    .entry(user.name.to_ascii_lowercase())
                    .or_insert(ix);
            }
        }
        let joined = roster
            .then_some(self.active.users.iter().map(|user| user.name.as_str()))
            .into_iter()
            .flatten();
        let mut newcomers: Vec<String> = messages[first_new..]
            .iter()
            .map(|line| line.sender.as_str())
            .chain(joined)
            .map(str::to_ascii_lowercase)
            .filter(|key| !key.is_empty() && !self.people.contains_key(key))
            .collect();
        newcomers.sort_unstable();
        newcomers.dedup();
        if !newcomers.is_empty() {
            let directory = Directory::new(state, &self.profiles, board);
            for key in newcomers {
                let person = directory.person(&key);
                self.people.insert(key, person);
            }
        }

        self.active.unread = channel.unread;
        self.active.unread_mentions = channel.unread_mentions;
        if self.active.typing != channel.typing {
            self.active.typing.clone_from(&channel.typing);
        }
        for (summary, next) in self.channels.iter_mut().zip(&chat.channels) {
            summary.unread = next.unread;
            summary.mentions = next.unread_mentions;
        }
        Some(Synced {
            roster,
            retained: evicted.then_some(diff.keep),
        })
    }

    pub fn can_send(&self) -> bool {
        self.status == ChatStatus::Connected && !self.active.name.is_empty()
    }

    /// Whether the open channel takes a new topic from us: the chat server
    /// lets its operators change it, whom the roster marks as moderators.
    pub fn may_edit_topic(&self) -> bool {
        self.can_send()
            && !self.active.is_private()
            && self
                .user(&self.username)
                .is_some_and(ChatUser::is_moderator)
    }

    /// How many members of the open channel are here: the chat server keeps
    /// the disconnected ones in the list, marked away.
    pub fn present_users(&self) -> usize {
        self.active.users.iter().filter(|user| !user.away).count()
    }

    pub fn person(&self, name: &str) -> Option<&Person> {
        self.people.get(&name.to_ascii_lowercase())
    }

    pub fn profile(&self, name: &str) -> Option<&PlayerProfile> {
        self.profiles.get(&name.to_ascii_lowercase())
    }

    pub fn presence(&self, name: &str) -> Option<GamePresence> {
        let (game, live) = self.presences.find(&name.to_ascii_lowercase())?;
        Some(game_presence(game, live, name, self.presence_time))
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

/// What `ChatModel::sync_channel` changed beyond the lines.
pub(super) struct Synced {
    /// The roster changed: its groups need working out again.
    pub roster: bool,
    /// When history was evicted, one flag per original message.
    pub retained: Option<Vec<bool>>,
}

/// Which lines of a channel the log shows.
struct LineFilter<'a> {
    show_joins_parts: bool,
    hide_foe_messages: bool,
    foes: &'a HashSet<String>,
    muted: &'a HashSet<String>,
}

impl LineFilter<'_> {
    fn shows(&self, line: &ChatMessage) -> bool {
        let sender = line.sender.to_ascii_lowercase();
        (self.show_joins_parts || line.kind != ChatMessageKind::Info)
            && !(self.hide_foe_messages && self.foes.contains(&sender))
            && !self.muted.contains(&sender)
    }
}

/// What a participant's entry is made from.
struct Directory<'a> {
    friends: HashSet<String>,
    foes: HashSet<String>,
    staff: HashSet<String>,
    notes_by_id: HashMap<i32, &'a str>,
    social_known: bool,
    profiles: &'a crate::directory::Profiles,
    board: &'a str,
}

impl<'a> Directory<'a> {
    fn new(state: &'a AppState, profiles: &'a crate::directory::Profiles, board: &'a str) -> Self {
        Self {
            friends: name_set(&state.social.friends),
            foes: name_set(&state.social.foes),
            staff: name_set(&state.social.staff),
            notes_by_id: state
                .settings
                .social
                .player_notes
                .iter()
                .filter(|entry| !entry.note.trim().is_empty())
                .map(|entry| (entry.player_id, entry.note.as_str()))
                .collect(),
            social_known: state.lobby.status == LobbyStatus::Connected
                && !state.social.players.is_empty(),
            profiles,
            board,
        }
    }

    /// The entry for a lowercase name.
    fn person(&self, key: &str) -> Person {
        let profile = self.profiles.get(key);
        Person {
            friend: self.friends.contains(key),
            foe: self.foes.contains(key),
            staff: self.staff.contains(key),
            clan: profile.map_or_else(String::new, |p| p.clan.clone()),
            country: profile.map_or_else(String::new, |p| p.country.clone()),
            avatar_url: profile.map_or_else(String::new, |p| p.avatar_url.clone()),
            avatar_tooltip: profile.map_or_else(String::new, |p| p.avatar_tooltip.clone()),
            note: profile
                .and_then(|p| self.notes_by_id.get(&p.id))
                .map(|note| (*note).to_owned()),
            has_account: !self.social_known || profile.is_some(),
            rating: displayed_rating(profile, self.board),
        }
    }
}

/// How a channel's lines went from `old` to `new`: which old lines are
/// still there (`keep`, one flag per old line) and where the added ones
/// start in `new`.
struct LineDiff {
    keep: Vec<bool>,
    first_added: usize,
}

/// Lines are matched by their local id, which only grows. `None` when the
/// change is not lines leaving and lines arriving at the end: a kept line
/// whose content changed (an edit or a redaction), or nothing kept at all
/// (earlier history put in front, or a different list).
fn diff_lines(old: &[ChatMessage], new: &[ChatMessage]) -> Option<LineDiff> {
    let mut keep = vec![false; old.len()];
    let mut next = 0;
    for (ix, line) in old.iter().enumerate() {
        match new.get(next) {
            Some(candidate) if candidate.id == line.id => {
                if candidate != line {
                    return None;
                }
                keep[ix] = true;
                next += 1;
            }
            _ => {}
        }
    }
    if next == 0 && !old.is_empty() {
        return None;
    }
    Some(LineDiff {
        keep,
        first_added: next,
    })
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
    use faf_domain::state::{
        AppState, ChatChannel, ChatMessage, ChatMessageKind, ChatStatus, ChatUser, LobbyStatus,
        MessageReactions,
    };
    use std::rc::Rc;

    const ROOM: &str = "#aeolus";

    fn line(id: u32, sender: &str, kind: ChatMessageKind) -> ChatMessage {
        ChatMessage {
            id: id.to_string(),
            sender: sender.into(),
            content: format!("line {id}"),
            timestamp: String::new(),
            kind,
            msgid: format!("m{id}"),
            reply_to: String::new(),
        }
    }

    fn talk(id: u32, sender: &str) -> ChatMessage {
        line(id, sender, ChatMessageKind::Message)
    }

    fn room_state(messages: Vec<ChatMessage>) -> AppState {
        let mut state = AppState::default();
        state.chat.username = "Self".into();
        state.chat.active_channel = ROOM.into();
        state.chat.channels.push(ChatChannel {
            name: ROOM.into(),
            users: vec![ChatUser::new("Self", "")],
            messages,
            ..Default::default()
        });
        state.chat.channels.push(ChatChannel {
            name: "#other".into(),
            ..Default::default()
        });
        state
    }

    fn room(state: &mut AppState) -> &mut ChatChannel {
        state
            .chat
            .channels
            .iter_mut()
            .find(|channel| channel.name == ROOM)
            .unwrap()
    }

    /// The quick path must leave the model as a full rebuild would.
    fn assert_same_as_rebuild(model: &ChatModel, state: &AppState) {
        let full = ChatModel::from_state(state, "global");
        assert_eq!(model.active, full.active);
        assert_eq!(model.visible_messages, full.visible_messages);
        assert_eq!(model.msgid_index, full.msgid_index);
        assert_eq!(model.users_by_name, full.users_by_name);
        for key in full.people.keys() {
            assert!(model.people.contains_key(key), "{key} missing");
        }
        let counts = |m: &ChatModel| {
            m.channels
                .iter()
                .map(|c| (c.name.clone(), c.unread, c.mentions))
                .collect::<Vec<_>>()
        };
        assert_eq!(counts(model), counts(&full));
    }

    #[test]
    fn only_a_connected_channel_operator_may_edit_the_topic() {
        let may_edit = |state: &AppState| ChatModel::from_state(state, "global").may_edit_topic();
        let mut state = room_state(Vec::new());
        state.chat.status = ChatStatus::Connected;
        assert!(!may_edit(&state), "a member without an operator mode");

        room(&mut state).users = vec![ChatUser::new("Self", "+"), ChatUser::new("QAI", "@")];
        assert!(!may_edit(&state), "somebody else's operator mode");

        room(&mut state).users = vec![ChatUser::new("self", "@")];
        assert!(may_edit(&state));

        state.chat.status = ChatStatus::Connecting;
        assert!(!may_edit(&state), "no connection to send it over");
    }

    #[test]
    fn mixed_chat_and_lobby_updates_keep_the_directory_and_obey_connection_changes() {
        let mut state = room_state(vec![talk(1, "Self")]);
        let mut model = ChatModel::from_state(&state, "global");
        let profiles = model.profiles.clone();
        room(&mut state).messages.push(talk(2, "Guest"));
        assert!(model
            .sync_channel(&state, "global", Some(&Default::default()))
            .is_some());
        assert_same_as_rebuild(&model, &state);
        assert!(Rc::ptr_eq(&profiles, &model.profiles));
        let presences = model.presences.clone();
        let topic = room(&mut state).topic.clone();
        room(&mut state).topic = "Changed topic".into();
        assert!(model
            .sync_channel(&state, "global", Some(&Default::default()))
            .is_none());
        assert!(Rc::ptr_eq(&presences, &model.presences));
        room(&mut state).topic = topic;
        state.lobby.status = LobbyStatus::Connected;
        assert!(model
            .sync_channel(&state, "global", Some(&Default::default()))
            .is_none());
    }

    #[test]
    fn new_lines_are_appended_without_a_rebuild() {
        let mut state = room_state(vec![talk(1, "Hawk"), talk(2, "Self")]);
        let mut model = ChatModel::from_state(&state, "global");
        room(&mut state).messages.push(talk(3, "Sainse"));
        room(&mut state).unread = 1;
        state.chat.channels[1].unread = 4;
        assert!(model.sync_channel(&state, "global", None).is_some());
        assert_same_as_rebuild(&model, &state);
        assert!(model.person("Sainse").is_some());
    }

    #[test]
    fn a_join_updates_the_roster_and_adds_only_the_newcomer() {
        let mut state = room_state(vec![talk(1, "Hawk")]);
        room(&mut state).users.push(ChatUser::new("Zed", ""));
        let mut model = ChatModel::from_state(&state, "global");
        assert!(model.person("Ann").is_none());
        // Sorted roster: the newcomer lands in the middle, and leaves a join line.
        let users = &mut room(&mut state).users;
        users.insert(0, ChatUser::new("Ann", "@"));
        users.retain(|user| user.name != "Zed");
        room(&mut state)
            .messages
            .push(line(2, "Ann", ChatMessageKind::Info));
        let synced = model
            .sync_channel(&state, "global", None)
            .expect("quick path");
        assert!(synced.roster);
        assert_same_as_rebuild(&model, &state);
        assert_eq!(model.user("ann").map(|u| u.elevation.as_str()), Some("@"));
        assert!(model.user("Zed").is_none());
        assert!(model.person("Ann").is_some());
        // Lines alone leave the roster be.
        room(&mut state).messages.push(talk(3, "Ann"));
        assert!(!model.sync_channel(&state, "global", None).unwrap().roster);
    }

    #[test]
    fn evicted_lines_leave_from_anywhere_while_new_ones_arrive() {
        let info = |id| line(id, "Hawk", ChatMessageKind::Info);
        let mut state = room_state(vec![talk(1, "Hawk"), info(2), talk(3, "Self"), info(4)]);
        state.settings.chat.show_joins_parts = false;
        let mut model = ChatModel::from_state(&state, "global");
        // The oldest join leaves from the middle, the oldest line from the front.
        room(&mut state).messages = vec![talk(3, "Self"), info(4), info(5), talk(6, "rewer")];
        assert!(model.sync_channel(&state, "global", None).is_some());
        assert_same_as_rebuild(&model, &state);
        assert_eq!(model.message_by_msgid("m6").map(|(ix, _)| ix), Some(3));
    }

    #[test]
    fn prepared_lines_follow_eviction_and_reject_edits_with_the_same_id() {
        let mut state = room_state(vec![talk(1, "Hawk"), talk(2, "Self")]);
        let mut model = ChatModel::from_state(&state, "global");
        assert!(model.prepared[0].matches(&model.active.messages[0], "line 1"));
        assert!(model.prepared[1].matches(&model.active.messages[1], "line 2"));
        room(&mut state).messages = vec![talk(2, "Self"), talk(3, "Guest")];
        model.sync_channel(&state, "global", None).unwrap();
        assert!(model.prepared[0].matches(&model.active.messages[0], "line 2"));
        assert!(model.prepared[1].matches(&model.active.messages[1], "line 3"));
        room(&mut state).messages[0].content = "edited".into();
        let mut next = ChatModel::from_state(&state, "global");
        next.reuse_lines(&mut model);
        assert!(next.prepared[0].matches(&next.active.messages[0], "edited"));
        assert!(!next.prepared[0].matches(&next.active.messages[0], "line 2"));
    }

    #[test]
    fn anything_but_new_lines_asks_for_a_rebuild_and_changes_nothing() {
        let base = vec![talk(1, "Hawk"), talk(2, "Self")];
        type Change = (&'static str, fn(&mut AppState));
        let changes: [Change; 5] = [
            ("an edit", |s| room(s).messages[1].content = "edited".into()),
            ("earlier history", |s| {
                room(s).messages.insert(0, talk(0, "Old"))
            }),
            ("reactions", |s| {
                room(s).reactions.push(MessageReactions {
                    msgid: "m1".into(),
                    entries: Vec::new(),
                })
            }),
            ("a topic", |s| room(s).topic = "new".into()),
            ("another channel", |s| {
                s.chat.active_channel = "#other".into()
            }),
        ];
        for (what, change) in changes {
            let mut state = room_state(base.clone());
            let mut model = ChatModel::from_state(&state, "global");
            change(&mut state);
            room(&mut state).messages.push(talk(9, "Sainse"));
            assert!(
                model.sync_channel(&state, "global", None).is_none(),
                "{what}"
            );
            assert_eq!(model.active.messages, base, "{what} changed the model");
        }
    }

    #[test]
    fn a_lobby_change_updates_presences_until_the_connection_changes() {
        let mut state = AppState::default();
        let mut model = ChatModel::from_state(&state, "global");
        let profiles = model.profiles.clone();
        let directory = Default::default();
        assert_eq!(model.sync_presences(&state, &directory), Some(true));
        assert_eq!(model.sync_presences(&state, &directory), Some(false));
        assert!(Rc::ptr_eq(&profiles, &model.profiles));

        state.lobby.status = LobbyStatus::Connected;
        assert!(
            model.sync_presences(&state, &directory).is_none(),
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
