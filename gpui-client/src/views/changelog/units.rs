//! The unit history, laid out like a unit database: every unit as its build
//! icon, by faction and then land, air, naval and structures, and the units
//! picked from it compared across the game releases. One unit gets a head of
//! its own with its main values; several get a card each and a table side by
//! side. Then a chart of the ticked values, and every release that changed
//! one of the units as a timeline; a release opens its patch notes. Ported
//! from `UnitHistoryView.tsx`.

use gpui_kit::component::scroll::ScrollableElement;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use crate::checkbox::CheckboxText;
use faf_domain::protocol::unit_history::{
    UnitChange, UnitHistory, UnitSource, UnitSummary, UnitValueKey,
};
use faf_domain::state::{
    ChangelogCommand, ChangelogSection, NavCommand, UnitHistoryCommand, UnitHistoryStatus,
    UnitListStatus, MAX_SELECTED,
};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable, Selectable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::chart::{self, ChartColors, ChartData, ChartGeometry, ChartSeries, DASHES};
use super::text::{format_number, iso_day, openable_link};
use super::units_model::*;
use super::verdict::{value_verdict, Verdict};
use super::widgets::{self, Tone};
use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_args, t_count};
use crate::theme::{icon, tokens, Tokens};

const SEARCH_KEY: &str = "changelog.units.search";
const FACTION_KEY: &str = "changelog.units.faction";
const TECH_KEY: &str = "changelog.units.tech";

