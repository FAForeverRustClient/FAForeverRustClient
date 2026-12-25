//! The page's settings: where the search looks and which overview it is, and
//! for the comparison what the cards show and how values are set against
//! costs.

use faf_domain::protocol::unit_database::catalogue::SearchField;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::popover::Popover;

use super::card::{cost_choices, SectionKind};
use super::preferences::{Cost, Toggle};
use super::*;
use crate::checkbox::CheckboxText;
use crate::views::settings::segmented_control;

fn trigger(
    id: &'static str,
    mark: &'static str,
    label: &str,
) -> gpui_kit::component::button::Button {
    crate::controls::button(id)
        .size(px(34.))
        .icon(icon(mark).size(px(16.)))
        .accessibility_label(t(label))
        .tooltip(t(label))
}

fn heading(key: &str, colors: &Tokens) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.text)
        .child(t(key))
}

/// The build icons or the list by type.
pub(super) fn layout_switch(store: &Entity<Store>, cx: &App) -> impl IntoElement {
    let by_type = store.read(cx).preferences.by_type;
    let store = store.clone();
    segmented_control(
        "units-layout",
        t("units.layout"),
        vec![
            (false, t("units.layout.icons")),
            (true, t("units.layout.types")),
        ],
        by_type,
        move |by_type, _, cx| {
            store.update(cx, |store, cx| {
                store.change(|preferences| preferences.by_type = by_type, cx)
            })
        },
        tokens(cx),
    )
}

/// Where the search looks, and how to write one.
pub(super) fn overview_settings(store: &Entity<Store>, _cx: &App) -> impl IntoElement {
    let store = store.clone();
    Popover::new("units-overview-settings")
        .anchor(Anchor::TopRight)
        .trigger(trigger(
            "units-overview-settings-open",
            "settings",
            "units.settings",
        ))
        .content(move |_, _, cx| {
            let colors = tokens(cx).clone();
            let fields = store.read(cx).preferences.search_fields.clone();
            div()
                .w(px(300.))
                .flex()
                .flex_col()
                .gap(colors.space(2))
                .child(heading("units.settings.searchIn", &colors))
                .children(SearchField::ALL.into_iter().map(|field| {
                    let on = fields.contains(&field);
                    let store = store.clone();
                    Checkbox::new(SharedString::from(format!("units-field-{}", field.key())))
                        .checked(on)
                        // A search has to look somewhere.
                        .disabled(on && fields.len() == 1)
                        .text_label(cx, t(&format!("units.field.{}", field.key())))
                        .on_click(move |on, _, cx| {
                            let on = *on;
                            store.update(cx, |store, cx| {
                                store.change(
                                    |preferences| {
                                        let own = &mut preferences.search_fields;
                                        own.retain(|own| *own != field);
                                        if on {
                                            own.push(field);
                                        }
                                    },
                                    cx,
                                )
                            })
                        })
                }))
                .child(
                    div()
                        .pt(colors.space(2))
                        .border_t_1()
                        .border_color(colors.border)
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(t("units.settings.searchHelp")),
                )
        })
}

fn toggle_box(store: &Entity<Store>, toggle: Toggle, cx: &App) -> Checkbox {
    let on = toggle.of(&store.read(cx).preferences);
    let store = store.clone();
    Checkbox::new(SharedString::from(format!("units-{}", toggle.key())))
        .checked(on)
        .text_label(cx, t(&format!("units.settings.{}", toggle.key())))
        .on_click(move |on, _, cx| {
            let on = *on;
            store.update(cx, |store, cx| {
                store.change(|preferences| *toggle.slot(preferences) = on, cx)
            })
        })
}

