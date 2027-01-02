//! The player card, a port of `ui/src/features/player-card/PlayerCardModal.tsx`:
//! a dialog with the player's identity and actions, the section tabs, and the
//! profile search at the end of the tab strip.
//!
//! Any view opens it with [`open`]. The card lives in the window's dialog
//! layer, so it shows over whichever tab is active. Opening it again while it
//! is shown swaps the profile instead of stacking a second dialog.
//!
//! Each tab draws from the snapshot of
//! `AppState::player_card` held here (`PlayerCard::card`), plus its own state
//! struct on `PlayerCard`. Other slices are read at render with
//! [`PlayerCard::read`]; the card re-renders when any of them changes.

mod achievements;
mod chart;
mod clan;
mod maps;
mod overview;
pub(crate) mod parts;
mod ratings;
mod results;
mod statistics;
pub(crate) use statistics::faction_mark;

use crate::menu::AccessibleMenu;
use std::rc::Rc;
use std::time::Duration;

use faf_domain::state::*;
use faf_domain::AppState;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, IconName, Selectable, Sizable, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_args};
use crate::theme::tokens;
use crate::views::leaderboard::format;
use crate::views::player_menu::PlayerMenu;
use parts::tip;

/// The card's sections, with gameplay before account details.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardTab {
    Overview,
    Ratings,
    Results,
    Maps,
    Performance,
    Activity,
    Achievements,
    Names,
    Clan,
}

const TABS: [(CardTab, &str); 9] = [
    (CardTab::Overview, "playerCard.tab.overview"),
    (CardTab::Ratings, "playerCard.tab.ratings"),
    (CardTab::Results, "playerCard.tab.results"),
    (CardTab::Maps, "playerCard.tab.maps"),
    (CardTab::Performance, "playerCard.stats.viewPerformance"),
    (CardTab::Activity, "playerCard.stats.viewActivity"),
    (CardTab::Achievements, "playerCard.tab.achievements"),
    (CardTab::Names, "playerCard.tab.names"),
    (CardTab::Clan, "playerCard.tab.clan"),
];

/// The card on screen, if any. Weak, so a closed card is dropped with its
/// dialog.
struct OpenCard(WeakEntity<PlayerCard>);

impl Global for OpenCard {}

/// Open the player card for `login` (and `player_id` when known) on `tab`
/// (Overview when `None`). Safe to call from any view.
pub fn open(
    core: &Entity<Core>,
    player_id: Option<i32>,
    login: impl Into<String>,
    tab: Option<CardTab>,
    window: &mut Window,
    cx: &mut App,
) {
    core.read(cx).dispatch(PlayerCardCommand::Open {
        player_id,
        login: login.into(),
    });
    let shown = cx
        .try_global::<OpenCard>()
        .and_then(|open| open.0.upgrade())
        .filter(|card| !card.read(cx).closed);
    if let Some(card) = shown {
        card.update(cx, |card, cx| {
            card.pending_tab = tab;
            cx.notify();
        });
        return;
    }
    let card = cx.new(|cx| PlayerCard::new(core.clone(), tab, window, cx));
    cx.set_global(OpenCard(card.downgrade()));
    let radius = tokens(cx).radius("xl");
    window.open_dialog(cx, move |dialog, window, _| {
        let on_close = card.clone();
        // Dialog::child adds an automatic scroll area. Use the plain content
        // slot so only the tab body consumes wheel events and the header stays put.
        let content_card = card.clone();
        let viewport = window.viewport_size();
        dialog
            .width(px((f32::from(viewport.width) - 48.).min(1180.)))
            .h((viewport.height - px(32.)).clamp(px(1.), px(1120.)))
            .centered()
            .p(px(0.))
            .rounded(radius)
            .on_close(move |_, _, cx| on_close.update(cx, |card, cx| card.closed(cx)))
            .content(move |body, _, _| body.min_h_0().child(content_card.clone()))
    });
}

/// The width a tab has inside the card: the dialog (`min(1180px, 100vw -
/// 48px)`) less the content's 16 px padding on both sides.
pub(super) fn content_width(window: &Window) -> f32 {
    (f32::from(window.viewport_size().width) - 48.).min(1180.) - 32.
}

/// How many columns `repeat(auto-fill, minmax(min, 1fr))` makes across the
/// tab with `gap` between them.
pub(super) fn fill_columns(window: &Window, min: f32, gap: f32) -> usize {
    (((content_width(window) + gap) / (min + gap)).floor() as usize).max(1)
}

/// What the profile search lists: an online player or an API match.
struct Suggestion {
    id: i32,
    login: String,
    country: String,
    clan: String,
    former_name: Option<String>,
}

/// Which player's game history scan was asked for, and whether the whole
/// history was (`usePlayerHistory.ts`). The scan is the most expensive thing a
/// profile loads, so it is asked for only when the state holds somebody
/// else's, or the last attempt failed, once per visit to a history tab.
#[derive(Default)]
struct HistoryScan {
    requested_for: Option<i32>,
    full_for: Option<i32>,
    visit: Option<(CardTab, i32)>,
}

/// What the card shows of the other players and the lobby, whose events come
/// many times a minute and are mostly about somebody else.
#[derive(Default, PartialEq)]
struct Surroundings {
    /// The player as the lobby knows them.
    known: Option<PlayerProfile>,
    presence: Option<(bool, String)>,
    avatar_selection: AvatarListStatus,
    /// These two colour every name on the Clan tab too.
    friends: Vec<String>,
    foes: Vec<String>,
}

impl Surroundings {
    fn read(state: &AppState, profile: Option<&PlayerCardProfile>) -> Self {
        Self {
            known: profile.and_then(|profile| {
                state
                    .social
                    .players
                    .iter()
                    .find(|player| player.id == profile.player_id)
                    .or_else(|| state.social.player(&profile.login))
                    .cloned()
            }),
            presence: profile.and_then(|profile| presence(state, &profile.login)),
            avatar_selection: state.lobby.avatar_selection_status,
            friends: state.social.friends.clone(),
            foes: state.social.foes.clone(),
        }
    }
}