/// A row of the unit grid.
#[derive(Clone)]
enum GridRow {
    Faction(String),
    Kind(&'static str),
    Tier {
        tech: Option<u8>,
        units: Vec<UnitSummary>,
    },
}

/// A value ticked for the chart, and the colour it keeps while ticked.
#[derive(Clone)]
struct Ticked {
    id: String,
    color: usize,
}

pub struct UnitsPanel {
    core: Entity<Core>,
    search: Entity<InputState>,
    query: String,
    faction: String,
    tech: Option<u8>,
    list_status: UnitListStatus,
    units: Vec<UnitSummary>,
    selected: Vec<String>,
    histories: BTreeMap<String, UnitHistoryStatus>,
    grid: Vec<GridRow>,
    grid_list: ListState,
    /// Every unit in the grid, in order, for the arrow keys.
    order: Vec<String>,
    tile_focus: HashMap<String, FocusHandle>,
    ticked: Vec<Ticked>,
    /// Which units the ticked values were chosen for.
    ticked_for: String,
    hover: Option<usize>,
    geometry: ChartGeometry,
    _subscriptions: [Subscription; 2],
}

impl UnitsPanel {
    pub fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (saved, faction, tech) = core.read(cx).read(|state| {
            let text = |key| {
                widgets::stored_filter(state, key)
                    .and_then(|value| value.as_str().map(str::to_string))
                    .unwrap_or_default()
            };
            let tech = widgets::stored_filter(state, TECH_KEY)
                .and_then(|value| value.as_u64())
                .and_then(|value| u8::try_from(value).ok());
            (text(SEARCH_KEY), text(FACTION_KEY), tech)
        });
        let query = saved.trim().to_lowercase();
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("changelog.units.searchPlaceholder"))
                .default_value(saved)
        });
        let search_subscription = cx.subscribe_in(&search, window, |this, state, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                let value = state.read(cx).value().to_string();
                this.query = value.trim().to_lowercase();
                widgets::remember_search(&this.core, SEARCH_KEY, value, cx);
                this.rebuild_grid();
                cx.notify();
            }
        });
        let core_subscription =
            cx.subscribe_in(&core, window, |this, _, event: &StateChanged, _, cx| {
                if event.touches(Slice::UnitHistory) {
                    this.refresh(cx);
                }
            });
        let mut panel = Self {
            core,
            search,
            query,
            faction,
            tech,
            list_status: UnitListStatus::Idle,
            units: Vec::new(),
            selected: Vec::new(),
            histories: BTreeMap::new(),
            grid: Vec::new(),
            grid_list: ListState::new(0, ListAlignment::Top, px(400.)),
            order: Vec::new(),
            tile_focus: HashMap::new(),
            ticked: Vec::new(),
            ticked_for: String::new(),
            hover: None,
            geometry: ChartGeometry::default(),
            _subscriptions: [search_subscription, core_subscription],
        };
        panel.refresh(cx);
        panel
    }

    pub fn forget_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.query.clear();
        self.faction.clear();
        self.tech = None;
        self.rebuild_grid();
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let units_changed = self.core.read(cx).read(|state| {
            let history = &state.unit_history;
            self.list_status = history.list_status.clone();
            self.selected = history.selected.clone();
            if self.histories != history.histories {
                self.histories = history.histories.clone();
            }
            if self.units != history.units {
                self.units = history.units.clone();
                true
            } else {
                false
            }
        });
        if units_changed {
            self.rebuild_grid();
        }
        self.sync_ticked();
        cx.notify();
    }

    fn rebuild_grid(&mut self) {
        let filtered = filter_units(&self.units, &self.query, &self.faction, self.tech);
        self.order = filtered.iter().map(|unit| unit.id.clone()).collect();
        let mut grid = Vec::new();
        for group in group_units(&filtered) {
            grid.push(GridRow::Faction(group.faction));
            for kind in group.kinds {
                grid.push(GridRow::Kind(kind_key(kind.kind)));
                for tier in kind.tiers {
                    grid.push(GridRow::Tier {
                        tech: tier.tech,
                        units: tier.units,
                    });
                }
            }
        }
        self.grid = grid;
        self.grid_list.reset(self.grid.len());
    }

    fn ready(&self) -> Vec<&UnitHistory> {
        self.selected
            .iter()
            .filter_map(|id| match self.histories.get(id) {
                Some(UnitHistoryStatus::Ready { history }) => Some(history.as_ref()),
                _ => None,
            })
            .collect()
    }

    /// A new set of units shown starts the chart over on its default values,
    /// as the web chart remounts.
    fn sync_ticked(&mut self) {
        let ready = self.ready();
        let key = ready
            .iter()
            .map(|history| history.unit.id.as_str())
            .collect::<Vec<_>>()
            .join(",");
        if key == self.ticked_for {
            return;
        }
        let ticked = match ready.as_slice() {
            [] => Vec::new(),
            [single] => default_stat_keys(single, CHART_COLORS)
                .iter()
                .enumerate()
                .map(|(index, key)| Ticked {
                    id: value_key_id(key),
                    color: index + 1,
                })
                .collect(),
            [first, ..] => default_key(first)
                .map(|key| Ticked {
                    id: value_key_id(&key),
                    color: 1,
                })
                .into_iter()
                .collect(),
        };
        self.ticked = ticked;
        self.ticked_for = key;
        self.hover = None;
    }

    fn unit(&self, id: &str) -> Option<&UnitSummary> {
        self.units.iter().find(|unit| unit.id == id)
    }

    fn set_selection(&self, ids: Vec<String>, cx: &App) {
        self.core
            .read(cx)
            .dispatch(UnitHistoryCommand::SetSelection { ids });
    }

    fn toggle_unit(&self, id: &str, cx: &App) {
        let mut ids = self.selected.clone();
        if let Some(position) = ids.iter().position(|selected| selected == id) {
            ids.remove(position);
        } else if ids.len() < MAX_SELECTED {
            ids.push(id.to_string());
        } else {
            return;
        }
        self.set_selection(ids, cx);
    }

    fn open_release(core: &Entity<Core>, id: &str, cx: &App) {
        core.read(cx).dispatch(NavCommand::SelectChangelogSection {
            section: ChangelogSection::Game,
        });
        core.read(cx)
            .dispatch(ChangelogCommand::Select { id: id.to_string() });
    }

    /// Each picked unit's colour: its faction's, then lighter and darker
    /// shades of it for a second, third, ... unit of that faction.
    fn unit_colors(&self, colors: &Tokens) -> HashMap<String, Hsla> {
        let mut seen: HashMap<String, usize> = HashMap::new();
        self.selected
            .iter()
            .map(|id| {
                let faction = self
                    .unit(id)
                    .and_then(|unit| unit.faction.clone())
                    .unwrap_or_default()
                    .to_lowercase();
                let base = if faction.is_empty() {
                    colors.muted
                } else {
                    colors.color(&format!("unitdb-{faction}"))
                };
                let place = seen.entry(faction).or_insert(0);
                let shade = shade(base, *place, colors);
                *place += 1;
                (id.clone(), shade)
            })
            .collect()
    }

    fn set_faction(&mut self, faction: &str, cx: &mut Context<Self>) {
        self.faction = faction.to_string();
        widgets::persist_filter(&self.core, FACTION_KEY, faction.into(), cx);
        self.rebuild_grid();
        cx.notify();
    }

    fn set_tech(&mut self, tech: Option<u8>, cx: &mut Context<Self>) {
        self.tech = tech;
        let value = tech.map_or(serde_json::Value::Null, serde_json::Value::from);
        widgets::persist_filter(&self.core, TECH_KEY, value, cx);
        self.rebuild_grid();
        cx.notify();
    }

    fn tile_focus(&mut self, id: &str, cx: &mut Context<Self>) -> FocusHandle {
        self.tile_focus
            .entry(id.to_string())
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }

    fn filters(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let faction_buttons = std::iter::once(("".to_string(), t("changelog.units.all")))
            .chain(
                UNIT_FACTIONS
                    .iter()
                    .map(|name| (name.to_string(), name.to_string())),
            )
            .enumerate()
            .map(|(index, (value, label))| {
                let active = self.faction == value;
                let color = (!value.is_empty())
                    .then(|| colors.color(&format!("faction-{}", value.to_lowercase())));
                crate::controls::button(("unit-faction", index))
                    .ghost()
                    .small()
                    .selected(active)
                    .label(label)
                    .when_some(color.filter(|_| !active), |button, color| {
                        button.text_color(color)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let next = if this.faction == value || value.is_empty() {
                            String::new()
                        } else {
                            value.clone()
                        };
                        this.set_faction(&next, cx)
                    }))
            });
        let tech_buttons = std::iter::once(None)
            .chain((1..=4).map(Some))
            .enumerate()
            .map(|(index, level): (usize, Option<u8>)| {
                let active = self.tech == level;
                let label = match level {
                    None => t("changelog.units.all"),
                    Some(level) => tier_short(Some(level)),
                };
                crate::controls::button(("unit-tech", index))
                    .ghost()
                    .small()
                    .selected(active)
                    .label(label)
                    .when_some(level, |button, level| {
                        button.tooltip(tier_title(Some(level)))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let next = if this.tech == level { None } else { level };
                        this.set_tech(next, cx)
                    }))
            });
        div()
            .flex()
            .flex_col()
            .gap(colors.space(1))
            .child(
                div()
                    .id("unit-faction-filter")
                    .role(Role::Group)
                    .aria_label(crate::i18n::label("changelog.units.faction"))
                    .flex()
                    .flex_wrap()
                    .gap(px(2.))
                    .children(faction_buttons),
            )
            .child(
                div()
                    .id("unit-tech-filter")
                    .role(Role::Group)
                    .aria_label(crate::i18n::label("changelog.units.tech"))
                    .flex()
                    .flex_wrap()
                    .gap(px(2.))
                    .children(tech_buttons),
            )
    }

    fn render_grid_row(
        &mut self,
        ix: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = tokens(cx).clone();
        let Some(row) = self.grid.get(ix).cloned() else {
            return div().into_any_element();
        };
        match row {
            GridRow::Faction(faction) => {
                let color = colors.color(&format!("faction-{}", faction.to_lowercase()));
                div()
                    .id(("unit-grid-faction", ix))
                    .role(Role::Heading)
                    .aria_level(3)
                    .aria_label(faction.clone())
                    .pt(px(if ix == 0 { 0. } else { 12. }))
                    .pb(colors.space(1))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color)
                    .child(faction)
                    .into_any_element()
            }
            GridRow::Kind(key) => div()
                .pt(colors.space(1))
                .text_size(px(11.))
                .text_color(colors.muted)
                .child(t(key))
                .into_any_element(),
            GridRow::Tier { tech, units } => {
                let unit_colors = self.unit_colors(&colors);
                let full = self.selected.len() >= MAX_SELECTED;
                let tab_target = self
                    .selected
                    .iter()
                    .find(|id| self.order.contains(id))
                    .cloned()
                    .or_else(|| self.order.first().cloned());
                let tiles: Vec<AnyElement> = units
                    .iter()
                    .map(|unit| {
                        let color = unit_colors.get(&unit.id).copied();
                        let focus = self
                            .tile_focus(&unit.id, cx)
                            .tab_stop(tab_target.as_deref() == Some(unit.id.as_str()));
                        unit_tile(unit, color, color.is_none() && full, &focus, &colors, cx)
                    })
                    .collect();
                div()
                    .flex()
                    .items_start()
                    .gap(colors.space(2))
                    .py(px(2.))
                    .child(
                        div()
                            .id(("unit-grid-tier", ix))
                            .w(px(30.))
                            .pt(px(14.))
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(colors.muted)
                            .tooltip({
                                let title = tier_title(tech);
                                move |window, cx| Tooltip::new(title.clone()).build(window, cx)
                            })
                            .child(tier_short(tech)),
                    )
                    .child(div().flex().flex_wrap().gap(px(4.)).children(tiles))
                    .into_any_element()
            }
        }
    }

    fn tile_key_down(
        &mut self,
        id: &str,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let Some(position) = self.order.iter().position(|known| known == id) else {
            return;
        };
        let last = self.order.len().saturating_sub(1);
        let next = match event.keystroke.key.as_str() {
            "left" | "up" => position.saturating_sub(1),
            "right" | "down" => (position + 1).min(last),
            "home" => 0,
            "end" => last,
            "enter" | "space" => {
                self.toggle_unit(id, cx);
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        let next_id = self.order[next].clone();
        if let Some(row) = self.grid.iter().position(|row| {
            matches!(row, GridRow::Tier { units, .. } if units.iter().any(|unit| unit.id == next_id))
        }) {
            self.grid_list.scroll_to_reveal_item(row);
        }
        self.tile_focus(&next_id, cx).focus(window, cx);
    }

    fn picker(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        let loading = self.list_status == UnitListStatus::Loading && self.units.is_empty();
        let no_match = self.list_status == UnitListStatus::Ready && self.grid.is_empty();
        widgets::panel(&colors)
            .p(colors.space(2))
            .gap(colors.space(2))
            .child(widgets::search_field(
                &self.search,
                "changelog.units.searchAria",
                &colors,
            ))
            .child(self.filters(cx))
            .when(loading, |side| {
                side.child(widgets::muted_line(t("changelog.units.listLoading"), cx))
            })
            .when(no_match, |side| {
                side.child(widgets::muted_line(t("changelog.units.noMatch"), cx))
            })
            .child(
                div()
                    .id("unit-grid")
                    .role(Role::Group)
                    .aria_label(crate::i18n::label("changelog.units.list"))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(
                        crate::scrollbars::variable(
                            self.grid_list.clone(),
                            list(self.grid_list.clone(), cx.processor(Self::render_grid_row))
                                .flex_1()
                                .min_h_0()
                                .w_full(),
                        )
                        .with_gutter(),
                    ),
            )
            .into_any_element()
    }

    fn detail(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        if self.selected.is_empty() {
            return widgets::empty_state(
                "units",
                t("changelog.units.pickTitle"),
                Some(widgets::muted_line(t("changelog.units.pick"), cx).into_any_element()),
                None,
                &colors,
            );
        }
        let unit_colors = self.unit_colors(&colors);
        let ready: Vec<UnitHistory> = self.ready().into_iter().cloned().collect();
        let single = self.selected.len() == 1;
        let loading_any = self.selected.iter().any(|id| {
            matches!(
                self.histories.get(id),
                Some(UnitHistoryStatus::Loading { .. })
            )
        });
        let mut body = div()
            .flex()
            .flex_col()
            .gap(colors.space(4))
            .p(colors.space(4));
        body = if single && self.unit(&self.selected[0]).is_some() {
            let unit = self.unit(&self.selected[0]).cloned().unwrap();
            body.child(self.hero(&unit, ready.first(), cx))
        } else {
            body.child(self.compare_head(&unit_colors, cx))
        };
        for (index, id) in self.selected.clone().into_iter().enumerate() {
            let name = self
                .unit(&id)
                .map_or(id.clone(), |unit| unit_title(unit).to_string());
            match self.histories.get(&id) {
                Some(UnitHistoryStatus::Loading { fetched, total }) => {
                    let text = t_args(
                        "changelog.units.loading",
                        &[
                            ("name", &name),
                            ("fetched", &fetched.to_string()),
                            ("total", &total.to_string()),
                        ],
                    );
                    let value = *fetched as f32 / (*total).max(1) as f32 * 100.;
                    body = body.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(colors.space(1))
                            .child(div().child(text.clone()))
                            .child(
                                Progress::new(("unit-progress", index))
                                    .value(value)
                                    .accessibility_label(text),
                            ),
                    );
                }
                Some(UnitHistoryStatus::Failed { reason }) => {
                    let ids = self.selected.clone();
                    let core = self.core.clone();
                    body = body.child(widgets::notice(
                        &format!("unit-failed-{index}"),
                        Tone::Error,
                        format!("{name}: {}", super::text::plain_error(reason)),
                        Some(reason.clone()),
                        Some(
                            widgets::action_button(("unit-retry", index), t("changelog.retry"))
                                .on_click(move |_, _, cx| {
                                    core.read(cx).dispatch(UnitHistoryCommand::SetSelection {
                                        ids: ids.clone(),
                                    })
                                }),
                        ),
                        &colors,
                    ));
                }
                _ => {}
            }
        }
        if loading_any {
            body = body.child(widgets::muted_line(t("changelog.units.loadingHint"), cx));
        }
        if !single && !ready.is_empty() {
            body = body.child(compare_table(&ready, &unit_colors, &colors));
        }
        if !ready.is_empty() {
            body = body.child(self.value_chart(&ready, &unit_colors, cx));
            body = body.child(self.change_list(&ready, cx));
        }
        div()
            .id("unit-detail-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .child(body)
            .into_any_element()
    }

    fn hero(
        &self,
        unit: &UnitSummary,
        history: Option<&UnitHistory>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = tokens(cx).clone();
        let name = unit_title(unit).to_string();
        let facts = history
            .map(|history| headline_facts(history, 8))
            .unwrap_or_default();
        let (shown, columns) = facts_layout(facts.len());
        let newest = history.and_then(|history| {
            history
                .changes
                .iter()
                .max_by_key(|row| release_order(&row.release))
                .map(|row| row.release.clone())
        });
        let first_release = history.and_then(|history| {
            history
                .releases
                .iter()
                .find(|release| {
                    !matches!(
                        release.source,
                        UnitSource::Absent | UnitSource::Unavailable { .. }
                    )
                })
                .map(|release| release.release.clone())
        });
        let verdicts: Vec<Option<ReleaseVerdict>> = history
            .map(|history| {
                history
                    .changes
                    .iter()
                    .map(|row| release_verdict(&row.changes))
                    .collect()
            })
            .unwrap_or_default();
        let buffs = verdicts
            .iter()
            .filter(|v| **v == Some(ReleaseVerdict::Buff))
            .count();
        let nerfs = verdicts
            .iter()
            .filter(|v| **v == Some(ReleaseVerdict::Nerf))
            .count();
        let selected = self.selected.clone();
        let remove_id = unit.id.clone();
        let core = self.core.clone();
        let faction_color = unit
            .faction
            .as_deref()
            .map(|faction| colors.color(&format!("faction-{}", faction.to_lowercase())))
            .unwrap_or(colors.border);
        div()
            .id("unit-hero")
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .p(colors.space(4))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .border_t_2()
            .border_color(faction_color)
            .rounded(colors.radius("lg"))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap(colors.space(4))
                    .child(unit_picture(unit, 64., &colors))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(180.))
                            .gap(colors.space(1))
                            .child(
                                div()
                                    .id("unit-hero-name")
                                    .role(Role::Heading)
                                    .aria_level(2)
                                    .aria_label(name.clone())
                                    .text_size(px(22.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name.clone()),
                            )
                            .when_some(
                                unit.name.as_ref().and(unit.description.clone()),
                                |text, description| {
                                    text.child(
                                        div()
                                            .text_size(px(14.))
                                            .text_color(colors.muted)
                                            .child(description),
                                    )
                                },
                            )
                            .child(unit_meta(unit, &colors)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap(colors.space(1))
                            .when_some(history, |side, history| {
                                side.child(
                                    div()
                                        .flex()
                                        .items_baseline()
                                        .gap(colors.space(2))
                                        .child(
                                            div()
                                                .text_size(px(20.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(history.changes.len().to_string()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(colors.muted)
                                                .child(t_count(
                                                    "changelog.units.changedIn",
                                                    history.changes.len() as i64,
                                                )),
                                        ),
                                )
                            })
                            .when(buffs + nerfs > 0, |side| {
                                side.child(
                                    div()
                                        .flex()
                                        .gap(colors.space(2))
                                        .when(buffs > 0, |row| {
                                            row.child(verdict_mark(
                                                ReleaseVerdict::Buff,
                                                Some(buffs),
                                                &colors,
                                            ))
                                        })
                                        .when(nerfs > 0, |row| {
                                            row.child(verdict_mark(
                                                ReleaseVerdict::Nerf,
                                                Some(nerfs),
                                                &colors,
                                            ))
                                        }),
                                )
                            })
                            .when_some(newest, |side, release| {
                                let core = core.clone();
                                side.child(
                                    crate::controls::button("unit-last-changed")
                                        .link()
                                        .small()
                                        .label(t_args(
                                            "changelog.units.lastChanged",
                                            &[("release", &release)],
                                        ))
                                        .on_click(move |_, _, cx| {
                                            Self::open_release(&core, &release, cx)
                                        }),
                                )
                            }),
                    )
                    .child(
                        crate::controls::button("unit-hero-remove")
                            .ghost()
                            .small()
                            .icon(icon("close"))
                            .tooltip(t_args("changelog.units.remove", &[("name", &name)]))
                            .accessibility_label(t_args(
                                "changelog.units.remove",
                                &[("name", &name)],
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let ids = selected
                                    .iter()
                                    .filter(|id| **id != remove_id)
                                    .cloned()
                                    .collect();
                                this.set_selection(ids, cx)
                            })),
                    ),
            )
            .when(shown > 0, |hero| {
                let caption = t_args(
                    "changelog.units.current",
                    &[("release", first_release.as_deref().unwrap_or(""))],
                );
                let history = history.expect("facts come from a history");
                hero.child(
                    div()
                        .id("unit-facts")
                        .role(Role::List)
                        .aria_label(caption.clone())
                        .grid()
                        .grid_cols(columns as u16)
                        .gap(colors.space(2))
                        .children(facts.iter().take(shown).enumerate().map(|(index, fact)| {
                            let label = value_label(&fact.key, history);
                            let value = format_value(&fact.key, Some(fact.now));
                            div()
                                .id(("unit-fact", index))
                                .role(Role::ListItem)
                                .aria_label(format!("{label}: {value}"))
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .p(colors.space(2))
                                .bg(colors.surface_raised)
                                .rounded(colors.radius("md"))
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(colors.muted)
                                        .truncate()
                                        .child(label),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(colors.space(2))
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(value)
                                        .children(delta(
                                            &fact.key,
                                            Some(fact.first),
                                            Some(fact.now),
                                            &colors,
                                        )),
                                )
                        })),
                )
                .when(first_release.is_some(), |hero| {
                    hero.child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(caption),
                    )
                })
            })
            .into_any_element()
    }

    fn compare_head(
        &self,
        unit_colors: &HashMap<String, Hsla>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = tokens(cx).clone();
        let full = self.selected.len() >= MAX_SELECTED;
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(
                div()
                    .id("unit-cards")
                    .role(Role::List)
                    .aria_label(crate::i18n::label("changelog.units.selected"))
                    .flex()
                    .flex_wrap()
                    .gap(colors.space(2))
                    .children(self.selected.iter().enumerate().map(|(index, id)| {
                        let unit = self.unit(id);
                        let name = unit.map_or(id.clone(), |unit| unit_title(unit).to_string());
                        let remove = id.clone();
                        let ids = self.selected.clone();
                        div()
                            .id(("unit-card", index))
                            .role(Role::ListItem)
                            .aria_label(name.clone())
                            .flex()
                            .items_center()
                            .gap(colors.space(2))
                            .min_w(px(220.))
                            .flex_1()
                            .p(colors.space(2))
                            .bg(colors.surface)
                            .border_1()
                            .border_color(colors.border)
                            .border_t_2()
                            .border_color(unit_colors.get(id).copied().unwrap_or(colors.border))
                            .rounded(colors.radius("md"))
                            .children(unit.map(|unit| unit_picture(unit, 36., &colors)))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .truncate()
                                            .child(name.clone()),
                                    )
                                    .children(unit.map(|unit| unit_meta(unit, &colors))),
                            )
                            .child(
                                crate::controls::button(("unit-card-remove", index))
                                    .ghost()
                                    .small()
                                    .icon(icon("close"))
                                    .tooltip(t_args("changelog.units.remove", &[("name", &name)]))
                                    .accessibility_label(t_args(
                                        "changelog.units.remove",
                                        &[("name", &name)],
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let next = ids
                                            .iter()
                                            .filter(|other| **other != remove)
                                            .cloned()
                                            .collect();
                                        this.set_selection(next, cx)
                                    })),
                            )
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(colors.space(3))
                    .child(
                        crate::controls::button("unit-clear")
                            .small()
                            .label(crate::i18n::label("changelog.units.clear"))
                            .on_click(
                                cx.listener(|this, _, _, cx| this.set_selection(Vec::new(), cx)),
                            ),
                    )
                    .when(full, |row| {
                        row.child(widgets::muted_line(
                            t_args(
                                "changelog.units.full",
                                &[("count", &MAX_SELECTED.to_string())],
                            ),
                            cx,
                        ))
                    }),
            )
            .into_any_element()
    }

    fn toggle_value(&mut self, id: &str, limit: usize) {
        if let Some(position) = self.ticked.iter().position(|value| value.id == id) {
            self.ticked.remove(position);
            return;
        }
        if self.ticked.len() >= limit {
            return;
        }
        // A value keeps its colour while ticked; colours go lowest free first.
        let color = (1..=CHART_COLORS)
            .find(|candidate| !self.ticked.iter().any(|value| value.color == *candidate))
            .unwrap_or(1);
        self.ticked.push(Ticked {
            id: id.to_string(),
            color,
        });
    }

    fn value_chart(
        &mut self,
        histories: &[UnitHistory],
        unit_colors: &HashMap<String, Hsla>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = tokens(cx).clone();
        let first = &histories[0];
        let single = histories.len() == 1;
        let keys = if single {
            let changed = changed_keys(first);
            if changed.is_empty() {
                drawable_keys(first)
            } else {
                changed
            }
        } else {
            drawable_keys(first)
        };
        let limit = if single { CHART_COLORS } else { DASHES.len() };
        let release_ids = release_ids(first);
        let relative = self.ticked.len() > 1;
        let key_of = |id: &str| keys.iter().find(|key| value_key_id(key) == id).cloned();
        let line = |history: &UnitHistory,
                    key: &UnitValueKey|
         -> (Vec<Option<f64>>, Option<Vec<String>>) {
            let raw = aligned_values(history, key, &release_ids);
            if !relative {
                return (raw, None);
            }
            let indexed = indexed_values(&raw);
            let describe = raw
                .iter()
                .zip(&indexed)
                .map(|(value, share)| {
                    format!(
                        "{} ({})",
                        format_value(key, *value),
                        format_percent_change(*share)
                    )
                })
                .collect();
            (indexed, Some(describe))
        };
        let mut series: Vec<ChartSeries> = Vec::new();
        for (value_index, ticked) in self.ticked.iter().enumerate() {
            let Some(key) = key_of(&ticked.id) else {
                continue;
            };
            if single {
                let (values, describe) = line(first, &key);
                series.push(ChartSeries {
                    label: value_label(&key, first),
                    values,
                    color: colors.color(&format!("chart-{}", ticked.color)),
                    dash: &[],
                    describe,
                });
            } else {
                for history in histories {
                    let Some(own) = comparable_key(history, &key) else {
                        continue;
                    };
                    let (values, describe) = line(history, &own);
                    series.push(ChartSeries {
                        label: format!(
                            "{}: {}",
                            unit_title(&history.unit),
                            value_label(&own, history)
                        ),
                        values,
                        color: unit_colors
                            .get(&history.unit.id)
                            .copied()
                            .unwrap_or(colors.muted),
                        dash: DASHES[value_index.min(DASHES.len() - 1)],
                        describe,
                    });
                }
            }
        }
        let shown_key = (!relative)
            .then(|| self.ticked.first().and_then(|ticked| key_of(&ticked.id)))
            .flatten();
        let lacking: Vec<String> = if single {
            Vec::new()
        } else {
            histories
                .iter()
                .filter(|history| {
                    self.ticked.iter().any(|ticked| {
                        key_of(&ticked.id)
                            .is_some_and(|key| comparable_key(history, &key).is_none())
                    })
                })
                .map(|history| unit_title(&history.unit).to_string())
                .collect()
        };
        let format: Rc<dyn Fn(f64) -> String> = if relative {
            Rc::new(|value: f64| format!("{}%", format_number(value.round())))
        } else {
            let shown = shown_key.clone();
            Rc::new(move |value: f64| match &shown {
                Some(key) => format_value(key, Some(value)),
                None => format_number(value),
            })
        };
        let releases: Vec<(String, String)> = first
            .releases
            .iter()
            .map(|release| (release.release.clone(), release.date.clone()))
            .collect();
        let data = Rc::new(ChartData {
            releases,
            series,
            format,
            floor: if relative { None } else { Some(0.) },
            baseline: relative.then_some(100.),
        });
        let subtitle = if self.ticked.is_empty() {
            None
        } else if relative {
            Some(t("changelog.units.chart.relative"))
        } else {
            shown_key.as_ref().map(|key| value_label(key, first))
        };
        let plot = self.plot(data, cx);
        let groups = value_groups(&keys, first);
        let ticked = self.ticked.clone();
        div()
            .id("unit-chart-card")
            .role(Role::Group)
            .aria_label(crate::i18n::label("changelog.units.chart.title"))
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .p(colors.space(4))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("lg"))
            .child(card_title(
                "unit-chart-title",
                t("changelog.units.chart.title"),
                &colors,
            ))
            .children(subtitle.map(|text| widgets::muted_line(text, cx)))
            .when(!lacking.is_empty(), |card| {
                card.child(widgets::muted_line(
                    t_args(
                        "changelog.units.lacksValue",
                        &[("names", &lacking.join(", "))],
                    ),
                    cx,
                ))
            })
            .child(if self.ticked.is_empty() {
                widgets::muted_line(t("changelog.units.chart.tickValue"), cx).into_any_element()
            } else {
                plot
            })
            .child(
                div()
                    .id("unit-chart-values")
                    .role(Role::Group)
                    .aria_label(crate::i18n::label("changelog.units.chart.values"))
                    .flex()
                    .flex_col()
                    .gap(colors.space(2))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.muted)
                            .child(crate::i18n::label("changelog.units.chart.values")),
                    )
                    .child(
                        div().flex().flex_wrap().gap(colors.space(4)).children(
                            groups.into_iter().enumerate().map(
                                |(group_index, (title, group_keys))| {
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(colors.space(1))
                                        .min_w(px(180.))
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(colors.muted)
                                                .child(title),
                                        )
                                        .children(group_keys.into_iter().enumerate().map(
                                            |(key_index, key)| {
                                                let id = value_key_id(&key);
                                                let position =
                                                    ticked.iter().position(|value| value.id == id);
                                                let shown =
                                                    position.map(|position| &ticked[position]);
                                                let sample = match (shown, single) {
                                                    (Some(value), true) => Some((
                                                        colors.color(&format!(
                                                            "chart-{}",
                                                            value.color
                                                        )),
                                                        DASHES[0],
                                                    )),
                                                    (Some(_), false) => Some((
                                                        colors.text,
                                                        DASHES[position
                                                            .unwrap_or(0)
                                                            .min(DASHES.len() - 1)],
                                                    )),
                                                    (None, _) => None,
                                                };
                                                let disabled =
                                                    shown.is_none() && ticked.len() >= limit;
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(colors.space(2))
                                                    .child(
                                                        Checkbox::new(SharedString::from(format!(
                                                            "unit-value-{group_index}-{key_index}"
                                                        )))
                                                        .text_label(cx, stat_label(&key))
                                                        .checked(shown.is_some())
                                                        .disabled(disabled)
                                                        .on_click(cx.listener(
                                                            move |this, _: &bool, _, cx| {
                                                                this.toggle_value(&id, limit);
                                                                cx.notify();
                                                            },
                                                        )),
                                                    )
                                                    .children(sample.map(|(color, dash)| {
                                                        chart::line_sample(color, dash)
                                                    }))
                                            },
                                        ))
                                },
                            ),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn plot(&mut self, data: Rc<ChartData>, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        if data.releases.is_empty()
            || chart::value_extent(&data.series, data.floor, data.baseline).is_none()
        {
            return widgets::muted_line(t("changelog.units.chart.empty"), cx).into_any_element();
        }
        let count = data.releases.len();
        let geometry = self.geometry.clone();
        let tooltip = self.hover.and_then(|index| {
            let (release, date) = data.releases.get(index)?.clone();
            let (x, width) = geometry.column_x(index, count)?;
            let step = (width - chart::LEFT - 16.) / count as f32;
            let on_left = x > width / 2.;
            let rows: Vec<(String, Hsla, &'static [f32], String)> = data
                .series
                .iter()
                .map(|series| {
                    let value = series.values.get(index).copied().flatten();
                    let text = series
                        .describe
                        .as_ref()
                        .and_then(|describe| describe.get(index).cloned())
                        .unwrap_or_else(|| match value {
                            Some(value) => (data.format)(value),
                            None => t("common.notAvailable"),
                        });
                    (series.label.clone(), series.color, series.dash, text)
                })
                .collect();
            Some(
                div()
                    .absolute()
                    .top(px(8.))
                    .when(on_left, |tip| tip.right(px(width - x + 8.)))
                    .when(!on_left, |tip| tip.left(px(x + step + 8.)))
                    .max_w(px(320.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .p(colors.space(2))
                    .bg(colors.surface_raised)
                    .border_1()
                    .border_color(colors.border_strong)
                    .rounded(colors.radius("md"))
                    .text_size(px(12.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(release))
                    .when(!iso_day(&date).is_empty(), |tip| {
                        tip.child(
                            div()
                                .text_color(colors.muted)
                                .child(crate::datetime::short_date_of(iso_day(&date), "")),
                        )
                    })
                    .children(rows.into_iter().map(|(label, color, dash, text)| {
                        div()
                            .flex()
                            .items_center()
                            .gap(colors.space(2))
                            .child(chart::line_sample(color, dash))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(colors.muted)
                                    .child(label),
                            )
                            .child(div().child(text))
                    }))
                    .child(
                        div()
                            .text_color(colors.muted)
                            .child(crate::i18n::label("changelog.units.chart.openNote")),
                    ),
            )
        });
        let label = data
            .series
            .iter()
            .map(|series| series.label.clone())
            .collect::<Vec<_>>()
            .join(", ");
        let chart_colors = ChartColors {
            grid: colors.border,
            axis: colors.border_strong,
            label: colors.muted,
            baseline: colors.subtle,
            hover: colors.surface_hover,
        };
        let move_geometry = geometry.clone();
        let click_geometry = geometry.clone();
        let click_data = data.clone();
        let core = self.core.clone();
        div()
            .id("unit-chart")
            .role(Role::Image)
            .aria_label(label)
            .relative()
            .w_full()
            .h(px(chart::HEIGHT))
            .cursor_pointer()
            .child(chart::chart_canvas(
                data,
                self.hover,
                geometry,
                chart_colors,
            ))
            .children(tooltip)
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                let index = move_geometry.index_at(event.position, count);
                if index != this.hover {
                    this.hover = index;
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !hovered && this.hover.is_some() {
                    this.hover = None;
                    cx.notify();
                }
            }))
            .on_click(move |event, _, cx| {
                if let Some(index) = click_geometry.index_at(event.position(), count) {
                    if let Some((release, _)) = click_data.releases.get(index) {
                        Self::open_release(&core, release, cx);
                    }
                }
            })
            .into_any_element()
    }

    fn change_list(&self, histories: &[UnitHistory], cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        struct Release<'a> {
            release: String,
            date: String,
            entries: Vec<(&'a UnitHistory, &'a [UnitChange])>,
        }
        let mut rows: Vec<Release> = Vec::new();
        for history in histories {
            for row in &history.changes {
                match rows.iter_mut().find(|known| known.release == row.release) {
                    Some(known) => known.entries.push((history, &row.changes)),
                    None => rows.push(Release {
                        release: row.release.clone(),
                        date: row.date.clone(),
                        entries: vec![(history, &row.changes)],
                    }),
                }
            }
        }
        rows.sort_by_key(|row| std::cmp::Reverse(release_order(&row.release)));
        let verdicts: Vec<Option<ReleaseVerdict>> = rows
            .iter()
            .map(|row| release_verdict(row.entries.iter().flat_map(|(_, changes)| changes.iter())))
            .collect();
        let several = histories.len() > 1;
        let core = self.core.clone();
        let mut card = div()
            .id("unit-changes")
            .role(Role::Group)
            .aria_label(crate::i18n::label("changelog.units.changes"))
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .p(colors.space(4))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("lg"))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(colors.space(3))
                    .child(card_title(
                        "unit-changes-title",
                        t("changelog.units.changes"),
                        &colors,
                    ))
                    .when(!rows.is_empty(), |head| {
                        head.child(
                            div()
                                .text_size(px(12.))
                                .text_color(colors.muted)
                                .child(rows.len().to_string()),
                        )
                    })
                    .when(verdicts.iter().any(Option::is_some), |head| {
                        head.child(
                            div()
                                .flex()
                                .gap(colors.space(3))
                                .child(verdict_mark(ReleaseVerdict::Buff, None, &colors))
                                .child(verdict_mark(ReleaseVerdict::Nerf, None, &colors))
                                .child(verdict_mark(ReleaseVerdict::Mixed, None, &colors)),
                        )
                    }),
            );
        if rows.is_empty() {
            card = card.child(widgets::muted_line(t("changelog.units.noChanges"), cx));
        }
        for (index, (row, verdict)) in rows.iter().zip(&verdicts).enumerate() {
            let release = row.release.clone();
            let core = core.clone();
            let node = verdict.map_or(colors.border_strong, |verdict| {
                verdict_color(verdict, &colors)
            });
            card = card.child(
                div()
                    .id(("unit-change-row", index))
                    .flex()
                    .gap(colors.space(3))
                    .pt(colors.space(2))
                    .border_t_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .id(("unit-change-node", index))
                            .when_some(*verdict, |node, verdict| {
                                node.role(Role::Image)
                                    .aria_label(t(release_verdict_key(verdict)))
                            })
                            .mt(px(6.))
                            .size(px(10.))
                            .flex_none()
                            .rounded(colors.radius("pill"))
                            .bg(node),
                    )
                    .child(
                        div()
                            .w(px(96.))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .child(
                                crate::controls::button(("unit-change-release", index))
                                    .link()
                                    .small()
                                    .label(release.clone())
                                    .on_click(move |_, _, cx| {
                                        Self::open_release(&core, &release, cx)
                                    }),
                            )
                            .when(!iso_day(&row.date).is_empty(), |cell| {
                                cell.child(
                                    div().text_size(px(11.)).text_color(colors.muted).child(
                                        crate::datetime::short_date_of(iso_day(&row.date), ""),
                                    ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(colors.space(2))
                            .children(row.entries.iter().map(|(history, changes)| {
                                let base_game = history.releases.iter().any(|release| {
                                    release.release == row.release
                                        && release.source == UnitSource::BaseGame
                                });
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .when(several, |unit| {
                                        unit.child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(colors.space(2))
                                                .child(unit_picture(&history.unit, 24., &colors))
                                                .child(
                                                    div().font_weight(FontWeight::MEDIUM).child(
                                                        unit_title(&history.unit).to_string(),
                                                    ),
                                                ),
                                        )
                                    })
                                    .when(base_game, |unit| {
                                        unit.child(widgets::badge(
                                            t("changelog.units.baseGame"),
                                            widgets::BadgeTone::Neutral,
                                            &colors,
                                        ))
                                    })
                                    .children(
                                        changes
                                            .iter()
                                            .map(|change| change_line(change, history, &colors)),
                                    )
                            })),
                    ),
            );
        }
        for history in histories {
            let unavailable: Vec<&str> = history
                .releases
                .iter()
                .filter(|release| matches!(release.source, UnitSource::Unavailable { .. }))
                .map(|release| release.release.as_str())
                .collect();
            if unavailable.is_empty() {
                continue;
            }
            let reason = history
                .releases
                .iter()
                .find_map(|release| match &release.source {
                    UnitSource::Unavailable { reason } => Some(reason.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            let text = t_args(
                "changelog.units.unavailable",
                &[
                    ("count", &unavailable.len().to_string()),
                    ("releases", &unavailable.join(", ")),
                ],
            );
            let text = if several {
                format!("{}: {text}", unit_title(&history.unit))
            } else {
                text
            };
            card = card.child(
                div()
                    .id(SharedString::from(format!(
                        "unit-unavailable-{}",
                        history.unit.id
                    )))
                    .role(Role::Label)
                    .aria_label(text.clone())
                    .aria_description(reason)
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(text),
            );
        }
        card.into_any_element()
    }
}

/// A faction colour, then lighter and darker shades of it for further units.
fn shade(base: Hsla, place: usize, colors: &Tokens) -> Hsla {
    match place % 6 {
        0 => base,
        1 => mix(base, colors.text, 0.38),
        2 => mix(base, colors.bg, 0.38),
        3 => mix(base, colors.text, 0.65),
        4 => mix(base, colors.bg, 0.60),
        _ => mix(base, colors.text, 0.18),
    }
}

/// `amount` of `other` mixed into `base`, in sRGB like CSS `color-mix`.
fn mix(base: Hsla, other: Hsla, amount: f32) -> Hsla {
    let a = Rgba::from(base);
    let b = Rgba::from(other);
    let channel = |x: f32, y: f32| x + (y - x) * amount;
    Hsla::from(Rgba {
        r: channel(a.r, b.r),
        g: channel(a.g, b.g),
        b: channel(a.b, b.b),
        a: channel(a.a, b.a),
    })
}

fn verdict_color(verdict: ReleaseVerdict, colors: &Tokens) -> Hsla {
    match verdict {
        ReleaseVerdict::Buff => colors.color("ok-text"),
        ReleaseVerdict::Nerf => colors.color("error-text"),
        ReleaseVerdict::Mixed => colors.warn,
    }
}

/// A buff, a nerf or both, as a square in its colour and a word.
fn verdict_mark(
    verdict: ReleaseVerdict,
    count: Option<usize>,
    colors: &Tokens,
) -> impl IntoElement {
    // A count reads "3 buffs"; without one the mark is a legend entry.
    let text = match (count, verdict) {
        (Some(count), ReleaseVerdict::Buff) => t_count("changelog.units.buffCount", count as i64),
        (Some(count), ReleaseVerdict::Nerf) => t_count("changelog.units.nerfCount", count as i64),
        _ => t(release_verdict_key(verdict)),
    };
    div()
        .flex()
        .items_center()
        .gap(colors.space(1))
        .text_size(px(12.))
        .text_color(colors.muted)
        .child(
            div()
                .size(px(8.))
                .rounded(px(2.))
                .bg(verdict_color(verdict, colors)),
        )
        .child(text)
}

fn card_title(id: &'static str, text: String, colors: &Tokens) -> impl IntoElement {
    div()
        .id(id)
        .role(Role::Heading)
        .aria_level(2)
        .aria_label(text.clone())
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.text)
        .child(text)
}

/// The unit's build icon in its faction's tile.
fn unit_picture(unit: &UnitSummary, size: f32, colors: &Tokens) -> AnyElement {
    let faction = unit.faction.as_deref().unwrap_or("").to_lowercase();
    let tile = if faction.is_empty() {
        colors.surface_raised
    } else {
        colors.color(&format!("unitdb-{faction}-tile"))
    };
    let fallback = colors.surface_raised;
    div()
        .size(px(size))
        .flex_none()
        .rounded(colors.radius("sm"))
        .overflow_hidden()
        .bg(tile)
        .children(openable_link(&unit.icon_url).map(|url| {
            crate::http::pictures::img(SharedString::from(url))
                .size(px(size))
                .with_fallback(move || div().size(px(size)).bg(fallback).into_any_element())
        }))
        .into_any_element()
}

/// "UEF · Tech 1 · Land", and the blueprint id.
fn unit_meta(unit: &UnitSummary, colors: &Tokens) -> impl IntoElement {
    let parts: Vec<String> = [
        unit.faction.clone(),
        Some(tier_title(unit.tech)),
        Some(t(kind_key(unit.kind))),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect();
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(colors.space(2))
        .text_size(px(12.))
        .text_color(colors.muted)
        .child(parts.join(" \u{b7} "))
        .child(
            div()
                .px(px(4.))
                .rounded(colors.radius("sm"))
                .bg(colors.surface_raised)
                .child(unit.id.clone()),
        )
}

/// How far a value moved, as a tag in green for a buff and red for a nerf.
fn delta(
    key: &UnitValueKey,
    before: Option<f64>,
    after: Option<f64>,
    colors: &Tokens,
) -> Option<AnyElement> {
    let change = change_percent(before, after)?;
    let color = match value_verdict(key, before, after) {
        Some(Verdict::Buff) => colors.color("ok-text"),
        Some(Verdict::Nerf) => colors.color("error-text"),
        None => colors.muted,
    };
    Some(
        div()
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(color)
            .child(change)
            .into_any_element(),
    )
}

/// The picked units' main values in the newest release, side by side.
fn compare_table(
    histories: &[UnitHistory],
    unit_colors: &HashMap<String, Hsla>,
    colors: &Tokens,
) -> AnyElement {
    let first = &histories[0];
    let keys = headline_keys(first, 10);
    let columns = histories.len() as u16 + 1;
    let header = std::iter::once(
        div()
            .text_size(px(12.))
            .text_color(colors.muted)
            .child(crate::i18n::label("changelog.units.value"))
            .into_any_element(),
    )
    .chain(histories.iter().map(|history| {
        div()
            .flex()
            .items_center()
            .gap(colors.space(1))
            .pt(px(4.))
            .border_t_2()
            .border_color(
                unit_colors
                    .get(&history.unit.id)
                    .copied()
                    .unwrap_or(colors.border),
            )
            .child(unit_picture(&history.unit, 22., colors))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .child(unit_title(&history.unit).to_string()),
            )
            .into_any_element()
    }));
    let cells = keys.iter().flat_map(|key| {
        // A weapon value by its stat alone: each column takes it from its
        // own weapon, and those are named differently.
        std::iter::once(
            div()
                .text_color(colors.muted)
                .child(stat_label(key))
                .into_any_element(),
        )
        .chain(histories.iter().map(move |history| {
            let own = comparable_key(history, key);
            let span = own
                .as_ref()
                .and_then(|own| value_span(&aligned_values(history, own, &release_ids(history))));
            match (own, span) {
                (Some(own), Some((first, now))) => div()
                    .flex()
                    .items_center()
                    .gap(colors.space(1))
                    .child(format_value(&own, Some(now)))
                    .children(delta(&own, Some(first), Some(now), colors))
                    .into_any_element(),
                _ => div()
                    .text_color(colors.muted)
                    .child(crate::i18n::label("common.notAvailable"))
                    .into_any_element(),
            }
        }))
    });
    let cells: Vec<AnyElement> = header.chain(cells).collect();
    div()
        .id("unit-compare")
        .role(Role::Table)
        .aria_label(crate::i18n::label("changelog.units.compare"))
        .flex()
        .flex_col()
        .gap(colors.space(3))
        .p(colors.space(4))
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
        .rounded(colors.radius("lg"))
        .child(card_title(
            "unit-compare-title",
            t("changelog.units.compare"),
            colors,
        ))
        .child(
            div()
                .grid()
                .grid_cols(columns)
                .gap_x(colors.space(3))
                .gap_y(colors.space(2))
                .text_size(px(13.))
                .children(cells),
        )
        .into_any_element()
}

/// One change of one release: old and new values with the move tag.
fn change_line(change: &UnitChange, history: &UnitHistory, colors: &Tokens) -> AnyElement {
    let ok = colors.color("ok-text");
    let error = colors.color("error-text");
    match change {
        UnitChange::Added => div()
            .text_color(ok)
            .child(crate::i18n::label("changelog.units.added"))
            .into_any_element(),
        UnitChange::Removed => div()
            .text_color(error)
            .line_through()
            .child(crate::i18n::label("changelog.units.removed"))
            .into_any_element(),
        UnitChange::Categories { added, removed } => div()
            .flex()
            .flex_wrap()
            .gap(colors.space(2))
            .child(
                div()
                    .text_color(colors.muted)
                    .child(crate::i18n::label("changelog.units.categories")),
            )
            .children(removed.iter().map(|category| {
                div()
                    .text_color(error)
                    .line_through()
                    .child(category.clone())
            }))
            .children(
                added
                    .iter()
                    .map(|category| div().text_color(ok).child(category.clone())),
            )
            .into_any_element(),
        UnitChange::Value { key, before, after } => div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(colors.space(2))
            .child(
                div()
                    .text_color(colors.muted)
                    .child(value_label(key, history)),
            )
            .when_some(*before, |line, before| {
                line.child(
                    div()
                        .text_color(colors.muted)
                        .line_through()
                        .child(format_value(key, Some(before))),
                )
            })
            .when(before.is_some() && after.is_some(), |line| {
                line.child(div().text_color(colors.subtle).child("\u{2192}"))
            })
            .when_some(*after, |line, after| {
                line.child(div().child(format_value(key, Some(after))))
            })
            .children(delta(key, *before, *after, colors))
            .into_any_element(),
    }
}

/// A unit in the grid: its build icon, outlined in its colour while picked.
fn unit_tile(
    unit: &UnitSummary,
    color: Option<Hsla>,
    disabled: bool,
    focus: &FocusHandle,
    colors: &Tokens,
    cx: &mut Context<UnitsPanel>,
) -> AnyElement {
    let title = unit_title(unit).to_string();
    let label = [
        Some(title.clone()),
        unit.name.as_ref().and(unit.description.clone()),
        Some(unit.id.clone()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" \u{b7} ");
    let faction = unit.faction.as_deref().unwrap_or("").to_lowercase();
    let edge = if faction.is_empty() {
        colors.border
    } else {
        colors.color(&format!("unitdb-{faction}-edge"))
    };
    let id = unit.id.clone();
    let key_id = unit.id.clone();
    div()
        .id(SharedString::from(format!("unit-tile-{}", unit.id)))
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_toggled(color.is_some().into())
        .track_focus(focus)
        .size(px(46.))
        .flex_none()
        .p(px(2.))
        .rounded(colors.radius("sm"))
        .border_2()
        .border_color(color.unwrap_or(edge.opacity(0.4)))
        .when(disabled, |tile| tile.opacity(0.4))
        .when(!disabled, |tile| {
            tile.cursor_pointer()
                .hover(|tile| tile.bg(colors.surface_hover))
        })
        .focus_visible(|tile| tile.border_color(colors.accent))
        .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
        .child(unit_picture(unit, 38., colors))
        .when(!disabled, |tile| {
            tile.on_click(cx.listener(move |this, _, _, cx| this.toggle_unit(&id, cx)))
        })
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
            this.tile_key_down(&key_id, event, window, cx)
        }))
        .into_any_element()
}

