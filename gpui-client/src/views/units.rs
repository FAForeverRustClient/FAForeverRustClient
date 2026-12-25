//! The Units tab: every unit of the installed game with its values, side by
//! side with as many others as the player picks. A native version of the FAF
//! unit database (`unitdb.faforever.com`, FAForever/etfreeman-db), which the
//! web client embeds; the values are read from the player's own game files
//! (`faf_app::infra::unit_database`), so the tab works offline and always
//! shows the installed version. Keep the constructor's signature:
//! `views::build` calls it.
//!
//! - [`overview`]: the build icons, or the list by type
//! - [`compare`]: the unit cards, from what [`card`] and [`offense`] work out
//! - [`settings`] and [`stats`]: what the player can set up, kept by
//!   [`preferences`]

mod card;
mod compare;
mod numbers;
mod offense;
mod overview;
mod preferences;
mod settings;
mod stats;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use faf_domain::protocol::unit_database::catalogue::{BadSearch, Search, FACTIONS};
use faf_domain::protocol::unit_database::{Unit, UnitClass, UnitDatabase};
use faf_domain::state::Tab;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable, Icon, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::json;

use crate::core::{Core, Slice, StateChanged};
use crate::http::pictures::bundled_icon;
use crate::i18n::{t, t_args, t_count};
use crate::theme::{icon, tokens, Tokens};
use crate::views::changelog::widgets;
use crate::views::unit_pictures::{faction_emblem_svg, faction_unitdb_color};
use card::{Card, Line};
use preferences::Store;

const UNIT_DATABASE_URL: &str = "https://unitdb.faforever.com/#/";
const SEARCH_KEY: &str = "units.search";
const FILTER_KEY: &str = "units.filter";

/// The units, or why there are none yet.
enum Data {
    Loading,
    Failed(String),
    Ready(Arc<UnitDatabase>),
}

/// What the overview is narrowed to. An empty set narrows nothing.
#[derive(Default, Clone, PartialEq)]
struct Filters {
    factions: BTreeSet<usize>,
    classes: BTreeSet<UnitClass>,
    techs: BTreeSet<u8>,
}

impl Filters {
    fn allows(&self, unit: &Unit) -> bool {
        let faction = FACTIONS.iter().position(|own| *own == unit.faction);
        (self.factions.is_empty() || faction.is_some_and(|own| self.factions.contains(&own)))
            && (self.classes.is_empty()
                || unit.class.is_some_and(|own| self.classes.contains(&own)))
            && (self.techs.is_empty() || self.techs.contains(&unit.tech))
    }

    fn is_empty(&self) -> bool {
        self.factions.is_empty() && self.classes.is_empty() && self.techs.is_empty()
    }

    fn to_json(&self) -> serde_json::Value {
        json!({
            "factions": self.factions.iter().map(|ix| FACTIONS[*ix]).collect::<Vec<_>>(),
            "classes": self.classes.iter().map(|class| class.name()).collect::<Vec<_>>(),
            "techs": self.techs,
        })
    }

