use crate::checkbox::Checkbox;
use crate::menu::AccessibleMenu;
use faf_domain::protocol::replay_query::{login_matches, ReplaySortField};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::slider::{SliderEvent, SliderState, SliderValue};
use serde_json::{json, Value};

use super::*;
use crate::views::date_input;

const SHORT_GAME_MINUTES: i32 = 5;
const ALL_TIME_AFTER: &str = "2010-01-01";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Player,
    Map,
    Title,
    Id,
    Mod,
    RatingMin,
    RatingMax,
    Slot,
    After,
    Before,
    Host,
    MapAuthor,
    DurationMin,
    DurationMax,
    PlayersMin,
    PlayersMax,
    SizeMin,
    SizeMax,
    ReviewMin,
    ReviewMax,
    SlotsMin,
    SlotsMax,
    Recorder,
    SimMod,
    Note,
    Tags,
}

impl Field {
    fn label(self) -> &'static str {
        match self {
            Self::Player => "replays.search.player",
            Self::Map => "replays.search.map",
            Self::Title => "replays.search.gameTitle",
            Self::Id => "replays.search.replayId",
            Self::Mod => "replays.search.mod",
            Self::RatingMin => "training.contribute.ratingMin",
            Self::RatingMax => "training.contribute.ratingMax",
            Self::Slot => "replays.search.slot",
            Self::After => "replays.search.playedAfter",
            Self::Before => "replays.search.playedBefore",
            Self::Host => "replays.filters.host",
            Self::MapAuthor => "replays.filters.mapAuthor",
            Self::DurationMin | Self::DurationMax => "replays.filters.duration",
            Self::PlayersMin | Self::PlayersMax => "replays.filters.playerCount",
            Self::SizeMin | Self::SizeMax => "replays.filters.mapSize",
            Self::ReviewMin | Self::ReviewMax => "replays.filters.reviewScore",
            Self::SlotsMin | Self::SlotsMax => "replays.filters.mapSlots",
            Self::Recorder => "replays.search.recorder",
            Self::SimMod => "replays.search.simMod",
            Self::Note => "replays.search.noteOrTag",
            Self::Tags => "replays.notes.tags",
        }
    }

    fn is_date(self) -> bool {
        matches!(self, Self::After | Self::Before)
    }

    fn placeholder(self) -> &'static str {
        match self {
            Self::Tags => "replays.notes.tagsPlaceholder",
            Self::PlayersMin | Self::PlayersMax | Self::SlotsMin | Self::SlotsMax => "",
            Self::RatingMin | Self::DurationMin | Self::SizeMin | Self::ReviewMin => {
                "replays.range.min"
            }
            Self::RatingMax | Self::DurationMax | Self::SizeMax | Self::ReviewMax => {
                "replays.range.max"
            }
            _ => self.label(),
        }
    }
}

pub(super) const ONLINE_SORTS: [(ReplaySortField, &str); 8] = [
    (ReplaySortField::StartTime, "replays.search.sort.datePlayed"),
    (ReplaySortField::EndTime, "replays.search.sort.dateFinished"),
    (ReplaySortField::Duration, "replays.search.sort.duration"),
    (
        ReplaySortField::ReviewScore,
        "replays.search.sort.reviewScore",
    ),
    (ReplaySortField::Title, "replays.search.sort.gameTitle"),
    (ReplaySortField::Id, "replays.search.sort.replayId"),
    (
        ReplaySortField::VictoryCondition,
        "replays.search.sort.victoryCondition",
    ),
    (
        ReplaySortField::AverageRating,
        "replays.search.sort.averageRating",
    ),
];

pub(super) const LOCAL_SORTS: [&str; 5] = [
    "replays.search.sort.datePlayed",
    "replays.search.sort.gameTitle",
    "replays.search.sort.mapName",
    "replays.search.sort.playerCount",
    "replays.search.sort.fileSize",
];

pub(super) const LOCAL_SORT_VALUES: [&str; 5] = ["date", "title", "map", "players", "size"];

pub(super) const LOCAL_MODES: [(&str, &str); 4] = [
    ("", "replays.search.mode.any"),
    ("custom", "replays.search.mode.custom"),
    ("ladder_1v1", "lobby.host.mod.ladder1v1"),
    ("coop", "replays.search.mode.coop"),
];

const LOCAL_STATUSES: [Option<LocalReplayStatus>; 6] = [
    None,
    Some(LocalReplayStatus::Complete),
    Some(LocalReplayStatus::Incomplete),
    Some(LocalReplayStatus::Legacy),
    Some(LocalReplayStatus::Broken),
    Some(LocalReplayStatus::Unread),
];

pub(super) fn local_status_label(status: LocalReplayStatus) -> &'static str {
    match status {
        LocalReplayStatus::Complete => "replays.local.status.complete",
        LocalReplayStatus::Incomplete => "replays.local.status.incomplete",
        LocalReplayStatus::Legacy => "replays.local.status.legacy",
        LocalReplayStatus::Broken => "replays.local.status.broken",
        LocalReplayStatus::Unread => "replays.local.status.unread",
    }
}

pub(super) fn status_filter_label(status: LocalReplayStatus) -> &'static str {
    match status {
        LocalReplayStatus::Complete => "replays.search.status.complete",
        LocalReplayStatus::Incomplete => "replays.search.status.incomplete",
        LocalReplayStatus::Legacy => "replays.search.status.legacy",
        LocalReplayStatus::Broken => "replays.search.status.broken",
        LocalReplayStatus::Unread => "replays.local.status.unread",
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum AdvancedTab {
    #[default]
    Match,
    Players,
    Map,
    Replay,
}

impl AdvancedTab {
    const ALL: [Self; 4] = [Self::Match, Self::Players, Self::Map, Self::Replay];

    fn key(self) -> &'static str {
        match self {
            Self::Match => "replays.filters.group.match",
            Self::Players => "replays.filters.group.players",
            Self::Map => "replays.filters.group.map",
            Self::Replay => "replays.filters.group.replay",
        }
    }
}

pub(super) struct Form {
    inputs: Vec<(Field, Entity<InputState>)>,
    pub advanced: bool,
    pub(super) advanced_tab: AdvancedTab,
    sort: usize,
    status: usize,
    descending: bool,
    exact: bool,
    only: bool,
    min_duration: Option<i32>,
    // The API's all-time marker is not a date the user typed. Keep it
    // separately so the empty From field can honestly mean no lower bound.
    all_time_after: bool,
    game_mode: usize,
    pub(super) featured_mods: Vec<String>,
    pub(super) leaderboards: Vec<String>,
    pub(super) factions: Vec<String>,
    pub(super) victory: Vec<String>,
    pub(super) ranked_map_only: bool,
    sliders: Vec<(Field, Entity<SliderState>)>,
}

impl Form {
    pub fn new(source: ReplaysSection, window: &mut Window, cx: &mut Context<ReplaysView>) -> Self {
        let mut fields = vec![Field::Player, Field::Map, Field::Title, Field::Id];
        match source {
            ReplaysSection::Online => fields.extend([
                Field::RatingMin,
                Field::RatingMax,
                Field::Slot,
                Field::After,
                Field::Before,
                Field::Host,
                Field::MapAuthor,
                Field::DurationMin,
                Field::DurationMax,
                Field::PlayersMin,
                Field::PlayersMax,
                Field::SizeMin,
                Field::SizeMax,
                Field::ReviewMin,
                Field::ReviewMax,
                Field::SlotsMin,
                Field::SlotsMax,
                Field::Tags,
            ]),
            ReplaysSection::Local => fields.extend([
                Field::Mod,
                Field::RatingMin,
                Field::RatingMax,
                Field::Slot,
                Field::After,
                Field::Before,
                Field::Recorder,
                Field::SimMod,
                Field::Note,
                Field::Tags,
            ]),
            ReplaysSection::Live => unreachable!(),
        }
        let inputs = fields
            .into_iter()
            .map(|field| {
                let input = if field.is_date() {
                    date_input::date_state("", window, cx)
                } else {
                    vault::input(window, cx, field.placeholder(), "")
                };
                cx.subscribe_in(&input, window, move |this, input, event, window, cx| {
                    if !this.active || this.source != source {
                        return;
                    }
                    match event {
                        InputEvent::PressEnter { .. }
                            if input.update(cx, |state, cx| {
                                state.marked_text_range(window, cx).is_none()
                            }) =>
                        {
                            if source == ReplaysSection::Online {
                                this.run_search(cx);
                            } else {
                                this.apply_local_search(cx);
                            }
                        }
                        InputEvent::Change => {
                            let online = source == ReplaysSection::Online;
                            this.form_mut(online).sync_sliders(Some(field), window, cx);
                            if input.update(cx, |state, cx| {
                                state.marked_text_range(window, cx).is_none()
                            }) {
                                this.queue_filter_search(online, cx);
                            } else {
                                this.filter_search = None;
                            }
                            cx.notify();
                        }
                        _ => {}
                    }
                })
                .detach();
                (field, input)
            })
            .collect();
        let ranges: &[Field] = if source == ReplaysSection::Online {
            &[
                Field::RatingMin,
                Field::DurationMin,
                Field::SizeMin,
                Field::ReviewMin,
            ]
        } else {
            &[Field::RatingMin]
        };
        let sliders = ranges
            .iter()
            .filter_map(|&low| {
                let (high, min, max, step, _) = range_spec(low)?;
                let state = cx.new(|_| {
                    SliderState::new()
                        .min(min)
                        .max(max)
                        .step(step)
                        .default_value(SliderValue::Range(min, max))
                });
                cx.subscribe_in(
                    &state,
                    window,
                    move |this, _, event: &SliderEvent, window, cx| {
                        let SliderEvent::Change(value) = event else {
                            return;
                        };
                        if !this.active || this.source != source {
                            return;
                        }
                        let online = source == ReplaysSection::Online;
                        let (from, to) = (value.start(), value.end());
                        let form = this.form_mut(online);
                        form.set_text(
                            low,
                            if from <= min {
                                String::new()
                            } else {
                                number_text(from)
                            },
                            window,
                            cx,
                        );
                        form.set_text(
                            high,
                            if to >= max {
                                String::new()
                            } else {
                                number_text(to)
                            },
                            window,
                            cx,
                        );
                        this.queue_filter_search(online, cx);
                        cx.notify();
                    },
                )
                .detach();
                Some((low, state))
            })
            .collect();
        Self {
            inputs,
            sliders,
            advanced: false,
            advanced_tab: AdvancedTab::default(),
            sort: 0,
            status: 0,
            descending: true,
            exact: true,
            only: false,
            min_duration: None,
            all_time_after: false,
            game_mode: 0,
            featured_mods: Vec::new(),
            leaderboards: Vec::new(),
            factions: Vec::new(),
            victory: Vec::new(),
            ranked_map_only: false,
        }
    }