/// What the cards show, and how.
pub(super) fn compare_settings(store: &Entity<Store>, _cx: &App) -> impl IntoElement {
    let store = store.clone();
    Popover::new("units-compare-settings")
        .anchor(Anchor::TopRight)
        .trigger(trigger(
            "units-compare-settings-open",
            "settings",
            "units.settings",
        ))
        .content(move |_, _, cx| {
            let popover = cx.entity();
            let colors = tokens(cx).clone();
            let preferences = store.read(cx).preferences.clone();
            let group = |title: &str, toggles: &[Toggle]| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(7.))
                    .child(heading(title, &colors))
                    .children(toggles.iter().map(|toggle| toggle_box(&store, *toggle, cx)))
            };
            let pick = |id: &'static str,
                        label: &str,
                        choices: Vec<(Cost, String)>,
                        chosen: Cost,
                        set: fn(&mut preferences::Preferences, Cost)| {
                let store = store.clone();
                segmented_control(
                    id,
                    t(label),
                    choices,
                    chosen,
                    move |cost, _, cx| {
                        store.update(cx, |store, cx| {
                            store.change(|preferences| set(preferences, cost), cx)
                        })
                    },
                    &colors,
                )
            };
            let rate = {
                let store = store.clone();
                segmented_control(
                    "units-damage-rate",
                    t("units.settings.damageRate"),
                    vec![
                        (false, t("units.settings.perSecond")),
                        (true, t("units.settings.perMinute")),
                    ],
                    preferences.damage_per_minute,
                    move |minute, _, cx| {
                        store.update(cx, |store, cx| {
                            store.change(|preferences| preferences.damage_per_minute = minute, cx)
                        })
                    },
                    &colors,
                )
            };
            let damage = t(if preferences.damage_per_minute {
                "units.weapon.dpm"
            } else {
                "units.weapon.dps"
            });
            div()
                .w(px(420.))
                .flex()
                .flex_col()
                .gap(colors.space(3))
                .child(
                    div()
                        .flex()
                        .gap(colors.space(4))
                        .child(div().flex_1().child(group(
                            "units.settings.general",
                            &[
                                Toggle::ShowId,
                                Toggle::HideTitles,
                                Toggle::Compact,
                                Toggle::UpgradeTabs,
                            ],
                        )))
                        .child(div().flex_1().child(group(
                            "units.section.offense",
                            &[
                                Toggle::HighlightGroups,
                                Toggle::MuzzleVelocity,
                                Toggle::FiringTolerance,
                                Toggle::TurretYaw,
                            ],
                        ))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(7.))
                        .child(heading("units.settings.health", &colors))
                        .child(pick(
                            "units-health-cost",
                            "units.settings.health",
                            cost_choices("HP", preferences.health_inverted),
                            preferences.health_cost,
                            |preferences, cost| preferences.health_cost = cost,
                        ))
                        .child(toggle_box(&store, Toggle::HealthInverted, cx)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(7.))
                        .child(heading("units.settings.damage", &colors))
                        .child(rate)
                        .child(pick(
                            "units-damage-cost",
                            "units.settings.damage",
                            cost_choices(&damage, preferences.damage_inverted),
                            preferences.damage_cost,
                            |preferences, cost| preferences.damage_cost = cost,
                        ))
                        .child(toggle_box(&store, Toggle::DamageInverted, cx)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(7.))
                        .child(heading("units.section.custom", &colors))
                        .child({
                            let store = store.clone();
                            let popover = popover.clone();
                            crate::controls::button("units-stats-open")
                                .small()
                                .label(t("units.stats.manage"))
                                .on_click(move |_, window, cx| {
                                    // The popover would stay in front.
                                    popover.update(cx, |popover, cx| popover.dismiss(window, cx));
                                    stats::open_manager(&store, window, cx)
                                })
                        }),
                )
        })
}

/// The cards' sections, each to show or hide.
pub(super) fn section_settings(store: &Entity<Store>, _cx: &App) -> impl IntoElement {
    let store = store.clone();
    Popover::new("units-sections")
        .anchor(Anchor::TopLeft)
        .trigger(trigger(
            "units-sections-open",
            "filter",
            "units.settings.sections",
        ))
        .content(move |_, _, cx| {
            let colors = tokens(cx).clone();
            let preferences = store.read(cx).preferences.clone();
            div()
                .w(px(220.))
                .flex()
                .flex_col()
                .gap(px(7.))
                .child(heading("units.settings.sections", &colors))
                .children(
                    SectionKind::OPTIONAL
                        .into_iter()
                        .filter(|kind| {
                            *kind != SectionKind::Custom || !preferences.stats.is_empty()
                        })
                        .map(|kind| {
                            let store = store.clone();
                            Checkbox::new(SharedString::from(format!(
                                "units-section-{}",
                                kind.key()
                            )))
                            .checked(!preferences.hidden_sections.contains(&kind))
                            .text_label(cx, kind.title())
                            .on_click(move |_, _, cx| {
                                store.update(cx, |store, cx| {
                                    store.change(
                                        |preferences| {
                                            toggled(&mut preferences.hidden_sections, kind)
                                        },
                                        cx,
                                    )
                                })
                            })
                        }),
                )
        })
}
