//! Every unit at a glance: as build icons in a section per kind of unit, a
//! column per tech level and a row per faction, or as a list by type. A click
//! picks a unit to compare, a double click compares at once.

use faf_domain::protocol::unit_database::catalogue::{self, Section, Shelf};
use faf_domain::protocol::unit_database::Unit;

use super::*;
use crate::views::changelog::widgets::mix_srgb;
use crate::views::unit_pictures::{faction_tile_edge, faction_tile_fill, game_icon_source};

// The site's sizes, which grow with the zoom a wide window gets.
const TILE: f32 = 48.;
const TILE_GAP: f32 = 6.;
/// Between a tier's icons and the line to the next tier.
const TIER_PAD: f32 = 7.;
const TIER_LINE: f32 = 3.;
const FRAME: f32 = 2.;
const SHELF_PAD: f32 = 8.;
/// Above the icons, for the buttons that pick a column.
const COLUMN_BUTTON: f32 = 16.;
/// The narrowest a column of the list by type gets.
const TYPE_COLUMN: f32 = 350.;
const TYPE_ROW: f32 = 27.;
const SMALL_ICON: f32 = 22.;
const SMALL_GAP: f32 = 3.;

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
    /// How much larger than on the site everything is drawn.
    zoom: f32,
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

    /// How many lines the block takes in the list by type.
    fn lines(&self) -> usize {
        self.columns().max(1)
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
    fn width(&self, zoom: f32) -> f32 {
        let (tile, gap) = (at(TILE, zoom), at(TILE_GAP, zoom));
        let tiers: f32 = self
            .blocks
            .iter()
            .map(|block| block.columns() as f32 * (tile + gap) - gap)
            .sum();
        let lines = self.blocks.len().saturating_sub(1) as f32;
        let icons = tiers + lines * (2. * at(TIER_PAD, zoom) + TIER_LINE);
        // A section narrowed to an icon or two is as wide as its title.
        let title = section_title(self.section).chars().count() as f32 * 10. * zoom.max(1.);
        // A little to spare, as widths are rounded to whole pixels.
        icons.max(title) + 2. * (at(SHELF_PAD, zoom) + FRAME) + 2.
    }
}

/// A size at a zoom, in whole pixels so icons stay sharp.
fn at(size: f32, zoom: f32) -> f32 {
    (size * zoom).round()
}

/// Which sections share a row. Land, Air and Naval each start the next row as
/// long as they are not placed, filled up with the sections that leave the
/// least of it empty, as the site does (`useOptimalLayout.js`).
fn pack(sections: &[(Section, f32)], gap: f32, width: f32) -> Vec<Vec<usize>> {
    let rank = |ix: usize| {
        [Section::Land, Section::Air, Section::Naval]
            .iter()
            .position(|own| *own == sections[ix].0)
            .unwrap_or(3)
    };
    let wide = |ix: usize| sections[ix].1.min(width);
    let mut left: Vec<usize> = (0..sections.len()).collect();
    left.sort_by_key(|ix| rank(*ix));
    let mut rows = Vec::new();
    while let Some(first) = left.first().copied() {
        let fixed = (rank(first) < 3).then_some(0);
        let mut best = (0., 1u32);
        for choice in 1u32..1 << left.len() {
            if fixed.is_some_and(|place| choice & (1 << place) == 0) {
                continue;
            }
            let chosen = (0..left.len()).filter(|place| choice & (1 << place) != 0);
            let used = chosen.map(|place| wide(left[place]) + gap).sum::<f32>() - gap;
            if used <= width && used > best.0 {
                best = (used, choice);
            }
        }
        let mut row: Vec<usize> = Vec::new();
        let mut place = 0;
        left.retain(|ix| {
            let chosen = best.1 & (1 << place) != 0;
            place += 1;
            if chosen {
                row.push(*ix);
            }
            !chosen
        });
        row.sort_by(|a, b| rank(*a).cmp(&rank(*b)).then(wide(*b).total_cmp(&wide(*a))));
        rows.push(row);
    }
    rows
}

