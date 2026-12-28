//! The unit cards, side by side. Every card of a row has the same section on
//! the same line, so a value is always beside its counterparts.

use faf_domain::protocol::unit_database::Unit;

use super::card::{Bar, Content, Costs, Item, SectionKind, Slot, Upgrade};
use super::offense::{Column, Head, Row, Table};
use super::*;
use crate::views::unit_pictures::{faction_tile_edge, faction_tile_fill};

/// The narrowest card, plus what each optional weapon column asks for.
const CARD: f32 = 384.;
const CARD_PER_COLUMN: f32 = 16.;
/// How far a card grows into spare room.
const CARD_MOST: f32 = 1.1;
const PAD: f32 = 10.;

const MASS: &[u8] = include_bytes!("../../../assets/unitdb/mass.png");
const ENERGY: &[u8] = include_bytes!("../../../assets/unitdb/energy.png");
const BUILD_TIME: &[u8] = include_bytes!("../../../assets/unitdb/buildtime.svg");

/// The site's bars, from top to bottom (`LineItem.vue`), and their text.
const HEALTH: [u32; 4] = [0x90ee90, 0x008000, 0x006400, 0x90ee90];
const SHIELD: [u32; 7] = [
    0x00ced1, 0x008b8b, 0x006b6b, 0x005b5b, 0x006b6b, 0x008b8b, 0x00ced1,
];
const BAR_TEXT: u32 = 0xc8f7c5;

/// Where a unit's blueprint stands for the version the players have.
fn blueprint_url(id: &str) -> String {
    format!("https://github.com/FAForever/fa/blob/deploy/faf/units/{id}/{id}_unit.bp")
}

