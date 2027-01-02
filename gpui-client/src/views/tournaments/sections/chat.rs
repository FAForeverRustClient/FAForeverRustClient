use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use faf_domain::state::tourney::{
    ChatPost, ChatRoom, RoomBadge, Tourney, TourneyAction, TourneyLoadStatus, TourneyStatus,
};
use faf_domain::state::{JoinState, ReplayStatus};
use gpui_kit::base::SelectableText;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{IconName, Selectable};

use super::super::super::chrome::{count_chip, failure_text};
use super::*;
use crate::i18n::t_args;
use crate::tab_keys::list_key_target;
use crate::theme::tokens;

/// The head of a room, in the page and in the panel beside it.
const HEADER_HEIGHT: f32 = 64.;

/// The group of the rooms that belong to no match.
const GENERAL: &str = "general";

/// The event's own rooms first, then the matches' by round: rounds with a match
/// still to play before those that are over, each in the bracket's order.
fn room_groups(event: &Tourney, rooms: &[ChatRoom]) -> Vec<RoomGroup> {
    let mut general = Vec::new();
    let mut rounds: Vec<(usize, RoomGroup)> = Vec::new();
    for room in rooms {
        let place = room
            .id
            .strip_prefix("match:")
            .and_then(|id| event.matches.iter().position(|entry| entry.id == id));
        let Some(place) = place else {
            general.push(room.clone());
            continue;
        };
        let entry = &event.matches[place];
        let key = format!("{}:{}", entry.bracket.as_wire(), entry.round);
        match rounds.iter_mut().find(|(_, group)| group.key == key) {
            Some((first, group)) => {
                *first = (*first).min(place);
                group.settled &= room.done;
                group.rooms.push(room.clone());
            }
            None => rounds.push((
                place,
                RoomGroup {
                    key,
                    title: matches::event_match_label(event, entry),
                    rooms: vec![room.clone()],
                    settled: room.done,
                },
            )),
        }
    }
    rounds.sort_by_key(|(first, group)| (group.settled, *first));
    let general = (!general.is_empty()).then(|| RoomGroup {
        key: GENERAL.to_owned(),
        title: t("tournaments.chat.groupGeneral"),
        rooms: general,
        settled: false,
    });
    general
        .into_iter()
        .chain(rounds.into_iter().map(|(_, mut group)| {
            group.rooms.sort_by_key(|room| room.done);
            group
        }))
        .collect()
}

#[derive(Default)]
struct Draft {
    text: String,
    reply: Option<(String, String, String)>,
}

/// The rooms of one round, or those of the event itself.
struct RoomGroup {
    key: String,
    title: String,
    rooms: Vec<ChatRoom>,
    /// Every match in it has been played.
    settled: bool,
}

struct RoomSnapshot {
    groups: Vec<RoomGroup>,
    active: Option<ChatRoom>,
    posts: Rc<Vec<ChatPost>>,
    organisers: Vec<String>,
    contact: Vec<String>,
    prestart: bool,
    organiser: bool,
    viewer: String,
    can_post: bool,
    muted: bool,
    locked: bool,
    busy: bool,
    status: TourneyLoadStatus,
    pinned: Option<String>,
    suggestions: Vec<String>,
}

pub(super) struct Room {
    core: Entity<Core>,
    owner: WeakEntity<TournamentsView>,
    event: String,
    pinned: bool,
    /// The groups of rooms the reader has opened or closed.
    folds: HashMap<String, bool>,
    room: Option<String>,
    initially_opened: bool,
    drafts: HashMap<String, Draft>,
    input: Option<Entity<InputState>>,
    search_input: Option<Entity<InputState>>,
    _input_events: Vec<Subscription>,
    search: bool,
    search_index: usize,
    tail: ListState,
    posts: Rc<Vec<ChatPost>>,
    sending: bool,
    /// What the composer says while empty: it names the room and the commands.
    placeholder: String,
    /// One focus handle per room tab, so arrow keys can move between them.
    room_focus: HashMap<String, FocusHandle>,
    /// From the head of the room to its composer.
    space: Pixels,
}

impl Room {
    pub(super) fn new(
        core: Entity<Core>,
        owner: WeakEntity<TournamentsView>,
        event: String,
        pinned: bool,
    ) -> Self {
        Self {
            core,
            owner,
            event,
            pinned,
            folds: HashMap::new(),
            room: None,
            initially_opened: false,
            drafts: HashMap::new(),
            input: None,
            search_input: None,
            _input_events: Vec::new(),
            search: false,
            search_index: 0,
            tail: ListState::new(0, ListAlignment::Top, px(360.)),
            posts: Rc::default(),
            sending: false,
            placeholder: String::new(),
            room_focus: HashMap::new(),
            space: px(600.),
        }
    }

    fn snapshot(&self, cx: &App) -> Option<RoomSnapshot> {
        let player_view = self
            .owner
            .upgrade()
            .is_some_and(|owner| owner.read(cx).display.player_view);
        self.core.read(cx).read(|app| {
            let state = &app.tourney;
            let event = state.open_event().filter(|event| event.id == self.event)?;
            let room_id = if self.pinned {
                &state.pinned_room_id
            } else {
                &state.open_room_id
            };
            let active = state
                .chat_rooms
                .iter()
                .find(|room| Some(&room.id) == room_id.as_ref())
                .cloned();
            let groups = if self.pinned {
                Vec::new()
            } else {
                room_groups(event, &state.chat_rooms)
            };
            let organiser = event.viewer.organiser && !player_view;
            let changing_room =
                self.room.as_deref() != active.as_ref().map(|room| room.id.as_str());
            // A room switch can restore a draft with an active mention.
            let suggestions = if changing_room
                || self
                    .input
                    .as_ref()
                    .is_some_and(|input| input.read(cx).value().contains('@'))
            {
                let mut suggestions = event
                    .players
                    .iter()
                    .map(|p| p.name.clone())
                    .chain(event.organisers.iter().cloned())
                    .collect::<Vec<_>>();
                suggestions.sort_unstable_by_key(|name| name.to_lowercase());
                suggestions.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
                if organiser {
                    suggestions.insert(0, "everyone".into());
                }
                suggestions
            } else {
                Vec::new()
            };
            let posts = if self.pinned {
                &state.pinned_posts
            } else {
                &state.chat_posts
            };
            Some(RoomSnapshot {
                groups,
                active,
                posts: if self.posts.as_ref() == posts {
                    self.posts.clone()
                } else {
                    Rc::new(posts.clone())
                },
                organisers: if self.pinned {
                    Vec::new()
                } else {
                    event.organisers.clone()
                },
                contact: if self.pinned {
                    Vec::new()
                } else {
                    event.organiser_discords.clone()
                },
                prestart: event.status == TourneyStatus::Signup,
                organiser,
                viewer: event.viewer.faf_name.clone(),
                can_post: event.may_post_chat(),
                muted: event.chat_muted_me,
                locked: event.chat_locked,
                busy: !ready_write(state),
                status: if self.pinned {
                    TourneyLoadStatus::Ready
                } else {
                    state.chat_status.clone()
                },
                pinned: state.pinned_room_id.clone(),
                suggestions,
            })
        })
    }

