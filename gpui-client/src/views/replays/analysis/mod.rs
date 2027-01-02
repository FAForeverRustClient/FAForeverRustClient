//! Native replay analysis ("Insights") dialog opened from a replay's detail
//! modal.
//!
//! Ported from `ui/src/features/replays/analysis/`:
//! - `ReplayInsights.tsx`
//! - `ReplayOptionsPane.tsx`
//! - `ReplayChatPane.tsx`
//! - `ReplayActivityPane.tsx`
//! - `ReplayAnalysisPanels.tsx`
//! - `ReplayEventsPanel.tsx`
//! - `ReplayActivityChart.tsx`
//! - `ReplayHeatmap.tsx`
//! - `ReplayGameStats.tsx`
//! - `ReplayChartFrame.tsx`

mod activity_chart;
pub(in crate::views) mod build_flow_view;
pub(in crate::views) mod build_order;
mod chat_pane;
mod events_pane;
mod game_stats;
mod heatmap;
pub(super) mod icons;
mod layout;
mod model;
mod options_pane;
mod players_pane;

use crate::menu::AccessibleMenu;
use gpui_kit::component::scroll::ScrollableElement;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use crate::checkbox::Checkbox;
use faf_domain::protocol::vault_query::ModVaultQuery;
use faf_domain::state::replays::{replay_read_key, ReplayAnalysis, ReplayDetails, ReplayTeam};
use faf_domain::state::settings::ReplayChatTransfers;
use faf_domain::state::{
    ModsCommand, ModsSection, NavCommand, ReplayCommand, Tab, UnitHistoryCommand, UnitListStatus,
};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{Sizable, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_args, t_count};
use crate::tab_keys::tab_key_target;
use crate::theme::{icon, tokens};
use crate::views::leaderboard::format;
use crate::views::maps::vault;
use crate::views::play::maps::{MapIndex, PreviewCache};

use super::rows::ReplayItem;

use activity_chart::{ActivityChartState, UnitArt};
use chat_pane::ChatPane;
use events_pane::EventsPane;
use game_stats::{BuildKind, GameStatsState};
use heatmap::HeatmapState;
use layout::{empty_state, tab_pane};
use model::{activity_rows, format_game_time, ChatLane, ReplayEventKind};

static READ_OWNER: AtomicU32 = AtomicU32::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InsightTab {
    Options,
    Chat,
    Players,
    Events,
    Graph,
    Heatmap,
    Stats,
    Mods,
}

impl InsightTab {
    fn icon(self) -> &'static str {
        match self {
            Self::Options => "settings",
            Self::Chat => "chat",
            Self::Players => "users",
            Self::Events => "flag",
            Self::Graph => "activity",
            Self::Heatmap => "maps",
            Self::Stats => "leaderboard",
            Self::Mods => "mods",
        }
    }

    /// Tabs with the same number stand together in the navigation: the file
    /// itself, the players, the charts.
    fn group(self) -> u8 {
        match self {
            Self::Options | Self::Chat | Self::Mods => 0,
            Self::Players | Self::Events => 1,
            Self::Graph | Self::Heatmap | Self::Stats => 2,
        }
    }

    fn needs_analysis(self) -> bool {
        matches!(
            self,
            Self::Events | Self::Graph | Self::Heatmap | Self::Stats
        )
    }
}

#[derive(Clone, PartialEq, Eq)]
enum EnlargedChart {
    Activity,
    Heatmap,
    Stats(BuildKind),
}

/// Open the Replay Analysis ("Insights") dialog stacked over the replay detail
/// dialog. Immediately requests both `LoadDetails` and `LoadAnalysis` on
/// demand and cancels pending reads when closed.
pub(super) fn open(
    core: Entity<Core>,
    target: ReplayItem,
    title: String,
    teams: Vec<ReplayTeam>,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| ReplayInsightsDialog::new(core, target, title, teams, window, cx));
    window.open_dialog(cx, move |dialog, window, cx| {
        // `min(1480px, 96vw)` by `92vh`, centred. The view draws its own
        // heading and navigation up to the edges, so there is no padding.
        let viewport = window.viewport_size();
        let colors = tokens(cx);
        let on_close_view = view.clone();
        dialog
            .width(px(layout::dialog_width(window)))
            .margin_top(px(f32::from(viewport.height) * 0.04))
            .p(px(0.))
            .bg(colors.bg)
            .border_color(colors.border)
            .rounded(colors.radius("xl"))
            .on_close(move |_, window, cx| {
                on_close_view.update(cx, |this, cx| this.on_close(window, cx));
            })
            .child(view.clone())
    });
}

pub(super) struct ReplayInsightsDialog {
    pub(super) core: Entity<Core>,
    pub(super) target: ReplayItem,
    title: String,
    teams: Vec<ReplayTeam>,
    read_key: String,
    request_id: Option<u32>,
    pending_details: bool,
    pending_analysis: bool,
    shown_details: bool,

    tab: InsightTab,
    option_filter_input: Entity<InputState>,
    option_filter: String,

    chat_search_input: Entity<InputState>,
    chat_search: String,
    /// The lane shown where they do not all fit side by side.
    chat_lane: Option<ChatLane>,
    chat_transfers: ReplayChatTransfers,
    chat_from: Vec<String>,

    event_players: Vec<i32>,
    event_kinds: Vec<ReplayEventKind>,

    chat_pane: Option<ChatPane>,
    /// Only the rows in view are drawn: a replay can hold thousands of events.
    events_list: ListState,
    events_pane: Option<EventsPane>,

    pub(super) maps: MapIndex,
    pub(super) art: PreviewCache,
    cached_details: Option<Arc<ReplayDetails>>,
    cached_details_loading: bool,
    cached_details_error: Option<String>,
    cached_analysis: Option<Arc<ReplayAnalysis>>,
    cached_analysis_loading: bool,
    cached_analysis_error: Option<String>,
    cached_units: Rc<Vec<faf_domain::protocol::unit_history::UnitSummary>>,
    /// The units' names by upper-case id, and where their pictures are.
    unit_art: UnitArt,
    cached_player_count: Option<usize>,
    activity_chart: ActivityChartState,
    enlarged: Option<EnlargedChart>,
    heatmap: HeatmapState,
    game_stats: GameStatsState,
    scroll_handle: ScrollHandle,

    #[cfg(test)]
    test_fixture: Option<TestFixture>,

    /// One handle per tab, so the strip keeps its keyboard focus.
    tab_focus: Vec<FocusHandle>,
    /// The same for Game stats' own tabs.
    pub(super) stats_tab_focus: Vec<FocusHandle>,
    _subscriptions: [Subscription; 3],
}

#[cfg(test)]
#[derive(Clone)]
struct TestFixture {
    details: ReplayDetails,
    analysis: Option<Arc<ReplayAnalysis>>,
    units: Vec<faf_domain::protocol::unit_history::UnitSummary>,
}

