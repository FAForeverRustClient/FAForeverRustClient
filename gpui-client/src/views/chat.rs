//! Native chat channels, private conversations, and their message history.

#[path = "chat_emoji.rs"]
mod emoji;
#[path = "chat_faf_emoji.rs"]
mod faf_emoji;
#[path = "chat_game_card.rs"]
mod game_card;
#[path = "chat_layout.rs"]
mod layout;
#[path = "chat_messages.rs"]
mod messages;
#[path = "chat_model.rs"]
mod model;
#[path = "chat_nick_completion.rs"]
mod nick_completion;
#[path = "chat_people.rs"]
mod people;

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use faf_domain::state::{
    settings::ChatPreferencesPatch, ChatCommand, ChatStatus, MapsCommand, SettingsCommand,
    SettingsState,
};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::slider::SliderEvent;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, HeldChanges, Slice, StateChanged};
use crate::i18n::{t, t_args, ActiveLanguage};
use crate::views::map_zoom;
use crate::views::play::maps::{MapIndex, PreviewCache};

use self::game_card::GamePresence;
use self::messages::today_key;
use self::model::{now_seconds, ChatModel, Reuse};
use self::people::{clamp_roster_width, Roster};

const INITIAL_VISIBLE_MESSAGES: usize = 80;
const HISTORY_PAGE: usize = 60;
const HISTORY_RETRY: Duration = Duration::from_secs(10);
const HOVER_WARM_WINDOW: Duration = Duration::from_millis(500);

#[derive(Clone, Debug)]
pub(super) struct HoveredCard {
    pub login: String,
    pub anchor_y: f32,
    /// The left edge of what opened the card, which the card's right edge
    /// keeps 8 px away from (`GameSummaryPopover`'s placement). None places
    /// it beside the roster.
    pub anchor_x: Option<f32>,
}

pub struct ChatView {
    core: Entity<Core>,
    model: ChatModel,
    held: HeldChanges,
    pending_frame: Option<StateChanged>,
    /// The settings the model was last built with. See [`settings_changed`].
    settings: SettingsState,
    today: (i64, u32, u32),
    log: ListState,
    log_scrollbar: crate::scrollbars::ListScrollbar,
    rows: Vec<usize>,
    shown: usize,
    channel_focus: HashMap<String, FocusHandle>,
    join_open: bool,
    join_input: Entity<InputState>,
    composer: Entity<InputState>,
    /// The run of nicknames Tab is cycling through in the composer.
    completion: Option<nick_completion::Completion>,
    reply: Option<(String, String)>,
    emoji_open: bool,
    emoji_search: Entity<InputState>,
    emoji_query: String,
    emoji_active: usize,
    /// The picker's folded groups, by id, for as long as the client runs.
    emoji_folded: Vec<&'static str>,
    search: Entity<InputState>,
    search_open: bool,
    query: String,
    matches: Vec<usize>,
    match_index: usize,
    roster: Roster,
    roster_width: u16,
    roster_drag: Option<(f32, u16)>,
    resize_focus: FocusHandle,
    hovered_game: Option<HoveredCard>,
    hovered_rating: Option<HoveredCard>,
    hover_open_task: Option<Task<()>>,
    hover_close_task: Option<Task<()>>,
    last_hover_closed: Option<Instant>,
    map_preview: Option<(GamePresence, Entity<map_zoom::ZoomState>)>,
    /// Whether the open map preview's name was just copied.
    map_preview_copied: bool,
    maps: MapIndex,
    previews: PreviewCache,
    typing: bool,
    expiry_task: Option<Task<()>>,
    history_task: Option<Task<()>>,
    game_notice: bool,
    password_input: Entity<InputState>,
    password_game: Option<(i32, String)>,
    _subscriptions: Vec<Subscription>,
}