impl UnitsView {
    pub(super) fn render_compare(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = tokens(cx).clone();
        let gap = f32::from(colors.space(2));
        let width = widgets::workspace_width(window, cx)
            - 2. * f32::from(crate::theme::page_padding(cx))
            - f32::from(crate::scrollbars::GUTTER);
        let preferences = &self.store.read(cx).preferences;
        let extra = [
            preferences.muzzle_velocity,
            preferences.firing_tolerance,
            preferences.turret_yaw,
        ]
        .into_iter()
        .filter(|on| *on)
        .count();
        self.zoom = zoom_for(width);
        self.card = (CARD + extra as f32 * CARD_PER_COLUMN) * self.zoom;
        let card = self.card;
        let per_row = (((width + gap) / (card + gap)).floor() as usize).max(1);
        if per_row != self.per_row {
            self.per_row = per_row;
            self.line_up(cx);
        }
        let toolbar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(colors.space(2))
            .child(
                crate::controls::button("units-back")
                    .h(px(34.))
                    .icon(icon("arrowLeft").size(px(15.)))
                    .label(t("units.compare.back"))
                    .on_click(cx.listener(|this, _, window, cx| this.close_compare(window, cx))),
            )
            .child(settings::section_settings(&self.store, cx))
            .child(self.version(&colors))
            .child(settings::compare_settings(&self.store, cx));
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .child(toolbar)
            .child(
                div()
                    .id("units-cards")
                    .role(Role::Group)
                    .aria_label(crate::i18n::label("units.compare.cards"))
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        crate::scrollbars::variable(
                            self.compare.clone(),
                            list(self.compare.clone(), cx.processor(Self::render_line))
                                .flex_1()
                                .min_h_0()
                                .w_full(),
                        )
                        .with_gutter(),
                    ),
            )
            .into_any_element()
    }

    fn render_line(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = tokens(cx).clone();
        let (cards, lines) = (self.cards.clone(), self.lines.clone());
        let (Some(line), Some(database)) = (lines.get(index), self.database().cloned()) else {
            return div().into_any_element();
        };
        let gap = f32::from(colors.space(2));
        let space = widgets::workspace_width(window, cx)
            - 2. * f32::from(crate::theme::page_padding(cx))
            - f32::from(crate::scrollbars::GUTTER);
        let columns = self.per_row.max(1) as f32;
        let width = ((space - gap * (columns - 1.)) / columns).min(self.card * CARD_MOST);
        let zoom = self.zoom;
        let pad = px(PAD * zoom);
        let first = line.sections.first() == Some(&SectionKind::Header);
        let titles = !self.store.read(cx).preferences.hide_titles;
        div()
            .flex()
            .gap(px(gap))
            .when(line.last, |row| row.pb(colors.space(3)))
            .children(cards[line.cards.clone()].iter().map(|card| {
                let Some(unit) = database.units.get(card.unit) else {
                    return div().into_any_element();
                };
                let own: Vec<(SectionKind, &Content)> = line
                    .sections
                    .iter()
                    .filter_map(|kind| Some((*kind, card.section(*kind)?)))
                    .collect();
                let half = own.len() > 1;
                div()
                    .w(px(width))
                    .flex_none()
                    .flex()
                    .bg(overview::ground(&colors))
                    .border_x_1()
                    .border_color(faction_tile_edge(&unit.faction, &colors))
                    .when(first, |cell| {
                        cell.border_t_1().rounded_t(colors.radius("md"))
                    })
                    .when(line.last, |cell| {
                        cell.border_b_1().rounded_b(colors.radius("md"))
                    })
                    .when(own.is_empty(), |cell| {
                        cell.child(div().flex_1().bg(faction_tile_fill(&unit.faction, &colors)))
                    })
                    .children(own.into_iter().map(|(kind, content)| {
                        let content =
                            self.section(card.unit, unit, kind, content, half, width, &colors, cx);
                        if kind == SectionKind::Header {
                            return div()
                                .flex_1()
                                .min_w_0()
                                // As high as the highest header of the row.
                                .bg(faction_tile_fill(&unit.faction, &colors))
                                .child(content);
                        }
                        div()
                            .flex_1()
                            // Halves of one width, however long their values.
                            .flex_basis(px(0.))
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .bg(faction_tile_fill(&unit.faction, &colors))
                            .when(titles && kind != SectionKind::Defense, |cell| {
                                cell.child(section_title(card.unit, unit, kind, zoom, &colors))
                            })
                            .child(
                                div()
                                    // The upgrades run from edge to edge.
                                    .when(kind != SectionKind::Upgrades, |body| {
                                        let top =
                                            if kind == SectionKind::Defense { 0. } else { 7. };
                                        body.px(pad).pt(px(top)).pb(px(10. * zoom))
                                    })
                                    .child(content),
                            )
                    }))
                    .into_any_element()
            }))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn section(
        &self,
        index: usize,
        unit: &Unit,
        kind: SectionKind,
        content: &Content,
        half: bool,
        width: f32,
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match content {
            Content::Header { costs } => self.header(index, unit, costs, colors, cx),
            Content::Defense {
                health,
                shield,
                items,
            } => self.defense(index, health, shield.as_ref(), items, colors),
            Content::Items(items) => self.items(index, kind, items, half, colors),
            Content::Economy { items, ammunition } => div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .when(!items.is_empty(), |economy| {
                    economy.child(self.items(index, kind, items, half, colors))
                })
                .children(ammunition.iter().enumerate().map(|(place, (name, costs))| {
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(10.))
                        .gap_y(px(2.))
                        .px(px(8.))
                        .py(px(5.))
                        .rounded(colors.radius("sm"))
                        .bg(shade(colors))
                        .text_size(px(14. * self.zoom))
                        .text_color(colors.text)
                        .child(div().flex_1().min_w(px(110.)).child(name.clone()))
                        .child(cost_row(
                            &format!("ammunition-{index}-{place}"),
                            costs,
                            14. * self.zoom,
                            colors,
                        ))
                }))
                .into_any_element(),
            Content::Offense(table) => self.offense(index, table, width, colors, cx),
            Content::Abilities(abilities) => div()
                .flex()
                .flex_wrap()
                .gap_y(px(5.))
                .children(abilities.iter().enumerate().map(|(place, (name, tip))| {
                    div()
                        .id(SharedString::from(format!("ability-{index}-{place}")))
                        .w(if half { relative(1.) } else { relative(0.5) })
                        .pr(px(6.))
                        .flex()
                        .items_start()
                        .gap(px(6.))
                        .text_size(px(15. * self.zoom))
                        .line_height(relative(1.3))
                        .text_color(colors.text)
                        .child(
                            div()
                                .mt(px(6. * self.zoom))
                                .size(px(7. * self.zoom))
                                .rounded(px(4. * self.zoom))
                                .flex_none()
                                .bg(faction_color(&unit.faction, colors)),
                        )
                        .child(div().min_w_0().child(name.clone()))
                        .when_some(tip.clone(), |line, tip| line.tooltip(explain(tip)))
                }))
                .into_any_element(),
            Content::Veterancy { items, levels } => div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .child(self.items(index, kind, items, half, colors))
                .when(!levels.is_empty(), |section| {
                    section.child(level_table(levels, self.zoom, colors))
                })
                .into_any_element(),
            Content::Upgrades(slots) => self.upgrades(index, unit, slots, colors, cx),
        }
    }

    fn header(
        &self,
        index: usize,
        unit: &Unit,
        costs: &Costs,
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let color = faction_color(&unit.faction, colors);
        let title = unit.name.clone().unwrap_or_else(|| unit.subtitle());
        let url = blueprint_url(&unit.id);
        let show_id = self.store.read(cx).preferences.show_id;
        let zoom = self.zoom;
        let hovered = SharedString::from(format!("unit-header-{index}"));
        div()
            .group(hovered.clone())
            .relative()
            .flex()
            .gap(px(9.))
            .p(px(PAD * zoom))
            .overflow_hidden()
            .rounded_t(colors.radius("md"))
            .children(faction_emblem_svg(&unit.faction).map(|bytes| {
                div()
                    .absolute()
                    .right(px(10. * zoom))
                    .top(px(10. * zoom))
                    .child(
                        Icon::default()
                            .data(bytes)
                            .size(px(62. * zoom))
                            .text_color(color.opacity(0.24)),
                    )
            }))
            .child(overview::portrait(
                unit,
                (66. * zoom).round(),
                &self.game_path,
                colors,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .id(("unit-title", index))
                            .role(Role::Heading)
                            .aria_level(2)
                            .aria_label(unit.full_name())
                            .text_size(px(if unit.name.is_some() { 19. } else { 17. } * zoom))
                            .line_height(relative(1.2))
                            .font_weight(FontWeight::BOLD)
                            .text_color(colors.text)
                            .flex()
                            .child(
                                div()
                                    .id(("unit-blueprint", index))
                                    .role(Role::Link)
                                    .aria_label(format!(
                                        "{title}: {}",
                                        t("units.compare.blueprint")
                                    ))
                                    .tab_index(0)
                                    .min_w_0()
                                    .cursor_pointer()
                                    .hover(|name| name.underline())
                                    .focus_visible(|name| name.underline())
                                    .tooltip(|window, cx| {
                                        Tooltip::new(t("units.compare.blueprint")).build(window, cx)
                                    })
                                    .on_click(move |_, _, cx| cx.open_url(&url))
                                    .child(title),
                            ),
                    )
                    .when(unit.name.is_some(), |head| {
                        head.child(
                            div()
                                .text_size(px(14. * zoom))
                                .line_height(relative(1.25))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors.text)
                                .child(unit.subtitle()),
                        )
                    })
                    .when(show_id, |head| {
                        head.child(
                            div()
                                .font_family(colors.mono_font_family.clone())
                                .text_size(px(11.))
                                .text_color(colors.muted)
                                .child(unit.id.clone()),
                        )
                    })
                    .child(div().mt(px(2.)).child(cost_row(
                        &format!("unit-{index}"),
                        costs,
                        16. * zoom,
                        colors,
                    ))),
            )
            .child(
                div()
                    .id(("unit-header-actions", index))
                    .absolute()
                    .top(px(4.))
                    .right(px(4.))
                    .flex()
                    .gap(px(2.))
                    .opacity(0.45)
                    .group_hover(hovered, |buttons| buttons.opacity(1.))
                    .child(
                        crate::controls::button(("unit-remove", index))
                            .ghost()
                            .xsmall()
                            .size(px(24.))
                            .icon(icon("close").size(px(13.)))
                            .accessibility_label(t("units.compare.remove"))
                            .tooltip(t("units.compare.remove"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.drop_unit(index, window, cx)
                            })),
                    ),
            )
            .into_any_element()
    }

    fn defense(
        &self,
        index: usize,
        health: &Bar,
        shield: Option<&Bar>,
        items: &[Item],
        colors: &Tokens,
    ) -> AnyElement {
        let zoom = self.zoom;
        let line = |bar: &Bar, bands: &[u32]| {
            div()
                .flex()
                .items_center()
                .gap(px(7.))
                .child(value_bar(&bar.text, bands, zoom))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(15. * zoom))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.text)
                        .child(bar.efficiency.clone()),
                )
        };
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(line(health, &HEALTH))
            .children(shield.map(|shield| line(shield, &SHIELD)))
            .when(!items.is_empty(), |section| {
                section.child(self.items(index, SectionKind::Defense, items, false, colors))
            })
            .into_any_element()
    }

    /// Values beside their names, two to a line where there is room.
    fn items(
        &self,
        index: usize,
        kind: SectionKind,
        items: &[Item],
        half: bool,
        colors: &Tokens,
    ) -> AnyElement {
        div()
            .flex()
            .flex_wrap()
            .gap_y(px(5.))
            .children(items.iter().enumerate().map(|(place, item)| {
                let wide = half || item.wide;
                let id = format!("{}-{index}-{place}", kind.key());
                div()
                    .id(SharedString::from(id.clone()))
                    .w(if wide { relative(1.) } else { relative(0.5) })
                    .flex()
                    .items_baseline()
                    // The value right behind its name, as the eye reads it.
                    .gap(px(6.))
                    .pr(px(6.))
                    .text_size(px(14. * self.zoom))
                    .line_height(relative(1.3))
                    .child(match item.stat {
                        Some(stat) => {
                            let unit = self
                                .database()
                                .and_then(|database| database.units.get(index))
                                .map(|unit| unit.id.clone())
                                .unwrap_or_default();
                            let store = self.store.clone();
                            div()
                                .id(SharedString::from(format!("{id}-label")))
                                .role(Role::Button)
                                .aria_label(item.label.clone())
                                .tab_index(0)
                                .min_w_0()
                                .cursor_pointer()
                                .text_color(colors.text.opacity(0.78))
                                .underline()
                                .hover(|label| label.text_color(colors.text))
                                .focus_visible(|label| label.text_color(colors.accent))
                                .on_click(move |_, window, cx| {
                                    stats::open_variables(&store, stat, unit.clone(), window, cx)
                                })
                                .child(item.label.clone())
                                .into_any_element()
                        }
                        None => div()
                            .min_w_0()
                            .text_color(colors.text.opacity(0.78))
                            .child(item.label.clone())
                            .into_any_element(),
                    })
                    .child(
                        div()
                            .flex_none()
                            .max_w(relative(0.75))
                            .text_size(px(15. * self.zoom))
                            .font_weight(FontWeight::BOLD)
                            .text_color(colors.text)
                            .when(item.tip.is_some(), |value| {
                                value
                                    .border_b_1()
                                    .border_dashed()
                                    .border_color(colors.subtle)
                            })
                            .child(item.value.clone()),
                    )
                    .when_some(item.tip.clone(), |line, tip| line.tooltip(explain(tip)))
            }))
            .into_any_element()
    }

    fn offense(
        &self,
        index: usize,
        table: &Table,
        width: f32,
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let needed: f32 = table.heads.iter().map(|head| room(head.column)).sum();
        let zoom = self.zoom;
        let space = width - 2. * PAD * zoom - 2.;
        // The largest text the columns have room for, as on the site.
        let size = (space / needed * 11.).min(14. * zoom).max(11.);
        let factor = size / 11.;
        let needed = needed * factor;
        let size = px(size);
        let highlight = self.store.read(cx).preferences.highlight_groups;
        let mut rows: Vec<AnyElement> = Vec::new();
        for (place, group) in table.groups.iter().enumerate() {
            let key = (index, group.name.clone());
            let several = !group.weapons.is_empty();
            let open = several && !self.folded.contains(&key);
            let row = weapon_row(
                &format!("weapon-{index}-{place}"),
                &table.heads,
                &group.total,
                several.then_some(open),
                factor,
                colors,
            )
            .border_t_1()
            .border_color(if open {
                colors.text.opacity(0.4)
            } else {
                colors.border_strong
            });
            rows.push(if several {
                row.role(Role::Button)
                    .aria_label(group.name.clone())
                    .aria_expanded(open)
                    .tab_index(0)
                    .cursor_pointer()
                    .when(highlight && !open, |row| row.bg(shade(colors)))
                    .hover(|row| row.bg(colors.surface_hover))
                    .focus_visible(|row| row.bg(colors.surface_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.folded.remove(&key) {
                            this.folded.insert(key.clone());
                        }
                        this.compare.remeasure();
                        cx.notify();
                    }))
                    .into_any_element()
            } else {
                row.into_any_element()
            });
            if open {
                rows.extend(group.weapons.iter().enumerate().map(|(own, weapon)| {
                    weapon_row(
                        &format!("weapon-{index}-{place}-{own}"),
                        &table.heads,
                        weapon,
                        None,
                        factor,
                        colors,
                    )
                    .bg(shade(colors))
                    .border_t_1()
                    .border_color(colors.border)
                    .into_any_element()
                }));
            }
        }
        div()
            .id(("offense", index))
            .w_full()
            .overflow_x_scroll()
            .child(
                div()
                    .w(px(needed.max(space)))
                    .flex()
                    .flex_col()
                    .text_size(size)
                    .line_height(relative(1.2))
                    .text_color(colors.text)
                    .child(div().flex().items_center().pb(px(4.)).children(
                        table.heads.iter().enumerate().map(|(place, head)| {
                            column(head.column, factor)
                                .id(SharedString::from(format!("head-{index}-{place}")))
                                .font_weight(FontWeight::BOLD)
                                .child(head_text(&head.text, colors))
                                .when_some(head.tip.clone(), |cell, tip| cell.tooltip(explain(tip)))
                        }),
                    ))
                    .children(rows),
            )
            .into_any_element()
    }

    fn upgrades(
        &self,
        index: usize,
        unit: &Unit,
        slots: &[Slot],
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = |key: &str| {
            t(match key {
                "RCH" => "units.slot.right",
                "LCH" => "units.slot.left",
                _ => "units.slot.back",
            })
        };
        let color = faction_color(&unit.faction, colors);
        let list = |slot: &Slot| {
            div()
                .flex()
                .flex_col()
                .children(slot.upgrades.iter().enumerate().map(|(place, upgrade)| {
                    self.upgrade(index, slot.key, place, upgrade, color, colors)
                }))
        };
        if !self.store.read(cx).preferences.upgrade_tabs {
            return div()
                .flex()
                .flex_col()
                .children(slots.iter().map(|slot| {
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .px(px(PAD * self.zoom))
                                .py(px(5. * self.zoom))
                                .text_size(px(15. * self.zoom))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.text)
                                .child(name(slot.key)),
                        )
                        .child(list(slot))
                }))
                .into_any_element();
        }
        let open = self
            .slots
            .get(&index)
            .and_then(|key| slots.iter().find(|slot| slot.key == *key))
            .unwrap_or(&slots[0]);
        div()
            .flex()
            .flex_col()
            .child(
                // One strip from edge to edge, as the title above it.
                div()
                    .id(("upgrade-slots", index))
                    .role(Role::TabList)
                    .flex()
                    .children(slots.iter().enumerate().map(|(place, slot)| {
                        let key = slot.key;
                        let on = key == open.key;
                        div()
                            .id(SharedString::from(format!("upgrade-slot-{index}-{key}")))
                            .role(Role::Tab)
                            .aria_label(name(key))
                            .aria_selected(on)
                            .tab_index(0)
                            .flex_1()
                            .flex_basis(px(0.))
                            .min_w_0()
                            .h(px((30. * self.zoom).round()))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(place > 0, |tab| tab.border_l_1())
                            .border_b_2()
                            .border_color(if on { color } else { color.opacity(0.2) })
                            .when(on, |tab| tab.bg(shade(colors)))
                            .text_size(px(14. * self.zoom))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.text.opacity(if on { 1. } else { 0.6 }))
                            .cursor_pointer()
                            .hover(|tab| tab.bg(color.opacity(0.15)).text_color(colors.text))
                            .focus_visible(|tab| tab.border_color(colors.accent))
                            .child(div().truncate().child(name(key)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.slots.insert(index, key);
                                this.compare.remeasure();
                                cx.notify();
                            }))
                    })),
            )
            .child(list(open))
            .into_any_element()
    }

    fn upgrade(
        &self,
        index: usize,
        slot: &str,
        place: usize,
        upgrade: &Upgrade,
        color: Hsla,
        colors: &Tokens,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_x(px(10.))
                            .gap_y(px(2.))
                            .px(px(PAD * self.zoom))
                            .py(px(5. * self.zoom))
                            .bg(shade(colors))
                            .when(place > 0, |head| {
                                head.border_t_1().border_color(color.opacity(0.3))
                            })
                            .text_size(px(14. * self.zoom))
                            .font_weight(FontWeight::BOLD)
                            .text_color(colors.text)
                            .child(div().flex_1().min_w(px(120.)).child(upgrade.name.clone()))
                            .child(cost_row(
                                &format!("upgrade-{index}-{slot}-{place}"),
                                &upgrade.costs,
                                14. * self.zoom,
                                colors,
                            )),
                    )
                    .when(!upgrade.items.is_empty(), |card| {
                        card.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_y(px(4.))
                                .px(px(PAD * self.zoom))
                                .py(px(7.))
                                .children(upgrade.items.iter().enumerate().map(|(own, item)| {
                                    div()
                                        .id(SharedString::from(format!(
                                            "upgrade-{index}-{slot}-{place}-{own}"
                                        )))
                                        .w(relative(0.5))
                                        .flex()
                                        .items_baseline()
                                        .gap(px(5.))
                                        .pr(px(6.))
                                        .text_size(px(14. * self.zoom))
                                        .child(
                                            div()
                                                .min_w_0()
                                                .text_color(colors.text.opacity(0.78))
                                                .child(item.label.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(colors.text)
                                                .child(item.value.clone()),
                                        )
                                })),
                        )
                    }),
            )
            // The next one builds on this one.
            .child(
                div()
                    .h(px(if upgrade.leads_on { 16. } else { 0. }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(upgrade.leads_on, |link| {
                        link.child(icon("chevronDown").size(px(13.)).text_color(colors.muted))
                    }),
            )
            .into_any_element()
    }
}