impl ReplayInsightsDialog {
    fn new(
        core: Entity<Core>,
        target: ReplayItem,
        title: String,
        teams: Vec<ReplayTeam>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let uid = target.uid().unwrap_or_default();
        let read_key = replay_read_key(uid, target.path());

        let mut maps = MapIndex::default();
        let saved_transfers = core.read(cx).read(|state| {
            maps.refresh(&state.maps.vault);
            state.settings.browsing.replay_chat_transfers
        });

        let option_filter_input = vault::input(window, cx, "replays.detail.filterOptions", "");
        let chat_search_input = vault::input(window, cx, "replays.insights.searchChat", "");

        let opt_sub = cx.subscribe_in(&option_filter_input, window, |this, state, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.option_filter = state.read(cx).value().to_string();
                cx.notify();
            }
        });
        let chat_sub = cx.subscribe_in(&chat_search_input, window, |this, state, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.chat_search = state.read(cx).value().to_string();
                cx.notify();
            }
        });
        cx.on_release(|this: &mut Self, cx| this.art.clear(cx))
            .detach();
        let state_sub = cx.subscribe_in(&core, window, |this, _, event: &StateChanged, _, cx| {
            if event.touches(Slice::Maps) {
                this.core
                    .read(cx)
                    .read(|state| this.maps.refresh(&state.maps.vault));
            }
            if event.touches(Slice::Replays) {
                this.sync_read_lifecycle(cx);
            }
            if event.touches(Slice::Replays)
                || event.touches(Slice::UnitHistory)
                || event.touches(Slice::Settings)
            {
                this.sync_snapshot(event, cx);
            }
            if [
                Slice::Replays,
                Slice::UnitHistory,
                Slice::Maps,
                Slice::MapGenerator,
                Slice::Settings,
                Slice::Install,
            ]
            .into_iter()
            .any(|slice| event.touches(slice))
            {
                cx.notify();
            }
        });

        let heatmap = HeatmapState::new(window, cx);
        let mut dialog = Self {
            core,
            target,
            title,
            teams,
            read_key,
            request_id: None,
            pending_details: false,
            pending_analysis: false,
            shown_details: false,
            tab: InsightTab::Options,
            option_filter_input,
            option_filter: String::new(),
            chat_search_input,
            chat_search: String::new(),
            chat_lane: None,
            chat_transfers: saved_transfers,
            chat_from: Vec::new(),
            event_players: Vec::new(),
            event_kinds: Vec::new(),
            chat_pane: None,
            events_list: ListState::new(0, ListAlignment::Top, px(400.)),
            events_pane: None,
            maps,
            art: PreviewCache::default(),
            cached_details: None,
            cached_details_loading: false,
            cached_details_error: None,
            cached_analysis: None,
            cached_analysis_loading: false,
            cached_analysis_error: None,
            cached_units: Rc::new(Vec::new()),
            unit_art: UnitArt {
                game_path: String::new(),
                names: Rc::default(),
            },
            cached_player_count: None,
            activity_chart: ActivityChartState::default(),
            enlarged: None,
            heatmap,
            game_stats: GameStatsState::default(),
            scroll_handle: ScrollHandle::new(),
            #[cfg(test)]
            test_fixture: None,
            tab_focus: (0..10).map(|_| cx.focus_handle()).collect(),
            stats_tab_focus: (0..2).map(|_| cx.focus_handle()).collect(),
            _subscriptions: [opt_sub, chat_sub, state_sub],
        };
        dialog.sync_snapshot(&StateChanged([Slice::All].into()), cx);
        dialog.request_insights(cx);
        dialog
    }

    fn sync_snapshot(&mut self, event: &StateChanged, cx: &App) {
        let replays = event.touches(Slice::Replays);
        let units = event.touches(Slice::UnitHistory);
        let settings = event.touches(Slice::Settings);
        let key = &self.read_key;
        let mut details_changed = false;
        self.core.read(cx).read(|state| {
            if replays {
                let r = &state.replays;
                let next_details = r.replay_details.get(key);
                details_changed = match (&self.cached_details, next_details) {
                    (Some(old), Some(new)) => !Arc::ptr_eq(old, new),
                    (None, None) => false,
                    _ => true,
                };
                self.cached_details = next_details.cloned();
                self.cached_details_loading = r.details_loading.as_deref() == Some(key.as_str());
                self.cached_details_error = r
                    .details_error
                    .as_ref()
                    .filter(|e| e.key == *key)
                    .map(|e| e.reason.clone());
                self.cached_analysis = r.analysis.as_ref().filter(|a| a.key == *key).cloned();
                self.cached_analysis_loading = r.analysis_loading.as_deref() == Some(key.as_str());
                self.cached_analysis_error = r
                    .analysis_error
                    .as_ref()
                    .filter(|e| e.key == *key)
                    .map(|e| e.reason.clone());
            }
            if units && self.cached_units.as_ref() != &state.unit_history.units {
                self.cached_units = Rc::new(state.unit_history.units.clone());
                self.unit_art.names = Rc::new(
                    self.cached_units
                        .iter()
                        .filter_map(|unit| {
                            let name = unit.name.clone().or_else(|| unit.description.clone())?;
                            Some((unit.id.to_ascii_uppercase(), name))
                        })
                        .collect(),
                );
            }
            if settings {
                self.unit_art
                    .game_path
                    .clone_from(&state.settings.game_path);
            }
        });
        if details_changed {
            self.cached_player_count = self
                .cached_details
                .as_ref()
                .map(|d| activity_rows(&d.command_stats, &self.teams, d.sim_seconds).len());
        }
    }

    pub(super) fn send(&self, command: impl Into<faf_domain::AppCommand>, cx: &App) {
        self.core.read(cx).dispatch(command);
    }

    fn claim_request_id(&mut self) -> u32 {
        *self
            .request_id
            .get_or_insert_with(|| READ_OWNER.fetch_add(1, Ordering::Relaxed))
    }

    fn request_insights(&mut self, cx: &mut Context<Self>) {
        let uid = self.target.uid().unwrap_or_default();
        let local_path = self.target.path().map(str::to_owned);
        let key = self.read_key.clone();
        let (has_details, details_loading, has_analysis, analysis_loading) =
            self.core.read(cx).read(|state| {
                let r = &state.replays;
                (
                    r.replay_details.contains_key(&key),
                    r.details_loading.as_deref() == Some(key.as_str()),
                    r.analysis.as_ref().is_some_and(|a| a.key == key),
                    r.analysis_loading.as_deref() == Some(key.as_str()),
                )
            });
        let replacement = self.request_id.is_none();
        if !has_details && (!details_loading || replacement) {
            let request_id = Some(self.claim_request_id());
            self.pending_details = true;
            self.send(
                ReplayCommand::LoadDetails {
                    uid,
                    local_path: local_path.clone(),
                    request_id,
                },
                cx,
            );
        }
        if !has_analysis && (!analysis_loading || replacement) {
            let request_id = Some(self.claim_request_id());
            self.pending_analysis = true;
            self.send(
                ReplayCommand::LoadAnalysis {
                    uid,
                    local_path,
                    request_id,
                },
                cx,
            );
        }
        cx.notify();
    }

    fn sync_read_lifecycle(&mut self, cx: &mut Context<Self>) {
        let key = self.read_key.clone();
        let (has_details, details_loading, has_details_err, has_analysis, has_analysis_err) =
            self.core.read(cx).read(|state| {
                let r = &state.replays;
                (
                    r.replay_details.contains_key(&key),
                    r.details_loading.as_deref() == Some(key.as_str()),
                    r.details_error.as_ref().is_some_and(|e| e.key == key),
                    r.analysis.as_ref().is_some_and(|a| a.key == key),
                    r.analysis_error.as_ref().is_some_and(|e| e.key == key),
                )
            });
        if has_details || has_details_err {
            self.pending_details = false;
        }
        if has_analysis || has_analysis_err {
            self.pending_analysis = false;
        }
        if has_details {
            self.shown_details = true;
        } else if self.shown_details && !details_loading && !has_details_err {
            // Re-request if evicted from `REPLAY_DETAILS_KEPT` while open.
            self.shown_details = false;
            let request_id = Some(self.claim_request_id());
            self.pending_details = true;
            self.send(
                ReplayCommand::LoadDetails {
                    uid: self.target.uid().unwrap_or_default(),
                    local_path: self.target.path().map(str::to_owned),
                    request_id,
                },
                cx,
            );
        }
    }

    fn cancel_reads(&mut self, cx: &App) {
        let Some(request_id) = self.request_id.take() else {
            return;
        };
        if self.pending_details || self.pending_analysis {
            self.send(
                ReplayCommand::CancelReads {
                    uid: self.target.uid().unwrap_or_default(),
                    local_path: self.target.path().map(str::to_owned),
                    request_id: Some(request_id),
                },
                cx,
            );
        }
        self.pending_details = false;
        self.pending_analysis = false;
    }

    fn on_close(&mut self, window: &mut Window, cx: &mut App) {
        self.cancel_reads(cx);
        self.heatmap.cleanup(window, cx);
    }

    fn select_tab(&mut self, tab: InsightTab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.scroll_handle.set_offset(point(px(0.), px(0.)));
        // They name and sort the units of the build orders.
        if matches!(tab, InsightTab::Graph | InsightTab::Stats) {
            let idle = self
                .core
                .read(cx)
                .read(|state| state.unit_history.list_status == UnitListStatus::Idle);
            if idle {
                self.send(UnitHistoryCommand::LoadList, cx);
            }
        }
        cx.notify();
    }

    fn open_enlarged_chart(
        &mut self,
        chart: EnlargedChart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let parent = cx.entity().clone();
        let title = match &chart {
            EnlargedChart::Activity => t("replays.insights.graph"),
            EnlargedChart::Heatmap => t("replays.insights.heatmap"),
            EnlargedChart::Stats(kind) => kind.title(),
        };
        self.enlarged = Some(chart.clone());
        cx.notify();
        let zoomed_view = cx.new(|cx| {
            let sub = cx.observe(&parent, |_, _, cx| cx.notify());
            EnlargedChartView {
                parent: parent.clone(),
                chart,
                _sub: sub,
            }
        });
        cx.observe_release(&zoomed_view, |view, closed, cx| {
            if view.enlarged.as_ref() == Some(&closed.chart) {
                view.enlarged = None;
                cx.notify();
            }
        })
        .detach();
        window.open_dialog(cx, move |dialog, window, _| {
            let width = enlarged_width(window);
            dialog
                .title(title.clone())
                .width(px(width))
                .margin_top(px(16.))
                .child(zoomed_view.clone())
        });
    }

    fn open_mod_in_vault(&self, mod_name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.send(
            ModsCommand::SearchVault {
                query: ModVaultQuery {
                    search: mod_name,
                    ..Default::default()
                },
            },
            cx,
        );
        self.send(
            NavCommand::SelectModsSection {
                section: ModsSection::Vault,
            },
            cx,
        );
        self.send(NavCommand::Select { tab: Tab::Mods }, cx);
        window.close_all_dialogs(cx);
    }

    fn render_failure(&self, reason: &str, cx: &mut Context<Self>) -> impl IntoElement {
        crate::notice::StatusNotice::new(
            "replay-insights-failure",
            crate::notice::Tone::Error,
            format::plain_error(reason),
        )
        .detail(reason.to_owned())
        .action(
            vault::button("retry-replay-insights", "common.retry")
                .on_click(cx.listener(|this, _, _, cx| this.request_insights(cx))),
        )
    }

    fn render_loading(&self, label_key: &str, cx: &App) -> Stateful<Div> {
        empty_state("hourglass", t(label_key), cx)
            .id("replay-insights-loading")
            .role(Role::Status)
            .aria_label(t(label_key))
    }

    fn render_mods_pane(&self, sim_mods: &[String], cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        let mods = div().flex().flex_wrap().gap(colors.space(2)).children(
            sim_mods.iter().enumerate().map(|(ix, mod_name)| {
                let name = mod_name.clone();
                let tooltip = t_args("lobby.details.openModInVault", &[("mod", mod_name)]);
                crate::controls::button(("replay-sim-mod", ix))
                    .ghost()
                    .max_w_full()
                    .h(px(40.))
                    .px(px(14.))
                    .border_1()
                    .border_color(colors.border)
                    .rounded(colors.radius("md"))
                    .bg(colors.surface)
                    .icon(icon("mods").size(px(15.)).text_color(colors.muted))
                    .label(mod_name.clone())
                    .tooltip(tooltip)
                    .on_click(cx.listener(move |dialog, _, window, cx| {
                        dialog.open_mod_in_vault(name.clone(), window, cx);
                    }))
            }),
        );
        tab_pane(None, mods, cx)
    }

    /// The map, the game's title and its facts, over the navigation.
    fn render_header(
        &mut self,
        analysis: Option<&ReplayAnalysis>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let height = layout::header_height(window);
        let colors = tokens(cx).clone();
        let preview = self
            .core
            .read(cx)
            .read(|state| self.target.preview_data(state, &self.maps));
        let map_label = preview.label.clone();
        let art = preview.image(&mut self.art, &self.core, &self.maps, false, cx);

        let length = match analysis {
            Some(analysis) if analysis.ticks > 0 => Some(format_game_time(analysis.ticks)),
            _ => self.target.length().map(super::format_duration),
        };
        let players = self.target.player_count();
        let facts = [
            (!map_label.is_empty() && map_label != self.title).then_some(("maps", map_label)),
            length.map(|length| ("clock", length)),
            (players > 0).then(|| {
                (
                    "users",
                    t_count("replays.detail.playerCount", i64::from(players)),
                )
            }),
            self.target.rating().map(|rating| {
                (
                    "trophy",
                    format!("{}: {rating}", t("replays.detail.avgRating")),
                )
            }),
            self.target
                .timestamp()
                .map(|started| ("calendar", crate::datetime::short_date_time(started))),
        ];

        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(14.))
            .h(px(height))
            .pl(px(16.))
            // Clear of the close button in the corner.
            .pr(px(48.))
            .border_b_1()
            .border_color(colors.border)
            .child(
                div()
                    .size(px(height - 24.).min(px(56.)))
                    .flex_none()
                    .rounded(colors.radius("md"))
                    .overflow_hidden()
                    .bg(colors.surface_raised)
                    .child(art),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(if height < 80. { 2. } else { 6. }))
                    .child(
                        div()
                            .id("replay-insights-title")
                            .role(Role::Heading)
                            .text_size(px(18.))
                            .line_height(px(24.))
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(self.title.clone()),
                    )
                    .child(
                        // One line: a fact that does not fit wraps out of sight
                        // whole, so none is cut in the middle.
                        div()
                            .flex()
                            .flex_wrap()
                            .h(px(18.))
                            .overflow_hidden()
                            .gap_x(px(16.))
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .children(facts.into_iter().flatten().map(|(name, text)| {
                                div()
                                    .flex()
                                    .flex_none()
                                    .max_w_full()
                                    .h(px(18.))
                                    .items_center()
                                    .gap(px(6.))
                                    .child(icon(name).size(px(13.)).flex_none())
                                    .child(div().min_w_0().truncate().child(text))
                            })),
                    ),
            )
    }

    /// The tabs as a column on the left, in three groups. Narrow windows show
    /// the icons only, with the names as tooltips.
    fn render_rail(
        &self,
        tabs: Vec<(InsightTab, String, Option<usize>)>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = tokens(cx).clone();
        let compact = layout::rail_is_compact(window);
        let order: Vec<InsightTab> = tabs.iter().map(|(id, _, _)| *id).collect();
        let mut rail = div()
            .id("replay-insights-tabs")
            .role(Role::TabList)
            .aria_label(crate::i18n::label("replays.insights.tabsAria"))
            .flex()
            .flex_col()
            .flex_none()
            .w(px(layout::rail_width(window)))
            .p(px(8.))
            .gap(px(2.))
            .overflow_y_scroll()
            .bg(colors.sidebar)
            .border_r_1()
            .border_color(colors.border)
            .rounded_bl(colors.radius("xl"));
        for (index, (id, label, count)) in tabs.into_iter().enumerate() {
            if index > 0 && order[index - 1].group() != id.group() {
                rail = rail.child(
                    div()
                        .flex_none()
                        .h(px(1.))
                        .mx(px(8.))
                        .my(px(6.))
                        .bg(colors.border),
                );
            }
            let active = self.tab == id;
            let name = match count {
                Some(count) => format!("{label} ({count})"),
                None => label.clone(),
            };
            let order = order.clone();
            let (text, hover) = (colors.text, colors.surface_hover);
            let tooltip = name.clone();
            rail = rail.child(
                div()
                    .id(("insights-tab", id as usize))
                    .role(Role::Tab)
                    .aria_label(name)
                    .aria_selected(active)
                    .track_focus(&self.tab_focus[id as usize].clone().tab_stop(active))
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(36.))
                    .gap(px(10.))
                    .rounded(colors.radius("md"))
                    .map(|tab| {
                        if compact {
                            tab.justify_center().tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(tooltip.clone())
                                    .build(window, cx)
                            })
                        } else {
                            tab.px(px(10.))
                        }
                    })
                    .text_size(px(13.))
                    .text_color(if active { text } else { colors.muted })
                    .when(active, |tab| {
                        tab.bg(colors.surface_raised)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .hover(move |style| style.bg(hover).text_color(text))
                    .focus_visible(move |style| style.bg(hover).text_color(text))
                    .cursor_pointer()
                    .on_click(cx.listener(move |dialog, _, _, cx| dialog.select_tab(id, cx)))
                    .on_key_down(
                        cx.listener(move |dialog, event: &KeyDownEvent, window, cx| {
                            let Some(next) = column_key_target(event, index, order.len()) else {
                                return;
                            };
                            let next = order[next];
                            dialog.tab_focus[next as usize].focus(window, cx);
                            dialog.select_tab(next, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .child(icon(id.icon()).size(px(16.)).flex_none())
                    .when(!compact, |tab| {
                        tab.child(div().flex_1().min_w_0().truncate().child(label))
                            .children(count.map(|count| {
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(colors.muted)
                                    .child(format::number(count as i64))
                            }))
                    }),
            );
        }
        rail
    }
}

/// The keys of a tab strip, with Up and Down for a strip that stands upright.
fn column_key_target(event: &KeyDownEvent, index: usize, count: usize) -> Option<usize> {
    if count > 0 && !event.keystroke.modifiers.modified() {
        match event.keystroke.key.as_str() {
            "up" => return Some((index + count - 1) % count),
            "down" => return Some((index + 1) % count),
            _ => {}
        }
    }
    tab_key_target(event, index, count)
}

impl Render for ReplayInsightsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let details = self.cached_details.clone();
        let details_loading = self.cached_details_loading;
        let details_error = self.cached_details_error.clone();
        let analysis = self.cached_analysis.clone();
        let analysis_loading = self.cached_analysis_loading;
        let analysis_error = self.cached_analysis_error.clone();
        let units = self.cached_units.clone();
        let art = self.unit_art.clone();
        #[cfg(test)]
        let (details, analysis, units, player_count) = match &self.test_fixture {
            Some(fixture) => (
                Some(Arc::new(fixture.details.clone())),
                fixture.analysis.clone(),
                Rc::new(fixture.units.clone()),
                Some(
                    activity_rows(
                        &fixture.details.command_stats,
                        &self.teams,
                        fixture.details.sim_seconds,
                    )
                    .len(),
                ),
            ),
            None => (details, analysis, units, self.cached_player_count),
        };
        #[cfg(not(test))]
        let player_count = self.cached_player_count;

        let sim_mods = details
            .as_ref()
            .map(|d| d.sim_mods.as_slice())
            .unwrap_or(&[]);
        let opt_count = details.as_ref().map(|d| d.game_options.len());
        let chat_count = details.as_ref().map(|d| d.chat_messages.len());
        let events_count = analysis.as_ref().map(|a| a.notices.len());

        let mut tabs = vec![
            (
                InsightTab::Options,
                t("replays.detail.gameOptions"),
                opt_count,
            ),
            (InsightTab::Chat, t("replays.detail.chat"), chat_count),
        ];
        if !sim_mods.is_empty() {
            tabs.push((
                InsightTab::Mods,
                t("replays.detail.simMods"),
                Some(sim_mods.len()),
            ));
        }
        tabs.extend([
            (
                InsightTab::Players,
                t("replays.insights.activity"),
                player_count,
            ),
            (
                InsightTab::Events,
                t("replays.insights.events"),
                events_count,
            ),
            (InsightTab::Graph, t("replays.insights.graph"), None),
            (InsightTab::Heatmap, t("replays.insights.heatmap"), None),
            (InsightTab::Stats, t("replays.insights.gameStats"), None),
        ]);
        let header = self.render_header(analysis.as_deref(), window, cx);
        let rail = self.render_rail(tabs, window, cx);
        let width = layout::content_width(window);

        let desync_notice = analysis.as_ref().and_then(|a| a.desync_tick).map(|tick| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .px(px(14.))
                .py(px(10.))
                .bg(colors.warn.opacity(0.1))
                .border_1()
                .border_color(colors.warn.opacity(0.35))
                .rounded(colors.radius("lg"))
                .text_size(px(13.))
                .child(
                    icon("alert")
                        .size(px(16.))
                        .flex_none()
                        .text_color(colors.color("warn-text")),
                )
                .child(div().flex_1().min_w_0().child(t_args(
                    "replays.insights.desynced",
                    &[("time", &format_game_time(tick))],
                )))
        });

        let waiting_analysis = self.tab.needs_analysis() && analysis.is_none();
        let body_content: AnyElement = if !self.tab.needs_analysis() && details.is_none() {
            if let Some(reason) = &details_error {
                self.render_failure(reason, cx).into_any_element()
            } else {
                self.render_loading(
                    if details_loading {
                        "replays.insights.reading"
                    } else {
                        "replays.detail.loadingDetails"
                    },
                    cx,
                )
                .into_any_element()
            }
        } else if waiting_analysis {
            if let Some(reason) = &analysis_error {
                self.render_failure(reason, cx).into_any_element()
            } else {
                self.render_loading(
                    if analysis_loading {
                        "replays.insights.walking"
                    } else {
                        "replays.insights.reading"
                    },
                    cx,
                )
                .into_any_element()
            }
        } else {
            match self.tab {
                InsightTab::Options => self.render_options_pane(
                    details.as_ref().unwrap(),
                    analysis.as_deref(),
                    width,
                    cx,
                ),
                InsightTab::Chat => {
                    let details = details.clone().unwrap();
                    self.render_chat_pane(&details, analysis.as_ref(), width, cx)
                }
                InsightTab::Players => match &analysis {
                    Some(analysis) => self.render_players_pane(analysis, width, cx),
                    None => {
                        self.render_activity_fallback_pane(details.as_ref().unwrap(), width, cx)
                    }
                },
                InsightTab::Events => {
                    let analysis = analysis.as_ref().unwrap();
                    self.render_events_pane(analysis, &art.game_path, width, cx)
                }
                InsightTab::Graph => {
                    let analysis = analysis.as_ref().unwrap();
                    // Under the chart the readout needs the larger part.
                    let height = (layout::content_height(window) * 0.36).clamp(200., 340.);
                    self.activity_chart.render(
                        analysis,
                        (width - CHART_FRAME, height),
                        (false, self.enlarged == Some(EnlargedChart::Activity)),
                        &art,
                        cx,
                    )
                }
                InsightTab::Heatmap => {
                    let analysis = analysis.as_ref().unwrap();
                    self.render_heatmap(analysis, false, window, cx)
                }
                InsightTab::Stats => {
                    let analysis = analysis.as_ref().unwrap();
                    self.render_game_stats(analysis, &units, width, cx)
                }
                InsightTab::Mods => self.render_mods_pane(sim_mods, cx),
            }
        };

        let scrollable_tab = matches!(
            self.tab,
            InsightTab::Graph | InsightTab::Heatmap | InsightTab::Stats | InsightTab::Mods
        );

        // The tab's contents scroll, never the panel.
        div()
            .id("replay-insights-dialog")
            .aria_label(t_args("replays.insights.aria", &[("name", &self.title)]))
            .h(px(layout::dialog_height(window)))
            .flex()
            .flex_col()
            .min_w_0()
            .child(header)
            .child(
                div().flex().flex_1().min_h_0().child(rail).child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .p(px(layout::content_padding(window)))
                        .gap(colors.space(3))
                        .children(desync_notice)
                        .child(if scrollable_tab {
                            layout::beside_scrollbar(crate::scrollbars::panel(
                                div()
                                    .id("replay-insights-scroll")
                                    .track_scroll(&self.scroll_handle)
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .restrict_scroll_to_axis()
                                    .pr(crate::scrollbars::GUTTER)
                                    .child(body_content),
                                Some(&self.scroll_handle),
                            ))
                            .into_any_element()
                        } else {
                            div()
                                .flex_1()
                                .min_h_0()
                                .flex()
                                .flex_col()
                                .child(body_content)
                                .into_any_element()
                        }),
                ),
            )
    }
}

