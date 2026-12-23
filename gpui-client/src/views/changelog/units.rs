//! The unit history, laid out like a unit database: every unit as its build
//! icon, by faction and then land, air, naval and structures, and the units
//! picked from it compared across the game releases. One unit gets a head of
//! its own with its main values; several get a card each and a table side by
//! side. Then a chart of the ticked values, and every release that changed
//! one of the units as a timeline; a release opens its patch notes. Ported
//! from `UnitHistoryView.tsx`.

use gpui_kit::component::scroll::ScrollableElement;
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::rc::Rc;
use std::sync::Arc;

use faf_domain::protocol::unit_history::{
    UnitChange, UnitHistory, UnitSource, UnitSummary, UnitValueKey,
};
use faf_domain::state::{
    ChangelogCommand, ChangelogSection, NavCommand, UnitHistoryCommand, UnitHistoryStatus,
    UnitListStatus, MAX_SELECTED,
};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable, Icon};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::chart::{self, ChartColors, ChartData, ChartGeometry, ChartSeries, DASHES};
use super::text::{format_number, iso_day, openable_link};
use super::units_model::*;
use super::verdict::{value_verdict, Verdict};
use super::widgets::{self, mix_srgb, Tone};
use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_args, t_count};
use crate::theme::{icon, tokens, Tokens};

const SEARCH_KEY: &str = "changelog.units.search";
const FACTION_KEY: &str = "changelog.units.faction";
const TECH_KEY: &str = "changelog.units.tech";
const PICKER_WIDTH: f32 = 360.;

/// Official faction emblem SVG bytes filled with `currentColor`, matching
/// `ui/src/shared/components/FactionIcon.tsx`.
fn faction_emblem_svg(faction: &str) -> Option<&'static [u8]> {
    const UEF: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 1.5 45 55" fill="currentColor"><path d="M9 34.5 3.4 28.9 9 23.3l5.6 5.6L9 34.5Zm6.7 6.7-5.6-5.6 5.6-5.6 5.6 5.6-5.6 5.6Zm6.7 6.7-5.6-5.6 5.6-5.6 5.6 5.6-5.6 5.6Zm6.7-6.7-5.6-5.6 5.6-5.6 5.6 5.6-5.6 5.6Zm6.7-6.7-5.6-5.6 5.6-5.6 5.6 5.6-5.6 5.6ZM22.4 34.5 10.1 22.3 22.4 10l12.3 12.3-12.3 12.2Z"/></svg>"#;
    const AEON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 1 47 56" fill="currentColor"><path d="M23.2 28.7c-3.4 0-6.1-4.9-6.1-10.9 0-3.6 1-6.8 2.5-8.8C13.5 11.6 9 20.5 9 31.1h.4c5.3 0 9.7 3.7 10.7 8.7.4-3.4 1.7-5.9 3.1-5.9s2.7 2.5 3.1 5.9c1-5 5.4-8.7 10.7-8.7h.4c0-10.6-4.5-19.5-10.6-22.1 1.5 2 2.5 5.2 2.5 8.8 0 6-2.7 10.9-6.1 10.9Zm0 7.8c-1 0-1.9 2.7-1.9 6.1s.8 6.1 1.9 6.1 1.9-2.7 1.9-6.1-.9-6.1-1.9-6.1Z"/></svg>"#;
    const CYBRAN: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 2.75 25 27" fill="currentColor"><path d="m12.4 14.9-2.5 4.3h5l-2.5-4.3Zm4.3 4.8 6.5 3.7-3.3-5.6-.7.4-1-1.8 1.7-3h-3.5l-1-1.8.8-.4-3.3-5.7v7.5l3.8 6.7Zm-8.2.9L2 24.3h6.5v-.8h2.1l1.8 3 1.7-3h2.1v.8h6.5l-6.5-3.7H8.5Zm3.3-7.6V5.5l-3.2 5.7.7.4-1 1.8H4.8l1.7 3-1 1.8-.8-.4-3.2 5.6L8 19.7l3.8-6.7Z"/></svg>"#;
    const SERAPHIM: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 2.75 48 56" fill="currentColor"><path d="M18.7 35.7c1.1-1.9 3-3.1 5-3.1s3.9 1.2 5 3.1c-.9-3.7-2.8-6.3-5-6.3s-4.1 2.6-5 6.3Zm10.2 5.3c0-3.6-2.3-6.6-5.2-6.6s-5.1 3-5.1 6.6 2.3 6.6 5.1 6.6 5.2-3 5.2-6.6Zm-1 6.3c1.5-1.5 2.5-3.9 2.5-6.5 0-.9-.1-1.8-.3-2.6 0-.7.2-2.2-.4-4.4-.6-2.2-2-3.8-2.8-4.7 1.3-.3 2.4-1.4 3.2-2.7.8-1.4 1.7-3.5 2-7.1.3-3.6-.7-8.3-1.2-10 1.2 1.5 2.9 4.4 4 7.2 1.1 2.7 2.3 7 2.7 10 .5 3 .6 4.9.2 6.9-1.4-.8-2.3-.2-2.7.1-.4.3-1.2 1.2-1.6 2.3-.4 1.1-.6 2.7-.4 3.9.2 1.2.7 1.5 1.1 1.5s1.1-.2 2.6-2c1.5-1.7 2.6-3.8 3-4.9.4-1.1 1-2.8 1.5-4.7.4 3.5-.3 6.9-1.2 9.2-.9 2.4-2.2 4.8-5 7.8-2.7 3.1-5.6 4.9-8.6 5.6.4-.6.8-1.5 1-2.3.3-.9.3-1.8.4-2.6Zm-8.3 0c-1.5-1.5-2.6-3.9-2.6-6.5 0-1 .2-2 .4-2.9-.1-1.3 0-2.1.2-3.2.2-1.1.7-2.4 1.1-3.2-2.5-.8-3.7-2.3-4.4-4-.7-1.6-.9-4.3-.8-6.6.1-2.4.5-4 1-5.5-1.4 1.7-3 4.4-3.7 6-.7 1.7-1.4 4.3-1.6 6.2-.2 1.9-.2 3.7.4 5.8 1.5-.9 2.4-.2 2.7.1.4.3 1.2 1.3 1.7 2.5.4 1.3.5 2.5.3 3.7-.2 1.1-.7 1.4-1.1 1.4s-1.1-.2-2.6-1.9c-1.5-1.8-2.6-3.9-3-5-.4-1-.9-2.5-1.3-4.5-.5 3.4 0 6.1 1 9 1.1 2.9 3.3 5.8 5 7.8 1.7 2 4.6 4.5 8.6 5.6-.5-.9-.7-1.5-1-2.5-.2-.9-.3-1.7-.3-2.4Z"/></svg>"#;
    match faction.to_ascii_lowercase().as_str() {
        "uef" => Some(UEF),
        "aeon" => Some(AEON),
        "cybran" => Some(CYBRAN),
        "seraphim" => Some(SERAPHIM),
        _ => None,
    }
}