/// Darker than what it lies on in a dark theme, and lighter than the text.
fn shade(colors: &Tokens) -> Hsla {
    if colors.is_dark() {
        hsla(0., 0., 0., 0.3)
    } else {
        hsla(0., 0., 0., 0.06)
    }
}

/// A band in the faction's colour across the section, so the eye finds the
/// sections on every card.
fn section_title(
    index: usize,
    unit: &Unit,
    kind: SectionKind,
    zoom: f32,
    colors: &Tokens,
) -> impl IntoElement {
    let title = kind.title();
    let color = faction_color(&unit.faction, colors);
    div()
        .id(SharedString::from(format!("title-{index}-{}", kind.key())))
        .role(Role::Heading)
        .aria_level(3)
        .aria_label(title.clone())
        .h(px((30. * zoom).round()))
        .px(px(PAD * zoom))
        .flex()
        .items_center()
        .bg(color.opacity(0.1))
        .border_t_2()
        .border_color(color.opacity(0.2))
        .text_size(px(16. * zoom))
        .font_weight(FontWeight::BOLD)
        .text_color(colors.text)
        .child(div().min_w_0().truncate().child(title))
}

/// A column's name. A fraction stands as one, both parts starting at the same
/// edge.
fn head_text(text: &str, colors: &Tokens) -> AnyElement {
    match text.split_once('\n') {
        None => text.to_owned().into_any_element(),
        Some((top, bottom)) => div()
            .flex()
            .justify_center()
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .text_left()
                    .child(top.to_owned())
                    .child(
                        div()
                            .border_t_1()
                            .border_color(colors.text)
                            .child(bottom.to_owned()),
                    ),
            )
            .into_any_element(),
    }
}