    fn from_json(value: &serde_json::Value) -> Self {
        let list = |name: &str| {
            value
                .get(name)
                .and_then(serde_json::Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        let has = |names: &[serde_json::Value], name: &str| {
            names.iter().any(|own| own.as_str() == Some(name))
        };
        let (factions, classes) = (list("factions"), list("classes"));
        Self {
            factions: (0..FACTIONS.len())
                .filter(|ix| has(&factions, FACTIONS[*ix]))
                .collect(),
            classes: UnitClass::ALL
                .into_iter()
                .filter(|class| has(&classes, class.name()))
                .collect(),
            techs: list("techs")
                .iter()
                .filter_map(|tech| u8::try_from(tech.as_u64()?).ok())
                .filter(|tech| (1..=4).contains(tech))
                .collect(),
        }
    }
}

/// Wide windows get larger icons and text, as on the site.
fn zoom_for(width: f32) -> f32 {
    if width >= 2400. {
        1.2
    } else {
        1.
    }
}

fn toggled<T: Ord>(set: &mut BTreeSet<T>, value: T) {
    if !set.remove(&value) {
        set.insert(value);
    }
}

pub struct UnitsView {
    core: Entity<Core>,
    store: Entity<Store>,
    store_read: bool,
    data: Data,
    game_path: String,
    language: &'static str,
    visible: bool,
    search: Entity<InputState>,
    query: Result<Search, BadSearch>,
    filters: Filters,
    /// The units picked to compare, in the order they were picked.
    selected: Vec<usize>,
    comparing: bool,
    overview: overview::Layout,
    tile_focus: HashMap<usize, FocusHandle>,
    /// The tile the Tab key reaches.
    current: Option<usize>,
    cards: Rc<Vec<Card>>,
    lines: Rc<Vec<Line>>,
    per_row: usize,
    /// How much larger than on the site the cards are drawn, by the width
    /// of the window.
    zoom: f32,
    /// The least a unit card is wide.
    card: f32,
    compare: ListState,
    /// Weapon lines shown without their single weapons.
    folded: HashSet<(usize, String)>,
    slots: HashMap<usize, &'static str>,
    focus: FocusHandle,
    load: Option<Task<()>>,
    _subscriptions: [Subscription; 3],
}

impl UnitsView {
    pub fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = cx.new(|_| Store::default());
        let (game_path, tab, query, filters) = core.read(cx).read(|state| {
            (
                state.settings.game_path.clone(),
                state.nav.active_tab,
                widgets::stored_filter(state, SEARCH_KEY)
                    .and_then(|value| value.as_str().map(str::to_owned))
                    .unwrap_or_default(),
                widgets::stored_filter(state, FILTER_KEY)
                    .map(|value| Filters::from_json(&value))
                    .unwrap_or_default(),
            )
        });
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("units.search"))
                .default_value(query.clone())
        });
        let subscriptions = [
            cx.subscribe(&search, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = input.read(cx).value().to_string();
                    this.query = Search::parse(&text);
                    widgets::remember_search(&this.core, SEARCH_KEY, text, cx);
                    this.narrowed(cx);
                }
            }),
            cx.subscribe_in(
                &core,
                window,
                |this, _, event: &StateChanged, window, cx| this.refresh(event, window, cx),
            ),
            cx.observe(&store, |this, _, cx| {
                this.narrowed(cx);
                this.deal(cx);
            }),
        ];
        let mut view = Self {
            core,
            store,
            store_read: false,
            data: Data::Loading,
            game_path,
            language: crate::i18n::language(),
            // The shell builds a tab's view on its first visit.
            visible: tab == Tab::Units,
            search,
            query: Search::parse(&query),
            filters,
            selected: Vec::new(),
            comparing: false,
            overview: overview::Layout::default(),
            tile_focus: HashMap::new(),
            current: None,
            cards: Rc::default(),
            lines: Rc::default(),
            per_row: 0,
            zoom: 1.,
            card: 0.,
            compare: ListState::new(0, ListAlignment::Top, px(600.)),
            folded: HashSet::new(),
            slots: HashMap::new(),
            focus: cx.focus_handle(),
            load: None,
            _subscriptions: subscriptions,
        };
        view.load(cx);
        view
    }

    fn refresh(&mut self, event: &StateChanged, window: &mut Window, cx: &mut Context<Self>) {
        if event.touches(Slice::Settings) {
            let path = self
                .core
                .read(cx)
                .read(|state| state.settings.game_path.clone());
            if path != self.game_path {
                self.game_path = path;
                self.data = Data::Loading;
                self.load(cx);
                cx.notify();
            }
        }
        if event.touches(Slice::Nav) {
            let visible = self
                .core
                .read(cx)
                .read(|state| state.nav.active_tab == Tab::Units);
            if visible == self.visible {
                return;
            }
            self.visible = visible;
            if visible {
                // The game may have been updated or installed meanwhile.
                self.load(cx);
            } else {
                widgets::flush_filters(&self.core, cx);
                if widgets::forgets_filters(&self.core, cx) {
                    self.filters = Filters::default();
                    self.search
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    self.query = Search::parse("");
                    self.narrowed(cx);
                }
            }
        }
    }

    /// Read the units, which costs nothing while the game files are the ones
    /// read last.
    fn load(&mut self, cx: &mut Context<Self>) {
        let path = self.game_path.clone();
        let read_store = !self.store_read;
        self.load = Some(cx.spawn(async move |this, cx| {
            let (database, preferences) = cx
                .background_executor()
                .spawn(async move {
                    (
                        faf_app::infra::unit_database::unit_database(&path),
                        read_store.then(preferences::read),
                    )
                })
                .await;
            // The view is gone when this fails.
            let _ = this.update(cx, |this, cx| {
                if let Some(preferences) = preferences {
                    this.store_read = true;
                    this.store.update(cx, |store, cx| {
                        store.preferences = preferences;
                        cx.notify();
                    });
                }
                this.loaded(database, cx);
            });
        }));
    }

    fn loaded(&mut self, result: Result<Arc<UnitDatabase>, String>, cx: &mut Context<Self>) {
        let database = match result {
            Ok(database) => database,
            Err(reason) => {
                self.selected.clear();
                self.comparing = false;
                self.data = Data::Failed(reason);
                cx.notify();
                return;
            }
        };
        if let Data::Ready(own) = &self.data {
            if Arc::ptr_eq(own, &database) {
                return;
            }
            // Another version of the game: the same units, at other places.
            self.selected = self
                .selected
                .iter()
                .filter_map(|ix| {
                    let id = &own.units.get(*ix)?.id;
                    database.units.iter().position(|unit| unit.id == *id)
                })
                .collect();
        } else {
            self.selected.clear();
        }
        self.comparing &= !self.selected.is_empty();
        self.tile_focus.clear();
        self.current = None;
        self.folded.clear();
        self.slots.clear();
        self.data = Data::Ready(database);
        self.narrowed(cx);
        self.deal(cx);
    }

    fn database(&self) -> Option<&Arc<UnitDatabase>> {
        match &self.data {
            Data::Ready(database) => Some(database),
            _ => None,
        }
    }

    /// The overview shows other units, or shows them another way.
    fn narrowed(&mut self, cx: &mut Context<Self>) {
        self.overview.outdated = true;
        cx.notify();
    }

    /// Work out the cards of the units being compared.
    fn deal(&mut self, cx: &mut Context<Self>) {
        if !self.comparing {
            return;
        }
        let Some(database) = self.database().cloned() else {
            return;
        };
        let store = self.store.read(cx);
        self.cards = Rc::new(
            self.selected
                .iter()
                .map(|ix| Card::new(*ix, &database.units[*ix], &database.constants, store))
                .collect(),
        );
        self.line_up(cx);
    }

    /// Lay the cards out for the width at hand, keeping the scroll position
    /// where the lines stay the same.
    fn line_up(&mut self, cx: &mut Context<Self>) {
        let compact = self.store.read(cx).preferences.compact;
        let lines = card::lines(&self.cards, self.per_row, compact);
        if lines == *self.lines {
            self.compare.remeasure();
        } else {
            let top = self.compare.logical_scroll_top();
            self.compare.reset(lines.len());
            if top.item_ix < lines.len() {
                self.compare.scroll_to(top);
            }
            self.lines = Rc::new(lines);
        }
        cx.notify();
    }

    fn toggle(&mut self, unit: usize, cx: &mut Context<Self>) {
        match self.selected.iter().position(|own| *own == unit) {
            Some(place) => {
                self.selected.remove(place);
            }
            None => self.selected.push(unit),
        }
        self.current = Some(unit);
        cx.notify();
    }

    /// Pick all of `units`, or none of them if they are all picked already.
    fn toggle_all(&mut self, units: &[usize], cx: &mut Context<Self>) {
        if units.iter().all(|unit| self.selected.contains(unit)) {
            self.selected.retain(|unit| !units.contains(unit));
        } else {
            for unit in units {
                if !self.selected.contains(unit) {
                    self.selected.push(*unit);
                }
            }
        }
        cx.notify();
    }

    /// A click picks, a double click picks and compares.
    fn clicked(
        &mut self,
        units: &[usize],
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.click_count() >= 2 {
            for unit in units {
                if !self.selected.contains(unit) {
                    self.selected.push(*unit);
                }
            }
            self.open_compare(window, cx);
        } else if let [unit] = units {
            self.toggle(*unit, cx);
        } else {
            self.toggle_all(units, cx);
        }
    }

    fn open_compare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            return;
        }
        self.comparing = true;
        self.compare.scroll_to(ListOffset::default());
        self.deal(cx);
        self.focus.focus(window, cx);
    }

    fn close_compare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.comparing = false;
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Take a unit out of the comparison.
    fn drop_unit(&mut self, unit: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected.retain(|own| *own != unit);
        if self.selected.is_empty() {
            self.close_compare(window, cx);
        } else {
            self.deal(cx);
        }
    }

    fn set_filters(&mut self, change: impl FnOnce(&mut Filters), cx: &mut Context<Self>) {
        change(&mut self.filters);
        widgets::persist_filter(&self.core, FILTER_KEY, self.filters.to_json(), cx);
        self.narrowed(cx);
    }

    /// Letters typed anywhere on the page go to the search, and Escape leaves
    /// the comparison.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if self.comparing {
            if key.key == "escape" && self.focus.contains_focused(window, cx) {
                self.close_compare(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        let modifiers = key.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let search = self.search.read(cx).focus_handle(cx);
        if search.is_focused(window) {
            return;
        }
        let Some(text) = key
            .key_char
            .as_ref()
            .filter(|text| text.chars().all(|letter| letter.is_alphanumeric()))
        else {
            return;
        };
        let text = text.clone();
        search.focus(window, cx);
        self.search
            .update(cx, |input, cx| input.insert(text, window, cx));
        cx.stop_propagation();
    }

    fn filter_bar(&self, colors: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let group = |key: &'static str| {
            div()
                .id(key)
                .role(Role::Group)
                .aria_label(crate::i18n::label(key))
                .flex()
                .flex_none()
        };
        let Filters {
            factions,
            classes,
            techs,
        } = &self.filters;
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(colors.space(4))
            .gap_y(colors.space(1))
            .child(
                group("units.filter.factions").children(FACTIONS.iter().enumerate().map(
                    |(ix, faction)| {
                        let on = factions.contains(&ix);
                        let color = faction_color(faction, colors);
                        filter_mark(
                            ("units-faction", ix),
                            t(&format!("factions.{faction}")),
                            on,
                            on || factions.is_empty(),
                            colors,
                        )
                        .children(faction_emblem_svg(faction).map(|bytes| {
                            Icon::default().data(bytes).size(px(24.)).text_color(color)
                        }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_filters(|filters| toggled(&mut filters.factions, ix), cx)
                        }))
                        .on_key_down(cx.listener(
                            move |this, event: &KeyDownEvent, _, cx| {
                                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                    this.set_filters(
                                        |filters| toggled(&mut filters.factions, ix),
                                        cx,
                                    );
                                    cx.stop_propagation();
                                }
                            },
                        ))
                    },
                )),
            )
            .child(group("units.filter.classes").children(
                UnitClass::ALL.into_iter().enumerate().map(|(ix, class)| {
                    let name = t(class_key(class));
                    let on = classes.contains(&class);
                    filter_mark(
                        ("units-class", ix),
                        name,
                        on,
                        on || classes.is_empty(),
                        colors,
                    )
                    .child(filter_picture(class_picture(class), colors))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_filters(|filters| toggled(&mut filters.classes, class), cx)
                    }))
                    .on_key_down(cx.listener(
                        move |this, event: &KeyDownEvent, _, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                this.set_filters(
                                    |filters| toggled(&mut filters.classes, class),
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        },
                    ))
                }),
            ))
            .child(group("units.filter.techs").children((1u8..=4).map(|tech| {
                let name = tech_name(tech);
                let on = techs.contains(&tech);
                filter_mark(
                    ("units-tech", usize::from(tech)),
                    name,
                    on,
                    on || techs.is_empty(),
                    colors,
                )
                .child(filter_picture(tech_picture(tech), colors))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_filters(|filters| toggled(&mut filters.techs, tech), cx)
                }))
                .on_key_down(cx.listener(
                    move |this, event: &KeyDownEvent, _, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            this.set_filters(|filters| toggled(&mut filters.techs, tech), cx);
                            cx.stop_propagation();
                        }
                    },
                ))
            })))
            .when(!self.filters.is_empty(), |bar| {
                bar.child(
                    crate::controls::button("units-filter-clear")
                        .ghost()
                        .small()
                        .label(t("units.filter.clear"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_filters(|filters| *filters = Filters::default(), cx)
                        })),
                )
            })
    }

    fn version(&self, colors: &Tokens) -> impl IntoElement {
        let version = self
            .database()
            .map(|database| database.constants.version.clone())
            .unwrap_or_default();
        div()
            .ml_auto()
            .flex()
            .flex_none()
            .items_center()
            .gap(colors.space(2))
            .text_size(px(12.))
            .text_color(colors.subtle)
            .when(!version.is_empty(), |row| {
                row.child(t_args("units.version", &[("version", &version)]))
            })
            .child(
                crate::controls::button("units-open-web")
                    .ghost()
                    .small()
                    .icon(icon("external").size(px(14.)))
                    .accessibility_label(t("units.openWeb"))
                    .tooltip(t("units.openWeb"))
                    .on_click(|_, _, cx| cx.open_url(UNIT_DATABASE_URL)),
            )
    }

    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        let count = self.selected.len();
        let bad = self.query.is_err();
        let top = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(colors.space(2))
            .child(settings::layout_switch(&self.store, cx))
            .child(
                crate::controls::button("units-compare")
                    .primary()
                    .h(px(34.))
                    // As wide with and without a selection, so nothing moves.
                    .min_w(px(220.))
                    .disabled(count == 0)
                    .label(if count == 0 {
                        t("units.compare.none")
                    } else {
                        t_count("units.compare.open", count as i64)
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.open_compare(window, cx))),
            )
            .child(
                crate::controls::button("units-clear")
                    .size(px(34.))
                    .icon(icon("close").size(px(15.)))
                    .disabled(count == 0)
                    .accessibility_label(t("units.compare.clear"))
                    .tooltip(t("units.compare.clear"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.selected.clear();
                        cx.notify();
                    })),
            )
            .child(
                div().w(px(240.)).child(
                    widgets::search_field(&self.search, "units.search", &colors)
                        .cleanable(true)
                        .when(bad, |field| field.border_color(colors.error)),
                ),
            )
            .child(self.filter_bar(&colors, cx))
            .child(self.version(&colors))
            .child(settings::overview_settings(&self.store, cx));
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .child(top)
            .when(bad, |page| {
                page.child(
                    div()
                        .id("units-search-error")
                        .role(Role::Alert)
                        .aria_label(crate::i18n::label("units.search.unbalanced"))
                        .text_size(px(12.))
                        .text_color(colors.color("error-text"))
                        .child(t("units.search.unbalanced")),
                )
            })
            .child(self.render_overview(window, cx))
            .into_any_element()
    }
}

