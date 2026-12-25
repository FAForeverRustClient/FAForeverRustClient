//! Every unit at a glance: as build icons in a section per kind of unit, a
//! column per tech level and a row per faction, or as a list by type. A click
//! picks a unit to compare, a double click compares at once.

use faf_domain::protocol::unit_database::catalogue::{self, Section, Shelf};
use faf_domain::protocol::unit_database::Unit;

use super::*;
use crate::views::changelog::widgets::mix_srgb;
use crate::views::unit_pictures::{faction_tile_edge, faction_tile_fill, game_icon_source};

const TILE: f32 = 42.;
const TILE_GAP: f32 = 4.;
const BLOCK_PAD: f32 = 9.;
const SHELF_PAD: f32 = 10.;
/// The narrowest a column of the list by type gets.
const TYPE_COLUMN: f32 = 330.;
const TYPE_ROW: f32 = 26.;
const SMALL_ICON: f32 = 22.;

/// A tech level or a type: its name, and each faction's units.
struct Block {
    name: String,
    rows: Vec<(&'static str, Vec<usize>)>,
}

struct Shelved {
    section: Section,
    blocks: Vec<Block>,
}

/// The overview as laid out for a width.
#[derive(Default)]
pub(super) struct Layout {
    pub outdated: bool,
    width: f32,
    /// The sections side by side in each row (build icons) or below each
    /// other in each column (list by type).
    groups: Vec<Vec<Shelved>>,
    /// The units as the arrow keys walk them, with the row of the list.
    walk: Vec<(usize, Vec<usize>)>,
    list: Option<ListState>,
    scroll: ScrollHandle,
}

impl Layout {
    fn list(&mut self) -> ListState {
        self.list
            .get_or_insert_with(|| ListState::new(0, ListAlignment::Top, px(400.)))
            .clone()
    }
}

fn owned(shelf: &Shelf<'_>, units: &[Unit]) -> Shelved {
    let place = |unit: &Unit| {
        units
            .binary_search_by(|own| own.id.as_str().cmp(&unit.id))
            .ok()
            .or_else(|| units.iter().position(|own| own.id == unit.id))
    };
    Shelved {
        section: shelf.section,
        blocks: shelf
            .blocks
            .iter()
            .map(|block| Block {
                name: {
                    // Commanders are sorted with the first tech level and
                    // have none of their own.
                    let ranked = block
                        .rows
                        .iter()
                        .flat_map(|row| &row.units)
                        .any(|unit| unit.has_tech);
                    block
                        .name
                        .strip_prefix("T1 ")
                        .filter(|_| !ranked)
                        .unwrap_or(&block.name)
                        .to_owned()
                },
                rows: block
                    .rows
                    .iter()
                    .filter_map(|row| {
                        let faction = FACTIONS.into_iter().find(|own| *own == row.faction)?;
                        let units = row.units.iter().filter_map(|unit| place(unit)).collect();
                        Some((faction, units))
                    })
                    .collect(),
            })
            .collect(),
    }
}

fn section_title(section: Section) -> String {
    t(match section {
        Section::Land => "units.group.land",
        Section::Air => "units.group.air",
        Section::Naval => "units.group.naval",
        Section::Construction => "units.group.construction",
        Section::Weapons => "units.group.weapons",
        Section::Support => "units.group.support",
        Section::Intelligence => "units.group.intelligence",
        Section::Economy => "units.group.economy",
        Section::Factories => "units.group.factories",
        Section::Experimental => "units.group.experimental",
        Section::Other => "units.group.other",
    })
}

impl Block {
    fn columns(&self) -> usize {
        self.rows
            .iter()
            .map(|(_, units)| units.len())
            .max()
            .unwrap_or(0)
    }

