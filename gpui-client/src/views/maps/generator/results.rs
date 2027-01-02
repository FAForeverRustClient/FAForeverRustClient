//! Right column of the map generator dialog: live generation progress, failure
//! alert with Retry, generated map thumbnails & large preview, enlarged preview
//! dialog, decoded facts grid, and result actions (copy, delete, use map).
//!
//! Mirrors `ui/src/features/maps/GeneratedMapResults.tsx`.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use faf_domain::protocol::map_generator_name::DecodedMapName;
use faf_domain::state::settings::PreferenceList;
use faf_domain::state::SettingsCommand;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::WindowExt;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args};
use crate::map_placeholder::generated_placeholder;
use crate::theme::{icon, tokens};

use super::controls::CONTROL_HEIGHT;
use super::presentation::generator_parameters;
use super::progress::{failure_notice, format_progress};
use super::GeneratorDialog;

/// The kit's `Spinner`, turned by the window in the picture it already has.
/// The kit's own draws the whole dialog again for every step.
fn spinner(size: Pixels, color: Hsla) -> Svg {
    svg()
        .path("icons/loader.svg")
        .flex_none()
        .size(size)
        .text_color(color)
        .with_timed_transformation(
            TimedTransformation::rotation(Duration::from_millis(800), Transformation::default())
                .with_easing(Easing::EaseInOut),
        )
}

impl GeneratorDialog {
    pub(super) fn render_results_pane(
        &mut self,
        body_max_height: Pixels,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let busy = self.status.is_busy();
        let reproducing = self.is_reproducing(cx);
        let failure = (!busy).then(|| self.failure.clone()).flatten();

        let failure_el = failure.map(|reason| {
            let retry_btn = self.last_run.is_some().then(|| {
                crate::controls::button("generate-map-retry")
                    .label(crate::i18n::label("common.retry"))
                    .on_click(cx.listener(|this, _, _, cx| this.retry(cx)))
            });
            failure_notice("generate-map-failure", &reason, retry_btn, None)
        });

        let body: AnyElement = if busy {
            let progress_text = format_progress(&self.status).unwrap_or_default();
            div()
                .flex_1()
                .min_h(px(280.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(16.))
                .p(px(24.))
                .child(spinner(px(32.), colors.color("faction-uef")))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .text_center()
                        .child(progress_text),
                )
                .into_any_element()
        } else if let Some(current_map) = self.current_map().map(str::to_owned) {
            self.render_generated_result(current_map, cx)
                .into_any_element()
        } else {
            self.render_empty_preview(reproducing, cx)
                .into_any_element()
        };

        // Holds the height of a one-map result (mirroring `.generate-map-preview-ghost`)
        // so the dialog keeps balanced proportions before and after a run.
        let min_pane_h = body_max_height.min(px(760.));

        crate::scrollbars::panel(
            div()
                .id("generate-map-preview-pane")
                .when(wide, |node| {
                    node.flex_basis(px(0.)).flex_grow(1.0).min_w(px(400.))
                })
                .when(!wide, |node| node.w_full())
                .min_h(min_pane_h)
                .max_h(body_max_height)
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(colors.space(3))
                .p(px(18.))
                .bg(colors.surface)
                .border_1()
                .border_color(colors.border)
                .rounded(colors.radius("lg"))
                .children(failure_el)
                .child(body),
            None,
        )
    }