    fn mount_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.input.is_some() {
            return;
        }
        let input = cx.new(|cx| {
            InputState::new(window, cx).validate(|text, _| text.encode_utf16().count() <= 500)
        });
        let composer = cx.subscribe_in(
            &input,
            window,
            |this, input, event, window, cx| match event {
                InputEvent::Change => {
                    if let Some(room) = &this.room {
                        this.drafts.entry(room.clone()).or_default().text =
                            input.read(cx).value().to_string();
                    }
                    cx.notify();
                }
                InputEvent::PressEnter { .. }
                    if input.update(cx, |input, cx| {
                        input.marked_text_range(window, cx).is_none()
                    }) =>
                {
                    this.send(false, window, cx);
                }
                _ => {}
            },
        );
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("chat.search.placeholder")));
        let search = cx.subscribe_in(&search_input, window, |this, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.search_index = 0;
                this.reveal_search(cx);
            } else if matches!(event, InputEvent::PressEnter { .. }) {
                this.step_search(1, cx);
            }
        });
        self.input = Some(input);
        self.search_input = Some(search_input);
        self._input_events = vec![composer, search];
    }

    fn send(&mut self, ping: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(room_id) = self.room.clone() else {
            return;
        };
        if self.sending {
            return;
        }
        let allowed = self.core.read(cx).read(|app| {
            let s = &app.tourney;
            !matches!(
                app.lobby.join,
                JoinState::InGame | JoinState::Launched { .. }
            ) && !matches!(app.replays.status, ReplayStatus::Playing { .. })
                && ready_write(s)
                && s.open_event()
                    .is_some_and(|e| e.id == self.event && e.may_post_chat())
                && (if self.pinned {
                    &s.pinned_room_id
                } else {
                    &s.open_room_id
                })
                .as_ref()
                    == Some(&room_id)
                && s.chat_rooms.iter().any(|r| r.id == room_id && !r.done)
        });
        if !allowed {
            return;
        }
        let Some(input) = &self.input else {
            return;
        };
        let text = input.read(cx).value().to_string();
        let trimmed = text.trim();
        let body = if ping && trimmed.is_empty() {
            "!organizer".into()
        } else if ping {
            format!("!organizer {trimmed}")
        } else {
            trimmed.to_string()
        };
        if body.is_empty() || body.encode_utf16().count() > 500 {
            return;
        }
        let reply = self
            .drafts
            .get(&room_id)
            .and_then(|draft| draft.reply.clone());
        let command = TourneyWrite::PostChat {
            tournament_id: self.event.clone(),
            room_id: room_id.clone(),
            body,
            reply_to: reply.as_ref().map(|(id, _, _)| id.clone()),
        };
        let response = self.core.read(cx).dispatch_and_wait(command);
        self.sending = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let returned = response.await.is_ok();
            let _ = this.update_in(cx, |this, window, cx| {
                this.sending = false;
                let failed = this.core.read(cx).read(|app| app.tourney.action_error.as_ref().is_some_and(|error| {
                    matches!(&error.action, TourneyAction::PostingChat { room_id: id } if *id == room_id)
                }));
                if returned && !failed {
                    let draft = this.drafts.entry(room_id.clone()).or_default();
                    let current = this.room.as_ref() == Some(&room_id);
                    let same_text = if current {
                        this.input.as_ref().is_some_and(|input| input.read(cx).value().as_ref() == text)
                    } else { draft.text == text };
                    if same_text {
                        draft.text.clear();
                        if current {
                            if let Some(input) = &this.input {
                                input.update(cx, |input, cx| input.set_value("", window, cx));
                            }
                        }
                    }
                    if draft.reply == reply { draft.reply = None; }
                }
                cx.notify();
            });
        }).detach();
    }

    fn set_room(&mut self, id: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        if self.room.as_deref() == id {
            return;
        }
        if let (Some(room), Some(input)) = (&self.room, &self.input) {
            self.drafts.entry(room.clone()).or_default().text = input.read(cx).value().to_string();
        }
        self.room = id.map(str::to_owned);
        let value = id
            .and_then(|id| self.drafts.get(id))
            .map(|draft| draft.text.clone())
            .unwrap_or_default();
        if let Some(input) = &self.input {
            input.update(cx, |input, cx| input.set_value(value, window, cx));
        }
        if let Some(input) = &self.search_input {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
        self.search_index = 0;
        self.tail.reset(0);
        self.tail.scroll_to_end();
        self.posts = Rc::default();
    }

    fn query(&self, cx: &App) -> String {
        self.search_input
            .as_ref()
            .map_or_else(String::new, |input| {
                input.read(cx).value().trim().to_lowercase()
            })
    }

    fn found(&self, cx: &App) -> Vec<usize> {
        let query = self.query(cx);
        if !self.search || query.is_empty() {
            return Vec::new();
        }
        self.posts
            .iter()
            .enumerate()
            .filter_map(|(i, post)| {
                (post.body.to_lowercase().contains(&query)
                    || post.author.to_lowercase().contains(&query))
                .then_some(i)
            })
            .collect()
    }

    fn reveal_search(&self, cx: &mut Context<Self>) {
        if let Some(&index) = self.found(cx).get(self.search_index) {
            self.tail.scroll_to_reveal_item(index);
        }
        cx.notify();
    }

    fn step_search(&mut self, delta: isize, cx: &mut Context<Self>) {
        let len = self.found(cx).len() as isize;
        if len > 0 {
            self.search_index = (self.search_index as isize + delta).rem_euclid(len) as usize;
            self.reveal_search(cx);
        }
    }

    fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search = !self.search;
        if self.search {
            if let Some(input) = &self.search_input {
                input.update(cx, |input, cx| input.focus(window, cx));
            }
        }
        cx.notify();
    }

    fn read(&self, command: TourneyRead, cx: &App) {
        self.core.read(cx).dispatch(command);
    }
}

fn composer_label(room: &ChatRoom, organiser: bool) -> String {
    t_args(
        if organiser {
            "tournaments.chat.placeholderOrganiser"
        } else {
            "tournaments.chat.placeholderPlayer"
        },
        &[("room", &room.name)],
    )
}

pub(super) fn paused(state: &faf_domain::state::AppState) -> bool {
    matches!(
        state.lobby.join,
        JoinState::InGame | JoinState::Launched { .. }
    ) || matches!(state.replays.status, ReplayStatus::Playing { .. })
}