fn class_key(class: UnitClass) -> &'static str {
    match class {
        UnitClass::Base => "units.class.base",
        UnitClass::Land => "units.class.land",
        UnitClass::Air => "units.class.air",
        UnitClass::Naval => "units.class.naval",
    }
}

fn tech_name(tech: u8) -> String {
    if tech == 4 {
        t("units.tech.experimental")
    } else {
        format!("T{tech}")
    }
}

/// The site's sign for a class of units.
fn class_picture(class: UnitClass) -> &'static [u8] {
    match class {
        UnitClass::Base => include_bytes!("../../assets/unitdb/base.png"),
        UnitClass::Land => include_bytes!("../../assets/unitdb/land.png"),
        UnitClass::Air => include_bytes!("../../assets/unitdb/air.png"),
        UnitClass::Naval => include_bytes!("../../assets/unitdb/naval.png"),
    }
}

/// The site's sign for a tech level.
fn tech_picture(tech: u8) -> &'static [u8] {
    match tech {
        1 => include_bytes!("../../assets/unitdb/t1.png"),
        2 => include_bytes!("../../assets/unitdb/t2.png"),
        3 => include_bytes!("../../assets/unitdb/t3.png"),
        _ => include_bytes!("../../assets/unitdb/exp.png"),
    }
}