/// Padding and border on both sides of a [`chart_frame`].
const CHART_FRAME: f32 = 34.;
/// The enlarged dialog's own, and the scrollbar beside the chart.
const ENLARGED_PADDING: f32 = 52.;

/// The width of the dialog that shows one chart at full size.
fn enlarged_width(window: &Window) -> f32 {
    (f32::from(window.viewport_size().width) - 32.).max(320.)
}

/// What the same dialog leaves for the chart: the window less the dialog's
/// distance to its edges, its padding and its title.
fn enlarged_height(window: &Window) -> f32 {
    (f32::from(window.viewport_size().height) - 128.).max(320.)
}

struct EnlargedChartView {
    parent: Entity<ReplayInsightsDialog>,
    chart: EnlargedChart,
    _sub: Subscription,
}

impl Render for EnlargedChartView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = enlarged_height(window);
        // The plot less its frame and the players above it.
        let plot = (height - 110.).max(280.);
        let plot_width = enlarged_width(window) - ENLARGED_PADDING - CHART_FRAME;
        let chart = self.chart.clone();
        let body = self.parent.update(cx, |dialog, cx| {
            #[cfg(test)]
            let analysis = dialog
                .test_fixture
                .as_ref()
                .and_then(|fixture| fixture.analysis.clone())
                .or_else(|| dialog.cached_analysis.clone());
            #[cfg(not(test))]
            let analysis = dialog.cached_analysis.clone();
            let Some(analysis) = analysis else {
                return div()
                    .text_color(tokens(cx).muted)
                    .child(crate::i18n::label("replays.insights.reading"))
                    .into_any_element();
            };
            match &chart {
                EnlargedChart::Activity => {
                    let art = dialog.unit_art.clone();
                    dialog.activity_chart.render(
                        &analysis,
                        (plot_width, plot),
                        (true, false),
                        &art,
                        cx,
                    )
                }
                EnlargedChart::Heatmap => dialog.render_heatmap(&analysis, true, window, cx),
                EnlargedChart::Stats(kind) => {
                    dialog.render_enlarged_course(*kind, &analysis, plot, cx)
                }
            }
        });
        div()
            .id("replay-chart-zoom-scroll")
            .h(px(height))
            .overflow_y_scrollbar()
            .pr(crate::scrollbars::GUTTER)
            .child(body)
    }
}