/// Health or a shield as a bar shaded over `bands`, its text edged in black to
/// stay readable on every one of them.
fn value_bar(text: &str, bands: &[u32], zoom: f32) -> Div {
    let radius = px(4.);
    let last = bands.len().saturating_sub(2);
    let label = |color: Hsla| {
        div()
            .absolute()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(color)
            .child(div().truncate().child(text.to_owned()))
    };
    let edge = [(-1., -1.), (1., -1.), (-1., 1.), (1., 1.)];
    div()
        .relative()
        .w(relative(0.62))
        .flex_none()
        .h(px((21. * zoom).round()))
        .flex()
        .flex_col()
        .rounded(radius)
        .text_size(px(15. * zoom))
        .font_weight(FontWeight::BOLD)
        // A gradient here has two colours, so each pair is a band of its own.
        .children(bands.windows(2).enumerate().map(|(place, pair)| {
            div()
                .flex_1()
                .w_full()
                .when(place == 0, |band| band.rounded_t(radius))
                .when(place == last, |band| band.rounded_b(radius))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(rgb(pair[0]), 0.),
                    linear_color_stop(rgb(pair[1]), 1.),
                ))
        }))
        .children(edge.map(|(x, y)| label(hsla(0., 0., 0., 1.)).left(px(x)).top(px(y))))
        .child(label(rgb(BAR_TEXT).into()).left_0().top_0())
}

