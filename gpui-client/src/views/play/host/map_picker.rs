use std::hash::{BuildHasher, RandomState};
use std::ops::Range;

use faf_domain::state::maps::MapInstallStatus;
use faf_domain::state::settings::PreferenceList;
use gpui_kit::component::button::ButtonCustomVariant;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::slider::SliderValue;
use serde_json::{json, Value};

use super::*;
use crate::tab_keys::tab_key_target;

const MAP_FILTERS: &str = "host.maps";
const MOD_SEARCH: &str = "host.mods";
const RANGES: [(&str, i32); 3] = [
    ("lobby.host.filterWidth", 80),
    ("lobby.host.filterHeight", 80),
    ("lobby.host.filterPlayers", 16),
];
const RANKING: [(Ranking, &str); 3] = [
    (Ranking::All, "lobby.host.filterRankedAll"),
    (Ranking::Ranked, "lobby.host.filterRankedOnly"),
    (Ranking::Unranked, "lobby.host.filterUnrankedOnly"),
];

#[derive(Clone, Default)]
pub(in crate::views::play) struct HostFilters {
    pub(super) maps: MapFilters,
    pub(super) mod_search: String,
}

impl HostFilters {
    pub(in crate::views::play) fn from_settings(prefs: &BrowsingPreferences) -> Self {
        let remembered = &prefs.remembered_filters;
        Self {
            maps: remembered
                .get(MAP_FILTERS)
                .and_then(|json| serde_json::from_str::<Value>(json).ok())
                .map(MapFilters::from_json)
                .unwrap_or_default(),
            mod_search: remembered
                .get(MOD_SEARCH)
                .and_then(|json| serde_json::from_str(json).ok())
                .unwrap_or_default(),
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct MapFilters {
    pub map_search: String,
    pub width_km: MapRange,
    pub height_km: MapRange,
    pub player_count: MapRange,
    ranked_filter: Ranking,
    map_tab: MapTab,
}

/// The map list's tabs in strip order, with their label keys.
const MAP_TABS: [(MapTab, &str); 2] = [
    (MapTab::All, "lobby.host.mapTab.all"),
    (MapTab::Favorites, "lobby.host.mapTab.favorites"),
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum MapTab {
    #[default]
    All,
    Favorites,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Ranking {
    #[default]
    All,
    Ranked,
    Unranked,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct MapRange {
    low: Option<i32>,
    high: Option<i32>,
}

impl MapRange {
    fn contains(self, value: i32) -> bool {
        if self == Self::default() {
            return true;
        }
        value > 0
            && self.low.is_none_or(|low| value >= low)
            && self.high.is_none_or(|high| value <= high)
    }
}

/// The three ranges of the filter popup as sliders with two handles; a handle
/// at the end of its scale sets no bound (`RangeSlider.tsx`).
pub(super) fn range_sliders(ranges: [MapRange; 3], cx: &mut App) -> [Entity<SliderState>; 3] {
    let mut bounds = RANGES.iter();
    ranges.map(|range| {
        let max = bounds.next().map_or(0, |(_, max)| *max);
        cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(max as f32)
                .step(1.)
                .default_value(range.on_scale(max))
        })
    })
}

impl MapRange {
    fn on_scale(self, max: i32) -> SliderValue {
        let high = self.high.unwrap_or(max).clamp(0, max);
        SliderValue::Range(self.low.unwrap_or(0).clamp(0, high) as f32, high as f32)
    }

    fn from_scale(value: SliderValue, max: i32) -> Self {
        let (low, high) = match value {
            SliderValue::Range(low, high) => (low.round() as i32, high.round() as i32),
            SliderValue::Single(high) => (0, high.round() as i32),
        };
        Self {
            low: (low > 0).then_some(low),
            high: (high < max).then_some(high),
        }
    }

    /// "20 km to 40 km", or nothing without a bound.
    fn readout(self, unit: impl Fn(i32) -> String) -> Option<String> {
        match (self.low, self.high) {
            (None, None) => None,
            (Some(low), Some(high)) if low == high => Some(unit(low)),
            (Some(low), None) => Some(t_args("common.rangeFrom", &[("low", &unit(low))])),
            (None, Some(high)) => Some(t_args("common.rangeUpTo", &[("high", &unit(high))])),
            (Some(low), Some(high)) => Some(t_args(
                "common.rangeBetween",
                &[("low", &unit(low)), ("high", &unit(high))],
            )),
        }
    }
}

impl MapFilters {
    fn from_json(value: Value) -> Self {
        let range = |key: &str| {
            let parse = |bound: &str| {
                value[key][bound]
                    .as_i64()
                    .and_then(|n| i32::try_from(n).ok())
            };
            MapRange {
                low: parse("low"),
                high: parse("high"),
            }
        };
        Self {
            map_search: value["mapSearch"].as_str().unwrap_or_default().to_owned(),
            width_km: range("widthKm"),
            height_km: range("heightKm"),
            player_count: range("playerCount"),
            ranked_filter: match value["rankedFilter"].as_str() {
                Some("ranked") => Ranking::Ranked,
                Some("unranked") => Ranking::Unranked,
                _ => Ranking::All,
            },
            map_tab: if value["mapTab"].as_str() == Some("favorites") {
                MapTab::Favorites
            } else {
                MapTab::All
            },
        }
    }

    fn to_json(&self) -> String {
        let range = |range: MapRange| json!({ "low": range.low, "high": range.high });
        json!({
            "mapSearch": self.map_search,
            "widthKm": range(self.width_km),
            "heightKm": range(self.height_km),
            "playerCount": range(self.player_count),
            "rankedFilter": match self.ranked_filter { Ranking::All => "all", Ranking::Ranked => "ranked", Ranking::Unranked => "unranked" },
            "mapTab": if self.map_tab == MapTab::Favorites { "favorites" } else { "all" },
        }).to_string()
    }

    fn matches_keys(
        &self,
        map: &HostMap,
        title_lower: &str,
        folder_lower: &str,
        query: &str,
    ) -> bool {
        let (players, width, height) = map.meta.unwrap_or_default();
        (title_lower.contains(query) || folder_lower.contains(query))
            && self.player_count.contains(players)
            && self.width_km.contains(maps::rounded_kilometres(width))
            && self.height_km.contains(maps::rounded_kilometres(height))
            && (self.ranked_filter == Ranking::All
                || map.ranked == (self.ranked_filter == Ranking::Ranked))
    }

    #[cfg(test)]
    fn matches(&self, map: &HostMap, query: &str) -> bool {
        self.matches_keys(
            map,
            &map.title.to_lowercase(),
            &map.folder.to_lowercase(),
            query,
        )
    }

    fn active(&self) -> usize {
        [self.width_km, self.height_km, self.player_count]
            .into_iter()
            .filter(|range| *range != MapRange::default())
            .count()
            + usize::from(self.ranked_filter != Ranking::All)
    }
}

pub(super) struct MapSelection {
    filters: MapFilters,
    available: Vec<usize>,
    favorites: Vec<usize>,
    chosen: Option<usize>,
}

impl MapSelection {
    pub(super) fn chosen_map<'a>(&self, catalog: &'a [CatalogEntry]) -> Option<&'a HostMap> {
        self.chosen
            .and_then(|index| catalog.get(index))
            .map(|entry| &entry.map)
    }

    pub(super) fn chosen_folder<'a>(&self, catalog: &'a [CatalogEntry]) -> Option<&'a str> {
        self.chosen_map(catalog).map(|map| map.folder.as_str())
    }
}

