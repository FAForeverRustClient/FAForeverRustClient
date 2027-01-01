use crate::menu::AccessibleMenu;
use std::collections::HashMap;
use std::rc::Rc;

use faf_domain::protocol::vault_query::MapSortField;
use faf_domain::state::maps::base_folder_name;
use gpui_kit::base::slider::SliderState;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::slider::{SliderEvent, SliderValue};
use gpui_kit::component::Sizable;
use gpui_kit::prelude::FluentBuilder;
use serde_json::{json, Value};

use super::*;
use crate::views::date_input;
use crate::views::replays::slider::{RangeField, ReplaySlider, Scale};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Preset {
    Featured,
    Favorites,
    Mine,
    All,
    Rating,
    Newest,
    Played,
    Ranked,
    Custom,
    BuiltIn,
}

const VAULT_PRESETS: [Preset; 7] = [
    Preset::Featured,
    Preset::Favorites,
    Preset::Mine,
    Preset::All,
    Preset::Rating,
    Preset::Newest,
    Preset::Played,
];
const INSTALLED_PRESETS: [Preset; 5] = [
    Preset::All,
    Preset::Favorites,
    Preset::Ranked,
    Preset::Custom,
    Preset::BuiltIn,
];

impl Preset {
    pub fn parse(value: &str) -> Self {
        VAULT_PRESETS
            .into_iter()
            .chain(INSTALLED_PRESETS)
            .find(|preset| preset.value() == value)
            .unwrap_or(Self::Featured)
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Featured => "maps.view.preset.recommended",
            Self::Favorites => "maps.view.preset.favorites",
            Self::Mine => "maps.view.preset.mine",
            Self::All => "maps.view.preset.all",
            Self::Rating => "maps.view.preset.rating",
            Self::Newest => "maps.view.preset.newest",
            Self::Played => "maps.view.preset.played",
            Self::Ranked => "maps.view.ranked",
            Self::Custom => "maps.view.preset.custom",
            Self::BuiltIn => "maps.view.preset.builtin",
        }
    }

    pub fn value(self) -> &'static str {
        match self {
            Self::Featured => "recommended",
            Self::Favorites => "favorites",
            Self::Mine => "mine",
            Self::All => "all",
            Self::Rating => "rating",
            Self::Newest => "newest",
            Self::Played => "played",
            Self::Ranked => "ranked",
            Self::Custom => "custom",
            Self::BuiltIn => "builtin",
        }
    }

    // Older saved categories also encoded the initial sort order.
    fn scope(self) -> Self {
        match self {
            Self::Rating | Self::Newest | Self::Played | Self::Ranked => Self::All,
            _ => self,
        }
    }

    fn sort(self) -> Sort {
        match self {
            Self::Newest | Self::Mine => Sort::Newest,
            Self::Played => Sort::Played,
            Self::All => Sort::Name,
            _ => Sort::Rating,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Sort {
    Rating,
    Newest,
    Played,
    Name,
    Size,
    Downloaded,
    Players,
}

const VAULT_SORTS: [Sort; 6] = [
    Sort::Rating,
    Sort::Newest,
    Sort::Played,
    Sort::Name,
    Sort::Size,
    Sort::Downloaded,
];
const INSTALLED_SORTS: [Sort; 6] = [
    Sort::Name,
    Sort::Size,
    Sort::Players,
    Sort::Newest,
    Sort::Rating,
    Sort::Downloaded,
];

impl Sort {
    pub fn parse(value: &str) -> Option<Self> {
        VAULT_SORTS
            .into_iter()
            .chain(INSTALLED_SORTS)
            .find(|sort| sort.value() == value)
    }

    pub fn value(self) -> &'static str {
        match self {
            Self::Rating => "rating",
            Self::Newest => "newest",
            Self::Played => "played",
            Self::Name => "name",
            Self::Size => "size",
            Self::Downloaded => "downloaded",
            Self::Players => "players",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Rating => "maps.view.preset.rating",
            Self::Newest => "maps.view.preset.newest",
            Self::Played => "maps.view.preset.played",
            Self::Name => "maps.view.sort.name",
            Self::Size => "maps.view.sort.size",
            Self::Downloaded => "maps.view.sort.downloaded",
            Self::Players => "maps.view.sort.players",
        }
    }

    fn field(self) -> MapSortField {
        match self {
            Self::Newest => MapSortField::Newest,
            Self::Played => MapSortField::Played,
            Self::Name => MapSortField::Name,
            Self::Size => MapSortField::Size,
            _ => MapSortField::Rating,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Installation {
    #[default]
    Any,
    Installed,
    Available,
}

impl Installation {
    pub fn matches(self, installed: bool) -> bool {
        match self {
            Self::Any => true,
            Self::Installed => installed,
            Self::Available => !installed,
        }
    }

    pub fn is_any(self) -> bool {
        self == Self::Any
    }
}

#[derive(Clone)]
pub(super) struct Filters {
    pub preset: Preset,
    pub sort: Sort,
    pub install_filter: Installation,
    query: MapVaultQuery,
}

impl Filters {
    /// The map name searched for.
    pub fn search(&self) -> &str {
        &self.query.search
    }

    pub fn vault(preset: Preset) -> Self {
        Self {
            preset,
            sort: preset.sort(),
            install_filter: Installation::Any,
            query: MapVaultQuery::default(),
        }
    }

    pub fn installed() -> Self {
        Self::vault(Preset::All)
    }

    pub fn query(&self, player_id: Option<i32>, page: u32, size: u32) -> MapVaultQuery {
        let own = self.preset == Preset::Mine;
        MapVaultQuery {
            author_id: player_id.filter(|_| own),
            include_hidden: own || self.query.include_hidden,
            recommended: self.preset == Preset::Featured,
            sort_by: self.sort.field(),
            sort_descending: self.sort != Sort::Name,
            page,
            page_size: size,
            ..self.query.clone()
        }
    }

    pub fn restore(&mut self, raw: &str, online: bool) {
        let Ok(value) = serde_json::from_str::<Value>(raw) else {
            return;
        };
        let fields = if online {
            &value
        } else {
            if let Some(preset) = value["preset"].as_str().map(Preset::parse) {
                if INSTALLED_PRESETS.contains(&preset) {
                    self.preset = preset;
                }
            }
            &value["draft"]
        };
        self.restore_fields(fields, online);
        if !online && self.preset == Preset::Ranked {
            self.preset = Preset::All;
            self.query.ranked = Some(true);
        }
    }

    fn restore_fields(&mut self, fields: &Value, online: bool) {
        let text = |key: &str| fields[key].as_str().unwrap_or_default().to_string();
        let int = |key: &str| {
            fields[key]
                .as_i64()
                .and_then(|value| i32::try_from(value).ok())
        };
        let rating = |key: &str| {
            fields[key]
                .as_f64()
                .map(|rating| (rating * 10.).round() as i32)
        };
        self.query.search = text("search");
        self.query.author = text("author");
        self.query.after = text("createdAfter");
        self.query.before = text("createdBefore");
        self.query.include_hidden = fields["showHidden"].as_bool().unwrap_or(false);
        self.query.min_players = int("minimumPlayers");
        self.query.max_players = int("maximumPlayers");
        self.query.min_rating_tenths = rating("minimumRating");
        self.query.max_rating_tenths = rating("maximumRating");
        self.query.width = int("width").unwrap_or_default();
        self.query.height = int("height").unwrap_or_default();
        self.query.ranked = match fields["ranked"].as_str() {
            Some("ranked") => Some(true),
            Some("unranked") => Some(false),
            _ => None,
        };
        if online {
            self.sort = fields["sort"]
                .as_str()
                .and_then(Sort::parse)
                .filter(|sort| VAULT_SORTS.contains(sort))
                .unwrap_or(self.sort);
            self.install_filter = match fields["installFilter"].as_str() {
                Some("installed") => Installation::Installed,
                Some("available") => Installation::Available,
                _ => Installation::Any,
            };
        }
    }

    pub fn encode(&self, online: bool) -> Value {
        let query = &self.query;
        let fields = json!({
            "search": query.search, "author": query.author,
            "sort": self.sort.value(),
            "ranked": match query.ranked { Some(true) => "ranked", Some(false) => "unranked", None => "all" },
            "installFilter": match self.install_filter { Installation::Any => "all", Installation::Installed => "installed", Installation::Available => "available" },
            "createdAfter": query.after, "createdBefore": query.before,
            "showHidden": query.include_hidden,
            "minimumPlayers": query.min_players, "maximumPlayers": query.max_players,
            "minimumRating": query.min_rating_tenths.map(|value| f64::from(value) / 10.),
            "maximumRating": query.max_rating_tenths.map(|value| f64::from(value) / 10.),
            "width": query.width, "height": query.height,
        });
        if online {
            fields
        } else {
            json!({ "draft": fields, "preset": self.preset.value() })
        }
    }

    pub fn from_saved(raw: &str) -> Option<Self> {
        let value = serde_json::from_str::<Value>(raw).ok()?;
        let category = value["category"].as_str()?;
        let preset = VAULT_PRESETS
            .into_iter()
            .find(|preset| preset.value() == category)?;
        (value["version"].as_u64() == Some(1) && value["filters"].is_object()).then(|| {
            let mut filters = Self::vault(preset);
            filters.restore_fields(&value["filters"], true);
            filters
        })
    }

    pub fn installed_results(
        &self,
        installed: &[InstalledMap],
        index: &MapIndex,
        favorites: &HashSet<String>,
    ) -> Vec<InstalledMap> {
        let query = &self.query;
        let name = query.search.to_lowercase();
        let author = query.author.to_lowercase();
        let mut results: Vec<_> = installed
            .iter()
            .filter_map(|map| {
                let meta = index.find(&map.folder_name);
                let official = official_map(&map.folder_name);
                let ranked = meta.map_or(official, |map| map.ranked);
                let by_preset = match self.preset {
                    Preset::Favorites => favorites.contains(&map.folder_name.to_lowercase()),
                    Preset::Ranked => ranked,
                    Preset::Custom => !official,
                    Preset::BuiltIn => official,
                    _ => true,
                };
                let author_matches = author.is_empty()
                    || meta
                        .and_then(|map| map.author.as_deref())
                        .is_some_and(|name| name.to_lowercase().contains(&author));
                let name_matches = name.is_empty()
                    || [
                        &*map.display_name,
                        &*map.folder_name,
                        map.description.as_deref().unwrap_or(""),
                    ]
                    .into_iter()
                    .chain(
                        meta.into_iter()
                            .flat_map(|map| [map.display_name.as_str(), map.description.as_str()]),
                    )
                    .any(|text| text.to_lowercase().contains(&name));
                let players = known(map.max_players, meta.map(|map| map.max_players));
                let width = known(map.width, meta.map(|map| map.width));
                let height = known(map.height, meta.map(|map| map.height));
                let rating_matches =
                    if query.min_rating_tenths.is_some() || query.max_rating_tenths.is_some() {
                        meta.is_some_and(|map| {
                            map.reviews > 0
                                && between(
                                    map.rating_tenths,
                                    query.min_rating_tenths,
                                    query.max_rating_tenths,
                                )
                        })
                    } else {
                        true
                    };
                (by_preset
                    && author_matches
                    && name_matches
                    && rating_matches
                    && query.ranked.is_none_or(|value| value == ranked)
                    && between(players, query.min_players, query.max_players)
                    && (query.width == 0 || query.width == width)
                    && (query.height == 0 || query.height == height))
                    .then(|| {
                        (
                            map,
                            meta,
                            players,
                            i64::from(width) * i64::from(height),
                            map.display_name.to_lowercase(),
                        )
                    })
            })
            .collect();
        results.sort_by(
            |(left, left_meta, left_players, left_size, left_name),
             (right, right_meta, right_players, right_size, right_name)| {
                let order = match self.sort {
                    Sort::Size => right_size.cmp(left_size),
                    Sort::Players => right_players.cmp(left_players),
                    Sort::Newest => right_meta
                        .map(|map| &map.created_at)
                        .cmp(&left_meta.map(|map| &map.created_at)),
                    Sort::Rating => right_meta
                        .map(|map| map.rating_tenths)
                        .cmp(&left_meta.map(|map| map.rating_tenths)),
                    Sort::Downloaded => right.installed_at.cmp(&left.installed_at),
                    _ => std::cmp::Ordering::Equal,
                };
                order.then_with(|| left_name.cmp(right_name))
            },
        );
        results.into_iter().map(|(map, ..)| map.clone()).collect()
    }

    pub fn catalogue_results(
        &self,
        catalogue: &[CatalogueMap],
        index: &MapIndex,
        installed: &[InstalledMap],
        favorites: &HashSet<String>,
        query: &MapVaultQuery,
    ) -> Vec<CatalogueMap> {
        let downloaded = self.sort == Sort::Downloaded;
        let mut dates = HashMap::new();
        if downloaded {
            for map in installed {
                if let Some(record) = index.find(&map.folder_name) {
                    let date = map.installed_at.as_deref().unwrap_or_default();
                    dates
                        .entry(record.version_id)
                        .and_modify(|current: &mut &str| *current = (*current).max(date))
                        .or_insert(date);
                }
            }
        }
        let search = query_text(&query.search);
        let author = query_text(&query.author);
        let mut results: Vec<_> = catalogue
            .iter()
            .filter(|map| {
                (self.preset != Preset::Favorites
                    || favorites.contains(&map.folder_name.to_lowercase()))
                    && (!downloaded || dates.contains_key(&map.version_id))
                    && (query.include_hidden || !map.hidden)
                    && (!query.recommended || downloaded || map.recommended)
            })
            .filter_map(|map| {
                let name = map.display_name.to_lowercase();
                (name.contains(&search)
                    && (query.author.is_empty()
                        || map
                            .author
                            .as_ref()
                            .is_some_and(|name| name.to_lowercase().contains(&author)))
                    && query.author_id.is_none_or(|id| map.author_id == Some(id))
                    && query.ranked.is_none_or(|ranked| map.ranked == ranked)
                    && ((query.min_rating_tenths.is_none() && query.max_rating_tenths.is_none())
                        || (map.reviews > 0
                            && between(
                                map.rating_tenths,
                                query.min_rating_tenths,
                                query.max_rating_tenths,
                            )))
                    && between(map.max_players, query.min_players, query.max_players)
                    && (query.width == 0 || query.width == map.width)
                    && (query.height == 0 || query.height == map.height)
                    && date_matches(&map.created_at, &query.after, &query.before))
                .then(|| {
                    let rating = if self.sort == Sort::Rating {
                        rating_lower_bound(map)
                    } else {
                        0.0
                    };
                    (map, name, rating)
                })
            })
            .collect();
        results.sort_by(
            |(left, left_name, left_rating), (right, right_name, right_rating)| {
                let order = match self.sort {
                    Sort::Rating => right_rating.total_cmp(left_rating),
                    Sort::Newest => right.created_at.cmp(&left.created_at),
                    Sort::Played => right.games_played.cmp(&left.games_played),
                    Sort::Size => right.width.cmp(&left.width),
                    Sort::Downloaded => dates[&right.version_id].cmp(dates[&left.version_id]),
                    _ => std::cmp::Ordering::Equal,
                };
                order.then_with(|| left_name.cmp(right_name)).then_with(|| {
                    base_folder_name(&left.folder_name).cmp(&base_folder_name(&right.folder_name))
                })
            },
        );
        results.into_iter().map(|(map, ..)| map.clone()).collect()
    }
}

fn query_text(text: &str) -> String {
    text.trim()
        .replace(['"', '\\', '*', ';', '(', ')', ',', '\''], "")
        .to_lowercase()
}

fn date_matches(timestamp: &str, after: &str, before: &str) -> bool {
    if after.is_empty() && before.is_empty() {
        return true;
    }
    timestamp.get(..10).is_some_and(|date| {
        (after.is_empty() || date >= after) && (before.is_empty() || date <= before)
    })
}

pub(super) fn known(value: i32, backup: Option<i32>) -> i32 {
    if value > 0 {
        value
    } else {
        backup.unwrap_or_default()
    }
}

fn between(value: i32, min: Option<i32>, max: Option<i32>) -> bool {
    min.is_none_or(|min| value >= min) && max.is_none_or(|max| value <= max)
}

fn rating_lower_bound(map: &VaultMap) -> f64 {
    if map.reviews <= 0 {
        return -1.;
    }
    let count = f64::from(map.reviews);
    let share = (f64::from(map.rating_tenths).clamp(10., 50.) - 10.) / 40.;
    let z = 1.96_f64;
    let spread = z * ((share * (1. - share) + z.powi(2) / (4. * count)) / count).sqrt();
    (share + z.powi(2) / (2. * count) - spread) / (1. + z.powi(2) / count)
}

pub(super) struct FilterForm {
    name: Entity<InputState>,
    author: Entity<InputState>,
    after: Entity<InputState>,
    before: Entity<InputState>,
    min_players: Entity<InputState>,
    max_players: Entity<InputState>,
    min_rating: Entity<InputState>,
    max_rating: Entity<InputState>,
    ranked: Option<bool>,
    installation: Installation,
    show_hidden: bool,
    width: i32,
    height: i32,
}

impl FilterForm {
    pub fn new(value: &Filters, window: &mut Window, cx: &mut App) -> Self {
        let query = &value.query;
        let input = |window: &mut Window, cx: &mut App, key, value: String| {
            vault::input(window, cx, key, value)
        };
        let int = |value: Option<i32>| value.map(|value| value.to_string()).unwrap_or_default();
        let slots = |window: &mut Window, cx: &mut App, value| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("-")
                    .default_value(int(value))
            })
        };
        let rating = |value: Option<i32>| value.map(rating_text).unwrap_or_default();
        Self {
            name: input(window, cx, "maps.view.map", query.search.clone()),
            author: input(window, cx, "maps.view.author", query.author.clone()),
            after: date_input::date_state(&query.after, window, cx),
            before: date_input::date_state(&query.before, window, cx),
            min_players: slots(window, cx, query.min_players),
            max_players: slots(window, cx, query.max_players),
            min_rating: input(
                window,
                cx,
                "lobby.host.minRatingPlaceholder",
                rating(query.min_rating_tenths),
            ),
            max_rating: input(
                window,
                cx,
                "lobby.host.maxRatingPlaceholder",
                rating(query.max_rating_tenths),
            ),
            ranked: query.ranked,
            installation: value.install_filter,
            show_hidden: query.include_hidden,
            width: query.width,
            height: query.height,
        }
    }

    pub fn inputs(&self) -> [&Entity<InputState>; 8] {
        [
            &self.name,
            &self.author,
            &self.after,
            &self.before,
            &self.min_players,
            &self.max_players,
            &self.min_rating,
            &self.max_rating,
        ]
    }

    fn clear(&mut self, window: &mut Window, cx: &mut App) {
        for input in self.inputs() {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
        self.ranked = None;
        self.installation = Installation::Any;
        self.show_hidden = false;
        self.width = 0;
        self.height = 0;
    }

    pub fn restore(&mut self, filters: &Filters, window: &mut Window, cx: &mut App) {
        let query = &filters.query;
        self.ranked = query.ranked;
        self.installation = filters.install_filter;
        self.show_hidden = query.include_hidden;
        self.width = query.width;
        self.height = query.height;
        let number =
            |value: Option<i32>, format: fn(i32) -> String| value.map(format).unwrap_or_default();
        let values = [
            query.search.clone(),
            query.author.clone(),
            crate::datetime::date_field_text(&query.after),
            crate::datetime::date_field_text(&query.before),
            number(query.min_players, |value| value.to_string()),
            number(query.max_players, |value| value.to_string()),
            number(query.min_rating_tenths, rating_text),
            number(query.max_rating_tenths, rating_text),
        ];
        for (input, value) in self.inputs().into_iter().zip(values) {
            input.update(cx, |input, cx| input.set_value(value, window, cx));
        }
    }

    fn valid(&self, cx: &App) -> bool {
        let read = |input: &Entity<InputState>| input.read(cx).value().trim().to_string();
        let dates = |value: &str| {
            let iso = crate::datetime::date_field_value(value);
            (!iso.is_empty()).then_some(iso)
        };
        let slots = |value: &str| value.parse::<i32>().ok().filter(|n| (1..=16).contains(n));
        let ratings = |value: &str| {
            value
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|n| (0.0..=5.0).contains(n))
        };
        optional_range_valid(&read(&self.after), &read(&self.before), dates)
            && optional_range_valid(&read(&self.min_players), &read(&self.max_players), slots)
            && optional_range_valid(&read(&self.min_rating), &read(&self.max_rating), ratings)
    }

    pub fn apply(&self, filters: &mut Filters, cx: &App) {
        let read = |input: &Entity<InputState>| input.read(cx).value().trim().to_string();
        let int = |input: &Entity<InputState>, range: std::ops::RangeInclusive<i32>| {
            read(input)
                .parse::<i32>()
                .ok()
                .filter(|value| range.contains(value))
        };
        let rating = |input: &Entity<InputState>| {
            read(input)
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|value| (0.0..=5.0).contains(value))
                .map(|value| (value * 10.).round() as i32)
        };
        filters.query.search = read(&self.name);
        filters.query.author = read(&self.author);
        filters.query.after = date_input::date_value(&self.after, cx);
        filters.query.before = date_input::date_value(&self.before, cx);
        filters.query.min_players = int(&self.min_players, 1..=16);
        filters.query.max_players = int(&self.max_players, 1..=16);
        filters.query.min_rating_tenths = rating(&self.min_rating);
        filters.query.max_rating_tenths = rating(&self.max_rating);
        filters.query.ranked = self.ranked;
        filters.query.include_hidden = self.show_hidden;
        filters.query.width = self.width;
        filters.query.height = self.height;
        filters.install_filter = self.installation;
    }

    fn hidden_count(&self, online: bool, cx: &App) -> usize {
        let filled = |input: &Entity<InputState>| !input.read(cx).value().trim().is_empty();
        [
            !online && self.ranked.is_some(),
            self.show_hidden,
            self.width > 0 || self.height > 0,
            filled(&self.after) || filled(&self.before),
            filled(&self.min_players) || filled(&self.max_players),
            filled(&self.min_rating) || filled(&self.max_rating),
        ]
        .into_iter()
        .filter(|flag| *flag)
        .count()
    }
}