/// Loads local installed-game unit build icons (`unit-<ID>`) and tinted
/// strategic icons (`strategic-<faction>-<name>`) off the UI thread.
struct UnitGameIconAsset;

impl Asset for UnitGameIconAsset {
    type Source = (String, String);
    type Output = Option<Arc<Image>>;

    #[allow(clippy::manual_async_fn)]
    fn load(
        (game_path, address): Self::Source,
        _: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        async move {
            let png = faf_app::infra::unit_icons::icon_png_for(&game_path, &address)?;
            Some(Arc::new(Image::from_bytes(ImageFormat::Png, png)))
        }
    }
}

fn game_icon_source(game_path: String, address: String) -> ImageSource {
    let key = (game_path, address);
    ImageSource::from(move |window: &mut Window, cx: &mut App| {
        match window.use_asset::<UnitGameIconAsset>(&key, cx)? {
            Some(image) => image.use_render_image(window, cx).map(Ok),
            None => Some(Err(ImageCacheError::Asset("unit icon unavailable".into()))),
        }
    })
}

/// Faction tile fill under the 27% dark veil matching `.unit-history-icon`.
fn faction_tile_fill(faction: &str, colors: &Tokens) -> Hsla {
    let lower = faction.to_ascii_lowercase();
    let tile = if lower.is_empty() {
        colors.surface_raised
    } else {
        colors.color(&format!("unitdb-{lower}-tile"))
    };
    mix_srgb(tile, hsla(0., 0., 0., 1.), 0.27)
}

fn faction_tile_edge(faction: &str, colors: &Tokens) -> Hsla {
    let lower = faction.to_ascii_lowercase();
    if lower.is_empty() {
        colors.border_strong
    } else {
        colors.color(&format!("unitdb-{lower}-edge"))
    }
}