impl HostEditor {
    fn read_map_filters(&self, cx: &App) -> MapFilters {
        let range = |index: usize| {
            MapRange::from_scale(self.map_ranges[index].read(cx).value(), RANGES[index].1)
        };
        MapFilters {
            map_search: self.search.read(cx).value().to_string(),
            width_km: range(0),
            height_km: range(1),
            player_count: range(2),
            ..self.filters.clone()
        }
    }

    pub(super) fn remember_filters(&self, cx: &App) -> Option<HostFilters> {
        let memory = self
            .core
            .read(cx)
            .read(|state| state.settings.general.filter_memory);
        if memory == FilterMemory::Never {
            return None;
        }
        let filters = HostFilters {
            maps: self.read_map_filters(cx),
            mod_search: self.mods.read(cx).search_text(cx),
        };
        if memory == FilterMemory::Restart {
            self.core
                .read(cx)
                .dispatch(SettingsCommand::PatchRememberedFilters {
                    changes: [
                        (MAP_FILTERS.into(), Some(filters.maps.to_json())),
                        (
                            MOD_SEARCH.into(),
                            Some(Value::String(filters.mod_search.clone()).to_string()),
                        ),
                    ]
                    .into(),
                });
        }
        Some(filters)
    }

    fn toggle_favorite(&self, folder: &str, cx: &App) {
        let member = self.core.read(cx).read(|state| {
            !state
                .settings
                .browsing
                .favorite_maps
                .iter()
                .any(|map| map.eq_ignore_ascii_case(folder))
        });
        self.core.read(cx).dispatch(SettingsCommand::SetListMember {
            list: PreferenceList::FavoriteMaps,
            value: folder.into(),
            member,
        });
    }