    pub fn sync_online(&mut self, query: &ReplayQuery, window: &mut Window, cx: &mut App) {
        fn number(value: Option<impl ToString>) -> String {
            value.map_or_else(String::new, |value| value.to_string())
        }
        self.featured_mods.clone_from(&query.featured_mods);
        self.leaderboards.clone_from(&query.leaderboards);
        self.factions = query.factions.iter().map(ToString::to_string).collect();
        self.victory.clone_from(&query.victory_conditions);
        self.ranked_map_only = query.ranked_map_only;
        self.all_time_after = query.after == ALL_TIME_AFTER;
        for (field, input) in &self.inputs {
            let value = match field {
                Field::Player => query.player.clone(),
                Field::Map => query.map.clone(),
                Field::Title => query.title.clone(),
                Field::Id => query.replay_id.clone(),
                Field::Mod => query.featured_mods.join(", "),
                Field::RatingMin => query
                    .min_rating
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
                Field::RatingMax => query
                    .max_rating
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
                Field::Slot => query
                    .player_slot
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
                Field::After if self.all_time_after => String::new(),
                Field::After => crate::datetime::date_field_text(&query.after),
                Field::Before => crate::datetime::date_field_text(&query.before),
                Field::Host => query.host.clone(),
                Field::MapAuthor => query.map_author.clone(),
                Field::DurationMin => number(query.min_duration_minutes),
                Field::DurationMax => number(query.max_duration_minutes),
                Field::PlayersMin => number(query.min_players),
                Field::PlayersMax => number(query.max_players),
                Field::SizeMin => number(query.map_min_size_km),
                Field::SizeMax => number(query.map_max_size_km),
                Field::ReviewMin => number(query.min_review_score),
                Field::ReviewMax => number(query.max_review_score),
                Field::SlotsMin => number(query.map_min_players),
                Field::SlotsMax => number(query.map_max_players),
                Field::Tags if !query.replay_ids.is_empty() => continue,
                _ => String::new(),
            };
            if input.read(cx).value().as_ref() != value {
                input.update(cx, |state, cx| state.set_value(value, window, cx));
            }
        }
        self.sort = ONLINE_SORTS
            .iter()
            .position(|(value, _)| *value == query.sort_by)
            .unwrap_or(0);
        self.exact = query.exact_player;
        self.descending = query.sort_descending;
        self.only = query.only_ranked;
        self.sync_sliders(None, window, cx);
    }

    pub fn clear_local(&mut self, window: &mut Window, cx: &mut App) {
        for (_, input) in &self.inputs {
            input.update(cx, |state, cx| state.set_value("", window, cx));
        }
        self.status = 0;
        self.exact = true;
        self.only = false;
        self.min_duration = None;
        self.game_mode = 0;
        self.sync_sliders(None, window, cx);
    }

    pub(super) fn set_column_sort(&mut self, sort: usize, descending: bool) {
        self.descending = if self.sort == sort {
            !self.descending
        } else {
            descending
        };
        self.sort = sort;
    }

    pub(super) fn player(&self, cx: &App) -> String {
        self.value(Field::Player, cx)
    }

    /// A field's text, trimmed; a date field's ISO day, or empty while it
    /// holds no whole day.
    fn value(&self, field: Field, cx: &App) -> String {
        self.inputs
            .iter()
            .find(|(key, _)| *key == field)
            .map(|(_, input)| {
                let text = input.read(cx).value().trim().to_owned();
                if field.is_date() {
                    crate::datetime::date_field_value(&text)
                } else {
                    text
                }
            })
            .unwrap_or_default()
    }

    pub fn tags(&self, cx: &App) -> Vec<String> {
        split(&self.value(Field::Tags, cx))
    }

    pub fn set_tags(&self, tags: &[String], window: &mut Window, cx: &mut App) {
        if let Some((_, input)) = self.inputs.iter().find(|(field, _)| *field == Field::Tags) {
            input.update(cx, |input, cx| input.set_value(tags.join(", "), window, cx));
        }
    }

    pub fn query(&self, base: &ReplayQuery, cx: &App) -> ReplayQuery {
        ReplayQuery {
            player: self.value(Field::Player, cx),
            map: self.value(Field::Map, cx),
            title: self.value(Field::Title, cx),
            replay_id: self.value(Field::Id, cx).trim_start_matches('#').to_owned(),
            featured_mods: self.featured_mods.clone(),
            leaderboards: self.leaderboards.clone(),
            factions: self
                .factions
                .iter()
                .filter_map(|value| value.parse().ok())
                .collect(),
            victory_conditions: self.victory.clone(),
            ranked_map_only: self.ranked_map_only,
            map_author: self.value(Field::MapAuthor, cx),
            min_players: self.bound(Field::PlayersMin, 1, 16, cx),
            max_players: self.bound(Field::PlayersMax, 1, 16, cx),
            map_min_size_km: self.bound(Field::SizeMin, 0, 40, cx),
            map_max_size_km: self.bound(Field::SizeMax, 0, 40, cx),
            map_min_players: self.bound(Field::SlotsMin, 2, 16, cx),
            map_max_players: self.bound(Field::SlotsMax, 2, 16, cx),
            min_review_score: self.bound(Field::ReviewMin, 0., 5., cx),
            max_review_score: self.bound(Field::ReviewMax, 0., 5., cx),
            max_duration_minutes: self.bound(Field::DurationMax, 0, 60, cx),
            min_rating: self.value(Field::RatingMin, cx).parse().ok(),
            max_rating: self.value(Field::RatingMax, cx).parse().ok(),
            player_slot: self
                .value(Field::Slot, cx)
                .parse()
                .ok()
                .filter(|value| *value > 0),
            exact_player: self.exact,
            only_ranked: self.only,
            min_duration_minutes: self
                .bound(Field::DurationMin, 0, 60, cx)
                .or(self.min_duration),
            after: effective_after(self.value(Field::After, cx), self.all_time_after),
            before: self.value(Field::Before, cx),
            host: self.value(Field::Host, cx),
            sort_by: ONLINE_SORTS[self.sort].0,
            sort_descending: self.descending,
            page: 1,
            ..base.clone()
        }
    }

    fn bound<T: std::str::FromStr + PartialOrd>(
        &self,
        field: Field,
        min: T,
        max: T,
        cx: &App,
    ) -> Option<T> {
        self.value(field, cx)
            .parse()
            .ok()
            .filter(|value| *value >= min && *value <= max)
    }

    pub fn local_filters(&self, cx: &App) -> LocalFilters {
        LocalFilters {
            query: self.query(&ReplayQuery::default(), cx),
            recorder: self.value(Field::Recorder, cx).to_lowercase(),
            sim_mod: self.value(Field::SimMod, cx).to_lowercase(),
            note: self.value(Field::Note, cx).to_lowercase(),
            tags: self.tags(cx),
            mode: LOCAL_MODES[self.game_mode].0,
            featured_mod: self.value(Field::Mod, cx).to_lowercase(),
            watchable: self.only,
            status: LOCAL_STATUSES[self.status],
            sort: self.sort,
        }
    }

