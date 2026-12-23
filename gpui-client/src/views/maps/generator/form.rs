//! Left column of the map generator dialog: reproduce-by-name field, basic
//! options, style & density options, seed/output/raw-args, diagnostics & tools,
//! presets bar, and footer actions.
//!
//! Mirrors `GenerateMapModal.tsx`, `GeneratorBasicOptions.tsx`,
//! `GeneratorStyleOptions.tsx`, and `GeneratorAdvancedOptions.tsx`.

use crate::checkbox::CheckboxText;
use faf_domain::state::map_generator::{is_valid_preset_name, MAX_PRESET_NAME};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{Disableable, Selectable, Sizable, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args};
use crate::theme::{icon, tokens};

use super::commands::{self, GENERATION_TYPES};
use super::controls::{
    density_row, density_slider, divider, multi_select, recessed_box, row, select_menu,
    two_col_grid, CONTROL_HEIGHT,
};
use super::presentation::{
    can_generate, density_range_readout, describe_issue, format_map_size, spawn_counts_for,
    summarise_decoded_name, MAP_SIZES, TEAM_COUNTS,
};
use super::GeneratorDialog;

impl GeneratorDialog {
    pub(super) fn render_form_pane(
        &self,
        body_max_height: Pixels,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let reproducing = self.is_reproducing(cx);
        let reproduce_valid = self.reproduce_valid(cx);
        let busy = self.status.is_busy();
        let submittable = self.submittable(cx);
        let scroll_max = (body_max_height - px(130.)).max(px(180.));

        div()
            .flex()
            .flex_col()
            .when(wide, |node| {
                node.flex_basis(px(0.)).flex_grow(1.35).min_w(px(420.))
            })
            .when(!wide, |node| node.w_full())
            .min_h_0()
            .child(
                div()
                    .id("generate-map-scroll-content")
                    .flex_1()
                    .min_h_0()
                    .max_h(scroll_max)
                    .overflow_y_scrollbar()
                    .pt(px(19.))
                    .pr(px(19.))
                    .pb(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(self.render_reproduce_section(reproducing, reproduce_valid, cx))
                    .child(self.render_basic_options(reproducing, cx))
                    .child(divider(cx))
                    .child(self.render_style_options(reproducing, cx))
                    .child(divider(cx))
                    .child(self.render_advanced_inputs(reproducing, cx))
                    .child(divider(cx))
                    .child(self.render_diagnostics_and_tools(reproducing, busy, cx))
                    .when(self.show_help, |node| node.child(self.render_cli_help(cx))),
            )
            .child(self.render_presets_bar(reproducing, cx))
            .child(self.render_actions_footer(busy, reproducing, reproduce_valid, submittable, cx))
    }

    fn render_reproduce_section(
        &self,
        reproducing: bool,
        reproduce_valid: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let trimmed = self.trimmed_reproduce_name(cx);
        let decoded = self.decoded.get(&trimmed);

        let seed_control = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(recessed_box(
                Input::new(&self.reproduce_input)
                    .small()
                    .min_h(CONTROL_HEIGHT)
                    .bg(tokens(cx).bg)
                    .text_size(px(13.))
                    .aria_label(crate::i18n::label("maps.generate.mapNameSeed")),
                cx,
            ))
            .child(
                div()
                    .flex_none()
                    .bg(colors.bg)
                    .rounded(colors.radius("md"))
                    .child(
                        crate::controls::button("generate-map-reproduce-clear")
                            .ghost()
                            .w(CONTROL_HEIGHT)
                            .h(CONTROL_HEIGHT)
                            .p_0()
                            .border_1()
                            .border_color(colors.border)
                            .rounded(colors.radius("md"))
                            .disabled(!reproducing)
                            .icon(icon("close").size(px(13.)).text_color(colors.muted))
                            .accessibility_label(crate::i18n::label("maps.generate.reproduceClear"))
                            .tooltip(crate::i18n::label("maps.generate.reproduceClear"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.clear_reproduce_name(window, cx);
                            })),
                    ),
            );

        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(row(
                "generate-reproduce-row",
                t("maps.generate.reproduceTitle"),
                None,
                false,
                seed_control,
                cx,
            ))
            .when(reproducing, |node| {
                let border = if reproduce_valid {
                    colors.accent
                } else {
                    colors.error
                };
                node.child(
                    div()
                        .id("generate-map-reproduce-banner")
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .px(px(12.))
                        .py(px(10.))
                        .bg(colors.surface)
                        .border_1()
                        .border_color(border)
                        .rounded(colors.radius("lg"))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.text)
                                .child(crate::i18n::label("maps.generate.rebuildingBanner")),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(17.))
                                .text_color(if reproduce_valid {
                                    colors.muted
                                } else {
                                    colors.color("error-text")
                                })
                                .child(t(if reproduce_valid {
                                    "maps.generate.rebuildingHint"
                                } else {
                                    "maps.generate.notAGeneratedName"
                                })),
                        )
                        .children(decoded.map(|info| {
                            let facts = summarise_decoded_name(info);
                            div().flex().flex_wrap().gap(px(6.)).mt(px(4.)).children(
                                facts.into_iter().map(|fact| {
                                    div()
                                        .px(px(8.))
                                        .py(px(2.))
                                        .rounded(colors.radius("pill"))
                                        .border_1()
                                        .border_color(colors.border)
                                        .text_size(px(11.))
                                        .text_color(colors.muted)
                                        .child(fact)
                                }),
                            )
                        })),
                )
            })
    }

    fn render_basic_options(&self, reproducing: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let owner = cx.weak_entity();

        // Generator version
        let latest_display = if !self.latest_version.is_empty() {
            self.latest_version.clone()
        } else if let Some(first) = self.available_versions.first() {
            first.clone()
        } else {
            t("maps.generate.auto")
        };
        let mut version_choices = vec![(
            String::new(),
            t_args(
                "maps.generate.latestVersion",
                &[("version", &latest_display)],
            ),
        )];
        for v in &self.available_versions {
            version_choices.push((v.clone(), v.clone()));
        }
        let version_select = select_menu(
            "generate-map-version",
            t("maps.generate.generatorVersion"),
            self.form.version.clone().unwrap_or_default(),
            version_choices,
            reproducing,
            {
                let owner = owner.clone();
                move |value, _, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        let version = (!value.is_empty()).then_some(value);
                        this.form.version = version.clone();
                        commands::load_options(&this.core, version, cx);
                        this.on_form_edited(cx);
                    });
                }
            },
            cx,
        );

        // Map size
        let size_choices: Vec<_> = MAP_SIZES
            .into_iter()
            .map(|size| (size, format_map_size(size)))
            .collect();
        let size_select = select_menu(
            "generate-map-size",
            t("maps.generate.mapSize"),
            self.form.map_size.unwrap_or(512),
            size_choices,
            reproducing,
            {
                let owner = owner.clone();
                move |size, _, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        this.form.map_size = Some(size);
                        this.on_form_edited(cx);
                    });
                }
            },
            cx,
        );

        // Teams
        let teams = self.form.num_teams.unwrap_or(2);
        let team_choices: Vec<_> = TEAM_COUNTS
            .into_iter()
            .map(|count| {
                let label = if count == 0 {
                    t("maps.generate.asymmetric")
                } else {
                    count.to_string()
                };
                (count, label)
            })
            .collect();
        let teams_select = select_menu(
            "generate-map-teams",
            t("maps.generate.teams"),
            teams,
            team_choices,
            reproducing,
            {
                let owner = owner.clone();
                move |num_teams, _, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        this.change_teams(num_teams, cx);
                    });
                }
            },
            cx,
        );

        // Spawns (filtered to multiples of teams)
        let spawn_choices: Vec<_> = spawn_counts_for(teams)
            .into_iter()
            .map(|count| (count, count.to_string()))
            .collect();
        let spawns_select = select_menu(
            "generate-map-spawns",
            t("maps.generate.spawns"),
            self.form.spawn_count.unwrap_or(6),
            spawn_choices,
            reproducing,
            {
                let owner = owner.clone();
                move |spawns, _, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        this.form.spawn_count = Some(spawns);
                        this.on_form_edited(cx);
                    });
                }
            },
            cx,
        );

        // Maps to generate (plain 1..=50 number input, matching web's NumberInput)
        let seed_pins_one = !self.form.seed.trim().is_empty();
        let count_disabled = reproducing || seed_pins_one;
        let count_control = recessed_box(
            Input::new(&self.count_input)
                .small()
                .min_h(CONTROL_HEIGHT)
                .bg(tokens(cx).bg)
                .text_size(px(13.))
                .disabled(count_disabled)
                .aria_label(crate::i18n::label("maps.generate.count")),
            cx,
        );

        // Style of game
        let kind_choices: Vec<_> = GENERATION_TYPES
            .into_iter()
            .map(|(kind, label_key, _)| (kind, t(label_key)))
            .collect();
        let kind_select = select_menu(
            "generate-map-kind",
            t("maps.generate.styleOfGame"),
            self.form.generation_type,
            kind_choices,
            reproducing,
            {
                let owner = owner.clone();
                move |kind, _, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        this.form.generation_type = kind;
                        this.on_form_edited(cx);
                    });
                }
            },
            cx,
        );

        let raw_overrides = !self.form.command_line_args.trim().is_empty();
        let issues: Vec<_> = if reproducing || raw_overrides {
            Vec::new()
        } else {
            self.validation.clone()
        };
        let blocking: Vec<_> = issues.iter().filter(|i| i.is_fatal()).collect();
        let advisory: Vec<_> = issues.iter().filter(|i| !i.is_fatal()).collect();

        let grid = two_col_grid(vec![
            row(
                "generate-version-row",
                t("maps.generate.generatorVersion"),
                None,
                false,
                version_select,
                cx,
            )
            .into_any_element(),
            row(
                "generate-size-row",
                t("maps.generate.mapSize"),
                None,
                false,
                size_select,
                cx,
            )
            .into_any_element(),
            row(
                "generate-teams-row",
                t("maps.generate.teams"),
                None,
                false,
                teams_select,
                cx,
            )
            .into_any_element(),
            row(
                "generate-spawns-row",
                t("maps.generate.spawns"),
                None,
                false,
                spawns_select,
                cx,
            )
            .into_any_element(),
            row(
                "generate-count-row",
                t("maps.generate.count"),
                seed_pins_one.then(|| t("maps.generate.seedPinsOneMap")),
                false,
                count_control,
                cx,
            )
            .into_any_element(),
            row(
                "generate-kind-row",
                t("maps.generate.styleOfGame"),
                None,
                false,
                kind_select,
                cx,
            )
            .into_any_element(),
        ]);

        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .when(reproducing, |node| node.opacity(0.45))
            .child(grid)
            .when(!blocking.is_empty() || !advisory.is_empty(), |node| {
                node.child(
                    div()
                        .id("generate-map-issues")
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .children(blocking.into_iter().map(|issue| {
                            div()
                                .px(px(10.))
                                .py(px(8.))
                                .rounded(colors.radius("md"))
                                .border_1()
                                .border_color(colors.error)
                                .bg(colors.surface)
                                .text_size(px(12.))
                                .line_height(px(17.))
                                .text_color(colors.color("error-text"))
                                .child(describe_issue(issue))
                        }))
                        .children(advisory.into_iter().map(|issue| {
                            div()
                                .px(px(10.))
                                .py(px(8.))
                                .rounded(colors.radius("md"))
                                .border_1()
                                .border_color(colors.border)
                                .bg(colors.surface)
                                .text_size(px(12.))
                                .line_height(px(17.))
                                .text_color(colors.muted)
                                .child(describe_issue(issue))
                        })),
                )
            })
    }

    fn render_style_options(&self, reproducing: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let owner = cx.weak_entity();
        let lists = &self.option_lists;
        let style_overrides = !self.form.styles.is_empty() || !self.form.style.is_empty();
        let type_overrides = self.form.generation_type != faf_domain::state::GenerationType::Casual;

        let symmetries = multi_select(
            "generate-map-symmetries",
            t("maps.generate.symmetries"),
            lists.symmetries.clone(),
            self.form.symmetries.clone(),
            t("maps.generate.randomAny"),
            reproducing,
            {
                let owner = owner.clone();
                move |values, _, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        this.form.symmetries = values;
                        this.form.symmetry.clear();
                        this.on_form_edited(cx);
                    });
                }
            },
            cx,
        );

        let styles = multi_select(
            "generate-map-styles",
            t("maps.generate.mapStyles"),
            lists.styles.clone(),
            self.form.styles.clone(),
            t("maps.generate.ownStyle"),
            reproducing,
            {
                let owner = owner.clone();
                move |values, _, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        this.form.styles = values;
                        this.form.style.clear();
                        this.on_form_edited(cx);
                    });
                }
            },
            cx,
        );

        let terrain_styles = multi_select(
            "generate-map-terrain-styles",
            t("maps.generate.terrainStyles"),
            lists.terrain_styles.clone(),
            self.form.terrain_styles.clone(),
            t("maps.generate.randomAny"),
            reproducing,
            {
                let owner = owner.clone();
                move |values, _, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        this.form.terrain_styles = values;
                        this.form.terrain_style.clear();
                        this.on_form_edited(cx);
                    });
                }
            },
            cx,
        );

        let texture_styles = multi_select(
            "generate-map-texture-styles",
            t("maps.generate.textureStyles"),
            lists.texture_styles.clone(),
            self.form.texture_styles.clone(),
            t("maps.generate.randomAny"),
            reproducing,
            {
                let owner = owner.clone();
                move |values, _, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        this.form.texture_styles = values;
                        this.form.texture_style.clear();
                        this.on_form_edited(cx);
                    });
                }
            },
            cx,
        );

        let resource_styles = multi_select(
            "generate-map-resource-styles",
            t("maps.generate.resourceStyles"),
            lists.resource_styles.clone(),
            self.form.resource_styles.clone(),
            t("maps.generate.randomAny"),
            reproducing,
            {
                let owner = owner.clone();
                move |values, _, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        this.form.resource_styles = values;
                        this.form.resource_style.clear();
                        this.on_form_edited(cx);
                    });
                }
            },
            cx,
        );

        let prop_styles = multi_select(
            "generate-map-prop-styles",
            t("maps.generate.propStyles"),
            lists.prop_styles.clone(),
            self.form.prop_styles.clone(),
            t("maps.generate.randomAny"),
            reproducing,
            {
                let owner = owner.clone();
                move |values, _, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        this.form.prop_styles = values;
                        this.form.prop_style.clear();
                        this.on_form_edited(cx);
                    });
                }
            },
            cx,
        );

        let resource_unbounded =
            self.form.resource_density_min.is_none() && self.form.resource_density_max.is_none();
        let resource_slider = density_slider(
            t("maps.generate.resourceDensity"),
            density_range_readout(
                self.form.resource_density_min,
                self.form.resource_density_max,
            ),
            resource_unbounded,
            &self.resource_slider,
            reproducing,
            cx,
        );

        let reclaim_unbounded =
            self.form.reclaim_density_min.is_none() && self.form.reclaim_density_max.is_none();
        let reclaim_slider = density_slider(
            t("maps.generate.reclaimDensity"),
            density_range_readout(self.form.reclaim_density_min, self.form.reclaim_density_max),
            reclaim_unbounded,
            &self.reclaim_slider,
            reproducing,
            cx,
        );

        let grid = two_col_grid(vec![
            row(
                "generate-symmetries-row",
                t("maps.generate.symmetries"),
                None,
                false,
                symmetries,
                cx,
            )
            .into_any_element(),
            row(
                "generate-styles-row",
                t("maps.generate.mapStyles"),
                Some(t("maps.generate.mapStyleHint")),
                false,
                styles,
                cx,
            )
            .into_any_element(),
            row(
                "generate-terrain-row",
                t("maps.generate.terrainStyles"),
                None,
                style_overrides,
                terrain_styles,
                cx,
            )
            .into_any_element(),
            row(
                "generate-texture-row",
                t("maps.generate.textureStyles"),
                None,
                style_overrides,
                texture_styles,
                cx,
            )
            .into_any_element(),
            row(
                "generate-resource-row",
                t("maps.generate.resourceStyles"),
                None,
                style_overrides,
                resource_styles,
                cx,
            )
            .into_any_element(),
            row(
                "generate-prop-row",
                t("maps.generate.propStyles"),
                None,
                style_overrides,
                prop_styles,
                cx,
            )
            .into_any_element(),
            density_row(
                "generate-resource-density-row",
                t("maps.generate.resourceDensity"),
                resource_slider,
                cx,
            )
            .into_any_element(),
            density_row(
                "generate-reclaim-density-row",
                t("maps.generate.reclaimDensity"),
                reclaim_slider,
                cx,
            )
            .into_any_element(),
        ]);

        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .when(reproducing, |node| node.opacity(0.45))
            .when(type_overrides, |node| {
                let kind_label = t(commands::generation_type_label_key(
                    self.form.generation_type,
                ));
                node.child(
                    div()
                        .mb(colors.space(2))
                        .text_size(px(11.))
                        .line_height(px(15.))
                        .text_color(colors.color("warn-text"))
                        .child(t_args(
                            "maps.generate.typeOverridesNote",
                            &[("type", &kind_label)],
                        )),
                )
            })
            .child(grid)
    }

    fn render_advanced_inputs(
        &self,
        reproducing: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();

        // Seed input + reroll button
        let seed_control = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(recessed_box(
                Input::new(&self.seed_input)
                    .small()
                    .min_h(CONTROL_HEIGHT)
                    .bg(tokens(cx).bg)
                    .text_size(px(13.))
                    .disabled(reproducing)
                    .aria_label(crate::i18n::label("maps.generate.seed")),
                cx,
            ))
            .child(
                div()
                    .flex_none()
                    .bg(colors.bg)
                    .rounded(colors.radius("md"))
                    .child(
                        crate::controls::button("generate-map-reroll-seed")
                            .ghost()
                            .w(CONTROL_HEIGHT)
                            .h(CONTROL_HEIGHT)
                            .p_0()
                            .border_1()
                            .border_color(colors.border)
                            .rounded(colors.radius("md"))
                            .disabled(reproducing)
                            .icon(icon("refresh").size(px(13.)).text_color(colors.muted))
                            .accessibility_label(crate::i18n::label("maps.generate.rerollSeed"))
                            .tooltip(crate::i18n::label("maps.generate.rerollSeed"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.reroll_seed(window, cx)),
                            ),
                    ),
            );

        // Output folder: typed or picked in the native folder dialog
        // (`file_picker.rs`), and Reset when set.
        let has_output_path = !self.form.output_path.is_empty();
        let output_start = self.form.output_path.clone();
        let output_control = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(recessed_box(
                Input::new(&self.output_path_input)
                    .small()
                    .min_h(CONTROL_HEIGHT)
                    .bg(tokens(cx).bg)
                    .text_size(px(13.))
                    .disabled(reproducing)
                    .aria_label(crate::i18n::label("maps.generate.outputPath")),
                cx,
            ))
            .child(
                crate::controls::button("generate-map-output-browse")
                    .h(CONTROL_HEIGHT)
                    .disabled(reproducing)
                    .label(crate::i18n::label("settings.paths.browse"))
                    .on_click(cx.listener(move |_, _, window, cx| {
                        let pick = crate::file_picker::Pick::folder(t("maps.generate.outputPath"))
                            .starting_at(&output_start);
                        crate::file_picker::pick(pick, window, cx, |this, path, window, cx| {
                            let path = path.to_string_lossy().into_owned();
                            this.form.output_path = path.clone();
                            this.sync_input(&this.output_path_input.clone(), path, window, cx);
                            this.on_form_edited(cx);
                        });
                    })),
            )
            .when(has_output_path, |node| {
                node.child(
                    crate::controls::button("generate-map-output-reset")
                        .h(CONTROL_HEIGHT)
                        .disabled(reproducing)
                        .label(crate::i18n::label("settings.paths.reset"))
                        .tooltip(crate::i18n::label("settings.paths.resetHint"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.clear_output_path(window, cx);
                        })),
                )
            });

        // Raw CLI arguments
        let raw_args_control = recessed_box(
            Input::new(&self.raw_args_input)
                .small()
                .min_h(CONTROL_HEIGHT)
                .bg(tokens(cx).bg)
                .text_size(px(13.))
                .disabled(reproducing)
                .aria_label(crate::i18n::label("maps.generate.rawArguments")),
            cx,
        );

        div()
            .when(reproducing, |node| node.opacity(0.45))
            .child(two_col_grid(vec![
                row(
                    "generate-seed-row",
                    t("maps.generate.seed"),
                    Some(t("maps.generate.seedHint")),
                    false,
                    seed_control,
                    cx,
                )
                .into_any_element(),
                row(
                    "generate-output-path-row",
                    t("maps.generate.outputPath"),
                    None,
                    false,
                    output_control,
                    cx,
                )
                .into_any_element(),
                row(
                    "generate-raw-args-row",
                    t("maps.generate.rawArguments"),
                    Some(t("maps.generate.rawArgumentsHint")),
                    false,
                    raw_args_control,
                    cx,
                )
                .into_any_element(),
            ]))
    }

    fn render_diagnostics_and_tools(
        &self,
        reproducing: bool,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();

        let diagnostics = div()
            .min_h(CONTROL_HEIGHT)
            .flex()
            .flex_wrap()
            .items_center()
            .gap_y(colors.space(1))
            .gap_x(colors.space(3))
            .text_size(px(12.))
            .child(
                Checkbox::new("generate-map-visualize")
                    .text_label(cx, t("maps.generate.visualize"))
                    .checked(self.form.visualize)
                    .disabled(reproducing)
                    .tooltip(crate::i18n::label("maps.generate.visualizeHint"))
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.form.visualize = *checked;
                        this.on_form_edited(cx);
                    })),
            )
            .child(
                Checkbox::new("generate-map-debug")
                    .text_label(cx, t("maps.generate.debug"))
                    .checked(self.form.debug)
                    .disabled(reproducing)
                    .tooltip(crate::i18n::label("maps.generate.debugHint"))
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.form.debug = *checked;
                        this.on_form_edited(cx);
                    })),
            );

        let show_predicted = self.checked && !self.predicted_name.is_empty() && !reproducing;

        let tools = div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(colors.space(2))
                    .child(
                        crate::controls::button("generate-map-verify")
                            .h(CONTROL_HEIGHT)
                            .disabled(reproducing || busy)
                            .label(crate::i18n::label("maps.generate.checkOptions"))
                            .on_click(cx.listener(|this, _, _, cx| this.run_preflight(cx))),
                    )
                    .child(
                        crate::controls::button("generate-map-help")
                            .h(CONTROL_HEIGHT)
                            .disabled(reproducing)
                            .label(t(if self.show_help {
                                "maps.generate.hideHelp"
                            } else {
                                "maps.generate.showHelp"
                            }))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_help(cx))),
                    ),
            )
            .when(show_predicted, |node| {
                node.child(
                    div()
                        .id("generate-map-predicted-name")
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(colors.radius("sm"))
                        .bg(colors.bg)
                        .border_1()
                        .border_color(colors.border)
                        .font_family(colors.mono_font_family.clone())
                        .text_size(px(12.))
                        .text_color(colors.text)
                        .child(self.predicted_name.clone()),
                )
            });

        div()
            .when(reproducing, |node| node.opacity(0.45))
            .child(two_col_grid(vec![
                row(
                    "generate-diagnostics-row",
                    t("maps.generate.diagnostics"),
                    None,
                    false,
                    diagnostics,
                    cx,
                )
                .into_any_element(),
                row(
                    "generate-tools-row",
                    t("maps.generate.tools"),
                    None,
                    false,
                    tools,
                    cx,
                )
                .into_any_element(),
            ]))
    }

    fn render_cli_help(&self, cx: &App) -> impl IntoElement {
        let colors = tokens(cx);
        let text = if self.help_text.is_empty() {
            t("maps.generate.loadingHelp")
        } else {
            self.help_text.clone()
        };
        crate::scrollbars::panel(
            div()
                .id("generate-map-help-output")
                .max_h(px(260.))
                .overflow_y_scroll()
                .p(px(10.))
                .rounded(colors.radius("md"))
                .bg(colors.bg)
                .border_1()
                .border_color(colors.border)
                .font_family(colors.mono_font_family.clone())
                .text_size(px(11.))
                .line_height(px(16.))
                .text_color(colors.muted)
                .child(text),
            None,
        )
    }

    fn render_presets_bar(&self, reproducing: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let owner = cx.weak_entity();
        let selected_label = self
            .selected_preset_name
            .as_ref()
            .filter(|name| self.presets.iter().any(|p| &p.name == *name))
            .cloned()
            .unwrap_or_else(|| {
                t(if self.presets.is_empty() {
                    "maps.generate.presetsEmpty"
                } else {
                    "maps.generate.presetsLoad"
                })
            });

        let preset_trigger = crate::controls::button("generate-map-presets-trigger")
            .ghost()
            .w_full()
            .h(CONTROL_HEIGHT)
            .px(px(10.))
            .bg(colors.bg)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("md"))
            .disabled(reproducing)
            .accessibility_label(format!("{}: {selected_label}", t("maps.generate.presets")))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(colors.space(2))
                    .min_w_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .text_color(colors.text)
                            .child(selected_label),
                    )
                    .child(
                        icon("chevronDown")
                            .size(px(13.))
                            .flex_none()
                            .text_color(colors.muted),
                    ),
            );

        let presets_picker: AnyElement = if reproducing {
            preset_trigger.into_any_element()
        } else {
            let presets = self.presets.clone();
            let selected_name = self.selected_preset_name.clone();
            let renaming_target = self.renaming_preset.clone();
            let rename_input = self.rename_input.clone();
            let mut trigger_style = StyleRefinement::default();
            trigger_style.size.width = Some(relative(1.0).into());
            Popover::new("generate-map-presets-popover")
                .anchor(Anchor::BottomLeft)
                .open(self.presets_open)
                .on_open_change({
                    let owner = owner.clone();
                    move |open, _, cx| {
                        let open = *open;
                        let _ = owner.update(cx, |this, cx| {
                            this.presets_open = open;
                            if !open {
                                this.renaming_preset = None;
                            }
                            cx.notify();
                        });
                    }
                })
                .trigger_style(trigger_style)
                .trigger(preset_trigger)
                .content(move |_, _, cx| {
                    let colors = tokens(cx).clone();
                    let presets = presets.clone();
                    let selected_name = selected_name.clone();
                    let renaming_target = renaming_target.clone();
                    let rename_input = rename_input.clone();
                    let owner = owner.clone();
                    div()
                        .w(px(300.))
                        .flex()
                        .flex_col()
                        .gap(colors.space(1))
                        .when(presets.is_empty(), |node| {
                            node.child(
                                div()
                                    .p(colors.space(2))
                                    .text_size(px(12.))
                                    .text_color(colors.muted)
                                    .child(crate::i18n::label("maps.generate.presetsEmpty")),
                            )
                        })
                        .when(!presets.is_empty(), |node| {
                            let all_presets = presets.clone();
                            node.child(
                                div()
                                    .id("generate-map-presets-list")
                                    .max_h(px(240.))
                                    .overflow_y_scrollbar()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .children(presets.into_iter().enumerate().map(
                                        |(ix, preset)| {
                                            let is_renaming = renaming_target.as_deref()
                                                == Some(preset.name.as_str());
                                            let is_selected = selected_name.as_deref()
                                                == Some(preset.name.as_str());
                                            if is_renaming {
                                                let candidate = rename_input
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .to_string();
                                                let valid_rename = is_valid_preset_name(&candidate)
                                                    && !all_presets.iter().any(|other| {
                                                        other.name.eq_ignore_ascii_case(&candidate)
                                                            && other.name != preset.name
                                                    });
                                                let old_name = preset.name.clone();
                                                let confirm_owner = owner.clone();
                                                let cancel_owner = owner.clone();
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(colors.space(1))
                                                    .p(colors.space(1))
                                                    .child(
                                                        div().flex_1().min_w_0().child(
                                                            Input::new(&rename_input)
                                                                .small()
                                                                .min_h(px(28.))
                                                                .bg(colors.bg)
                                                                .text_size(crate::text_scale::body())
                                                                .aria_label(format!(
                                                                    "{}: {}",
                                                                    t("maps.generate.presetRename"),
                                                                    preset.name
                                                                )),
                                                        ),
                                                    )
                                                    .child(
                                                        crate::controls::button(("preset-rename-save", ix))
                                                            .primary()
                                                            .h(px(28.))
                                                            .disabled(!valid_rename)
                                                            .label(crate::i18n::label("maps.generate.presetSave"))
                                                            .on_click(move |_, _, cx| {
                                                                let _ = confirm_owner.update(
                                                                    cx,
                                                                    |this, cx| {
                                                                        this.confirm_rename_preset(
                                                                            old_name.clone(),
                                                                            cx,
                                                                        );
                                                                    },
                                                                );
                                                            }),
                                                    )
                                                    .child(
                                                        crate::controls::button(("preset-rename-cancel", ix))
                                                            .ghost()
                                                            .h(px(28.))
                                                            .label(crate::i18n::label("maps.generate.cancel"))
                                                            .on_click(move |_, _, cx| {
                                                                let _ = cancel_owner.update(
                                                                    cx,
                                                                    |this, cx| {
                                                                        this.renaming_preset = None;
                                                                        cx.notify();
                                                                    },
                                                                );
                                                            }),
                                                    )
                                                    .into_any_element()
                                            } else {
                                                let apply_name = preset.name.clone();
                                                let rename_name = preset.name.clone();
                                                let delete_name = preset.name.clone();
                                                let apply_owner = owner.clone();
                                                let rename_owner = owner.clone();
                                                let delete_owner = owner.clone();
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(colors.space(1))
                                                    .child(
                                                        crate::controls::button(("preset-apply", ix))
                                                            .flex_1()
                                                            .min_w_0()
                                                            .ghost()
                                                            .h(px(30.))
                                                            .selected(is_selected)
                                                            .label(preset.name.clone())
                                                            .on_click(move |_, window, cx| {
                                                                let _ = apply_owner.update(
                                                                    cx,
                                                                    |this, cx| {
                                                                        this.apply_preset(
                                                                            &apply_name,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    },
                                                                );
                                                            }),
                                                    )
                                                    .child(
                                                        crate::controls::button(("preset-rename", ix))
                                                            .ghost()
                                                            .size(px(28.))
                                                            .w(px(28.))
                                                            .h(px(28.))
                                                            .p_0()
                                                            .icon(icon("edit").size(px(13.)))
                                                            .accessibility_label(format!(
                                                                "{}: {}",
                                                                t("maps.generate.presetRename"),
                                                                preset.name
                                                            ))
                                                            .tooltip(t(
                                                                "maps.generate.presetRename",
                                                            ))
                                                            .on_click(move |_, window, cx| {
                                                                let _ = rename_owner.update(
                                                                    cx,
                                                                    |this, cx| {
                                                                        this.begin_rename_preset(
                                                                            rename_name.clone(),
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    },
                                                                );
                                                            }),
                                                    )
                                                    .child(
                                                        crate::controls::button(("preset-delete", ix))
                                                            .ghost()
                                                            .size(px(28.))
                                                            .w(px(28.))
                                                            .h(px(28.))
                                                            .p_0()
                                                            .icon(
                                                                icon("trash")
                                                                    .size(px(13.))
                                                                    .text_color(
                                                                        colors.color("error-text"),
                                                                    ),
                                                            )
                                                            .accessibility_label(format!(
                                                                "{}: {}",
                                                                t("maps.generate.presetDelete"),
                                                                preset.name
                                                            ))
                                                            .tooltip(t(
                                                                "maps.generate.presetDelete",
                                                            ))
                                                            .on_click(move |_, _, cx| {
                                                                let _ = delete_owner.update(
                                                                    cx,
                                                                    |this, cx| {
                                                                        this.delete_preset(
                                                                            delete_name.clone(),
                                                                            cx,
                                                                        );
                                                                    },
                                                                );
                                                            }),
                                                    )
                                                    .into_any_element()
                                            }
                                        },
                                    )),
                            )
                        })
                        .into_any_element()
                })
                .into_any_element()
        };

        let typed_name = self.preset_name_input.read(cx).value().trim().to_string();
        let name_usable = is_valid_preset_name(&typed_name) && typed_name.len() <= MAX_PRESET_NAME;
        let existing = self
            .presets
            .iter()
            .any(|preset| preset.name.eq_ignore_ascii_case(&typed_name));
        let save_label = if self.preset_saved {
            t("maps.generate.settingsSaved")
        } else if existing {
            t("maps.generate.presetReplace")
        } else {
            t("maps.generate.presetSave")
        };

        // Unified input + Save field matching `.generate-map-preset-name-field`.
        let create_preset_control = div()
            .flex()
            .items_center()
            .min_h(px(36.))
            .overflow_hidden()
            .bg(colors.bg)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("md"))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.preset_name_input)
                        .appearance(false)
                        .small()
                        .min_h(CONTROL_HEIGHT)
                        .text_size(px(13.))
                        .disabled(reproducing)
                        .aria_label(crate::i18n::label("maps.generate.presetNamePlaceholder")),
                ),
            )
            .child(
                div()
                    .flex_none()
                    .border_l_1()
                    .border_color(colors.border)
                    .child(
                        crate::controls::button("generate-map-preset-save")
                            .ghost()
                            .h(CONTROL_HEIGHT)
                            .px(px(12.))
                            .rounded_none()
                            .disabled(reproducing || !name_usable)
                            .label(save_label)
                            .on_click(cx.listener(|this, _, _, cx| this.save_preset(cx))),
                    ),
            );

        div()
            .py(px(10.))
            .pr(px(19.))
            .border_t_1()
            .border_color(colors.border)
            .when(reproducing, |node| node.opacity(0.45))
            .child(two_col_grid(vec![
                row(
                    "generate-presets-row",
                    t("maps.generate.presets"),
                    None,
                    false,
                    presets_picker,
                    cx,
                )
                .into_any_element(),
                row(
                    "generate-preset-create-row",
                    t("maps.generate.presetCreateName"),
                    None,
                    false,
                    create_preset_control,
                    cx,
                )
                .into_any_element(),
            ]))
    }

    fn render_actions_footer(
        &self,
        busy: bool,
        reproducing: bool,
        reproduce_valid: bool,
        submittable: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = tokens(cx);
        let submit_disabled = busy
            || if reproducing {
                !reproduce_valid
            } else {
                !submittable
            };
        let submit_label = if busy {
            t("maps.generate.working")
        } else if reproducing {
            t("maps.generate.reproduce")
        } else {
            t("maps.generate.generate")
        };

        div()
            .pt(px(14.))
            .pb(px(19.))
            .pr(px(19.))
            .border_t_1()
            .border_color(colors.border)
            .flex()
            .items_center()
            .justify_end()
            .gap(colors.space(2))
            .child(
                div()
                    .bg(colors.surface_raised)
                    .rounded(colors.radius("md"))
                    .child(
                        crate::controls::button("generate-map-close")
                            .ghost()
                            .h(CONTROL_HEIGHT)
                            .border_1()
                            .border_color(colors.border_strong)
                            .rounded(colors.radius("md"))
                            .label(crate::i18n::label("maps.generate.close"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
            )
            .when(busy, |node| {
                node.child(
                    crate::controls::button("generate-map-cancel")
                        .h(CONTROL_HEIGHT)
                        .label(crate::i18n::label("maps.generate.cancel"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            commands::cancel(&this.core, cx);
                        })),
                )
            })
            .child(
                crate::controls::button("generate-map-submit")
                    .primary()
                    .h(CONTROL_HEIGHT)
                    .disabled(submit_disabled)
                    .label(submit_label)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            )
    }

    pub(super) fn submittable(&self, cx: &App) -> bool {
        if self.is_reproducing(cx) {
            return self.reproduce_valid(cx);
        }
        can_generate(&self.form, &self.validation)
    }
}