impl Render for Room {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let mut body = stack(&colors).id(if self.pinned {
            "tourney-pinned-chat"
        } else {
            "tourney-main-chat"
        });
        let mut tabs = None;
        let Some(room) = self.snapshot(cx) else {
            return body;
        };
        self.mount_fields(window, cx);
        self.set_room(
            room.active.as_ref().map(|room| room.id.as_str()),
            window,
            cx,
        );
        let placeholder = room
            .active
            .as_ref()
            .map_or_else(String::new, |active| composer_label(active, room.organiser));
        if self.placeholder != placeholder {
            if let Some(input) = &self.input {
                input.update(cx, |input, cx| {
                    input.set_placeholder(placeholder.clone(), window, cx)
                });
            }
            self.placeholder = placeholder;
        }
        if !Rc::ptr_eq(&self.posts, &room.posts) {
            splice_posts(&self.tail, &self.posts, &room.posts);
            self.posts = room.posts.clone();
        }

        let side_by_side = window.viewport_size().width > px(900.);
        let many = room
            .groups
            .iter()
            .map(|group| group.rooms.len())
            .sum::<usize>()
            > 1;
        if !self.pinned {
            if !self.initially_opened
                && room.active.is_none()
                && room
                    .groups
                    .iter()
                    .flat_map(|group| &group.rooms)
                    .any(|r| r.id == "global")
            {
                self.initially_opened = true;
                let core = self.core.clone();
                let event = self.event.clone();
                window.defer(cx, move |_, cx| {
                    let should_open = core.read(cx).read(|s| {
                        s.tourney.selected_id.as_deref() == Some(event.as_str())
                            && s.tourney.open_room_id.is_none()
                    });
                    if should_open {
                        core.read(cx).dispatch(TourneyRead::OpenRoom {
                            tournament_id: event,
                            room_id: "global".into(),
                        });
                    }
                });
            }
            if many {
                tabs = Some(self.room_list(&room, side_by_side, &colors, cx));
            }
        }