/// The dialog does not use party placements or the matchmaker panel. Keep
/// the large histories across unrelated changes such as search suggestions.
#[derive(Default)]
struct CardSnapshot {
    open: bool,
    requested_login: String,
    profile_status: PlayerCardStatus,
    profile_error: String,
    history: Vec<RatingHistoryPoint>,
    history_maximum: Option<RatingHistoryPoint>,
    history_status: PlayerCardStatus,
    history_error: String,
    map_stats: Option<PlayerMapStats>,
    map_stats_status: PlayerCardStatus,
    map_stats_error: String,
    account_lookup: AccountLookup,
}

impl CardSnapshot {
    fn sync(&mut self, source: &PlayerCardState) -> bool {
        fn update<T: Clone + PartialEq>(field: &mut T, value: &T, changed: &mut bool) {
            if field != value {
                field.clone_from(value);
                *changed = true;
            }
        }
        let mut changed = false;
        update(&mut self.open, &source.open, &mut changed);
        update(
            &mut self.requested_login,
            &source.requested_login,
            &mut changed,
        );
        update(
            &mut self.profile_status,
            &source.profile_status,
            &mut changed,
        );
        update(&mut self.profile_error, &source.profile_error, &mut changed);
        update(&mut self.history, &source.history, &mut changed);
        update(
            &mut self.history_maximum,
            &source.history_maximum,
            &mut changed,
        );
        update(
            &mut self.history_status,
            &source.history_status,
            &mut changed,
        );
        update(&mut self.history_error, &source.history_error, &mut changed);
        update(&mut self.map_stats, &source.map_stats, &mut changed);
        update(
            &mut self.map_stats_status,
            &source.map_stats_status,
            &mut changed,
        );
        update(
            &mut self.map_stats_error,
            &source.map_stats_error,
            &mut changed,
        );
        update(
            &mut self.account_lookup,
            &source.account_lookup,
            &mut changed,
        );
        changed
    }
}

pub struct PlayerCard {
    core: Entity<Core>,
    card: CardSnapshot,
    /// The loaded profile, shared so a tab can hold it while borrowing the
    /// card mutably.
    profile: Option<Rc<PlayerCardProfile>>,
    surroundings: Surroundings,
    tab: CardTab,
    /// The tab the next loaded profile opens on (`takePlayerCardTab`).
    pending_tab: Option<CardTab>,
    /// The player the tab and the per-tab state were chosen for.
    tab_for: Option<i32>,
    /// The queue the Ratings tab shows.
    rating_id: Option<i32>,
    copied: bool,
    closed: bool,
    scan: HistoryScan,
    lookup: Entity<InputState>,
    lookup_open: bool,
    lookup_active: usize,
    lookup_task: Option<Task<()>>,
    tab_focus: Vec<FocusHandle>,
    body_scroll: ScrollHandle,
    overview: overview::State,
    ratings: ratings::State,
    results: results::State,
    maps: maps::State,
    statistics: statistics::State,
    achievements: achievements::State,
    clan: clan::State,
    _subscriptions: [Subscription; 2],
}

impl PlayerCard {
    fn new(
        core: Entity<Core>,
        tab: Option<CardTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let lookup = cx
            .new(|cx| InputState::new(window, cx).placeholder(t("playerCard.lookup.placeholder")));
        let lookup_subscription =
            cx.subscribe_in(&lookup, window, |this, _, event, _, cx| match event {
                InputEvent::Change => this.lookup_changed(cx),
                InputEvent::PressEnter { .. } => this.lookup_enter(cx),
                InputEvent::Focus => {
                    this.lookup_open = !this.lookup_query(cx).is_empty();
                    cx.notify();
                }
                _ => {}
            });
        let core_subscription = cx.subscribe_in(
            &core,
            window,
            |this, _, event: &StateChanged, window, cx| this.refresh(event, window, cx),
        );
        let mut card = Self {
            core,
            card: CardSnapshot::default(),
            profile: None,
            surroundings: Surroundings::default(),
            tab: CardTab::Overview,
            pending_tab: tab,
            tab_for: None,
            rating_id: None,
            copied: false,
            closed: false,
            scan: HistoryScan::default(),
            lookup,
            lookup_open: false,
            lookup_active: 0,
            lookup_task: None,
            body_scroll: ScrollHandle::default(),
            tab_focus: TABS.iter().map(|_| cx.focus_handle()).collect(),
            overview: Default::default(),
            ratings: Default::default(),
            results: Default::default(),
            maps: Default::default(),
            statistics: Default::default(),
            achievements: Default::default(),
            clan: Default::default(),
            _subscriptions: [lookup_subscription, core_subscription],
        };
        card.refresh(&StateChanged([Slice::All].into()), window, cx);
        card
    }

    fn refresh(&mut self, event: &StateChanged, window: &mut Window, cx: &mut Context<Self>) {
        let own = event.touches(Slice::PlayerCard);
        let others = [Slice::Auth, Slice::Maps, Slice::Clan, Slice::Settings]
            .into_iter()
            .any(|slice| event.touches(slice));
        let around = event.touches(Slice::Social) || event.touches(Slice::Lobby);
        if !own && !others && !around {
            return;
        }
        if own {
            let was_open = self.card.open;
            let (changed, profile_changed) = self.core.read(cx).read(|state| {
                let source = &state.player_card;
                let changed = self.card.sync(source);
                let profile_changed = self.profile.as_deref() != source.profile.as_ref();
                if profile_changed {
                    self.profile = source.profile.clone().map(Rc::new);
                }
                (changed, profile_changed)
            });
            if !changed && !profile_changed && !others && !around {
                return;
            }
            if profile_changed {
                self.profile_changed();
            }
            if was_open && !self.card.open && !self.closed {
                self.closed = true;
                window.close_dialog(cx);
            }
        }
        let surroundings = self.read(cx, |state| {
            Surroundings::read(state, self.profile.as_deref())
        });
        // The open lookup lists every player who is online.
        if own || others || self.lookup_open || surroundings != self.surroundings {
            self.surroundings = surroundings;
            cx.notify();
        }
    }