/// Both sides are optional, but a non-empty bound must parse and the range must be ordered.
fn optional_range_valid<T: PartialOrd>(
    low: &str,
    high: &str,
    parse: impl Fn(&str) -> Option<T>,
) -> bool {
    let parse_bound = |value: &str| {
        if value.trim().is_empty() {
            Some(None)
        } else {
            parse(value.trim()).map(Some)
        }
    };
    match (parse_bound(low), parse_bound(high)) {
        (Some(Some(low)), Some(Some(high))) => low <= high,
        (Some(_), Some(_)) => true,
        _ => false,
    }
}

pub(super) fn rating_text(tenths: i32) -> String {
    format!("{:.1}", f64::from(tenths) / 10.)
}

const MAP_SIZES: [i32; 8] = [0, 64, 128, 256, 512, 1024, 2048, 4096];

type DimensionChange = Box<dyn Fn(i32, &mut Window, &mut App)>;

#[derive(IntoElement)]
struct MapDimension {
    id: &'static str,
    label: &'static str,
    value: i32,
    on_change: DimensionChange,
}

struct DimensionSlider {
    state: Entity<SliderState>,
    _change: Subscription,
}

impl RenderOnce for MapDimension {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut sizes = MAP_SIZES.to_vec();
        let extra_size = !sizes.contains(&self.value);
        if extra_size {
            sizes.push(self.value);
            sizes.sort_unstable();
        }
        let index = sizes
            .iter()
            .position(|&size| size == self.value)
            .unwrap_or_default();
        let shown = if self.value == 0 {
            t("maps.view.any")
        } else {
            t_args("common.kilometres", &[("size", &kilometres(self.value))])
        };
        let id = (self.id, if extra_size { self.value as usize } else { 0 });
        let slider = window.use_keyed_state(id, cx, move |window, cx| {
            let state = cx.new(|_| {
                SliderState::new()
                    .min(0.)
                    .max((sizes.len() - 1) as f32)
                    .step(1.)
                    .default_value(SliderValue::Single(index as f32))
            });
            let _change = cx.subscribe_in(&state, window, move |_, _, event, window, cx| {
                if let SliderEvent::Change(value) = event {
                    if let Some(size) = sizes.get(value.end().round() as usize) {
                        (self.on_change)(*size, window, cx);
                    }
                }
            });
            DimensionSlider { state, _change }
        });
        let state = slider.read(cx).state.clone();
        let value = SliderValue::Single(index as f32);
        if state.read(cx).value() != value {
            state.update(cx, |state, cx| state.set_value(value, window, cx));
        }
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .gap(px(4.))
                    .child(vault::label(self.label, cx))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if self.value == 0 {
                                tokens(cx).subtle
                            } else {
                                tokens(cx).text
                            })
                            .child(shown.clone()),
                    ),
            )
            .child(
                div()
                    .h(px(34.))
                    .mx(px(4.))
                    .flex()
                    .items_center()
                    .child(ReplaySlider {
                        state,
                        label: format!("{}, {shown}", t(self.label)),
                        unbounded: self.value == 0,
                    }),
            )
    }
}