/// The round ground of the site's signs for costs.
fn mark_ground(size: f32, color: Hsla) -> Div {
    div()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(size / 2.))
        .bg(color)
}

fn mass_mark(size: f32) -> Div {
    // rgb(136, 216, 27), as the picture, and the same at a sixth the light.
    let green = hsla(85. / 360., 0.78, 0.476, 1.);
    mark_ground(size, hsla(85. / 360., 0.78, 0.076, 1.))
        .border_1()
        .border_color(green)
        .child(bundled_icon(MASS, (size * 0.72).round()))
}

fn energy_mark(size: f32) -> Div {
    mark_ground(size, hsla(48. / 360., 0.85, 0.094, 1.)).child(bundled_icon(ENERGY, size))
}

fn time_mark(size: f32) -> Div {
    let light = hsla(0., 0., 0.867, 1.);
    mark_ground(size, hsla(0., 0., 0.05, 1.))
        .border(px((size / 9.).max(1.)))
        .border_color(light)
        .child(
            Icon::default()
                .data(BUILD_TIME)
                .size(px((size * 0.7).round()))
                .text_color(light),
        )
}

/// Mass, energy and build time, each behind its sign.
fn cost_row(id: &str, costs: &Costs, size: f32, colors: &Tokens) -> Div {
    let mark = (size * 1.2).round();
    let entry = |mark: Div, value: f64, name: &str| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(3.))
            .child(mark)
            .child(numbers::short(value))
            .id(SharedString::from(format!("{id}-cost-{name}")))
            .aria_label(format!(
                "{}: {}",
                t(&format!("units.cost.{name}")),
                numbers::plain(value)
            ))
            .tooltip({
                let text = format!(
                    "{}: {}",
                    t(&format!("units.cost.{name}")),
                    numbers::plain(value)
                );
                move |window, cx| Tooltip::new(text.clone()).build(window, cx)
            })
    };
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(10.))
        .gap_y(px(2.))
        .text_size(px(size))
        .line_height(relative(1.3))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.text)
        .children(
            costs
                .mass
                .map(|value| entry(mass_mark(mark), value, "mass")),
        )
        .children(
            costs
                .energy
                .map(|value| entry(energy_mark(mark), value, "energy")),
        )
        .children(
            costs
                .time
                .map(|value| entry(time_mark(mark), value, "time")),
        )
}