fn faction_unitdb_color(faction: &str, colors: &Tokens) -> Hsla {
    let lower = faction.to_ascii_lowercase();
    if lower.is_empty() {
        colors.border_strong
    } else {
        colors.color(&format!("unitdb-{lower}"))
    }
}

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
    game_path: String,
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
                if event.touches(Slice::UnitHistory) || event.touches(Slice::Settings) {
                    this.refresh(cx);
                }
            });
        let mut panel = Self {
            core,
            game_path: String::new(),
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
            self.game_path = state.settings.game_path.clone();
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
            [single] => default_stat_keys(single, 6)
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
        let all_faction_active = self.faction.is_empty();
        let faction_all = div()
            .id("unit-faction-0")
            .role(Role::Button)
            .aria_label(t("changelog.units.all"))
            .aria_toggled(all_faction_active.into())
            .flex_1()
            .min_w_0()
            .h(px(28.))
            .px(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(colors.radius("sm"))
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .when(all_faction_active, |btn| {
                btn.bg(colors.surface_hover).text_color(colors.text)
            })
            .when(!all_faction_active, |btn| {
                btn.text_color(colors.muted)
                    .hover(|btn| btn.text_color(colors.text))
            })
            .child(t("changelog.units.all"))
            .on_click(cx.listener(|this, _, _, cx| this.set_faction("", cx)))
            .into_any_element();

        let faction_buttons = std::iter::once(faction_all).chain(
            UNIT_FACTIONS.iter().enumerate().map(|(index, &name)| {
                let value = name.to_string();
                let active = self.faction == name;
                let faction_color = colors.color(&format!("faction-{}", name.to_lowercase()));
                let tile_bg = faction_tile_fill(name, &colors);
                let tile_edge = faction_tile_edge(name, &colors);
                let group_id = SharedString::from(format!("unit-faction-choice-{index}"));
                let emblem = faction_emblem_svg(name);
                div()
                    .id(("unit-faction", index + 1))
                    .group(group_id.clone())
                    .role(Role::Button)
                    .aria_label(name.to_string())
                    .aria_toggled(active.into())
                    .flex_1()
                    .min_w_0()
                    .h(px(28.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(colors.radius("sm"))
                    .cursor_pointer()
                    .when(active, |btn| {
                        btn.bg(tile_bg).border_1().border_color(tile_edge)
                    })
                    .tooltip(move |window, cx| Tooltip::new(name).build(window, cx))
                    .when_some(emblem, |btn, bytes| {
                        btn.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(if active {
                                    faction_color
                                } else {
                                    colors.muted.opacity(0.55)
                                })
                                .group_hover(group_id, |el| el.text_color(faction_color))
                                .child(Icon::default().data(bytes).size(px(15.))),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let next = if this.faction == value {
                            String::new()
                        } else {
                            value.clone()
                        };
                        this.set_faction(&next, cx)
                    }))
                    .into_any_element()
            }),
        );

        let tech_buttons = std::iter::once(None)
            .chain((1..=4).map(Some))
            .enumerate()
            .map(|(index, level): (usize, Option<u8>)| {
                let active = self.tech == level;
                let label = match level {
                    None => t("changelog.units.all"),
                    Some(level) => tier_short(Some(level)),
                };
                div()
                    .id(("unit-tech", index))
                    .role(Role::Button)
                    .aria_label(
                        level
                            .map(|lvl| tier_title(Some(lvl)))
                            .unwrap_or_else(|| label.clone()),
                    )
                    .aria_toggled(active.into())
                    .flex_1()
                    .min_w_0()
                    .h(px(28.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(colors.radius("sm"))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .when(active, |btn| {
                        btn.bg(colors.surface_hover).text_color(colors.text)
                    })
                    .when(!active, |btn| {
                        btn.text_color(colors.muted)
                            .hover(|btn| btn.text_color(colors.text))
                    })
                    .when_some(level, |btn, lvl| {
                        let title = tier_title(Some(lvl));
                        btn.tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
                    })
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let next = if this.tech == level { None } else { level };
                        this.set_tech(next, cx)
                    }))
            });

        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(
                div()
                    .id("unit-faction-filter")
                    .role(Role::Group)
                    .aria_label(crate::i18n::label("changelog.units.faction"))
                    .flex()
                    .w_full()
                    .p(px(2.))
                    .bg(colors.surface_raised)
                    .border_1()
                    .border_color(colors.border)
                    .rounded(colors.radius("md"))
                    .children(faction_buttons),
            )
            .child(
                div()
                    .id("unit-tech-filter")
                    .role(Role::Group)
                    .aria_label(crate::i18n::label("changelog.units.tech"))
                    .flex()
                    .w_full()
                    .p(px(2.))
                    .bg(colors.surface_raised)
                    .border_1()
                    .border_color(colors.border)
                    .rounded(colors.radius("md"))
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
                let unitdb = faction_unitdb_color(&faction, &colors);
                let faction_color = colors.color(&format!("faction-{}", faction.to_lowercase()));
                let band_start = mix_srgb(colors.surface, unitdb, 0.22);
                div()
                    .id(("unit-grid-faction", ix))
                    .role(Role::Heading)
                    .aria_level(3)
                    .aria_label(faction.clone())
                    .w_full()
                    .pt(px(if ix == 0 { 0. } else { 16. }))
                    .pb(colors.space(2))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .py(px(7.))
                            .px(colors.space(2))
                            .bg(linear_gradient(
                                90.,
                                linear_color_stop(band_start, 0.),
                                linear_color_stop(colors.surface, 0.8),
                            ))
                            .border_l_2()
                            .border_color(unitdb)
                            .rounded(colors.radius("sm"))
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(colors.text)
                            .when_some(faction_emblem_svg(&faction), |row, bytes| {
                                row.child(
                                    Icon::default()
                                        .data(bytes)
                                        .size(px(14.))
                                        .text_color(faction_color),
                                )
                            })
                            .child(faction.to_uppercase()),
                    )
                    .into_any_element()
            }
            GridRow::Kind(key) => div()
                .w_full()
                .flex()
                .items_center()
                .gap(colors.space(2))
                .pt(px(4.))
                .pb(px(6.))
                .pl(colors.space(1))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .font_weight(FontWeight(650.))
                        .text_color(colors.subtle)
                        .child(t(key).to_uppercase()),
                )
                .child(div().flex_1().h(px(1.)).bg(colors.border))
                .into_any_element(),
            GridRow::Tier { tech, units } => {
                let unit_colors = self.unit_colors(&colors);
                let full = self.selected.len() >= MAX_SELECTED;
                let game_path = self.game_path.clone();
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
                        unit_tile(
                            unit,
                            color,
                            color.is_none() && full,
                            &game_path,
                            &focus,
                            &colors,
                            cx,
                        )
                    })
                    .collect();
                div()
                    .w_full()
                    .flex()
                    .items_start()
                    .gap(px(4.))
                    .pb(px(4.))
                    .child(
                        div()
                            .id(("unit-grid-tier", ix))
                            .w(px(30.))
                            .pt(px(15.))
                            .flex_none()
                            .flex()
                            .justify_end()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.subtle)
                            .tooltip({
                                let title = tier_title(tech);
                                move |window, cx| Tooltip::new(title.clone()).build(window, cx)
                            })
                            .child(tier_short(tech)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .flex_wrap()
                            .gap(px(4.))
                            .children(tiles),
                    )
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
            .flex_1()
            .p(colors.space(3))
            .gap(colors.space(2))
            .child(widgets::search_field(
                &self.search,
                "changelog.units.searchAria",
                &colors,
            ))
            .child(self.filters(cx))
            .when(loading, |side| {
                side.child(widgets::list_note(
                    t("changelog.units.listLoading"),
                    &colors,
                ))
            })
            .when(no_match, |side| {
                side.child(widgets::list_note(t("changelog.units.noMatch"), &colors))
            })
            .child(
                div()
                    .id("unit-grid")
                    .role(Role::Group)
                    .aria_label(crate::i18n::label("changelog.units.list"))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .mr(-colors.space(3))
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

    fn detail(&mut self, detail_width: f32, cx: &mut Context<Self>) -> AnyElement {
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
            .pt(colors.space(4))
            .px(px(24.))
            .pb(px(32.));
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
                            .gap(px(4.))
                            .child(div().text_size(px(13.)).child(text.clone()))
                            .child(
                                div().max_w(px(420.)).child(
                                    Progress::new(("unit-progress", index))
                                        .value(value)
                                        .accessibility_label(text),
                                ),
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
            body = body.child(compare_table(
                &ready,
                &unit_colors,
                &self.game_path,
                &colors,
            ));
        }
        if !ready.is_empty() {
            body = body.child(self.value_chart(&ready, &unit_colors, detail_width, cx));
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
        let faction_name = unit.faction.as_deref().unwrap_or("");
        let faction_unitdb = faction_unitdb_color(faction_name, &colors);
        let strip_bg = mix_srgb(colors.surface, colors.bg, 0.45);
        let patch_color = colors.color("event-patch");
        div()
            .id("unit-hero")
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(colors.surface_raised)
            .border_1()
            .border_color(colors.border_strong)
            .rounded(colors.radius("md"))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(colors.space(4))
                    .p(colors.space(4))
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(faction_unitdb.opacity(0.18), 0.),
                        linear_color_stop(faction_unitdb.opacity(0.), 0.6),
                    ))
                    .child(unit_tile_picture(
                        unit,
                        76.,
                        64.,
                        Some(4.),
                        &self.game_path,
                        &colors,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(180.))
                            .gap(px(3.))
                            .child(
                                div()
                                    .id("unit-hero-name")
                                    .role(Role::Heading)
                                    .aria_level(2)
                                    .aria_label(name.clone())
                                    .text_size(px(22.))
                                    .font_weight(FontWeight::BOLD)
                                    .line_height(px(25.3))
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
                            .child(unit_meta(unit, true, &colors, cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap(px(4.))
                            .when_some(history, |side, history| {
                                side.child(
                                    div()
                                        .flex()
                                        .items_baseline()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .text_size(px(20.))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(colors.text)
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
                                        .gap(colors.space(3))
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
                                let label =
                                    t_args("changelog.units.lastChanged", &[("release", &release)]);
                                side.child(
                                    div()
                                        .id("unit-last-changed")
                                        .role(Role::Link)
                                        .aria_label(label.clone())
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(patch_color)
                                        .cursor_pointer()
                                        .hover(|el| el.underline())
                                        .child(label)
                                        .on_click(move |_, _, cx| {
                                            Self::open_release(&core, &release, cx)
                                        }),
                                )
                            }),
                    )
                    .child(
                        div().self_start().child(
                            crate::controls::button("unit-hero-remove")
                                .w(px(32.))
                                .h(px(32.))
                                .p(px(0.))
                                .icon(icon("close").size(px(14.)))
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
                    ),
            )
            .when(shown > 0, |hero| {
                let caption = t_args(
                    "changelog.units.current",
                    &[("release", first_release.as_deref().unwrap_or(""))],
                );
                let history = history.expect("facts come from a history");
                hero.child(
                    // `.unit-history-facts.facts-strip`
                    div()
                        .id("unit-facts")
                        .role(Role::List)
                        .aria_label(caption.clone())
                        .bg(strip_bg)
                        .border_t_1()
                        .border_color(colors.border)
                        .py(px(14.))
                        .px(colors.space(4))
                        .grid()
                        .grid_cols(columns as u16)
                        .gap_y(colors.space(3))
                        .children(facts.iter().take(shown).enumerate().map(|(index, fact)| {
                            let label = value_label(&fact.key, history);
                            let value = format_value(&fact.key, Some(fact.now));
                            let col = index % columns;
                            div()
                                .id(("unit-fact", index))
                                .role(Role::ListItem)
                                .aria_label(format!("{label}: {value}"))
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .pr(colors.space(3))
                                .when(col > 0, |cell| {
                                    cell.pl(colors.space(3))
                                        .border_l_1()
                                        .border_color(colors.border)
                                })
                                .child(
                                    div()
                                        .mb(px(3.))
                                        .text_size(px(11.))
                                        .font_weight(FontWeight(650.))
                                        .text_color(colors.subtle)
                                        .child(label.to_uppercase()),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(6.))
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors.text)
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
                            .bg(strip_bg)
                            .px(colors.space(4))
                            .pb(px(10.))
                            .text_size(px(11.))
                            .text_color(colors.subtle)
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
                    .flex()
                    .items_center()
                    .gap(colors.space(3))
                    .child(
                        div()
                            .id("unit-cards")
                            .role(Role::List)
                            .aria_label(crate::i18n::label("changelog.units.selected"))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_wrap()
                            .gap(colors.space(2))
                            .children(self.selected.iter().enumerate().map(|(index, id)| {
                                let unit = self.unit(id);
                                let name =
                                    unit.map_or(id.clone(), |unit| unit_title(unit).to_string());
                                let remove = id.clone();
                                let ids = self.selected.clone();
                                let bar_color =
                                    unit_colors.get(id).copied().unwrap_or(colors.border_strong);
                                div()
                                    .id(("unit-card", index))
                                    .role(Role::ListItem)
                                    .aria_label(name.clone())
                                    .flex()
                                    .flex_col()
                                    .min_w(px(220.))
                                    .flex_1()
                                    .overflow_hidden()
                                    .bg(colors.surface_raised)
                                    .border_1()
                                    .border_color(colors.border_strong)
                                    .rounded(colors.radius("sm"))
                                    .child(div().h(px(3.)).w_full().bg(bar_color))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(10.))
                                            .py(px(10.))
                                            .pl(px(10.))
                                            .pr(px(8.))
                                            .children(unit.map(|unit| {
                                                unit_tile_picture(
                                                    unit,
                                                    42.,
                                                    36.,
                                                    None,
                                                    &self.game_path,
                                                    &colors,
                                                )
                                            }))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .gap(px(2.))
                                                    .child(
                                                        div()
                                                            .text_size(px(14.))
                                                            .font_weight(FontWeight::BOLD)
                                                            .truncate()
                                                            .child(name.clone()),
                                                    )
                                                    .children(unit.map(|unit| {
                                                        unit_meta(unit, false, &colors, cx)
                                                    })),
                                            )
                                            .child(
                                                div()
                                                    .id(("unit-card-remove", index))
                                                    .role(Role::Button)
                                                    .aria_label(t_args(
                                                        "changelog.units.remove",
                                                        &[("name", &name)],
                                                    ))
                                                    .size(px(24.))
                                                    .flex_none()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .rounded(colors.radius("sm"))
                                                    .text_color(colors.muted)
                                                    .cursor_pointer()
                                                    .hover(|btn| {
                                                        btn.bg(colors.surface_hover)
                                                            .text_color(colors.text)
                                                    })
                                                    .tooltip({
                                                        let label = t_args(
                                                            "changelog.units.remove",
                                                            &[("name", &name)],
                                                        );
                                                        move |window, cx| {
                                                            Tooltip::new(label.clone())
                                                                .build(window, cx)
                                                        }
                                                    })
                                                    .child(icon("close").size(px(12.)))
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            let next = ids
                                                                .iter()
                                                                .filter(|other| **other != remove)
                                                                .cloned()
                                                                .collect();
                                                            this.set_selection(next, cx)
                                                        },
                                                    )),
                                            ),
                                    )
                            })),
                    )
                    .child(
                        crate::controls::button("unit-clear")
                            .h(px(32.))
                            .px(px(12.))
                            .label(crate::i18n::label("changelog.units.clear"))
                            .on_click(
                                cx.listener(|this, _, _, cx| this.set_selection(Vec::new(), cx)),
                            ),
                    ),
            )
            .when(full, |head| {
                head.child(widgets::muted_line(
                    t_args(
                        "changelog.units.full",
                        &[("count", &MAX_SELECTED.to_string())],
                    ),
                    cx,
                ))
            })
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
        detail_width: f32,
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
        let side_by_side = detail_width > 760.;
        let values_panel =
            div()
                .id("unit-chart-values")
                .role(Role::Group)
                .aria_label(crate::i18n::label("changelog.units.chart.values"))
                .flex()
                .flex_col()
                .gap(colors.space(3))
                .p(colors.space(3))
                .when(side_by_side, |panel| {
                    panel
                        .w(px(220.))
                        .flex_none()
                        .border_l_1()
                        .border_color(colors.border)
                })
                .when(!side_by_side, |panel| {
                    panel.border_t_1().border_color(colors.border)
                })
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight(650.))
                        .text_color(colors.subtle)
                        .child(t("changelog.units.chart.values").to_uppercase()),
                )
                .children(groups.into_iter().enumerate().map(
                    |(group_index, (title, group_keys))| {
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .min_w_0()
                            .child(
                                div()
                                    .mb(px(2.))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight(650.))
                                    .text_color(colors.muted)
                                    .truncate()
                                    .child(title),
                            )
                            .children(group_keys.into_iter().enumerate().map(|(key_index, key)| {
                                let id = value_key_id(&key);
                                let position = ticked.iter().position(|value| value.id == id);
                                let shown = position.map(|position| &ticked[position]);
                                let (sample_color, sample_dash) = match (shown, single) {
                                    (Some(value), true) => {
                                        (colors.color(&format!("chart-{}", value.color)), DASHES[0])
                                    }
                                    (Some(_), false) => (
                                        colors.border_strong,
                                        DASHES[position.unwrap_or(0).min(DASHES.len() - 1)],
                                    ),
                                    (None, _) => (colors.border_strong, DASHES[0]),
                                };
                                let disabled = shown.is_none() && ticked.len() >= limit;
                                let stat_name = stat_label(&key);
                                let label_color = if shown.is_some() {
                                    colors.text
                                } else {
                                    colors.muted
                                };
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .py(px(3.))
                                    .px(px(6.))
                                    .rounded(colors.radius("sm"))
                                    .hover(|row| row.bg(colors.surface_hover))
                                    .child(
                                        div().flex_1().min_w_0().overflow_hidden().child(
                                            Checkbox::new(SharedString::from(format!(
                                                "unit-value-{group_index}-{key_index}"
                                            )))
                                            .accessibility_label(stat_name.clone())
                                            .checked(shown.is_some())
                                            .disabled(disabled)
                                            .child(
                                                div()
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_size(px(12.))
                                                    .line_height(px(16.2))
                                                    .text_color(label_color)
                                                    .child(stat_name),
                                            )
                                            .on_click(cx.listener(move |this, _: &bool, _, cx| {
                                                this.toggle_value(&id, limit);
                                                cx.notify();
                                            })),
                                        ),
                                    )
                                    .child(chart::line_sample(sample_color, sample_dash))
                            }))
                    },
                ));
        section_card("unit-chart-card", "changelog.units.chart.title", &colors)
            .child(
                section_card_head(
                    "unit-chart-title",
                    t("changelog.units.chart.title"),
                    &colors,
                )
                .when_some(subtitle, |head, text| {
                    head.child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(text),
                    )
                }),
            )
            .child(
                div()
                    .flex()
                    .when(!side_by_side, |body| body.flex_col())
                    .min_w_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .pt(colors.space(3))
                            .pr(colors.space(3))
                            .pb(colors.space(2))
                            .when(!lacking.is_empty(), |col| {
                                col.child(
                                    div()
                                        .ml(colors.space(4))
                                        .mb(colors.space(2))
                                        .text_size(px(12.))
                                        .text_color(colors.muted)
                                        .child(t_args(
                                            "changelog.units.lacksValue",
                                            &[("names", &lacking.join(", "))],
                                        )),
                                )
                            })
                            .child(if self.ticked.is_empty() {
                                div()
                                    .ml(colors.space(4))
                                    .py(colors.space(4))
                                    .text_size(px(13.))
                                    .text_color(colors.muted)
                                    .child(t("changelog.units.chart.tickValue"))
                                    .into_any_element()
                            } else {
                                plot
                            }),
                    )
                    .child(values_panel),
            )
            .into_any_element()
    }

    fn plot(&mut self, data: Rc<ChartData>, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        if data.releases.is_empty()
            || chart::value_extent(&data.series, data.floor, data.baseline).is_none()
        {
            return div()
                .ml(colors.space(4))
                .py(colors.space(4))
                .text_size(px(13.))
                .text_color(colors.muted)
                .child(t("changelog.units.chart.empty"))
                .into_any_element();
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
                    .top(px(16.))
                    .when(on_left, |tip| tip.right(px(width - x + 8.)))
                    .when(!on_left, |tip| tip.left(px(x + step + 8.)))
                    .max_w(px(340.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .py(colors.space(2))
                    .px(colors.space(3))
                    .bg(colors.surface_raised)
                    .border_1()
                    .border_color(colors.border_strong)
                    .rounded(colors.radius("md"))
                    .shadow_md()
                    .text_size(px(12.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .child(release),
                    )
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
                            .gap(px(6.))
                            .child(chart::line_sample(color, dash))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(colors.muted)
                                    .child(label),
                            )
                            .child(div().flex_none().child(text))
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
            label: colors.subtle,
            baseline: colors.border_strong,
            hover: colors.surface_hover,
            surface: colors.surface,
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
        let patch_color = colors.color("event-patch");
        let total = rows.len();

        let head = section_card_head("unit-changes-title", t("changelog.units.changes"), &colors)
            .when(!rows.is_empty(), |head| {
                head.child(
                    div()
                        .px(px(6.))
                        .rounded(px(4.))
                        .bg(colors.surface)
                        .border_1()
                        .border_color(colors.border)
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(px(18.))
                        .text_color(colors.muted)
                        .child(rows.len().to_string()),
                )
            })
            .when(verdicts.iter().any(Option::is_some), |head| {
                head.child(
                    div()
                        .ml_auto()
                        .flex()
                        .flex_wrap()
                        .gap_x(colors.space(3))
                        .gap_y(px(4.))
                        .child(verdict_mark(ReleaseVerdict::Buff, None, &colors))
                        .child(verdict_mark(ReleaseVerdict::Nerf, None, &colors))
                        .child(verdict_mark(ReleaseVerdict::Mixed, None, &colors)),
                )
            });

        let mut card = section_card("unit-changes", "changelog.units.changes", &colors).child(head);
        if rows.is_empty() {
            card = card.child(
                div()
                    .py(colors.space(3))
                    .px(colors.space(4))
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(t("changelog.units.noChanges")),
            );
        } else {
            let mut timeline = div()
                .flex()
                .flex_col()
                .py(colors.space(2))
                .px(colors.space(4));
            for (index, (row, verdict)) in rows.iter().zip(&verdicts).enumerate() {
                let release = row.release.clone();
                let core = core.clone();
                let first_row = index == 0;
                let last_row = index + 1 == total;
                // Continuous vertical timeline rule: starts at first node (18 px),
                // ends at last node (18 px), spans full row height in between.
                let line = (total > 1).then(|| {
                    let mut seg = div().absolute().left(px(18.)).w(px(1.)).bg(colors.border);
                    if first_row {
                        seg = seg.top(px(18.)).bottom(px(0.));
                    } else if last_row {
                        seg = seg.top(px(0.)).h(px(18.));
                    } else {
                        seg = seg.top(px(0.)).bottom(px(0.));
                    }
                    seg
                });
                let node_el = {
                    let base = div()
                        .id(("unit-change-node", index))
                        .when_some(*verdict, |node, verdict| {
                            node.role(Role::Image)
                                .aria_label(t(release_verdict_key(verdict)))
                        })
                        .absolute()
                        .top(px(13.))
                        .left(px(13.))
                        .size(px(11.))
                        .rounded(px(2.))
                        .border_2();
                    match verdict {
                        Some(ReleaseVerdict::Buff) => base.bg(colors.ok).border_color(colors.ok),
                        Some(ReleaseVerdict::Nerf) => {
                            base.bg(colors.error).border_color(colors.error)
                        }
                        Some(ReleaseVerdict::Mixed) => base
                            .bg(linear_gradient(
                                135.,
                                linear_color_stop(colors.ok, 0.5),
                                linear_color_stop(colors.error, 0.5),
                            ))
                            .border_color(colors.warn),
                        None => base.bg(colors.surface).border_color(patch_color),
                    }
                };
                timeline = timeline.child(
                    div()
                        .id(("unit-change-row", index))
                        .flex()
                        .items_stretch()
                        .pr(colors.space(2))
                        .rounded(colors.radius("sm"))
                        .hover(|r| r.bg(colors.surface_hover.opacity(0.55)))
                        .child(
                            // Left column: right-aligned release id + date (6.5rem = 104px)
                            div()
                                .w(px(104.))
                                .flex_none()
                                .py(px(8.))
                                .flex()
                                .flex_col()
                                .items_end()
                                .gap(px(1.))
                                .child(
                                    div()
                                        .id(("unit-change-release", index))
                                        .role(Role::Link)
                                        .aria_label(release.clone())
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(patch_color)
                                        .cursor_pointer()
                                        .hover(|el| el.underline())
                                        .child(release.clone())
                                        .on_click(move |_, _, cx| {
                                            Self::open_release(&core, &release, cx)
                                        }),
                                )
                                .when(!iso_day(&row.date).is_empty(), |cell| {
                                    cell.child(
                                        div().text_size(px(11.)).text_color(colors.subtle).child(
                                            crate::datetime::short_date_of(iso_day(&row.date), ""),
                                        ),
                                    )
                                }),
                        )
                        .child(
                            // Middle track: 36 px wide vertical line + 11x11 square node
                            div()
                                .w(px(36.))
                                .flex_none()
                                .relative()
                                .children(line)
                                .child(node_el),
                        )
                        .child(
                            // Right column: units and aligned change lines
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .py(px(8.))
                                .gap(colors.space(2))
                                .children(row.entries.iter().map(|(history, changes)| {
                                    let base_game = history.releases.iter().any(|release| {
                                        release.release == row.release
                                            && release.source == UnitSource::BaseGame
                                    });
                                    div()
                                        .flex()
                                        .flex_col()
                                        .items_start()
                                        .gap(px(4.))
                                        .when(several, |unit| {
                                            unit.child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.))
                                                    .text_size(px(13.))
                                                    .font_weight(FontWeight(650.))
                                                    .child(unit_tile_picture(
                                                        &history.unit,
                                                        28.,
                                                        24.,
                                                        None,
                                                        &self.game_path,
                                                        &colors,
                                                    ))
                                                    .child(unit_title(&history.unit).to_string()),
                                            )
                                        })
                                        .when(base_game, |unit| {
                                            unit.child(
                                                div()
                                                    .px(px(5.))
                                                    .rounded(px(4.))
                                                    .border_1()
                                                    .border_color(colors.border_strong)
                                                    .text_size(px(11.))
                                                    .text_color(colors.muted)
                                                    .child(t("changelog.units.baseGame")),
                                            )
                                        })
                                        .child(
                                            div()
                                                .w_full()
                                                .flex()
                                                .flex_col()
                                                .gap(px(3.))
                                                .text_size(px(13.))
                                                .children(changes.iter().map(|change| {
                                                    change_line(change, history, &colors)
                                                })),
                                        )
                                })),
                        ),
                );
            }
            card = card.child(timeline);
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
                    .py(colors.space(3))
                    .px(colors.space(4))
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
        1 => mix_srgb(base, colors.text, 0.38),
        2 => mix_srgb(base, colors.bg, 0.38),
        3 => mix_srgb(base, colors.text, 0.65),
        4 => mix_srgb(base, colors.bg, 0.60),
        _ => mix_srgb(base, colors.text, 0.18),
    }
}