        let Some(active) = &room.active else {
            let empty = t(if room.groups.is_empty() {
                "tournaments.chat.none"
            } else {
                "tournaments.chat.pickRoom"
            });
            return body
                .flex_row()
                .items_start()
                .children(tabs)
                .child(muted(empty, &colors));
        };
        let active_id = active.id.clone();
        let pinned = room.pinned.as_ref() == Some(&active_id);
        let audience = if self.pinned {
            None
        } else if active.id == "global" {
            Some("tournaments.chat.audienceGlobal")
        } else if active.id.starts_with("match:") {
            Some("tournaments.chat.matchChatHint")
        } else {
            None
        };
        // One frame for the conversation: whose room it is on top, what was said,
        // and the line to answer in at the bottom. The pinned room stands in a
        // panel that has the frame already.
        let edge = self.edge();
        // All the window has for it. The panel around the pinned room brings its
        // own border, and in a narrow window the rooms stand above.
        let height = if self.pinned {
            self.space - px(2.)
        } else if side_by_side || tabs.is_none() {
            self.space
        } else {
            (self.space - px(216.)).max(px(260.))
        };
        body = body
            .min_w_0()
            .gap(px(0.))
            .h(height)
            .min_h(height)
            .when(!self.pinned, |body| {
                body.flex_1()
                    .overflow_hidden()
                    .rounded(colors.radius("lg"))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.surface)
            });
        body = body.child(
            actions(&colors)
                .flex_nowrap()
                // As tall in the panel as in the main chat, so that two rooms
                // side by side stand level from head to composer.
                .h(px(HEADER_HEIGHT))
                .px(edge)
                .border_b_1()
                .border_color(colors.border_strong)
                .bg(colors.surface_raised)
                .when(!self.pinned, |bar| {
                    bar.gap(px(12.)).child(
                        div()
                            .flex_none()
                            .size(px(38.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(colors.radius("md"))
                            .bg(colors.accent.opacity(0.14))
                            .child(
                                crate::theme::icon("chat")
                                    .size(px(18.))
                                    .text_color(colors.accent),
                            ),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            heading("tourney-room-title", active.name.clone())
                                .text_size(px(if self.pinned { 14. } else { 18. }))
                                .line_height(px(if self.pinned { 20. } else { 24. }))
                                .font_weight(FontWeight::BOLD)
                                .truncate(),
                        )
                        .children(audience.map(|key| {
                            muted(t(key), &colors)
                                .text_size(px(12.))
                                .line_height(px(17.))
                        })),
                )
                .when(!self.pinned && pinned, |bar| {
                    bar.child(muted(t("tournaments.chat.pinnedRight"), &colors).flex_none())
                })
                .when(self.pinned, |bar| {
                    bar.child(
                        crate::controls::button("open-pinned-in-tab")
                            .ghost()
                            .size(px(32.))
                            .icon(crate::theme::icon("external").size(px(15.)))
                            .tooltip(t("tournaments.chat.pinOpenInTab"))
                            .accessibility_label(t("tournaments.chat.pinOpenInTab"))
                            .on_click(cx.listener({
                                let id = active_id.clone();
                                move |this, _, _, cx| {
                                    let command = TourneyRead::OpenRoom {
                                        tournament_id: this.event.clone(),
                                        room_id: id.clone(),
                                    };
                                    let _ = this.owner.update(cx, |view, cx| {
                                        view.frame.open_section(Section::Chat);
                                        view.dispatch(command, cx);
                                        cx.notify();
                                    });
                                }
                            })),
                    )
                })
                .child(
                    crate::controls::button("tourney-chat-find")
                        .ghost()
                        .size(px(32.))
                        .icon(crate::theme::icon("search").size(px(15.)))
                        .tooltip(t("chat.search.open"))
                        .accessibility_label(t("chat.search.open"))
                        .selected(self.search)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.toggle_search(window, cx)),
                        ),
                )
                .when(!active.done || pinned, |bar| {
                    bar.child(
                        crate::controls::button("pin-room")
                            .ghost()
                            .size(px(32.))
                            .selected(pinned)
                            .icon(crate::theme::icon("panelRight").size(px(15.)))
                            .tooltip(t(if pinned {
                                "tournaments.chat.pinClose"
                            } else {
                                "tournaments.chat.pinHint"
                            }))
                            .accessibility_label(t(if pinned {
                                "tournaments.chat.pinClose"
                            } else {
                                "tournaments.chat.pin"
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.read(
                                    TourneyRead::PinRoom {
                                        tournament_id: this.event.clone(),
                                        room_id: (!pinned).then(|| active_id.clone()),
                                    },
                                    cx,
                                )
                            })),
                    )
                }),
        );
        if let TourneyLoadStatus::Failed { reason, kind } = &room.status {
            let room_id = active.id.clone();
            body = body.child(
                actions(&colors)
                    .px(edge)
                    .py(px(8.))
                    .child(
                        div()
                            .text_color(colors.color("error-text"))
                            .child(failure_text(reason, *kind)),
                    )
                    .child(
                        button("retry-chat", t("common.retry")).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.read(
                                    TourneyRead::OpenRoom {
                                        tournament_id: this.event.clone(),
                                        room_id: room_id.clone(),
                                    },
                                    cx,
                                );
                            },
                        )),
                    ),
            );
        }
        let found = self.found(cx);
        if self.search {
            if let Some(input) = &self.search_input {
                let counter = if found.is_empty() {
                    t("chat.search.noMatches")
                } else {
                    t_args(
                        "chat.search.counter",
                        &[
                            (
                                "current",
                                &(self.search_index.min(found.len() - 1) + 1).to_string(),
                            ),
                            ("total", &found.len().to_string()),
                        ],
                    )
                };
                body = body.child(
                    actions(&colors)
                        .flex_nowrap()
                        .px(edge)
                        .py(px(8.))
                        .border_b_1()
                        .border_color(colors.border)
                        .child(
                            div().flex_1().min_w_0().child(
                                Input::new(input)
                                    .bg(colors.bg)
                                    .aria_label(t("chat.search.placeholder")),
                            ),
                        )
                        .child(muted(counter, &colors))
                        .child(
                            crate::controls::button("previous-chat-match")
                                .ghost()
                                .size(px(28.))
                                .icon(IconName::ChevronUp)
                                .tooltip(t("chat.search.previous"))
                                .accessibility_label(t("chat.search.previous"))
                                .disabled(found.is_empty())
                                .on_click(cx.listener(|this, _, _, cx| this.step_search(-1, cx))),
                        )
                        .child(
                            crate::controls::button("next-chat-match")
                                .ghost()
                                .size(px(28.))
                                .icon(IconName::ChevronDown)
                                .tooltip(t("chat.search.next"))
                                .accessibility_label(t("chat.search.next"))
                                .disabled(found.is_empty())
                                .on_click(cx.listener(|this, _, _, cx| this.step_search(1, cx))),
                        ),
                );
            }
        }
        let can_post = room.can_post && !active.done;
        if self.posts.is_empty() {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_1()
                    .min_h_0()
                    .child(muted(
                        t(if matches!(room.status, TourneyLoadStatus::Loading) {
                            "tournaments.chat.loading"
                        } else {
                            "tournaments.chat.empty"
                        }),
                        &colors,
                    )),
            );
        } else {
            body = body.child(self.log(active, &room, &found, &colors, cx));
        }
        if can_post {
            body = body.child(
                self.composer(active, &room, &colors, cx)
                    .p(px(if self.pinned { 10. } else { 12. }))
                    .py(px(12.))
                    .border_t_1()
                    .border_color(colors.border),
            );
        } else if room.muted || room.locked {
            body = body.child(
                muted(
                    t(if room.muted {
                        "tournaments.chat.muted"
                    } else {
                        "tournaments.chat.locked"
                    }),
                    &colors,
                )
                .px(edge)
                .py(px(12.))
                .border_t_1()
                .border_color(colors.border),
            );
        }
        let mut roster = (!self.pinned).then(|| {
            panel(&colors)
                .p_0()
                .rounded(colors.radius("lg"))
                .child(
                    stack(&colors)
                        .gap(px(1.))
                        .p(px(4.))
                        .flex_1()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .h(px(27.))
                                .px(px(6.))
                                .text_size(px(13.))
                                .child(
                                    heading(
                                        "tourney-chat-organisers",
                                        t("tournaments.chat.organisersTitle"),
                                    )
                                    .flex_1()
                                    .text_color(colors.muted),
                                )
                                .child(
                                    div()
                                        .font_weight(FontWeight(550.))
                                        .text_color(colors.subtle)
                                        .child(room.organisers.len().to_string()),
                                ),
                        )
                        .children(room.organisers.iter().enumerate().map(|(i, name)| {
                            div()
                                .min_h(px(26.))
                                .flex()
                                .items_center()
                                .pl(px(28.))
                                .pr(px(6.))
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(nick_color(&self.core, name, &colors, cx))
                                .child(shared::entrant_name(
                                    ("tourney-chat-organiser", i),
                                    name,
                                    None,
                                    None,
                                    &self.core,
                                    cx,
                                ))
                        })),
                )
                .child(
                    stack(&colors)
                        .gap(colors.space(2))
                        .p(colors.space(3))
                        .border_t_1()
                        .border_color(colors.border)
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .when(room.prestart, |p| {
                            let title = t("tournaments.chat.prestartTitle");
                            let bold = HighlightStyle {
                                color: Some(colors.text),
                                font_weight: Some(FontWeight::SEMIBOLD),
                                ..Default::default()
                            };
                            let end = title.len();
                            p.child(
                                div().text_color(colors.muted).child(
                                    StyledText::new(format!(
                                        "{title} {}",
                                        t("tournaments.chat.prestartBody")
                                    ))
                                    .with_highlights([(0..end, bold)]),
                                ),
                            )
                        })
                        .when(room.prestart && !room.contact.is_empty(), |p| {
                            p.child(muted(
                                t_args(
                                    "tournaments.chat.prestartDiscord",
                                    &[("handles", &room.contact.join(", "))],
                                ),
                                &colors,
                            ))
                        })
                        .child(muted(t("tournaments.chat.organisersHint"), &colors)),
                )
        });
        div()
            .id("tourney-chat-layout")
            .flex()
            .items_start()
            .gap(colors.space(4))
            .when(!side_by_side || self.pinned, |columns| {
                columns.flex_col().items_stretch()
            })
            // The rooms, and who runs them, in one column: the conversation
            // keeps the width, also beside a pinned room.
            .when(!self.pinned && side_by_side, |columns| {
                columns.child(
                    stack(&colors)
                        .w(px(236.))
                        .flex_none()
                        .gap(colors.space(3))
                        .children(tabs.take())
                        .children(roster.take()),
                )
            })
            .children(tabs)
            .child(body)
            .children(roster)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let find = event.keystroke.modifiers.control
                    && event.keystroke.key.eq_ignore_ascii_case("f");
                if find || (this.search && event.keystroke.key == "escape") {
                    this.toggle_search(window, cx);
                    cx.stop_propagation();
                }
            }))
    }
}

/// The colour the chat prints a name in: one picked for that player, then the
/// own, friend and foe colours, then the name's own where those are on.
fn nick_color(core: &Entity<Core>, name: &str, colors: &Tokens, cx: &App) -> Hsla {
    core.read(cx)
        .read(|state| crate::views::replays::roster::player_name_color(state, name, colors))
}