/// A sign of the site, which are light and need a dark ground.
fn filter_picture(bytes: &'static [u8], colors: &Tokens) -> Div {
    div()
        .rounded(colors.radius("sm"))
        .when(!colors.is_dark(), |ground| ground.bg(hsla(0., 0., 0., 0.7)))
        .child(bundled_icon(bytes, 28.))
}

/// A filter that is on or off. `lit` marks what is on show, which without
/// any filter of its kind is everything.
fn filter_mark(
    id: impl Into<ElementId>,
    label: String,
    on: bool,
    lit: bool,
    colors: &Tokens,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_toggled(on.into())
        .tab_index(0)
        .h(px(34.))
        .px(px(3.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .rounded(colors.radius("sm"))
        .border_1()
        .border_color(colors.text.opacity(0.))
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.text)
        .when(!lit, |mark| mark.opacity(0.4))
        .cursor_pointer()
        .hover(|mark| mark.bg(colors.surface_hover).opacity(1.))
        .focus_visible(|mark| mark.border_color(colors.accent))
        .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
}

/// A tooltip of several lines, as wide as its text needs up to a readable
/// measure.
fn explain(text: String) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| {
        let text = text.clone();
        Tooltip::element(move |_, _| {
            div()
                .max_w(px(420.))
                .text_size(px(12.))
                .line_height(relative(1.45))
                .children(text.split('\n').map(|line| {
                    // An empty line keeps two notes apart.
                    if line.is_empty() {
                        div().h(px(6.))
                    } else {
                        div().child(line.to_owned())
                    }
                }))
        })
        .build(window, cx)
    }
}