    pub fn render(
        &self,
        core: &Entity<Core>,
        online: bool,
        saved_as: Option<&str>,
        window: &Window,
        cx: &mut Context<ReplaysView>,
    ) -> Div {
        let colors = tokens(cx).clone();
        let mut primary = vec![related_filter(
            compact_field(152., self.input_field(Field::Player, cx)),
            self.exact_filter(online, cx),
            cx,
        )];
        for field in [Field::Map, Field::Id] {
            primary.push(self.input_field(field, cx));
        }
        // The game mode describes the matchmaking queue/custom/co-op choice,
        // a common search criterion. The separate featured-mod type stays in
        // the Match group of additional filters.
        let game_type = if online {
            let mut choices = self.online_choices(core, false, cx).into_iter();
            primary.push(compact_field(168., choices.next().expect("game mode")));
            choices.next()
        } else {
            let mode = self.mode_menu(cx);
            primary.push(compact_field(168., mode));
            None
        };
        if online {
            primary.push(related_filter(
                self.short_filter(true, cx),
                self.only_filter(true, cx),
                cx,
            ));
        }
        primary.push(
            vault::submit_text(
                if online {
                    "replays-submit"
                } else {
                    "replays-local-submit"
                },
                crate::i18n::label("replays.search.submit"),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if online {
                    this.run_search(cx);
                } else {
                    this.apply_local_search(cx);
                }
            }))
            .into_any_element(),
        );
        let extra = if self.advanced {
            self.advanced_groups(core, online, game_type, window, cx)
        } else {
            Vec::new()
        };

        let mut presets = self.presets(core, online, cx);
        if online {
            presets.push(super::friend::trigger(cx));
        }
        presets.push(div().flex_1().into_any_element());
        presets.push(
            crate::views::saved_searches::trigger(
                "replays-saved-searches",
                core,
                if online {
                    super::saved::ONLINE
                } else {
                    super::saved::LOCAL
                },
                saved_as,
                cx,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                if !online || this.ensure_valid_online_search(cx) {
                    this.open_saved_searches(online, window, cx);
                }
            }))
            .into_any_element(),
        );

        let mut actions =
            vec![
                vault::button_text("replays-advanced", self.advanced_label(online, cx))
                    .icon(crate::theme::icon("filter").size(px(15.)))
                    .selected(self.advanced)
                    .aria_expanded(self.advanced)
                    .when(self.advanced, |button| {
                        button.border_color(colors.border_strong)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let form = this.form_mut(online);
                        form.advanced = !form.advanced;
                        cx.notify();
                    }))
                    .into_any_element(),
            ];
        if self.advanced_count(online, cx) > 0
            || self.has_mode(online)
            || !self.exact
            || (online
                && (self.only
                    || self.all_time_after
                    || self.recent_selected(cx)
                    || self.short_selected(true, cx)))
            || [Field::Player, Field::Map, Field::Id]
                .iter()
                .any(|&field| !self.value(field, cx).is_empty())
        {
            actions.push(
                vault::button("replays-clear", "replays.search.clear")
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.clear_form(online, window, cx)),
                    )
                    .into_any_element(),
            );
        }

        primary.push(div().flex_1().into_any_element());
        // Keep Clear beside the disclosure control if the row wraps.
        primary.push(
            div()
                .flex_none()
                .min_w_0()
                .max_w_full()
                .flex()
                .flex_wrap()
                .gap(colors.space(2))
                .children(actions)
                .into_any_element(),
        );
        vault::search_panel(presets, primary, extra, cx)
    }

    /// Keep a single disclosure, but group related filters by what they
    /// describe rather than by their widget type. The group label stays with
    /// its controls when the available width changes.
    fn advanced_groups(
        &self,
        core: &Entity<Core>,
        online: bool,
        game_type: Option<AnyElement>,
        window: &Window,
        cx: &mut Context<ReplaysView>,
    ) -> Vec<AnyElement> {
        let available = f32::from(window.viewport_size().width)
            - crate::shell::rail_width(window, cx)
            - 2. * f32::from(crate::theme::page_padding(cx) + tokens(cx).space(3));
        let wide = available >= 920.;
        // Content-based widths: retain room for long selected labels and
        // typed dates instead of using the same width for unrelated fields.
        const TYPE_WIDTH: f32 = 150.;
        const VICTORY_WIDTH: f32 = 190.;
        const DATE_WIDTH: f32 = 300.;
        const TITLE_WIDTH: f32 = 160.;
        const HOST_WIDTH: f32 = 120.;
        const SLIDER_WIDTH: f32 = 180.;
        const COUNT_WIDTH: f32 = 160.;
        const SLOT_WIDTH: f32 = 108.;
        const FACTION_WIDTH: f32 = 140.;
        const AUTHOR_WIDTH: f32 = 150.;
        const TAG_WIDTH: f32 = 160.;
        let text =
            |this: &Self, field, width, cx: &App| compact_field(width, this.input_field(field, cx));
        let date = self.date_pair(
            if online { DATE_WIDTH } else { 320. },
            available,
            window,
            cx,
        );
        let rating = self.slider_field(
            Field::RatingMin,
            if online {
                "replays.search.ratingPerPlayer"
            } else {
                "replays.search.rating"
            },
            cx,
        );
        let slot = text(self, Field::Slot, SLOT_WIDTH, cx);
        let tags = compact_field(TAG_WIDTH, self.tag_choices(core, online, cx));

        if online {
            // Related fields remain together when the available width
            // changes, without making short text and enum inputs too wide.
            let game_type = compact_field(TYPE_WIDTH, game_type.expect("game type"));
            let mut choices = self.online_choices(core, true, cx).into_iter();
            let faction = compact_field(FACTION_WIDTH, choices.next().expect("faction"));
            let victory = compact_field(VICTORY_WIDTH, choices.next().expect("victory condition"));
            let title_host = filter_pair(
                TITLE_WIDTH + HOST_WIDTH,
                text(self, Field::Title, TITLE_WIDTH, cx),
                text(self, Field::Host, HOST_WIDTH, cx),
                cx,
            );
            let duration = compact_field(
                SLIDER_WIDTH,
                self.slider_field(Field::DurationMin, Field::DurationMin.label(), cx),
            );
            let date_recent = related_filter(date, self.recent_filter(cx), cx);
            let mut match_fields = vec![game_type, victory, date_recent];
            // Avoid leaving just one of these three on a second row.
            let match_width = TYPE_WIDTH
                + VICTORY_WIDTH
                + DATE_WIDTH
                + TITLE_WIDTH
                + HOST_WIDTH
                + SLIDER_WIDTH
                + 150.
                + 6. * f32::from(tokens(cx).space(3))
                + 2.;
            if available >= match_width {
                match_fields.extend([title_host, duration]);
            } else {
                match_fields = filter_rows(vec![match_fields, vec![title_host, duration]], cx);
            }
            let count_slots = filter_pair(
                2. * COUNT_WIDTH,
                self.small_range(Field::PlayersMin, Field::PlayersMax, cx),
                self.small_range(Field::SlotsMin, Field::SlotsMax, cx),
                cx,
            );
            let players = vec![
                compact_field(SLIDER_WIDTH, rating),
                count_slots,
                filter_pair(SLOT_WIDTH + FACTION_WIDTH, slot, faction, cx),
            ];
            let map_fields = vec![
                compact_field(
                    SLIDER_WIDTH,
                    self.slider_field(Field::SizeMin, Field::SizeMin.label(), cx),
                ),
                text(self, Field::MapAuthor, AUTHOR_WIDTH, cx),
            ];
            let replay_fields = vec![
                compact_field(
                    SLIDER_WIDTH,
                    self.slider_field(Field::ReviewMin, Field::ReviewMin.label(), cx),
                ),
                tags,
            ];
            let ranked_maps = Checkbox::new("replays-ranked-map")
                .search_panel_label(cx, t("replays.filters.rankedMapsOnly"))
                .checked(self.ranked_map_only)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.online_form.ranked_map_only = *checked;
                    this.queue_filter_search(true, cx);
                    cx.notify();
                }))
                .into_any_element();
            let selected = self.advanced_tab;
            let fields = match selected {
                AdvancedTab::Match => match_fields,
                AdvancedTab::Players => players,
                AdvancedTab::Map => {
                    let mut fields = map_fields;
                    fields.push(ranked_maps);
                    fields
                }
                AdvancedTab::Replay => replay_fields,
            };
            let counts = self.advanced_tab_counts(cx);
            let tabs = div()
                .id("replays-advanced-tabs")
                .role(Role::Group)
                .aria_label(t("replays.search.moreFilters"))
                .flex()
                .flex_wrap()
                .gap(tokens(cx).space(2))
                .children(AdvancedTab::ALL.into_iter().zip(counts).enumerate().map(
                    |(index, (tab, count))| {
                        let title = if count > 0 {
                            format!("{} ({count})", t(tab.key()))
                        } else {
                            t(tab.key())
                        };
                        vault::preset(("replays-advanced-tab", index), tab.key(), selected == tab)
                            .label(title)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.select_advanced_tab(tab, cx);
                            }))
                    },
                ));
            vec![div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap(tokens(cx).space(2))
                .child(tabs)
                .child(filter_row(selected.key(), fields, cx))
                .when(self.invalid_tab(cx) == Some(selected), |node| {
                    node.child(
                        div()
                            .text_size(px(11.))
                            .text_color(tokens(cx).error)
                            .child(t("replays.filters.invalidDraft")),
                    )
                })
                .into_any_element()]
        } else {
            let short = self.short_filter(false, cx);
            let match_fields = vec![
                date,
                short,
                text(self, Field::Title, 192., cx),
                text(self, Field::Mod, 152., cx),
                text(self, Field::SimMod, 176., cx),
            ];
            let players = vec![rating, slot];
            let status = compact_field(
                176.,
                vault::field("replays.search.status", self.status_menu(cx), cx),
            );
            let watchable = self.only_filter(false, cx);
            let replay_fields = vec![
                related_filter(status, watchable, cx),
                text(self, Field::Recorder, 160., cx),
                text(self, Field::Note, 192., cx),
                tags,
            ];
            if available >= 1440. {
                vec![
                    filter_columns(
                        filter_group("replays.filters.group.match", match_fields, false, cx),
                        filter_group("replays.filters.group.players", players, false, cx),
                        cx,
                    ),
                    filter_group("replays.filters.group.replay", replay_fields, false, cx),
                ]
            } else {
                vec![
                    filter_group("replays.filters.group.match", match_fields, wide, cx),
                    filter_group("replays.filters.group.players", players, wide, cx),
                    filter_group("replays.filters.group.replay", replay_fields, wide, cx),
                ]
            }
        }
    }

    pub(super) fn ordered(&self, query: &ReplayQuery) -> ReplayQuery {
        ReplayQuery {
            sort_by: ONLINE_SORTS[self.sort].0,
            sort_descending: self.descending,
            page: 1,
            ..query.clone()
        }
    }

    pub(super) fn result_order(&self, online: bool, cx: &mut Context<ReplaysView>) -> Div {
        let colors = tokens(cx).clone();
        let direction = crate::controls::button("replays-direction")
            .size(px(34.))
            .px(px(0.))
            .bg(colors.bg)
            .font_weight(FontWeight::NORMAL)
            .child(div().text_size(px(13.)).child(if self.descending {
                "\u{2193}"
            } else {
                "\u{2191}"
            }))
            .accessibility_label(t(if self.descending {
                "replays.search.descendingAria"
            } else {
                "replays.search.ascendingAria"
            }))
            .tooltip(t(if self.descending {
                "replays.search.descending"
            } else {
                "replays.search.ascending"
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                let form = this.form_mut(online);
                form.descending = !form.descending;
                this.apply_result_order(online, cx);
            }))
            .into_any_element();

        div()
            .flex()
            .items_center()
            .gap(colors.space(2))
            .flex_none()
            .child(div().min_w(px(150.)).child(self.sort_menu(online, cx)))
            .child(direction)
    }

    fn slider_field(&self, low: Field, label: &str, cx: &App) -> AnyElement {
        let colors = tokens(cx);
        let Some((high, min, max, _, unit)) = range_spec(low) else {
            return div().into_any_element();
        };
        let Some((_, state)) = self.sliders.iter().find(|(field, _)| *field == low) else {
            return div().into_any_element();
        };
        let from = self.number(low, cx).filter(|value| *value > min);
        let to = self.number(high, cx).filter(|value| *value < max);
        let text = |value: f32| unit_text(value, unit);
        let readout = match (from, to) {
            (None, None) => None,
            (Some(a), Some(b)) if a == b => Some(text(a)),
            (Some(a), None) => Some(t_args("common.rangeFrom", &[("low", &text(a))])),
            (None, Some(b)) => Some(t_args("common.rangeUpTo", &[("high", &text(b))])),
            (Some(a), Some(b)) => Some(t_args(
                "common.rangeBetween",
                &[("low", &text(a)), ("high", &text(b))],
            )),
        };
        let unbounded = readout.is_none();
        div()
            .w(px(if low == Field::DurationMin {
                200.
            } else {
                220.
            }))
            .max_w(relative(1.))
            .flex_none()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .flex_wrap()
                    .justify_between()
                    .gap_x(colors.space(2))
                    .gap_y(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .flex_none()
                            .max_w_full()
                            .min_w_0()
                            .child(vault::label(label, cx)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .max_w_full()
                            .min_w_0()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if readout.is_some() {
                                colors.text
                            } else {
                                colors.subtle
                            })
                            .child(readout.unwrap_or_else(|| t("common.any"))),
                    ),
            )
            .child(div().h(px(34.)).mx(px(4.)).flex().items_center().child(
                super::slider::ReplaySlider {
                    state: state.clone(),
                    label: t(label),
                    unbounded,
                },
            ))
            .into_any_element()
    }

    /// Match the date-range control in maps and mods. Both bounds keep their
    /// original input state and validation; only their presentation changes.
    fn date_pair(&self, width: f32, available: f32, window: &Window, cx: &App) -> AnyElement {
        compact_field(
            width,
            vault::field(
                "replays.search.datePlayed",
                date_input::search_range(
                    ("replays-after", self.input_state(Field::After)),
                    ("replays-before", self.input_state(Field::Before)),
                    available < width.min(340.),
                    window,
                    cx,
                ),
                cx,
            ),
        )
    }

    /// Integer counts use the same two short inputs as map slot filters.
    /// No slider is subscribed here: typing an exact endpoint is lossless,
    /// including a blank (unbounded) lower or upper limit.
    fn small_range(&self, low: Field, high: Field, cx: &App) -> AnyElement {
        let colors = tokens(cx);
        let label = t(low.label());
        let active = !self.value(low, cx).is_empty() || !self.value(high, cx).is_empty();
        let min = if low == Field::PlayersMin { 1 } else { 2 };
        let error = count_range_error(&self.value(low, cx), &self.value(high, cx), min);
        let message = error.map(|error| match error {
            CountRangeError::Bounds => t_args(
                "replays.filters.countBounds",
                &[("min", &min.to_string()), ("max", "16")],
            ),
            CountRangeError::Order => t("replays.filters.countOrder"),
        });
        let bound = |field, visible, aria| {
            div()
                .flex()
                .items_center()
                .gap(colors.space(1))
                .child(vault::label(visible, cx))
                .child(
                    div().w(px(46.)).child(
                        self.control(field, cx)
                            .aria_label(t_args(aria, &[("label", &label)])),
                    ),
                )
        };
        compact_field(
            160.,
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(colors.space(1))
                        .child(vault::label(low.label(), cx))
                        .when(low == Field::PlayersMin, |row| {
                            row.child(local_filter_hint(active, cx))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(colors.space(2))
                        .child(bound(low, "maps.view.slots.min", "replays.range.minAria"))
                        .child(bound(high, "maps.view.slots.max", "replays.range.maxAria")),
                )
                .children(message.map(|message| {
                    div()
                        .text_size(px(11.))
                        .text_color(colors.error)
                        .child(message)
                })),
        )
    }

    pub(super) fn count_ranges_valid(&self, cx: &App) -> bool {
        [
            (Field::PlayersMin, Field::PlayersMax, 1),
            (Field::SlotsMin, Field::SlotsMax, 2),
        ]
        .into_iter()
        .all(|(low, high, min)| {
            count_range_error(&self.value(low, cx), &self.value(high, cx), min).is_none()
        })
    }

    /// Do not turn unfinished dates, invalid numbers or reversed ranges into
    /// empty bounds while typing. The visible controls remain untouched.
    pub(super) fn draft_valid(&self, cx: &App) -> bool {
        self.invalid_tab(cx).is_none()
    }

    fn raw_value(&self, field: Field, cx: &App) -> String {
        self.inputs
            .iter()
            .find(|(key, _)| *key == field)
            .map(|(_, input)| input.read(cx).value().trim().to_owned())
            .unwrap_or_default()
    }

    pub(super) fn invalid_tab(&self, cx: &App) -> Option<AdvancedTab> {
        let raw = |field| self.raw_value(field, cx);
        let after = self.value(Field::After, cx);
        let before = self.value(Field::Before, cx);
        if (!raw(Field::After).is_empty() && after.is_empty())
            || (!raw(Field::Before).is_empty() && before.is_empty())
            || (!after.is_empty() && !before.is_empty() && after > before)
        {
            return Some(AdvancedTab::Match);
        }
        let slot = raw(Field::Slot);
        if !self.count_ranges_valid(cx)
            || (!slot.is_empty() && !slot.parse::<i32>().is_ok_and(|value| value > 0))
        {
            return Some(AdvancedTab::Players);
        }
        for (tab, lo, hi, min, max, integer) in [
            (
                AdvancedTab::Match,
                Field::DurationMin,
                Field::DurationMax,
                0.,
                60.,
                true,
            ),
            (
                AdvancedTab::Players,
                Field::RatingMin,
                Field::RatingMax,
                -1000.,
                4000.,
                true,
            ),
            (
                AdvancedTab::Map,
                Field::SizeMin,
                Field::SizeMax,
                0.,
                40.,
                true,
            ),
            (
                AdvancedTab::Replay,
                Field::ReviewMin,
                Field::ReviewMax,
                0.,
                5.,
                false,
            ),
        ] {
            if !valid_numeric_range(&raw(lo), &raw(hi), min, max, integer) {
                return Some(tab);
            }
        }
        None
    }

    fn number(&self, field: Field, cx: &App) -> Option<f32> {
        self.value(field, cx).trim().parse().ok()
    }

    fn set_text(&self, field: Field, text: String, window: &mut Window, cx: &mut App) {
        if let Some((_, input)) = self.inputs.iter().find(|(key, _)| *key == field) {
            if input.read(cx).value().as_ref() != text {
                input.update(cx, |state, cx| state.set_value(text, window, cx));
            }
        }
    }

    /// Puts each slider where its two fields say, after the fields changed
    /// some other way (a preset, Clear, a saved search, typing).
    fn sync_sliders(&self, changed: Option<Field>, window: &mut Window, cx: &mut App) {
        for (low, slider) in &self.sliders {
            let Some((high, min, max, _, _)) = range_spec(*low) else {
                continue;
            };
            if changed.is_some_and(|field| field != *low && field != high) {
                continue;
            }
            let from = self.number(*low, cx).unwrap_or(min).clamp(min, max);
            let to = self.number(high, cx).unwrap_or(max).clamp(min, max);
            let value = SliderValue::Range(from.min(to), to.max(from));
            if slider.read(cx).value() != value {
                slider.update(cx, |state, cx| state.set_value(value, window, cx));
            }
        }
    }

    fn recent_selected(&self, cx: &App) -> bool {
        self.value(Field::After, cx) == filters::near_date(365)
    }

    fn recent_filter(&self, cx: &mut Context<ReplaysView>) -> AnyElement {
        Checkbox::new("replays-recent-only")
            .search_panel_label(cx, t("replays.search.recentOnly"))
            .tooltip(crate::i18n::label("replays.search.recentOnlyHint"))
            .checked(self.recent_selected(cx))
            .on_click(cx.listener(|view, checked: &bool, window, cx| {
                let form = &mut view.online_form;
                form.all_time_after = !*checked;
                let date = if *checked {
                    crate::datetime::date_field_text(&filters::near_date(365))
                } else {
                    String::new()
                };
                form.set_text(Field::After, date, window, cx);
                view.queue_filter_search(true, cx);
                cx.notify();
            }))
            .into_any_element()
    }

    fn short_selected(&self, online: bool, cx: &App) -> bool {
        if online {
            self.bound(Field::DurationMin, 0, 60, cx) == Some(SHORT_GAME_MINUTES)
        } else {
            self.min_duration.is_some()
        }
    }

    fn short_filter(&self, online: bool, cx: &mut Context<ReplaysView>) -> AnyElement {
        let short = self.short_selected(online, cx);
        Checkbox::new(if online {
            "replays-online-hide-short"
        } else {
            "replays-short"
        })
        .search_panel_label(cx, t("replays.search.hideShort"))
        .tooltip(t_args(
            "replays.search.hideShortHint",
            &[("minutes", &SHORT_GAME_MINUTES.to_string())],
        ))
        .checked(short)
        .on_click(cx.listener(move |view, checked: &bool, window, cx| {
            if online {
                let form = &view.online_form;
                form.set_text(
                    Field::DurationMin,
                    if *checked {
                        SHORT_GAME_MINUTES.to_string()
                    } else {
                        String::new()
                    },
                    window,
                    cx,
                );
                form.sync_sliders(Some(Field::DurationMin), window, cx);
            } else {
                view.local_form.min_duration = checked.then_some(SHORT_GAME_MINUTES);
            }
            view.queue_filter_search(online, cx);
            cx.notify();
        }))
        .into_any_element()
    }

    fn exact_filter(&self, online: bool, cx: &mut Context<ReplaysView>) -> AnyElement {
        Checkbox::new("replays-exact")
            .search_panel_label(cx, t("replays.search.exactNameShort"))
            .flex_row_reverse()
            .tooltip(crate::i18n::label("replays.search.exactPlayerHint"))
            .checked(self.exact)
            .on_click(cx.listener(move |view, checked: &bool, _, cx| {
                view.form_mut(online).exact = *checked;
                view.queue_filter_search(online, cx);
                cx.notify();
            }))
            .into_any_element()
    }

    fn only_filter(&self, online: bool, cx: &mut Context<ReplaysView>) -> AnyElement {
        Checkbox::new("replays-only")
            .search_panel_label(
                cx,
                t(if online {
                    "replays.filters.rankedGamesOnly"
                } else {
                    "replays.search.watchableOnly"
                }),
            )
            .checked(self.only)
            .on_click(cx.listener(move |view, checked: &bool, _, cx| {
                view.form_mut(online).only = *checked;
                view.queue_filter_search(online, cx);
                cx.notify();
            }))
            .into_any_element()
    }

    fn input_state(&self, field: Field) -> &Entity<InputState> {
        &self
            .inputs
            .iter()
            .find(|(key, _)| *key == field)
            .expect("filter input")
            .1
    }

    fn control(&self, field: Field, cx: &App) -> Input {
        let input = self.input_state(field);
        let control = Input::new(input)
            .small()
            .min_h(px(34.))
            // The search panel's fields sit on the page colour.
            .bg(tokens(cx).bg)
            // The web search panel field: 34 px, 13 px text.
            .text_size(px(13.))
            .aria_label(t(field.label()));
        match field {
            Field::After => date_input::date_input("replays-after", input, control, false, cx),
            Field::Before => date_input::date_input("replays-before", input, control, false, cx),
            _ => control,
        }
    }

    fn input_field(&self, field: Field, cx: &App) -> AnyElement {
        let labelled = if field == Field::Slot {
            super::slots::field(self.control(field, cx), cx)
        } else if field.is_date() {
            vault::field(field.label(), self.control(field, cx), cx)
        } else {
            div().min_w_0().child(self.control(field, cx))
        };
        let hint = match field {
            Field::Player => Some("replays.search.playerTooltip"),
            Field::Title => Some("replays.search.titleTooltip"),
            _ => None,
        };
        let labelled = labelled
            .id(SharedString::from(format!(
                "replay-search-field-{}",
                field.label()
            )))
            .when_some(hint, |node, key| {
                node.tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(t(key)).build(window, cx)
                })
            });
        match field {
            Field::Id => labelled
                .w(px(100.))
                .max_w_full()
                .flex_none()
                .into_any_element(),
            Field::Player | Field::Map => labelled
                .flex_grow(1.)
                .flex_shrink(1.)
                .flex_basis(px(142.))
                .min_w(px(130.))
                .max_w(px(160.))
                .into_any_element(),
            // Advanced inputs already live inside compact_field. A second
            // minimum width can escape that wrapper and overlap its neighbour.
            _ => labelled.min_w_0().max_w_full().into_any_element(),
        }
    }

    fn online_choices(
        &self,
        core: &Entity<Core>,
        advanced: bool,
        cx: &mut Context<ReplaysView>,
    ) -> Vec<AnyElement> {
        use super::filters::{choices, options, toggle, COOP, FACTIONS, GAME_TYPES, VICTORIES};
        if advanced {
            return vec![
                choices(
                    "replays-factions",
                    "replays.filters.faction",
                    "replays.filters.anyTag",
                    options(FACTIONS),
                    &self.factions,
                    |view, value, _, cx| {
                        toggle(&mut view.online_form.factions, value);
                        view.queue_filter_search(true, cx);
                        cx.notify();
                    },
                    cx,
                ),
                choices(
                    "replays-victory",
                    "replays.filters.victoryCondition",
                    "replays.filters.anyTag",
                    options(VICTORIES),
                    &self.victory,
                    |view, value, _, cx| {
                        toggle(&mut view.online_form.victory, value);
                        view.queue_filter_search(true, cx);
                        cx.notify();
                    },
                    cx,
                ),
            ];
        }

        let (mut modes, types) = core.read(cx).read(|state| {
            let modes = state
                .leaderboard
                .rating_leaderboards
                .iter()
                .map(|board| board.technical_name.clone())
                .collect::<Vec<_>>();
            let types = GAME_TYPES
                .iter()
                .copied()
                .filter(|(id, _)| {
                    state.replays.featured_mods.is_empty()
                        || state.replays.featured_mods.iter().any(|value| value == id)
                })
                .collect::<Vec<_>>();
            (modes, types)
        });
        modes.retain(|name| name != "global" && name != COOP);
        let modes = std::iter::once(("global".into(), t("replays.search.mode.custom")))
            .chain(modes.into_iter().map(|name| {
                let label = crate::views::leaderboard::format::leaderboard_label(&name);
                (name, label)
            }))
            .chain(std::iter::once((
                COOP.into(),
                t("replays.search.mode.coop"),
            )))
            .collect();
        let mut selected_modes = self.leaderboards.clone();
        if self.featured_mods.iter().any(|value| value == COOP) {
            selected_modes.push(COOP.into());
        }
        let selected_types = self
            .featured_mods
            .iter()
            .filter(|value| value.as_str() != COOP)
            .cloned()
            .collect::<Vec<_>>();
        vec![
            filters::choices_with_action(
                "replays-game-mode",
                "replays.search.gameMode",
                "replays.search.mode.any",
                modes,
                &selected_modes,
                |view, value, _, cx| {
                    let form = &mut view.online_form;
                    match value {
                        None => {
                            form.leaderboards.clear();
                            form.featured_mods.retain(|value| value != COOP);
                        }
                        Some(COOP) => toggle(&mut form.featured_mods, value),
                        _ => toggle(&mut form.leaderboards, value),
                    }
                    view.queue_filter_search(true, cx);
                    cx.notify();
                },
                None,
                false,
                cx,
            ),
            choices(
                "replays-game-type",
                "lobby.host.gameType",
                "replays.filters.anyTag",
                options(&types),
                &selected_types,
                |view, value, _, cx| {
                    let mods = &mut view.online_form.featured_mods;
                    if value.is_none() {
                        mods.retain(|entry| entry == COOP);
                    } else {
                        toggle(mods, value);
                    }
                    view.queue_filter_search(true, cx);
                    cx.notify();
                },
                cx,
            ),
        ]
    }

    fn tag_choices(
        &self,
        core: &Entity<Core>,
        online: bool,
        cx: &mut Context<ReplaysView>,
    ) -> AnyElement {
        let choices = core.read(cx).read(|state| {
            let mut tags = std::collections::BTreeMap::new();
            for note in &state.settings.social.replay_notes {
                if !online || note.replay_id > 0 {
                    for tag in &note.tags {
                        tags.entry(tag.to_lowercase())
                            .or_insert_with(|| tag.clone());
                    }
                }
            }
            tags.into_iter().collect()
        });
        let manage_core = core.clone();
        filters::choices_with_action(
            "replays-tag-filter",
            "replays.filters.yourTags",
            "replays.filters.anyTag",
            choices,
            &self.tags(cx),
            move |view, value, window, cx| {
                let form = view.form_mut(online);
                let mut tags = form.tags(cx);
                filters::toggle(&mut tags, value);
                form.set_tags(&tags, window, cx);
                view.queue_filter_search(online, cx);
                cx.notify();
            },
            Some((
                "replays.tags.manage",
                std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                    super::tags::open(manage_core.clone(), window, cx)
                }),
            )),
            true,
            cx,
        )
    }

    fn has_mode(&self, online: bool) -> bool {
        if online {
            !self.leaderboards.is_empty()
                || self.featured_mods.iter().any(|name| name == filters::COOP)
        } else {
            self.game_mode != 0
        }
    }

    fn advanced_tab_counts(&self, cx: &App) -> [usize; 4] {
        let active = |field| !self.value(field, cx).is_empty();
        let range = |low, high| active(low) || active(high);
        let after = self.value(Field::After, cx);
        let before = self.value(Field::Before, cx);
        let date = (!after.is_empty() && after != ALL_TIME_AFTER && !self.recent_selected(cx))
            || !before.is_empty()
            || (!self.raw_value(Field::After, cx).is_empty() && after.is_empty())
            || (!self.raw_value(Field::Before, cx).is_empty() && before.is_empty());
        let count = |flags: &[bool]| flags.iter().filter(|&&active| active).count();
        [
            count(&[
                self.featured_mods.iter().any(|name| name != filters::COOP),
                !self.victory.is_empty(),
                date,
                active(Field::Title),
                active(Field::Host),
                hidden_duration_filter(
                    &self.value(Field::DurationMin, cx),
                    &self.value(Field::DurationMax, cx),
                    self.short_selected(true, cx),
                ),
            ]),
            count(&[
                range(Field::RatingMin, Field::RatingMax),
                range(Field::PlayersMin, Field::PlayersMax),
                range(Field::SlotsMin, Field::SlotsMax),
                active(Field::Slot),
                !self.factions.is_empty(),
            ]),
            count(&[
                range(Field::SizeMin, Field::SizeMax),
                active(Field::MapAuthor),
                self.ranked_map_only,
            ]),
            count(&[
                range(Field::ReviewMin, Field::ReviewMax),
                !self.tags(cx).is_empty(),
            ]),
        ]
    }

    fn advanced_count(&self, online: bool, cx: &App) -> usize {
        if online {
            return self.advanced_tab_counts(cx).into_iter().sum();
        }
        let fields = [
            Field::Slot,
            Field::Title,
            Field::Note,
            Field::Recorder,
            Field::Mod,
            Field::SimMod,
        ];
        let count = fields
            .iter()
            .filter(|&&field| !self.value(field, cx).is_empty())
            .count();
        let after = self.value(Field::After, cx);
        count
            + [
                self.only,
                !self.tags(cx).is_empty(),
                (!after.is_empty() && after != ALL_TIME_AFTER)
                    || !self.value(Field::Before, cx).is_empty(),
                !self.value(Field::RatingMin, cx).is_empty()
                    || !self.value(Field::RatingMax, cx).is_empty(),
                self.status != 0,
                self.min_duration.is_some(),
            ]
            .into_iter()
            .filter(|active| *active)
            .count()
    }

    fn advanced_label(&self, online: bool, cx: &App) -> String {
        if self.advanced {
            return t("replays.search.fewerFilters");
        }
        let count = self.advanced_count(online, cx);
        if count == 0 {
            t("replays.search.moreFilters")
        } else {
            t_args(
                "replays.search.moreFiltersCount",
                &[("count", &count.to_string())],
            )
        }
    }

    fn presets(
        &self,
        core: &Entity<Core>,
        online: bool,
        cx: &mut Context<ReplaysView>,
    ) -> Vec<AnyElement> {
        let player = core
            .read(cx)
            .read(|state| state.auth.player.as_ref().map(|player| player.name.clone()));
        let own = self.exact
            && player
                .as_ref()
                .is_some_and(|name| self.player(cx).eq_ignore_ascii_case(name));
        [
            "replays.search.preset.newest",
            "replays.search.preset.myReplays",
        ]
        .into_iter()
        .enumerate()
        .map(|(index, key)| {
            let mine = index == 1;
            let player = player.clone();
            vault::preset(("replays-preset", index), key, own == mine)
                .disabled(mine && player.is_none())
                .on_click(cx.listener(move |view, _, window, cx| {
                    if online {
                        if !view.ensure_valid_online_search(cx) {
                            return;
                        }
                        let mut query = view.online_draft(cx);
                        query.player = if mine {
                            player.clone().unwrap_or_default()
                        } else {
                            String::new()
                        };
                        query.player_slot = None;
                        query.exact_player = true;
                        query.min_review_score = None;
                        query.after = if mine {
                            filters::near_date(365)
                        } else {
                            String::new()
                        };
                        view.online_form.sync_online(&query, window, cx);
                        view.run_search(cx);
                    } else {
                        let mut query = view.local_form.encode_local(cx);
                        query["player"] = json!(if mine {
                            player.as_deref().unwrap_or("")
                        } else {
                            ""
                        });
                        query["exactPlayer"] = json!(true);
                        query["playerSlot"] = Value::Null;
                        query["after"] = json!("");
                        view.local_form.restore_local(&query, window, cx);
                        view.apply_local_search(cx);
                    }
                }))
                .into_any_element()
        })
        .collect()
    }

    fn sort_menu(&self, online: bool, cx: &mut Context<ReplaysView>) -> impl IntoElement {
        let keys: Vec<_> = if online {
            ONLINE_SORTS.iter().map(|(_, key)| *key).collect()
        } else {
            LOCAL_SORTS.to_vec()
        };
        let current = self.sort;
        let weak = cx.weak_entity();
        vault::sized_field_select("replays-order", t(keys[current]), px(14.), cx)
            .accessibility_label(format!(
                "{}: {}",
                t("replays.search.sortBy"),
                t(keys[current])
            ))
            .tooltip(t("replays.search.sortBy"))
            .accessible_menu(move |menu, _, _| {
                keys.iter().enumerate().fold(menu, |menu, (index, key)| {
                    let weak = weak.clone();
                    menu.item(
                        PopupMenuItem::new(t(key))
                            .checked(index == current)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.form_mut(online).sort = index;
                                    this.apply_result_order(online, cx);
                                });
                            }),
                    )
                })
            })
    }

    fn status_menu(&self, cx: &mut Context<ReplaysView>) -> impl IntoElement {
        let current = self.status;
        let label = |status: Option<LocalReplayStatus>| {
            status.map_or("replays.search.status.all", status_filter_label)
        };
        let weak = cx.weak_entity();
        vault::sized_field_select(
            "replays-file-status",
            t(label(LOCAL_STATUSES[current])),
            px(14.),
            cx,
        )
        .accessible_menu(move |menu, _, _| {
            LOCAL_STATUSES
                .iter()
                .enumerate()
                .fold(menu, |menu, (index, status)| {
                    let weak = weak.clone();
                    menu.item(
                        PopupMenuItem::new(t(label(*status)))
                            .checked(index == current)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.local_form.status = index;
                                    this.queue_filter_search(false, cx);
                                    cx.notify();
                                });
                            }),
                    )
                })
        })
    }

    fn mode_menu(&self, cx: &mut Context<ReplaysView>) -> impl IntoElement {
        let current = self.game_mode;
        let weak = cx.weak_entity();
        vault::sized_field_select("replays-local-mode", t(LOCAL_MODES[current].1), px(14.), cx)
            .accessibility_label(format!(
                "{}: {}",
                t("replays.search.gameMode"),
                t(LOCAL_MODES[current].1)
            ))
            .accessible_menu(move |menu, _, _| {
                LOCAL_MODES
                    .iter()
                    .enumerate()
                    .fold(menu, |menu, (index, (_, label))| {
                        let weak = weak.clone();
                        menu.item(
                            PopupMenuItem::new(t(label))
                                .checked(index == current)
                                .on_click(move |_, _, cx| {
                                    let _ = weak.update(cx, |view, cx| {
                                        view.local_form.game_mode = index;
                                        view.queue_filter_search(false, cx);
                                        cx.notify();
                                    });
                                }),
                        )
                    })
            })
    }

    pub fn encode_local(&self, cx: &App) -> Value {
        let mut query = json!(self.query(&ReplayQuery::default(), cx));
        // Keep the local archive format readable by the web client.
        let values = query
            .as_object_mut()
            .expect("the replay query is an object");
        values.retain(|key, _| {
            matches!(
                key.as_str(),
                "player"
                    | "exactPlayer"
                    | "playerSlot"
                    | "map"
                    | "replayId"
                    | "title"
                    | "minRating"
                    | "maxRating"
                    | "minDurationMinutes"
                    | "after"
                    | "before"
                    | "sortDescending"
            )
        });
        values.extend([
            ("mod".into(), json!(self.value(Field::Mod, cx))),
            ("gameMode".into(), json!(LOCAL_MODES[self.game_mode].0)),
            ("note".into(), json!(self.value(Field::Note, cx))),
            ("tags".into(), json!(split(&self.value(Field::Tags, cx)))),
            ("recorder".into(), json!(self.value(Field::Recorder, cx))),
            ("simMod".into(), json!(self.value(Field::SimMod, cx))),
            (
                "status".into(),
                LOCAL_STATUSES[self.status].map_or_else(|| json!("all"), |status| json!(status)),
            ),
            ("onlyWatchable".into(), json!(self.only)),
            ("sortBy".into(), json!(LOCAL_SORT_VALUES[self.sort])),
        ]);
        query
    }

    pub fn restore_local(&mut self, record: &Value, window: &mut Window, cx: &mut App) {
        for (field, input) in &self.inputs {
            let key = match field {
                Field::Player => "player",
                Field::Map => "map",
                Field::Title => "title",
                Field::Id => "replayId",
                Field::Mod => "mod",
                Field::RatingMin => "minRating",
                Field::RatingMax => "maxRating",
                Field::Slot => "playerSlot",
                Field::After => "after",
                Field::Before => "before",
                Field::Recorder => "recorder",
                Field::SimMod => "simMod",
                Field::Note => "note",
                Field::Tags => "tags",
                _ => continue,
            };
            let value = match &record[key] {
                Value::String(value) => value.clone(),
                Value::Number(number) => number.to_string(),
                Value::Array(values) => values
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", "),
                _ => String::new(),
            };
            input.update(cx, |state, cx| state.set_value(value, window, cx));
        }
        self.sort = LOCAL_SORT_VALUES
            .iter()
            .position(|&sort| record["sortBy"].as_str() == Some(sort))
            .unwrap_or(0);
        let status = serde_json::from_value::<LocalReplayStatus>(record["status"].clone()).ok();
        self.status = LOCAL_STATUSES
            .iter()
            .position(|&candidate| candidate == status)
            .unwrap_or(0);
        self.game_mode = LOCAL_MODES
            .iter()
            .position(|(mode, _)| record["gameMode"].as_str() == Some(mode))
            .unwrap_or(0);
        self.descending = record["sortDescending"].as_bool().unwrap_or(true);
        self.exact = record["exactPlayer"].as_bool().unwrap_or(true);
        self.only = record["onlyWatchable"].as_bool().unwrap_or(false);
        self.min_duration = record["minDurationMinutes"]
            .as_i64()
            .and_then(|value| i32::try_from(value).ok())
            .filter(|value| *value > 0);
    }
}

