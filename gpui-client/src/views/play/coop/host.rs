//! Co-op host dialog: campaign picker, mission list with search, mission art
//! preview (via `views/play/maps.rs`), and installed mods.

use crate::menu::AccessibleMenu;
use gpui_kit::component::scroll::ScrollableElement;
use std::collections::HashSet;

use crate::checkbox::CheckboxText;
use faf_domain::state::mods::ModType;
use faf_domain::state::settings::{BrowsingPreferencesPatch, HostGamePreferencesPatch};
use faf_domain::state::*;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::{Disableable, Selectable, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_args, t_count};
use crate::theme::{icon, tokens};

use super::super::maps::{MapIndex, PreviewCache};
use super::super::{button, dialog, input, new_input};
use super::model::{
    display_scenario_name, faction_color_token, scenario_badge, sort_coop_missions,
    sort_coop_scenarios, translate_coop_mission_description, translate_coop_mission_name,
    NO_CAMPAIGN,
};

const COOP_FEATURED_MOD: &str = "coop";

pub(super) fn open_host_coop(
    core: Entity<Core>,
    initial_mission_id: Option<i32>,
    initial_title: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let (connected, prefs, missions) = core.read(cx).read(|state| {
        (
            state.lobby.status == LobbyStatus::Connected,
            state.settings.browsing.host_coop.clone(),
            state.coop.missions.clone(),
        )
    });
    if !connected || window.has_active_dialog(cx) {
        return;
    }

    let core_ref = core.read(cx);
    core_ref.dispatch(CoopCommand::LoadCatalog);
    core_ref.dispatch(MapsCommand::LoadInstalled);
    core_ref.dispatch(MapsCommand::LoadVault);
    core_ref.dispatch(ModsCommand::LoadInstalled);

    let editor = cx.new(|cx| {
        HostCoopEditor::new(
            core.clone(),
            prefs,
            missions,
            initial_mission_id,
            initial_title,
            window,
            cx,
        )
    });
    let first = std::cell::Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            editor.read(cx).title.focus_handle(cx).focus(window, cx);
        }
        let on_close = editor.clone();
        dialog::surface(dialog, dialog::host_width(window), 24., cx)
            .title(dialog::title(t("lobby.host.titleCoop"), 20.))
            .overlay_closable(false)
            .on_close(move |_, _, cx| on_close.update(cx, |editor, cx| editor.remember(cx)))
            .child(editor.clone())
    });
}

struct HostCoopEditor {
    core: Entity<Core>,
    title: Entity<InputState>,
    title_touched: bool,
    password: Entity<InputState>,
    min: Entity<InputState>,
    max: Entity<InputState>,
    mission_search: Entity<InputState>,
    mission_list_focus: FocusHandle,
    mission_scroll: UniformListScrollHandle,
    mod_search: Entity<InputState>,
    friends: bool,
    enforce: bool,
    scenarios: Vec<CoopScenario>,
    missions: Vec<CoopMission>,
    campaign_id: Option<i32>,
    mission_id: Option<i32>,
    last_autofilled_mission_id: Option<i32>,
    requested_preview_batches: HashSet<i32>,
    art: PreviewCache,
    map_index: MapIndex,
    mods: Vec<InstalledMod>,
    mod_kind: ModType,
    presets: Vec<faf_domain::state::mods::ModPreset>,
    connected: bool,
    remembered: bool,
    initial_prefs: HostGamePreferences,
    _subscriptions: Vec<Subscription>,
}