fn input_control(state: &Entity<InputState>, label: &str, cx: &App) -> Input {
    Input::new(state)
        .small()
        .min_h(px(34.))
        // The search panel's fields sit on the page colour (`.search-panel-control`).
        .bg(tokens(cx).bg)
        // The web search panel field: 34 px, 13 px text.
        .text_size(px(13.))
        .aria_label(t(label))
}

fn filter_input(key: &str, state: &Entity<InputState>, cx: &App) -> Div {
    div().min_w_0().child(input_control(state, key, cx))
}

fn range(
    id: &'static str,
    label: &'static str,
    scale: Scale,
    low: &Entity<InputState>,
    high: &Entity<InputState>,
    format: fn(f32) -> String,
) -> AnyElement {
    RangeField {
        id,
        label,
        scale,
        low: low.clone(),
        high: high.clone(),
        format,
    }
    .into_any_element()
}

pub(super) fn choose<T: Copy + Eq + 'static>(
    id: &'static str,
    current: T,
    choices: Vec<(T, String)>,
    action: impl Fn(T, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    choose_named(id, None, current, choices, action, cx)
}

/// The same native select, with an explicit accessible name for an unlabeled
/// control whose selected value already explains what it filters.
fn choose_named<T: Copy + Eq + 'static>(
    id: &'static str,
    group: Option<&str>,
    current: T,
    choices: Vec<(T, String)>,
    action: impl Fn(T, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let action = Rc::new(action);
    let label = choices
        .iter()
        .find(|(value, _)| *value == current)
        .map(|(_, label)| label.clone())
        .unwrap_or_else(|| t("maps.view.any"));
    vault::field_select(id, label.clone(), cx)
        .when_some(group, |trigger, group| {
            trigger.accessibility_label(format!("{}: {}", t(group), label))
        })
        .accessible_menu(move |menu, _, _| {
            choices.iter().fold(menu, |menu, (value, label)| {
                let value = *value;
                let action = action.clone();
                menu.item(
                    PopupMenuItem::new(label.clone())
                        .checked(value == current)
                        .on_click(move |_, window, cx| action(value, window, cx)),
                )
            })
        })
}