impl Room {
    /// The avatars of everyone who wrote here, by name in lower case: entrants
    /// come with theirs, anybody else has one while they are online.
    fn avatars(&self, cx: &App) -> HashMap<String, String> {
        let authors = self
            .posts
            .iter()
            .filter(|post| !post.system && !post.from_discord)
            .map(|post| (post.author.to_lowercase(), post.faf_id))
            .collect::<HashMap<_, _>>();
        self.core.read(cx).read(|state| {
            let mut found = HashMap::new();
            for player in &state.social.players {
                let name = player.login.to_lowercase();
                if !player.avatar_url.is_empty() && authors.contains_key(&name) {
                    found.insert(name, player.avatar_url.clone());
                }
            }
            for (name, id) in &authors {
                let entrant = state
                    .tourney
                    .entrant_profiles
                    .iter()
                    .find(|profile| Some(profile.id) == *id && !profile.avatar_url.is_empty());
                if let Some(entrant) = entrant {
                    found.insert(name.clone(), entrant.avatar_url.clone());
                }
            }
            found
        })
    }

    /// The space between the frame and what stands in it.
    fn edge(&self) -> Pixels {
        px(if self.pinned { 10. } else { 16. })
    }

    pub(super) fn space(&self) -> Pixels {
        self.space
    }

    /// The height the room has from its head to its composer.
    pub(super) fn set_space(&mut self, space: Pixels, cx: &mut Context<Self>) {
        if (self.space - space).abs() >= px(1.) {
            self.space = space;
            cx.notify();
        }
    }

