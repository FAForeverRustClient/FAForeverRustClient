//! The unit cards, side by side. Every card of a row has the same section on
//! the same line, so a value is always beside its counterparts.

use faf_domain::protocol::unit_database::Unit;

use super::card::{Bar, Content, Costs, Item, SectionKind, Slot, Upgrade};
use super::offense::{Column, Head, Row, Table};
use super::*;
use crate::views::changelog::widgets::mix_srgb;
use crate::views::unit_pictures::{faction_tile_edge, faction_tile_fill};

/// The narrowest card, plus what each optional weapon column asks for.
const CARD: f32 = 372.;
const CARD_PER_COLUMN: f32 = 16.;
/// Wider than this a card's values are too far from their names.
const CARD_MOST: f32 = 500.;
const PAD: f32 = 12.;

const MASS: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path d="M12 2 21 7v10l-9 5-9-5V7l9-5Zm0 3.2L6.3 8.4 12 11.6l5.7-3.2L12 5.2Z"/></svg>"#;
const ENERGY: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path d="M13.5 2 4 13.5h6.5L9.5 22 20 9.5h-7L13.5 2Z"/></svg>"#;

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
        let card = CARD + extra as f32 * CARD_PER_COLUMN;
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
            .child(settings::compare_settings(&self.store, cx))
            .child(settings::section_chips(&self.store, &colors, cx))
            .child(self.version(&colors));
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
        let width = ((space - gap * (columns - 1.)) / columns).min(CARD_MOST);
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
                    .bg(colors.surface)
                    .border_x_1()
                    .border_color(faction_tile_edge(&unit.faction, &colors))
                    .when(first, |cell| {
                        cell.border_t_1().rounded_t(colors.radius("md"))
                    })
                    .when(line.last, |cell| {
                        cell.border_b_1()
                            .rounded_b(colors.radius("md"))
                            .pb(px(PAD - 4.))
                    })
                    .children(own.into_iter().enumerate().map(|(place, (kind, content))| {
                        let content =
                            self.section(card.unit, unit, kind, content, half, width, &colors, cx);
                        if kind == SectionKind::Header {
                            return div().flex_1().min_w_0().child(content);
                        }
                        div()
                            .flex_1()
                            // Halves of one width, however long their values.
                            .flex_basis(px(0.))
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(5.))
                            .px(px(PAD))
                            .pt(px(9.))
                            .when(place > 0, |cell| cell.pl_0())
                            .when(titles && kind != SectionKind::Defense, |cell| {
                                cell.child(section_title(card.unit, kind, &colors))
                            })
                            .child(content)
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
            } => self.defense(index, health, shield.as_ref(), items, colors, cx),
            Content::Items(items) => self.items(index, kind, items, half, colors),
            Content::Economy { items, ammunition } => div()
                .flex()
                .flex_col()
                .gap(px(5.))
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
                        .bg(colors.surface_raised)
                        .text_size(px(12.))
                        .text_color(colors.text)
                        .child(div().flex_1().min_w(px(110.)).child(name.clone()))
                        .child(cost_row(
                            &format!("ammunition-{index}-{place}"),
                            costs,
                            12.,
                            colors,
                        ))
                }))
                .into_any_element(),
            Content::Offense(table) => self.offense(index, table, width, colors, cx),
            Content::Abilities(abilities) => div()
                .flex()
                .flex_wrap()
                .gap_y(px(3.))
                .children(abilities.iter().enumerate().map(|(place, (name, tip))| {
                    div()
                        .id(SharedString::from(format!("ability-{index}-{place}")))
                        .w(if half { relative(1.) } else { relative(0.5) })
                        .pr(px(6.))
                        .flex()
                        .items_start()
                        .gap(px(7.))
                        .text_size(px(12.))
                        .text_color(colors.text)
                        .child(div().mt(px(6.)).size(px(4.)).flex_none().bg(colors.subtle))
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
                    section.child(level_table(levels, colors))
                })
                .into_any_element(),
            Content::Upgrades(slots) => self.upgrades(index, slots, colors, cx),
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
        div()
            .relative()
            .flex()
            .gap(px(12.))
            .p(px(PAD))
            .overflow_hidden()
            .rounded_t(colors.radius("md"))
            .bg(faction_tile_fill(&unit.faction, colors))
            .border_b_1()
            .border_color(faction_tile_edge(&unit.faction, colors))
            .children(faction_emblem_svg(&unit.faction).map(|bytes| {
                div().absolute().right(px(10.)).bottom(px(-14.)).child(
                    Icon::default()
                        .data(bytes)
                        .size(px(76.))
                        .text_color(color.opacity(0.14)),
                )
            }))
            .child(overview::portrait(unit, 64., &self.game_path, colors))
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
                            .pr(px(52.))
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.text)
                            .child(title),
                    )
                    .when(unit.name.is_some(), |head| {
                        head.child(
                            div()
                                .text_size(px(12.))
                                .text_color(colors.muted)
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
                        13.,
                        colors,
                    ))),
            )
            .child(
                div()
                    .absolute()
                    .top(px(6.))
                    .right(px(6.))
                    .flex()
                    .gap(px(2.))
                    .child(
                        crate::controls::button(("unit-blueprint", index))
                            .ghost()
                            .xsmall()
                            .size(px(24.))
                            .icon(icon("external").size(px(13.)))
                            .accessibility_label(t("units.compare.blueprint"))
                            .tooltip(t("units.compare.blueprint"))
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    )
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
        shield: Option<&(Bar, Bar)>,
        items: &[Item],
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let merged = shield.is_some() && self.merged.contains(&index);
        let shield_color = colors.color("unitdb-uef");
        let line = |bar: &Bar, from: Hsla, to: Hsla| {
            let tint = |color: Hsla| mix_srgb(colors.surface, color, 0.32);
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(26.))
                        .px(px(9.))
                        .flex()
                        .items_center()
                        .rounded(colors.radius("sm"))
                        .bg(linear_gradient(
                            90.,
                            linear_color_stop(tint(from), 0.),
                            linear_color_stop(tint(to), 1.),
                        ))
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.text)
                        .child(div().truncate().child(bar.text.clone())),
                )
                .child(
                    div()
                        .w(px(112.))
                        .flex_none()
                        .text_right()
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(bar.efficiency.clone()),
                )
        };
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .map(|section| match shield {
                Some((_, both)) if merged => section.child(line(both, colors.ok, shield_color)),
                Some((own, _)) => section
                    .child(line(health, colors.ok, colors.ok))
                    .child(line(own, shield_color, shield_color)),
                None => section.child(line(health, colors.ok, colors.ok)),
            })
            .when(shield.is_some(), |section| {
                section.child(
                    div().flex().child(
                        crate::controls::button(("unit-merge", index))
                            .ghost()
                            .xsmall()
                            .h(px(22.))
                            .px(px(4.))
                            .icon(icon(if merged { "minus" } else { "plus" }).size(px(11.)))
                            .label(t(if merged {
                                "units.shield.split"
                            } else {
                                "units.shield.merge"
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.merged.remove(&index) {
                                    this.merged.insert(index);
                                }
                                this.compare.remeasure();
                                cx.notify();
                            })),
                    ),
                )
            })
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
            .gap_y(px(3.))
            .children(items.iter().enumerate().map(|(place, item)| {
                let wide = half || item.wide;
                let id = format!("{}-{index}-{place}", kind.key());
                div()
                    .id(SharedString::from(id.clone()))
                    .w(if wide { relative(1.) } else { relative(0.5) })
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .gap(px(6.))
                    // The two columns keep a gutter between them.
                    .when(!wide && place % 2 == 0, |line| line.pr(px(9.)))
                    .when(!wide && place % 2 == 1, |line| line.pl(px(9.)))
                    .text_size(px(12.))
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
                                .text_color(colors.muted)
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
                            .text_color(colors.muted)
                            .child(item.label.clone())
                            .into_any_element(),
                    })
                    .child(
                        div()
                            .flex_none()
                            .max_w(relative(0.75))
                            .text_right()
                            .font_weight(FontWeight::MEDIUM)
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
        let space = width - 2. * PAD - 2.;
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
                colors,
            )
            .border_t_1()
            .border_color(colors.border);
            rows.push(if several {
                row.role(Role::Button)
                    .aria_label(group.name.clone())
                    .aria_expanded(open)
                    .tab_index(0)
                    .cursor_pointer()
                    .when(highlight && !open, |row| row.bg(colors.surface_raised))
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
                        colors,
                    )
                    .bg(colors.surface_raised.opacity(0.5))
                    .text_color(colors.muted)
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
                    .text_size(px(11.))
                    .line_height(relative(1.3))
                    .text_color(colors.text)
                    .child(div().flex().items_end().pb(px(4.)).children(
                        table.heads.iter().enumerate().map(|(place, head)| {
                            column(head.column)
                                .id(SharedString::from(format!("head-{index}-{place}")))
                                .text_color(colors.subtle)
                                .child(head.text.clone())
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
        let list = |slot: &Slot| {
            div().flex().flex_col().children(
                slot.upgrades
                    .iter()
                    .enumerate()
                    .map(|(place, upgrade)| self.upgrade(index, slot.key, place, upgrade, colors)),
            )
        };
        if !self.store.read(cx).preferences.upgrade_tabs {
            return div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .children(slots.iter().map(|slot| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.muted)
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
            .gap(px(8.))
            .child(
                div()
                    .id(("upgrade-slots", index))
                    .role(Role::TabList)
                    .flex()
                    .gap(px(4.))
                    .children(slots.iter().map(|slot| {
                        let key = slot.key;
                        chip(
                            SharedString::from(format!("upgrade-slot-{index}-{key}")),
                            name(key),
                            key == open.key,
                            colors,
                        )
                        .role(Role::Tab)
                        .flex_1()
                        .child(name(key))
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
        colors: &Tokens,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .rounded(colors.radius("sm"))
                    .border_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_x(px(10.))
                            .gap_y(px(2.))
                            .px(px(8.))
                            .py(px(5.))
                            .bg(colors.surface_raised)
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.text)
                            .child(div().flex_1().min_w(px(120.)).child(upgrade.name.clone()))
                            .child(cost_row(
                                &format!("upgrade-{index}-{slot}-{place}"),
                                &upgrade.costs,
                                12.,
                                colors,
                            )),
                    )
                    .when(!upgrade.items.is_empty(), |card| {
                        card.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_y(px(2.))
                                .px(px(8.))
                                .py(px(5.))
                                .children(upgrade.items.iter().enumerate().map(|(own, item)| {
                                    div()
                                        .id(SharedString::from(format!(
                                            "upgrade-{index}-{slot}-{place}-{own}"
                                        )))
                                        .w(relative(0.5))
                                        .flex()
                                        .items_baseline()
                                        .justify_between()
                                        .gap(px(5.))
                                        .when(own % 2 == 0, |line| line.pr(px(8.)))
                                        .when(own % 2 == 1, |line| line.pl(px(8.)))
                                        .text_size(px(12.))
                                        .child(
                                            div()
                                                .min_w_0()
                                                .text_color(colors.muted)
                                                .child(item.label.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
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
                    .h(px(if upgrade.leads_on { 14. } else { 6. }))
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

fn section_title(index: usize, kind: SectionKind, colors: &Tokens) -> impl IntoElement {
    let title = kind.title();
    div()
        .id(SharedString::from(format!("title-{index}-{}", kind.key())))
        .role(Role::Heading)
        .aria_level(3)
        .aria_label(title.clone())
        .pb(px(2.))
        .border_b_1()
        .border_color(colors.border)
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.muted)
        .child(title)
}

/// Mass, energy and build time, each behind its sign.
fn cost_row(id: &str, costs: &Costs, size: f32, colors: &Tokens) -> Div {
    let entry = |mark: Icon, color: Hsla, value: f64, name: &str| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .child(mark.size(px(size)).text_color(color))
            .child(numbers::plain(value))
            .id(SharedString::from(format!("{id}-cost-{name}")))
            .aria_label(format!(
                "{}: {}",
                t(&format!("units.cost.{name}")),
                numbers::plain(value)
            ))
    };
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(10.))
        .gap_y(px(2.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.text)
        .children(
            costs
                .mass
                .map(|value| entry(Icon::default().data(MASS), colors.ok, value, "mass")),
        )
        .children(
            costs
                .energy
                .map(|value| entry(Icon::default().data(ENERGY), colors.warn, value, "energy")),
        )
        .children(
            costs
                .time
                .map(|value| entry(icon("clock"), colors.muted, value, "time")),
        )
}

fn level_table(levels: &[(String, Vec<String>)], colors: &Tokens) -> impl IntoElement {
    let count = levels.iter().map(|(_, own)| own.len()).max().unwrap_or(0);
    let row = |name: String, values: Vec<String>, color: Hsla| {
        div()
            .flex()
            .gap(px(4.))
            .py(px(2.))
            .text_color(color)
            .child(div().w(px(96.)).flex_none().child(name))
            .children(
                values
                    .into_iter()
                    .map(|value| div().flex_1().min_w_0().text_right().child(value)),
            )
    };
    div()
        .flex()
        .flex_col()
        .text_size(px(11.))
        .child(row(
            String::new(),
            ["I", "II", "III", "IV", "V"]
                .into_iter()
                .take(count)
                .map(str::to_owned)
                .collect(),
            colors.subtle,
        ))
        .children(
            levels
                .iter()
                .map(|(name, values)| row(name.clone(), values.clone(), colors.text)),
        )
}

/// The least width a column needs.
fn room(column: Column) -> f32 {
    match column {
        Column::Type => 82.,
        Column::Cycle | Column::ShieldCycle => 64.,
        Column::Range | Column::Deploy => 48.,
        Column::Randomness | Column::RandomnessMoving => 46.,
        _ => 38.,
    }
}

fn column(column: Column) -> Div {
    let room = room(column);
    let mut cell = div()
        .flex_shrink_0()
        .flex_basis(px(room))
        .px(px(2.))
        .min_w_0();
    // Spare width goes to the columns in step with what they hold.
    cell.style().flex_grow = Some(room);
    if column == Column::Type {
        cell
    } else {
        cell.text_center()
    }
}

/// `open` is `None` for a line that does not fold.
fn weapon_row(
    id: &str,
    heads: &[Head],
    row: &Row,
    open: Option<bool>,
    colors: &Tokens,
) -> Stateful<Div> {
    div()
        .id(SharedString::from(id.to_owned()))
        .flex()
        .items_center()
        .py(px(4.))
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
                    column(head.column)
                        .id(SharedString::from(format!("{id}-{place}")))
                        .flex()
                        .items_center()
                        .when(!first, |cell| cell.justify_center())
                        .when(first, |cell| {
                            cell.gap(px(4.))
                                .font_weight(FontWeight::MEDIUM)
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