impl Render for UnitsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = crate::i18n::language();
        if language != self.language {
            self.language = language;
            self.search.update(cx, |input, cx| {
                input.set_placeholder(t("units.search"), window, cx)
            });
            self.deal(cx);
        }
        let colors = tokens(cx).clone();
        let body = match &self.data {
            Data::Loading => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(widgets::muted_line(t("units.loading"), cx))
                .into_any_element(),
            Data::Failed(reason) => widgets::empty_state(
                "units",
                t("units.failed"),
                Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap(colors.space(2))
                        .child(t("units.failedHint"))
                        .child(widgets::failure_line("units-failure", reason, &colors))
                        .child(
                            crate::controls::button("units-failed-web")
                                .ghost()
                                .label(t("units.openWeb"))
                                .on_click(|_, _, cx| cx.open_url(UNIT_DATABASE_URL)),
                        )
                        .into_any_element(),
                ),
                Some(
                    widgets::empty_action_button("units-retry", t("common.retry")).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.data = Data::Loading;
                            this.load(cx);
                            cx.notify();
                        }),
                    ),
                ),
                &colors,
            ),
            Data::Ready(_) if self.comparing => self.render_compare(window, cx),
            Data::Ready(_) => self.browse(window, cx),
        };
        div()
            .id("units-view")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .size_full()
            .flex()
            .flex_col()
            .p(crate::theme::page_padding(cx))
            .child(body)
    }
}

/// The colour a faction's things are marked in.
fn faction_color(faction: &str, colors: &Tokens) -> Hsla {
    faction_unitdb_color(faction, colors)
}

#[cfg(test)]
mod tests {
    use super::{json, Filters, UnitClass};

    #[test]
    fn filters_survive_being_stored() {
        let filters = Filters {
            factions: [1, 3].into(),
            classes: [UnitClass::Air].into(),
            techs: [4].into(),
        };
        assert!(Filters::from_json(&filters.to_json()) == filters);
        assert!(Filters::from_json(&json!({ "techs": [9, "x"] })).is_empty());
    }
}