    pub(super) fn map_selection(&self, cx: &App) -> MapSelection {
        let filters = self.read_map_filters(cx);
        let query = filters.map_search.trim().to_lowercase();
        let mut available = Vec::new();
        let mut favorites = Vec::new();
        for (index, entry) in self.catalog.iter().enumerate() {
            if !filters.matches_keys(&entry.map, &entry.title_lower, &entry.folder_lower, &query) {
                continue;
            }
            available.push(index);
            if self.favorites.contains(&entry.folder_lower) {
                favorites.push(index);
            }
        }
        let chosen = available
            .iter()
            .copied()
            .find(|&index| {
                self.catalog[index]
                    .map
                    .folder
                    .eq_ignore_ascii_case(&self.map)
            })
            .or_else(|| {
                (filters.map_tab == MapTab::Favorites)
                    .then(|| favorites.first().copied())
                    .flatten()
            })
            .or_else(|| available.first().copied());
        MapSelection {
            filters,
            available,
            favorites,
            chosen,
        }
    }

    pub(super) fn maps(&self, selection: MapSelection, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let MapSelection {
            filters,
            available,
            favorites,
            chosen,
        } = selection;
        let total = available.len();
        let stars = favorites.len();
        let entries = if filters.map_tab == MapTab::All {
            available
        } else {
            favorites
        };
        let shown = entries.len();
        let random_entries = entries.clone();
        let uef = colors.color("faction-uef");
        let view = cx.weak_entity();
        let active = filters.active();
        dialog::host_column(&colors)
            .h_full()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .child(dialog::column_title("lobby.host.map", "maps", &colors))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.muted)
                            .child(crate::i18n::t_count("lobby.host.mapCount", shown as i64)),
                    ),
            )
            .child(
                dialog::host_tabs("host-map-tabs", "lobby.host.map", &colors).children(
                    MAP_TABS
                        .into_iter()
                        .zip([total, stars])
                        .enumerate()
                        .map(|(index, ((tab, key), count))| {
                            let focus = self.map_tab_focus.clone();
                            dialog::host_tab(
                                key,
                                t_args(key, &[("count", &count.to_string())]),
                                filters.map_tab == tab,
                                &focus[index],
                                &colors,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.filters.map_tab = tab;
                                cx.notify();
                            }))
                            .on_key_down(cx.listener(
                                move |this, event: &KeyDownEvent, window, cx| {
                                    let Some(next) = tab_key_target(event, index, MAP_TABS.len())
                                    else {
                                        return;
                                    };
                                    focus[next].focus(window, cx);
                                    this.filters.map_tab = MAP_TABS[next].0;
                                    cx.notify();
                                    cx.stop_propagation();
                                },
                            ))
                        }),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .child(div().min_w_0().flex_1().child(dialog::host_search(
                        &self.search,
                        "lobby.host.searchMapsAria",
                        &colors,
                    )))
                    .child(
                        Popover::new("host-map-filters")
                            .anchor(Anchor::TopRight)
                            .offset(px(6.))
                            .p(px(12.))
                            .rounded(colors.radius("lg"))
                            .open(self.filters_open)
                            .on_open_change(cx.listener(|this, open: &bool, _, cx| {
                                this.filters_open = *open;
                                cx.notify();
                            }))
                            .trigger(
                                dialog::host_menu_button(
                                    "host-map-filter",
                                    "lobby.host.filter",
                                    "filter",
                                    active,
                                    &colors,
                                )
                                .aria_expanded(self.filters_open),
                            )
                            .content(move |_, _, cx| {
                                view.update(cx, |editor, cx| editor.map_filter_controls(cx))
                                    .unwrap_or_else(|_| div())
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
                    .border_1()
                    .border_color(colors.border)
                    .rounded(colors.radius("md"))
                    .bg(colors.bg)
                    .when(shown == 0, |node| {
                        node.child(
                            div()
                                .p(px(18.))
                                .text_center()
                                .text_size(px(12.))
                                .text_color(colors.subtle)
                                .child(t(
                                    if filters.map_tab == MapTab::Favorites
                                        && self.favorites.is_empty()
                                    {
                                        "lobby.host.noFavoriteMaps"
                                    } else {
                                        "lobby.host.noMaps"
                                    },
                                )),
                        )
                    })
                    .when(shown > 0, |node| {
                        let colors = colors.clone();
                        node.child(
                            div()
                                .id("host-available-maps")
                                .role(Role::ListBox)
                                .aria_label(crate::i18n::label("lobby.host.availableMaps"))
                                .flex_1()
                                .min_h_0()
                                .flex()
                                .flex_col()
                                .child(crate::scrollbars::uniform(
                                    uniform_list(
                                        "host-map-rows",
                                        shown,
                                        cx.processor(move |this, range: Range<usize>, _, cx| {
                                            range
                                                .filter_map(|index| {
                                                    let catalog_index = *entries.get(index)?;
                                                    let entry = this.catalog.get(catalog_index)?;
                                                    let map = &entry.map;
                                                    let folder = map.folder.clone();
                                                    let member =
                                                        this.favorites.contains(&entry.folder_lower);
                                                    let selected = chosen == Some(catalog_index);
                                                    let star = t_args(
                                                        if member {
                                                            "lobby.host.unfavorite"
                                                        } else {
                                                            "lobby.host.favorite"
                                                        },
                                                        &[("name", &map.title)],
                                                    );
                                                    let select_folder = folder.clone();
                                                    let metadata = map_metadata(map);
                                                    let (accent, hover) = (
 colors.accent,
 if selected { colors.surface_raised } else { colors.surface_hover },
 );
                                                    Some(
                                                        div()
                                                            .id(("host-map-row", index))
                                                            .w_full()
                                                            .h(px(34.))
                                                            .bg(if selected {
                                                                colors.surface_raised
                                                            } else {
                                                                colors.bg
                                                            })
                                                            .border_b_1()
                                                            .border_color(colors.border)
                                                            .relative()
                                                            .flex()
                                                            .items_center()
                                                            .hover(move |style| style.bg(hover))
                                                            .when(selected, |row| {
                                                                row.child(dialog::chosen_edge(&colors))
                                                            })
                                                            .child(
                                                                div()
                                                                    .id(("host-map", index))
                                                                    .role(Role::ListBoxOption)
                                                                    .aria_label(map.title.clone())
                                                                    .aria_selected(selected)
                                                                    .tab_index(0)
                                                                    .h(px(33.))
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .pl(px(10.))
                                                                    .pr(px(4.))
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap(px(8.))
                                                                    .cursor_pointer()
                                                                    .focus_visible(move |style| {
                                                                        style.border_1().border_color(accent)
                                                                    })
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .min_w_0()
                                                                            .truncate()
                                                                            .text_size(px(12.))
                                                                            .font_weight(FontWeight(550.))
                                                                            .child(map.title.clone()),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .flex_none()
                                                                            .text_size(px(11.))
                                                                            .text_color(colors.muted)
                                                                            .child(metadata),
                                                                    )
                                                                    .on_key_down(cx.listener({
                                                                        let folder = folder.clone();
                                                                        move |this, event: &KeyDownEvent, _, cx| {
                                                                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                                                                this.map.clone_from(&folder);
                                                                                cx.notify();
                                                                                cx.stop_propagation();
                                                                            }
                                                                        }
                                                                    }))
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        this.map.clone_from(
                                                                            &select_folder,
                                                                        );
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                            )
                                                            .child(
                                                                crate::controls::button((
                                                                    "host-map-star",
                                                                    index,
                                                                ))
                                                                .ghost()
                                                                .h(px(28.))
                                                                .w(px(28.))
                                                                .p_0()
                                                                .mr(px(6.))
                                                                .rounded(colors.radius("sm"))
                                                                .icon(
                                                                    crate::theme::star(member)
                                                                        .size(px(13.))
                                                                        .text_color(if member {
                                                                            colors.color("rating")
                                                                        } else {
                                                                            colors.subtle
                                                                        }),
                                                                )
                                                                .tooltip(star)
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        this.toggle_favorite(
                                                                            &folder, cx,
                                                                        )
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
                                )
                                .with_gutter()),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(6.))
                    .child(
                        dialog::host_action("host-random-map", "lobby.host.randomMap", Some(crate::theme::icon("refresh").size(px(14.))))
                            .tooltip(crate::i18n::label("lobby.host.randomTitle"))
                            .disabled(shown == 0)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let Some(index) = random_entries.get(
                                    RandomState::new().hash_one(0) as usize
                                        % random_entries.len().max(1),
                                ) else {
                                    return;
                                };
                                if let Some(entry) = this.catalog.get(*index) {
                                    this.map.clone_from(&entry.map.folder);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        dialog::host_action(
                            "host-generate-map",
                            "lobby.host.generateMap",
                            Some(crate::theme::icon("plus").size(px(14.)).text_color(uef)),
                        )
                            .child(
                                div()
                                    .flex_none()
                                    .px(px(6.))
                                    .py(px(1.))
                                    .rounded(colors.radius("pill"))
                                    .bg(uef.opacity(0.15))
                                    .border_1()
                                    .border_color(uef.opacity(0.35))
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(uef)
                                    .child("Neroxis"),
                            )
                            .tooltip(crate::i18n::label("lobby.host.generateTitle"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.open_generator(window, cx)),
                            ),
                    ),
            )
    }

    fn map_filter_controls(&self, cx: &mut Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        let filters = self.read_map_filters(cx);
        let view = cx.weak_entity();
        let label = |key: &str| {
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.subtle)
                .child(t(key).to_uppercase())
        };
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .w(px(234.))
            .children(
                self.map_ranges
                    .iter()
                    .zip(RANGES)
                    .zip([filters.width_km, filters.height_km, filters.player_count])
                    .enumerate()
                    .map(|(index, ((slider, (key, _)), range))| {
                        let readout = range.readout(|value| {
                            if index < 2 {
                                t_args("common.kilometres", &[("size", &value.to_string())])
                            } else {
                                value.to_string()
                            }
                        });
                        let unbounded = readout.is_none();
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .flex()
                                    .items_baseline()
                                    .justify_between()
                                    .gap(px(8.))
                                    .child(label(key))
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if unbounded {
                                                colors.subtle
                                            } else {
                                                colors.text
                                            })
                                            .child(readout.unwrap_or_else(|| t("common.any"))),
                                    ),
                            )
                            .child(div().h(px(34.)).mx(px(4.)).flex().items_center().child(
                                crate::views::replays::slider::ReplaySlider {
                                    state: slider.clone(),
                                    label: t(key),
                                    unbounded,
                                },
                            ))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(label("lobby.host.filterRanked"))
                    .child(crate::views::settings::filling_segmented_control(
                        "host-rated-filter",
                        t("lobby.host.filterRanked"),
                        RANKING.map(|(ranking, key)| (ranking, t(key))).into(),
                        self.filters.ranked_filter,
                        move |ranked, _, cx| {
                            let _ = view.update(cx, |this, cx| {
                                this.filters.ranked_filter = ranked;
                                cx.notify();
                            });
                        },
                        &colors,
                    )),
            )
            .child(
                crate::controls::button("reset-host-map-filters")
                    .h(px(28.))
                    .rounded(colors.radius("sm"))
                    .bg(colors.surface_raised)
                    .disabled(filters.active() == 0)
                    .accessibility_label(crate::i18n::label("lobby.host.filterReset"))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight(550.))
                            .child(t("lobby.host.filterReset")),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.reset_map_filters(window, cx);
                        cx.notify();
                    })),
            )
    }

    /// The sliders and the ranked choice back to any map; the search stays.
    fn reset_map_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filters.ranked_filter = Ranking::All;
        for (slider, (_, max)) in self.map_ranges.iter().zip(RANGES) {
            slider.update(cx, |state, cx| {
                state.set_value(MapRange::default().on_scale(max), window, cx)
            });
        }
    }

    fn open_generator(&self, window: &mut Window, cx: &mut Context<Self>) {
        let host = cx.weak_entity();
        let on_generated: crate::views::maps::generator::OnGenerated =
            std::rc::Rc::new(move |maps, window, cx| {
                let Some(first) = maps.into_iter().next() else {
                    return;
                };
                let _ = host.update(cx, |editor, cx| {
                    editor.uncatalogued = Some(first.clone());
                    editor.map.clone_from(&first);
                    editor.filters = MapFilters::default();
                    editor.reset_map_filters(window, cx);
                    editor
                        .search
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    editor.refresh(&StateChanged([Slice::Maps].into()), cx);
                    editor.core.read(cx).dispatch(MapsCommand::LoadInstalled);
                });
            });
        crate::views::maps::generator::open(self.core.clone(), Some(on_generated), window, cx);
    }

    pub(super) fn map_details(
        &mut self,
        map: Option<HostMap>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let title = dialog::column_title("lobby.host.selectedMap", "info", &colors);
        let preview_size = (width - 48.).clamp(100., 260.);
        let mut column = crate::scrollbars::panel(
            div()
                .id("host-map-details-body")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .gap(colors.space(3))
                .px(px(10.))
                .pt(px(16.))
                .pb(px(10.))
                .bg(colors.bg)
                .rounded(colors.radius("md"))
                .border_1()
                .border_color(colors.border),
            None,
        );
        let Some(map) = map else {
            return dialog::host_column(&colors).h_full().child(title).child(
                column
                    .child(
                        div()
                            .size(px(preview_size))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(colors.bg)
                            .rounded(colors.radius("md"))
                            .border_1()
                            .border_color(colors.border)
                            .child(
                                crate::theme::icon("maps")
                                    .size(px(32.))
                                    .text_color(colors.muted),
                            ),
                    )
                    .child(crate::i18n::label("lobby.host.selectMap")),
            );
        };
        let art = self
            .art
            .image(&self.core, &self.map_index, &map.folder, true, cx);
        let copy_title = map.title.clone();
        let copied = self.copied_map.as_ref() == Some(&map.folder);
        let copy_folder = map.folder.clone();
        let zoom_map = map.clone();
        let delete_map = map.clone();
        let generated_folder = map.folder.clone();
        let can_generate = is_generated_map(&map.folder) && !map.installed;
        let (installing, generating) = self.core.read(cx).read(|state| {
            (
                matches!(
                    state.maps.install_status,
                    MapInstallStatus::Installing { .. }
                ),
                state.map_generator.status.is_busy(),
            )
        });
        let name_row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(6.))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(14.))
                    .font_weight(FontWeight(650.))
                    .child(map.title.clone()),
            )
            .child(
                crate::controls::button("copy-host-map-name")
                    .ghost()
                    .flex_none()
                    .h(px(21.))
                    .w(px(21.))
                    .p_0()
                    .rounded(colors.radius("sm"))
                    .icon(
                        crate::theme::icon(if copied { "check" } else { "copy" })
                            .size(px(13.))
                            .text_color(colors.muted),
                    )
                    .tooltip(crate::i18n::label(if copied {
                        "lobby.host.mapTitleCopied"
                    } else {
                        "lobby.host.copyMapTitle"
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy_title.clone()));
                        this.copied_map = Some(copy_folder.clone());
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex_none()
                    .ml_auto()
                    .px(px(6.))
                    .py(px(2.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .rounded(colors.radius("sm"))
                    .border_1()
                    .border_color(if map.ranked { colors.ok } else { colors.error }.opacity(0.35))
                    .bg(if map.ranked { colors.ok } else { colors.error }.opacity(0.12))
                    .text_color(colors.color(if map.ranked { "ok-text" } else { "error-text" }))
                    .child(
                        t(if map.ranked {
                            "maps.view.ranked"
                        } else {
                            "maps.view.unranked"
                        })
                        .to_uppercase(),
                    ),
            );
        let generate = can_generate.then(|| {
            let label = t(if generating {
                "lobby.details.generatingMap"
            } else {
                "lobby.details.generateMap"
            });
            crate::controls::button("host-regenerate-map")
                .h(px(28.))
                .px(px(9.))
                .rounded(colors.radius("sm"))
                .bg(colors.bg)
                .border_color(colors.border)
                .disabled(generating)
                .accessibility_label(label.clone())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .child(
                            crate::theme::icon(if generating { "refresh" } else { "plus" })
                                .size(px(13.)),
                        )
                        .child(label),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    crate::views::maps::generator::start_run(
                        &this.core,
                        MapGeneratorCommand::GenerateNamed {
                            map_name: generated_folder.clone(),
                        },
                        cx,
                    );
                }))
        });
        let facts = crate::views::maps::generator::description_rows(&map.description);
        column = column
            .child(
                div()
                    .id("enlarge-host-map")
                    .relative()
                    .role(Role::Button)
                    .aria_label(t_args("maps.preview.enlarge", &[("name", &map.title)]))
                    .tab_index(0)
                    .size(px(preview_size))
                    .mx_auto()
                    .flex_none()
                    .bg(colors.bg)
                    .overflow_hidden()
                    .rounded(colors.radius("md"))
                    .cursor_pointer()
                    .border_1()
                    .border_color(colors.border)
                    .focus_visible(|s| s.border_color(colors.accent))
                    .child(art)
                    // Occluded: while it is disabled a click on it would
                    // otherwise open the picture it lies on.
                    .children(generate.map(|button| {
                        div()
                            .occlude()
                            .absolute()
                            .right(px(8.))
                            .bottom(px(8.))
                            .child(button)
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_map_zoom(&zoom_map, window, cx)
                    }))
                    .on_key_down(cx.listener({
                        let map = map.clone();
                        move |this, event: &KeyDownEvent, window, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                this.open_map_zoom(&map, window, cx);
                                cx.stop_propagation();
                            }
                        }
                    })),
            )
            .child(name_row)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_col()
                    .px(px(6.))
                    .gap(px(3.))
                    .child({
                        let players = map.meta.map_or(0, |(players, _, _)| players);
                        detail(
                            "lobby.browser.players",
                            if players > 0 {
                                players.to_string()
                            } else {
                                t("common.notAvailable")
                            },
                            cx,
                        )
                    })
                    .child(detail(
                        "lobby.browser.mapSize",
                        map.meta
                            .and_then(|(_, width, height)| maps::dimensions(width, height))
                            .unwrap_or_else(|| t("common.notAvailable")),
                        cx,
                    ))
                    .when(map.version.is_some() || map.author.is_some(), |facts| {
                        facts
                            .child(detail(
                                "lobby.host.mapAuthor",
                                map.author
                                    .unwrap_or_else(|| t("lobby.host.mapAuthorUnknown")),
                                cx,
                            ))
                            .child(detail(
                                "lobby.host.mapVersion",
                                map.version.unwrap_or_else(|| t("common.notAvailable")),
                                cx,
                            ))
                    }),
            )
            .when(!facts.is_empty(), |column| {
                column.child(
                    div()
                        .flex()
                        .flex_none()
                        .flex_col()
                        .mx(px(6.))
                        .gap(px(3.))
                        .pt(px(6.))
                        .border_t_1()
                        .border_color(colors.border)
                        .children(
                            facts
                                .iter()
                                .map(|(label, value)| fact(label.clone(), value.clone(), cx)),
                        ),
                )
            })
            .when(facts.is_empty() && !map.description.is_empty(), |column| {
                column.child(
                    div()
                        .flex_none()
                        .px(px(6.))
                        .text_size(px(11.5))
                        .line_height(relative(1.45))
                        .text_color(colors.muted)
                        .child(map.description),
                )
            })
            .when(map.installed, |column| {
                let error = colors.error;
                column.child(
                    div().flex().flex_none().px(px(6.)).child(
                        crate::controls::button("host-delete-map")
                            .custom(tinted(error, 0., 0.14, colors.color("error-text"), cx))
                            .h(px(26.))
                            .px(px(8.))
                            .rounded(colors.radius("sm"))
                            .border_1()
                            .border_color(error.opacity(0.35))
                            .disabled(installing)
                            .accessibility_label(crate::i18n::label("lobby.host.deleteMap"))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::NORMAL)
                                    .child(crate::theme::icon("trash").size(px(13.)))
                                    .child(t("lobby.host.deleteMap")),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.confirm_delete(&delete_map, window, cx)
                            })),
                    ),
                )
            });
        dialog::host_column(&colors)
            .h_full()
            .child(title)
            .child(column)
    }

    fn open_map_zoom(&mut self, map: &HostMap, window: &mut Window, cx: &mut Context<Self>) {
        use crate::views::map_zoom::{zoomable, ZoomState};
        let view = cx.weak_entity();
        let map = map.clone();
        let zoom = cx.new(|cx| ZoomState::new(map.title.clone(), cx));
        let copied = std::rc::Rc::new(std::cell::Cell::new(false));
        // The web's `MapPreviewDialog`: the map's name with its copy button,
        // the size and players under it, and the square picture.
        window.open_dialog(cx, move |dialog, window, cx| {
            let side = crate::views::map_zoom::preview_side(window, false);
            let possible = view.update(cx, |editor, cx| {
                let art = editor
                    .art
                    .image(&editor.core, &editor.map_index, &map.folder, true, cx);
                let source = maps::large_preview_copy(
                    &editor.core,
                    &map.folder,
                    editor.map_index.find(&map.folder),
                    cx,
                );
                let open = crate::views::map_3d::view_button(
                    "host-map-zoom-3d",
                    &editor.core,
                    &map.folder,
                    &map.title,
                    cx,
                );
                zoomable(&zoom, art, source, px(side), cx)
                    .children(open.map(|open| div().flex().justify_end().child(open)))
            });
            let copy_text = map.title.clone();
            let mark = copied.clone();
            let copy = crate::views::map_zoom::copy_name_button(
                "host-map-zoom-copy",
                copied.get(),
                false,
                cx,
            )
            .on_click(move |_, window, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
                mark.set(true);
                window.refresh();
            });
            let meta = map_metadata(&map);
            let meta = if meta.is_empty() {
                t("lobby.host.playersUnstated")
            } else {
                meta
            };
            crate::views::map_zoom::preview_frame(dialog, side, cx).child(
                div()
                    .flex()
                    .flex_col()
                    .gap(tokens(cx).space(2))
                    .w(px(side))
                    .max_w_full()
                    .child(crate::views::map_zoom::preview_header(
                        map.title.clone(),
                        Some(copy),
                        Some(meta.into_any_element()),
                        cx,
                    ))
                    .children(possible.ok()),
            )
        });
    }

    fn confirm_delete(&self, map: &HostMap, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        let map = map.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            let gap = tokens(cx).space(2);
            let view = view.clone();
            let folder = map.folder.clone();
            dialog
                .centered()
                .title(t("maps.vault.uninstallTitle"))
                .width(px(400.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(gap)
                        .child(t_args("maps.vault.uninstallBody", &[("map", &map.title)]))
                        .child(actions(
                            gap,
                            button("cancel-delete-host-map", "common.cancel")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                            button("confirm-delete-host-map", "maps.vault.uninstallConfirm")
                                .danger()
                                .on_click(move |_, window, cx| {
                                    let _ = view.update(cx, |editor, cx| {
                                        if editor.uncatalogued.as_ref().is_some_and(|current| {
                                            current.eq_ignore_ascii_case(&folder)
                                        }) && !is_generated_map(&folder)
                                        {
                                            editor.uncatalogued = None;
                                        }
                                        editor.core.read(cx).dispatch(MapsCommand::UninstallMap {
                                            folder_name: folder.clone(),
                                        });
                                    });
                                    window.close_dialog(cx);
                                }),
                        )),
                )
        });
    }
}