/// Validate optional integer bounds without discarding partial text or
/// silently submitting an inverted interval.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CountRangeError {
    Bounds,
    Order,
}

fn count_range_error(low: &str, high: &str, min: i32) -> Option<CountRangeError> {
    let parse = |text: &str| {
        if text.is_empty() {
            Ok(None)
        } else {
            text.parse::<i32>()
                .ok()
                .filter(|value| (min..=16).contains(value))
                .map(Some)
                .ok_or(CountRangeError::Bounds)
        }
    };
    match (parse(low), parse(high)) {
        (Ok(Some(low)), Ok(Some(high))) if low > high => Some(CountRangeError::Order),
        (Ok(_), Ok(_)) => None,
        _ => Some(CountRangeError::Bounds),
    }
}

fn valid_numeric_range(low: &str, high: &str, min: f64, max: f64, integer: bool) -> bool {
    let parse = |text: &str| {
        if text.is_empty() {
            Ok(None)
        } else {
            (if integer {
                text.parse::<i32>().ok().map(f64::from)
            } else {
                text.parse::<f64>().ok()
            })
            .filter(|value| *value >= min && *value <= max && (!integer || value.fract() == 0.))
            .map(Some)
            .ok_or(())
        }
    };
    match (parse(low), parse(high)) {
        (Ok(Some(low)), Ok(Some(high))) => low <= high,
        (Ok(_), Ok(_)) => true,
        _ => false,
    }
}