    fn units(&self) -> Vec<usize> {
        self.rows
            .iter()
            .flat_map(|(_, units)| units.iter().copied())
            .collect()
    }
}

impl Shelved {
    /// How wide the section's build icons are on one line.
    fn width(&self) -> f32 {
        self.blocks
            .iter()
            .map(|block| {
                block.columns() as f32 * (TILE + TILE_GAP) - TILE_GAP + 2. * BLOCK_PAD + 1.
            })
            .sum::<f32>()
            + 2. * SHELF_PAD
    }
}

/// The build icon of the installed game, or the unit's id without one.
fn picture(unit: &Unit, size: f32, game_path: &str, colors: &Tokens) -> AnyElement {
    let id = unit.id.clone();
    let muted = colors.muted;
    img(game_icon_source(
        game_path.to_owned(),
        format!("unit-{}", unit.id),
    ))
    .size(px(size))
    .object_fit(ObjectFit::Contain)
    .with_fallback(move || {
        div()
            .size(px(size))
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .text_size(px(11.))
            .text_color(muted)
            .child(id.clone())
            .into_any_element()
    })
    .into_any_element()
}

fn strategic(unit: &Unit, size: f32, game_path: &str) -> Option<AnyElement> {
    (!unit.strategic_icon.is_empty()).then(|| {
        img(game_icon_source(
            game_path.to_owned(),
            format!("strategic-{}-{}", unit.faction, unit.strategic_icon),
        ))
        .max_w(px(size))
        .max_h(px(size))
        .object_fit(ObjectFit::ScaleDown)
        .with_fallback(|| div().into_any_element())
        .into_any_element()
    })
}

/// A unit's picture on its faction's tile, with its strategic icon.
pub(super) fn portrait(unit: &Unit, size: f32, game_path: &str, colors: &Tokens) -> Div {
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .rounded(colors.radius("sm"))
        .bg(faction_tile_fill(&unit.faction, colors))
        .border_1()
        .border_color(faction_tile_edge(&unit.faction, colors))
        .child(picture(unit, size - 4., game_path, colors))
        .children(strategic(unit, 18., game_path).map(|mark| {
            div()
                .absolute()
                .top(px(2.))
                .left(px(2.))
                .size(px(18.))
                .flex()
                .child(mark)
        }))
}

impl UnitsView {
    /// Lay the overview out again if what it shows, or its width, changed.
    fn arrange(&mut self, width: f32, cx: &mut Context<Self>) {
        if !self.overview.outdated && self.overview.width == width {
            return;
        }
        let Some(database) = self.database().cloned() else {
            return;
        };
        let store = self.store.read(cx);
        let by_type = store.preferences.by_type;
        // A search being typed with an open bracket keeps every unit in view.
        let shown: Vec<&Unit> = database
            .units
            .iter()
            .filter(|unit| {
                self.filters.allows(unit)
                    && self.query.as_ref().map_or(true, |query| {
                        query.finds(unit, &store.preferences.search_fields)
                    })
            })
            .collect();
        let shelves = if by_type {
            catalogue::by_type(&shown, &database.units)
        } else {
            catalogue::by_tier(&shown)
        };
        let boxes: Vec<Shelved> = shelves
            .iter()
            .map(|shelf| owned(shelf, &database.units))
            .collect();
        let gap = f32::from(tokens(cx).space(3));
        let mut groups: Vec<Vec<Shelved>> = Vec::new();
        if by_type {
            let columns = (((width + gap) / (TYPE_COLUMN + gap)).floor() as usize).max(1);
            let mut heights = vec![0usize; columns];
            groups.resize_with(columns, Vec::new);
            for own in boxes {
                // The shortest column so far takes the next section; a title
                // is as high as two rows.
                let column = (0..columns).min_by_key(|ix| heights[*ix]).unwrap_or(0);
                heights[column] += own.blocks.len() + 2;
                groups[column].push(own);
            }
        } else {
            let mut free = 0.;
            for own in boxes {
                let needed = own.width();
                if groups.is_empty() || needed > free {
                    groups.push(Vec::new());
                    free = width;
                }
                free -= needed + gap;
                groups.last_mut().expect("a group was just added").push(own);
            }
        }
        let mut walk = Vec::new();
        for (row, group) in groups.iter().enumerate() {
            for block in group.iter().flat_map(|own| &own.blocks) {
                if by_type {
                    walk.push((row, block.units()));
                } else {
                    walk.extend(block.rows.iter().map(|(_, units)| (row, units.clone())));
                }
            }
        }
        let same_width = self.overview.width == width;
        let list = self.overview.list();
        if list.item_count() != groups.len() || !same_width {
            list.reset(groups.len());
        } else {
            list.remeasure();
        }
        let reachable = |unit: &usize| {
            walk.iter()
                .any(|(_, units): &(usize, Vec<usize>)| units.contains(unit))
        };
        if !self.current.as_ref().is_some_and(reachable) {
            self.current = walk.first().and_then(|(_, units)| units.first().copied());
        }
        self.overview.outdated = false;
        self.overview.width = width;
        self.overview.groups = groups;
        self.overview.walk = walk;
    }