fn verdict_color(verdict: ReleaseVerdict, colors: &Tokens) -> Hsla {
    match verdict {
        ReleaseVerdict::Buff => colors.ok,
        ReleaseVerdict::Nerf => colors.error,
        ReleaseVerdict::Mixed => colors.warn,
    }
}

/// A buff, a nerf or both, as an 8x8 square in its colour and an 11 px word.
fn verdict_mark(
    verdict: ReleaseVerdict,
    count: Option<usize>,
    colors: &Tokens,
) -> impl IntoElement {
    let text = match (count, verdict) {
        (Some(count), ReleaseVerdict::Buff) => t_count("changelog.units.buffCount", count as i64),
        (Some(count), ReleaseVerdict::Nerf) => t_count("changelog.units.nerfCount", count as i64),
        _ => t(release_verdict_key(verdict)),
    };
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.muted)
        .child(
            div()
                .size(px(8.))
                .flex_none()
                .rounded(px(2.))
                .bg(verdict_color(verdict, colors)),
        )
        .child(text)
}

/// A `.unit-history-card` container.
fn section_card(id: &'static str, aria_key: &'static str, colors: &Tokens) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(crate::i18n::label(aria_key))
        .flex()
        .flex_col()
        .min_w_0()
        .overflow_hidden()
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border_strong)
        .rounded(colors.radius("md"))
}