/// A size in generator units as kilometres: `10`, `17.5`, `1.25`. Sizes step by
/// 64 units, which is 1.25 km, so two decimals are always enough.
pub(in crate::views) fn kilometres(units: i32) -> String {
    format!("{:.2}", f64::from(units) / 51.2)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

impl MapsView {
    pub(super) fn reset_unremembered_filters(&mut self, window: &mut Window, cx: &mut App) {
        self.filter_search = None;
        self.terrain.clear();
        let sort = self.filters[0].sort;
        self.filters = [Filters::vault(Preset::Featured), Filters::installed()];
        self.filters[0].sort = sort;
        for form in &mut self.forms {
            form.clear(window, cx);
        }
        self.persist_preset_sort(Some(Preset::Featured), sort.value(), cx);
    }

    pub(super) fn persist_preset_sort(&self, preset: Option<Preset>, sort: &str, cx: &App) {
        self.send(
            SettingsCommand::PatchBrowsing {
                patch: Box::new(BrowsingPreferencesPatch {
                    map_vault_preset: preset.map(|preset| preset.value().to_string()),
                    map_vault_sort: Some(sort.to_string()),
                    ..Default::default()
                }),
            },
            cx,
        );
    }

    pub(super) fn filter_input(
        &mut self,
        index: usize,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.active || index != self.section_index() {
            return;
        }
        let submit = matches!(event, InputEvent::PressEnter { .. })
            && input.update(cx, |input, cx| {
                input.marked_text_range(window, cx).is_none()
            });
        if submit {
            self.submit_search(window, cx);
        } else if matches!(event, InputEvent::Change) {
            if self.online() {
                self.queue_filter_search(window, cx);
            } else {
                self.apply_filter(window, cx);
            }
            cx.notify();
        }
    }

    /// Searches the vault for the map another view asked to see (`show_in_vault`).
    pub(super) fn search_vault_for(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.forms[0]
            .name
            .update(cx, |input, cx| input.set_value(name, window, cx));
        self.submit_search(window, cx);
    }

    #[cfg(all(test, windows))]
    pub(crate) fn r14_test_edit(
        &mut self,
        field: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = match field {
            "name" => &self.forms[0].name,
            "author" => &self.forms[0].author,
            "after" => &self.forms[0].after,
            "before" => &self.forms[0].before,
            "min_players" => &self.forms[0].min_players,
            "max_players" => &self.forms[0].max_players,
            _ => panic!("unknown test map field"),
        };
        input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            cx.emit(InputEvent::Change);
        });
    }

    #[cfg(all(test, windows))]
    pub(crate) fn r14_test_enter(&mut self, cx: &mut Context<Self>) {
        self.forms[0].name.update(cx, |_, cx| {
            cx.emit(InputEvent::PressEnter {
                secondary: false,
                shift: false,
            })
        });
    }

    #[cfg(all(test, windows))]
    pub(crate) fn r14_test_state(&self) -> (MapVaultQuery, bool, usize) {
        (
            self.query(),
            self.filter_search.is_some(),
            self.filter_search_requests.get(),
        )
    }

    #[cfg(all(test, windows))]
    pub(crate) fn r14_test_ranked(
        &mut self,
        value: Option<bool>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.forms[0].ranked = value;
        self.queue_filter_search(window, cx);
    }

    #[cfg(all(test, windows))]
    pub(crate) fn r14_test_page(&mut self, page: u32, window: &Window, cx: &mut Context<Self>) {
        self.navigate_page(page, window, cx);
    }

    /// One cancellable task, replaced on each edit. Programmatic restores
    /// use silent InputState::set_value and never enqueue a request.
    fn queue_filter_search(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.active || !self.online() {
            return;
        }
        let timer = cx.background_executor().timer(Duration::from_secs(1));
        self.filter_search = Some(cx.spawn_in(window, async move |owner, cx| {
            timer.await;
            let _ = owner.update_in(cx, |view, window, cx| {
                view.filter_search = None;
                if !view.active || !view.online() {
                    return;
                }
                // Do not search an IME composition or an incomplete, invalid range.
                if view.forms[0].inputs().iter().any(|input| {
                    input.update(cx, |state, cx| {
                        state.marked_text_range(window, cx).is_some()
                    })
                }) || !view.forms[0].valid(cx)
                {
                    return;
                }
                let mut draft = view.filters[0].clone();
                view.forms[0].apply(&mut draft, cx);
                if draft.query != view.filters[0].query
                    || draft.install_filter != view.filters[0].install_filter
                {
                    view.submit_search(window, cx);
                }
            });
        }));
    }

    fn submit_search(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.filter_search = None;
        if self.online() && !self.forms[0].valid(cx) {
            cx.notify();
            return;
        }
        let form = &self.forms[0];
        if self.online()
            && self.filters[0].preset == Preset::Featured
            && (!form.name.read(cx).value().trim().is_empty()
                || !form.author.read(cx).value().trim().is_empty())
        {
            self.filters[0].preset = Preset::All;
            self.persist_preset_sort(Some(Preset::All), self.filters[0].sort.value(), cx);
        }
        self.apply_filter(window, cx);
    }

    fn choose_preset(&mut self, preset: Preset, window: &Window, cx: &mut Context<Self>) {
        let index = self.section_index();
        self.filters[index].preset = preset;
        if self.online() {
            self.persist_preset_sort(Some(preset), self.filters[index].sort.value(), cx);
        }
        self.navigate_page(1, window, cx);
        self.store_filters(cx);
    }

    fn reset_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter_search = None;
        if !self.online() {
            self.terrain.clear();
        }
        let index = self.section_index();
        self.forms[index].clear(window, cx);
        self.filters[index].query = MapVaultQuery::default();
        self.filters[index].install_filter = Installation::Any;
        self.navigate_page(1, window, cx);
        self.store_filters(cx);
    }

    pub(super) fn sort_control(&self, cx: &mut Context<Self>) -> Div {
        let choices = if self.online() {
            VAULT_SORTS
        } else {
            INSTALLED_SORTS
        };
        let choices = choices
            .into_iter()
            .map(|sort| (sort, t(sort.label())))
            .collect();
        let owner = cx.weak_entity();
        let control = choose(
            "maps-sort",
            self.filters[self.section_index()].sort,
            choices,
            move |sort, window, cx| {
                let _ = owner.update(cx, |view, cx| {
                    let index = view.section_index();
                    view.filters[index].sort = sort;
                    if view.online() {
                        view.persist_preset_sort(None, sort.value(), cx);
                    }
                    view.navigate_page(1, window, cx);
                    view.store_filters(cx);
                });
            },
            cx,
        );
        vault::summary_sort("maps.view.sortBy", control, cx)
    }

    fn change_draft<T: Copy + 'static>(
        cx: &Context<Self>,
        change: impl Fn(&mut FilterForm, T) + 'static,
    ) -> impl Fn(T, &mut Window, &mut App) + 'static {
        let owner = cx.weak_entity();
        move |value, window, cx| {
            let _ = owner.update(cx, |view, cx| {
                let index = view.section_index();
                change(&mut view.forms[index], value);
                if view.online() {
                    view.queue_filter_search(window, cx);
                } else {
                    view.apply_filter(window, cx);
                }
                cx.notify();
            });
        }
    }

    pub(super) fn filter_panel(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let index = self.section_index();
        let form = &self.forms[index];
        let online = self.online();
        // Like the Mods vault, match the natural translated category tabs'
        // width by extending only the two text inputs. Installed maps do not
        // have a Search button and keep their original field sizes.
        let extra = if online {
            let measure = |label: String, weight| {
                let mut font = font(tokens(cx).font_family.clone());
                font.weight = weight;
                let run = TextRun {
                    len: label.len(),
                    font,
                    color: tokens(cx).text,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                f32::from(
                    window
                        .text_system()
                        .shape_line(label.into(), tokens(cx).font_size, &[run], None)
                        .width(),
                )
            };
            let tab_width = VAULT_PRESETS
                .iter()
                .copied()
                .filter(|preset| {
                    preset.scope() == *preset
                        && (*preset != Preset::Mine || self.player_id.is_some())
                })
                .map(|preset| {
                    let selected = self.filters[index].preset.scope() == preset;
                    measure(
                        t(preset.label()),
                        if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        },
                    ) + 18.
                        + 7.5
                        + if matches!(preset, Preset::Favorites | Preset::Mine) {
                            21.
                        } else {
                            0.
                        }
                })
                .sum::<f32>()
                - 7.5;
            let submit_width =
                measure(t("designSystem.searchPanel.search"), FontWeight::MEDIUM) + 48.;
            let base_width =
                f32::from(vault::SHORT_SEARCH_NAME_WIDTH + vault::SHORT_SEARCH_AUTHOR_WIDTH);
            (tab_width - 8. - submit_width - 15. - base_width).max(0.)
        } else {
            0.
        };
        let mut primary = vec![
            filter_input("maps.view.map", &form.name, cx)
                .w(vault::SHORT_SEARCH_NAME_WIDTH + px(extra * 0.6))
                .max_w_full()
                .into_any_element(),
            filter_input("maps.view.author", &form.author, cx)
                .w(vault::SHORT_SEARCH_AUTHOR_WIDTH + px(extra * 0.4))
                .max_w_full()
                .into_any_element(),
        ];
        // The installed list filters as it is typed into; only the vault
        // has a Search button, as in the web panel.
        if online {
            primary.push(
                vault::submit("maps-submit")
                    .on_click(cx.listener(|view, _, window, cx| view.submit_search(window, cx)))
                    .into_any_element(),
            );
        }
        let presets: &[Preset] = if online {
            &VAULT_PRESETS
        } else {
            &INSTALLED_PRESETS
        };
        let mut secondary: Vec<_> = presets
            .iter()
            .filter(|preset| {
                preset.scope() == **preset && (**preset != Preset::Mine || self.player_id.is_some())
            })
            .map(|&preset| {
                let favorites = self.favorites.len() as i64;
                let title = match preset {
                    Preset::Favorites if online => Some(t_args(
                        "maps.view.preset.favoritesTitle",
                        &[("count", &favorites.to_string())],
                    )),
                    Preset::Favorites => {
                        Some(crate::i18n::t_count("maps.view.showFavorites", favorites))
                    }
                    Preset::Mine => Some(t("maps.view.preset.mineTitle")),
                    _ => None,
                };
                let button = vault::preset(
                    SharedString::from(format!("maps-preset-{}", preset.value())),
                    preset.label(),
                    self.filters[index].preset.scope() == preset,
                );
                let button = match preset {
                    Preset::Favorites => button.icon(crate::theme::star(true).size(px(14.))),
                    Preset::Mine => button.icon(crate::theme::icon("user").size(px(14.))),
                    _ => button,
                };
                let button = match title {
                    Some(title) => button.tooltip(title),
                    None => button,
                };
                button
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.choose_preset(preset, window, cx)
                    }))
                    .into_any_element()
            })
            .collect();
        let count = form.hidden_count(online, cx) + if online { 0 } else { self.terrain.count() };
        let label = if self.advanced {
            t("designSystem.searchPanel.fewer")
        } else if count == 0 {
            t("designSystem.searchPanel.more")
        } else {
            t_args(
                "designSystem.searchPanel.moreCount",
                &[("count", &count.to_string())],
            )
        };
        secondary.push(div().flex_1().into_any_element());
        if online {
            let current = crate::views::saved_searches::any(&self.core, FILTER_KEYS[0], cx)
                .then(|| self.current_search(cx));
            secondary.push(
                crate::views::saved_searches::trigger(
                    "maps-saved-searches",
                    &self.core,
                    FILTER_KEYS[0],
                    current.as_deref(),
                    cx,
                )
                .on_click(cx.listener(|view, _, window, cx| view.open_saved_searches(window, cx)))
                .into_any_element(),
            );
        }
        if online {
            let owner = cx.weak_entity();
            primary.push(
                div()
                    .flex_none()
                    .w(px(150.))
                    .max_w_full()
                    .child(choose_named(
                        "maps-ranking-scope",
                        Some("maps.view.scope.ranking"),
                        form.ranked,
                        vec![
                            (None, t("maps.view.scope.rankingAny")),
                            (Some(true), t("maps.view.scope.ranked")),
                            (Some(false), t("maps.view.scope.unranked")),
                        ],
                        move |ranked, window, cx| {
                            let _ = owner.update(cx, |view, cx| {
                                if view.forms[0].ranked == ranked {
                                    return;
                                }
                                view.forms[0].ranked = ranked;
                                view.queue_filter_search(window, cx);
                                cx.notify();
                            });
                        },
                        cx,
                    ))
                    .into_any_element(),
            );
            let owner = cx.weak_entity();
            primary.push(
                div()
                    .flex_none()
                    .w(px(160.))
                    .max_w_full()
                    .child(choose_named(
                        "maps-installation-scope",
                        Some("maps.view.scope.installation"),
                        form.installation,
                        vec![
                            (Installation::Any, t("maps.view.scope.installationAny")),
                            (Installation::Installed, t("maps.view.scope.installed")),
                            (Installation::Available, t("maps.view.scope.notInstalled")),
                        ],
                        move |installation, window, cx| {
                            let _ = owner.update(cx, |view, cx| {
                                if view.forms[0].installation == installation {
                                    return;
                                }
                                view.forms[0].installation = installation;
                                view.queue_filter_search(window, cx);
                                cx.notify();
                            });
                        },
                        cx,
                    ))
                    .into_any_element(),
            );
        }
        primary.push(div().flex_1().into_any_element());
        primary.push(
            vault::button_text("maps-more-filters", label)
                .icon(crate::theme::icon("filter").size(px(15.)))
                .selected(self.advanced)
                .aria_expanded(self.advanced)
                .when(self.advanced, |button| {
                    button.border_color(tokens(cx).border_strong)
                })
                .on_click(cx.listener(|view, _, _, cx| {
                    view.advanced = !view.advanced;
                    cx.notify();
                }))
                .into_any_element(),
        );
        if count > 0
            || !form.name.read(cx).value().is_empty()
            || !form.author.read(cx).value().is_empty()
            || form.ranked.is_some()
            || !form.installation.is_any()
            || self.filters[index].query != MapVaultQuery::default()
            || !self.filters[index].install_filter.is_any()
        {
            primary.push(
                vault::button("maps-clear", "maps.view.clear")
                    .on_click(cx.listener(|view, _, window, cx| view.reset_search(window, cx)))
                    .into_any_element(),
            );
        }
        let advanced = if self.advanced {
            self.advanced_filters(window, cx)
        } else {
            Vec::new()
        };
        vault::search_panel(secondary, primary, advanced, cx)
    }

    fn dimension_filter(&self, cx: &Context<Self>) -> impl IntoElement {
        let form = &self.forms[self.section_index()];
        div()
            .id("maps-dimensions")
            .role(Role::Group)
            .aria_label(t("maps.view.dimensions"))
            .min_w_0()
            .flex()
            .gap(tokens(cx).space(3))
            .child(div().flex_1().min_w_0().child(MapDimension {
                id: "maps-width",
                label: "maps.view.width",
                value: form.width,
                on_change: Box::new(Self::change_draft(cx, |form, width| form.width = width)),
            }))
            .child(div().flex_1().min_w_0().child(MapDimension {
                id: "maps-height",
                label: "maps.view.height",
                value: form.height,
                on_change: Box::new(Self::change_draft(cx, |form, height| form.height = height)),
            }))
    }

    fn advanced_filters(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let online = self.online();
        let form = &self.forms[self.section_index()];
        let available = f32::from(window.viewport_size().width)
            - crate::shell::rail_width(window, cx)
            - 2. * f32::from(crate::theme::page_padding(cx) + tokens(cx).space(3));
        let mut choices = Vec::new();
        if online {
            if self.filters[0].preset != Preset::Mine {
                let hidden = choose(
                    "maps-hidden-filter",
                    form.show_hidden,
                    vec![
                        (false, t("maps.view.withdrawnExclude")),
                        (true, t("maps.view.withdrawnInclude")),
                    ],
                    Self::change_draft(cx, |form, value| form.show_hidden = value),
                    cx,
                );
                let hidden = div()
                    .id("maps-hidden-filter-tip")
                    .tooltip(|window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(t("maps.view.withdrawnTitle"))
                            .build(window, cx)
                    })
                    .child(hidden);
                choices.push(vault::field("maps.view.withdrawn", hidden, cx).into_any_element());
            }
        } else {
            let ranking = choose(
                "maps-rank-filter",
                form.ranked,
                vec![
                    (None, t("maps.view.any")),
                    (Some(true), t("maps.view.ranked")),
                    (Some(false), t("maps.view.unranked")),
                ],
                Self::change_draft(cx, |form, value| form.ranked = value),
                cx,
            );
            choices.push(vault::field("maps.view.ranking", ranking, cx).into_any_element());
        }
        let bounded = |width: f32, field: AnyElement| {
            div()
                .w(px(width))
                .max_w_full()
                .min_w_0()
                .flex_none()
                .child(field)
        };
        let slot = |label, state| {
            div()
                .flex()
                .items_center()
                .gap(tokens(cx).space(1))
                .child(vault::label(label, cx))
                .child(div().w(px(42.)).child(input_control(state, label, cx)))
        };
        let slots = vault::field(
            "maps.view.playerSlots",
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(tokens(cx).space(2))
                .child(slot("maps.view.slots.min", &form.min_players))
                .child(slot("maps.view.slots.max", &form.max_players)),
            cx,
        );
        let score = range(
            "maps-review-score",
            "maps.view.reviewScore",
            Scale {
                min: 0.,
                max: 5.,
                step: 0.5,
            },
            &form.min_rating,
            &form.max_rating,
            |value| format!("{value}★"),
        );
        let mut details = div()
            .max_w(px(if online { 1460. } else { 960. }))
            .min_w_0()
            .flex()
            .flex_wrap()
            .items_end()
            .gap(tokens(cx).space(3))
            .child(bounded(330., self.dimension_filter(cx).into_any_element()))
            .child(slots.flex_none().max_w_full())
            .child(bounded(180., score));
        if online {
            details = details.child(bounded(
                300.,
                vault::field(
                    "maps.view.uploadPeriod",
                    date_input::search_range(
                        ("maps-after", &form.after),
                        ("maps-before", &form.before),
                        available < 300.,
                        window,
                        cx,
                    ),
                    cx,
                )
                .into_any_element(),
            ));
        }
        let mut rows = vec![details
            .children(choices.into_iter().map(|field| bounded(160., field)))
            .into_any_element()];
        if !online {
            rows.push(
                vault::advanced_row(self.terrain_fields(cx), cx)
                    .child(self.terrain_scan_field(cx))
                    .into_any_element(),
            );
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use faf_domain::state::maps::{CatalogueMap, InstalledMap, VaultMap};
    use serde_json::json;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    use super::{
        between, date_matches, known, optional_range_valid, query_text, rating_lower_bound,
        Filters, Installation, Preset, Sort,
    };
    use crate::views::play::maps::MapIndex;

    #[test]
    fn search_rejects_nonempty_invalid_and_inverted_draft_ranges() {
        let count = |s: &str| s.parse::<i32>().ok().filter(|n| (1..=16).contains(n));
        assert!(optional_range_valid("", "", count));
        assert!(optional_range_valid("4", "", count));
        assert!(optional_range_valid("", "16", count));
        assert!(optional_range_valid("16", "16", count));
        assert!(!optional_range_valid("17", "", count));
        assert!(!optional_range_valid("6", "4", count));
        assert!(!optional_range_valid("-", "4", count));
        let date = |s: &str| {
            let iso = crate::datetime::date_field_value(s);
            (!iso.is_empty()).then_some(iso)
        };
        assert!(optional_range_valid("2026-02-28", "2026-03-01", date));
        assert!(!optional_range_valid("2026-02-30", "", date));
        assert!(!optional_range_valid("2026-03-01", "2026-02-28", date));
        assert!(!optional_range_valid("2026-0", "", date));
        let rating = |s: &str| {
            s.replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|n| (0.0..=5.0).contains(n))
        };
        assert!(optional_range_valid("2,5", "4.5", rating));
        assert!(!optional_range_valid("NaN", "", rating));
        assert!(!optional_range_valid("5.1", "", rating));
        assert!(!optional_range_valid("4.5", "2,5", rating));
    }

    fn vault_map(id: i32, name: &str) -> VaultMap {
        VaultMap {
            map_id: id,
            version_id: id,
            display_name: name.into(),
            author: Some("Mapper".into()),
            author_id: Some(7),
            folder_name: format!("{}.v0001", name.to_lowercase().replace(' ', "_")),
            version: "1".into(),
            description: String::new(),
            map_type: "skirmish".into(),
            max_players: 4,
            width: 512,
            height: 512,
            games_played: 0,
            version_games_played: 0,
            ranked: true,
            hidden: false,
            recommended: false,
            rating_tenths: 40,
            reviews: 10,
            created_at: "2024-05-01T12:00:00Z".into(),
            download_url: String::new(),
            thumbnail_url: String::new(),
            thumbnail_url_large: String::new(),
        }
    }

    #[test]
    #[ignore = "opens a native window using only in-memory services"]
    fn populated_map_vault_renders_on_desktop() {
        use super::super::{MapsView, PagePreview};
        use faf_domain::state::{MapListStatus, MapsSection};
        use gpui_kit::*;
        gpui_kit::application()
            .with_assets(gpui_kit::assets::Assets)
            .run(|cx| {
                gpui_kit::init(cx);
                crate::text_scale::install(cx);
                crate::theme::Tokens::load("forgeDark").install(cx);
                let (core, runtime) = crate::core::start_with_ports(faf_app::infra::fake_ports, cx);
                let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
                eprintln!("opening vault");
                let (window, view) = gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        ..Default::default()
                    },
                    cx,
                    |window, cx| {
                        cx.new(|cx| {
                            let mut view = MapsView::new(core, window, cx);
                            view._subscriptions.clear();
                            view.section = MapsSection::Vault;
                            view.browse_status = MapListStatus::Loading;
                            let rows = (1..=36)
                                .map(|id| {
                                    let mut record =
                                        vault_map(id, &format!("Adaptive example {id}"));
                                    record.description =
                                        "Testing a description with a link https://example.org/"
                                            .into();
                                    record.recommended = true;
                                    view.installed_folders.insert(record.folder_name.clone());
                                    record.into()
                                })
                                .collect();
                            view.preview = Some(PagePreview {
                                query: view.query(),
                                rows,
                                _read: Task::ready(()),
                            });
                            view.refresh_results();
                            assert_eq!(view.results.len(), 36);
                            view.page += 1;
                            view.refresh_results();
                            assert!(view.results.is_empty(), "never preview another page");
                            view.page -= 1;
                            view.refresh_results();
                            view.results_dirty = false;
                            view
                        })
                    },
                )
                .expect("open map vault");
                cx.spawn(async move |cx| {
                    let _runtime = runtime;
                    for i in [0, 1, 2] {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(250))
                            .await;
                        window
                            .update(cx, |_, _, cx| {
                                view.update(cx, |view, cx| {
                                    assert_eq!(view.results.len(), 36);
                                    if i == 0 {
                                        view.browse = view.preview.as_ref().unwrap().rows.clone();
                                        view.browse[0].display_name = "Live map".into();
                                        view.browse_status = MapListStatus::Ready;
                                        assert!(view.sync_preview(cx));
                                        view.refresh_results();
                                        assert_eq!(view.results[0].name(), "Live map");
                                    }
                                    view.selected = Some(view.results[i].folder().into());
                                    view.advanced = i == 1;
                                    cx.notify();
                                });
                            })
                            .unwrap();
                        eprintln!("map {i} selected");
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(300))
                        .await;
                    cx.update(|cx| cx.quit());
                })
                .detach();
                cx.activate(true);
            });
    }

    fn installed_map(folder: &str, name: &str, players: i32) -> InstalledMap {
        InstalledMap {
            folder_name: folder.into(),
            display_name: name.into(),
            max_players: players,
            width: 0,
            height: 0,
            version: None,
            description: None,
            installed_at: None,
            map_type: None,
            playable_bounds: None,
        }
    }

    fn names(maps: &[CatalogueMap]) -> Vec<&str> {
        maps.iter().map(|map| map.display_name.as_str()).collect()
    }

    #[test]
    fn presets_and_sorts_read_back_what_they_write() {
        for preset in [
            Preset::Featured,
            Preset::Mine,
            Preset::Ranked,
            Preset::BuiltIn,
        ] {
            assert!(Preset::parse(preset.value()) == preset);
        }
        assert!(Preset::parse("something else") == Preset::Featured);
        assert!(Sort::parse("players") == Some(Sort::Players));
        assert!(Sort::parse("").is_none());
        assert!(Filters::vault(Preset::Newest).sort == Sort::Newest);
        assert!(Filters::vault(Preset::All).sort == Sort::Name);
        assert!(Filters::vault(Preset::Featured).sort == Sort::Rating);
        assert!(Installation::Available.matches(false));
        assert!(!Installation::Installed.matches(false));
    }

    #[test]
    fn older_ordering_and_ranked_shortcuts_use_the_all_maps_scope() {
        for shortcut in [Preset::Newest, Preset::Rating, Preset::Played] {
            assert!(shortcut.scope() == Preset::All);
            assert!(Filters::vault(shortcut).sort == shortcut.sort());
        }
        let mut filters = Filters::installed();
        filters.restore(r#"{"preset":"ranked","draft":{}}"#, false);
        assert!(filters.preset == Preset::All);
        assert_eq!(filters.query.ranked, Some(true));
    }

    #[test]
    fn the_vault_query_follows_the_preset() {
        let mine = Filters::vault(Preset::Mine).query(Some(7), 2, 30);
        assert_eq!(mine.author_id, Some(7));
        assert!(mine.include_hidden);
        assert!(!mine.recommended);
        assert!(mine.sort_descending);
        assert_eq!((mine.page, mine.page_size), (2, 30));

        let featured = Filters::vault(Preset::Featured).query(Some(7), 1, 30);
        assert_eq!(featured.author_id, None);
        assert!(featured.recommended);

        let all = Filters::vault(Preset::All).query(None, 1, 30);
        assert!(!all.sort_descending, "names sort from A");
    }

    #[test]
    fn saved_filters_round_trip_online_and_offline() {
        let mut filters = Filters::vault(Preset::Featured);
        filters.restore(
            &json!({
                "search": "seton", "author": "mapper", "sort": "played",
                "ranked": "unranked", "installFilter": "available",
                "createdAfter": "2024-01-01", "showHidden": true,
                "minimumPlayers": 4, "maximumRating": 4.5, "width": 1024,
            })
            .to_string(),
            true,
        );
        assert!(filters.sort == Sort::Played);
        assert!(filters.install_filter == Installation::Available);
        let encoded = filters.encode(true);
        assert_eq!(encoded["search"], "seton");
        assert_eq!(encoded["ranked"], "unranked");
        assert_eq!(encoded["maximumRating"], 4.5);
        assert_eq!(encoded["minimumPlayers"], 4);

        let mut again = Filters::vault(Preset::Featured);
        again.restore(&encoded.to_string(), true);
        assert_eq!(again.encode(true), encoded);

        // Offline keeps its own preset beside the draft, and never takes a
        // vault-only one or a vault sort.
        let mut offline = Filters::installed();
        offline.restore(
            &json!({ "preset": "builtin", "draft": { "search": "x", "sort": "played" } })
                .to_string(),
            false,
        );
        assert!(offline.preset == Preset::BuiltIn);
        assert!(offline.sort == Sort::Name);
        assert_eq!(offline.encode(false)["draft"]["search"], "x");
        let mut vault_only = Filters::installed();
        vault_only.restore(&json!({ "preset": "mine", "draft": {} }).to_string(), false);
        assert!(vault_only.preset == Preset::All);
        // Unreadable text changes nothing.
        vault_only.restore("{", false);
        assert!(vault_only.preset == Preset::All);
    }

    #[test]
    fn vault_scopes_round_trip_all_nine_combinations() {
        for (ranked, state) in [
            ("all", None),
            ("ranked", Some(true)),
            ("unranked", Some(false)),
        ] {
            for (install, filter) in [
                ("all", Installation::Any),
                ("installed", Installation::Installed),
                ("available", Installation::Available),
            ] {
                let saved = json!({
                    "category": "all",
                    "version": 1,
                    "filters": {
                        "ranked": ranked,
                        "installFilter": install,
                    },
                });
                let value = Filters::from_saved(&saved.to_string()).expect("saved map scope");
                assert_eq!(value.query(None, 1, 36).ranked, state);
                assert!(value.install_filter == filter);
                assert_eq!(value.encode(true)["ranked"], ranked);
                assert_eq!(value.encode(true)["installFilter"], install);
            }
        }
        let default = Filters::vault(Preset::Featured);
        assert!(default.query.ranked.is_none());
        assert!(default.install_filter.is_any());
    }

    #[test]
    fn saved_searches_need_a_known_vault_category_and_version() {
        let saved = |category: &str, version: u64| {
            json!({ "category": category, "version": version, "filters": { "search": "a" } })
                .to_string()
        };
        let filters = Filters::from_saved(&saved("newest", 1)).expect("a saved search");
        assert!(filters.preset == Preset::Newest);
        assert_eq!(filters.encode(true)["search"], "a");
        assert!(Filters::from_saved(&saved("newest", 2)).is_none());
        assert!(Filters::from_saved(&saved("builtin", 1)).is_none());
        assert!(Filters::from_saved("not json").is_none());
    }

    #[test]
    fn small_helpers() {
        assert_eq!(query_text(" \"Seton's\" (Clutch); "), "setons clutch");
        assert!(date_matches("2024-05-01T12:00:00Z", "", ""));
        assert!(date_matches(
            "2024-05-01T12:00:00Z",
            "2024-05-01",
            "2024-05-01"
        ));
        assert!(!date_matches("2024-05-01T12:00:00Z", "2024-05-02", ""));
        assert!(!date_matches("soon", "2024-05-02", ""));
        assert_eq!(known(8, Some(4)), 8);
        assert_eq!(known(0, Some(4)), 4);
        assert_eq!(known(0, None), 0);
        assert!(between(4, Some(2), Some(4)));
        assert!(!between(5, None, Some(4)));
        assert!(between(5, None, None));
    }

    #[test]
    fn many_reviews_outrank_a_few_at_the_same_score() {
        let mut few = vault_map(1, "Few");
        few.reviews = 2;
        let mut many = vault_map(2, "Many");
        many.reviews = 200;
        let mut none = vault_map(3, "None");
        none.reviews = 0;
        assert!(rating_lower_bound(&many) > rating_lower_bound(&few));
        assert_eq!(rating_lower_bound(&none), -1.);
        let mut perfect = vault_map(4, "Perfect");
        perfect.rating_tenths = 50;
        perfect.reviews = 200;
        assert!(rating_lower_bound(&perfect) > rating_lower_bound(&many));
    }

    #[test]
    fn catalogue_sort_preserves_name_folder_and_input_ties() {
        let mut first = vault_map(1, "ALPHA");
        first.folder_name = "z.v0001".into();
        let catalogue: Vec<CatalogueMap> = [
            first,
            vault_map(2, "Beta"),
            vault_map(3, "Alpha"),
            vault_map(4, "alpha"),
        ]
        .into_iter()
        .map(CatalogueMap::from)
        .collect();
        let mut filters = Filters::vault(Preset::Played);
        for sort in [Sort::Name, Sort::Rating, Sort::Played] {
            filters.sort = sort;
            let query = filters.query(None, 1, 30);
            let results = filters.catalogue_results(
                &catalogue,
                &MapIndex::default(),
                &[],
                &HashSet::new(),
                &query,
            );
            assert_eq!(
                results.iter().map(|map| map.map_id).collect::<Vec<_>>(),
                [3, 4, 1, 2]
            );
        }
    }

    #[test]
    fn catalogue_results_filter_and_sort() {
        let mut hidden = vault_map(1, "Hidden");
        hidden.hidden = true;
        let mut small = vault_map(2, "Small");
        small.max_players = 2;
        small.games_played = 50;
        let mut busy = vault_map(3, "Busy");
        busy.games_played = 500;
        let mut unranked = vault_map(4, "Unranked");
        unranked.ranked = false;
        let catalogue: Vec<CatalogueMap> = [hidden, small, busy, unranked]
            .into_iter()
            .map(CatalogueMap::from)
            .collect();
        let index = MapIndex::default();
        let none = HashSet::new();

        let mut filters = Filters::vault(Preset::Played);
        let mut query = filters.query(None, 1, 30);
        query.min_players = Some(4);
        query.ranked = Some(true);
        let results = filters.catalogue_results(&catalogue, &index, &[], &none, &query);
        assert_eq!(names(&results), ["Busy"]);

        let query = filters.query(None, 1, 30);
        let results = filters.catalogue_results(&catalogue, &index, &[], &none, &query);
        assert_eq!(names(&results), ["Busy", "Small", "Unranked"]);

        filters.preset = Preset::Favorites;
        let favorites = HashSet::from(["small.v0001".to_string()]);
        let results = filters.catalogue_results(&catalogue, &index, &[], &favorites, &query);
        assert_eq!(names(&results), ["Small"]);
    }

    #[test]
    fn installed_results_filter_by_preset_and_sort_by_name() {
        let installed = [
            installed_map("zeta.v0001", "Zeta", 6),
            installed_map("alpha.v0001", "alpha", 2),
            installed_map("scmp_009", "Seton's Clutch", 8),
        ];
        let index = MapIndex::default();
        let none = HashSet::new();
        let shown = |filters: &Filters| -> Vec<String> {
            filters
                .installed_results(&installed, &index, &none)
                .into_iter()
                .map(|map| map.display_name)
                .collect()
        };

        let all = Filters::installed();
        assert_eq!(shown(&all), ["alpha", "Seton's Clutch", "Zeta"]);

        let mut built_in = Filters::installed();
        built_in.preset = Preset::BuiltIn;
        assert_eq!(shown(&built_in), ["Seton's Clutch"]);

        let mut custom = Filters::installed();
        custom.preset = Preset::Custom;
        assert_eq!(shown(&custom), ["alpha", "Zeta"]);

        let mut by_players = Filters::installed();
        by_players.sort = Sort::Players;
        assert_eq!(shown(&by_players), ["Seton's Clutch", "Zeta", "alpha"]);
    }
}