    pub(super) fn render_overview(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = tokens(cx).clone();
        let width = widgets::workspace_width(window, cx)
            - 2. * f32::from(crate::theme::page_padding(cx))
            - f32::from(crate::scrollbars::GUTTER);
        self.arrange(width, cx);
        let frame = div()
            .id("units-overview")
            .role(Role::Group)
            .aria_label(crate::i18n::label("units.overview"))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col();
        if self.overview.walk.is_empty() {
            return frame
                .child(widgets::empty_state(
                    "units",
                    t("units.noMatch"),
                    None,
                    None,
                    &colors,
                ))
                .into_any_element();
        }
        if self.store.read(cx).preferences.by_type {
            let columns: Vec<AnyElement> = (0..self.overview.groups.len())
                .map(|column| self.type_column(column, cx))
                .collect();
            return frame
                .child(
                    crate::scrollbars::panel(
                        div()
                            .id("units-types")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll(),
                        Some(&self.overview.scroll),
                    )
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap(colors.space(3))
                            .pr(crate::scrollbars::GUTTER)
                            .children(columns),
                    ),
                )
                .into_any_element();
        }
        let state = self.overview.list();
        frame
            .child(
                crate::scrollbars::variable(
                    state.clone(),
                    list(state, cx.processor(Self::render_shelves))
                        .flex_1()
                        .min_h_0()
                        .w_full(),
                )
                .with_gutter(),
            )
            .into_any_element()
    }