// A five-minute minimum is already displayed by the main-row checkbox.
// A different minimum, an invalid typed value, or a maximum remains hidden.
fn hidden_duration_filter(min: &str, max: &str, short_selected: bool) -> bool {
    (!min.is_empty() && !short_selected) || !max.is_empty()
}

fn effective_after(value: String, all_time: bool) -> String {
    if value.is_empty() && all_time {
        ALL_TIME_AFTER.into()
    } else {
        value
    }
}

/// How a slider's values read.
#[derive(Clone, Copy)]
enum Unit {
    Plain,
    Minutes,
    Kilometres,
    Stars,
}

/// Keep the width of a control independent of the width of its group.
/// On a narrow window the outer width is capped by the available line.
fn compact_field(width: f32, control: impl IntoElement) -> AnyElement {
    div()
        .w(px(width))
        .max_w_full()
        .min_w_0()
        .flex_none()
        .child(control)
        .into_any_element()
}

/// A modifier travels with the control it changes, even when the pair must
/// wrap onto a separate line. At very small widths its two children can wrap.
fn related_filter(control: AnyElement, action: AnyElement, cx: &App) -> AnyElement {
    div()
        .min_w_0()
        .max_w_full()
        .flex_none()
        .flex()
        .flex_wrap()
        .items_end()
        .gap(tokens(cx).space(2))
        .child(control)
        .child(action)
        .into_any_element()
}