/// A raised `.unit-history-card-head` strip.
fn section_card_head(id: &'static str, title: String, colors: &Tokens) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(colors.space(3))
        .gap_y(px(4.))
        .py(px(10.))
        .px(colors.space(4))
        .bg(colors.surface_raised)
        .border_b_1()
        .border_color(colors.border)
        .child(
            div()
                .id(id)
                .role(Role::Heading)
                .aria_level(2)
                .aria_label(title.clone())
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .text_color(colors.text)
                .child(title),
        )
}

/// A unit's build picture: local installed game icon first, then remote
/// patchnotes icon, then unit id fallback.
fn unit_picture_raw(
    unit: &UnitSummary,
    icon_size: f32,
    game_path: &str,
    colors: &Tokens,
) -> AnyElement {
    let remote = openable_link(&unit.icon_url);
    let unit_id = unit.id.clone();
    let muted = colors.muted;
    let id_fallback = move || {
        div()
            .size(px(icon_size))
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .text_size(px(11.))
            .text_color(muted)
            .child(unit_id.clone())
            .into_any_element()
    };
    let remote_or_id = move || match remote.clone() {
        Some(url) => crate::http::pictures::img(SharedString::from(url))
            .size(px(icon_size))
            .object_fit(ObjectFit::Contain)
            .with_fallback(id_fallback.clone())
            .into_any_element(),
        None => id_fallback(),
    };
    let local = game_icon_source(game_path.to_owned(), format!("unit-{}", unit.id));
    img(local)
        .size(px(icon_size))
        .object_fit(ObjectFit::Contain)
        .with_fallback(remote_or_id)
        .into_any_element()
}