    /// The rooms in groups that open and close, a round each: an event has one
    /// for every match. What waits on the reader in a closed group is counted
    /// on its heading.
    fn room_list(
        &mut self,
        room: &RoomSnapshot,
        side_by_side: bool,
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> Div {
        // The first round still being played is open, and the open room's.
        let current = room
            .groups
            .iter()
            .position(|group| group.key != GENERAL && !group.settled);
        let groups = room
            .groups
            .iter()
            .enumerate()
            .map(|(index, group)| {
                let open = self.folds.get(&group.key).copied().unwrap_or_else(|| {
                    group.key == GENERAL
                        || Some(index) == current
                        || group
                            .rooms
                            .iter()
                            .any(|held| Some(&held.id) == self.room.as_ref())
                });
                (group, open)
            })
            .collect::<Vec<_>>();
        let room_ids: Rc<Vec<String>> = Rc::new(
            groups
                .iter()
                .filter(|(_, open)| *open)
                .flat_map(|(group, _)| group.rooms.iter().map(|tab| tab.id.clone()))
                .collect(),
        );
        let room_focus: Rc<Vec<FocusHandle>> = Rc::new(
            room_ids
                .iter()
                .map(|id| {
                    self.room_focus
                        .entry(id.clone())
                        .or_insert_with(|| cx.focus_handle())
                        .clone()
                })
                .collect(),
        );
        // Rooms that went away leave handles behind.
        if self.room_focus.len() > room_ids.len() {
            self.room_focus.retain(|id, _| room_ids.contains(id));
        }
        // One Tab stop for the list: the open room, else the first.
        let tab_stop = room_ids
            .iter()
            .position(|id| self.room.as_ref() == Some(id))
            .unwrap_or(0);
        let mut index = 0;
        let several = groups.len() > 1;
        let mut rows = Vec::new();
        for (group, open) in groups {
            if several {
                rows.push(self.room_heading(group, open, room.organiser, colors, cx));
            }
            if !open {
                continue;
            }
            for tab in &group.rooms {
                let row = self.room_row(
                    tab,
                    index,
                    tab_stop,
                    &room_focus,
                    &room_ids,
                    room,
                    colors,
                    cx,
                );
                // Under a heading the rooms hang from a line of their own.
                rows.push(if several {
                    div()
                        .flex_none()
                        .ml(px(14.))
                        .pl(px(6.))
                        .border_l_1()
                        .border_color(colors.border_strong)
                        .child(row)
                        .into_any_element()
                } else {
                    row
                });
                index += 1;
            }
        }
        panel(colors).p_0().rounded(colors.radius("lg")).child(
            div()
                .id("room-tabs")
                .role(Role::TabList)
                .aria_label(t("tournaments.chat.roomsAria"))
                .max_h(if side_by_side {
                    // The organisers stand below.
                    let below = room.organisers.len() as f32 * 28.
                        + if room.prestart { 260. } else { 130. };
                    (self.space - px(below)).max(px(160.))
                } else {
                    px(200.)
                })
                .overflow_y_scrollbar()
                .child(div().flex().flex_col().p(px(6.)).children(rows)),
        )
    }

    fn room_heading(
        &self,
        group: &RoomGroup,
        open: bool,
        organiser: bool,
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hover = colors.text.opacity(0.14);
        let unread = group
            .rooms
            .iter()
            .map(|room| room.unread.max(0))
            .sum::<i32>();
        let named = group.rooms.iter().any(|room| room.mentioned);
        let called = organiser && group.rooms.iter().any(|room| room.needs_organiser);
        let badge = if open {
            None
        } else if named {
            Some(("@".to_owned(), true))
        } else {
            (unread > 0).then(|| (unread.to_string(), false))
        };
        let key = group.key.clone();
        div()
            .id((
                ElementId::from("room-group"),
                SharedString::from(group.key.clone()),
            ))
            .role(Role::Button)
            .aria_expanded(open)
            .aria_label(group.title.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(34.))
            .my(px(2.))
            .px(px(8.))
            .rounded(colors.radius("sm"))
            .bg(colors.text.opacity(0.07))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if group.settled {
                colors.muted
            } else {
                colors.text
            })
            .child(
                crate::theme::icon(if open { "chevronDown" } else { "chevronRight" })
                    .size(px(13.))
                    .flex_none(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(group.title.clone()),
            )
            .when(called && !open, |row| {
                row.child(
                    crate::theme::icon("bell")
                        .size(px(13.))
                        .text_color(colors.color("warn-text")),
                )
            })
            .map(|row| match badge {
                Some((count, named)) => row.child(count_chip(count, named, colors)),
                None => row.child(
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(colors.muted)
                        .child(group.rooms.len().to_string()),
                ),
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.folds.insert(key.clone(), !open);
                cx.notify();
            }))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn room_row(
        &self,
        tab: &ChatRoom,
        index: usize,
        tab_stop: usize,
        room_focus: &Rc<Vec<FocusHandle>>,
        room_ids: &Rc<Vec<String>>,
        room: &RoomSnapshot,
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = match tab.badge() {
            RoomBadge::Mentioned => Some(("@".to_owned(), true)),
            RoomBadge::Unread => Some((tab.unread.to_string(), false)),
            RoomBadge::None => None,
        };
        let called = tab.needs_organiser && room.organiser;
        // The name is cut where the column ends, so the hint has all of it.
        let hint = if called {
            format!("{}\n{}", tab.name, t("tournaments.chat.needsOrganiser"))
        } else if matches!(tab.badge(), RoomBadge::Mentioned) {
            format!("{}\n{}", tab.name, t("tournaments.chat.mentioned"))
        } else {
            tab.name.clone()
        };
        let room_id = tab.id.clone();
        // The heading above has the round and the hint the match's number, so a
        // match room is called by its two sides.
        let name = room_id
            .strip_prefix("match:")
            .and_then(|_| tab.name.split_once(" \u{2014} "))
            .map_or_else(|| tab.name.clone(), |(_, sides)| sides.to_owned());
        let active = self.room.as_ref() == Some(&room_id);
        let hover = colors.surface_hover;
        let ring = colors.accent;
        div()
            .id((ElementId::from("room"), SharedString::from(room_id.clone())))
            .role(Role::Tab)
            .aria_selected(active)
            .aria_label(tab.name.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(30.))
            .px(px(8.))
            .rounded(colors.radius("sm"))
            .border_1()
            .border_color(ring.opacity(0.))
            .cursor_pointer()
            .text_size(px(13.))
            .text_color(if active || tab.unread > 0 || called {
                colors.text
            } else {
                colors.muted
            })
            .when(active, |row| {
                row.bg(colors.accent.opacity(0.16))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!active, |row| row.hover(move |style| style.bg(hover)))
            .focus_visible(move |style| style.border_color(ring))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .when(called, |row| {
                row.child(
                    crate::theme::icon("bell")
                        .size(px(13.))
                        .text_color(colors.color("warn-text")),
                )
            })
            .children(count.map(|(count, named)| count_chip(count, named, colors)))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(hint.clone()).build(window, cx)
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.read(
                    TourneyRead::OpenRoom {
                        tournament_id: this.event.clone(),
                        room_id: room_id.clone(),
                    },
                    cx,
                )
            }))
            .track_focus(&room_focus[index])
            .tab_stop(index == tab_stop)
            .on_key_down({
                let room_focus = room_focus.clone();
                let room_ids = room_ids.clone();
                cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    let Some(next) = list_key_target(event, index, room_ids.len()) else {
                        return;
                    };
                    room_focus[next].focus(window, cx);
                    this.read(
                        TourneyRead::OpenRoom {
                            tournament_id: this.event.clone(),
                            room_id: room_ids[next].clone(),
                        },
                        cx,
                    );
                    cx.stop_propagation();
                })
            })
            .into_any_element()
    }

    fn composer(
        &self,
        active: &ChatRoom,
        room: &RoomSnapshot,
        colors: &Tokens,
        cx: &Context<Self>,
    ) -> Div {
        let Some(input) = &self.input else {
            return stack(colors);
        };
        let text = input.read(cx).value();
        let busy = room.busy || self.sending;
        let label = composer_label(active, room.organiser);
        let suggestions = text.rsplit_once('@').and_then(|(prefix, query)| {
            if !query.chars().any(char::is_whitespace)
                && (prefix.is_empty() || prefix.ends_with(char::is_whitespace))
            {
                Some((prefix, query.to_lowercase()))
            } else {
                None
            }
        });
        stack(colors)
            .children(
                self.drafts
                    .get(&active.id)
                    .and_then(|draft| draft.reply.as_ref())
                    .map(|(_, author, body)| {
                        actions(colors)
                            .flex_nowrap()
                            .text_size(px(12.))
                            .when(!self.pinned, |line| {
                                line.child(
                                    muted(t("tournaments.chat.replyingTo"), colors).flex_none(),
                                )
                            })
                            .child(
                                div()
                                    .flex_none()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(author.clone()),
                            )
                            .child(div().flex_1().min_w_0().truncate().child(body.clone()))
                            .child(
                                crate::controls::button("cancel-reply")
                                    .ghost()
                                    .size(px(24.))
                                    .icon(crate::theme::icon("close").size(px(13.)))
                                    .tooltip(t("tournaments.chat.cancelReply"))
                                    .accessibility_label(t("tournaments.chat.cancelReply"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(draft) = this
                                            .room
                                            .as_ref()
                                            .and_then(|room| this.drafts.get_mut(room))
                                        {
                                            draft.reply = None;
                                        }
                                        cx.notify();
                                    })),
                            )
                    }),
            )
            .child(
                actions(colors)
                    .flex_nowrap()
                    .items_stretch()
                    .child(
                        div()
                            .id("tourney-chat-composer")
                            .flex_1()
                            .min_w_0()
                            .tooltip(|window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(t(
                                    "tournaments.chat.commands",
                                ))
                                .build(window, cx)
                            })
                            .child(
                                Input::new(input)
                                    .min_h(px(38.))
                                    .px(px(12.))
                                    .bg(colors.bg)
                                    .rounded(colors.radius("lg"))
                                    .aria_label(label),
                            ),
                    )
                    .when(!room.organiser, |p| {
                        p.child(
                            crate::controls::button("tourney-chat-ping")
                                .h(px(38.))
                                .map(|bell| {
                                    // The narrow panel has no room for its name.
                                    if self.pinned {
                                        bell.w(px(38.))
                                            .accessibility_label(t("tournaments.chat.ping"))
                                    } else {
                                        bell.px(px(12.)).label(t("tournaments.chat.ping"))
                                    }
                                })
                                .flex_none()
                                .ghost()
                                .text_color(colors.muted)
                                .icon(IconName::Bell)
                                .tooltip(format!(
                                    "{}. {}",
                                    t("tournaments.chat.ping"),
                                    t("tournaments.chat.pingHint")
                                ))
                                .disabled(busy || text.trim().encode_utf16().count() + 11 > 500)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.send(true, window, cx)),
                                ),
                        )
                    })
                    .child(
                        crate::controls::button("tourney-chat-send")
                            .h(px(38.))
                            .map(|send| {
                                if self.pinned {
                                    send.w(px(38.))
                                        .icon(crate::theme::icon("arrowRight").size(px(16.)))
                                        .tooltip(t("tournaments.chat.send"))
                                        .accessibility_label(t("tournaments.chat.send"))
                                } else {
                                    send.px(px(14.)).label(t("tournaments.chat.send"))
                                }
                            })
                            .flex_none()
                            .primary()
                            .disabled(busy || text.trim().is_empty())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.send(false, window, cx)),
                            ),
                    ),
            )
            .children(suggestions.map(|(prefix, query)| {
                actions(colors).children(
                    room.suggestions
                        .iter()
                        .filter(|name| name.to_lowercase().starts_with(&query))
                        .take(6)
                        .enumerate()
                        .map(|(i, name)| {
                            let value = format!("{prefix}@{name} ");
                            let input = input.clone();
                            button(("mention", i), format!("@{name}")).on_click(
                                move |_, window, cx| {
                                    input.update(cx, |input, cx| {
                                        input.set_value(value.clone(), window, cx);
                                        input.focus(window, cx);
                                    });
                                },
                            )
                        }),
                )
            }))
    }

    fn log(
        &self,
        active: &ChatRoom,
        room: &RoomSnapshot,
        found: &[usize],
        colors: &Tokens,
        cx: &Context<Self>,
    ) -> Div {
        let can_post = room.can_post && !active.done;
        let room_id = active.id.clone();
        let posts = self.posts.clone();
        let core = self.core.clone();
        let event = self.event.clone();
        let viewer = room.viewer.to_lowercase();
        let organiser = room.organiser;
        let busy = room.busy;
        let own = cx.weak_entity();
        let palette = colors.clone();
        let highlight = found.get(self.search_index).copied();
        let now = super::super::super::unix_now();
        let organisers = room
            .organisers
            .iter()
            .map(|name| name.to_lowercase())
            .collect::<HashSet<_>>();
        let edge = self.edge();
        let compact = self.pinned;
        let avatars = self.avatars(cx);
        // The name's column: as wide as in the chat, which the reader may have
        // set, and narrower in the panel.
        let (chosen, text_size) = core.read(cx).read(|state| {
            let chat = &state.settings.chat;
            (
                f32::from(chat.sender_width.clamp(64, 300)),
                f32::from(chat.font_size.clamp(11, 24)),
            )
        });
        let sender_width = px(chosen);
        let text_size = px(if self.pinned {
            text_size.min(13.)
        } else {
            text_size
        });
        let gap = px(if self.pinned { 6. } else { 10. });
        let log = crate::scrollbars::variable(
            self.tail.clone(),
            list(self.tail.clone(), move |i, _, cx| {
                let post = &posts[i];
                let mentions =
                    !viewer.is_empty() && post.body.to_lowercase().contains(&format!("@{viewer}"));
                let emphasize = highlights(post, i, highlight, mentions);
                let before = i.checked_sub(1).map(|i| &posts[i]);
                let new_day = starts_day(before, post);
                let follows = !new_day && continues(before, post);
                let group = SharedString::from(format!("tourney-post-{}", post.id));
                let tint = palette.accent;
                let name = post_sender(post);
                // A Discord name is nobody's friend or foe here.
                let ink = if post.from_discord || post.system {
                    palette.text
                } else {
                    nick_color(&core, &post.author, &palette, cx)
                };
                let organises =
                    !post.from_discord && organisers.contains(&post.author.to_lowercase());
                // As the chat has it: who on the left, what they said beside it,
                // when at the right. A follow-up leaves the name out.
                // The panel is too narrow for columns: there the name stands over
                // the text, with the time at its end.
                let picture = avatars
                    .get(&post.author.to_lowercase())
                    .filter(|_| !follows && !post.system && !post.from_discord);
                let avatar = div()
                    .flex_none()
                    .w(px(32.))
                    .h(px(18.))
                    .overflow_hidden()
                    .children(picture.map(|url| crate::avatar::avatar(url.clone(), 32., 18.)));
                let clock = post.at.map(|at| {
                    div()
                        .flex_none()
                        .min_w(px(36.))
                        .text_right()
                        .text_size(px(11.))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(palette.subtle)
                        .child(crate::datetime::time(i64::from(at)))
                });
                let sender = div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ink)
                    .map(|cell| {
                        if compact {
                            cell.flex_1().min_w_0()
                        } else {
                            cell.flex_none().w(sender_width).justify_end()
                        }
                    })
                    .when(!follows && !post.system, |cell| {
                        cell.when(organises, |cell| {
                            cell.child(
                                div()
                                    .id("organiser")
                                    .flex_none()
                                    .role(Role::Image)
                                    .aria_label(t("tournaments.chat.organisersTitle"))
                                    .child(
                                        crate::theme::icon("shield")
                                            .size(px(12.))
                                            .text_color(palette.accent),
                                    )
                                    .tooltip(|window, cx| {
                                        gpui_kit::component::tooltip::Tooltip::new(t(
                                            "tournaments.chat.organisersTitle",
                                        ))
                                        .build(window, cx)
                                    }),
                            )
                        })
                        .child(div().min_w_0().truncate().child(if compact {
                            name.clone()
                        } else {
                            format!("{name}:")
                        }))
                    });
                let quote = post.reply_to.as_ref().map(|quoted| {
                    div()
                        .flex()
                        .gap(px(6.))
                        .mb(px(2.))
                        .pl(px(8.))
                        .min_w_0()
                        .border_l_2()
                        .border_color(palette.border_strong)
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(palette.muted)
                        .child(
                            div()
                                .flex_none()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(quoted.author.clone()),
                        )
                        .child(div().min_w_0().truncate().child(quoted.body.clone()))
                });
                let mut row = div()
                    .id((
                        ElementId::from("tourney-chat-message"),
                        SharedString::from(post.id.clone()),
                    ))
                    .role(Role::ListItem)
                    .aria_label(format!("{name}: {}", post.body))
                    .group(group.clone())
                    .relative()
                    .w_full()
                    .flex()
                    .pl(edge - px(2.))
                    // The scrollbar's strip follows at the right.
                    .pr(px(4.))
                    .pt(px(if follows { 1. } else { 5. }))
                    .pb(px(1.))
                    .text_size(text_size)
                    .line_height(relative(1.5))
                    .border_l_2()
                    .border_color(tint.opacity(0.))
                    .hover({
                        let hover = palette.surface_hover;
                        move |style| style.bg(hover)
                    })
                    .when(emphasize && !post.system, |row| {
                        row.border_color(tint).bg(tint.opacity(0.08))
                    });
                let text = div()
                    .min_w_0()
                    // What the service reports is not somebody talking.
                    .text_color(if post.system { palette.muted } else { ink })
                    .children(quote)
                    .child(
                        SelectableText::new("message-body", post.body.clone())
                            .document_order(i as u64),
                    );
                row = if compact {
                    row.flex_col()
                        .when(!follows && !post.system, |row| {
                            row.child(
                                div()
                                    .flex()
                                    .w_full()
                                    .items_center()
                                    .gap(gap)
                                    .when(picture.is_some(), |line| line.child(avatar))
                                    .child(sender)
                                    .children(clock),
                            )
                        })
                        .child(text.w_full())
                } else {
                    row.items_start()
                        .gap(gap)
                        .child(avatar.mt(px(2.)))
                        .child(sender)
                        .child(text.flex_1())
                        .children(clock.map(|clock| clock.pt(px(2.))))
                };
                if !post.system && (can_post || organiser) {
                    // Out of the way until the pointer is on the message, and
                    // then over the line above it rather than over its text.
                    let tool = |id: &'static str, picture: &str, label: String| {
                        crate::controls::button(id)
                            .ghost()
                            .compact()
                            .size(px(22.))
                            .icon(
                                crate::theme::icon(picture)
                                    .size(px(13.))
                                    .text_color(palette.muted),
                            )
                            .tooltip(label.clone())
                            .accessibility_label(label)
                    };
                    let ask = |question: String, command: TourneyWrite| {
                        let core = core.clone();
                        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                            let core = core.clone();
                            let command = command.clone();
                            shared::ask_confirm(
                                question.clone(),
                                false,
                                window,
                                cx,
                                move |_, cx| {
                                    core.read(cx).dispatch(command.clone());
                                },
                            );
                        }
                    };
                    let mut controls = div()
                        .absolute()
                        .top(px(if i == 0 { 0. } else { -10. }))
                        .right(px(46.))
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .p(px(2.))
                        .rounded(palette.radius("md"))
                        .border_1()
                        .border_color(palette.border)
                        .bg(palette.surface_raised)
                        .opacity(0.)
                        .group_hover(group, |bar| bar.opacity(1.));
                    if can_post {
                        let owner = own.clone();
                        let reply = (
                            post.id.clone(),
                            post.author.clone(),
                            post.body.chars().take(140).collect(),
                        );
                        controls =
                            controls.child(tool("reply", "reply", t("chat.reply.start")).on_click(
                                move |_, window, cx| {
                                    let _ = owner.update(cx, |this, cx| {
                                        if let Some(room) = &this.room {
                                            this.drafts.entry(room.clone()).or_default().reply =
                                                Some(reply.clone());
                                        }
                                        if let Some(input) = &this.input {
                                            input.update(cx, |input, cx| input.focus(window, cx));
                                        }
                                        cx.notify();
                                    });
                                },
                            ));
                    }
                    if organiser {
                        let delete = t("tournaments.chat.deletePost");
                        controls = controls.child(
                            tool("delete", "trash", delete.clone())
                                .disabled(busy)
                                .on_click(ask(
                                    delete,
                                    TourneyWrite::DeleteChatPost {
                                        tournament_id: event.clone(),
                                        room_id: room_id.clone(),
                                        post_id: post.id.clone(),
                                    },
                                )),
                        );
                        if let Some(faf_id) = post.faf_id {
                            let mute = format!("{} · {}", t("tournaments.chat.mute"), post.author);
                            controls = controls.child(
                                tool("mute", "userX", mute.clone())
                                    .disabled(busy)
                                    .on_click(ask(
                                        mute,
                                        TourneyWrite::MuteChat {
                                            tournament_id: event.clone(),
                                            faf_id,
                                            name: post.author.clone(),
                                            muted: true,
                                        },
                                    )),
                            );
                        }
                    }
                    row = row.child(controls);
                }
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .when(i + 1 == posts.len(), |item| item.pb(px(10.)))
                    .children(post.at.filter(|_| new_day).map(|at| {
                        let line = || div().flex_1().h(px(1.)).bg(palette.border);
                        div()
                            .flex()
                            .items_center()
                            .gap(palette.space(3))
                            .px(px(16.))
                            .pt(px(14.))
                            .pb(px(4.))
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.muted)
                            .child(line())
                            .child(present::day(at, now))
                            .child(line())
                    }))
                    .child(row)
                    .into_any_element()
            })
            .size_full(),
        )
        // The time must not run under the scrollbar.
        .with_gutter();
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(
                div()
                    .id("room-log")
                    .size_full()
                    .role(Role::List)
                    .focusable()
                    .overflow_hidden()
                    .child(log),
            )
            // Only while there is something newer out of sight.
            .when(self.tail.is_scrolled_to_end() == Some(false), |log| {
                log.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(px(10.))
                        .flex()
                        .justify_center()
                        .child(
                            button("tourney-chat-latest", t("chat.jumpToLatest"))
                                .h(px(30.))
                                .bg(colors.surface_raised)
                                .icon(IconName::ChevronDown)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.tail.scroll_to_end();
                                    cx.notify();
                                })),
                        ),
                )
            })
    }
}