fn map_metadata(map: &HostMap) -> String {
    let (players, width, height) = map.meta.unwrap_or_default();
    let parts: Vec<_> = (players > 0)
        .then(|| crate::i18n::t_count("lobby.host.mapPlayersShort", i64::from(players)))
        .into_iter()
        .chain(maps::dimensions(width, height))
        .collect();
    if parts.is_empty() {
        t("lobby.host.playersUnstated")
    } else {
        parts.join(" · ")
    }
}

/// A button in a colour of its own: its tint at rest and under the pointer.
fn tinted(color: Hsla, rest: f32, hover: f32, text: Hsla, cx: &App) -> ButtonCustomVariant {
    ButtonCustomVariant::new(cx)
        .color(color.opacity(rest))
        .foreground(text)
        .hover(color.opacity(hover))
        .active(color.opacity(hover))
}

fn detail(label: &str, value: String, cx: &App) -> Div {
    fact(t(label), value, cx)
}

fn fact(label: String, value: String, cx: &App) -> Div {
    div()
        .flex()
        .justify_between()
        .items_baseline()
        .gap(px(10.))
        .child(
            div()
                .flex_none()
                .text_size(px(11.))
                .text_color(tokens(cx).muted)
                .child(label),
        )
        .child(
            div()
                .min_w_0()
                .text_right()
                .text_size(px(11.5))
                .font_weight(FontWeight(550.))
                .child(value),
        )
}