    /// A new profile: its tab (Overview unless the opener asked for one), its
    /// first queue, and fresh per-tab state.
    fn profile_changed(&mut self) {
        let Some(profile) = self.profile.clone() else {
            return;
        };
        if self.tab_for == Some(profile.player_id) && self.pending_tab.is_none() {
            return;
        }
        self.tab = self.pending_tab.take().unwrap_or(CardTab::Overview);
        self.body_scroll = ScrollHandle::default();
        self.tab_for = Some(profile.player_id);
        self.rating_id = profile.ratings.first().map(|rating| rating.leaderboard_id);
        self.copied = false;
        self.scan.visit = None;
        self.overview = Default::default();
        self.ratings = Default::default();
        self.results = Default::default();
        self.maps = Default::default();
        self.statistics = Default::default();
        self.achievements = Default::default();
        self.clan = Default::default();
    }

    fn closed(&mut self, cx: &mut Context<Self>) {
        if !self.closed {
            self.closed = true;
            if self.card.open {
                self.send(PlayerCardCommand::Close, cx);
            }
        }
    }

    /// Send a command to the core.
    pub(super) fn send(&self, command: impl Into<faf_domain::AppCommand>, cx: &App) {
        self.core.read(cx).dispatch(command);
    }

    /// Read any part of the state at render.
    pub(super) fn read<R>(&self, cx: &App, read: impl FnOnce(&AppState) -> R) -> R {
        self.core.read(cx).read(read)
    }

    /// Switch to another section of the card.
    pub(super) fn select_tab(&mut self, tab: CardTab, cx: &mut Context<Self>) {
        if self.tab != tab {
            self.body_scroll = ScrollHandle::default();
            self.tab = tab;
        }
        cx.notify();
    }

    /// Show the rating history of `leaderboard_id` (the Overview's queue tiles).
    pub(super) fn open_history(&mut self, leaderboard_id: i32, cx: &mut Context<Self>) {
        self.rating_id = Some(leaderboard_id);
        self.select_tab(CardTab::Ratings, cx);
    }

    /// The core handle, for opening another view's dialogs from a tab.
    pub(super) fn core(&self) -> &Entity<Core> {
        &self.core
    }

    // ---- Game history shared by Results, Maps, Performance, Activity and Overview.

    /// Ask for `player_id`'s scan once per visit to `tab`, unless the state
    /// already holds it or it is loading.
    pub(super) fn ensure_history(&mut self, tab: CardTab, player_id: i32, cx: &mut Context<Self>) {
        if self.scan.visit == Some((tab, player_id)) {
            return;
        }
        self.scan.visit = Some((tab, player_id));
        let held = self.scan.requested_for == Some(player_id)
            && match self.card.map_stats_status {
                PlayerCardStatus::Loading => true,
                PlayerCardStatus::Ready => self
                    .card
                    .map_stats
                    .as_ref()
                    .is_some_and(|stats| stats.player_id == player_id),
                _ => false,
            };
        if !held {
            self.request_scan(player_id, cx);
        }
    }

    fn request_scan(&mut self, player_id: i32, cx: &App) {
        self.scan.requested_for = Some(player_id);
        let full = self.scan.full_for == Some(player_id);
        self.send(PlayerCardCommand::LoadMapStats { player_id, full }, cx);
    }

    /// Scan the whole history rather than the recent games.
    pub(super) fn load_full_history(&mut self, player_id: i32, cx: &mut Context<Self>) {
        self.scan.full_for = Some(player_id);
        self.request_scan(player_id, cx);
        cx.notify();
    }

    /// The same scan again, the whole history if that is what failed.
    pub(super) fn retry_history(&mut self, player_id: i32, cx: &mut Context<Self>) {
        self.request_scan(player_id, cx);
        cx.notify();
    }

    /// Whether the whole history is what was asked for.
    pub(super) fn history_full(&self, player_id: i32) -> bool {
        self.scan.full_for == Some(player_id)
    }

    /// The scan in the state, when it belongs to `player_id`.
    pub(super) fn history(&self, player_id: i32) -> Option<&PlayerMapStats> {
        self.card
            .map_stats
            .as_ref()
            .filter(|stats| stats.player_id == player_id)
    }

    // ---- Actions in the header.

    /// Open a private conversation with `login` in Chat and close the card.
    pub(super) fn message_player(
        &mut self,
        login: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.send(
            ChatCommand::JoinChannel {
                channel: login.clone(),
            },
            cx,
        );
        self.send(ChatCommand::SelectChannel { channel: login }, cx);
        self.send(NavCommand::Select { tab: Tab::Chat }, cx);
        self.close(window, cx);
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.closed(cx);
        window.close_dialog(cx);
    }

    fn browse_replays(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(profile) = &self.profile {
            crate::views::replays::search_vault(
                &self.core,
                ReplayQuery {
                    player: profile.login.clone(),
                    exact_player: true,
                    ..Default::default()
                },
                cx,
            );
        }
        self.close(window, cx);
    }