    fn render_shelves(
        &mut self,
        row: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = tokens(cx).clone();
        let Some(database) = self.database().cloned() else {
            return div().into_any_element();
        };
        let Some(group) = self.overview.groups.get(row) else {
            return div().into_any_element();
        };
        // The focus handles are made as tiles come into view, which the
        // borrowed layout does not allow while it is drawn.
        let shown: Vec<usize> = group
            .iter()
            .flat_map(|own| own.blocks.iter().flat_map(Block::units))
            .collect();
        for unit in shown {
            self.tile_focus
                .entry(unit)
                .or_insert_with(|| cx.focus_handle());
        }
        let group = &self.overview.groups[row];
        div()
            .flex()
            .flex_wrap()
            .items_start()
            .gap(colors.space(3))
            .pb(colors.space(3))
            .children(group.iter().map(|own| {
                panel(section_title(own.section), &colors).child(
                    div()
                        .flex()
                        .flex_wrap()
                        .px(px(SHELF_PAD))
                        .pb(px(8.))
                        .children(own.blocks.iter().enumerate().map(|(ix, block)| {
                            self.tier(row, own, ix, block, &database.units, &colors, cx)
                        })),
                )
            }))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn tier(
        &self,
        row: usize,
        own: &Shelved,
        place: usize,
        block: &Block,
        units: &[Unit],
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(TILE_GAP))
            .px(px(BLOCK_PAD))
            .when(place > 0, |tier| {
                tier.border_l_1()
                    .border_dashed()
                    .border_color(colors.border_strong)
            })
            .child(
                div()
                    .flex()
                    .gap(px(TILE_GAP))
                    .children((0..block.columns()).map(|column| {
                        let members: Vec<usize> = block
                            .rows
                            .iter()
                            .filter_map(|(_, units)| units.get(column).copied())
                            .collect();
                        let label = t_args(
                            "units.pickColumn",
                            &[("tech", &block.name), ("count", &(column + 1).to_string())],
                        );
                        div()
                            .id(SharedString::from(format!(
                                "units-column-{row}-{:?}-{place}-{column}",
                                own.section
                            )))
                            .role(Role::Button)
                            .aria_label(label)
                            .w(px(TILE))
                            .h(px(16.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(colors.radius("sm"))
                            .cursor_pointer()
                            .text_color(colors.subtle)
                            .hover(|button| button.bg(colors.surface_hover).text_color(colors.text))
                            .child(icon("plus").size(px(11.)))
                            .on_click(cx.listener(move |this, event, window, cx| {
                                this.clicked(&members, event, window, cx)
                            }))
                    })),
            )
            .children(block.rows.iter().map(|(_, members)| {
                div().flex().gap(px(TILE_GAP)).children(
                    members
                        .iter()
                        .map(|ix| self.tile(*ix, &units[*ix], colors, cx)),
                )
            }))
            .into_any_element()
    }

    fn tile(
        &self,
        index: usize,
        unit: &Unit,
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let picked = self.selected.contains(&index);
        let fill = faction_tile_fill(&unit.faction, colors);
        let lit = mix_srgb(fill, colors.text, 0.14);
        let color = faction_color(&unit.faction, colors);
        self.pickable(
            index,
            unit,
            portrait(unit, TILE, &self.game_path, colors).id(("unit", index)),
            cx,
        )
        .when(picked, |tile| tile.bg(lit).border_2().border_color(color))
        .hover(|tile| tile.bg(lit))
        .focus_visible(|tile| tile.border_2().border_color(colors.accent))
        .when(unit.shows_headquarters(), |tile| {
            tile.child(
                div()
                    .absolute()
                    .right(px(1.))
                    .bottom(px(0.))
                    .px(px(2.))
                    .rounded(px(2.))
                    .bg(fill)
                    .text_size(px(11.))
                    .line_height(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(colors.text)
                    .child("HQ"),
            )
        })
    }

    /// What every picture of a unit in the overview does.
    fn pickable(
        &self,
        index: usize,
        unit: &Unit,
        tile: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = unit.full_name();
        let label = format!("{name} \u{b7} {}", unit.id);
        tile.role(Role::Button)
            .aria_label(label.clone())
            .aria_toggled(self.selected.contains(&index).into())
            .when_some(self.tile_focus.get(&index), |tile, focus| {
                tile.track_focus(&focus.clone().tab_stop(self.current == Some(index)))
            })
            .cursor_pointer()
            .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
            .on_click(
                cx.listener(move |this, event, window, cx| {
                    this.clicked(&[index], event, window, cx)
                }),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                this.tile_key(index, event, window, cx)
            }))
    }

    /// The arrow keys walk the units, Enter picks and Shift+Enter compares.
    fn tile_key(
        &mut self,
        index: usize,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let walk = &self.overview.walk;
        let Some((line, place)) = walk.iter().enumerate().find_map(|(line, (_, units))| {
            Some((line, units.iter().position(|unit| *unit == index)?))
        }) else {
            return;
        };
        let at = |line: usize, place: usize| {
            let (row, units) = walk.get(line)?;
            Some((*row, *units.get(place.min(units.len().checked_sub(1)?))?))
        };
        let next = match event.keystroke.key.as_str() {
            "left" if place > 0 => at(line, place - 1),
            "left" => line.checked_sub(1).and_then(|line| at(line, usize::MAX)),
            "right" if place + 1 < walk[line].1.len() => at(line, place + 1),
            "right" => at(line + 1, 0),
            "up" => line.checked_sub(1).and_then(|line| at(line, place)),
            "down" => at(line + 1, place),
            "enter" if modifiers.shift => {
                if !self.selected.contains(&index) {
                    self.selected.push(index);
                }
                self.open_compare(window, cx);
                cx.stop_propagation();
                return;
            }
            "enter" | "space" => {
                self.toggle(index, cx);
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        if let Some((row, unit)) = next {
            self.current = Some(unit);
            if !self.store.read(cx).preferences.by_type {
                self.overview.list().scroll_to_reveal_item(row);
            }
            self.tile_focus
                .entry(unit)
                .or_insert_with(|| cx.focus_handle())
                .focus(window, cx);
            cx.notify();
        }
    }

    fn type_column(&mut self, column: usize, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        let Some(database) = self.database().cloned() else {
            return div().into_any_element();
        };
        let shown: Vec<usize> = self.overview.groups[column]
            .iter()
            .flat_map(|own| own.blocks.iter().flat_map(Block::units))
            .collect();
        for unit in shown {
            self.tile_focus
                .entry(unit)
                .or_insert_with(|| cx.focus_handle());
        }
        // As wide in every row as the most units a faction has of one type.
        let wide = |own: &Shelved, faction: &str| {
            own.blocks
                .iter()
                .flat_map(|block| &block.rows)
                .filter(|(name, _)| *name == faction)
                .map(|(_, units)| units.len())
                .max()
                .unwrap_or(0)
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .children(self.overview.groups[column].iter().map(|own| {
                panel(section_title(own.section), &colors).w_full().child(
                    div()
                        .flex()
                        .flex_col()
                        .pb(px(6.))
                        .children(own.blocks.iter().enumerate().map(|(ix, block)| {
                            let members = block.units();
                            let picked = members.iter().any(|unit| self.selected.contains(unit));
                            div()
                                .flex()
                                .items_center()
                                .min_h(px(TYPE_ROW))
                                .px(px(SHELF_PAD))
                                .when(picked, |row| row.bg(colors.surface_raised))
                                .children(FACTIONS.iter().map(|faction| {
                                    let units = block
                                        .rows
                                        .iter()
                                        .find(|(name, _)| name == faction)
                                        .map(|(_, units)| units.as_slice())
                                        .unwrap_or_default();
                                    div()
                                        .flex()
                                        .flex_none()
                                        .min_w(px(wide(own, faction) as f32 * (SMALL_ICON + 2.)))
                                        .gap(px(2.))
                                        .children(units.iter().map(|unit| {
                                            self.small_tile(
                                                *unit,
                                                &database.units[*unit],
                                                &colors,
                                                cx,
                                            )
                                        }))
                                }))
                                .child(
                                    div()
                                        .id(SharedString::from(format!(
                                            "units-type-{:?}-{ix}",
                                            own.section
                                        )))
                                        .role(Role::Button)
                                        .aria_label(block.name.clone())
                                        .flex_1()
                                        .min_w_0()
                                        .ml(px(8.))
                                        .truncate()
                                        .text_size(px(13.))
                                        .text_color(if picked { colors.text } else { colors.muted })
                                        .cursor_pointer()
                                        .hover(|name| name.text_color(colors.text))
                                        .child(block.name.clone())
                                        .on_click(cx.listener(move |this, event, window, cx| {
                                            this.clicked(&members, event, window, cx)
                                        })),
                                )
                        })),
                )
            }))
            .into_any_element()
    }

    fn small_tile(
        &self,
        index: usize,
        unit: &Unit,
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let picked = self.selected.contains(&index);
        let color = faction_color(&unit.faction, colors);
        let tile = div()
            .id(("unit", index))
            .size(px(SMALL_ICON))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(colors.radius("sm"))
            .border_1()
            .border_color(if picked { color } else { color.opacity(0.) })
            .when(picked, |tile| tile.bg(color.opacity(0.2)))
            .children(strategic(unit, SMALL_ICON - 4., &self.game_path));
        self.pickable(index, unit, tile, cx)
            .hover(|tile| tile.bg(color.opacity(0.2)))
            .focus_visible(|tile| tile.border_color(colors.accent))
    }
}

/// A titled frame around a section.
fn panel(title: String, colors: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
        .rounded(colors.radius("md"))
        .child(
            div()
                .id(SharedString::from(format!("units-section-{title}")))
                .role(Role::Heading)
                .aria_level(2)
                .aria_label(title.clone())
                .px(px(SHELF_PAD + BLOCK_PAD))
                .pt(px(8.))
                .pb(px(4.))
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text)
                .child(title),
        )
}