/// Posts of one author this close together, in seconds, read as one.
const SAME_BREATH: u32 = 300;

/// Whether a post is the first of its day on the player's clock.
fn starts_day(before: Option<&ChatPost>, post: &ChatPost) -> bool {
    let day = |at: u32| {
        let at = crate::datetime::local(i64::from(at));
        (at.year, at.month, at.day)
    };
    let Some(at) = post.at else { return false };
    before
        .and_then(|before| before.at)
        .is_none_or(|before| day(before) != day(at))
}

/// Whether a post goes on under the name above it.
fn continues(before: Option<&ChatPost>, post: &ChatPost) -> bool {
    before.is_some_and(|before| {
        !before.system
            && !post.system
            && post.reply_to.is_none()
            && before.from_discord == post.from_discord
            && before.author == post.author
            && before
                .at
                .zip(post.at)
                .is_some_and(|(earlier, later)| later.saturating_sub(earlier) < SAME_BREATH)
    })
}

fn splice_posts(list: &ListState, old: &[ChatPost], posts: &[ChatPost]) {
    if posts == old {
        return;
    }
    // A capped service log can drop its first messages while adding at the tail.
    let keep_tail = list.is_scrolled_to_end().unwrap_or(true);
    let dropped = posts
        .first()
        .and_then(|first| old.iter().position(|post| post.id == first.id))
        .unwrap_or(0);
    if dropped > 0 {
        list.splice(0..dropped, 0);
    }
    let old = &old[dropped..];
    let start = posts.iter().zip(old).take_while(|(a, b)| a == b).count();
    let end = posts[start..]
        .iter()
        .rev()
        .zip(old[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    list.splice(start..old.len() - end, posts.len() - start - end);
    if keep_tail {
        list.scroll_to_end();
    }
}

fn highlights(post: &ChatPost, index: usize, search_match: Option<usize>, mentioned: bool) -> bool {
    search_match == Some(index) || mentioned || post.everyone || post.system
}

/// The name a post is shown under, as the web's `postSender`: a message from
/// the Discord channel the room is linked with carries a Discord name, which
/// can be anybody's, so it is marked and never reads as the FAF player of
/// that name.
fn post_sender(post: &ChatPost) -> String {
    if post.from_discord {
        format!("{} [Discord]", post.author)
    } else {
        post.author.clone()
    }
}

#[cfg(test)]
mod tests {
    use faf_domain::state::tourney::ChatPost;
    use gpui_kit::{px, ListAlignment, ListState};

    use super::splice_posts;

    #[test]
    fn tournament_chat_splices_capped_and_edited_room_history() {
        let post = |id: &str, body: &str| ChatPost {
            id: id.into(),
            author: String::new(),
            faf_id: None,
            body: body.into(),
            at: None,
            system: false,
            reply_to: None,
            everyone: false,
            from_discord: false,
        };
        let old = vec![post("a", "One"), post("b", "Two"), post("c", "Three")];
        let list = ListState::new(old.len(), ListAlignment::Bottom, px(360.));
        let current = vec![post("b", "Two"), post("c", "Edited"), post("d", "Four")];
        splice_posts(&list, &old, &current);
        assert_eq!(list.item_count(), 3);
        splice_posts(&list, &current, &[]);
        assert_eq!(list.item_count(), 0);
    }
}