/// Optional top-left strategic icon overlay from local game files.
fn strategic_overlay(unit: &UnitSummary, inset: f32, game_path: &str) -> Option<AnyElement> {
    let strategic = unit.strategic_icon.as_deref()?;
    let faction = unit.faction.as_deref()?.to_ascii_lowercase();
    if strategic.is_empty() || faction.is_empty() {
        return None;
    }
    let source = game_icon_source(
        game_path.to_owned(),
        format!("strategic-{faction}-{strategic}"),
    );
    Some(
        div()
            .absolute()
            .top(px(inset))
            .left(px(inset))
            .size(px(20.))
            .flex()
            .items_start()
            .justify_start()
            .child(
                img(source)
                    .max_w(px(20.))
                    .max_h(px(20.))
                    .object_fit(ObjectFit::ScaleDown)
                    .with_fallback(|| div().into_any_element()),
            )
            .into_any_element(),
    )
}

/// A unit's picture inside its faction tile (`.unit-history-hero-picture`,
/// `.unit-history-card-picture`, `.unit-history-change-picture`).
fn unit_tile_picture(
    unit: &UnitSummary,
    box_size: f32,
    icon_size: f32,
    strategic_inset: Option<f32>,
    game_path: &str,
    colors: &Tokens,
) -> AnyElement {
    let faction = unit.faction.as_deref().unwrap_or("");
    let fill = faction_tile_fill(faction, colors);
    let edge = faction_tile_edge(faction, colors);
    div()
        .relative()
        .size(px(box_size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .overflow_hidden()
        .bg(fill)
        .border_1()
        .border_color(edge)
        .child(unit_picture_raw(unit, icon_size, game_path, colors))
        .children(strategic_inset.and_then(|inset| strategic_overlay(unit, inset, game_path)))
        .into_any_element()
}

/// "UEF · Tech 1 · Land", with faction emblem and optional mono blueprint id.
fn unit_meta(unit: &UnitSummary, show_code: bool, colors: &Tokens, cx: &App) -> impl IntoElement {
    let faction_name = unit.faction.as_deref().unwrap_or("");
    let faction_color = if faction_name.is_empty() {
        colors.subtle
    } else {
        colors.color(&format!("faction-{}", faction_name.to_lowercase()))
    };
    let parts: Vec<String> = [
        unit.faction.clone(),
        Some(tier_title(unit.tech)),
        Some(t(kind_key(unit.kind))),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect();
    let mono = gpui_kit::component::ActiveTheme::theme(cx)
        .mono_font_family
        .clone();
    div()
        .flex()
        .when(show_code, |row| row.flex_wrap())
        .items_center()
        .min_w_0()
        .gap(px(6.))
        .text_size(px(12.))
        .text_color(colors.subtle)
        .when_some(faction_emblem_svg(faction_name), |row, bytes| {
            row.child(
                Icon::default()
                    .data(bytes)
                    .size(px(13.))
                    .text_color(faction_color),
            )
        })
        .child(
            div()
                .min_w_0()
                .when(!show_code, |el| el.truncate())
                .child(parts.join(" \u{b7} ")),
        )
        .when(show_code, |row| {
            row.child(
                div()
                    .px(px(5.))
                    .py(px(1.))
                    .rounded(px(4.))
                    .bg(colors.surface)
                    .border_1()
                    .border_color(colors.border)
                    .font_family(mono)
                    .text_size(px(11.))
                    .text_color(colors.muted)
                    .child(unit.id.clone()),
            )
        })
}

/// How far a value moved, as a boxed tag in green for a buff and red for a
/// nerf (`.unit-history-delta`).
fn delta(
    key: &UnitValueKey,
    before: Option<f64>,
    after: Option<f64>,
    colors: &Tokens,
) -> Option<AnyElement> {
    let change = change_percent(before, after)?;
    let (fg, bg, border) = match value_verdict(key, before, after) {
        Some(Verdict::Buff) => (
            colors.color("ok-text"),
            mix_srgb(colors.surface, colors.ok, 0.12),
            colors.ok.opacity(0.45),
        ),
        Some(Verdict::Nerf) => (
            colors.color("error-text"),
            mix_srgb(colors.surface, colors.error, 0.12),
            colors.error.opacity(0.45),
        ),
        None => (colors.muted, colors.surface, colors.border_strong),
    };
    Some(
        div()
            .flex_none()
            .px(px(4.))
            .rounded(px(4.))
            .bg(bg)
            .border_1()
            .border_color(border)
            .text_size(px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .line_height(px(16.))
            .text_color(fg)
            .child(change)
            .into_any_element(),
    )
}

/// The picked units' main values in the newest release, side by side.
fn compare_table(
    histories: &[UnitHistory],
    unit_colors: &HashMap<String, Hsla>,
    game_path: &str,
    colors: &Tokens,
) -> AnyElement {
    let first = &histories[0];
    let keys = headline_keys(first, 10);
    let columns = histories.len() as u16 + 1;
    let header_row = div()
        .grid()
        .grid_cols(columns)
        .border_b_1()
        .border_color(colors.border)
        .child(
            div()
                .flex()
                .items_center()
                .py(px(7.))
                .px(colors.space(4))
                .text_size(px(11.))
                .font_weight(FontWeight(650.))
                .text_color(colors.subtle)
                .child(t("changelog.units.value").to_uppercase()),
        )
        .children(histories.iter().map(|history| {
            let accent = unit_colors
                .get(&history.unit.id)
                .copied()
                .unwrap_or(colors.border);
            div()
                .flex()
                .flex_col()
                .child(div().h(px(2.)).w_full().bg(accent))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .py(px(7.))
                        .px(colors.space(4))
                        .child(unit_picture_raw(&history.unit, 22., game_path, colors))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .font_weight(FontWeight(650.))
                                .text_color(colors.text)
                                .child(unit_title(&history.unit).to_string()),
                        ),
                )
        }));
    let row_count = keys.len();
    let body_rows = keys.iter().enumerate().map(|(row_ix, key)| {
        let last = row_ix + 1 == row_count;
        div()
            .grid()
            .grid_cols(columns)
            .when(!last, |row| row.border_b_1().border_color(colors.border))
            .child(
                div()
                    .flex()
                    .items_center()
                    .py(px(7.))
                    .px(colors.space(4))
                    .text_size(px(11.))
                    .font_weight(FontWeight(650.))
                    .text_color(colors.subtle)
                    .child(stat_label(key).to_uppercase()),
            )
            .children(histories.iter().map(move |history| {
                let own = comparable_key(history, key);
                let span = own.as_ref().and_then(|own| {
                    value_span(&aligned_values(history, own, &release_ids(history)))
                });
                let cell = div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .py(px(7.))
                    .px(colors.space(4))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD);
                match (own, span) {
                    (Some(own), Some((first, now))) => cell
                        .child(format_value(&own, Some(now)))
                        .children(delta(&own, Some(first), Some(now), colors)),
                    _ => cell.text_color(colors.muted).child("\u{2013}"),
                }
            }))
    });
    section_card("unit-compare", "changelog.units.compare", colors)
        .role(Role::Table)
        .child(section_card_head(
            "unit-compare-title",
            t("changelog.units.compare"),
            colors,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .child(header_row)
                .children(body_rows),
        )
        .into_any_element()
}

/// One change of one release: label in a fixed column, old and new values
/// after it with the move tag (`.unit-history-change-line`).
fn change_line(change: &UnitChange, history: &UnitHistory, colors: &Tokens) -> AnyElement {
    let ok = colors.color("ok-text");
    let error = colors.color("error-text");
    match change {
        UnitChange::Added => div()
            .font_weight(FontWeight::SEMIBOLD)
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
            .items_baseline()
            .gap(colors.space(3))
            .child(
                div()
                    .w(px(180.))
                    .flex_none()
                    .text_color(colors.muted)
                    .child(crate::i18n::label("changelog.units.categories")),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .children(removed.iter().map(|category| {
                        div()
                            .text_color(error)
                            .line_through()
                            .child(category.clone())
                    }))
                    .children(added.iter().map(|category| {
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ok)
                            .child(category.clone())
                    })),
            )
            .into_any_element(),
        UnitChange::Value { key, before, after } => div()
            .flex()
            .items_baseline()
            .gap(colors.space(3))
            .child(
                div()
                    .w(px(180.))
                    .flex_none()
                    .text_color(colors.muted)
                    .child(value_label(key, history)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .when_some(*before, |line, before| {
                        line.child(
                            div()
                                .text_color(colors.subtle)
                                .line_through()
                                .child(format_value(key, Some(before))),
                        )
                    })
                    .when(before.is_some() && after.is_some(), |line| {
                        line.child(icon("arrowRight").size(px(12.)).text_color(colors.subtle))
                    })
                    .when_some(*after, |line, after| {
                        line.child(
                            div()
                                .font_weight(FontWeight(650.))
                                .text_color(colors.text)
                                .child(format_value(key, Some(after))),
                        )
                    })
                    .children(delta(key, *before, *after, colors)),
            )
            .into_any_element(),
    }
}

/// A unit in the grid (`.unit-history-icon`): 46x46 faction tile with 40x40
/// build picture, 20x20 strategic icon overlay, and coloured selection ring.
fn unit_tile(
    unit: &UnitSummary,
    color: Option<Hsla>,
    disabled: bool,
    game_path: &str,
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
    let faction = unit.faction.as_deref().unwrap_or("");
    let fill = faction_tile_fill(faction, colors);
    let hover_fill = mix_srgb(fill, hsla(0., 0., 1., 1.), 0.12);
    let edge = faction_tile_edge(faction, colors);
    let selected = color.is_some();
    let id = unit.id.clone();
    let key_id = unit.id.clone();
    div()
        .id(SharedString::from(format!("unit-tile-{}", unit.id)))
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_toggled(selected.into())
        .track_focus(focus)
        .relative()
        .size(px(46.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .overflow_hidden()
        .bg(if selected { hover_fill } else { fill })
        .when(selected, |tile| {
            tile.border_2().border_color(color.unwrap_or(edge))
        })
        .when(!selected, |tile| tile.border_1().border_color(edge))
        .when(disabled, |tile| tile.opacity(0.45))
        .when(!disabled, |tile| {
            tile.cursor_pointer().hover(|tile| tile.bg(hover_fill))
        })
        .focus_visible(|tile| tile.border_2().border_color(colors.accent))
        .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
        .child(unit_picture_raw(unit, 40., game_path, colors))
        .children(strategic_overlay(unit, 2., game_path))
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
                            widgets::empty_action_button(
                                "units-failed-retry",
                                t("changelog.retry"),
                            )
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
        let workspace = widgets::workspace_width(window, cx);
        let pad = f32::from(crate::theme::page_padding(cx)) * 2.;
        let gap = f32::from(colors.space(4));
        let detail_width = if stacked {
            (workspace - pad).max(200.)
        } else {
            (workspace - pad - PICKER_WIDTH - gap).max(200.)
        };
        let picker = self.picker(cx);
        let detail = self.detail(detail_width, cx);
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
            .gap(colors.space(4))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .when(stacked, |side| side.h(relative(0.4)).w_full())
                    .when(!stacked, |side| side.w(px(PICKER_WIDTH)).flex_none())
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