    fn copy_name(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = &self.profile else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(profile.login.clone()));
        self.copied = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1_500))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            });
        })
        .detach();
    }

    // ---- Profile search.

    fn lookup_query(&self, cx: &App) -> String {
        self.lookup.read(cx).value().trim().to_string()
    }

    fn lookup_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.lookup_query(cx);
        self.lookup_open = !query.is_empty();
        self.lookup_active = 0;
        self.lookup_task = (query.chars().count() >= 3).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.send(PlayerCardCommand::LookUpAccounts { query }, cx);
                });
            })
        });
        cx.notify();
    }

    fn suggestions(&self, cx: &App) -> Vec<Suggestion> {
        let query = self.lookup_query(cx);
        let needle = query.to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        self.read(cx, |state| {
            let players = &state.social.players;
            let mut online: Vec<&PlayerProfile> = players
                .iter()
                .filter(|player| player.login.to_lowercase().contains(&needle))
                .collect();
            online.sort_by(|a, b| {
                let a_starts = a.login.to_lowercase().starts_with(&needle);
                let b_starts = b.login.to_lowercase().starts_with(&needle);
                b_starts
                    .cmp(&a_starts)
                    .then_with(|| a.login.to_lowercase().cmp(&b.login.to_lowercase()))
            });
            let mut list: Vec<Suggestion> = online
                .into_iter()
                .take(8)
                .map(|player| Suggestion {
                    id: player.id,
                    login: player.login.clone(),
                    country: player.country.clone(),
                    clan: player.clan.clone(),
                    former_name: None,
                })
                .collect();
            if self.card.account_lookup.query == query {
                for found in &self.card.account_lookup.matches {
                    if list.iter().any(|entry| entry.id == found.player_id) {
                        continue;
                    }
                    let known = players.iter().find(|player| player.id == found.player_id);
                    list.push(Suggestion {
                        id: found.player_id,
                        login: found.login.clone(),
                        country: known.map(|p| p.country.clone()).unwrap_or_default(),
                        clan: known.map(|p| p.clan.clone()).unwrap_or_default(),
                        former_name: found.former_name.clone(),
                    });
                }
            }
            list.truncate(58);
            list
        })
    }

    fn lookup_enter(&mut self, cx: &mut Context<Self>) {
        let query = self.lookup_query(cx);
        let suggestions = self.suggestions(cx);
        if self.lookup_open {
            if let Some(chosen) = suggestions.get(self.lookup_active) {
                let (id, login) = (chosen.id, chosen.login.clone());
                return self.lookup_select(Some(id), login, cx);
            }
        }
        if !query.is_empty() {
            self.lookup_select(None, query, cx);
        }
    }

    fn lookup_select(&mut self, player_id: Option<i32>, login: String, cx: &mut Context<Self>) {
        self.lookup_open = false;
        self.lookup_task = None;
        self.send(PlayerCardCommand::Open { player_id, login }, cx);
        cx.notify();
    }

    fn lookup_move(&mut self, step: isize, cx: &mut Context<Self>) {
        let count = self.suggestions(cx).len();
        if count == 0 {
            return;
        }
        self.lookup_open = true;
        self.lookup_active =
            (self.lookup_active as isize + step).rem_euclid(count as isize) as usize;
        cx.notify();
    }

    // ---- Drawing.

    fn hero(
        &self,
        profile: Option<&PlayerCardProfile>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let display_name = profile
            .map(|profile| profile.login.clone())
            .filter(|name| !name.is_empty())
            .or_else(|| Some(self.card.requested_login.clone()).filter(|name| !name.is_empty()))
            .unwrap_or_else(|| t("playerCard.fallbackName"));
        let Surroundings {
            known, presence, ..
        } = &self.surroundings;
        let (me, friend) = self.read(cx, |state| {
            let me = state.auth.player.as_ref().map(|player| player.id);
            let friend = profile.is_some_and(|profile| state.social.is_friend(&profile.login));
            (me, friend)
        });
        let is_me = profile.is_some_and(|profile| me == Some(profile.player_id));
        let name_color = self.read(cx, |state| {
            crate::views::replays::roster::player_name_color(state, &display_name, &colors)
        });
        let worn = profile.and_then(|profile| {
            profile
                .avatars
                .iter()
                .find(|avatar| avatar.selected && !avatar.url.is_empty())
        });
        let avatar_url = worn
            .map(|avatar| avatar.url.clone())
            .or_else(|| known.as_ref().map(|player| player.avatar_url.clone()))
            .unwrap_or_default();
        let avatar_name = worn
            .map(|avatar| avatar.tooltip.clone())
            .or_else(|| known.as_ref().map(|player| player.avatar_tooltip.clone()))
            .unwrap_or_default();
        let country = profile
            .map(|profile| profile.country.clone())
            .filter(|country| !country.is_empty())
            .or_else(|| known.as_ref().map(|player| player.country.clone()))
            .unwrap_or_default();

        let copy_label = t(if self.copied {
            "leaderboard.player.copied"
        } else {
            "playerCard.action.copyName"
        });
        let name_row = div()
            .flex()
            .items_center()
            .gap(colors.space(2))
            .min_w_0()
            .when(!avatar_url.is_empty(), |this| {
                this.child(
                    div()
                        .id("player-card-avatar")
                        .child(crate::avatar::avatar(avatar_url.clone(), 40., 20.))
                        .when(!avatar_name.is_empty(), |this| {
                            this.tooltip(tip(avatar_name.clone()))
                        }),
                )
            })
            .when_some(profile.and_then(|p| p.clan.clone()), |this, clan| {
                this.child(
                    div()
                        .id("player-card-clan-tag")
                        .role(Role::Button)
                        .aria_label(t_args("playerCard.hero.openClan", &[("name", &clan.name)]))
                        .flex_none()
                        .rounded(colors.radius("sm"))
                        .text_size(px(24.))
                        .line_height(relative(1.2))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.muted)
                        .cursor_pointer()
                        .hover(|style| style.text_color(colors.text))
                        .tooltip(tip(t_args(
                            "playerCard.hero.openClan",
                            &[("name", &clan.name)],
                        )))
                        .on_click(cx.listener(|card, _, _, cx| card.select_tab(CardTab::Clan, cx)))
                        .child(format!("[{}]", clan.tag)),
                )
            })
            .child(
                div()
                    .min_w_0()
                    .text_size(px(24.))
                    .line_height(relative(1.2))
                    .font_weight(FontWeight(650.))
                    .text_color(name_color)
                    .truncate()
                    .child(display_name),
            )
            .when(profile.is_some(), |this| {
                this.child(
                    crate::controls::button("player-card-copy")
                        .ghost()
                        .size(px(26.))
                        .text_color(colors.subtle)
                        .icon(
                            crate::theme::icon(if self.copied { "check" } else { "copy" })
                                .size(px(14.)),
                        )
                        .accessibility_label(copy_label.clone())
                        .tooltip(copy_label)
                        .on_click(cx.listener(|card, _, _, cx| card.copy_name(cx))),
                )
            });

        let meta = profile.map(|profile| {
            let mut items: Vec<AnyElement> = Vec::new();
            if !country.is_empty() {
                // The flag and the country's name, as the web's `countryLabel`.
                items.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .children(crate::flags::flag(&country).map(|flag| {
                            img(flag)
                                .size(px(16.))
                                .flex_none()
                                .object_fit(ObjectFit::Contain)
                        }))
                        .child(crate::countries::country_label(&country))
                        .into_any_element(),
                );
            }
            if !profile.registered_at.is_empty() {
                // The month and the year, as the web's `{ year, month: "long" }`;
                // the full date on hover.
                let since = crate::datetime::parse_instant(&profile.registered_at)
                    .map(|at| {
                        let local = crate::datetime::local(at);
                        crate::datetime::month_title(local.year, local.month)
                    })
                    .unwrap_or_else(|| format::date(&profile.registered_at));
                let exact = crate::datetime::short_date_time_of(&profile.registered_at, "");
                items.push(
                    div()
                        .id("player-card-member-since")
                        .child(t_args("playerCard.hero.memberSince", &[("date", &since)]))
                        .when(!exact.is_empty(), |this| this.tooltip(tip(exact)))
                        .into_any_element(),
                );
            }
            if let Some((playing, title)) = presence {
                items.push(
                    div()
                        .id("player-card-presence")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_color(colors.text)
                        .child(div().size(px(7.)).rounded_full().bg(if *playing {
                            colors.ok
                        } else {
                            colors.warn
                        }))
                        .child(t(if *playing {
                            "playerCard.presence.playing"
                        } else {
                            "playerCard.presence.lobby"
                        }))
                        .when(!title.is_empty(), |this| this.tooltip(tip(title.clone())))
                        .into_any_element(),
                );
            }
            if is_me {
                items.push(
                    div()
                        .text_color(colors.text)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(crate::i18n::label("playerCard.hero.you"))
                        .into_any_element(),
                );
            }
            // `.player-card-meta`: one quiet line, a hairline between facts.
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_y(px(4.))
                .text_size(px(12.))
                .line_height(relative(1.2))
                .text_color(colors.muted)
                .children(items.into_iter().enumerate().map(|(index, item)| {
                    div()
                        .flex()
                        .items_center()
                        .when(index > 0, |this| {
                            this.px(colors.space(3))
                                .border_l_1()
                                .border_color(colors.border_strong)
                        })
                        .when(index == 0, |this| this.pr(colors.space(3)))
                        .child(item)
                }))
        });

        let actions = profile.map(|profile| {
            let login = profile.login.clone();
            let player_id = profile.player_id;
            // `.player-card-actions`: the main action last, each button with
            // the web's 15 px icon.
            let mut row = div().flex().items_center().gap(colors.space(2)).child(
                crate::controls::button("player-card-replays")
                    .icon(crate::theme::icon("replays").size(px(15.)))
                    .label(crate::i18n::label("playerCard.action.replays"))
                    .on_click(cx.listener(|card, _, window, cx| card.browse_replays(window, cx))),
            );
            if !is_me {
                let friend_login = login.clone();
                row = row
                    .child(
                        crate::controls::button("player-card-friend")
                            .selected(friend)
                            .icon(
                                crate::theme::icon(if friend { "check" } else { "plus" })
                                    .size(px(15.)),
                            )
                            .label(t(if friend {
                                "playerCard.action.friend"
                            } else {
                                "playerCard.action.addFriend"
                            }))
                            .on_click(cx.listener(move |card, _, _, cx| {
                                card.send(
                                    SocialCommand::SetRelation {
                                        player_id,
                                        login: friend_login.clone(),
                                        relation: Relation::Friend,
                                        member: !friend,
                                    },
                                    cx,
                                );
                            })),
                    )
                    .child(self.more_menu(player_id, login.clone()))
                    .child(
                        crate::controls::button("player-card-message")
                            .primary()
                            .icon(crate::theme::icon("chat").size(px(15.)))
                            .label(crate::i18n::label("playerCard.action.message"))
                            .on_click(cx.listener(move |card, _, window, cx| {
                                card.message_player(login.clone(), window, cx);
                            })),
                    );
            }
            row
        });

        // `.player-card-hero`: who on the left, what to do on the right, on
        // the raised ground; the right padding leaves the close button its
        // corner.
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(colors.space(4))
            .gap_y(colors.space(3))
            .pt(px(20.))
            .pr(px(56.))
            .pb(px(16.))
            .pl(colors.space(4))
            .bg(colors.surface_raised)
            .border_b_1()
            .border_color(colors.border)
            .child(
                div()
                    .flex_1()
                    .min_w(px(320.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(name_row)
                    .children(meta),
            )
            .children(actions.map(|row| row.flex_wrap().justify_end()))
    }

    /// Everything else the player menu offers, behind one button.
    fn more_menu(&self, player_id: i32, login: String) -> impl IntoElement {
        let core = self.core.clone();
        // The word first and the chevron after it, the size of the buttons
        // beside it.
        crate::controls::button("player-card-more")
            .label(crate::i18n::label("playerCard.action.more"))
            .child(crate::theme::icon("chevronDown").size(px(14.)))
            .accessible_menu(move |menu, _, cx| {
                PlayerMenu::new(&core, login.clone())
                    .id(Some(player_id))
                    .leaving(|window, cx| window.close_dialog(cx))
                    .on_profile()
                    .build(menu, cx)
            })
    }

    fn tabs(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = tokens(cx).clone();
        div()
            .id("player-card-tabs")
            .role(Role::TabList)
            .aria_label(crate::i18n::label("playerCard.sections.aria"))
            .flex()
            // The web `.section-tabs` gap between tabs.
            .gap(px(4.))
            .flex_1()
            .min_w_0()
            .flex_wrap()
            .children(TABS.iter().enumerate().map(|(index, &(tab, key))| {
                let active = self.tab == tab;
                let focus = self.tab_focus[index].clone().tab_stop(active);
                let next_focus = self.tab_focus.clone();
                div()
                    .id(("player-card-tab", index))
                    .role(Role::Tab)
                    .aria_label(t(key))
                    .aria_selected(active)
                    .track_focus(&focus)
                    .flex_none()
                    .flex()
                    .items_center()
                    .px(px(10.))
                    .when(index == 0, |tab| tab.pl_0())
                    .h(px(42.))
                    .mb(px(-1.))
                    .text_size(px(13.))
                    .font_weight(FontWeight(550.))
                    .border_b_2()
                    .border_color(if active {
                        colors.text
                    } else {
                        colors.text.opacity(0.)
                    })
                    .text_color(if active { colors.text } else { colors.muted })
                    .hover(|style| style.text_color(colors.text))
                    .focus_visible(|style| style.bg(colors.surface_hover))
                    .cursor_pointer()
                    .on_click(cx.listener(move |card, _, _, cx| card.select_tab(tab, cx)))
                    .on_key_down(cx.listener(move |card, event: &KeyDownEvent, window, cx| {
                        let Some(next) = crate::tab_keys::tab_key_target(event, index, TABS.len())
                        else {
                            return;
                        };
                        next_focus[next].focus(window, cx);
                        card.select_tab(TABS[next].0, cx);
                        cx.stop_propagation();
                    }))
                    .child(t(key))
            }))
    }

    fn lookup_field(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let suggestions = if self.lookup_open {
            self.suggestions(cx)
        } else {
            Vec::new()
        };
        let active = self.lookup_active.min(suggestions.len().saturating_sub(1));
        let clear = !self.lookup.read(cx).value().is_empty();
        let field_width = px(260.);
        div()
            .id("player-card-lookup")
            // `.player-card-nav > .player-card-lookup-wrap`: `flex: 0 1 260px`,
            // never under 180 px.
            .relative()
            .w(field_width)
            .flex_shrink(1.)
            .min_w(px(180.))
            .capture_key_down(cx.listener(|card, event: &KeyDownEvent, _, cx| {
                match event.keystroke.key.as_str() {
                    "down" => card.lookup_move(1, cx),
                    "up" => card.lookup_move(-1, cx),
                    "escape" if card.lookup_open => {
                        card.lookup_open = false;
                        cx.notify();
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(
                // `.player-card-nav .player-card-lookup-field`: 30 px in the
                // tab strip.
                Input::new(&self.lookup)
                    .small()
                    .min_h(px(30.))
                    .gap(px(8.))
                    .bg(colors.surface)
                    .border_color(colors.border_strong)
                    .rounded(colors.radius("md"))
                    .prefix(
                        Icon::new(IconName::Search)
                            .size(px(14.))
                            .text_color(colors.muted),
                    )
                    .when(clear, |input| {
                        let label = t("playerCard.clearSearch");
                        input.suffix(
                            crate::controls::button("player-card-lookup-clear")
                                .ghost()
                                .small()
                                .size(px(22.))
                                .icon(crate::theme::icon("close").size(px(12.)))
                                .accessibility_label(label.clone())
                                .tooltip(label)
                                .on_click(cx.listener(|card, _, window, cx| {
                                    card.lookup_open = false;
                                    card.lookup_active = 0;
                                    card.lookup_task = None;
                                    card.lookup.update(cx, |input, cx| {
                                        input.set_value("", window, cx);
                                        input.focus(window, cx);
                                    });
                                    cx.notify();
                                })),
                        )
                    })
                    .aria_label(crate::i18n::label("playerCard.lookup.label")),
            )
            .when(!suggestions.is_empty(), |this| {
                // Above the card's own dialog, which is drawn deferred too.
                this.child(
                    deferred(
                        anchored().snap_to_window().child(crate::scrollbars::panel(
                            div()
                                .id("player-card-suggestions")
                                .role(Role::ListBox)
                                // `.player-card-suggestions`: as wide as the
                                // field, 4 px under it.
                                .mt(px(34.))
                                .w(field_width)
                                .max_h(px(240.))
                                .overflow_y_scroll()
                                .occlude()
                                .bg(colors.surface_raised)
                                .border_1()
                                .border_color(colors.border_strong)
                                .rounded(colors.radius("md"))
                                .shadow(colors.shadow_medium())
                                .p(px(4.))
                                .children(suggestions.into_iter().enumerate().map(
                                    |(index, entry)| {
                                        let (id, login) = (entry.id, entry.login.clone());
                                        // `.player-card-suggestion-item`: the flag,
                                        // then the clan tag and the name.
                                        div()
                                            .id(("player-card-suggestion", index))
                                            .role(Role::ListBoxOption)
                                            .aria_selected(index == active)
                                            .flex()
                                            .items_center()
                                            .gap(colors.space(2))
                                            .px(px(10.))
                                            .py(px(6.))
                                            .rounded(colors.radius("sm"))
                                            .text_size(px(13.))
                                            .when(index == active, |this| {
                                                this.bg(colors.surface_hover)
                                            })
                                            .hover(|style| style.bg(colors.surface_hover))
                                            .cursor_pointer()
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |card, _, _, cx| {
                                                    card.lookup_select(Some(id), login.clone(), cx);
                                                    cx.stop_propagation();
                                                }),
                                            )
                                            .child(div().size(px(16.)).flex_none().children(
                                                crate::flags::flag(&entry.country).map(|flag| {
                                                    img(flag)
                                                        .size(px(16.))
                                                        .object_fit(ObjectFit::Contain)
                                                }),
                                            ))
                                            .when(!entry.clan.is_empty(), |this| {
                                                this.child(
                                                    div()
                                                        .flex_none()
                                                        .text_color(colors.muted)
                                                        .child(format!("[{}]", entry.clan)),
                                                )
                                            })
                                            .child(div().min_w_0().truncate().child(entry.login))
                                            .when_some(entry.former_name, |this, former| {
                                                this.child(
                                                    div()
                                                        .min_w_0()
                                                        .text_size(px(12.))
                                                        .text_color(colors.muted)
                                                        .truncate()
                                                        .child(t_args(
                                                            "playerCard.lookup.formerly",
                                                            &[("name", &former)],
                                                        )),
                                                )
                                            })
                                    },
                                )),
                            None,
                        )),
                    )
                    .with_priority(gpui_kit::base::POPUP_PRIORITY),
                )
            })
    }

    fn names(&self, profile: &PlayerCardProfile, cx: &App) -> AnyElement {
        let colors = tokens(cx).clone();
        if profile.names.is_empty() {
            return parts::empty(t("playerCard.names.empty"), cx).into_any_element();
        }
        let mut names = profile.names.clone();
        names.sort_by(|a, b| b.change_time.cmp(&a.change_time));
        let last = names.len();
        // `.player-names-view`: 12 px rows, the head muted on the raised
        // ground, no rule under the last row.
        let row = |left: String, right: String, head: bool, index: usize| {
            div()
                .flex()
                .text_size(px(12.))
                .when(index < last, |this| {
                    this.border_b_1().border_color(colors.border)
                })
                .when(head, |this| {
                    this.text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.muted)
                        .bg(colors.surface_raised)
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(colors.space(3))
                        .py(px(10.))
                        .truncate()
                        .child(left),
                )
                .child(
                    div()
                        .w(px(200.))
                        .px(colors.space(3))
                        .py(px(10.))
                        .child(right),
                )
        };
        parts::panel(cx)
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(row(
                t("playerCard.names.name").to_uppercase(),
                t("playerCard.names.usedUntil").to_uppercase(),
                true,
                0,
            ))
            .children(names.into_iter().enumerate().map(|(index, record)| {
                row(
                    record.name,
                    format::date_time(&record.change_time),
                    false,
                    index + 1,
                )
            }))
            .into_any_element()
    }

    fn content(
        &mut self,
        profile: Rc<PlayerCardProfile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.tab {
            CardTab::Overview => overview::render(self, &profile, window, cx),
            CardTab::Ratings => ratings::render(self, &profile, window, cx),
            CardTab::Results => results::render(self, &profile, window, cx),
            CardTab::Maps => maps::render(self, &profile, window, cx),
            CardTab::Performance | CardTab::Activity => {
                statistics::render(self, &profile, window, cx)
            }
            CardTab::Achievements => achievements::render(self, &profile, window, cx),
            CardTab::Names => self.names(&profile, cx),
            CardTab::Clan => clan::render(self, &profile, window, cx),
        }
    }
}

/// What the player is doing now, from the lobby's own game lists: `(true,
/// title)` in a running game, `(false, title)` in a lobby.
fn presence(state: &AppState, login: &str) -> Option<(bool, String)> {
    let seated = |game: &Game| {
        game.teams
            .values()
            .flatten()
            .any(|name| name.eq_ignore_ascii_case(login))
    };
    if let Some(game) = state.lobby.live_games.iter().find(|game| seated(game)) {
        return Some((true, game.title.clone()));
    }
    state
        .lobby
        .games
        .iter()
        .find(|game| game.host.eq_ignore_ascii_case(login) || seated(game))
        .map(|game| (false, game.title.clone()))
}

impl Render for PlayerCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let profile = self.profile.clone();
        let name = profile
            .as_ref()
            .map(|profile| profile.login.clone())
            .unwrap_or_else(|| self.card.requested_login.clone());
        let loading = self.card.profile_status == PlayerCardStatus::Loading;
        let failed = self.card.profile_status == PlayerCardStatus::Failed;
        let requested = self.card.requested_login.clone();
        let core = self.core.clone();
        let body = match profile.clone() {
            Some(profile) => self.content(profile, window, cx),
            None if loading => div()
                .p(colors.space(4))
                .text_color(colors.muted)
                .child(crate::i18n::label("playerCard.profileLoading"))
                .into_any_element(),
            None => div().into_any_element(),
        };
        let narrow = f32::from(window.viewport_size().width) <= 720.;
        div()
            .id("player-card")
            .role(Role::Dialog)
            .aria_label(t_args("playerCard.dialogAria", &[("name", &name)]))
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(colors.radius("xl"))
            .bg(colors.surface)
            .text_size(px(13.))
            .text_color(colors.text)
            .child(self.hero(profile.as_deref(), cx))
            .when(loading && profile.is_some(), |this| {
                this.child(
                    div()
                        .px(colors.space(4))
                        .pt(colors.space(2))
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(crate::i18n::label("playerCard.profileLoading")),
                )
            })
            .when(failed, |this| {
                this.child(parts::failure(
                    "player-card-failure",
                    &self.card.profile_error,
                    "errors.cause.unknown",
                    move |_, cx| {
                        core.read(cx).dispatch(PlayerCardCommand::Open {
                            player_id: None,
                            login: requested.clone(),
                        });
                    },
                ))
            })
            .child(
                // `.player-card-nav`: the tabs with the lookup at the end of
                // the same line, on the rule the tabs' underline sits on.
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(colors.space(3))
                    .px(colors.space(4))
                    .border_b_1()
                    .border_color(colors.border)
                    .when(narrow, |nav| {
                        nav.flex_col()
                            .items_start()
                            .gap(colors.space(2))
                            .pb(colors.space(2))
                    })
                    .when(profile.is_some(), |this| {
                        this.child(self.tabs(cx).when(narrow, |tabs| tabs.flex_none().w_full()))
                    })
                    .when(profile.is_none(), |this| {
                        this.child(div().h(px(42.)).flex_1())
                    })
                    .child(self.lookup_field(cx)),
            )
            .child(crate::scrollbars::panel(
                div()
                    .id("player-card-content")
                    .role(Role::TabPanel)
                    .flex_1()
                    .min_h_0()
                    .p(colors.space(4))
                    .overflow_y_scroll()
                    .child(body),
                Some(&self.body_scroll),
            ))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn profile_suggestions_reuse_history_and_ignore_party_changes() {
        use super::{CardSnapshot, PlayerCardState, PlayerMapStats, RatingHistoryPoint};
        let mut source = PlayerCardState {
            history: vec![RatingHistoryPoint {
                timestamp: "2026-01-01T00:00:00Z".into(),
                rating: 1200.0,
                mean: 1500.0,
                deviation: 100.0,
            }],
            map_stats: Some(PlayerMapStats::default()),
            ..Default::default()
        };
        let mut card = CardSnapshot::default();
        assert!(card.sync(&source));
        let timestamp = card.history[0].timestamp.as_ptr();
        source.account_lookup.query = "name".into();
        assert!(card.sync(&source));
        assert_eq!(card.history[0].timestamp.as_ptr(), timestamp);
        assert_eq!(card.account_lookup.query, "name");
        source.party_placements.insert(7, vec![]);
        assert!(!card.sync(&source));
        source.history[0].rating = 1300.0;
        source.map_stats = None;
        assert!(card.sync(&source));
        assert_eq!(card.history, source.history);
        assert!(card.map_stats.is_none());
    }

    /// Enter in the profile search keeps the card open (#910), the mouse's
    /// back button closes it (#911), and a question still takes Enter as OK.
    /// Run manually with
    /// `cargo test -- --ignored live_card_search_and_mouse_back`.
    #[test]
    #[ignore = "opens a desktop window to use the player card"]
    fn live_card_search_and_mouse_back() {
        use std::cell::Cell;
        use std::rc::Rc;
        use std::time::Duration;

        use faf_domain::state::{AuthCommand, AuthStatus, NavCommand, Tab};
        use gpui_kit::component::WindowExt;
        use gpui_kit::*;

        std::env::set_var("FAF_FAKE_AUTH", "1");
        gpui_kit::application()
            .with_assets(gpui_kit::assets::Assets)
            .run(|cx| {
                gpui_kit::init(cx);
                if std::env::var_os("KIT_ENTER").is_none() {
                    crate::dialog_keys::install(cx);
                }
                crate::theme::Tokens::load("forgeDark").install(cx);
                let (core, runtime) = crate::core::start(cx);
                let bounds = Bounds::centered(None, size(px(1100.0), px(700.0)), cx);
                let (window, _shell) = gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        ..Default::default()
                    },
                    cx,
                    |window, cx| cx.new(|cx| crate::shell::Shell::new(core.clone(), window, cx)),
                )
                .expect("open the window");
                cx.spawn(async move |cx| {
                    let _keep_runtime = runtime;
                    let pause = |cx: &mut AsyncApp, ms| {
                        cx.background_executor().timer(Duration::from_millis(ms))
                    };
                    let check = |passed: bool, what: &str| {
                        println!("{} {what}", if passed { "ok  " } else { "FAIL" });
                        if !passed {
                            std::process::exit(1);
                        }
                    };
                    let tab = |cx: &mut AsyncApp| {
                        cx.update(|cx| core.read(cx).read(|state| state.nav.active_tab))
                    };
                    let covered = |cx: &mut AsyncApp| {
                        cx.update(|cx| {
                            window
                                .update(cx, |_, window, cx| window.has_active_dialog(cx))
                                .unwrap()
                        })
                    };
                    let press = |key: &'static str, cx: &mut AsyncApp| {
                        cx.update(|cx| {
                            window
                                .update(cx, |_, window, cx| {
                                    window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx)
                                })
                                .unwrap()
                        });
                    };
                    pause(cx, 1500).await;
                    cx.update(|cx| {
                        core.read(cx)
                            .dispatch(AuthCommand::Login { remember: false })
                    });
                    for _ in 0..200 {
                        if cx.update(|cx| {
                            core.read(cx)
                                .read(|state| matches!(state.auth.status, AuthStatus::LoggedIn))
                        }) {
                            break;
                        }
                        pause(cx, 20).await;
                    }
                    for tab in [Tab::Chat, Tab::Leaderboard] {
                        cx.update(|cx| core.read(cx).dispatch(NavCommand::Select { tab }));
                        pause(cx, 700).await;
                    }

                    // #910
                    cx.update(|cx| {
                        window
                            .update(cx, |_, window, cx| {
                                super::open(&core, None, "Somebody", None, window, cx)
                            })
                            .unwrap()
                    });
                    pause(cx, 700).await;
                    check(covered(cx), "the card opens");
                    let card = cx.update(|cx| cx.global::<super::OpenCard>().0.upgrade().unwrap());
                    cx.update(|cx| {
                        window
                            .update(cx, |_, window, cx| {
                                let lookup = card.read(cx).lookup.clone();
                                lookup.update(cx, |input, cx| {
                                    input.set_value("Nobody", window, cx);
                                    input.focus(window, cx);
                                })
                            })
                            .unwrap()
                    });
                    pause(cx, 400).await;
                    press("enter", cx);
                    pause(cx, 1000).await;
                    let (login, closed) = cx.update(|cx| {
                        let login = core
                            .read(cx)
                            .read(|state| format!("{:?}", state.player_card.requested_login));
                        (login, card.read(cx).closed)
                    });
                    println!("card login: {login}");
                    check(covered(cx) && !closed, "Enter in the search keeps the card");

                    // #911
                    cx.update(|cx| {
                        window
                            .update(cx, |_, window, cx| {
                                window.dispatch_event(
                                    PlatformInput::MouseUp(MouseUpEvent {
                                        button: MouseButton::Navigate(NavigationDirection::Back),
                                        position: point(px(550.), px(350.)),
                                        modifiers: Default::default(),
                                        click_count: 1,
                                    }),
                                    cx,
                                )
                            })
                            .unwrap()
                    });
                    pause(cx, 1000).await;
                    check(!covered(cx), "mouse back closes the card");
                    check(tab(cx) == Tab::Chat, "and goes to the tab before");

                    // A question without fields.
                    let confirmed = Rc::new(Cell::new(false));
                    let set = confirmed.clone();
                    cx.update(|cx| {
                        window
                            .update(cx, |_, window, cx| {
                                crate::views::tournaments::shared::ask_confirm(
                                    "Sure?",
                                    false,
                                    window,
                                    cx,
                                    move |_, _| set.set(true),
                                )
                            })
                            .unwrap()
                    });
                    pause(cx, 500).await;
                    press("enter", cx);
                    pause(cx, 500).await;
                    check(confirmed.get() && !covered(cx), "Enter confirms a question");
                    std::process::exit(0);
                })
                .detach();
            });
    }
}