    fn render_empty_preview(&self, reproducing: bool, cx: &App) -> Div {
        let colors = tokens(cx);
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .gap(colors.space(3))
            .child(
                div()
                    .w(px(360.))
                    .h(px(360.))
                    .max_w_full()
                    .rounded(colors.radius("md"))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.bg)
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        img(ImageSource::from(generated_placeholder()))
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    ),
            )
            .when(reproducing, |node| {
                node.child(
                    div()
                        .w_full()
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(colors.muted)
                        .child(crate::i18n::label("maps.generate.rebuildingHint")),
                )
            })
    }

    fn render_generated_result(&mut self, current_map: String, cx: &mut Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        let results = self.results.clone().unwrap_or_default();
        let selected_index = self.selected_map_index.min(results.len().saturating_sub(1));
        let real_preview = self.preview_image(&current_map, cx);
        let preview_source = real_preview.clone().unwrap_or_else(generated_placeholder);
        let can_zoom = real_preview.is_some();
        let current_facts = self.decoded.get(&current_map).cloned();
        let pickable = self.on_generated.is_some();
        let use_label = t(if pickable {
            "maps.generate.useMap"
        } else {
            "maps.generate.close"
        });

        // Multi-map thumbnail strip
        let thumbs = (results.len() > 1).then(|| {
            let items: Vec<_> = results
                .iter()
                .enumerate()
                .map(|(idx, map_name)| {
                    let active = idx == selected_index;
                    let thumb_img = self
                        .preview_image(map_name, cx)
                        .unwrap_or_else(generated_placeholder);
                    let border = if active { colors.accent } else { colors.border };
                    div()
                        .id(("generate-map-thumb", idx))
                        .role(Role::Button)
                        .aria_label(format!("{}: {}", idx + 1, map_name))
                        .aria_selected(active)
                        .cursor_pointer()
                        .flex()
                        .flex_none()
                        .flex_col()
                        .items_center()
                        .gap(px(4.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.selected_map_index = idx;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .w(px(56.))
                                .h(px(56.))
                                .rounded(colors.radius("sm"))
                                .border_2()
                                .border_color(border)
                                .bg(colors.bg)
                                .overflow_hidden()
                                .child(
                                    img(ImageSource::from(thumb_img))
                                        .size_full()
                                        .object_fit(ObjectFit::Cover),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if active { colors.text } else { colors.muted })
                                .child((idx + 1).to_string()),
                        )
                })
                .collect();
            div()
                .id("generate-map-thumbs-strip")
                .flex()
                .items_center()
                .gap(colors.space(2))
                .overflow_x_scroll()
                .pb(px(4.))
                .children(items)
        });

        // Clickable large square preview (opens zoom dialog when real preview is available)
        let zoom_core = self.core.clone();
        let zoom_map = current_map.clone();
        let zoom_image = real_preview.clone();
        let zoom_facts = current_facts.clone();
        let preview_box = div()
            .id("generate-map-preview-zoom")
            .role(Role::Button)
            .aria_label(crate::i18n::label("maps.generate.enlargePreview"))
            .w(px(360.))
            .h(px(360.))
            .max_w_full()
            .mx_auto()
            .rounded(colors.radius("md"))
            .border_1()
            .border_color(colors.border)
            .bg(colors.bg)
            .overflow_hidden()
            .when(can_zoom, |node| {
                node.cursor_pointer()
                    .hover(|style| style.border_color(colors.border_strong))
                    .on_click(move |_, window, cx| {
                        if let Some(image) = zoom_image.clone() {
                            open_zoom_dialog(
                                zoom_core.clone(),
                                zoom_map.clone(),
                                image,
                                zoom_facts.clone(),
                                window,
                                cx,
                            );
                        }
                    })
            })
            .child(
                img(ImageSource::from(preview_source))
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            );

        // Map name + star + copy button
        let favorite = self.core.read(cx).read(|state| {
            state
                .settings
                .browsing
                .favorite_maps
                .iter()
                .any(|map| map.eq_ignore_ascii_case(&current_map))
        });
        let favorite_folder = current_map.to_lowercase();
        let copy_name = current_map.clone();
        let copy_label = t(if self.copied {
            "maps.generate.copied"
        } else {
            "maps.generate.copyName"
        });
        let name_row = div()
            .flex()
            .flex_col()
            .gap(px(3.))
            .min_w_0()
            .child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(colors.subtle)
                    .child(t("maps.generate.reproduceTitle").to_uppercase()),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(colors.space(2))
                    .min_w_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(px(19.))
                            .text_color(colors.text)
                            .child(current_map.clone()),
                    )
                    .child(
                        crate::controls::button("generate-map-favorite")
                            .ghost()
                            .size(px(26.))
                            .w(px(26.))
                            .h(px(26.))
                            .p_0()
                            .icon(crate::theme::star(favorite).size(px(15.)).text_color(
                                if favorite {
                                    colors.accent
                                } else {
                                    colors.muted
                                },
                            ))
                            .accessibility_label(t_args(
                                if favorite {
                                    "maps.vault.removeFavoriteAria"
                                } else {
                                    "maps.vault.addFavoriteAria"
                                },
                                &[("name", current_map.as_str())],
                            ))
                            .tooltip(t(if favorite {
                                "maps.vault.removeFavorite"
                            } else {
                                "maps.vault.addFavorite"
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.core.read(cx).dispatch(SettingsCommand::SetListMember {
                                    list: PreferenceList::FavoriteMaps,
                                    value: favorite_folder.clone(),
                                    member: !favorite,
                                });
                            })),
                    )
                    .child(
                        crate::controls::button("generate-map-copy-name")
                            .ghost()
                            .size(px(26.))
                            .w(px(26.))
                            .h(px(26.))
                            .p_0()
                            .icon(icon(if self.copied { "check" } else { "copy" }).size(px(14.)))
                            .accessibility_label(crate::i18n::label("maps.generate.copyName"))
                            .tooltip(copy_label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.copy_map_name(copy_name.clone(), cx);
                            })),
                    ),
            );

        // Decoded facts strip (3 columns, full bleed across the preview pane)
        let facts_grid = current_facts
            .as_ref()
            .map(|facts| render_facts_grid(facts, 3, false, cx));

        // Actions: Delete + Use map / Close
        let delete_name = current_map.clone();
        let pick_name = current_map.clone();
        let actions = div()
            .pt(colors.space(2))
            .mt_auto()
            .flex()
            .items_center()
            .gap(colors.space(2))
            .child(
                div()
                    .bg(colors.error.opacity(0.06))
                    .rounded(colors.radius("md"))
                    .child(
                        crate::controls::button("generate-map-delete-result")
                            .ghost()
                            .h(CONTROL_HEIGHT)
                            .border_1()
                            .border_color(crate::theme::color_mix(
                                colors.error,
                                0.45,
                                colors.border,
                            ))
                            .rounded(colors.radius("md"))
                            .text_color(colors.color("error-text"))
                            .icon(
                                icon("trash")
                                    .size(px(14.))
                                    .text_color(colors.color("error-text")),
                            )
                            .label(crate::i18n::label("maps.generate.presetDelete"))
                            .tooltip(crate::i18n::label("maps.vault.uninstall"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.delete_generated_map(&delete_name, cx);
                            })),
                    ),
            )
            .child(
                crate::controls::button("generate-map-use-result")
                    .primary()
                    .flex_1()
                    .h(CONTROL_HEIGHT)
                    .label(use_label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.on_generated.is_some() {
                            this.pick_map(pick_name.clone(), window, cx);
                        } else {
                            window.close_dialog(cx);
                        }
                    })),
            );

        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .min_w_0()
            .children(thumbs)
            .child(preview_box)
            .child(name_row)
            .children(facts_grid)
            .child(actions)
    }
}