/// Explicit rows share their column starts and keep their original field
/// order as controls wrap on narrower windows.
fn filter_rows(rows: Vec<Vec<AnyElement>>, cx: &App) -> Vec<AnyElement> {
    let colors = tokens(cx);
    vec![div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(colors.space(2))
        .children(rows.into_iter().map(|row| {
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_end()
                .gap_x(colors.space(3))
                .gap_y(colors.space(2))
                .children(row)
        }))
        .into_any_element()]
}

/// Keep the two matching columns together; only break the pair when
/// the entire available width is narrower than both columns.
fn filter_pair(total_width: f32, left: AnyElement, right: AnyElement, cx: &App) -> AnyElement {
    let colors = tokens(cx);
    div()
        .w(px(total_width) + colors.space(3))
        .max_w_full()
        .min_w_0()
        .flex_none()
        .flex()
        .flex_wrap()
        .items_end()
        .gap_x(colors.space(3))
        .gap_y(colors.space(2))
        .child(left)
        .child(right)
        .into_any_element()
}

/// Pair groups at a large content width. The Match/Map column gets three
/// fifths for the wider range controls; each group still wraps internally.
fn filter_columns(left: AnyElement, right: AnyElement, cx: &App) -> AnyElement {
    div()
        .min_w_0()
        .grid()
        .grid_cols(5)
        .items_start()
        .gap(tokens(cx).space(4))
        .child(div().col_span(3).min_w_0().child(left))
        .child(div().col_span(2).min_w_0().child(right))
        .into_any_element()
}

/// An online logical row, named for accessibility without occupying visual
/// space with a section heading. Preserve field order and wrapping.
fn filter_row(label: &'static str, fields: Vec<AnyElement>, cx: &App) -> AnyElement {
    let colors = tokens(cx);
    div()
        .id(label)
        .role(Role::Group)
        .aria_label(t(label))
        .w_full()
        .min_w_0()
        .flex()
        .flex_wrap()
        .items_end()
        .gap_x(colors.space(3))
        .gap_y(colors.space(2))
        .children(fields)
        .into_any_element()
}

