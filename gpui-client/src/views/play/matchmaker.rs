//! Native Matchmaker and Party view inside the Play tab.

mod breakdown;
mod chat;
mod dialogs;
mod model;
mod party;
mod recent;
mod sticky;

use gpui_kit::component::scroll::ScrollableElement;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use faf_domain::state::player_card::{
    MatchmakerPlayerProfile, PlayerCardCommand, PlayerCardStatus, PlayerLeaguePlacement,
    PlayerRatingSummary,
};
use faf_domain::state::replays::{VaultReplay, VaultStatus};
use faf_domain::state::settings::BrowsingPreferencesPatch;
use faf_domain::state::{
    Game, JoinState, LobbyCommand, MatchmakerQueue, MatchmakingState, PartyState,
    PlayerLobbyRating, PlayerProfile, ReplayCommand, SettingsCommand,
};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{Disableable, Icon, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, HeldChanges, Slice, StateChanged};
use crate::i18n::{t, t_args};
use crate::theme::tokens;
use crate::views::leaderboard::player_card;

use super::maps::{MapIndex, PreviewCache};
use super::{player_color_for_panel, PlayView};
use crate::i18n::t_count;
use chat::PartyChatState;
use model::{
    active_search_queues, faction_color_token, faction_id_from_name, faction_label,
    format_clock_duration, members_in_game, now_millis, party_chat_width, placement_for_queue,
    placement_label, players_in_rating_range, queue_rating_graph, queue_title, rating_for_queue,
    secure_image_url, state_for_queue, toggle_faction, with_party_chat_resized, PopTime,
    QueueDisplayState, QueueRatingGraph, MATCHMAKER_FACTIONS,
};
use party::division_badge;

pub(super) struct MatchmakerView {
    core: Entity<Core>,
    play: WeakEntity<PlayView>,
    visible: bool,
    offline: bool,
    own_id: Option<i32>,
    own_name: String,
    own_country: String,
    own_lobby_ratings: Vec<PlayerLobbyRating>,
    seen_lobby_ratings_key: Option<String>,
    requested_profile_id: Option<i32>,
    requested_party_ids_key: String,
    requested_recent_for: String,
    profile: Option<MatchmakerPlayerProfile>,
    profile_status: PlayerCardStatus,
    profile_error: String,
    party_placements: BTreeMap<i32, Vec<PlayerLeaguePlacement>>,
    queues: Vec<MatchmakerQueue>,
    matchmaking: MatchmakingState,
    party: PartyState,
    games: std::rc::Rc<crate::directory::Games>,
    join: JoinState,
    party_profiles: Vec<PlayerProfile>,
    friends: HashSet<String>,
    foes: HashSet<String>,
    unselected_queues: Vec<String>,
    /// What the player asked of the running search and its queues do not show
    /// yet.
    asked_of_search: BTreeMap<String, bool>,
    /// Pops each searched queue has been through without a match.
    failed_pops: BTreeMap<String, i32>,
    /// The queue whose rating figure is open, and whether over its card.
    breakdown: Option<(String, bool)>,
    /// Where the queue cards were last drawn, for the room above them.
    card_tops: Rc<RefCell<HashMap<String, Pixels>>>,
    selected_factions: Vec<String>,
    pending_factions: Option<Vec<String>>,
    faction_confirm_open: bool,
    last_confirm_context: (bool, Option<i32>, Option<i32>, String),
    chat_width_stored: u32,
    drag_chat_width: Option<u32>,
    drag_origin: Option<(f32, f32)>,
    party_chat: PartyChatState,
    recent_games: Vec<VaultReplay>,
    recent_status: VaultStatus,
    recent_columns: recent::Columns,
    maps: MapIndex,
    art: PreviewCache,
    held: HeldChanges,
    _subscription: Subscription,
}

// The parent observes only the keyed holder. The text entity notifies on
// its own, and dropping its row also cancels the pending wake-up.
#[derive(IntoElement, Clone, PartialEq, Eq)]
enum ClockLabel {
    Pop(PopTime),
    Age(String),
}

struct Clock {
    source: ClockLabel,
    wake: Option<Task<()>>,
}

impl RenderOnce for ClockLabel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let holder = window.use_keyed_state("matchmaker-clock", cx, |_, cx| {
            cx.new(|_| Clock {
                source: self.clone(),
                wake: None,
            })
        });
        let clock = holder.read(cx).clone();
        if clock.read(cx).source != self {
            clock.update(cx, |clock, _| {
                clock.wake = None;
                clock.source = self;
            });
        }
        clock
    }
}

impl Render for Clock {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = now_millis();
        let (text, delay) = match &self.source {
            ClockLabel::Pop(pop) => (
                format_clock_duration(pop.remaining(now)),
                pop.next_change(now),
            ),
            ClockLabel::Age(iso) => (
                model::format_age_or_date(iso, now),
                model::next_age_change(iso, now),
            ),
        };
        if self.wake.is_none() {
            self.wake = delay.map(|millis| {
                cx.spawn(async move |clock, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(millis))
                        .await;
                    let _ = clock.update(cx, |clock, cx| {
                        clock.wake = None;
                        cx.notify();
                    });
                })
            });
        }
        text
    }
}