/// Labelled parameter facts strip (`.facts-strip` / `GeneratorFactsStrip`),
/// shared by the results pane (3 columns, full bleed) and the enlarged preview
/// dialog (4 columns, dense).
fn render_facts_grid(decoded: &DecodedMapName, columns: usize, dense: bool, cx: &App) -> Div {
    let colors = tokens(cx);
    let rows = generator_parameters(decoded);
    let cols = columns.max(1);
    let mut grid = div()
        .flex()
        .flex_col()
        .gap(if dense {
            colors.space(2)
        } else {
            colors.space(3)
        })
        .when(!dense, |node| {
            node.mx(px(-18.)).px(colors.space(4)).py(px(14.))
        })
        .when(dense, |node| node.px(colors.space(3)).py(colors.space(2)))
        .bg(colors.surface.blend(colors.bg.opacity(0.45)))
        .border_t_1()
        .border_b_1()
        .border_color(colors.border);
    for chunk in rows.chunks(cols) {
        let mut line = div().flex().items_start().min_w_0();
        for (col_idx, (label, value)) in chunk.iter().enumerate() {
            let side_pad = if dense {
                colors.space(2)
            } else {
                colors.space(3)
            };
            line = line.child(
                div()
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_w_0()
                    .pr(side_pad)
                    .when(col_idx > 0, |cell| {
                        cell.pl(side_pad).border_l_1().border_color(colors.border)
                    })
                    .flex()
                    .flex_col()
                    .gap(px(if dense { 1. } else { 3. }))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .line_height(px(14.))
                            .text_color(colors.subtle)
                            .child(label.to_uppercase()),
                    )
                    .child(
                        div()
                            .text_size(px(if dense { 13. } else { 15. }))
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(px(if dense { 17. } else { 20. }))
                            .text_color(colors.text)
                            .child(value.clone()),
                    ),
            );
        }
        for _ in chunk.len()..cols {
            line = line.child(div().flex_1().flex_basis(px(0.)).min_w_0());
        }
        grid = grid.child(line);
    }
    grid
}

/// Stacked enlarged preview dialog matching `MapPreviewDialog` in
/// `GenerateMapModal.tsx`.
fn open_zoom_dialog(
    core: Entity<crate::core::Core>,
    map_name: String,
    image: Arc<Image>,
    facts: Option<DecodedMapName>,
    window: &mut Window,
    cx: &mut App,
) {
    let title = map_name.clone();
    let zoom = cx.new(|cx| crate::views::map_zoom::ZoomState::new(map_name.clone(), cx));
    let copied = Rc::new(Cell::new(false));
    window.open_dialog(cx, move |dialog, window, cx| {
        let colors = tokens(cx);
        let side = crate::views::map_zoom::preview_side(window, facts.is_some());
        let copy_name = map_name.clone();
        let mark = copied.clone();
        let copy = crate::views::map_zoom::copy_name_button(
            "generate-map-zoom-copy",
            copied.get(),
            false,
            cx,
        )
        .on_click(move |_, window, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copy_name.clone()));
            mark.set(true);
            window.refresh();
        });
        crate::views::map_zoom::preview_frame(dialog, side, cx).child(
            div()
                .flex()
                .flex_col()
                .gap(colors.space(2))
                .w(px(side))
                .max_w_full()
                .child(crate::views::map_zoom::preview_header(
                    title.clone(),
                    Some(copy),
                    None,
                    cx,
                ))
                .child(crate::views::map_zoom::zoomable(
                    &zoom,
                    img(ImageSource::from(image.clone()))
                        .size_full()
                        .object_fit(ObjectFit::Contain)
                        .into_any_element(),
                    crate::views::map_zoom::CopySource::Image(image.clone()),
                    px(side),
                    cx,
                ))
                .children(
                    crate::views::map_3d::view_button(
                        "generate-map-zoom-3d",
                        &core,
                        &map_name,
                        &title,
                        cx,
                    )
                    .map(|open| div().flex().justify_end().child(open)),
                )
                .children(
                    facts
                        .as_ref()
                        .map(|info| render_facts_grid(info, 4, true, cx)),
                ),
        )
    });
}