/// Shared chart frame with a heading line (a caption or a legend, where the
/// chart needs one), optional Enlarge button, plot body, and optional footer
/// (`ReplayChartFrame.tsx`). `name` is the chart's name for the button.
pub(super) fn chart_frame(
    id: impl Into<ElementId>,
    (name, heading): (String, Option<AnyElement>),
    (zoomed, away): (bool, bool),
    on_enlarge: Option<impl Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
    body: AnyElement,
    footer: Option<AnyElement>,
    cx: &App,
) -> Div {
    let colors = tokens(cx);
    let enlarge_label = t_args("replays.insights.enlargeChart", &[("name", &name)]);
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(colors.space(2))
        .child(div().flex_1().min_w_0().children(heading))
        .children(
            (!zoomed && !away)
                .then_some(on_enlarge)
                .flatten()
                .map(|handler| {
                    crate::controls::button((id.into(), "enlarge"))
                        .ghost()
                        .small()
                        .size(px(26.))
                        .p_0()
                        .icon(icon("search").size(px(13.)))
                        .accessibility_label(enlarge_label.clone())
                        .tooltip(enlarge_label)
                        .on_click(handler)
                }),
        );

    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(colors.space(3))
        .p(colors.space(4))
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
        .rounded(colors.radius("lg"))
        .child(header)
        .child(if away {
            div()
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(crate::i18n::label("replays.insights.chartEnlarged"))
                .into_any_element()
        } else {
            body
        })
        .children((!away).then_some(footer).flatten())
}