/// A quiet group heading, not a separate card or an additional disclosure.
/// Put headings at the left when there is room, above the controls otherwise.
fn filter_group(label: &'static str, fields: Vec<AnyElement>, wide: bool, cx: &App) -> AnyElement {
    let colors = tokens(cx);
    div()
        .id(label)
        .role(Role::Group)
        .aria_label(t(label))
        .min_w_0()
        .flex()
        .when(!wide, |group| group.flex_col())
        .items_start()
        .gap(colors.space(2))
        .child(
            div()
                .when(wide, |heading| heading.w(px(100.)).flex_none().pt(px(6.)))
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(t(label)),
        )
        .child(
            div()
                .min_w_0()
                .when(wide, |controls| controls.flex_1())
                .when(!wide, |controls| controls.w_full())
                .flex()
                .flex_wrap()
                .items_end()
                .gap_x(colors.space(3))
                .gap_y(colors.space(2))
                .children(fields),
        )
        .into_any_element()
}

/// The ranges the web panel draws as sliders: the high field, the scale's
/// ends and step, and how a value reads (`VaultSearch.tsx`,
/// `AdvancedReplayFilters.tsx`).
fn range_spec(low: Field) -> Option<(Field, f32, f32, f32, Unit)> {
    Some(match low {
        Field::RatingMin => (Field::RatingMax, -1000., 4000., 50., Unit::Plain),
        Field::DurationMin => (Field::DurationMax, 0., 60., 1., Unit::Minutes),
        Field::SizeMin => (Field::SizeMax, 0., 40., 1., Unit::Kilometres),
        Field::ReviewMin => (Field::ReviewMax, 0., 5., 0.5, Unit::Stars),
        _ => return None,
    })
}

#[derive(Clone, Default, PartialEq)]
pub(super) struct LocalFilters {
    pub(super) query: ReplayQuery,
    recorder: String,
    sim_mod: String,
    pub(super) note: String,
    pub(super) tags: Vec<String>,
    mode: &'static str,
    featured_mod: String,
    watchable: bool,
    status: Option<LocalReplayStatus>,
    pub(super) sort: usize,
}

impl LocalFilters {
    pub fn uses_notes(&self) -> bool {
        !self.note.is_empty() || !self.tags.is_empty()
    }

    pub fn uses_map_names(&self) -> bool {
        self.sort == 2 || !self.query.map.is_empty()
    }

    pub fn set_order(&mut self, form: &Form) {
        self.sort = form.sort;
        self.query.sort_descending = form.descending;
    }

    pub fn sort(&self) -> (usize, bool) {
        (self.sort, self.query.sort_descending)
    }

    #[cfg(test)]
    pub fn indices<T: std::borrow::Borrow<LocalReplay>>(
        &self,
        replays: &[T],
        maps: &MapIndex,
        social: &faf_domain::state::settings::SocialPreferences,
    ) -> Vec<usize> {
        self.indices_with_notes(replays, maps, &social.replay_notes)
    }

    pub fn indices_with_notes<T: std::borrow::Borrow<LocalReplay>>(
        &self,
        replays: &[T],
        maps: &MapIndex,
        replay_notes: &[faf_domain::state::settings::ReplayNote],
    ) -> Vec<usize> {
        let query = &self.query;
        let map = query.map.to_lowercase();
        let title = query.title.to_lowercase();
        let players = query.player_names();
        let after = valid_date(&query.after);
        let until = valid_date(&query.before).map(|start| start + DAY);
        let filter_notes = self.uses_notes();
        let mut game_notes = HashMap::new();
        let mut file_notes = HashMap::new();
        if filter_notes {
            // Preserve replay_note_for's first-match and game-before-path semantics.
            for note in replay_notes {
                if note.replay_id > 0 {
                    game_notes.entry(note.replay_id).or_insert(note);
                } else if let Some(path) = note.path.as_deref() {
                    file_notes.entry(path).or_insert(note);
                }
            }
        }
        let mut indices: Vec<_> = replays
            .iter()
            .enumerate()
            .filter_map(|(index, replay)| {
                let replay = replay.borrow();
                if (after.is_some() || until.is_some())
                    && !in_local_dates(
                        local_timestamp(replay).into(),
                        after,
                        until,
                        crate::datetime::local_offset,
                    )
                {
                    return None;
                }
                let matches_note = !filter_notes
                    || (match replay.uid {
                        Some(uid) if uid > 0 => game_notes.get(&uid),
                        _ if !replay.path.is_empty() => {
                            file_notes.get(normalize_replay_path(&replay.path).as_str())
                        }
                        _ => None,
                    })
                    .is_some_and(|record| {
                        (self.note.is_empty() || {
                            let text = format!("{} {}", record.comment, record.tags.join(" "))
                                .to_lowercase();
                            self.note.split_whitespace().all(|word| text.contains(word))
                        }) && (self.tags.is_empty()
                            || record
                                .tags
                                .iter()
                                .any(|tag| self.tags.contains(&tag.to_lowercase())))
                    });
                let coop = replay.mod_name.eq_ignore_ascii_case("coop");
                let ladder = replay.mod_name.eq_ignore_ascii_case("ladder1v1");
                let matches_mode = match self.mode {
                    "coop" => coop,
                    "ladder_1v1" => ladder,
                    "custom" => !coop && !ladder,
                    _ => true,
                };
                let matches = matches_local_lineup(
                    &replay.teams,
                    &players,
                    query.exact_player,
                    query.player_slot,
                ) && matches_note
                    && matches_mode
                    && (!self.watchable || replay.watchable)
                    && self.status.is_none_or(|status| status == replay.status)
                    && (title.is_empty() || local_title(replay).to_lowercase().contains(&title))
                    && (map.is_empty()
                        || replay.map.to_lowercase().contains(&map)
                        || maps.display_name(&replay.map).to_lowercase().contains(&map))
                    && (self.recorder.is_empty()
                        || replay.recorder.to_lowercase().contains(&self.recorder))
                    && (self.sim_mod.is_empty()
                        || replay
                            .sim_mods
                            .iter()
                            .any(|value| value.to_lowercase().contains(&self.sim_mod)))
                    && (query.replay_id.is_empty()
                        || replay
                            .uid
                            .is_some_and(|uid| uid.to_string().contains(&query.replay_id)))
                    && (self.featured_mod.is_empty()
                        || replay.mod_name.to_lowercase().contains(&self.featured_mod))
                    && query.min_rating.is_none_or(|min| {
                        replay.average_rating.is_some_and(|rating| rating >= min)
                    })
                    && query.max_rating.is_none_or(|max| {
                        replay.average_rating.is_some_and(|rating| rating <= max)
                    })
                    && query.min_duration_minutes.is_none_or(|min| {
                        replay
                            .duration_seconds
                            .is_none_or(|duration| duration >= min * 60)
                    });
                matches.then_some(index)
            })
            .collect();
        if matches!(self.sort, 1 | 2) {
            let key = |&i: &usize| {
                let replay = replays[i].borrow();
                if self.sort == 1 {
                    local_title(replay)
                } else {
                    maps.display_name(&replay.map)
                }
                .to_lowercase()
            };
            // Reverse the key to preserve the original order of ties.
            if query.sort_descending {
                indices.sort_by_cached_key(|i| std::cmp::Reverse(key(i)));
            } else {
                indices.sort_by_cached_key(key);
            }
            return indices;
        }
        indices.sort_by(|&a, &b| {
            let (left, right) = (replays[a].borrow(), replays[b].borrow());
            let order = match self.sort {
                3 => local_player_count(left).cmp(&local_player_count(right)),
                4 => left.file_size_bytes.cmp(&right.file_size_bytes),
                _ => local_timestamp(left).cmp(&local_timestamp(right)),
            };
            if query.sort_descending {
                order.reverse()
            } else {
                order
            }
        });
        indices
    }
}

fn number_text(value: f32) -> String {
    if value.fract() == 0. {
        format!("{}", value as i64)
    } else {
        format!("{value:.1}")
    }
}

fn unit_text(value: f32, unit: Unit) -> String {
    let number = number_text(value);
    match unit {
        Unit::Plain => number,
        Unit::Minutes => format!("{number} min"),
        Unit::Kilometres => format!("{number} km"),
        Unit::Stars => format!("{number}\u{2605}"),
    }
}

fn split(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_lowercase)
        .collect()
}

pub(super) fn local_timestamp(replay: &LocalReplay) -> u32 {
    replay.start_time.unwrap_or(replay.modified_time)
}

pub(super) fn local_title(replay: &LocalReplay) -> &str {
    if replay.title.is_empty() {
        &replay.file_name
    } else {
        &replay.title
    }
}

fn matches_local_lineup(
    teams: &[faf_domain::state::replays::LocalReplayTeam],
    names: &[&str],
    exact: bool,
    slot: Option<i32>,
) -> bool {
    let players = || teams.iter().flat_map(|team| &team.players);
    if names.is_empty() {
        return slot.is_none_or(|slot| players().any(|player| player.start_spot == Some(slot)));
    }
    names.iter().enumerate().all(|(index, name)| {
        players().any(|player| {
            login_matches(&player.name, name, exact)
                && (index > 0 || slot.is_none_or(|slot| player.start_spot == Some(slot)))
        })
    })
}

/// The player count is the one filter the API cannot answer: the client
/// applies it to the pages it reads, so a page can come back short and the
/// total unknown. The web says so in a paragraph under the form whenever the
/// filter is set; here it is the tooltip of an info mark beside the field,
/// lit while the filter holds a value, so the form does not grow a block of
/// text few will read.
fn local_filter_hint(active: bool, cx: &App) -> AnyElement {
    let colors = tokens(cx);
    let note = t("replays.filters.localFilterNote");
    let tip = note.clone();
    div()
        .id("replay-player-count-hint")
        .role(Role::Image)
        .aria_label(note)
        .flex_none()
        .text_color(if active { colors.text } else { colors.subtle })
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .child(crate::theme::icon("info").size(px(13.)))
        .into_any_element()
}

pub(super) fn local_player_count(replay: &LocalReplay) -> i32 {
    if replay.num_players != 0 {
        replay.num_players
    } else {
        replay
            .teams
            .iter()
            .map(|team| team.players.len() as i32)
            .sum()
    }
}

const DAY: i64 = 86_400;

// Compare calendar labels on a common scale. Only instants within a day of
// a boundary can change sides in a real time zone. Use the offset at the
// replay itself there, so a change of daylight saving time stays correct.
fn in_local_dates(
    timestamp: i64,
    after: Option<i64>,
    until: Option<i64>,
    offset: impl FnOnce(i64) -> i64,
) -> bool {
    let near = |bound: i64| timestamp.abs_diff(bound) <= DAY as u64;
    let local = if after.is_some_and(near) || until.is_some_and(near) {
        timestamp + offset(timestamp)
    } else {
        timestamp
    };
    after.is_none_or(|start| local >= start) && until.is_none_or(|end| local < end)
}