#[cfg(test)]
use std::prelude::rust_2021::test;

#[cfg(test)]
#[test]
fn host_map_ranges_are_inclusive_and_unknown_sizes_require_unbounded_filters() {
    let range = MapRange {
        low: Some(10),
        high: Some(20),
    };
    assert!(range.contains(10));
    assert!(range.contains(20));
    assert!(!range.contains(9));
    assert!(!range.contains(21));
    assert!(!range.contains(0));
    assert!(MapRange::default().contains(0));

    assert_eq!(MapRange::from_scale(range.on_scale(80), 80), range);
    assert_eq!(
        MapRange::from_scale(MapRange::default().on_scale(80), 80),
        MapRange::default()
    );

    let map = HostMap {
        folder: "test_map.v0001".into(),
        title: "Test Map".into(),
        meta: Some((8, 512, 1024)),
        description: String::new(),
        author: None,
        version: None,
        ranked: true,
        installed: true,
    };
    let filters = MapFilters {
        width_km: range,
        height_km: MapRange {
            low: None,
            high: Some(20),
        },
        player_count: MapRange {
            low: Some(8),
            high: None,
        },
        ranked_filter: Ranking::Ranked,
        ..Default::default()
    };
    assert_eq!(filters.active(), 4);
    assert!(filters.matches(&map, "test_map"));
    assert!(!filters.matches(
        &HostMap {
            ranked: false,
            ..map
        },
        "test_map"
    ));
}