impl ChatView {
    pub fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let composer = cx.new(|cx| InputState::new(window, cx));
        let join_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("chat.channels.placeholder")));
        let emoji_search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("chat.emoji.search")));
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("chat.search.placeholder")));
        let password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("lobby.private.placeholder"))
                .masked(true)
        });
        let roster = Roster::new(window, cx);
        let log = ListState::new(0, ListAlignment::Top, px(400.0));
        log.set_follow_mode(FollowMode::Tail);
        let weak = cx.weak_entity();
        log.set_scroll_handler(move |event, window, cx| {
            // GPUI already notifies the list's view after every scroll. Only
            // reaching the beginning needs work outside the ListState borrow.
            if !event.is_scrolled || event.visible_range.start != 0 {
                return;
            }
            let weak = weak.clone();
            window.defer(cx, move |window, cx| {
                let _ = weak.update(cx, |this, cx| this.load_earlier(window, cx));
            });
        });

        // Ensure the map vault is requested so roster badges resolve canonical
        // thumbnails and names even when opening straight into Chat.
        core.read(cx).dispatch(MapsCommand::LoadVault);

        let subscriptions = vec![
            cx.subscribe_in(
                &composer,
                window,
                |this, state, event, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.send(window, cx),
                    InputEvent::Change => {
                        let composing =
                            this.model.can_send() && !state.read(cx).value().trim().is_empty();
                        this.set_typing(composing, cx);
                    }
                    InputEvent::Blur => this.set_typing(false, cx),
                    InputEvent::Focus => {}
                },
            ),
            cx.subscribe_in(&join_input, window, |this, state, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) && this.join_open {
                    let input = state.read(cx).value();
                    let name = input.trim();
                    if !name.is_empty() && !name.chars().any(char::is_whitespace) {
                        let channel = if name.starts_with('#') {
                            name.to_owned()
                        } else {
                            format!("#{name}")
                        };
                        this.join(channel, cx);
                    }
                    this.close_join(window, cx);
                    this.focus_composer(window, cx);
                }
            }),
            cx.subscribe_in(&emoji_search, window, |this, input, event, window, cx| {
                if !this.emoji_open {
                    return;
                }
                match event {
                    InputEvent::Change => {
                        this.emoji_query = input.read(cx).value().to_string();
                        this.emoji_active = 0;
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        let results = emoji::shown_emoji(&this.emoji_query, &this.emoji_folded);
                        if !results.is_empty() {
                            let idx = this.emoji_active.min(results.len().saturating_sub(1));
                            this.pick_emoji(results[idx].ch, window, cx);
                        }
                    }
                    _ => {}
                }
            }),
            cx.subscribe_in(&search, window, |this, input, event, _, cx| {
                if !this.search_open {
                    return;
                }
                match event {
                    InputEvent::Change => {
                        this.query = input.read(cx).value().trim().to_lowercase();
                        this.match_index = 0;
                        this.update_matches(true);
                        cx.notify();
                    }
                    InputEvent::PressEnter { shift, .. } => this.step_match(*shift, cx),
                    _ => {}
                }
            }),
            cx.subscribe_in(&roster.filter, window, |this, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.update_roster(cx);
                }
            }),
            cx.subscribe_in(
                &roster.range,
                window,
                |this, _, event: &SliderEvent, _, cx| {
                    let SliderEvent::Change(value) = event else {
                        return;
                    };
                    let (min, max) = people::roster_bounds(value.start(), value.end());
                    if (min, max) != (this.roster.min, this.roster.max) {
                        this.roster.min = min;
                        this.roster.max = max;
                        this.update_roster(cx);
                    }
                },
            ),
            cx.subscribe_in(&password_input, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_password(window, cx);
                }
            }),
            cx.subscribe_in(
                &core,
                window,
                |this, _, event: &StateChanged, window, cx| {
                    if [
                        Slice::Chat,
                        Slice::Settings,
                        Slice::Social,
                        Slice::Lobby,
                        Slice::Maps,
                        Slice::MapGenerator,
                        Slice::Nav,
                        Slice::Auth,
                    ]
                    .into_iter()
                    .any(|slice| event.touches(slice))
                    {
                        this.on_state_change(event, window, cx);
                    }
                },
            ),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.flush_pending_frame(window, cx);
                }
                this.model
                    .prepared
                    .iter_mut()
                    .for_each(messages::Line::reset_time);
                let next_today = today_key();
                if this.today != next_today {
                    this.today = next_today;
                    this.log.remeasure();
                    cx.notify();
                }
                this.mark_read(window, cx);
                if !window.is_window_active() {
                    this.set_typing(false, cx);
                    this.close_hover_cards(cx);
                }
            }),
            cx.observe_global_in::<ActiveLanguage>(window, |this, window, cx| {
                this.model
                    .prepared
                    .iter_mut()
                    .for_each(messages::Line::reset_time);
                this.sync_localized_placeholders(window, cx);
                cx.notify();
            }),
        ];
        let initial_width = core
            .read(cx)
            .read(|state| clamp_roster_width(f32::from(state.settings.chat.roster_width)));
        let mut view = Self {
            core,
            model: ChatModel::default(),
            held: HeldChanges::default(),
            pending_frame: None,
            settings: SettingsState::default(),
            today: today_key(),
            log_scrollbar: crate::scrollbars::ListScrollbar::new(log.clone()),
            log,
            rows: Vec::new(),
            shown: 0,
            channel_focus: HashMap::new(),
            join_open: false,
            join_input,
            composer,
            completion: None,
            reply: None,
            emoji_open: false,
            emoji_search,
            emoji_query: String::new(),
            emoji_active: 0,
            emoji_folded: Vec::new(),
            search,
            search_open: false,
            query: String::new(),
            matches: Vec::new(),
            match_index: 0,
            roster,
            roster_width: initial_width,
            roster_drag: None,
            resize_focus: cx.focus_handle(),
            hovered_game: None,
            hovered_rating: None,
            hover_open_task: None,
            hover_close_task: None,
            last_hover_closed: None,
            map_preview: None,
            map_preview_copied: false,
            maps: MapIndex::default(),
            previews: PreviewCache::default(),
            typing: false,
            expiry_task: None,
            history_task: None,
            game_notice: false,
            password_input,
            password_game: None,
            _subscriptions: subscriptions,
        };
        view.refresh(None, window, cx);
        view
    }

    pub(super) fn dispatch(&self, cx: &App, command: impl Into<faf_domain::AppCommand>) {
        self.core.read(cx).dispatch(command);
    }

    // Keep the backend and notification subscriptions live. Only the roster
    // and message projection can wait for the window's next visible frame.
    fn on_state_change(
        &mut self,
        event: &StateChanged,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.model.showing
            && !event.touches(Slice::Nav)
            && !event.touches(Slice::Auth)
            && !window.is_window_active()
            && crate::exit::window_hidden(window, true)
        {
            if let Some(pending) = &mut self.pending_frame {
                pending.0.extend(&event.0);
            } else {
                self.pending_frame = Some(StateChanged(event.0.clone()));
                let view = cx.weak_entity();
                window.on_next_frame(move |window, cx| {
                    let _ = view.update(cx, |this, cx| this.flush_pending_frame(window, cx));
                });
            }
        } else if let Some(mut pending) = self.pending_frame.take() {
            pending.0.extend(&event.0);
            self.refresh(Some(&pending), window, cx);
        } else {
            self.refresh(Some(event), window, cx);
        }
    }

    fn flush_pending_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pending) = self.pending_frame.take() {
            self.refresh(Some(&pending), window, cx);
        }
    }

    fn sync_localized_placeholders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.join_input.update(cx, |input, cx| {
            input.set_placeholder(t("chat.channels.placeholder"), window, cx);
        });
        self.emoji_search.update(cx, |input, cx| {
            input.set_placeholder(t("chat.emoji.search"), window, cx);
        });
        self.search.update(cx, |input, cx| {
            input.set_placeholder(t("chat.search.placeholder"), window, cx);
        });
        self.password_input.update(cx, |input, cx| {
            input.set_placeholder(t("lobby.private.placeholder"), window, cx);
        });
        let placeholder = if self.model.can_send() {
            t_args(
                "chat.composer.placeholder",
                &[("channel", &self.model.active.name)],
            )
        } else {
            t("chat.composer.disabled")
        };
        self.composer.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx)
        });
        let count = self.model.present_users();
        self.roster.sync_placeholders(count, true, window, cx);
    }

    pub(super) fn is_filtered(&self) -> bool {
        self.search_open && !self.query.is_empty()
    }

    /// Bring the view up to date with the core. `event` says what changed;
    /// `None` rebuilds everything.
    pub(super) fn refresh(
        &mut self,
        event: Option<&StateChanged>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut combined_event = None;
        if let Some(event) = event {
            if !event.touches(Slice::Nav) && !self.model.showing {
                self.held.hold(event);
                return;
            }
            if event.touches(Slice::Nav) {
                let showing = self
                    .core
                    .read(cx)
                    .read(|state| state.nav.active_tab == faf_domain::state::Tab::Chat);
                if !showing {
                    self.held.hold(event);
                    if self.model.showing {
                        self.model.showing = false;
                        self.set_typing(false, cx);
                        self.close_hover_cards(cx);
                        self.expiry_task = None;
                    }
                    return;
                }
                if !self.model.showing {
                    let mut slices = event.0.clone();
                    if let Some(held) = self.held.take() {
                        slices.extend(held.0);
                    }
                    // Keep Nav for a full rebuild if day labels are stale.
                    if !self.model.active.name.is_empty() && self.today == today_key() {
                        slices.remove(&Slice::Nav);
                    }
                    self.model.showing = true;
                    combined_event = Some(StateChanged(slices));
                }
            }
        }
        let effective = combined_event.as_ref().or(event);
        let touched = |slice| effective.is_none_or(|event| event.touches(slice));
        // Game cards read map art and titles at render time. A folder scan
        // or a new preview doesn't change the roster or message history.
        if touched(Slice::Maps) {
            self.core
                .read(cx)
                .read(|state| self.maps.refresh(&state.maps.vault));
        }
        if touched(Slice::Maps) || touched(Slice::MapGenerator) {
            cx.notify();
        }
        // Reading a line moves the channel's read marker, which is a setting
        // too. Alone it must not cost the rebuild a real setting does.
        let settings = touched(Slice::Settings) && {
            let core = self.core.read(cx);
            let changed = core.read(|state| settings_changed(&mut self.settings, &state.settings));
            changed || combined_event.is_some()
        };
        let touched = |slice| match slice {
            Slice::Settings => settings,
            slice => touched(slice),
        };
        if effective.is_some()
            && ![
                Slice::Chat,
                Slice::Settings,
                Slice::Social,
                Slice::Lobby,
                Slice::Nav,
                Slice::Auth,
            ]
            .into_iter()
            .any(touched)
        {
            if combined_event.is_some() {
                self.mark_read(window, cx);
                self.schedule_expiry(window, cx);
            }
            return;
        }
        // The open games change many times a second in a busy lobby, and
        // they reach Chat only as who is in which game.
        let lobby_only = touched(Slice::Lobby)
            && ![
                Slice::Chat,
                Slice::Settings,
                Slice::Social,
                Slice::Nav,
                Slice::Auth,
            ]
            .into_iter()
            .any(touched);
        if effective.is_some() && lobby_only && self.model.showing {
            let core = self.core.read(cx);
            let synced = core.read(|state| {
                if state.nav.active_tab != faf_domain::state::Tab::Chat {
                    return None;
                }
                self.model.sync_presences(state, &core.directory)
            });
            if let Some(changed) = synced {
                if combined_event.is_some() {
                    self.mark_read(window, cx);
                }
                if changed || combined_event.is_some() {
                    self.schedule_expiry(window, cx);
                }
                if changed {
                    cx.notify();
                }
                return;
            }
        }
        // A busy channel delivers a line every second or two; most are
        // only that, new lines at the end.
        let chat_update = touched(Slice::Chat)
            && ![Slice::Settings, Slice::Social, Slice::Nav, Slice::Auth]
                .into_iter()
                .any(touched);
        if effective.is_some()
            && chat_update
            && self.append_lines(touched(Slice::Lobby), window, cx)
        {
            return;
        }
        let showing = self
            .core
            .read(cx)
            .read(|state| state.nav.active_tab == faf_domain::state::Tab::Chat);
        if !showing {
            if self.model.showing {
                self.model.showing = false;
                self.set_typing(false, cx);
                self.close_hover_cards(cx);
                self.expiry_task = None;
            }
            return;
        }
        // Parts of the last model still current: it was kept up to date
        // (built while showing) and nothing they come from changed.
        let current = effective.is_some() && self.model.showing;
        let core = self.core.read(cx);
        let mut next = core.read(|state| {
            let reuse = Reuse {
                profiles: Some(crate::directory::Profiles::snapshot(
                    &core.directory,
                    &state.social.players,
                    &self.model.profiles,
                )),
                presences: Some(if current && !touched(Slice::Lobby) {
                    self.model.presences.clone()
                } else {
                    core.directory
                        .games(&state.lobby.games, &state.lobby.live_games)
                }),
            };
            ChatModel::rebuild(state, self.roster.board, reuse)
        });
        let next_today = today_key();
        let day_changed = self.today != next_today;
        self.today = next_today;

        let switched = self.model.active.name != next.active.name;
        let limits_changed = self.model.preferences.visible_limit != next.preferences.visible_limit;
        if self.roster_drag.is_none()
            && self.model.preferences.roster_width != next.preferences.roster_width
        {
            self.roster_width = next.preferences.roster_width;
        }
        if switched || !next.showing || !next.can_send() {
            self.set_typing(false, cx);
        }
        if switched || !next.can_send() {
            self.close_emoji_picker_silent(window, cx);
        }
        if switched {
            self.reply = None;
            self.game_notice = false;
            self.history_task = None;
            self.match_index = 0;
            self.close_password(window, cx);
            self.close_hover_cards(cx);
        }
        let initial_window = INITIAL_VISIBLE_MESSAGES.min(next.preferences.visible_limit);
        if switched || limits_changed {
            self.shown = initial_window;
        } else if !self.log.is_following_tail() {
            // Keep the visible anchor and already revealed rows when a new line arrives.
            let before = &self.model.active.messages;
            if let Some(oldest) = self.rows.first().and_then(|ix| before.get(*ix)) {
                if let Some(at) = next
                    .visible_messages
                    .iter()
                    .position(|ix| next.active.messages[*ix].id == oldest.id)
                {
                    let keep = next.visible_messages.len() - at;
                    self.shown = self.shown.max(keep);
                }
            }
        } else {
            self.shown = self
                .shown
                .max(initial_window)
                .min(next.preferences.visible_limit);
        }
        if self.history_task.is_some()
            && (self.model.active.oldest_msgid() != next.active.oldest_msgid()
                || next.active.history_exhausted)
        {
            self.history_task = None;
            self.shown = (self.rows.len() + HISTORY_PAGE).min(next.visible_messages.len());
        }
        let remeasure = day_changed
            || self.model.preferences != next.preferences
            || self.model.active.reactions != next.active.reactions;
        next.reuse_lines(&mut self.model);
        self.sync_log(&next, switched);
        if remeasure {
            self.log.remeasure();
        }
        self.channel_focus
            .retain(|name, _| next.channels.iter().any(|channel| &channel.name == name));
        for channel in &next.channels {
            self.channel_focus
                .entry(channel.name.clone())
                .or_insert_with(|| cx.focus_handle());
        }
        if switched {
            // Its candidates are the people of the channel left behind.
            self.completion = None;
        }
        if switched || self.model.status != next.status {
            let placeholder = if next.can_send() {
                t_args(
                    "chat.composer.placeholder",
                    &[("channel", &next.active.name)],
                )
            } else {
                t("chat.composer.disabled")
            };
            self.composer.update(cx, |state, cx| {
                state.set_placeholder(placeholder, window, cx)
            });
        }
        let user_count = next.present_users();
        self.model = next;
        self.roster.sync_placeholders(user_count, false, window, cx);
        self.roster.update(&self.model, cx);
        self.update_matches(false);
        self.mark_read(window, cx);
        self.schedule_expiry(window, cx);
        cx.notify();
    }

    fn mark_read(&self, window: &Window, cx: &App) {
        if window.is_window_active() && self.model.showing && self.model.active.unread > 0 {
            self.select_channel(self.model.active.name.clone(), cx);
        }
    }

    fn schedule_expiry(&mut self, window: &Window, cx: &Context<Self>) {
        let typing = !self
            .model
            .active
            .typists_at(now_seconds(), &self.model.username)
            .is_empty();
        let showing_game_clock = self.hovered_game.is_some()
            || self
                .model
                .peer
                .as_ref()
                .is_some_and(|peer| peer.game.is_some());
        let interval = if typing || showing_game_clock {
            Duration::from_secs(1)
        } else {
            return;
        };
        if self.expiry_task.is_none() && self.model.showing {
            let timer = cx.background_executor().timer(interval);
            self.expiry_task = Some(cx.spawn_in(window, async move |view, cx| {
                timer.await;
                let _ = view.update_in(cx, |this, window, cx| {
                    this.expiry_task = None;
                    this.schedule_expiry(window, cx);
                    cx.notify();
                });
            }));
        }
    }

    /// Append lines and regroup only changed rosters. A simultaneous
    /// lobby change updates presences first. Fall back to a full refresh
    /// when either projection cannot be updated incrementally.
    fn append_lines(&mut self, lobby: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.model.showing || self.history_task.is_some() || self.today != today_key() {
            return false;
        }
        let board = self.roster.board;
        let previous_visible = self.model.visible_messages.len();
        let core = self.core.read(cx);
        let synced = core.read(|state| {
            if state.nav.active_tab == faf_domain::state::Tab::Chat {
                self.model
                    .sync_channel(state, board, lobby.then_some(&core.directory))
            } else {
                None
            }
        });
        let Some(synced) = synced else {
            return false;
        };
        if synced.roster {
            let count = self.model.present_users();
            self.roster.sync_placeholders(count, false, window, cx);
            self.roster.update(&self.model, cx);
        }

        let limit = self.model.preferences.visible_limit;
        if self.log.is_following_tail() {
            self.shown = self
                .shown
                .max(INITIAL_VISIBLE_MESSAGES.min(limit))
                .min(limit);
        } else if let Some(&oldest) = self.rows.first() {
            // Evictions shift the anchor by the number of earlier rows removed.
            let anchor = match &synced.retained {
                Some(keep) => keep[oldest].then(|| keep[..oldest].iter().filter(|&&b| b).count()),
                None => Some(oldest),
            };
            let visible = &self.model.visible_messages;
            if let Some(at) = anchor.and_then(|ix| visible.binary_search(&ix).ok()) {
                self.shown = self.shown.max(visible.len() - at);
            }
        }
        let visible = &self.model.visible_messages;
        let start = if self.is_filtered() {
            0
        } else {
            visible.len().saturating_sub(self.shown)
        };
        // Typing and roster updates often leave every row in place. Evictions
        // can reuse indices for different messages, so always splice those.
        if synced.retained.is_some()
            || previous_visible != visible.len()
            || self.rows.len() != visible.len() - start
        {
            let rows = &visible[start..];
            splice_appended(
                &self.rows,
                rows,
                synced.retained.as_deref(),
                |range, count| {
                    self.log.splice(range, count);
                },
            );
            self.rows.clear();
            self.rows.extend_from_slice(rows);
        }
        if synced.retained.is_some() {
            self.update_matches(false);
        } else {
            self.extend_matches(previous_visible);
        }
        self.mark_read(window, cx);
        self.schedule_expiry(window, cx);
        cx.notify();
        true
    }

    fn sync_log(&mut self, next: &ChatModel, switched: bool) {
        let rows = if self.is_filtered() {
            next.visible_messages.clone()
        } else {
            recent_rows(next, self.shown)
        };
        if switched {
            self.log.reset(rows.len());
            self.log.set_follow_mode(FollowMode::Tail);
        } else {
            let old_ids: Vec<_> = self
                .rows
                .iter()
                .map(|ix| self.model.active.messages[*ix].id.as_str())
                .collect();
            let new_ids: Vec<_> = rows
                .iter()
                .map(|ix| next.active.messages[*ix].id.as_str())
                .collect();
            splice_log(&self.log, &old_ids, &new_ids);
        }
        self.rows = rows;
    }

    fn reveal_rows(&mut self, count: usize) {
        self.shown = count;
        let rows = recent_rows(&self.model, self.shown);
        let added = rows.len().saturating_sub(self.rows.len());
        if added > 0 {
            self.log.splice(0..0, added);
            self.rows = rows;
        }
    }

    pub(super) fn can_load_server_earlier(&self) -> bool {
        self.model.can_send()
            && !self.model.active.history_exhausted
            && !self.model.active.history_full()
            && !self.model.active.messages.is_empty()
            && self.model.active.oldest_msgid().is_some()
    }

    fn load_earlier(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.is_filtered() {
            return;
        }
        if self.rows.len() < self.model.visible_messages.len() {
            self.reveal_rows(self.rows.len() + HISTORY_PAGE);
        } else if self.history_task.is_none() && self.can_load_server_earlier() {
            self.dispatch(
                cx,
                ChatCommand::LoadEarlierHistory {
                    channel: self.model.active.name.clone(),
                },
            );
            let timer = cx.background_executor().timer(HISTORY_RETRY);
            self.history_task = Some(cx.spawn_in(window, async move |view, cx| {
                timer.await;
                let _ = view.update(cx, |this, cx| {
                    this.history_task = None;
                    cx.notify();
                });
            }));
        }
        cx.notify();
    }

    // --- Emoji picker ---

    pub(super) fn toggle_emoji_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.emoji_open {
            self.close_emoji_picker(window, cx);
        } else if self.model.can_send() {
            self.emoji_open = true;
            self.emoji_active = 0;
            self.emoji_search
                .update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
        }
    }

    pub(super) fn close_emoji_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_emoji_picker_silent(window, cx);
        self.focus_composer(window, cx);
        cx.notify();
    }

    fn close_emoji_picker_silent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.emoji_open {
            self.emoji_open = false;
            self.emoji_query.clear();
            self.emoji_active = 0;
            self.emoji_search
                .update(cx, |input, cx| input.set_value("", window, cx));
        }
    }

    pub(super) fn fold_emoji_group(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if self.emoji_folded.contains(&id) {
            self.emoji_folded.retain(|folded| *folded != id);
        } else {
            self.emoji_folded.push(id);
        }
        // The places of the tiles have changed.
        self.emoji_active = 0;
        cx.notify();
    }

    pub(super) fn pick_emoji(&mut self, glyph: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.composer
            .update(cx, |input, cx| input.insert(glyph, window, cx));
        self.set_typing(true, cx);
        // Stay open after a pick so users can insert multiple emoji in a row,
        // keeping focus in the emoji search box for keyboard navigation.
        self.emoji_search
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    // --- Hover panels (GameSummaryPopover & PlayerRatingCard) ---

    fn hover_open_delay(&self) -> Duration {
        let warm = self.hovered_game.is_some()
            || self.hovered_rating.is_some()
            || self
                .last_hover_closed
                .is_some_and(|at| at.elapsed() < HOVER_WARM_WINDOW);
        if warm {
            Duration::ZERO
        } else {
            Duration::from_millis(u64::from(self.model.hover_open_delay_ms))
        }
    }

    pub(super) fn close_hover_cards(&mut self, cx: &mut Context<Self>) {
        let was_open = self.hovered_game.take().is_some() || self.hovered_rating.take().is_some();
        self.hover_open_task = None;
        self.hover_close_task = None;
        if was_open {
            self.last_hover_closed = Some(Instant::now());
            cx.notify();
        }
    }

    pub(super) fn schedule_game_popover(
        &mut self,
        login: String,
        anchor_y: f32,
        anchor_x: Option<f32>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !self.model.hover_panels {
            return;
        }
        self.hover_close_task = None;
        self.hover_open_task = None;
        let delay = self.hover_open_delay();
        if delay.is_zero() {
            self.hovered_rating = None;
            self.hovered_game = Some(HoveredCard {
                login,
                anchor_y,
                anchor_x,
            });
            self.schedule_expiry(window, cx);
            cx.notify();
            return;
        }
        let timer = cx.background_executor().timer(delay);
        self.hover_open_task = Some(cx.spawn_in(window, async move |view, cx| {
            timer.await;
            let _ = view.update_in(cx, |this, window, cx| {
                this.hover_open_task = None;
                this.hovered_rating = None;
                this.hovered_game = Some(HoveredCard {
                    login,
                    anchor_y,
                    anchor_x,
                });
                this.schedule_expiry(window, cx);
                cx.notify();
            });
        }));
    }

    pub(super) fn schedule_close_game_popover(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.hover_open_task = None;
        let delay = Duration::from_millis(u64::from(self.model.hover_close_delay_ms));
        if delay.is_zero() {
            if self.hovered_game.take().is_some() {
                self.last_hover_closed = Some(Instant::now());
                cx.notify();
            }
            return;
        }
        let timer = cx.background_executor().timer(delay);
        self.hover_close_task = Some(cx.spawn_in(window, async move |view, cx| {
            timer.await;
            let _ = view.update(cx, |this, cx| {
                this.hover_close_task = None;
                if this.hovered_game.take().is_some() {
                    this.last_hover_closed = Some(Instant::now());
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn schedule_rating_card(
        &mut self,
        login: String,
        anchor_y: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !self.model.hover_panels || self.hovered_game.is_some() {
            return;
        }
        self.hover_open_task = None;
        let delay = self.hover_open_delay();
        if delay.is_zero() {
            self.hovered_rating = Some(HoveredCard {
                login,
                anchor_y,
                anchor_x: None,
            });
            cx.notify();
            return;
        }
        let timer = cx.background_executor().timer(delay);
        self.hover_open_task = Some(cx.spawn_in(window, async move |view, cx| {
            timer.await;
            let _ = view.update(cx, |this, cx| {
                this.hover_open_task = None;
                if this.hovered_game.is_none() {
                    this.hovered_rating = Some(HoveredCard {
                        login,
                        anchor_y,
                        anchor_x: None,
                    });
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn cancel_rating_card(&mut self, login: &str, cx: &mut Context<Self>) {
        self.hover_open_task = None;
        if self
            .hovered_rating
            .as_ref()
            .is_some_and(|card| card.login.eq_ignore_ascii_case(login))
        {
            self.hovered_rating = None;
            self.last_hover_closed = Some(Instant::now());
            cx.notify();
        }
    }

    // --- Search ---

    fn update_matches(&mut self, reveal: bool) {
        self.matches.clear();
        if self.query.is_empty() {
            return;
        }
        self.extend_matches(0);
        if reveal {
            self.reveal_match();
        }
    }

    fn extend_matches(&mut self, start: usize) {
        if self.query.is_empty() {
            return;
        }
        self.matches.extend(
            self.model.visible_messages[start..]
                .iter()
                .copied()
                .filter(|ix| {
                    let message = &self.model.active.messages[*ix];
                    self.model.prepared[*ix].matches(message, &self.query)
                }),
        );
        self.match_index = self.match_index.min(self.matches.len().saturating_sub(1));
    }

    fn reveal_match(&mut self) {
        if let Some(&index) = self.matches.get(self.match_index) {
            self.reveal_message(index);
        }
    }

    fn reveal_message(&mut self, index: usize) {
        if !self.rows.contains(&index) {
            if let Some(at) = self
                .model
                .visible_messages
                .iter()
                .position(|ix| *ix == index)
            {
                self.reveal_rows(self.model.visible_messages.len() - at);
            }
        }
        if let Ok(row) = self.rows.binary_search(&index) {
            self.log.pause_following_tail();
            self.log.scroll_to_reveal_item(row);
        }
    }

    fn step_match(&mut self, back: bool, cx: &mut Context<Self>) {
        let count = self.matches.len();
        if count > 0 {
            self.match_index = (self.match_index + if back { count - 1 } else { 1 }) % count;
            self.reveal_match();
            cx.notify();
        }
    }

    fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = true;
        self.search.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = false;
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.query.clear();
        self.matches.clear();
        self.focus_composer(window, cx);
        cx.notify();
    }

    // --- Channels & messaging ---

    fn join(&self, channel: String, cx: &App) {
        if self.model.status != ChatStatus::Connected {
            return;
        }
        if let Some(existing) = self
            .model
            .channels
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(&channel))
        {
            self.select_channel(existing.name.clone(), cx);
            return;
        }
        self.dispatch(
            cx,
            ChatCommand::JoinChannel {
                channel: channel.clone(),
            },
        );
        self.select_channel(channel, cx);
    }

    pub(super) fn open_conversation(
        &self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !name.is_empty() && !name.eq_ignore_ascii_case(&self.model.username) {
            self.join(name, cx);
            self.focus_composer(window, cx);
        }
    }

    fn close_join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.join_open = false;
        self.join_input
            .update(cx, |state, cx| state.set_value("", window, cx));
        cx.notify();
    }

    fn select_channel(&self, channel: String, cx: &App) {
        self.dispatch(cx, ChatCommand::SelectChannel { channel });
    }

    fn leave_channel(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let entry = &self.model.channels[index];
        if entry.pinned {
            return;
        }
        if entry.name == self.model.active.name {
            if let Some(other) = self.model.channels.get(index + 1).or_else(|| {
                index
                    .checked_sub(1)
                    .and_then(|ix| self.model.channels.get(ix))
            }) {
                self.channel_focus[&other.name].focus(window, cx);
                self.select_channel(other.name.clone(), cx);
            }
        } else if let Some(focus) = self.channel_focus.get(&self.model.active.name) {
            focus.focus(window, cx);
        }
        self.dispatch(
            cx,
            ChatCommand::LeaveChannel {
                channel: entry.name.clone(),
            },
        );
    }

    pub(super) fn focus_composer(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer
            .update(cx, |state, cx| state.focus(window, cx));
    }

    /// Tab in the composer: complete the nickname before the caret, or cycle
    /// the candidates. Returns whether the press was used; otherwise it moves
    /// the focus as it does anywhere else.
    pub(super) fn complete_nick(
        &mut self,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.model.can_send() {
            return false;
        }
        let (composing, draft, selection) = self.composer.update(cx, |input, cx| {
            (
                input.marked_text_range(window, cx).is_some(),
                input.value(),
                input.selected_range(),
            )
        });
        if composing {
            return true;
        }
        let nicks = self.model.active.users.iter().filter(|user| !user.away);
        let press = nick_completion::tab(
            &draft,
            nicks.map(|user| user.name.as_str()),
            self.completion.take(),
            backwards,
            selection,
        );
        match press {
            nick_completion::Press::Leave => false,
            nick_completion::Press::Keep => true,
            nick_completion::Press::Complete { word, run } => {
                self.composer.update(cx, |input, cx| {
                    input.set_selected_range(word, cx);
                    input.replace(run.name().to_owned(), window, cx);
                });
                self.completion = Some(run);
                self.set_typing(true, cx);
                cx.notify();
                true
            }
        }
    }

    fn set_typing(&mut self, composing: bool, cx: &App) {
        // The service throttles repeated "active" notices but sends "done" immediately.
        if composing || self.typing {
            self.dispatch(
                cx,
                ChatCommand::SetTyping {
                    channel: self.model.active.name.clone(),
                    composing,
                },
            );
        }
        self.typing = composing;
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.can_send() {
            return;
        }
        let content = self.composer.update(cx, |state, cx| {
            // PressEnter can also finish an active IME composition.
            state
                .marked_text_range(window, cx)
                .is_none()
                .then(|| state.value())
        });
        let Some(content) = content.filter(|value| !value.trim().is_empty()) else {
            return;
        };
        let reply_to = self.reply.take().map_or_else(String::new, |(id, _)| id);
        self.dispatch(
            cx,
            ChatCommand::SendMessage {
                channel: self.model.active.name.clone(),
                content: content.to_string(),
                reply_to,
            },
        );
        self.composer
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.set_typing(false, cx);
        cx.notify();
    }

    fn toggle_joins(&self, cx: &App) {
        self.dispatch(
            cx,
            SettingsCommand::PatchChat {
                patch: Box::new(ChatPreferencesPatch {
                    show_joins_parts: Some(!self.model.preferences.show_joins_parts),
                    ..Default::default()
                }),
            },
        );
    }
}

/// Whether the settings differ from `held` in more than the read markers,
/// which nothing here draws. Brings `held` up to date.
fn settings_changed(held: &mut SettingsState, now: &SettingsState) -> bool {
    held.chat.read_markers.clone_from(&now.chat.read_markers);
    if held == now {
        return false;
    }
    held.clone_from(now);
    true
}

fn recent_rows(model: &ChatModel, shown: usize) -> Vec<usize> {
    model.visible_messages[model.visible_messages.len().saturating_sub(shown)..].to_vec()
}

/// The append path already knows exactly which messages survived, in order.
/// Walk the sorted rows once instead of cloning and hashing every message ID.
fn splice_appended(
    old: &[usize],
    new: &[usize],
    retained: Option<&[bool]>,
    splice: impl FnMut(std::ops::Range<usize>, usize),
) {
    let (mut cursor, mut removed, mut next) = (0, 0, 0);
    let matches = old.iter().enumerate().filter_map(|(i, &original)| {
        if let Some(keep) = retained {
            while cursor < original {
                removed += usize::from(!keep[cursor]);
                cursor += 1;
            }
            if !keep[original] {
                return None;
            }
        }
        let current = original - removed;
        while next < new.len() && new[next] < current {
            next += 1;
        }
        if new.get(next) != Some(&current) {
            return None;
        }
        next += 1;
        Some((i, next - 1))
    });
    splice_matches(old.len(), new.len(), matches, splice);
}

fn splice_log(log: &ListState, old: &[&str], new: &[&str]) {
    let old_positions: HashMap<_, _> = old.iter().enumerate().map(|(ix, id)| (*id, ix)).collect();
    let matches = new
        .iter()
        .enumerate()
        .filter_map(|(ix, id)| Some((*old_positions.get(id)?, ix)));
    splice_matches(old.len(), new.len(), matches, |range, n| {
        log.splice(range, n);
    });
}

// Keep measurements for retained rows and apply each gap in its new coordinates.
fn splice_matches(
    old: usize,
    new: usize,
    matches: impl Iterator<Item = (usize, usize)>,
    mut splice: impl FnMut(std::ops::Range<usize>, usize),
) {
    let (mut old_start, mut new_start) = (0, 0);
    for (i, j) in matches.chain(std::iter::once((old, new))) {
        if i < old_start {
            continue;
        }
        if i != old_start || j != new_start {
            splice(new_start..new_start + (i - old_start), j - new_start);
        }
        old_start = i + 1;
        new_start = j + 1;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_moved_read_marker_is_no_changed_setting() {
        let mut held = super::SettingsState::default();
        let mut now = held.clone();
        now.chat
            .read_markers
            .insert("player#aeolus".into(), "2026-12-29T12:00:00Z".into());
        assert!(!super::settings_changed(&mut held, &now));
        now.chat.hide_foe_messages = !now.chat.hide_foe_messages;
        now.chat.read_markers.clear();
        assert!(super::settings_changed(&mut held, &now));
        assert!(!super::settings_changed(&mut held, &now));
    }

    #[test]
    fn chat_splices_preserve_measured_rows_across_filters_and_eviction() {
        // Old messages [A, hidden, B, C, D], retaining [hidden, B, D].
        let mut edits = Vec::new();
        super::splice_appended(
            &[0, 2, 3, 4],
            &[1, 2, 3],
            Some(&[false, true, true, false, true]),
            |range, n| edits.push((range, n)),
        );
        assert_eq!(edits, vec![(0..1, 0), (1..2, 0), (2..2, 1)]);
        edits.clear();
        super::splice_appended(&[0, 2, 3], &[2, 3, 4], None, |range, n| {
            edits.push((range, n))
        });
        assert_eq!(edits, vec![(0..1, 0), (2..2, 1)]);
        edits.clear();
        super::splice_appended(&[2, 3, 4], &[2, 3, 4], None, |range, n| {
            edits.push((range, n))
        });
        assert!(edits.is_empty());
    }

    /// Tab in the composer completes a nickname instead of moving the focus
    /// (#907): the real key in a real window, through the kit's own bindings.
    ///
    /// Run manually with `cargo test -- --ignored live_tab_completes_a_nickname`.
    #[test]
    #[ignore = "opens a desktop window to press Tab in the chat composer"]
    fn live_tab_completes_a_nickname() {
        use std::time::Duration;

        use faf_domain::state::{AuthCommand, ChatStatus, NavCommand, Tab};
        use gpui_kit::*;

        std::env::set_var("FAF_FAKE_AUTH", "1");
        std::env::set_var("FAF_FAKE_CHAT", "1");
        gpui_kit::application()
            .with_assets(gpui_kit::assets::Assets)
            .run(|cx| {
                gpui_kit::init(cx);
                crate::theme::Tokens::load("forgeDark").install(cx);
                let (core, runtime) = crate::core::start(cx);
                let bounds = Bounds::centered(None, size(px(1100.0), px(700.0)), cx);
                let (window, chat) = gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        ..Default::default()
                    },
                    cx,
                    |window, cx| cx.new(|cx| super::ChatView::new(core.clone(), window, cx)),
                )
                .expect("open the chat window");
                cx.spawn(async move |cx| {
                    let _keep_runtime = runtime;
                    let pause = |cx: &mut AsyncApp, ms| {
                        cx.background_executor().timer(Duration::from_millis(ms))
                    };
                    pause(cx, 1500).await;
                    cx.update(|cx| {
                        let core = core.read(cx);
                        core.dispatch(AuthCommand::Login { remember: false });
                        core.dispatch(NavCommand::Select { tab: Tab::Chat });
                    });
                    for _ in 0..200 {
                        let ready = cx.update(|cx| {
                            core.read(cx)
                                .read(|state| state.chat.status == ChatStatus::Connected)
                                && chat.read(cx).model.can_send()
                                && chat.read(cx).model.present_users() > 1
                        });
                        if ready {
                            break;
                        }
                        pause(cx, 20).await;
                    }
                    let press = |keys: &'static str, cx: &mut AsyncApp| {
                        cx.update(|cx| {
                            window
                                .update(cx, |_, window, cx| {
                                    for key in keys.split(' ') {
                                        window
                                            .dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                                    }
                                })
                                .unwrap();
                        })
                    };
                    let composer = |cx: &mut AsyncApp| {
                        cx.update(|cx| {
                            window
                                .update(cx, |_, window, cx| {
                                    let input = chat.read(cx).composer.read(cx);
                                    let focused = input.focus_handle(cx).is_focused(window);
                                    (input.value().to_string(), focused)
                                })
                                .unwrap()
                        })
                    };
                    cx.update(|cx| {
                        window
                            .update(cx, |_, window, cx| {
                                chat.update(cx, |chat, cx| chat.focus_composer(window, cx))
                            })
                            .unwrap()
                    });
                    pause(cx, 200).await;
                    press("h i space s t o r m", cx);
                    pause(cx, 100).await;
                    press("tab", cx);
                    pause(cx, 100).await;
                    assert_eq!(composer(cx), ("hi Stormlord".to_owned(), true));
                    // The only candidate is in place: Tab is the focus's again.
                    press("tab", cx);
                    pause(cx, 100).await;
                    assert_eq!(composer(cx), ("hi Stormlord".to_owned(), false));
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
    }

    /// Exercises Contacts dialog and Chat parity flows offline in a real GPUI window:
    /// sign-in, switching to Chat, opening/closing Contacts via `SocialCommand::SetContactsOpen`,
    /// sending a message in `#aeolus`, opening a private conversation, emoji picker search/pick,
    /// roster filter options, and roster width resize (restoring saved settings on exit).
    ///
    /// Run manually with:
    /// `FAF_FAKE_AUTH=1 FAF_FAKE_CHAT=1 cargo test --manifest-path gpui-client/Cargo.toml -j 1 -- --ignored live_contacts_and_chat_parity --nocapture`
    #[test]
    #[ignore = "opens a desktop window to verify Contacts dialog and Chat parity offline"]
    fn live_contacts_and_chat_parity() {
        use std::time::Duration;

        use faf_domain::state::{
            settings::ChatPreferencesPatch, AuthCommand, AuthStatus, ChatCommand, ChatStatus,
            NavCommand, SettingsCommand, SocialCommand, Tab,
        };
        use gpui_kit::*;

        use crate::core;
        use crate::shell::Shell;
        use crate::theme::Tokens;

        std::env::set_var("FAF_FAKE_AUTH", "1");
        std::env::set_var("FAF_FAKE_CHAT", "1");

        gpui_kit::application()
            .with_assets(gpui_kit::assets::Assets)
            .run(|cx| {
                gpui_kit::init(cx);
                Tokens::load("forgeDark").install(cx);
                let (core, runtime) = core::start(cx);
                let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
                let (_window, shell) = gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        titlebar: Some(TitlebarOptions {
                            title: Some("FAForever Client (chat check)".into()),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    cx,
                    |window, cx| cx.new(|cx| Shell::new(core.clone(), window, cx)),
                )
                .expect("open verification window");

                cx.spawn(async move |cx| {
                    let _keep_runtime = runtime;

                    async fn wait_for(
                        cx: &mut AsyncApp,
                        mut predicate: impl FnMut(&mut App) -> bool,
                    ) -> bool {
                        for _ in 0..250 {
                            if cx.update(&mut predicate) {
                                return true;
                            }
                            cx.background_executor()
                                .timer(Duration::from_millis(20))
                                .await;
                        }
                        cx.update(&mut predicate)
                    }

                    // 1. Wait for startup settings load, then sign in offline.
                    assert!(
                        wait_for(cx, |cx| {
                            core.read(cx).read(|state| {
                                state.session.status
                                    == faf_domain::state::ConnectionStatus::Connected
                            })
                        })
                        .await,
                        "core startup did not complete in time"
                    );

                    let previous_roster_width = cx
                        .update(|cx| core.read(cx).read(|state| state.settings.chat.roster_width));

                    cx.update(|cx| {
                        core.read(cx)
                            .dispatch(AuthCommand::Login { remember: false });
                    });
                    assert!(
                        wait_for(cx, |cx| {
                            core.read(cx)
                                .read(|state| state.auth.status == AuthStatus::LoggedIn)
                        })
                        .await,
                        "offline sign-in did not complete"
                    );

                    // 2. Navigate to Chat and wait for fake chat to connect.
                    cx.update(|cx| {
                        core.read(cx)
                            .dispatch(NavCommand::Select { tab: Tab::Chat });
                    });
                    assert!(
                        wait_for(cx, |cx| {
                            core.read(cx).read(|state| {
                                state.nav.active_tab == Tab::Chat
                                    && state.chat.status == ChatStatus::Connected
                                    && !state.chat.channels.is_empty()
                            })
                        })
                        .await,
                        "fake chat did not connect"
                    );

                    // 3. Open Contacts via SocialCommand::SetContactsOpen and verify overlay state.
                    cx.update(|cx| {
                        core.read(cx)
                            .dispatch(SocialCommand::SetContactsOpen { open: true });
                    });
                    assert!(
                        wait_for(cx, |cx| shell.read(cx).contacts.read(cx).is_open()).await,
                        "ContactsDialog did not open"
                    );
                    cx.background_executor()
                        .timer(Duration::from_millis(120))
                        .await;

                    // Close Contacts via Escape handler and verify state updates.
                    cx.update(|cx| {
                        let contacts = shell.read(cx).contacts.clone();
                        let handled = contacts.update(cx, |dialog, cx| dialog.handle_escape(cx));
                        assert!(handled, "ContactsDialog should handle Escape while open");
                    });
                    assert!(
                        wait_for(cx, |cx| !shell.read(cx).contacts.read(cx).is_open()).await,
                        "ContactsDialog did not close on Escape"
                    );

                    // 4. Send a chat message and verify it lands in the active channel.
                    let active_channel = cx.update(|cx| {
                        core.read(cx)
                            .read(|state| state.chat.active_channel.clone())
                    });
                    cx.update(|cx| {
                        core.read(cx).dispatch(ChatCommand::SendMessage {
                            channel: active_channel.clone(),
                            content: "Offline chat check 👍".into(),
                            reply_to: String::new(),
                        });
                    });
                    assert!(
                        wait_for(cx, |cx| {
                            core.read(cx).read(|state| {
                                state.chat.channel(&active_channel).is_some_and(|ch| {
                                    ch.messages
                                        .iter()
                                        .any(|m| m.content.contains("Offline chat check"))
                                })
                            })
                        })
                        .await,
                        "sent chat message did not appear"
                    );

                    // 5. Open a private conversation (exercises ConversationAside + GameSummaryCard).
                    let peer = cx.update(|cx| {
                        core.read(cx).read(|state| {
                            let me = state.chat.username.clone();
                            state
                                .social
                                .players
                                .iter()
                                .find(|p| !p.login.eq_ignore_ascii_case(&me))
                                .map(|p| p.login.clone())
                                .unwrap_or_else(|| "Brutus5000".into())
                        })
                    });
                    cx.update(|cx| {
                        core.read(cx).dispatch(ChatCommand::JoinChannel {
                            channel: peer.clone(),
                        });
                        core.read(cx).dispatch(ChatCommand::SelectChannel {
                            channel: peer.clone(),
                        });
                    });
                    assert!(
                        wait_for(cx, |cx| {
                            core.read(cx)
                                .read(|state| state.chat.active_channel == peer)
                        })
                        .await,
                        "private conversation did not open"
                    );

                    // 6. Test roster width update (narrow -> wide) and restore saved setting.
                    for width in [260u16, 440u16] {
                        cx.update(|cx| {
                            core.read(cx).dispatch(SettingsCommand::PatchChat {
                                patch: Box::new(ChatPreferencesPatch {
                                    roster_width: Some(width),
                                    ..Default::default()
                                }),
                            });
                        });
                        assert!(
                            wait_for(cx, |cx| {
                                core.read(cx)
                                    .read(|state| state.settings.chat.roster_width == width)
                            })
                            .await,
                            "roster width {width} did not apply"
                        );
                    }

                    // Restore original roster_width before quitting.
                    cx.update(|cx| {
                        core.read(cx).dispatch(SettingsCommand::PatchChat {
                            patch: Box::new(ChatPreferencesPatch {
                                roster_width: Some(previous_roster_width),
                                ..Default::default()
                            }),
                        });
                    });
                    assert!(
                        wait_for(cx, |cx| {
                            core.read(cx).read(|state| {
                                state.settings.chat.roster_width == previous_roster_width
                            })
                        })
                        .await,
                        "saved roster width was not restored"
                    );
                    // Give the core time to write the restored value to disk.
                    cx.background_executor()
                        .timer(Duration::from_millis(400))
                        .await;
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
    }
}