impl HostCoopEditor {
    fn new(
        core: Entity<Core>,
        prefs: HostGamePreferences,
        initial_missions: Vec<CoopMission>,
        initial_mission_id: Option<i32>,
        initial_title: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.on_release(|this: &mut Self, cx| this.art.clear(cx))
            .detach();
        let title_touched = initial_title.is_some() || !prefs.title.is_empty();
        let start_title = initial_title
            .unwrap_or_else(|| prefs.title.clone())
            .chars()
            .take(HostGameConfig::MAX_TITLE_CHARS)
            .collect();
        let resolved_mission_id = initial_mission_id.or_else(|| {
            let folder = prefs.map.trim().to_ascii_lowercase();
            if folder.is_empty() {
                return None;
            }
            initial_missions
                .iter()
                .find(|mission| mission.map_folder_name.eq_ignore_ascii_case(&folder))
                .map(|mission| mission.id)
        });
        let resolved_campaign_id = resolved_mission_id.and_then(|id| {
            initial_missions
                .iter()
                .find(|mission| mission.id == id)
                .map(|mission| mission.scenario_id.unwrap_or(NO_CAMPAIGN))
        });

        let title = new_input(window, cx, "lobby.host.gameTitle", start_title);
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("lobby.host.password"))
                .default_value(if prefs.password_enabled {
                    prefs.password.clone()
                } else {
                    String::new()
                })
                .masked(true)
        });
        let min = new_input(
            window,
            cx,
            "lobby.host.minRatingPlaceholder",
            prefs.rating_min.map(|n| n.to_string()).unwrap_or_default(),
        );
        let max = new_input(
            window,
            cx,
            "lobby.host.maxRatingPlaceholder",
            prefs.rating_max.map(|n| n.to_string()).unwrap_or_default(),
        );
        let mission_search = new_input(
            window,
            cx,
            "lobby.coop.searchMissionsPlaceholder",
            String::new(),
        );
        let mod_search = new_input(
            window,
            cx,
            "lobby.host.searchModsPlaceholder",
            String::new(),
        );

        let mut subscriptions = vec![cx.subscribe(&title, |this, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.title_touched = true;
                cx.notify();
            }
        })];
        for field in [&password, &min, &max, &mission_search, &mod_search] {
            subscriptions.push(cx.subscribe(field, |_, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }));
        }
        subscriptions.push(cx.subscribe_in(
            &core,
            window,
            |this, _, event: &StateChanged, window, cx| {
                if event.touches(Slice::Coop)
                    || event.touches(Slice::Maps)
                    || event.touches(Slice::Mods)
                    || event.touches(Slice::Settings)
                    || event.touches(Slice::Lobby)
                {
                    this.refresh(event, window, cx);
                } else if event.touches(Slice::MapGenerator) || event.touches(Slice::Install) {
                    cx.notify();
                }
            },
        ));

        let mut this = Self {
            core,
            title,
            title_touched,
            password,
            min,
            max,
            mission_search,
            mission_list_focus: cx.focus_handle(),
            mission_scroll: UniformListScrollHandle::new(),
            mod_search,
            friends: prefs.visibility == "friends",
            enforce: prefs.enforce_rating_range,
            scenarios: Vec::new(),
            missions: Vec::new(),
            campaign_id: resolved_campaign_id,
            mission_id: resolved_mission_id,
            last_autofilled_mission_id: None,
            requested_preview_batches: HashSet::new(),
            art: PreviewCache::default(),
            map_index: MapIndex::default(),
            mods: Vec::new(),
            mod_kind: ModType::Ui,
            presets: Vec::new(),
            connected: false,
            remembered: false,
            initial_prefs: prefs,
            _subscriptions: subscriptions,
        };
        this.refresh(&StateChanged([Slice::All].into()), window, cx);
        this
    }

    fn refresh(&mut self, event: &StateChanged, window: &mut Window, cx: &mut Context<Self>) {
        self.core.read(cx).read(|state| {
            self.connected = state.lobby.status == LobbyStatus::Connected;
            if event.touches(Slice::Coop) {
                self.scenarios = state.coop.scenarios.clone();
                self.missions = state.coop.missions.clone();
            }
            if event.touches(Slice::Maps) {
                self.map_index.refresh(&state.maps.vault);
            }
            if event.touches(Slice::Mods) {
                self.mods.clone_from(&state.mods.installed);
            }
            if event.touches(Slice::Settings) {
                self.presets = state.settings.browsing.mod_presets.clone();
            }
        });
        if self.campaign_id.is_none() {
            if let Some(id) = self.mission_id {
                if let Some(mission) = self.missions.iter().find(|entry| entry.id == id) {
                    self.campaign_id = Some(mission.scenario_id.unwrap_or(NO_CAMPAIGN));
                }
            }
        }
        self.sync_autofill_and_previews(window, cx);
        cx.notify();
    }

    fn campaigns(&self) -> Vec<CoopScenario> {
        let mut list = sort_coop_scenarios(&self.scenarios);
        if self.missions.iter().any(|m| m.scenario_id.is_none()) {
            list.push(CoopScenario {
                id: NO_CAMPAIGN,
                name: t("lobby.coop.withoutCampaign"),
                description: String::new(),
                order: i32::MAX,
                faction: CoopFaction::Custom,
                category: CoopCategory::Custom,
            });
        }
        list
    }

    fn active_campaign_id(&self, campaigns: &[CoopScenario]) -> Option<i32> {
        self.campaign_id
            .filter(|id| campaigns.iter().any(|c| c.id == *id))
            .or_else(|| campaigns.first().map(|c| c.id))
    }

    fn missions_in_campaign(&self, campaign_id: Option<i32>, cx: &App) -> Vec<CoopMission> {
        let Some(campaign_id) = campaign_id else {
            return Vec::new();
        };
        let query = self.mission_search.read(cx).value().trim().to_lowercase();
        let filtered: Vec<CoopMission> = self
            .missions
            .iter()
            .filter(|mission| {
                if campaign_id == NO_CAMPAIGN {
                    mission.scenario_id.is_none()
                } else {
                    mission.scenario_id == Some(campaign_id)
                }
            })
            .filter(|mission| {
                query.is_empty()
                    || mission.name.to_lowercase().contains(&query)
                    || translate_coop_mission_name(&mission.map_folder_name, &mission.name)
                        .to_lowercase()
                        .contains(&query)
                    || mission.map_folder_name.to_lowercase().contains(&query)
            })
            .cloned()
            .collect();
        sort_coop_missions(&filtered)
    }

    fn selected_mission(&self, missions: &[CoopMission]) -> Option<CoopMission> {
        self.mission_id
            .and_then(|id| missions.iter().find(|mission| mission.id == id))
            .or_else(|| missions.first())
            .cloned()
    }

    fn sync_autofill_and_previews(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let campaigns = self.campaigns();
        let active_campaign = self.active_campaign_id(&campaigns);
        let missions = self.missions_in_campaign(active_campaign, cx);

        // Batch-load local previews for the visible campaign once.
        if let Some(campaign_id) = active_campaign {
            if !missions.is_empty() && self.requested_preview_batches.insert(campaign_id) {
                let folders: Vec<String> = missions
                    .iter()
                    .map(|mission| mission.map_folder_name.clone())
                    .filter(|folder| !folder.is_empty())
                    .collect();
                if !folders.is_empty() {
                    self.core.read(cx).dispatch(MapsCommand::LoadLocalPreviews {
                        folder_names: folders,
                    });
                }
            }
        }

        if let Some(selected) = self.selected_mission(&missions) {
            if !self.title_touched && self.last_autofilled_mission_id != Some(selected.id) {
                self.last_autofilled_mission_id = Some(selected.id);
                let default_title: String =
                    t_args("lobby.coop.defaultTitle", &[("mission", &selected.name)])
                        .chars()
                        .take(HostGameConfig::MAX_TITLE_CHARS)
                        .collect();
                self.title.update(cx, |state, cx| {
                    state.set_value(default_title, window, cx);
                });
                // Setting the value emits InputEvent::Change synchronously or
                // queued; keep `title_touched` false until the user edits.
                self.title_touched = false;
            }
        }
    }

    fn admission(
        &self,
        selected: Option<&CoopMission>,
        cx: &App,
    ) -> Result<HostGameConfig, String> {
        let Some(mission) = selected else {
            return Err(t("lobby.host.error.selectMission"));
        };
        let read_rating = |field: &Entity<InputState>| {
            let value = field.read(cx).value();
            match value.trim() {
                "" => Ok(None),
                digits => digits.parse::<i32>().map(Some).map_err(|_| rating_bounds()),
            }
        };
        let password = self.password.read(cx).value().to_string();
        HostGameConfig {
            title: self.title.read(cx).value().to_string(),
            mod_name: COOP_FEATURED_MOD.into(),
            visibility: if self.friends { "friends" } else { "public" }.into(),
            map: mission.map_folder_name.clone(),
            password: (!password.is_empty()).then_some(password),
            enforce_rating_range: self.enforce,
            rating_min: read_rating(&self.min)?,
            rating_max: read_rating(&self.max)?,
        }
        .validated()
        .map_err(|reason| {
            if reason.starts_with("Rating limits") {
                return rating_bounds();
            }
            let key = match reason.as_str() {
                "Game title is required." => "lobby.host.error.title",
                "Game title must contain printable ASCII characters only." => {
                    "lobby.host.error.titleAscii"
                }
                "Password must contain printable ASCII characters only." => {
                    "lobby.host.error.passwordAscii"
                }
                "Minimum rating cannot be greater than maximum rating." => {
                    "lobby.host.error.ratingOrder"
                }
                "Map is required." => "lobby.host.error.selectMission",
                _ => return reason,
            };
            t(key)
        })
    }

    fn remember(&mut self, cx: &App) {
        if self.remembered {
            return;
        }
        self.remembered = true;
        let campaigns = self.campaigns();
        let active_campaign = self.active_campaign_id(&campaigns);
        let missions = self.missions_in_campaign(active_campaign, cx);
        let selected = self.selected_mission(&missions);
        let password = self.password.read(cx).value().to_string();
        let next = HostGamePreferences {
            title: self.title.read(cx).value().to_string(),
            featured_mod: COOP_FEATURED_MOD.into(),
            visibility: if self.friends { "friends" } else { "public" }.into(),
            map: selected
                .map(|mission| mission.map_folder_name)
                .unwrap_or_default(),
            password_enabled: !password.is_empty(),
            password: password.clone(),
            enforce_rating_range: self.enforce,
            rating_min: self.min.read(cx).value().trim().parse().ok(),
            rating_max: self.max.read(cx).value().trim().parse().ok(),
        };
        let core = self.core.read(cx);
        if next != self.initial_prefs {
            core.dispatch(SettingsCommand::PatchBrowsing {
                patch: Box::new(BrowsingPreferencesPatch {
                    host_coop: Some(HostGamePreferencesPatch {
                        title: Some(next.title),
                        featured_mod: Some(next.featured_mod),
                        visibility: Some(next.visibility),
                        map: Some(next.map),
                        password_enabled: Some(next.password_enabled),
                        password: Some(next.password),
                        enforce_rating_range: Some(next.enforce_rating_range),
                        rating_min: Some(next.rating_min),
                        rating_max: Some(next.rating_max),
                    }),
                    ..Default::default()
                }),
            });
        }
        core.dispatch(LobbyCommand::ClearHostPrefill);
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.remembered || !self.connected {
            return;
        }
        let campaigns = self.campaigns();
        let active_campaign = self.active_campaign_id(&campaigns);
        let missions = self.missions_in_campaign(active_campaign, cx);
        let selected = self.selected_mission(&missions);
        if let (Some(mission), Ok(config)) =
            (selected.as_ref(), self.admission(selected.as_ref(), cx))
        {
            self.remember(cx);
            let core = self.core.read(cx);
            core.dispatch(LobbyCommand::Host { config });
            core.dispatch(CoopCommand::SelectMission {
                mission_id: mission.id,
            });
            window.close_dialog(cx);
        }
    }

    fn choose_random(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let campaigns = self.campaigns();
        let active_campaign = self.active_campaign_id(&campaigns);
        let missions = self.missions_in_campaign(active_campaign, cx);
        if missions.is_empty() {
            return;
        }
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos() as usize);
        let mut index = nanos % missions.len();
        if missions.len() > 1 && Some(missions[index].id) == self.mission_id {
            index = (index + 1) % missions.len();
        }
        self.mission_id = Some(missions[index].id);
        self.sync_autofill_and_previews(window, cx);
        cx.notify();
    }

    fn render_campaigns(
        &self,
        campaigns: &[CoopScenario],
        active_campaign_id: Option<i32>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();
        dialog::host_column(&colors)
            .h_full()
            .child(dialog::column_title(
                "lobby.coop.campaigns",
                "book",
                &colors,
            ))
            .when(campaigns.is_empty(), |node| {
                node.child(
                    div()
                        .text_color(colors.muted)
                        .child(crate::i18n::label("lobby.coop.loadingMissions")),
                )
            })
            .when(!campaigns.is_empty(), |node| {
                node.child(crate::scrollbars::panel(
                    div()
                        .id("host-coop-campaigns")
                        .role(Role::List)
                        .aria_label(crate::i18n::label("lobby.coop.campaigns"))
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .p(px(6.))
                        .bg(colors.bg)
                        .rounded(colors.radius("md"))
                        .border_1()
                        .border_color(colors.border)
                        .flex()
                        .flex_col()
                        .gap(colors.space(1))
                        .children(campaigns.iter().map(|campaign| {
                            let id = campaign.id;
                            let active = Some(id) == active_campaign_id;
                            let name = if id == NO_CAMPAIGN {
                                campaign.name.clone()
                            } else {
                                display_scenario_name(campaign)
                            };
                            let badge_key =
                                format!("lobby.coop.badge.{}", scenario_badge(campaign));
                            let badge_color = faction_color_token(campaign.faction)
                                .map(|tok| colors.color(tok))
                                .unwrap_or(colors.muted);
                            div()
                                .id(("host-coop-campaign", id as usize))
                                .role(Role::ListItem)
                                .aria_selected(active)
                                .aria_label(name.clone())
                                .cursor_pointer()
                                .px(colors.space(2))
                                .py(colors.space(2))
                                .rounded(colors.radius("sm"))
                                .border_1()
                                .border_color(if active { colors.accent } else { colors.border })
                                .bg(if active {
                                    colors.surface_raised
                                } else {
                                    colors.surface
                                })
                                .hover(|s| s.bg(colors.surface_hover))
                                .flex()
                                .flex_col()
                                .items_start()
                                .gap(colors.space(1))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.campaign_id = Some(id);
                                    this.mission_id = None;
                                    this.mission_search
                                        .update(cx, |state, cx| state.set_value("", window, cx));
                                    this.sync_autofill_and_previews(window, cx);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .min_w_0()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(name),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(badge_color)
                                        .border_1()
                                        .border_color(badge_color)
                                        .rounded(colors.radius("sm"))
                                        .px(colors.space(1))
                                        .child(t(&badge_key).to_uppercase()),
                                )
                        })),
                    None,
                ))
            })
    }

    fn select_mission(&mut self, id: i32, window: &mut Window, cx: &mut Context<Self>) {
        self.mission_id = Some(id);
        self.sync_autofill_and_previews(window, cx);
        cx.notify();
    }

    fn render_missions(
        &self,
        missions: &[CoopMission],
        selected_id: Option<i32>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let count = missions.len();
        let entries = missions.to_vec();
        let mission_ids: Vec<_> = missions.iter().map(|mission| mission.id).collect();
        let selected_index = mission_ids
            .iter()
            .position(|id| Some(*id) == selected_id)
            .unwrap_or(0);
        dialog::host_column(&colors)
            .h_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(colors.space(2))
                    .child(dialog::column_title("lobby.coop.mission", "flag", &colors))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(colors.muted)
                            .child(t_count("lobby.coop.missionCount", count as i64)),
                    ),
            )
            .child(
                input(&self.mission_search, "lobby.coop.searchMissionsAria")
                    .gap(px(8.))
                    .bg(colors.bg)
                    .prefix(icon("search").size(px(13.)).text_color(colors.muted)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .rounded(colors.radius("md"))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.bg)
                    .when(entries.is_empty(), |node| {
                        node.child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .text_color(colors.muted)
                                .child(crate::i18n::label("lobby.coop.noMissions")),
                        )
                    })
                    .when(!entries.is_empty(), |node| {
                        node.child(
                            div()
                                .id("host-coop-mission-list")
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_h_0()
                                .role(Role::ListBox)
                                .aria_label(crate::i18n::label("lobby.coop.missionListAria"))
                                .track_focus(&self.mission_list_focus)
                                .tab_index(0)
                                .focus_visible(|style| style.border_1().border_color(colors.accent))
                                .on_key_down(cx.listener(
                                    move |this, event: &KeyDownEvent, window, cx| {
                                        let index = match event.keystroke.key.as_str() {
                                            "up" => selected_index.saturating_sub(1),
                                            "down" => {
                                                (selected_index + 1).min(mission_ids.len() - 1)
                                            }
                                            "home" => 0,
                                            "end" => mission_ids.len() - 1,
                                            _ => return,
                                        };
                                        this.select_mission(mission_ids[index], window, cx);
                                        this.mission_scroll
                                            .scroll_to_item(index, ScrollStrategy::Nearest);
                                        cx.stop_propagation();
                                    },
                                ))
                                .child(crate::scrollbars::uniform(
                                    uniform_list(
                                        "host-coop-mission-rows",
                                        count,
                                        cx.processor(
                                            move |_, range: std::ops::Range<usize>, _, cx| {
                                                let colors = tokens(cx).clone();
                                                range
                                                    .filter_map(|index| {
                                                        let mission = entries.get(index)?;
                                                        let id = mission.id;
                                                        let active = selected_id == Some(id);
                                                        let title = translate_coop_mission_name(
                                                            &mission.map_folder_name,
                                                            &mission.name,
                                                        );
                                                        let folder =
                                                            mission.map_folder_name.clone();
                                                        Some(
                                                div()
                                                    .id(("host-coop-mission", id as usize))
                                                    .w_full()
                                                    .role(Role::ListBoxOption)
                                                    .aria_selected(active)
                                                    .when(active, |row| {
                                                        row.aria_active_descendant()
                                                    })
                                                    .aria_label(title.clone())
                                                    .h(px(34.))
                                                    .px(colors.space(2))
                                                    .cursor_pointer()
                                                    .rounded(colors.radius("sm"))
                                                    .bg(if active {
                                                        colors.surface_raised
                                                    } else {
                                                        colors.surface.opacity(0.)
                                                    })
                                                    .border_1()
                                                    .border_color(if active {
                                                        colors.accent
                                                    } else {
                                                        colors.border.opacity(0.)
                                                    })
                                                    .hover(|s| s.bg(colors.surface_hover))
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(colors.space(1))
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.mission_list_focus
                                                                .focus(window, cx);
                                                            this.select_mission(id, window, cx);
                                                        },
                                                    ))
                                                    .on_a11y_action(AccessibleAction::Click, {
                                                        let view = cx.weak_entity();
                                                        move |_, window, cx| {
                                                            let _ = view.update(cx, |this, cx| {
                                                                this.mission_list_focus
                                                                    .focus(window, cx);
                                                                this.select_mission(id, window, cx);
                                                            });
                                                        }
                                                    })
                                                    .child(
                                                        div()
                                                            .truncate()
                                                            .font_weight(if active {
                                                                FontWeight::SEMIBOLD
                                                            } else {
                                                                FontWeight::NORMAL
                                                            })
                                                            .child(title),
                                                    )
                                                    .child(
                                                        div()
                                                            .truncate()
                                                            .text_size(px(11.))
                                                            .text_color(colors.muted)
                                                            .child(folder),
                                                    ),
                                            )
                                                    })
                                                    .collect()
                                            },
                                        ),
                                    )
                                    .w_full()
                                    .flex_1()
                                    .min_h_0()
                                    .track_scroll(&self.mission_scroll),
                                    Some(&self.mission_scroll),
                                )),
                        )
                    }),
            )
            .child(
                button("host-coop-random-mission", "lobby.coop.randomMission")
                    .icon(icon("refresh").size(px(14.)))
                    .disabled(count == 0)
                    .on_click(cx.listener(|this, _, window, cx| this.choose_random(window, cx))),
            )
    }

    fn render_preview(
        &mut self,
        selected: Option<&CoopMission>,
        active_campaign_name: &str,
        faction: CoopFaction,
        width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let preview_size = (width - 44.).max(100.);
        let content = if let Some(mission) = selected {
            let title = translate_coop_mission_name(&mission.map_folder_name, &mission.name);
            let description =
                translate_coop_mission_description(&mission.map_folder_name, &mission.description);
            let art = self.art.image_for_mission(
                &self.core,
                &self.map_index,
                mission,
                &title,
                faction,
                cx,
            );
            div()
                .flex()
                .flex_col()
                .gap(colors.space(2))
                .child(
                    div()
                        .size(px(preview_size))
                        .mx_auto()
                        .flex_none()
                        .bg(colors.bg)
                        .overflow_hidden()
                        .rounded(colors.radius("md"))
                        .border_1()
                        .border_color(colors.border)
                        .child(art),
                )
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .text_size(px(11.))
                        .child(
                            div()
                                .flex()
                                .gap(colors.space(1))
                                .child(
                                    div()
                                        .text_color(colors.muted)
                                        .child(format!("{}:", t("lobby.coop.campaign"))),
                                )
                                .child(div().truncate().child(active_campaign_name.to_owned())),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(colors.space(1))
                                .child(
                                    div()
                                        .text_color(colors.muted)
                                        .child(format!("{}:", t("lobby.coop.mapFolder"))),
                                )
                                .child(div().truncate().child(mission.map_folder_name.clone())),
                        ),
                )
                .when(!description.is_empty(), |node| {
                    node.child(
                        div()
                            .id("host-coop-briefing")
                            .text_size(px(11.))
                            .text_color(colors.muted)
                            .child(description),
                    )
                })
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(colors.space(3))
                .text_color(colors.muted)
                .child(
                    div()
                        .size(px(preview_size))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(colors.bg)
                        .border_1()
                        .border_color(colors.border)
                        .rounded(colors.radius("md"))
                        .child(icon("maps").size(px(32.))),
                )
                .child(crate::i18n::label("lobby.coop.selectMission"))
                .into_any_element()
        };

        dialog::host_column(&colors)
            .h_full()
            .child(dialog::column_title(
                "lobby.coop.selectedMission",
                "info",
                &colors,
            ))
            .child(crate::scrollbars::panel(
                div()
                    .id("host-coop-preview-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(10.))
                    .border_1()
                    .border_color(colors.border)
                    .rounded(colors.radius("md"))
                    .bg(colors.bg)
                    .child(content),
                None,
            ))
    }

    fn set_visible_mods(&self, enabled: bool, cx: &App) {
        let query = self.mod_search.read(cx).value().trim().to_lowercase();
        let uids = self
            .mods
            .iter()
            .filter(|entry| {
                if entry.mod_type == self.mod_kind
                    && entry.display_name.to_lowercase().contains(&query)
                {
                    enabled
                } else {
                    entry.enabled
                }
            })
            .map(|entry| entry.uid.clone())
            .collect();
        self.core
            .read(cx)
            .dispatch(ModsCommand::SetActiveMods { uids });
    }

    fn render_mods(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let query = self.mod_search.read(cx).value().trim().to_lowercase();
        let mods: Vec<_> = self
            .mods
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                (entry.mod_type == self.mod_kind
                    && entry.display_name.to_lowercase().contains(&query))
                .then_some(index)
            })
            .collect();
        let empty = mods.is_empty();
        let active = self.mods.iter().filter(|entry| entry.enabled).count();
        let can_enable = mods.iter().any(|&index| !self.mods[index].enabled);
        let can_disable = mods.iter().any(|&index| self.mods[index].enabled);
        let count = mods.len();
        let presets = self.presets.clone();
        let core = self.core.clone();
        dialog::host_column(&colors)
            .h_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(colors.space(1))
                    .child(dialog::column_title("lobby.host.mods", "mods", &colors))
                    .child(
                        div()
                            .ml_auto()
                            .text_size(px(11.))
                            .text_color(colors.muted)
                            .child(t_args(
                                "lobby.host.modCount",
                                &[
                                    ("active", &active.to_string()),
                                    ("installed", &self.mods.len().to_string()),
                                ],
                            )),
                    )
                    .child(
                        crate::controls::button("host-coop-reload-mods")
                            .ghost()
                            .w(px(22.))
                            .h(px(22.))
                            .icon(icon("refresh").size(px(12.)))
                            .tooltip(crate::i18n::label("lobby.host.reloadMods"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.core.read(cx).dispatch(ModsCommand::LoadInstalled);
                            })),
                    ),
            )
            .child(
                div()
                    .id("host-coop-mod-tabs")
                    .role(Role::TabList)
                    .aria_label(crate::i18n::label("lobby.host.mods"))
                    .flex()
                    // The web `.section-tabs` gap between tabs.
                    .gap(px(4.))
                    .border_b_1()
                    .border_color(colors.border)
                    .children(
                        [
                            (ModType::Ui, "lobby.host.uiMods"),
                            (ModType::Sim, "lobby.host.simMods"),
                        ]
                        .map(|(kind, key)| {
                            let entries = self.mods.iter().filter(|entry| entry.mod_type == kind);
                            let total = entries.clone().count();
                            let active = entries.filter(|entry| entry.enabled).count();
                            let selected = kind == self.mod_kind;
                            crate::controls::button(key)
                                .h(px(30.))
                                .flex_1()
                                .ghost()
                                .rounded_none()
                                .border_b_2()
                                .border_color(colors.accent.opacity(if selected { 1. } else { 0. }))
                                .role(Role::Tab)
                                .selected(selected)
                                .label(format!("{} ({active}/{total})", t(key)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.mod_kind = kind;
                                    cx.notify();
                                }))
                        }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(colors.space(1))
                    .child(
                        div().flex_1().min_w_0().child(
                            input(&self.mod_search, "lobby.host.searchModsAria")
                                .gap(px(8.))
                                .bg(colors.bg)
                                .prefix(icon("search").size(px(13.)).text_color(colors.muted)),
                        ),
                    )
                    .child(
                        button("host-coop-mod-presets", "lobby.host.presets")
                            .icon(icon("mods").size(px(13.)))
                            .disabled(presets.is_empty())
                            .accessible_menu(move |menu, _, _| {
                                presets.iter().fold(menu, |menu, preset| {
                                    let uids = preset.uids.clone();
                                    let core = core.clone();
                                    menu.item(PopupMenuItem::new(preset.name.clone()).on_click(
                                        move |_, _, cx| {
                                            core.read(cx).dispatch(ModsCommand::SetActiveMods {
                                                uids: uids.clone(),
                                            });
                                        },
                                    ))
                                })
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .rounded(colors.radius("md"))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.bg)
                    .when(empty, |node| {
                        node.child(div().text_color(colors.muted).child(t(
                            if self.mods.is_empty() {
                                "lobby.host.noInstalledMods"
                            } else {
                                "lobby.host.noModsMatch"
                            },
                        )))
                    })
                    .when(!empty, |node| {
                        node.child(crate::scrollbars::uniform(
                            uniform_list(
                                "host-coop-installed-mods",
                                count,
                                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                                    range
                                        .filter_map(|index| {
                                            let entry = this.mods.get(*mods.get(index)?)?;
                                            let uid = entry.uid.clone();
                                            Some(
                                                div().h(px(32.)).flex().items_center().child(
                                                    Checkbox::new(SharedString::from(format!(
                                                        "host-coop-toggle-mod-{uid}"
                                                    )))
                                                    .text_label(cx, entry.display_name.clone())
                                                    .checked(entry.enabled)
                                                    .on_click(cx.listener(
                                                        move |this, enabled: &bool, _, cx| {
                                                            this.core.read(cx).dispatch(
                                                                ModsCommand::ToggleMod {
                                                                    uid: uid.clone(),
                                                                    enabled: *enabled,
                                                                },
                                                            );
                                                        },
                                                    )),
                                                ),
                                            )
                                        })
                                        .collect()
                                }),
                            )
                            .w_full()
                            .flex_1()
                            .min_h_0(),
                            None,
                        ))
                    }),
            )
            .child(
                div()
                    .flex()
                    .gap(colors.space(1))
                    .child(
                        button("host-coop-mods-enable-all", "lobby.host.enableAll")
                            .flex_1()
                            .disabled(!can_enable)
                            .on_click(
                                cx.listener(|this, _, _, cx| this.set_visible_mods(true, cx)),
                            ),
                    )
                    .child(
                        button("host-coop-mods-disable-all", "lobby.host.disableAll")
                            .flex_1()
                            .disabled(!can_disable)
                            .on_click(
                                cx.listener(|this, _, _, cx| this.set_visible_mods(false, cx)),
                            ),
                    ),
            )
    }
}