impl Render for UnitsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        if let UnitListStatus::Failed { reason } = &self.list_status {
            if self.units.is_empty() {
                let core = self.core.clone();
                return widgets::panel(&colors)
                    .flex_1()
                    .child(widgets::empty_state(
                        "units",
                        t("changelog.units.listFailed"),
                        Some(
                            widgets::failure_line("units-failed-reason", reason, &colors)
                                .into_any_element(),
                        ),
                        Some(
                            widgets::action_button("units-failed-retry", t("changelog.retry"))
                                .on_click(move |_, _, cx| {
                                    core.read(cx).dispatch(UnitHistoryCommand::LoadList)
                                }),
                        ),
                        &colors,
                    ))
                    .into_any_element();
            }
        }
        let stacked = widgets::is_stacked(window);
        let picker = self.picker(cx);
        let detail = self.detail(cx);
        let busy = self.selected.iter().any(|id| {
            matches!(
                self.histories.get(id),
                Some(UnitHistoryStatus::Loading { .. })
            )
        });
        div()
            .flex()
            .when(stacked, |layout| layout.flex_col())
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap(colors.space(3))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .when(stacked, |side| side.h(relative(0.4)).w_full())
                    .when(!stacked, |side| side.w(px(360.)).flex_none())
                    .child(picker),
            )
            .child(
                widgets::panel(&colors)
                    .id("unit-detail")
                    .role(Role::Article)
                    .aria_label(crate::i18n::label("changelog.section.units"))
                    .aria_description(if busy {
                        t("changelog.units.loadingHint")
                    } else {
                        String::new()
                    })
                    .flex_1()
                    .child(detail),
            )
            .into_any_element()
    }
}