impl MatchmakerView {
    pub fn new(
        core: Entity<Core>,
        play: WeakEntity<PlayView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.subscribe_in(
            &core,
            window,
            |this, _, event: &StateChanged, window, cx| {
                this.refresh(event, window, cx);
            },
        );
        let party_chat = PartyChatState::new(window, cx);
        let mut view = Self {
            core,
            play,
            visible: true,
            offline: false,
            own_id: None,
            own_name: String::new(),
            own_country: String::new(),
            own_lobby_ratings: Vec::new(),
            seen_lobby_ratings_key: None,
            requested_profile_id: None,
            requested_party_ids_key: String::new(),
            requested_recent_for: String::new(),
            profile: None,
            profile_status: PlayerCardStatus::Idle,
            profile_error: String::new(),
            party_placements: BTreeMap::new(),
            queues: Vec::new(),
            matchmaking: MatchmakingState::Idle,
            party: PartyState::default(),
            games: Default::default(),
            join: JoinState::Idle,
            party_profiles: Vec::new(),
            friends: HashSet::new(),
            foes: HashSet::new(),
            unselected_queues: Vec::new(),
            asked_of_search: BTreeMap::new(),
            failed_pops: BTreeMap::new(),
            breakdown: None,
            card_tops: Default::default(),
            selected_factions: MATCHMAKER_FACTIONS
                .iter()
                .map(|faction| (*faction).to_owned())
                .collect(),
            pending_factions: None,
            faction_confirm_open: false,
            last_confirm_context: (false, None, None, String::new()),
            chat_width_stored: 0,
            drag_chat_width: None,
            drag_origin: None,
            party_chat,
            recent_games: Vec::new(),
            recent_status: VaultStatus::Idle,
            recent_columns: recent::Columns::default(),
            maps: MapIndex::default(),
            art: PreviewCache::default(),
            held: HeldChanges::default(),
            _subscription: subscription,
        };
        view.refresh(&StateChanged([Slice::All].into()), window, cx);
        view
    }

    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible != visible {
            self.visible = visible;
            if visible {
                if let Some(held) = self.held.take() {
                    self.sync_slices(&held, cx);
                }
                if !self.own_name.is_empty() {
                    self.send(ReplayCommand::LoadRecentMatchmaker, cx);
                }
            }
            cx.notify();
        }
    }

    pub(super) fn send(&self, command: impl Into<faf_domain::AppCommand>, cx: &App) {
        self.core.read(cx).dispatch(command);
    }

    pub(super) fn is_searching(&self) -> bool {
        !active_search_queues(&self.matchmaking).is_empty()
    }

    fn is_preparing(&self) -> bool {
        matches!(self.matchmaking, MatchmakingState::Preparing { .. })
    }

    pub(super) fn search_locked(&self) -> bool {
        matches!(
            self.matchmaking,
            MatchmakingState::MatchFound { .. } | MatchmakingState::Launching { .. }
        )
    }

    fn party_needs_leader(&self) -> bool {
        self.party.members.len() > 1 && self.party.owner_id != self.own_id
    }

    fn sync_slices(&mut self, event: &StateChanged, cx: &mut Context<Self>) -> bool {
        let lobby = event.touches(Slice::Lobby);
        let social = event.touches(Slice::Social);
        let auth = event.touches(Slice::Auth);
        let player_card = event.touches(Slice::PlayerCard);
        let settings = event.touches(Slice::Settings);
        let maps = event.touches(Slice::Maps);
        let replays = event.touches(Slice::Replays);
        let chat = event.touches(Slice::Chat);
        let session = event.touches(Slice::Session);
        let preview = event.touches(Slice::MapGenerator) || event.touches(Slice::Install);

        if !(lobby
            || social
            || auth
            || player_card
            || settings
            || maps
            || replays
            || chat
            || session
            || preview)
        {
            return false;
        }

        self.core.read(cx).read(|state| {
            if session {
                self.offline = state.session.offline_auth;
            }
            if auth {
                self.own_id = state.auth.player.as_ref().map(|p| p.id);
                self.own_name = state
                    .auth
                    .player
                    .as_ref()
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
            }
            // The party panel needs only these profiles. The invite dialog
            // reads the full player directory separately when it opens.
            let roster_changed = lobby
                && !self
                    .party
                    .members
                    .iter()
                    .map(|member| member.player_id)
                    .eq(state
                        .lobby
                        .party
                        .members
                        .iter()
                        .map(|member| member.player_id));
            if social || auth || roster_changed {
                self.party_profiles = model::party_profiles(
                    &self.core.read(cx).directory,
                    &state.social.players,
                    &state.lobby.party,
                    self.own_id,
                );
            }
            if social || auth {
                self.friends = state
                    .social
                    .friends
                    .iter()
                    .map(|name| name.to_lowercase())
                    .collect();
                self.foes = state
                    .social
                    .foes
                    .iter()
                    .map(|name| name.to_lowercase())
                    .collect();
                let own_entry = self
                    .own_id
                    .and_then(|id| self.party_profiles.iter().find(|entry| entry.id == id));
                self.own_country = own_entry.map(|e| e.country.clone()).unwrap_or_default();
                self.own_lobby_ratings = own_entry.map(|e| e.ratings.clone()).unwrap_or_default();
            }
            if lobby {
                let mut queues = state.lobby.matchmaker_queues.clone();
                queues.sort_by(|left, right| {
                    left.team_size
                        .cmp(&right.team_size)
                        .then_with(|| left.queue_name.cmp(&right.queue_name))
                });
                self.queues = queues;
                self.matchmaking = state.lobby.matchmaking.clone();
                self.failed_pops = state.lobby.failed_pops.clone();
                let active = active_search_queues(&self.matchmaking).to_vec();
                self.asked_of_search
                    .retain(|name, wanted| !active.is_empty() && *wanted != active.contains(name));
                self.party = state.lobby.party.clone();
                self.games = self
                    .core
                    .read(cx)
                    .directory
                    .games(&state.lobby.games, &state.lobby.live_games);
                self.join = state.lobby.join.clone();
            }
            if player_card || auth {
                self.profile = state
                    .player_card
                    .matchmaker_profile
                    .as_ref()
                    .filter(|profile| Some(profile.player_id) == self.own_id)
                    .cloned();
                self.profile_status = state.player_card.matchmaker_profile_status;
                self.profile_error = state.player_card.matchmaker_profile_error.clone();
                self.party_placements = state.player_card.party_placements.clone();
            }
            if settings {
                self.unselected_queues =
                    state.settings.browsing.matchmaker_unselected_queues.clone();
                self.selected_factions = state.settings.browsing.matchmaker_factions.clone();
                self.chat_width_stored = state.settings.browsing.matchmaker_chat_width;
            }
            if maps {
                self.maps.refresh(&state.maps.vault);
            }
            if replays {
                self.recent_games = state.replays.recent_matchmaker.clone();
                self.recent_status = state.replays.recent_matchmaker_status.clone();
            }
            if chat || lobby || social || auth || settings {
                self.party_chat
                    .sync_from_state(state, !(chat || social || auth || settings));
            }
        });
        true
    }

    fn refresh(&mut self, event: &StateChanged, window: &mut Window, cx: &mut Context<Self>) {
        // Only a lobby change can start or end the search while hidden.
        // A deferred lobby update means we already saw that search stop.
        let defer = !self.visible
            && if event.touches(Slice::Lobby) {
                self.core
                    .read(cx)
                    .read(|state| active_search_queues(&state.lobby.matchmaking).is_empty())
            } else {
                self.held.touches(Slice::Lobby) || !self.is_searching()
            };
        if defer {
            self.held.hold(event);
            return;
        }
        // A party leader can start a search while this tab is hidden. Catch
        // up before acting on that search, including any deferred settings.
        let mut pending;
        let event = match self.held.take() {
            None => event,
            Some(held) => {
                pending = held;
                pending.0.extend(event.0.iter().copied());
                &pending
            }
        };
        if !self.sync_slices(event, cx) {
            return;
        }

        self.run_side_effects(window, cx);
        cx.notify();
    }

    fn run_side_effects(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 1. Load matchmaker profile once per signed-in player.
        if let Some(player_id) = self.own_id {
            let already_ready = self
                .profile
                .as_ref()
                .is_some_and(|p| p.player_id == player_id)
                && self.profile_status == PlayerCardStatus::Ready;
            if self.requested_profile_id != Some(player_id) && !already_ready {
                self.requested_profile_id = Some(player_id);
                let login = if self.own_name.is_empty() {
                    t("lobby.matchmaker.player")
                } else {
                    self.own_name.clone()
                };
                self.send(
                    PlayerCardCommand::LoadMatchmakerProfile { player_id, login },
                    cx,
                );
            }
        }

        // 2. Refresh profile when live lobby ratings move after a rated game (#449).
        if let Some(player_id) = self.own_id {
            let key = self
                .own_lobby_ratings
                .iter()
                .map(|r| format!("{}:{}:{}", r.leaderboard, r.mean, r.deviation))
                .collect::<Vec<_>>()
                .join("|");
            if !key.is_empty() {
                let previous = self.seen_lobby_ratings_key.replace(key.clone());
                if previous.is_some_and(|prev| prev != key) {
                    let login = if self.own_name.is_empty() {
                        t("lobby.matchmaker.player")
                    } else {
                        self.own_name.clone()
                    };
                    self.send(
                        PlayerCardCommand::LoadMatchmakerProfile { player_id, login },
                        cx,
                    );
                }
            }
        }

        // 3. Load party league placements when party membership changes.
        let mut party_ids: Vec<i32> = if !self.party.members.is_empty() {
            self.party.members.iter().map(|m| m.player_id).collect()
        } else {
            self.own_id.into_iter().collect()
        };
        party_ids.sort_unstable();
        party_ids.dedup();
        let party_ids_key = party_ids
            .iter()
            .map(i32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        if !party_ids.is_empty() && party_ids_key != self.requested_party_ids_key {
            self.requested_party_ids_key = party_ids_key.clone();
            self.send(
                PlayerCardCommand::LoadPartyPlacements {
                    player_ids: party_ids,
                },
                cx,
            );
        }

        // 4. Discard an unanswered faction-change confirmation if the search or
        // party context changed while the dialog was open.
        let confirm_context = (
            self.is_searching(),
            self.own_id,
            self.party.owner_id,
            party_ids_key,
        );
        if confirm_context != self.last_confirm_context {
            self.last_confirm_context = confirm_context;
            self.pending_factions = None;
            if self.faction_confirm_open {
                self.faction_confirm_open = false;
                window.close_dialog(cx);
            }
        }

        // 5. Leave queues that the party has outgrown while searching.
        let party_size = self.party.members.len() as i32;
        let outgrown: Vec<String> = active_search_queues(&self.matchmaking)
            .iter()
            .filter(|queue_name| {
                self.queues
                    .iter()
                    .find(|q| &q.queue_name == *queue_name)
                    .is_some_and(|q| party_size > q.team_size)
            })
            .cloned()
            .collect();
        for queue_name in outgrown {
            self.send(
                LobbyCommand::Matchmake {
                    queue_name,
                    start: false,
                },
                cx,
            );
        }

        // 6. Load recent matchmaker games once per signed-in player.
        if !self.own_name.is_empty() && self.requested_recent_for != self.own_name {
            self.requested_recent_for = self.own_name.clone();
            self.send(ReplayCommand::LoadRecentMatchmaker, cx);
        }
    }

    fn apply_factions(&mut self, factions: Vec<String>, cx: &mut Context<Self>) {
        self.selected_factions = factions.clone();
        self.send(
            SettingsCommand::PatchBrowsing {
                patch: Box::new(BrowsingPreferencesPatch {
                    matchmaker_factions: Some(factions.clone()),
                    ..Default::default()
                }),
            },
            cx,
        );
        self.send(LobbyCommand::SetPartyFactions { factions }, cx);
        cx.notify();
    }

    fn request_faction_toggle(
        &mut self,
        faction: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.search_locked() {
            return;
        }
        let Some(next) = toggle_faction(&self.selected_factions, faction) else {
            return;
        };
        if self.is_searching() {
            self.open_faction_confirm(next, window, cx);
        } else {
            self.apply_factions(next, cx);
        }
    }

    pub(super) fn confirm_pending_factions(&mut self, cx: &mut Context<Self>) {
        let Some(next) = self.pending_factions.take() else {
            return;
        };
        if !self.is_searching() {
            return;
        }
        // Before submission there is no server queue for the faction change to
        // cancel. Stop local preparation so it cannot queue later.
        if self.is_preparing() {
            let queues: Vec<String> = active_search_queues(&self.matchmaking).to_vec();
            for queue_name in queues {
                self.send(
                    LobbyCommand::Matchmake {
                        queue_name,
                        start: false,
                    },
                    cx,
                );
            }
        }
        self.apply_factions(next, cx);
    }

    /// The cards show the search while there is one: it can cover other queues
    /// than the saved selection, which an alert's button does not touch. A
    /// queue the party has outgrown is in no search, so its card keeps to the
    /// selection.
    fn is_selected(&self, queue: &MatchmakerQueue) -> bool {
        let name = &queue.queue_name;
        let active = active_search_queues(&self.matchmaking);
        if !active.is_empty() && self.party.members.len() as i32 <= queue.team_size {
            return self
                .asked_of_search
                .get(name)
                .copied()
                .unwrap_or_else(|| active.contains(name));
        }
        !self.unselected_queues.contains(name)
    }

    fn toggle_queue(&mut self, queue: &MatchmakerQueue, cx: &mut Context<Self>) {
        let selected = self.is_selected(queue);
        let mut next = self.unselected_queues.clone();
        next.retain(|name| name != &queue.queue_name);
        if selected {
            next.push(queue.queue_name.clone());
        }
        self.unselected_queues = next.clone();
        self.send(
            SettingsCommand::PatchBrowsing {
                patch: Box::new(BrowsingPreferencesPatch {
                    matchmaker_unselected_queues: Some(next),
                    ..Default::default()
                }),
            },
            cx,
        );

        if matches!(self.matchmaking, MatchmakingState::Searching { .. })
            && (self.party.members.len() as i32) <= queue.team_size
        {
            self.asked_of_search
                .insert(queue.queue_name.clone(), !selected);
            self.send(
                LobbyCommand::Matchmake {
                    queue_name: queue.queue_name.clone(),
                    start: !selected,
                },
                cx,
            );
        }
        cx.notify();
    }

    fn toggle_search(&mut self, compatible_queues: &[String], cx: &App) {
        if self.is_searching() {
            let active: Vec<String> = active_search_queues(&self.matchmaking).to_vec();
            for queue_name in active {
                self.send(
                    LobbyCommand::Matchmake {
                        queue_name,
                        start: false,
                    },
                    cx,
                );
            }
            return;
        }
        self.send(
            LobbyCommand::SetPartyFactions {
                factions: self.selected_factions.clone(),
            },
            cx,
        );
        self.send(
            LobbyCommand::StartSearch {
                queue_names: compatible_queues.to_vec(),
            },
            cx,
        );
    }

    fn save_chat_width(&mut self, width: u32, cx: &App) {
        self.chat_width_stored = width;
        self.send(
            SettingsCommand::PatchBrowsing {
                patch: Box::new(BrowsingPreferencesPatch {
                    matchmaker_chat_width: Some(width),
                    ..Default::default()
                }),
            },
            cx,
        );
    }

    /// The player's own name, which opens their profile (`MatchmakerPlayerCard.tsx`).
    fn profile_name(&self, display_name: String, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let own_id = self.own_id;
        let label = t("lobby.matchmaker.openProfile");
        // The own name in the colour chat gives it, as the web card's
        // `PlayerName` does.
        let self_color = self.core.read(cx).read(|state| {
            let hex = state.settings.chat.name_colors.self_color.clone();
            hex.strip_prefix('#')
                .filter(|hex| hex.len() == 6)
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .map(|value| Hsla::from(rgb(value)))
        });
        let self_color = player_color_for_panel(self_color.unwrap_or(colors.text), &colors);
        div()
            .id("matchmaker-player-name")
            .role(Role::Button)
            .aria_label(format!("{display_name}, {label}"))
            .when(own_id.is_some(), |el| {
                el.tab_index(0)
                    .cursor_pointer()
                    .rounded(colors.radius("sm"))
                    .hover(|style| style.bg(colors.surface_hover))
                    .focus_visible(|style| style.bg(colors.surface_hover))
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
                    })
                    .on_click(
                        cx.listener(|this, _, window, cx| this.open_own_profile(None, window, cx)),
                    )
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            this.open_own_profile(None, window, cx);
                            cx.stop_propagation();
                        }
                    }))
            })
            .my(px(2.))
            .text_size(px(17.))
            .font_weight(FontWeight::BOLD)
            .text_color(self_color)
            .child(display_name)
    }

    /// Open the signed-in player's card, on `tab` (Overview when `None`).
    pub(super) fn open_own_profile(
        &self,
        tab: Option<player_card::CardTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.own_id.is_none() && self.own_name.is_empty() {
            return;
        }
        player_card::open(
            &self.core,
            self.own_id,
            self.own_name.clone(),
            tab,
            window,
            cx,
        );
    }

    fn render_player_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let placement = self
            .profile
            .as_ref()
            .and_then(|profile| profile.league_placements.first());
        let display_name = self
            .profile
            .as_ref()
            .filter(|p| !p.login.is_empty())
            .map(|p| p.login.clone())
            .unwrap_or_else(|| {
                if self.own_name.is_empty() {
                    t("lobby.matchmaker.player")
                } else {
                    self.own_name.clone()
                }
            });
        let clan = self
            .profile
            .as_ref()
            .filter(|p| !p.clan_tag.is_empty())
            .map(|p| format!("[{}]", p.clan_tag));
        let flag_code = if !self.own_country.is_empty() {
            self.own_country.clone()
        } else {
            self.profile
                .as_ref()
                .map(|p| p.country.clone())
                .unwrap_or_default()
        };
        let placement_text = placement_label(placement).unwrap_or_else(|| {
            t(if self.profile_status == PlayerCardStatus::Loading {
                "lobby.playerCard.loadingPlacement"
            } else {
                "lobby.matchmaker.unplaced"
            })
        });
        let games_text = match &self.profile {
            Some(profile) => t_args(
                "lobby.playerCard.games",
                &[("count", &profile.games_played.to_string())],
            ),
            None => t("lobby.playerCard.ratingsLoading"),
        };
        let avatar_url = self
            .profile
            .as_ref()
            .filter(|p| !self.offline && !p.avatar_url.is_empty())
            .and_then(|p| secure_image_url(&p.avatar_url));
        let factions_disabled = self.search_locked();

        div()
            .id("matchmaker-player-card")
            .py(px(16.))
            .px(px(20.))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("lg"))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(24.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .min_w_0()
                    .child(division_badge(
                        "player-card-division-badge".into(),
                        placement,
                        48.0,
                        self.offline,
                        &placement_text,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .min_w_0()
                            // Clan tag, name and avatar; the name opens the
                            // player's own card, as the web card's does.
                            .child(
                                div()
                                    .id("matchmaker-player-name")
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .when_some(clan, |el, tag| {
                                        el.child(
                                            div()
                                                .text_size(px(14.))
                                                .text_color(colors.muted)
                                                .child(tag),
                                        )
                                    })
                                    .child(self.profile_name(display_name, cx))
                                    .when_some(avatar_url, |el, url| {
                                        el.child(
                                            crate::http::pictures::img(url)
                                                .w(px(40.))
                                                .h(px(20.))
                                                .object_fit(ObjectFit::Contain),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(12.))
                                    .min_h(px(18.))
                                    .text_size(px(12.))
                                    .text_color(colors.muted)
                                    .when_some(crate::flags::flag(&flag_code), |el, flag| {
                                        el.child(
                                            crate::flags::labelled(
                                                "matchmaker-player-flag",
                                                &flag_code,
                                                flag,
                                                true,
                                            )
                                            .size(px(16.)),
                                        )
                                    })
                                    .child(placement_text)
                                    .child(games_text),
                            )
                            .when(self.profile_status == PlayerCardStatus::Failed, |el| {
                                el.child(div().text_size(px(11.)).text_color(colors.warn).child(t(
                                    if self.profile.is_some() {
                                        "lobby.playerCard.refreshFailed"
                                    } else {
                                        "lobby.playerCard.unavailable"
                                    },
                                )))
                            })
                            .when(
                                self.profile
                                    .as_ref()
                                    .is_some_and(|p| !p.warnings.is_empty()),
                                |el| {
                                    el.child(
                                        div().text_size(px(11.)).text_color(colors.warn).child(
                                            crate::i18n::label(
                                                "lobby.matchmaker.detailsUnavailable",
                                            ),
                                        ),
                                    )
                                },
                            ),
                    ),
            )
            .child(self.render_faction_picker(factions_disabled, cx))
    }

    fn render_faction_picker(&self, disabled: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        div()
            .id("matchmaker-factions")
            .role(Role::Group)
            .aria_label(crate::i18n::label("lobby.matchmaker.factions.aria"))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .children(MATCHMAKER_FACTIONS.iter().map(|&faction| {
                let active = self
                    .selected_factions
                    .iter()
                    .any(|item| item.eq_ignore_ascii_case(faction));
                let id = faction_id_from_name(faction).unwrap_or(1);
                let label = faction_label(id);
                let accent = colors.color(faction_color_token(id));
                let aria = t_args(
                    if active {
                        "lobby.matchmaker.queuingAs"
                    } else {
                        "lobby.matchmaker.alsoQueueAs"
                    },
                    &[("faction", &label)],
                );
                div()
                    .id(("faction-chip", usize::from(id)))
                    .role(Role::Button)
                    .aria_label(aria)
                    .min_w(px(112.))
                    .h(px(44.))
                    .pl(px(if active { 11. } else { 12. }))
                    .pr(px(if active { 13. } else { 14. }))
                    .rounded(colors.radius("md"))
                    .map(|chip| {
                        if active {
                            chip.border_2()
                        } else {
                            chip.border_1()
                        }
                    })
                    .border_color(if active { accent } else { colors.border })
                    .bg(if active {
                        colors.surface_raised.blend(accent.opacity(0.12))
                    } else {
                        colors.surface_raised
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(9.))
                    .text_size(px(13.))
                    .font_weight(FontWeight(550.))
                    .text_color(if active { colors.text } else { colors.muted })
                    .when(!disabled, |el| {
                        el.cursor_pointer()
                            .hover(|s| s.border_color(accent).text_color(colors.text))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.request_faction_toggle(faction, window, cx);
                            }))
                    })
                    .when(disabled, |el| el.opacity(0.55))
                    .children(super::galactic_war::faction_emblem_svg(id).map(|svg| {
                        Icon::default()
                            .data(svg)
                            .size(px(22.))
                            // An unselected emblem is `opacity: 0.4` and
                            // `saturate(0.25)` on the web.
                            .text_color(if active {
                                accent
                            } else {
                                hsla(accent.h, accent.s * 0.25, accent.l, 0.4)
                            })
                    }))
                    .child(label)
            }))
    }

    /// How many queue cards of at least 196 px fit beside each other.
    fn queue_columns(&self, section: f32) -> u16 {
        let fits = ((section - 42. + 16.) / 212.).floor().max(1.) as usize;
        fits.min(self.queues.len().max(1)) as u16
    }

    fn render_queues_section(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let columns = self.queue_columns(width);
        let narrow = queue_card_width(width, columns, self.queues.len()) <= 300.;
        let colors = tokens(cx).clone();
        let party_size = self.party.members.len() as i32;
        let party_needs_leader = self.party_needs_leader();
        let preparing = self.is_preparing();
        let is_searching = self.is_searching();
        let search_locked = self.search_locked();

        let selected_queues: Vec<&MatchmakerQueue> = self
            .queues
            .iter()
            .filter(|q| !self.unselected_queues.contains(&q.queue_name))
            .collect();
        let compatible_queues: Vec<String> = selected_queues
            .iter()
            .filter(|q| party_size <= q.team_size)
            .map(|q| q.queue_name.clone())
            .collect();
        let busy_members = members_in_game(
            &self.games,
            &self.party,
            &self.party_profiles,
            self.own_id,
            &self.own_name,
            &self.join,
        );
        let can_search = !party_needs_leader
            && !compatible_queues.is_empty()
            && !search_locked
            && busy_members.is_empty();

        let active_mm_games: Vec<&Game> = self
            .games
            .live
            .iter()
            .map(std::sync::Arc::as_ref)
            .filter(|game| game.game_type.eq_ignore_ascii_case("matchmaker"))
            .collect();

        let summary_text = match &self.matchmaking {
            MatchmakingState::Idle => {
                if compatible_queues.is_empty() {
                    t("lobby.matchmaker.hint.selectOne")
                } else {
                    t_count(
                        "lobby.matchmaker.summary.selected",
                        compatible_queues.len() as i64,
                    )
                }
            }
            MatchmakingState::Preparing { .. } => t("lobby.matchmaker.summary.preparing"),
            MatchmakingState::Searching { queue_names } => t_count(
                "lobby.matchmaker.summary.searching",
                queue_names.len() as i64,
            ),
            MatchmakingState::MatchFound { queue_name } => {
                t_args("lobby.matchmaker.summary.found", &[("queue", queue_name)])
            }
            MatchmakingState::Launching { .. } => t("lobby.matchmaker.summary.launching"),
            MatchmakingState::Cancelled { .. } => t("lobby.matchmaker.cancelled"),
        };

        let status_dot_color = match &self.matchmaking {
            MatchmakingState::Preparing { .. } | MatchmakingState::Searching { .. } => {
                colors.accent
            }
            MatchmakingState::MatchFound { .. } | MatchmakingState::Launching { .. } => colors.ok,
            MatchmakingState::Cancelled { .. } => colors.warn,
            MatchmakingState::Idle => colors.subtle,
        };

        let search_button_label = if is_searching {
            t("lobby.matchmaker.stopSearching")
        } else if search_locked {
            match self.matchmaking {
                MatchmakingState::MatchFound { .. } => t("lobby.matchmaker.state.found"),
                _ => t("lobby.matchmaker.state.launching"),
            }
        } else {
            t("lobby.matchmaker.startSearch")
        };

        let search_disabled = party_needs_leader || (!is_searching && !can_search);

        div()
            .id("matchmaker-queues-section")
            .p(px(20.))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("lg"))
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .justify_between()
                    .gap(colors.space(3))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(kicker(t("lobby.matchmaker.gameModes"), &colors))
                            .child(
                                div()
                                    .id("matchmaker-queues-heading")
                                    .role(Role::Heading)
                                    .aria_level(2)
                                    .mt(px(3.))
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(crate::i18n::label("lobby.matchmaker.selectQueues")),
                            ),
                    )
                    .child(
                        crate::controls::button("matchmaker-explain-open")
                            .h(px(32.))
                            .icon(crate::theme::icon("info").size(px(14.)))
                            .label(crate::i18n::label("lobby.matchmaker.explain.open"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_explainer(window, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .id("matchmaker-queue-grid")
                    .grid()
                    .grid_cols(columns)
                    .gap(px(16.))
                    .children(self.queues.iter().map(|queue| {
                        let active_games = active_mm_games
                            .iter()
                            .filter(|game| game.max_players == queue.team_size * 2)
                            .count();
                        let profile_ratings = self
                            .profile
                            .as_ref()
                            .map(|p| p.ratings.as_slice())
                            .unwrap_or(&[]);
                        let queue_rating = rating_for_queue(
                            profile_ratings,
                            &queue.queue_name,
                            &self.own_lobby_ratings,
                        );
                        let queue_placement = self.profile.as_ref().and_then(|p| {
                            placement_for_queue(&p.league_placements, &queue.queue_name)
                        });
                        let searching_this = matches!(
                            &self.matchmaking,
                            MatchmakingState::Searching { queue_names }
                                if queue_names.iter().any(|name| name == &queue.queue_name)
                        );
                        let failed_pops = searching_this
                            .then(|| self.failed_pops.get(&queue.queue_name).copied())
                            .flatten()
                            .unwrap_or(0);
                        let in_range = players_in_rating_range(
                            queue,
                            queue_rating.as_ref(),
                            usize::from(searching_this),
                            failed_pops,
                        );
                        let graph = queue_rating_graph(queue, queue_rating.as_ref(), failed_pops);
                        self.render_queue_card(
                            queue,
                            self.is_selected(queue),
                            party_needs_leader || search_locked || preparing,
                            party_size > queue.team_size,
                            state_for_queue(&self.matchmaking, &queue.queue_name),
                            active_games,
                            queue_rating.as_ref(),
                            in_range,
                            queue_placement,
                            graph.as_ref(),
                            narrow,
                            cx,
                        )
                    })),
            )
            .child(sticky::sticky_bottom(
                div()
                    .id("matchmaker-search-bar")
                    .role(Role::Status)
                    .occlude()
                    .w_full()
                    .bg(colors.surface)
                    .rounded_b(colors.radius("lg"))
                    .pt(px(16.))
                    .px(px(20.))
                    .pb(px(20.))
                    .border_t_1()
                    .border_color(colors.border)
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .flex_1()
                            .min_w(px(200.))
                            .child(
                                div()
                                    .size(px(8.))
                                    .flex_none()
                                    .rounded_full()
                                    .bg(status_dot_color),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(colors.muted)
                                            .child(summary_text),
                                    )
                                    .when(
                                        matches!(
                                            self.matchmaking,
                                            MatchmakingState::Searching { .. }
                                        ),
                                        |el| {
                                            el.child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(colors.muted)
                                                    .child(crate::i18n::label(
                                                        "lobby.matchmaker.hint.editable",
                                                    )),
                                            )
                                        },
                                    )
                                    .when(preparing, |el| {
                                        el.child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(colors.muted)
                                                .child(crate::i18n::label(
                                                    "lobby.matchmaker.hint.preparing",
                                                )),
                                        )
                                    })
                                    .when(!is_searching && !busy_members.is_empty(), |el| {
                                        let joined = busy_members.join(", ");
                                        el.child(
                                            div().text_size(px(12.)).text_color(colors.warn).child(
                                                t_args(
                                                    "lobby.matchmaker.hint.inGame",
                                                    &[("names", &joined)],
                                                ),
                                            ),
                                        )
                                    })
                                    .when(self.party.members.len() > 1, |el| {
                                        let count = self.party.members.len().to_string();
                                        let size_label = format!("{count} vs {count}");
                                        el.child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(colors.muted)
                                                .child(t_args(
                                                    "lobby.matchmaker.partyFloor",
                                                    &[("count", &count), ("size", &size_label)],
                                                )),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        crate::controls::button("matchmaker-search-button")
                            .primary()
                            .h(px(40.))
                            .px(px(20.))
                            .text_size(px(14.))
                            .label(search_button_label)
                            .disabled(search_disabled)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_search(&compatible_queues, cx);
                            })),
                    ),
            ))
    }

    #[allow(clippy::too_many_arguments)]
    fn render_queue_card(
        &self,
        queue: &MatchmakerQueue,
        selected: bool,
        disabled: bool,
        incompatible: bool,
        status: QueueDisplayState,
        active_games: usize,
        rating: Option<&PlayerRatingSummary>,
        in_range: Option<usize>,
        placement: Option<&PlayerLeaguePlacement>,
        graph: Option<&QueueRatingGraph>,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let title = queue_title(queue);
        let toggle_disabled = disabled || (incompatible && !selected);
        // The web card's `data-status` and `is-selected` rules: a status
        // colour while searching, the accent while only selected.
        let tone = match status {
            QueueDisplayState::Searching
            | QueueDisplayState::Found
            | QueueDisplayState::Launching => Some(colors.ok),
            QueueDisplayState::Cancelled => Some(colors.warn),
            QueueDisplayState::Idle if selected => Some(colors.accent),
            QueueDisplayState::Idle => None,
        };
        let status_badge = match status {
            QueueDisplayState::Searching => {
                Some((t("lobby.matchmaker.state.searching"), colors.ok))
            }
            QueueDisplayState::Found => Some((t("lobby.matchmaker.state.found"), colors.ok)),
            QueueDisplayState::Launching => {
                Some((t("lobby.matchmaker.state.launching"), colors.ok))
            }
            QueueDisplayState::Cancelled => {
                Some((t("lobby.matchmaker.state.cancelled"), colors.warn))
            }
            QueueDisplayState::Idle => None,
        };
        let rating_text = rating
            .map(|r| crate::views::leaderboard::format::number(i64::from(r.rating)))
            .unwrap_or_else(|| t("common.notAvailable"));
        let rating_hint = t(if rating.is_some() {
            "lobby.matchmaker.yourRating"
        } else {
            "lobby.matchmaker.unratedHint"
        });
        let placement_text =
            placement_label(placement).unwrap_or_else(|| t("lobby.matchmaker.unplaced"));
        let toggle_aria = t_args(
            if selected {
                "lobby.matchmaker.queueInSearch"
            } else {
                "lobby.matchmaker.queueAddToSearch"
            },
            &[("queue", &title)],
        );
        let queue_for_toggle = queue.clone();
        let queue_for_pool = queue.clone();
        let rating_value = rating.map(|r| r.rating);
        let fact = |icon: &str, text: String| {
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .child(crate::theme::icon(icon).size(px(16.)).flex_none())
                .child(text)
        };

        div()
            .id(SharedString::from(format!(
                "queue-card-{}",
                queue.queue_name
            )))
            .relative()
            // Shown while the pointer is anywhere on the card, as on the web:
            // the count it breaks down is too small a thing to aim at.
            .on_hover(cx.listener({
                let queue = queue.queue_name.clone();
                move |this, hovered: &bool, _, cx| {
                    if *hovered {
                        let top = this.card_tops.borrow().get(&queue).copied();
                        let above = top.is_none_or(breakdown::fits_above);
                        this.breakdown = Some((queue.clone(), above));
                    } else if this
                        .breakdown
                        .as_ref()
                        .is_some_and(|(open, _)| *open == queue)
                    {
                        this.breakdown = None;
                    }
                    cx.notify();
                }
            }))
            .child(
                canvas(
                    {
                        let tops = self.card_tops.clone();
                        let queue = queue.queue_name.clone();
                        move |bounds, _, _| {
                            tops.borrow_mut().insert(queue, bounds.top());
                        }
                    },
                    |_, _, _, _| (),
                )
                .absolute()
                .size_full(),
            )
            .children(
                self.breakdown
                    .as_ref()
                    .filter(|(open, _)| *open == queue.queue_name)
                    .zip(graph)
                    .map(|((_, above), graph)| breakdown::popover(graph, *above, cx)),
            )
            .min_w_0()
            .when(self.queues.len() < 4, |card| card.max_w(px(420.)))
            .bg(match tone {
                Some(tone) => colors.surface_raised.blend(tone.opacity(0.06)),
                None => colors.surface_raised,
            })
            .border_color(tone.unwrap_or(colors.border))
            .map(|card| {
                if tone.is_some() {
                    card.border_2()
                } else {
                    card.border_1()
                }
            })
            .rounded(colors.radius("lg"))
            .when(disabled || incompatible, |el| el.opacity(0.64))
            .child(
                div()
                    .id(SharedString::from(format!(
                        "queue-toggle-{}",
                        queue.queue_name
                    )))
                    .role(Role::Button)
                    .aria_label(toggle_aria)
                    .when(incompatible && selected, |card| {
                        let hint =
                            t_args("lobby.matchmaker.queueDropTooLarge", &[("queue", &title)]);
                        card.aria_description(hint.clone())
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(hint.clone())
                                    .build(window, cx)
                            })
                    })
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    // The selected card's two-pixel border takes one pixel of
                    // padding, so its contents do not move.
                    .pt(px(if tone.is_some() { 17. } else { 18. }))
                    .px(px(if tone.is_some() { 15. } else { 16. }))
                    // A narrow card gives the map pool button a row of its own
                    // under the facts, 32 px and the gap over it.
                    .pb(px(
                        14. - if tone.is_some() { 1. } else { 0. } + if narrow { 42. } else { 0. }
                    ))
                    .when(!toggle_disabled, |el| {
                        el.cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_queue(&queue_for_toggle, cx);
                            }))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .size(px(20.))
                                    .flex_none()
                                    .rounded(colors.radius("sm"))
                                    .border_1()
                                    .border_color(if selected {
                                        colors.accent
                                    } else {
                                        colors.border_strong
                                    })
                                    .when(selected, |check| check.bg(colors.accent))
                                    .text_color(colors.accent_contrast)
                                    .text_size(px(13.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(if selected { "\u{2713}" } else { "" }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(15.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(title),
                                    )
                                    .when_some(status_badge, |el, (label, color)| {
                                        el.child(
                                            div()
                                                .text_size(px(11.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(color)
                                                .child(label),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .flex()
                                    .flex_col()
                                    .items_end()
                                    .child(
                                        div()
                                            .text_size(px(20.))
                                            .line_height(px(23.))
                                            .font_weight(FontWeight(650.))
                                            .child(rating_text),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .line_height(px(14.))
                                            .text_color(colors.subtle)
                                            .child(rating_hint),
                                    )
                                    .child(
                                        div().mt(px(4.)).child(division_badge(
                                            SharedString::from(format!(
                                                "queue-badge-{}",
                                                queue.queue_name
                                            ))
                                            .into(),
                                            placement,
                                            40.0,
                                            self.offline,
                                            &placement_text,
                                        )),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.))
                            .when(!narrow, |facts| facts.pr(px(108.)))
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .child(
                                        crate::theme::icon("hourglass").size(px(16.)).flex_none(),
                                    )
                                    .child(ClockLabel::Pop(PopTime::from_queue(queue))),
                            )
                            .child(fact(
                                "users",
                                t_count(
                                    "lobby.matchmaker.queuedCount",
                                    i64::from(queue.num_players.max(0)),
                                ),
                            ))
                            .child(fact(
                                "play",
                                t_count("lobby.matchmaker.activeCount", active_games as i64),
                            ))
                            // 1v1 only: a team queue balances whole teams, and no
                            // rating range says who ends up in one (#871). Its row
                            // height is reserved even before ratings load.
                            .when(queue.team_size == 1, |facts| {
                                facts.child(
                                    fact(
                                        "check",
                                        t_args(
                                            "lobby.matchmaker.inRange",
                                            &[("count", &in_range.unwrap_or(0).to_string())],
                                        ),
                                    )
                                    .map(|el| match in_range {
                                        Some(_) => el
                                            .id("queue-in-range")
                                            .tooltip(|window, cx| {
                                                gpui_kit::component::tooltip::Tooltip::new(t(
                                                    "lobby.matchmaker.inRangeHint",
                                                ))
                                                .build(window, cx)
                                            })
                                            .into_any_element(),
                                        None => el.opacity(0.).into_any_element(),
                                    }),
                                )
                            })
                            .when(incompatible, |el| {
                                el.child(
                                    div().text_size(px(12.)).text_color(colors.muted).child(
                                        crate::i18n::label("lobby.matchmaker.partyTooLarge"),
                                    ),
                                )
                            }),
                    ),
            )
            .child(
                div().absolute().right(px(16.)).bottom(px(14.)).child(
                    crate::controls::button(SharedString::from(format!(
                        "queue-map-pool-{}",
                        queue.queue_name
                    )))
                    .h(px(32.))
                    .px(px(10.))
                    .text_size(px(12.))
                    .icon(crate::theme::icon("maps").size(px(15.)))
                    .label(crate::i18n::label("lobby.matchmaker.mapPool"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_map_pool(&queue_for_pool, rating_value, window, cx);
                    })),
                ),
            )
    }
}

impl Render for MatchmakerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        if self.queues.is_empty() {
            return div()
                .id("matchmaker-empty")
                .flex_1()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(colors.space(2))
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(crate::i18n::label("lobby.matchmaker.loading")),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(crate::i18n::label("lobby.matchmaker.loadingHint")),
                )
                .into_any_element();
        }

        let viewport_w = f32::from(window.viewport_size().width);
        let stacked = viewport_w <= 1100.0;
        let max_chat = ((viewport_w - crate::shell::rail_width(window, cx)) * 0.34).max(260.0);
        let chat_width = self
            .drag_chat_width
            .map(|w| w as f32)
            .unwrap_or_else(|| party_chat_width(self.chat_width_stored))
            .min(
                if self.chat_width_stored > 0 || self.drag_chat_width.is_some() {
                    (viewport_w * 0.44).max(260.0)
                } else {
                    max_chat
                },
            );

        // The page's padding, the 12 px either side of the 5 px divider and the
        // scrollbar's gutter come off what the queue cards share.
        let main_width = viewport_w
            - crate::shell::rail_width(window, cx)
            - f32::from(crate::theme::page_padding(cx)) * 2.
            - if stacked { 0. } else { chat_width + 29. }
            - GUTTER;
        let player_card = self.render_player_card(cx);
        let party_strip = self.render_party_strip(cx);
        let queues_section = self.render_queues_section(main_width, cx);
        let recent_games = self.render_recent_games(cx);
        let chat_panel = self.render_party_chat(chat_width, stacked, cx);

        if stacked {
            return div()
                .id("matchmaker-layout-stacked")
                .flex_1()
                .min_h_0()
                .min_w_0()
                .overflow_y_scrollbar()
                .flex()
                .flex_col()
                .gap(colors.space(3))
                .child(player_card)
                .child(party_strip)
                .child(queues_section)
                .child(recent_games)
                .child(chat_panel)
                .into_any_element();
        }

        let main_column = div()
            .id("matchmaker-main")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scrollbar()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .pr(px(GUTTER))
            .child(player_card)
            .child(party_strip)
            .child(queues_section)
            .child(recent_games);

        let divider = super::split_handle(
            "matchmaker-chat-divider",
            "lobby.matchmaker.resizeChat",
            chat_width,
            cx,
        )
        .w(px(5.))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                if event.click_count >= 2 {
                    this.drag_origin = None;
                    this.drag_chat_width = None;
                    this.save_chat_width(0, cx);
                    cx.notify();
                    return;
                }
                this.drag_origin = Some((f32::from(event.position.x), chat_width));
            }),
        )
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
            let key = event.keystroke.key.as_str();
            let width = if key == "home" {
                0
            } else if let Some(delta) = super::split_nudge(key) {
                with_party_chat_resized(chat_width, delta).min((viewport_w * 0.44).max(260.) as u32)
            } else {
                return;
            };
            this.drag_origin = None;
            this.drag_chat_width = None;
            this.save_chat_width(width, cx);
            cx.stop_propagation();
            cx.notify();
        }));

        div()
            .id("matchmaker-layout")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .gap(px(12.))
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                let Some((origin_x, origin_width)) = this.drag_origin else {
                    return;
                };
                if event.pressed_button != Some(MouseButton::Left) {
                    if let Some(width) = this.drag_chat_width.take() {
                        this.save_chat_width(width, cx);
                    }
                    this.drag_origin = None;
                    cx.notify();
                    return;
                }
                let delta = f32::from(event.position.x) - origin_x;
                this.drag_chat_width = Some(
                    with_party_chat_resized(origin_width, delta)
                        .min((viewport_w * 0.44).max(260.) as u32),
                );
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.drag_origin = None;
                    if let Some(width) = this.drag_chat_width.take() {
                        this.save_chat_width(width, cx);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.drag_origin = None;
                    if let Some(width) = this.drag_chat_width.take() {
                        this.save_chat_width(width, cx);
                        cx.notify();
                    }
                }),
            )
            .child(main_column)
            .child(divider)
            .child(chat_panel)
            .into_any_element()
    }
}

/// What the web's `scrollbar-gutter: stable` keeps free for the scrollbar.
const GUTTER: f32 = 11.;

/// How wide one queue card comes out, `grid-template-columns:
/// repeat(auto-fit, minmax(196px, 1fr))` with a 16 px gap inside a section 21 px
/// in from either edge.
fn queue_card_width(section: f32, columns: u16, queues: usize) -> f32 {
    let columns = f32::from(columns);
    let width = (section - 42. - 16. * (columns - 1.)) / columns;
    if queues < 4 {
        width.min(420.)
    } else {
        width
    }
}

/// A section's small uppercase label over its heading (`.matchmaker-kicker`).
pub(super) fn kicker(text: String, colors: &crate::theme::Tokens) -> Div {
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.subtle)
        .mt(px(3.))
        .line_height(px(17.))
        .child(text.to_uppercase())
}