impl Render for HostCoopEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let campaigns = self.campaigns();
        let active_campaign_id = self.active_campaign_id(&campaigns);
        let campaign = active_campaign_id.and_then(|id| campaigns.iter().find(|c| c.id == id));
        let active_campaign_name = campaign
            .map(|c| {
                if c.id == NO_CAMPAIGN {
                    c.name.clone()
                } else {
                    display_scenario_name(c)
                }
            })
            .unwrap_or_else(|| t("lobby.coop.withoutCampaign"));
        let missions = self.missions_in_campaign(active_campaign_id, cx);
        let selected = self.selected_mission(&missions);
        let error = self.admission(selected.as_ref(), cx).err();

        let panel_width = dialog::host_width(window);
        let grid_height = dialog::host_grid_height(window);
        let narrow = panel_width < 1160.;
        let single = panel_width < 640.;
        let column_height = if narrow { 340. } else { grid_height };
        let row_width = panel_width - 50.;
        let campaigns_width = if single {
            row_width
        } else if narrow {
            (row_width - 12.) / 2.
        } else {
            220.
        };
        let mods_width = if narrow { campaigns_width } else { 360. };
        let preview_width = if narrow { campaigns_width } else { 390. };
        let missions_width = if narrow {
            campaigns_width
        } else {
            row_width - campaigns_width - mods_width - preview_width - 36.
        };

        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .child(
                div()
                    .id("host-coop-dialog-body")
                    .max_h(px(
                        (f32::from(window.viewport_size().height) - 180.).max(160.)
                    ))
                    .overflow_y_scrollbar()
                    .flex()
                    .flex_col()
                    .gap(colors.space(3))
                    .child(
                        div()
                            .text_color(colors.muted)
                            .text_size(px(12.))
                            .child(crate::i18n::label("lobby.coop.hostSubtitle")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(colors.space(3))
                            .px(colors.space(3))
                            .py(colors.space(2))
                            .rounded(colors.radius("lg"))
                            .border_1()
                            .border_color(colors.border)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(190.))
                                    .max_w(px(580.))
                                    .flex()
                                    .items_center()
                                    .gap(colors.space(2))
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(colors.muted)
                                            .child(t("lobby.host.gameTitle").to_uppercase()),
                                    )
                                    .child(div().flex_1().min_w_0().child(
                                        input(&self.title, "lobby.host.gameTitle").bg(colors.bg),
                                    )),
                            )
                            .child(div().w(px(120.)).child(
                                input(&self.password, "lobby.host.passwordAria").bg(colors.bg),
                            ))
                            .child(
                                Checkbox::new("host-coop-friends-only")
                                    .text_label(cx, t("lobby.host.onlyFriends"))
                                    .checked(self.friends)
                                    .on_click(cx.listener(|this, value: &bool, _, cx| {
                                        this.friends = *value;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(colors.space(1))
                                    .child(
                                        Checkbox::new("host-coop-enforce-rating")
                                            .text_label(cx, t("lobby.host.enforceRating"))
                                            .checked(self.enforce)
                                            .on_click(cx.listener(|this, value: &bool, _, cx| {
                                                this.enforce = *value;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        div().w(px(58.)).child(
                                            input(&self.min, "lobby.host.minRating")
                                                .bg(colors.bg)
                                                .disabled(!self.enforce),
                                        ),
                                    )
                                    .child(
                                        div().w(px(58.)).child(
                                            input(&self.max, "lobby.host.maxRating")
                                                .bg(colors.bg)
                                                .disabled(!self.enforce),
                                        ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(colors.space(3))
                            .child(
                                div().w(px(campaigns_width)).h(px(column_height)).child(
                                    self.render_campaigns(&campaigns, active_campaign_id, cx),
                                ),
                            )
                            .child(div().w(px(missions_width)).h(px(column_height)).child(
                                self.render_missions(
                                    &missions,
                                    selected.as_ref().map(|m| m.id),
                                    cx,
                                ),
                            ))
                            .child(
                                div().w(px(preview_width)).h(px(column_height)).child(
                                    self.render_preview(
                                        selected.as_ref(),
                                        &active_campaign_name,
                                        campaign.map_or(CoopFaction::Custom, |campaign| {
                                            campaign.faction
                                        }),
                                        preview_width,
                                        cx,
                                    ),
                                ),
                            )
                            .child(
                                div()
                                    .w(px(mods_width))
                                    .h(px(column_height))
                                    .child(self.render_mods(cx)),
                            ),
                    ),
            )
            .child(
                dialog::footer(&colors)
                    .children(error.clone().map(|message| {
                        div()
                            .id("host-coop-config-error")
                            .role(Role::Alert)
                            .aria_label(message.clone())
                            .flex_1()
                            .text_color(colors.error)
                            .child(message)
                    }))
                    .child(
                        button("cancel-host-coop", "lobby.host.cancel").on_click(cx.listener(
                            |this, _, window, cx| {
                                this.remember(cx);
                                window.close_dialog(cx);
                            },
                        )),
                    )
                    .child(
                        button("submit-host-coop", "lobby.host.submit")
                            .primary()
                            .disabled(error.is_some() || !self.connected)
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
    }
}

fn rating_bounds() -> String {
    t_args(
        "lobby.host.error.ratingBounds",
        &[
            ("min", &HostGameConfig::MIN_RATING.to_string()),
            ("max", &HostGameConfig::MAX_RATING.to_string()),
        ],
    )
}