/// What the units stand on: darker than the page, so the icons stand out.
pub(super) fn ground(colors: &Tokens) -> Hsla {
    if colors.is_dark() {
        mix_srgb(colors.bg, hsla(0., 0., 0., 1.), 0.5)
    } else {
        colors.surface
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
        let mut zoom = zoom_for(width);
        // In a small window the icons shrink until the widest section fits.
        while !by_type && zoom > 0.6 && boxes.iter().any(|own| own.width(zoom) > width) {
            zoom -= 0.02;
        }
        self.overview.zoom = zoom;
        let mut groups: Vec<Vec<Shelved>> = Vec::new();
        if by_type {
            let columns = (((width + gap) / (at(TYPE_COLUMN, zoom) + gap)).floor() as usize)
                .clamp(1, boxes.len().max(1));
            let mut heights = vec![0usize; columns];
            groups.resize_with(columns, Vec::new);
            for own in boxes {
                // The shortest column so far takes the next section; a title
                // is as high as two rows.
                let column = (0..columns).min_by_key(|ix| heights[*ix]).unwrap_or(0);
                heights[column] += own.blocks.iter().map(Block::lines).sum::<usize>() + 2;
                groups[column].push(own);
            }
        } else {
            let widths: Vec<(Section, f32)> = boxes
                .iter()
                .map(|own| (own.section, own.width(zoom)))
                .collect();
            let mut boxes: Vec<Option<Shelved>> = boxes.into_iter().map(Some).collect();
            groups = pack(&widths, gap, width)
                .into_iter()
                .map(|row| row.into_iter().filter_map(|ix| boxes[ix].take()).collect())
                .collect();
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
            .w_full()
            .flex_wrap()
            .items_start()
            .gap(colors.space(3))
            .pb(colors.space(3))
            .children(group.iter().map(|own| {
                panel(
                    section_title(own.section),
                    true,
                    self.overview.zoom,
                    &colors,
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .px(px(at(SHELF_PAD, self.overview.zoom)))
                        .pb(px(at(SHELF_PAD, self.overview.zoom)))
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
        let zoom = self.overview.zoom;
        let (tile, gap) = (px(at(TILE, zoom)), px(at(TILE_GAP, zoom)));
        let hovered = SharedString::from(format!("units-tier-{row}-{:?}-{place}", own.section));
        let last = place + 1 == own.blocks.len();
        div()
            .id(hovered.clone())
            .group(hovered.clone())
            .relative()
            .pt(px(COLUMN_BUTTON))
            .flex()
            .flex_col()
            .gap(gap)
            .when(place > 0, |tier| tier.pl(px(at(TIER_PAD, zoom))))
            .when(!last, |tier| {
                tier.pr(px(at(TIER_PAD, zoom) + TIER_LINE)).child(
                    // Beside the icons only, not the buttons above them.
                    div()
                        .absolute()
                        .top(px(COLUMN_BUTTON))
                        .bottom_0()
                        .right_0()
                        .border_r(px(TIER_LINE))
                        .border_dashed()
                        .border_color(colors.text.opacity(0.7)),
                )
            })
            .child(
                // Out of the way until the pointer is over the tier.
                div()
                    .id("actions")
                    .absolute()
                    .top_0()
                    .opacity(0.)
                    .group_hover(hovered, |buttons| buttons.opacity(1.))
                    .flex()
                    .gap(gap)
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
                            .w(tile)
                            .h(px(COLUMN_BUTTON))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(colors.radius("sm"))
                            .cursor_pointer()
                            .text_color(colors.muted)
                            .hover(|button| button.bg(colors.surface_hover).text_color(colors.text))
                            .child(icon("plus").size(px(11.)))
                            .on_click(cx.listener(move |this, event, window, cx| {
                                this.clicked(&members, event, window, cx)
                            }))
                    })),
            )
            .children(block.rows.iter().map(|(_, members)| {
                div().flex().gap(gap).children(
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
        let glow = mix_srgb(fill, color, 0.5);
        self.pickable(
            index,
            unit,
            portrait(unit, at(TILE, self.overview.zoom), &self.game_path, colors)
                .id(("unit", index)),
            cx,
        )
        .when(picked, |tile| tile.bg(glow).border_2().border_color(color))
        .hover(|tile| tile.bg(if picked { glow } else { lit }))
        .focus_visible(|tile| tile.border_2().border_color(colors.accent))
        .when(unit.shows_headquarters(), |tile| {
            tile.child(
                div()
                    .absolute()
                    .right(px(1.))
                    .top(px(1.))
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
        let zoom = self.overview.zoom;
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
        div()
            .id(("units-shelf-column", column))
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .children(
                self.overview.groups[column]
                    .iter()
                    .enumerate()
                    .map(|(group_ix, own)| {
                        panel(section_title(own.section), false, zoom, &colors)
                            .w_full()
                            .child(
                                div()
                                    .id(("units-shelf-group", group_ix))
                                    .flex()
                                    .flex_col()
                                    .pb(px(6.))
                                    .children(own.blocks.iter().enumerate().map(|(ix, block)| {
                                        let members = block.units();
                                        let picked =
                                            members.iter().any(|unit| self.selected.contains(unit));
                                        div()
                                            .id(("units-shelf-row", ix))
                                            .flex()
                                            .items_start()
                                            .px(px(at(SHELF_PAD, zoom)))
                                            .when(picked, |row| row.bg(colors.surface_hover))
                                            .hover(|row| row.bg(colors.surface_hover))
                                            .children(FACTIONS.iter().map(|faction| {
                                                let units = block
                                                    .rows
                                                    .iter()
                                                    .find(|(name, _)| name == faction)
                                                    .map(|(_, units)| units.as_slice())
                                                    .unwrap_or_default();
                                                // Several units of one faction stand below
                                                // each other, so the names stay in line.
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .flex_none()
                                                    .w(px(at(SMALL_ICON, zoom) + SMALL_GAP))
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
                                                    .text_size(px(15. * zoom))
                                                    .line_height(px(at(TYPE_ROW, zoom)))
                                                    .text_color(colors.text)
                                                    .cursor_pointer()
                                                    .child(block.name.clone())
                                                    .on_click(cx.listener(
                                                        move |this, event, window, cx| {
                                                            this.clicked(
                                                                &members, event, window, cx,
                                                            )
                                                        },
                                                    )),
                                            )
                                    })),
                            )
                    }),
            )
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
            .w(px(at(SMALL_ICON, self.overview.zoom)))
            .h(px(at(TYPE_ROW, self.overview.zoom)))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(colors.radius("sm"))
            .border_1()
            .border_color(if picked { color } else { color.opacity(0.) })
            .when(picked, |tile| tile.bg(color.opacity(0.2)))
            .children(strategic(
                unit,
                at(SMALL_ICON, self.overview.zoom) - 2.,
                &self.game_path,
            ));
        self.pickable(index, unit, tile, cx)
            .hover(|tile| tile.bg(color.opacity(0.2)))
            .focus_visible(|tile| tile.border_color(colors.accent))
    }
}

/// A titled frame around a section, strong and with its title in the middle
/// around build icons.
fn panel(title: String, strong: bool, zoom: f32, colors: &Tokens) -> Div {
    let frame = colors.text;
    div()
        .max_w_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(ground(colors))
        .map(|panel| {
            if strong {
                panel
                    .border(px(FRAME))
                    .border_color(frame.opacity(0.42))
                    .rounded(colors.radius("md"))
            } else {
                panel
                    .border_1()
                    .border_color(frame.opacity(0.2))
                    .rounded(colors.radius("sm"))
            }
        })
        .child(
            div()
                .id(SharedString::from(format!("units-section-{title}")))
                .role(Role::Heading)
                .aria_level(2)
                .aria_label(title.clone())
                .px(px(at(SHELF_PAD, zoom)))
                .pt(px(at(6., zoom)))
                .map(|heading| {
                    if strong {
                        heading.text_center().text_size(px(16. * zoom.max(1.)))
                    } else {
                        heading.pb(px(at(4., zoom))).text_size(px(18. * zoom))
                    }
                })
                .font_weight(FontWeight::BOLD)
                .text_color(colors.text)
                .child(title),
        )
}

#[cfg(test)]
mod tests {
    use super::{pack, Section};

    #[test]
    fn rows_start_with_the_main_sections_and_fill_up() {
        let sections = [
            (Section::Land, 600.),
            (Section::Air, 500.),
            (Section::Weapons, 300.),
            (Section::Support, 390.),
            (Section::Economy, 480.),
        ];
        assert_eq!(
            pack(&sections, 10., 1000.),
            [vec![0, 3], vec![1, 4], vec![2]]
        );
        // Wider than the window: a row of its own.
        assert_eq!(pack(&sections[..2], 10., 400.), [[0], [1]]);
    }
}