fn level_table(levels: &[(String, Vec<String>)], zoom: f32, colors: &Tokens) -> impl IntoElement {
    let count = levels.iter().map(|(_, own)| own.len()).max().unwrap_or(0);
    let row = |name: String, values: Vec<String>, head: bool| {
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .py(px(3.))
            .when(head, |row| row.font_weight(FontWeight::BOLD))
            .when(!head, |row| {
                row.border_t_1().border_color(colors.border_strong)
            })
            .child(div().w(px(100. * zoom)).flex_none().child(name))
            .children(
                values
                    .into_iter()
                    .map(|value| div().flex_1().min_w_0().text_center().child(value)),
            )
    };
    div()
        .flex()
        .flex_col()
        .text_size(px(14. * zoom))
        .line_height(relative(1.2))
        .text_color(colors.text)
        .child(row(
            String::new(),
            ["I", "II", "III", "IV", "V"]
                .into_iter()
                .take(count)
                .map(str::to_owned)
                .collect(),
            true,
        ))
        .children(
            levels
                .iter()
                .map(|(name, values)| row(name.clone(), values.clone(), false)),
        )
}

/// The least width a column needs at the smallest text.
fn room(column: Column) -> f32 {
    match column {
        Column::Type => 72.,
        Column::Cycle | Column::ShieldCycle => 62.,
        Column::Range | Column::Deploy => 44.,
        Column::Randomness | Column::RandomnessMoving => 38.,
        _ => 34.,
    }
}