/// Compact single-select dropdown button, 32 px tall like the other controls.
pub(super) fn select_dropdown<T: Clone + PartialEq + 'static>(
    id: impl Into<ElementId>,
    aria_label: String,
    current: T,
    choices: Vec<(T, String)>,
    on_select: impl Fn(T, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let current_label = choices
        .iter()
        .find(|(value, _)| *value == current)
        .map(|(_, label)| label.clone())
        .unwrap_or_default();
    let on_select = Rc::new(on_select);
    crate::controls::button(id)
        .h(px(32.))
        .accessibility_label(format!("{aria_label}: {current_label}"))
        .label(current_label)
        .dropdown_caret(true)
        .font_weight(FontWeight::NORMAL)
        .accessible_menu(move |menu, _, _| {
            choices.iter().fold(menu, |menu, (value, label)| {
                let value = value.clone();
                let checked = value == current;
                let select = on_select.clone();
                menu.item(
                    PopupMenuItem::new(label.clone())
                        .checked(checked)
                        .on_click(move |_, window, cx| select(value.clone(), window, cx)),
                )
            })
        })
}

/// Inline multi-select checkbox popover (`MultiSelect.tsx`).
fn multi_select_popover(
    id: &'static str,
    label: String,
    any_label: String,
    options: Vec<(String, String, Option<String>)>,
    selected: Vec<String>,
    on_change: impl Fn(Vec<String>, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let summary = if selected.is_empty() {
        any_label
    } else if selected.len() == 1 {
        options
            .iter()
            .find(|(value, _, _)| value == &selected[0])
            .map(|(_, text, _)| text.clone())
            .unwrap_or_else(|| selected[0].clone())
    } else {
        t_count("designSystem.multiSelect.count", selected.len() as i64)
    };
    let trigger = vault::inline_multi_select(
        SharedString::from(format!("{id}-trigger")),
        summary.clone(),
        !selected.is_empty(),
        cx,
    )
    .accessibility_label(format!("{label}: {summary}"));
    // The label beside the trigger in muted sentence case, as
    // `.multi-select.is-inline > .search-panel-label`.
    let label = div()
        .flex_none()
        .text_size(px(12.))
        .text_color(tokens(cx).muted)
        .child(label);

    let on_change = Rc::new(on_change);
    let popover = Popover::new(id)
        .anchor(Anchor::TopRight)
        .trigger(trigger)
        .content(move |_, _, cx| {
            let colors = tokens(cx).clone();
            let options = options.clone();
            let selected = selected.clone();
            let on_change = on_change.clone();
            div()
                .flex()
                .flex_col()
                .gap(colors.space(1))
                .w(px(230.))
                .child(
                    div()
                        .id(SharedString::from(format!("{id}-scroll")))
                        .max_h(px(240.))
                        .overflow_y_scrollbar()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .children(options.into_iter().enumerate().map(
                            |(ix, (value, text, detail))| {
                                let is_checked = selected.iter().any(|entry| entry == &value);
                                let current = selected.clone();
                                let change = on_change.clone();
                                div()
                                    .px(colors.space(1))
                                    .py(px(3.))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(colors.space(2))
                                    .child(
                                        Checkbox::new((id, ix))
                                            .text_label(cx, text)
                                            .checked(is_checked)
                                            .on_click(move |checked: &bool, window, cx| {
                                                let mut next = current.clone();
                                                if *checked {
                                                    if !next.contains(&value) {
                                                        next.push(value.clone());
                                                    }
                                                } else {
                                                    next.retain(|entry| entry != &value);
                                                }
                                                change(next, window, cx);
                                            }),
                                    )
                                    .children(detail.map(|count| {
                                        div()
                                            .text_size(px(11.))
                                            .text_color(colors.muted)
                                            .child(count)
                                    }))
                            },
                        )),
                )
                .when(!selected.is_empty(), |node| {
                    let clear = on_change.clone();
                    node.child(
                        div()
                            .pt(colors.space(1))
                            .border_t_1()
                            .border_color(colors.border)
                            .child(
                                crate::controls::button(SharedString::from(format!("{id}-clear")))
                                    .w_full()
                                    .ghost()
                                    .h(px(28.))
                                    .label(crate::i18n::label("designSystem.multiSelect.clear"))
                                    .on_click(move |_, window, cx| clear(Vec::new(), window, cx)),
                            ),
                    )
                })
                .into_any_element()
        });
    div()
        .flex()
        .items_center()
        .gap(tokens(cx).space(2))
        .child(label)
        .child(popover)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::protocol::unit_history::{UnitKind, UnitRole, UnitSummary};
    use faf_domain::state::replays::{
        ReplayActivity, ReplayArmy, ReplayChatMessage, ReplayCommandStats, ReplayGameOption,
        ReplayNotice, ReplayOrder, ReplayPlayer, ReplayPlayerStats, ReplayPoint, ReplayQueueChange,
        ReplayResourceStat, ReplayScenario, ReplayTotals, ReplayUnitStat,
    };
    use faf_domain::state::settings::AppearancePreferencesPatch;
    use faf_domain::state::{SettingsCommand, Theme as DomainTheme, UiDensity};
    use std::time::Duration;

    fn sample_unit(
        id: &str,
        name: Option<&str>,
        desc: &str,
        spec: (&str, Option<u8>, UnitKind, Option<UnitRole>),
        economy: (Option<f64>, Option<f64>),
    ) -> UnitSummary {
        let (faction, tech, kind, role) = spec;
        let (build_time, build_rate) = economy;
        UnitSummary {
            id: id.into(),
            path: format!("units/{id}/{id}_unit.bp"),
            icon_url: String::new(),
            name: name.map(Into::into),
            description: Some(desc.into()),
            faction: Some(faction.into()),
            tech,
            kind,
            strategic_icon: None,
            sort_priority: Some(10),
            role,
            build_time,
            build_rate,
        }
    }

    fn rich_fixture() -> (Vec<ReplayTeam>, TestFixture) {
        let teams = vec![
            ReplayTeam {
                team: 1,
                players: vec![ReplayPlayer {
                    name: "Alpha".into(),
                    avatar_url: None,
                    avatar_tooltip: None,
                    faction: Some(1),
                    rating: Some(1840),
                    rating_change: Some(12),
                    outcome: "VICTORY".into(),
                    score: Some(1),
                    country: Some("DE".into()),
                    start_spot: Some(1),
                }],
            },
            ReplayTeam {
                team: 2,
                players: vec![ReplayPlayer {
                    name: "Bravo".into(),
                    avatar_url: None,
                    avatar_tooltip: None,
                    faction: Some(3),
                    rating: Some(1795),
                    rating_change: Some(-12),
                    outcome: "DEFEAT".into(),
                    score: Some(0),
                    country: Some("US".into()),
                    start_spot: Some(2),
                }],
            },
        ];

        let details = ReplayDetails {
            game_options: vec![
                ReplayGameOption {
                    key: "Victory".into(),
                    value: "demoralization".into(),
                },
                ReplayGameOption {
                    key: "FogOfWar".into(),
                    value: "explored".into(),
                },
                ReplayGameOption {
                    key: "UnitCap".into(),
                    value: "1500".into(),
                },
                ReplayGameOption {
                    key: "Share".into(),
                    value: "ShareUntilDeath".into(),
                },
                ReplayGameOption {
                    key: "CheatsEnabled".into(),
                    value: "false".into(),
                },
            ],
            chat_messages: vec![
                ReplayChatMessage {
                    time_seconds: 12,
                    sender: "Alpha".into(),
                    message: "gl hf".into(),
                    to: "all".into(),
                },
                ReplayChatMessage {
                    time_seconds: 19,
                    sender: "Bravo".into(),
                    message: "u2".into(),
                    to: "all".into(),
                },
                ReplayChatMessage {
                    time_seconds: 215,
                    sender: "Alpha".into(),
                    message: "Sent 300 mass to Bravo".into(),
                    to: "allies".into(),
                },
                ReplayChatMessage {
                    time_seconds: 410,
                    sender: "Observer".into(),
                    message: "Nice timing on the T2 land transition".into(),
                    to: "1".into(),
                },
            ],
            command_stats: vec![
                ReplayCommandStats {
                    player: "Alpha".into(),
                    commands: 1240,
                },
                ReplayCommandStats {
                    player: "Bravo".into(),
                    commands: 1095,
                },
                ReplayCommandStats {
                    player: "Observer".into(),
                    commands: 28,
                },
            ],
            sim_seconds: 1200,
            sim_mods: vec!["No Rush Timer".into(), "EcoManager".into()],
            game_version: Some(3820),
        };

        let mut alpha_ticks = Vec::new();
        let mut bravo_ticks = Vec::new();
        for minute in 0..20u32 {
            let base_tick = minute * 600;
            for step in 0..(20 + (minute * 3) % 18) {
                alpha_ticks.push(base_tick + step * 15);
            }
            for step in 0..(18 + (minute * 5) % 16) {
                bravo_ticks.push(base_tick + step * 16 + 5);
            }
        }
        let activity = vec![
            ReplayActivity {
                source: 0,
                command_ticks: alpha_ticks,
                last_tick: 11_950,
            },
            ReplayActivity {
                source: 1,
                command_ticks: bravo_ticks,
                last_tick: 11_800,
            },
        ];

        let mut points = Vec::new();
        for i in 0..180i32 {
            let t = (i as u32) * 65;
            points.push(ReplayPoint {
                tick: t,
                x: 80 + (i * 19) % 360,
                y: 90 + (i * 23) % 340,
                command: if i % 3 == 0 { 10 } else { 1 },
                source: 0,
            });
            points.push(ReplayPoint {
                tick: t + 10,
                x: 120 + (i * 29) % 330,
                y: 110 + (i * 17) % 320,
                command: if i % 4 == 0 { 8 } else { 1 },
                source: 1,
            });
        }

        let stat_categories = |scale: i32| {
            vec![
                ReplayUnitStat {
                    category: "land".into(),
                    built: 92 * scale,
                    lost: 44 * scale,
                    kills: 58 * scale,
                },
                ReplayUnitStat {
                    category: "air".into(),
                    built: 34 * scale,
                    lost: 19 * scale,
                    kills: 26 * scale,
                },
                ReplayUnitStat {
                    category: "naval".into(),
                    built: 0,
                    lost: 0,
                    kills: 0,
                },
                ReplayUnitStat {
                    category: "tech1".into(),
                    built: 84 * scale,
                    lost: 46 * scale,
                    kills: 49 * scale,
                },
                ReplayUnitStat {
                    category: "tech2".into(),
                    built: 38 * scale,
                    lost: 14 * scale,
                    kills: 29 * scale,
                },
                ReplayUnitStat {
                    category: "tech3".into(),
                    built: 8 * scale,
                    lost: 2 * scale,
                    kills: 12 * scale,
                },
                ReplayUnitStat {
                    category: "experimental".into(),
                    built: scale,
                    lost: 0,
                    kills: 4 * scale,
                },
                ReplayUnitStat {
                    category: "engineer".into(),
                    built: 16 * scale,
                    lost: 5 * scale,
                    kills: 0,
                },
                ReplayUnitStat {
                    category: "structures".into(),
                    built: 42 * scale,
                    lost: 9 * scale,
                    kills: 7 * scale,
                },
                ReplayUnitStat {
                    category: "cdr".into(),
                    built: 1,
                    lost: 0,
                    kills: 11 * scale,
                },
                ReplayUnitStat {
                    category: "sacu".into(),
                    built: 2 * scale,
                    lost: 0,
                    kills: 3 * scale,
                },
                ReplayUnitStat {
                    category: "transportation".into(),
                    built: 3 * scale,
                    lost: 1,
                    kills: 0,
                },
            ]
        };

        let analysis = ReplayAnalysis {
            uid: 99001,
            key: "uid:99001".into(),
            ticks: 12_000,
            game_version: "Supreme Commander v1.50.3820".into(),
            armies: vec![
                ReplayArmy {
                    source: 0,
                    name: "Alpha".into(),
                    army_name: "ARMY_1".into(),
                    faction: 1,
                    color: 1,
                    team: 2,
                    start_spot: 1,
                    human: true,
                    country: "DE".into(),
                    clan: "FAF".into(),
                    rating: Some(1840),
                },
                ReplayArmy {
                    source: 1,
                    name: "Bravo".into(),
                    army_name: "ARMY_2".into(),
                    faction: 3,
                    color: 5,
                    team: 3,
                    start_spot: 2,
                    human: true,
                    country: "US".into(),
                    clan: String::new(),
                    rating: Some(1795),
                },
            ],
            observers: vec!["Observer".into()],
            scenario: ReplayScenario {
                name: "Twin Rivers".into(),
                map_folder: "scmp_009".into(),
                width: 512,
                height: 512,
                ..Default::default()
            },
            activity,
            orders: vec![
                ReplayOrder {
                    source: 0,
                    tick: 15,
                    command: 8,
                    blueprint: "UEB0101".into(),
                    enhancement: String::new(),
                    units: 1,
                    id: 1,
                    unit: 1,
                },
                ReplayOrder {
                    source: 0,
                    tick: 150,
                    command: 8,
                    blueprint: "UEB1103".into(),
                    enhancement: String::new(),
                    units: 1,
                    id: 2,
                    unit: 1,
                },
                ReplayOrder {
                    source: 0,
                    tick: 320,
                    command: 8,
                    blueprint: "UEB1102".into(),
                    enhancement: String::new(),
                    units: 1,
                    id: 3,
                    unit: 1,
                },
                ReplayOrder {
                    source: 0,
                    tick: 420,
                    command: 7,
                    blueprint: "UEL0105".into(),
                    enhancement: String::new(),
                    units: 3,
                    id: 4,
                    unit: 2,
                },
                ReplayOrder {
                    source: 0,
                    tick: 700,
                    command: 7,
                    blueprint: "UEL0201".into(),
                    enhancement: String::new(),
                    units: 5,
                    id: 5,
                    unit: 2,
                },
                ReplayOrder {
                    source: 0,
                    tick: 1100,
                    command: 8,
                    blueprint: "UEB0102".into(),
                    enhancement: String::new(),
                    units: 1,
                    id: 6,
                    unit: 1,
                },
                ReplayOrder {
                    source: 0,
                    tick: 1500,
                    command: 7,
                    blueprint: "UEA0102".into(),
                    enhancement: String::new(),
                    units: 4,
                    id: 7,
                    unit: 3,
                },
                ReplayOrder {
                    source: 0,
                    tick: 2100,
                    command: 27,
                    blueprint: "UEB0201".into(),
                    enhancement: String::new(),
                    units: 1,
                    id: 8,
                    unit: 2,
                },
                ReplayOrder {
                    source: 0,
                    tick: 2400,
                    command: 28,
                    blueprint: String::new(),
                    enhancement: "HeavyAntiMatterCannon".into(),
                    units: 1,
                    id: 9,
                    unit: 1,
                },
                ReplayOrder {
                    source: 1,
                    tick: 20,
                    command: 8,
                    blueprint: "URB0101".into(),
                    enhancement: String::new(),
                    units: 1,
                    id: 10,
                    unit: 1,
                },
                ReplayOrder {
                    source: 1,
                    tick: 220,
                    command: 8,
                    blueprint: "URB1103".into(),
                    enhancement: String::new(),
                    units: 1,
                    id: 11,
                    unit: 1,
                },
                ReplayOrder {
                    source: 1,
                    tick: 500,
                    command: 7,
                    blueprint: "URL0105".into(),
                    enhancement: String::new(),
                    units: 2,
                    id: 12,
                    unit: 2,
                },
                ReplayOrder {
                    source: 1,
                    tick: 1950,
                    command: 27,
                    blueprint: "URB0201".into(),
                    enhancement: String::new(),
                    units: 1,
                    id: 13,
                    unit: 2,
                },
            ],
            queue_changes: vec![ReplayQueueChange {
                source: 0,
                tick: 1600,
                blueprint: "UEA0102".into(),
                delta: -4,
                order: 7,
            }],
            points,
            notices: vec![
                ReplayNotice {
                    tick: 2800,
                    source: 0,
                    text: "Gun (Damage&Range) upgrade done!".into(),
                },
                ReplayNotice {
                    tick: 5400,
                    source: 1,
                    text: "Stealth upgrade done!".into(),
                },
                ReplayNotice {
                    tick: 8200,
                    source: 0,
                    text: "Fatboy completed".into(),
                },
                ReplayNotice {
                    tick: 10900,
                    source: 0,
                    text: "Strategic Missile Launcher ready".into(),
                },
                ReplayNotice {
                    tick: 11800,
                    source: 1,
                    text: "Bravo has been defeated".into(),
                },
            ],
            stats: vec![
                ReplayPlayerStats {
                    name: "Alpha".into(),
                    faction: 1,
                    kind: "Human".into(),
                    defeated: false,
                    score: 14_820,
                    built: ReplayTotals {
                        mass: 42_500,
                        energy: 380_000,
                        count: 162,
                    },
                    lost: ReplayTotals {
                        mass: 19_200,
                        energy: 140_000,
                        count: 72,
                    },
                    kills: ReplayTotals {
                        mass: 31_800,
                        energy: 265_000,
                        count: 114,
                    },
                    units: stat_categories(2),
                    resources: vec![
                        ReplayResourceStat {
                            resource: "massin".into(),
                            total: 48_000,
                            reclaimed: 9_400,
                            excess: 0,
                        },
                        ReplayResourceStat {
                            resource: "massout".into(),
                            total: 46_200,
                            reclaimed: 0,
                            excess: 1_200,
                        },
                        ReplayResourceStat {
                            resource: "energyin".into(),
                            total: 420_000,
                            reclaimed: 18_000,
                            excess: 0,
                        },
                        ReplayResourceStat {
                            resource: "energyout".into(),
                            total: 395_000,
                            reclaimed: 0,
                            excess: 14_000,
                        },
                    ],
                },
                ReplayPlayerStats {
                    name: "Bravo".into(),
                    faction: 3,
                    kind: "Human".into(),
                    defeated: true,
                    score: 11_390,
                    built: ReplayTotals {
                        mass: 36_400,
                        energy: 310_000,
                        count: 138,
                    },
                    lost: ReplayTotals {
                        mass: 31_800,
                        energy: 265_000,
                        count: 114,
                    },
                    kills: ReplayTotals {
                        mass: 19_200,
                        energy: 140_000,
                        count: 72,
                    },
                    units: stat_categories(1),
                    resources: vec![
                        ReplayResourceStat {
                            resource: "massin".into(),
                            total: 39_500,
                            reclaimed: 7_100,
                            excess: 0,
                        },
                        ReplayResourceStat {
                            resource: "massout".into(),
                            total: 38_100,
                            reclaimed: 0,
                            excess: 950,
                        },
                        ReplayResourceStat {
                            resource: "energyin".into(),
                            total: 345_000,
                            reclaimed: 12_000,
                            excess: 0,
                        },
                        ReplayResourceStat {
                            resource: "energyout".into(),
                            total: 328_000,
                            reclaimed: 0,
                            excess: 11_000,
                        },
                    ],
                },
            ],
            desync_tick: Some(11_400),
        };

        let units = vec![
            sample_unit(
                "UEL0001",
                Some("Armored Command Unit"),
                "Armored Command Unit",
                ("UEF", None, UnitKind::Land, None),
                (Some(60000.0), Some(10.0)),
            ),
            sample_unit(
                "URL0001",
                Some("Armored Command Unit"),
                "Armored Command Unit",
                ("Cybran", None, UnitKind::Land, None),
                (Some(60000.0), Some(10.0)),
            ),
            sample_unit(
                "UEB0101",
                None,
                "Land Factory",
                (
                    "UEF",
                    Some(1),
                    UnitKind::Structure,
                    Some(UnitRole::LandFactory),
                ),
                (Some(300.0), Some(20.0)),
            ),
            sample_unit(
                "UEB0201",
                None,
                "Land Factory HQ",
                (
                    "UEF",
                    Some(2),
                    UnitKind::Structure,
                    Some(UnitRole::LandFactory),
                ),
                (Some(1600.0), Some(40.0)),
            ),
            sample_unit(
                "UEB0102",
                None,
                "Air Factory",
                (
                    "UEF",
                    Some(1),
                    UnitKind::Structure,
                    Some(UnitRole::AirFactory),
                ),
                (Some(300.0), Some(20.0)),
            ),
            sample_unit(
                "UEB1103",
                None,
                "Mass Extractor",
                (
                    "UEF",
                    Some(1),
                    UnitKind::Structure,
                    Some(UnitRole::MassExtractor),
                ),
                (Some(60.0), Some(13.0)),
            ),
            sample_unit(
                "UEB1102",
                None,
                "Hydrocarbon Power Plant",
                (
                    "UEF",
                    Some(1),
                    UnitKind::Structure,
                    Some(UnitRole::Hydrocarbon),
                ),
                (Some(400.0), None),
            ),
            sample_unit(
                "UEL0105",
                None,
                "Engineer",
                ("UEF", Some(1), UnitKind::Land, None),
                (Some(260.0), Some(5.0)),
            ),
            sample_unit(
                "UEL0201",
                Some("MA12 Striker"),
                "Medium Tank",
                ("UEF", Some(1), UnitKind::Land, None),
                (Some(270.0), None),
            ),
            sample_unit(
                "UEA0102",
                Some("Cyclone"),
                "Interceptor",
                ("UEF", Some(1), UnitKind::Air, None),
                (Some(250.0), None),
            ),
            sample_unit(
                "URB0101",
                None,
                "Land Factory",
                (
                    "Cybran",
                    Some(1),
                    UnitKind::Structure,
                    Some(UnitRole::LandFactory),
                ),
                (Some(300.0), Some(20.0)),
            ),
            sample_unit(
                "URB0201",
                None,
                "Land Factory HQ",
                (
                    "Cybran",
                    Some(2),
                    UnitKind::Structure,
                    Some(UnitRole::LandFactory),
                ),
                (Some(1600.0), Some(40.0)),
            ),
            sample_unit(
                "URB1103",
                None,
                "Mass Extractor",
                (
                    "Cybran",
                    Some(1),
                    UnitKind::Structure,
                    Some(UnitRole::MassExtractor),
                ),
                (Some(60.0), Some(13.0)),
            ),
            sample_unit(
                "URL0105",
                None,
                "Engineer",
                ("Cybran", Some(1), UnitKind::Land, None),
                (Some(260.0), Some(5.0)),
            ),
        ];

        (
            teams,
            TestFixture {
                details,
                analysis: Some(Arc::new(analysis)),
                units,
            },
        )
    }

    struct HostView {
        core: Entity<Core>,
    }

    impl Render for HostView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let _ = &self.core;
            let colors = tokens(cx);
            div().size_full().bg(colors.bg).text_color(colors.text)
        }
    }

    /// Walks every Replay Insights tab, Game Stats sub-tab, and Enlarged Chart
    /// modal in a real GPUI window offline. Set `FAF_ANALYSIS_CAPTURE_DIR` to
    /// save PNG screenshots for visual inspection.
    #[::core::prelude::v1::test]
    #[ignore = "opens a real GPUI window"]
    fn live_replay_insights_all_tabs() {
        std::env::set_var("FAF_FAKE_AUTH", "1");
        let capture_dir = std::env::var("FAF_ANALYSIS_CAPTURE_DIR").ok();
        if let Some(dir) = &capture_dir {
            let _ = std::fs::create_dir_all(dir);
        }

        gpui_kit::application()
            .with_assets(gpui_kit::assets::Assets)
            .run(move |cx| {
                gpui_kit::init(cx);
                crate::theme::Tokens::load("forgeDark").install(cx);
                let (core, runtime) = crate::core::start(cx);
                let bounds = Bounds::centered(None, size(px(1280.0), px(860.0)), cx);
                let (window_handle, _host) = gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        titlebar: Some(TitlebarOptions {
                            title: Some("FAForever Client (replay insights check)".into()),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    cx,
                    |window, cx| {
                        let _ = window;
                        cx.new(|_| HostView { core: core.clone() })
                    },
                )
                .expect("open replay insights verification window");

                cx.spawn(async move |cx| {
                    let _keep_runtime = runtime;

                    async fn wait_for(
                        cx: &mut AsyncApp,
                        mut predicate: impl FnMut(&mut App) -> bool,
                    ) -> bool {
                        for _ in 0..150 {
                            if cx.update(&mut predicate) {
                                return true;
                            }
                            cx.background_executor()
                                .timer(Duration::from_millis(20))
                                .await;
                        }
                        cx.update(&mut predicate)
                    }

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

                    // 1. Exercise real FakeReplay IPC read lifecycle via `open(...)`.
                    let (teams, fixture) = rich_fixture();
                    let target =
                        ReplayItem::Online(Arc::new(faf_domain::state::replays::VaultReplay {
                            uid: 99001,
                            title: "Twin Rivers 1v1".into(),
                            map: "Twin Rivers".into(),
                            map_thumbnail_url: String::new(),
                            mod_name: "faf".into(),
                            start_time: String::new(),
                            end_time: String::new(),
                            replay_available: true,
                            duration_seconds: Some(1200),
                            game_duration_seconds: Some(1200),
                            teams: teams.clone(),
                            average_rating: Some(1818),
                            quality: Some(92),
                            reviews_average: None,
                            reviews_count: None,
                            game_version: Some(3820),
                            validity: "VALID".into(),
                            victory_condition: "DEMORALIZATION".into(),
                            leaderboard: String::new(),
                        }));
                    let target_for_fake = target.clone();
                    let teams_for_fake = teams.clone();
                    let core_for_fake = core.clone();
                    cx.update(|cx| {
                        let _ = window_handle.update(cx, |_, window, cx| {
                            open(
                                core_for_fake,
                                target_for_fake,
                                "Twin Rivers 1v1".into(),
                                teams_for_fake,
                                window,
                                cx,
                            );
                        });
                    });

                    assert!(
                        wait_for(cx, |cx| {
                            core.read(cx).read(|state| {
                                state.replays.replay_details.contains_key("uid:99001")
                                    && state
                                        .replays
                                        .analysis
                                        .as_ref()
                                        .is_some_and(|a| a.key == "uid:99001")
                            })
                        })
                        .await,
                        "FakeReplay details + analysis did not load"
                    );
                    cx.background_executor()
                        .timer(Duration::from_millis(120))
                        .await;
                    cx.update(|cx| {
                        let _ = window_handle.update(cx, |_, window, cx| {
                            window.close_all_dialogs(cx);
                        });
                    });
                    cx.background_executor()
                        .timer(Duration::from_millis(80))
                        .await;

                    // 2. Open a fixture-backed dialog and walk every tab, sub-tab, and enlarged view.
                    let dialog_slot: std::rc::Rc<
                        std::cell::RefCell<Option<Entity<ReplayInsightsDialog>>>,
                    > = std::rc::Rc::new(std::cell::RefCell::new(None));
                    let slot_write = dialog_slot.clone();
                    let core_for_rich = core.clone();
                    cx.update(|cx| {
                        let _ = window_handle.update(cx, |_, window, cx| {
                            let dialog = cx.new(|cx| {
                                let mut dlg = ReplayInsightsDialog::new(
                                    core_for_rich,
                                    target,
                                    "Twin Rivers 1v1".into(),
                                    teams,
                                    window,
                                    cx,
                                );
                                dlg.test_fixture = Some(fixture);
                                dlg
                            });
                            *slot_write.borrow_mut() = Some(dialog.clone());
                            let on_close_dialog = dialog.clone();
                            window.open_dialog(cx, move |modal, window, _cx| {
                                let close_handle = on_close_dialog.clone();
                                modal
                                    .title("Twin Rivers 1v1")
                                    .width(px((f32::from(window.viewport_size().width) - 64.)
                                        .clamp(520., 1120.)))
                                    .overlay_closable(true)
                                    .on_close(move |_, window, cx| {
                                        close_handle.update(cx, |dlg, cx| dlg.on_close(window, cx));
                                    })
                                    .child(dialog.clone())
                            });
                        });
                    });

                    let dialog = dialog_slot.borrow().clone().expect("dialog mounted");

                    let tab_steps: &[(&str, InsightTab, Option<game_stats::StatsTab>)] = &[
                        ("01-options", InsightTab::Options, None),
                        ("02-chat", InsightTab::Chat, None),
                        ("03-players", InsightTab::Players, None),
                        ("05-events", InsightTab::Events, None),
                        ("06-activity", InsightTab::Graph, None),
                        ("07-heatmap", InsightTab::Heatmap, None),
                        (
                            "08-stats-course",
                            InsightTab::Stats,
                            Some(game_stats::StatsTab::Course),
                        ),
                        (
                            "09-stats-totals",
                            InsightTab::Stats,
                            Some(game_stats::StatsTab::Totals),
                        ),
                        ("12-mods", InsightTab::Mods, None),
                    ];

                    for (slug, tab, subtab) in tab_steps {
                        let dialog = dialog.clone();
                        cx.update(|cx| {
                            dialog.update(cx, |dlg, cx| {
                                dlg.select_tab(*tab, cx);
                                if let Some(sub) = subtab {
                                    dlg.game_stats.tab = *sub;
                                }
                                cx.notify();
                            });
                        });
                        cx.background_executor()
                            .timer(Duration::from_millis(220))
                            .await;
                        if *tab == InsightTab::Graph {
                            let dialog_hover = dialog.clone();
                            cx.update(|cx| {
                                dialog_hover.update(cx, |dlg, cx| {
                                    dlg.activity_chart.hover_tick = Some(1500);
                                    cx.notify();
                                });
                            });
                            cx.background_executor()
                                .timer(Duration::from_millis(180))
                                .await;
                        }
                        if let Some(dir) = &capture_dir {
                            let path = std::path::Path::new(dir).join(format!("{slug}.png"));
                            capture_window_png(&window_handle, &path, cx);
                        }
                    }

                    // 3. Open Enlarged Chart modal for Activity and capture.
                    let dialog_enlarge = dialog.clone();
                    cx.update(|cx| {
                        let _ = window_handle.update(cx, |_, window, cx| {
                            dialog_enlarge.update(cx, |dlg, cx| {
                                dlg.open_enlarged_chart(EnlargedChart::Activity, window, cx);
                            });
                        });
                    });
                    cx.background_executor()
                        .timer(Duration::from_millis(220))
                        .await;
                    if let Some(dir) = &capture_dir {
                        let path = std::path::Path::new(dir).join("13-enlarged-activity.png");
                        capture_window_png(&window_handle, &path, cx);
                    }
                    cx.update(|cx| {
                        let _ = window_handle.update(cx, |_, window, cx| {
                            window.close_dialog(cx);
                        });
                    });

                    assert!(
                        wait_for(cx, |cx| dialog_enlarge.read(cx).enlarged.is_none()).await,
                        "the original chart did not return after closing the enlarged view"
                    );

                    // 4. Verify forgeLight + Compact density on Build Order tab.
                    // These go through the real core, which saves them to the
                    // player's settings file, so the previous values are put
                    // back before the test ends.
                    let core_light = core.clone();
                    let dialog_light = dialog.clone();
                    let previous = cx.update(|cx| {
                        core_light
                            .read(cx)
                            .read(|state| (state.settings.theme, state.settings.appearance.density))
                    });
                    cx.update(|cx| {
                        core_light.read(cx).dispatch(SettingsCommand::SetTheme {
                            theme: DomainTheme::ForgeLight,
                        });
                        core_light
                            .read(cx)
                            .dispatch(SettingsCommand::PatchAppearance {
                                patch: AppearancePreferencesPatch {
                                    density: Some(UiDensity::Compact),
                                    ..Default::default()
                                },
                            });
                        crate::theme::Tokens::load("forgeLight").install(cx);
                        dialog_light.update(cx, |dlg, cx| {
                            dlg.select_tab(InsightTab::Chat, cx);
                            cx.notify();
                        });
                    });
                    cx.background_executor()
                        .timer(Duration::from_millis(220))
                        .await;
                    if let Some(dir) = &capture_dir {
                        let path = std::path::Path::new(dir).join("14-light-compact-chat.png");
                        capture_window_png(&window_handle, &path, cx);
                    }

                    let (theme, density) = previous;
                    cx.update(|cx| {
                        core_light
                            .read(cx)
                            .dispatch(SettingsCommand::SetTheme { theme });
                        core_light
                            .read(cx)
                            .dispatch(SettingsCommand::PatchAppearance {
                                patch: AppearancePreferencesPatch {
                                    density: Some(density),
                                    ..Default::default()
                                },
                            });
                    });
                    // Give the settings writer time to save before quitting.
                    cx.background_executor()
                        .timer(Duration::from_millis(800))
                        .await;
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
    }

    #[cfg(windows)]
    fn capture_window_png(
        window_handle: &gpui_kit::AnyWindowHandle,
        path: &std::path::Path,
        cx: &mut gpui_kit::AsyncApp,
    ) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows::Win32::Foundation::{HWND, RECT};
        use windows::Win32::Graphics::Gdi::{
            CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
            ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        };
        use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

        #[link(name = "user32")]
        extern "system" {
            fn PrintWindow(
                hwnd: *mut std::ffi::c_void,
                hdc: *mut std::ffi::c_void,
                flags: u32,
            ) -> i32;
        }
        const PW_RENDERFULLCONTENT: u32 = 2;

        let hwnd = cx.update(|cx| {
            window_handle
                .update(cx, |_, window, _| {
                    let Ok(handle) = HasWindowHandle::window_handle(window) else {
                        return None;
                    };
                    match handle.as_raw() {
                        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
                        _ => None,
                    }
                })
                .ok()
                .flatten()
        });
        let Some(hwnd_raw) = hwnd else {
            return;
        };
        let hwnd = HWND(hwnd_raw as _);
        unsafe {
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_err() {
                return;
            }
            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;
            if width <= 0 || height <= 0 {
                return;
            }
            let screen_dc = GetDC(None);
            let mem_dc = CreateCompatibleDC(Some(screen_dc));
            let bitmap = CreateCompatibleBitmap(screen_dc, width, height);
            let old = SelectObject(mem_dc, bitmap.into());
            let printed = PrintWindow(hwnd.0, mem_dc.0, PW_RENDERFULLCONTENT);
            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bgra = vec![0u8; (width * height * 4) as usize];
            let rows = if printed != 0 {
                GetDIBits(
                    mem_dc,
                    bitmap,
                    0,
                    height as u32,
                    Some(bgra.as_mut_ptr().cast()),
                    &mut bmi,
                    DIB_RGB_COLORS,
                )
            } else {
                0
            };
            SelectObject(mem_dc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            if rows == 0 {
                return;
            }
            for px in bgra.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
                px[3] = 255;
            }
            let png = faf_app::infra::png::encode_png(width as u32, height as u32, &bgra);
            let _ = std::fs::write(path, png);
        }
    }

    #[cfg(not(windows))]
    fn capture_window_png(
        _window_handle: &gpui_kit::AnyWindowHandle,
        _path: &std::path::Path,
        _cx: &mut gpui_kit::AsyncApp,
    ) {
    }
}