fn valid_date(value: &str) -> Option<i64> {
    if value.len() != 10 {
        return None;
    }
    let seconds = crate::datetime::parse_instant(&format!("{value}T00:00:00Z"))?;
    (iso_date(seconds.try_into().ok()?) == value).then_some(seconds)
}

pub(super) fn local_iso_date(timestamp: i64) -> String {
    let local = crate::datetime::local(timestamp);
    format!("{:04}-{:02}-{:02}", local.year, local.month, local.day)
}

pub(super) fn iso_date(timestamp: u64) -> String {
    let (year, month, day) = crate::datetime::civil_from_days((timestamp / 86_400) as i64);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
#[path = "search_benchmark.rs"]
mod search_benchmark;

#[cfg(all(test, windows))]
impl ReplaysView {
    // Exercise the real input subscriptions, including keyboard submission.
    pub(crate) fn r14_test_edit(
        &mut self,
        field: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = match field {
            "name" => Field::Player,
            "author" => Field::Map,
            "after" => Field::After,
            "before" => Field::Before,
            "min_players" => Field::PlayersMin,
            "max_players" => Field::PlayersMax,
            _ => panic!("unknown replay test field"),
        };
        let online = self.source == ReplaysSection::Online;
        self.form_mut(online)
            .input_state(field)
            .update(cx, |input, cx| {
                input.set_value(value, window, cx);
                cx.emit(InputEvent::Change);
            });
    }

    pub(crate) fn r14_test_enter(&mut self, cx: &mut Context<Self>) {
        let online = self.source == ReplaysSection::Online;
        self.form_mut(online)
            .input_state(Field::Player)
            .update(cx, |_, cx| {
                cx.emit(InputEvent::PressEnter {
                    secondary: false,
                    shift: false,
                });
            });
    }

    pub(crate) fn r14_test_state(&self) -> (ReplayQuery, bool, usize) {
        let query = if self.source == ReplaysSection::Local {
            self.local_filters.query.clone()
        } else {
            self.online_request
                .clone()
                .unwrap_or_else(|| self.online_query.clone())
        };
        (
            query,
            self.filter_search.is_some(),
            self.filter_dispatch_count,
        )
    }

    pub(crate) fn r14_test_exact(&mut self, value: bool, cx: &mut Context<Self>) {
        let online = self.source == ReplaysSection::Online;
        self.form_mut(online).exact = value;
        self.queue_filter_search(online, cx);
    }

    pub(crate) fn r14_test_page(&mut self, page: u32, cx: &mut Context<Self>) {
        self.change_page(page, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{matches_local_lineup, range_spec, unit_text, valid_date, Field, Unit};
    use faf_domain::state::replays::{LocalReplayPlayer, LocalReplayTeam};

    #[test]
    fn visible_short_games_toggle_does_not_count_as_hidden_duration() {
        use super::hidden_duration_filter;
        assert!(!hidden_duration_filter("", "", false));
        assert!(!hidden_duration_filter("5", "", true));
        assert!(hidden_duration_filter("5", "30", true));
        assert!(hidden_duration_filter("10", "", false));
        assert!(hidden_duration_filter("-", "", false));
        assert!(hidden_duration_filter("", "30", false));
    }

    #[test]
    fn replay_draft_bounds_never_silently_drop_invalid_input() {
        use super::valid_numeric_range;
        assert!(valid_numeric_range("", "", 0., 5., false));
        assert!(valid_numeric_range("1.5", "4.5", 0., 5., false));
        assert!(!valid_numeric_range("4.5", "1.5", 0., 5., false));
        assert!(!valid_numeric_range("-", "4", -1000., 4000., true));
        assert!(!valid_numeric_range("1.0", "4", -1000., 4000., true));
        assert!(!valid_numeric_range("1e1", "40", 0., 60., true));
        assert!(!valid_numeric_range("NaN", "", 0., 5., false));
    }

    #[test]
    fn local_sort_keeps_ties_and_note_lookup_matches_the_domain() {
        use super::{LocalFilters, LocalReplay, LocalReplayStatus, MapIndex};
        use faf_domain::state::{normalize_replay_path, ReplayNote, SocialPreferences};
        let row = |name: &str, uid| LocalReplay {
            path: r"archive\one.fafreplay".into(),
            file_name: name.into(),
            uid,
            map: name.into(),
            title: name.into(),
            mod_name: "faf".into(),
            recorder: String::new(),
            start_time: None,
            duration_seconds: None,
            modified_time: 0,
            file_size_bytes: 0,
            num_players: 0,
            teams: vec![],
            average_rating: None,
            sim_mods: vec![],
            status: LocalReplayStatus::Complete,
            watchable: true,
            game_version: None,
        };
        let rows = [
            row("bravo", Some(42)),
            row("Alpha", None),
            row("BRAVO", Some(7)),
        ];
        let maps = MapIndex::default();
        let mut social = SocialPreferences::default();
        let mut filter = LocalFilters::default();
        for sort in [1, 2] {
            filter.sort = sort;
            filter.query.sort_descending = false;
            assert_eq!(filter.indices(&rows, &maps, &social), [1, 0, 2]);
            filter.query.sort_descending = true;
            assert_eq!(filter.indices(&rows, &maps, &social), [0, 2, 1]);
        }
        let note = |replay_id, path, text: &str| ReplayNote {
            replay_id,
            path,
            comment: text.into(),
            tags: vec![],
        };
        social.replay_notes = vec![
            note(42, None, "good"),
            note(42, None, "duplicate"),
            note(
                0,
                Some(normalize_replay_path("archive/one.fafreplay")),
                "good",
            ),
        ];
        for term in ["good", "duplicate"] {
            filter.note = term.into();
            let expected: Vec<_> = [0, 2, 1]
                .into_iter()
                .filter(|&i| {
                    let row: &LocalReplay = &rows[i];
                    social
                        .replay_note_for(row.uid.unwrap_or_default(), Some(&row.path))
                        .is_some_and(|note| note.comment == term)
                })
                .collect();
            assert_eq!(filter.indices(&rows, &maps, &social), expected);
        }
    }

    #[test]
    fn local_replay_slot_narrows_only_the_first_search_name() {
        let player = |name: &str, slot| LocalReplayPlayer {
            name: name.into(),
            faction: None,
            rating: None,
            ai: false,
            country: None,
            start_spot: Some(slot),
        };
        let teams = [LocalReplayTeam {
            team: "2".into(),
            players: vec![player("Alpha", 2), player("Bravo", 7)],
        }];
        assert!(matches_local_lineup(
            &teams,
            &["ALPHA", "bravo"],
            true,
            Some(2)
        ));
        assert!(!matches_local_lineup(
            &teams,
            &["ALPHA", "bravo"],
            true,
            Some(7)
        ));
        assert!(!matches_local_lineup(&teams, &["alp"], true, None));
        assert!(matches_local_lineup(&teams, &["alp"], false, Some(2)));
        assert!(matches_local_lineup(&teams, &[], true, Some(7)));
        assert!(!matches_local_lineup(&teams, &[], true, Some(1)));
    }

    #[test]
    fn exact_count_ranges_keep_blank_and_two_digit_bounds() {
        use super::{count_range_error, CountRangeError};
        assert_eq!(count_range_error("", "", 2), None);
        assert_eq!(count_range_error("12", "16", 2), None);
        assert_eq!(count_range_error("12", "", 2), None);
        assert_eq!(count_range_error("", "16", 2), None);
        assert_eq!(count_range_error("1", "12", 1), None);
        assert_eq!(
            count_range_error("1", "12", 2),
            Some(CountRangeError::Bounds)
        );
        assert_eq!(
            count_range_error("17", "", 2),
            Some(CountRangeError::Bounds)
        );
        assert_eq!(count_range_error("a", "", 2), Some(CountRangeError::Bounds));
        assert_eq!(
            count_range_error("12", "4", 2),
            Some(CountRangeError::Order)
        );
    }

    #[test]
    fn empty_date_presentation_preserves_all_time_query_marker() {
        use super::{effective_after, ALL_TIME_AFTER};
        assert_eq!(effective_after(String::new(), true), ALL_TIME_AFTER);
        assert_eq!(effective_after(String::new(), false), "");
        assert_eq!(effective_after("2020-05-01".into(), true), "2020-05-01");
    }

    #[test]
    fn replay_sliders_read_like_the_web_range_slider() {
        assert_eq!(unit_text(1250., Unit::Plain), "1250");
        assert_eq!(unit_text(-50., Unit::Plain), "-50");
        assert_eq!(unit_text(30., Unit::Minutes), "30 min");
        assert_eq!(unit_text(20., Unit::Kilometres), "20 km");
        assert_eq!(unit_text(3.5, Unit::Stars), "3.5\u{2605}");
        let (high, min, max, step, _) = range_spec(Field::ReviewMin).expect("review range");
        assert!(high == Field::ReviewMax && min == 0. && max == 5. && step == 0.5);
        assert!(range_spec(Field::SlotsMin).is_none());
        assert!(range_spec(Field::PlayersMin).is_none());
        assert!(range_spec(Field::SlotsMax).is_none());
    }

    #[test]
    fn local_replay_dates_require_real_calendar_days() {
        assert_eq!(valid_date("2024-02-29"), Some(1_709_164_800));
        assert_eq!(valid_date("2026-02-29"), None);
        assert_eq!(valid_date("2026-11-28T00:00:00Z"), None);
        assert_eq!(valid_date(""), None);
    }

    #[test]
    fn replay_filter_agrees_with_local_calendar_at_date_boundaries() {
        use super::{in_local_dates, DAY};
        let first = valid_date("2024-02-29").unwrap();
        for offset in [-43200, -3600, 0, 19800, 50400] {
            for delta in [-2 * DAY, -DAY, -1, 0, 1, DAY - 1, DAY, 2 * DAY] {
                let at = first + delta - offset;
                let local = crate::datetime::LocalTime::at(at, offset);
                let date = format!("{:04}-{:02}-{:02}", local.year, local.month, local.day);
                for (after, until) in [
                    (Some(first), Some(first + DAY)),
                    (None, Some(first + DAY)),
                    (Some(first), None),
                ] {
                    assert_eq!(
                        in_local_dates(at, after, until, |t| {
                            assert_eq!(t, at);
                            offset
                        }),
                        (after.is_none() || date.as_str() >= "2024-02-29")
                            && (until.is_none() || date.as_str() <= "2024-02-29")
                    );
                }
            }
        }
    }
}