fn column(column: Column, factor: f32) -> Div {
    let room = room(column) * factor;
    let mut cell = div()
        .flex_shrink_0()
        .flex_basis(px(room))
        .px(px(2.))
        .min_w_0();
    // Spare width goes to the columns in step with what they hold.
    cell.style().flex_grow = Some(room);
    cell.text_center()
}

/// `open` is `None` for a line that does not fold.
fn weapon_row(
    id: &str,
    heads: &[Head],
    row: &Row,
    open: Option<bool>,
    factor: f32,
    colors: &Tokens,
) -> Stateful<Div> {
    div()
        .id(SharedString::from(id.to_owned()))
        .flex()
        .items_stretch()
        .children(
            heads
                .iter()
                .zip(&row.cells)
                .enumerate()
                .map(|(place, (head, cell))| {
                    let first = head.column == Column::Type;
                    let text = div()
                        .min_w_0()
                        .when(cell.tip.is_some(), |text| {
                            text.text_color(colors.text)
                                .border_b_1()
                                .border_dashed()
                                .border_color(colors.subtle)
                        })
                        .children(
                            cell.text
                                .split('\n')
                                .map(|line| div().child(line.to_owned())),
                        );
                    column(head.column, factor)
                        .id(SharedString::from(format!("{id}-{place}")))
                        .py(px(5.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(!first, |cell| cell.border_l_1().border_color(colors.border))
                        .when(first, |cell| {
                            cell.gap(px(3.))
                                .when(open.is_some(), |cell| cell.font_weight(FontWeight::BOLD))
                                .children(open.map(|open| {
                                    icon(if open { "chevronDown" } else { "chevronRight" })
                                        .size(px(11.))
                                        .flex_none()
                                        .text_color(colors.muted)
                                }))
                        })
                        .child(text)
                        .when_some(cell.tip.clone(), |cell, tip| cell.tooltip(explain(tip)))
                }),
        )
}
