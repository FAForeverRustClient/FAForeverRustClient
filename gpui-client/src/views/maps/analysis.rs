use std::sync::Arc;

use faf_domain::native::MapAnalysis;
use faf_domain::protocol::navigation::NavLayer;
use gpui_kit::component::WindowExt;
use gpui_kit::prelude::*;

use crate::views::play::maps::png_data_bytes;

use super::*;

impl MapsView {
    pub(super) fn show_in_3d(&self, item: &MapItem, window: &mut Window, cx: &mut App) {
        let (folder, name) = (item.folder().to_owned(), item.name().to_owned());
        crate::views::map_3d::open(&self.core, folder, name, window, cx);
    }

    pub(super) fn show_analysis(
        &self,
        item: &MapItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (folder, name) = (item.folder().to_owned(), item.name().to_owned());
        Self::open_analysis(&self.core, folder, name, window, cx);
    }

    /// The analysis of an installed map, in a dialog of its own.
    pub(in crate::views) fn open_analysis(
        core: &Entity<Core>,
        folder: String,
        name: String,
        window: &mut Window,
        cx: &mut App,
    ) {
        let game_path = core.read(cx).read(|state| state.settings.game_path.clone());
        let load = cx.background_executor().spawn(async move {
            faf_app::infra::map_analysis::map_analysis(&folder, &game_path)
                .map(AnalysisPictures::from)
        });
        let analysis = cx.new(|cx| {
            cx.on_release(|this: &mut AnalysisView, cx| {
                if let Some(Ok(pictures)) = this.result.take() {
                    if let Some(base) = pictures.base {
                        base.remove_asset(cx);
                    }
                    for overlay in pictures.overlays {
                        if let Some(image) = overlay.image {
                            image.remove_asset(cx);
                        }
                    }
                }
            })
            .detach();
            let _load = cx.spawn(async move |view: WeakEntity<AnalysisView>, cx| {
                let result = load.await;
                let _ = view.update(cx, |view, cx| {
                    view.result = Some(result);
                    cx.notify();
                });
            });
            AnalysisView {
                title: name.clone(),
                result: None,
                selected: 0,
                zoom: cx.new(|cx| crate::views::map_zoom::ZoomState::new(name, cx)),
                _load,
            }
        });
        // `.modal-panel.map-preview-modal`: the map preview's own frame, 20 px
        // above and below and 24 px at the sides, as wide as its square picture.
        window.open_dialog(cx, move |dialog, window, cx| {
            let side = crate::views::map_zoom::preview_side(window, true);
            crate::views::map_zoom::preview_frame(dialog, side, cx).child(analysis.clone())
        });
    }
}

struct AnalysisView {
    title: String,
    result: Option<Result<AnalysisPictures, String>>,
    selected: usize,
    /// The pan and zoom of the picture.
    zoom: Entity<crate::views::map_zoom::ZoomState>,
    _load: Task<()>,
}

struct AnalysisPictures {
    base: Option<Arc<Image>>,
    overlays: Vec<Overlay>,
}

struct Overlay {
    label: &'static str,
    image: Option<Arc<Image>>,
    summary: String,
    explanation: String,
    reclaim: bool,
}

fn picture(data: &str) -> Option<Arc<Image>> {
    Some(Arc::new(Image::from_bytes(
        ImageFormat::Png,
        png_data_bytes(data)?,
    )))
}

impl From<MapAnalysis> for AnalysisPictures {
    fn from(analysis: MapAnalysis) -> Self {
        let mut overlays: Vec<_> = analysis
            .layers
            .into_iter()
            .map(|layer| {
                let label = match layer.layer {
                    NavLayer::Land => "maps.analysis.land",
                    NavLayer::Hover => "maps.analysis.hover",
                    NavLayer::Amphibious => "maps.analysis.amphibious",
                    NavLayer::Naval => "maps.analysis.naval",
                };
                let count = layer.regions.to_string();
                let share = (layer.reachable * 100.).round().to_string();
                Overlay {
                    label,
                    image: picture(&layer.image),
                    summary: t_args(
                        "maps.analysis.regions",
                        &[("count", &count), ("share", &share)],
                    ),
                    explanation: t(if analysis.has_water {
                        "maps.analysis.explainer"
                    } else {
                        "maps.analysis.explainerDry"
                    }),
                    reclaim: false,
                }
            })
            .collect();
        let reclaim = analysis.reclaim;
        let format = |number: f64| {
            if number.is_finite() {
                number.round().to_string()
            } else {
                "0".into()
            }
        };
        overlays.push(Overlay {
            label: "maps.analysis.reclaim",
            image: picture(&reclaim.image),
            summary: t_args(
                "maps.analysis.reclaimTotals",
                &[
                    ("mass", &format(reclaim.mass)),
                    ("energy", &format(reclaim.energy)),
                ],
            ),
            explanation: t_args(
                if reclaim.valued == reclaim.props {
                    "maps.analysis.reclaimProps"
                } else {
                    "maps.analysis.reclaimPropsUnknown"
                },
                &[
                    ("count", &reclaim.props.to_string()),
                    (
                        "unknown",
                        &reclaim.props.saturating_sub(reclaim.valued).to_string(),
                    ),
                ],
            ),
            reclaim: true,
        });
        Self {
            base: picture(&analysis.preview),
            overlays,
        }
    }
}

impl Render for AnalysisView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let side = crate::views::map_zoom::preview_side(window, true);
        // `.map-preview-dialog-header`: the map's name over the kicker.
        let header = crate::views::map_zoom::preview_header(
            self.title.clone(),
            None,
            Some(t("maps.analysis.kicker").into_any_element()),
            cx,
        );
        let mut body = div()
            .flex()
            .flex_col()
            .w(px(side))
            .max_w_full()
            .gap(colors.space(2))
            .child(header);
        match &self.result {
            None => {
                body = body.child(
                    div()
                        .id("map-analysis-loading")
                        .role(Role::Status)
                        .flex()
                        .items_center()
                        .gap(colors.space(2))
                        .py(colors.space(4))
                        .text_size(px(13.))
                        .text_color(colors.muted)
                        .child(crate::theme::icon("refresh").size(px(15.)))
                        .child(t("maps.analysis.reading")),
                )
            }
            Some(Err(reason)) => body = body.child(vault::notice(reason.clone(), true, None, cx)),
            Some(Ok(pictures)) => {
                let overlay = &pictures.overlays[self.selected];
                let view = cx.entity().downgrade();
                let choice = div().flex().mb(colors.space(2)).child(
                    crate::views::settings::segmented_control(
                        "map-analysis-layers",
                        t("maps.analysis.viewsAria"),
                        pictures
                            .overlays
                            .iter()
                            .enumerate()
                            .map(|(index, layer)| (index, t(layer.label)))
                            .collect(),
                        self.selected,
                        move |index, _, cx| {
                            let _ = view.update(cx, |view, cx| {
                                view.selected = index;
                                cx.notify();
                            });
                        },
                        &colors,
                    ),
                );
                let stack =
                    div()
                        .relative()
                        .size_full()
                        .children(pictures.base.as_ref().map(|base| {
                            img(base.clone()).size_full().object_fit(ObjectFit::Contain)
                        }))
                        .children(overlay.image.as_ref().map(|art| {
                            div()
                                .absolute()
                                .inset_0()
                                .opacity(if overlay.reclaim { 0.9 } else { 0.68 })
                                .child(img(art.clone()).size_full().object_fit(ObjectFit::Contain))
                        }));
                self.zoom.update(cx, |zoom, _| {
                    zoom.show(&format!("{}: {}", self.title, t(overlay.label)))
                });
                let art = crate::views::map_zoom::zoomable(
                    &self.zoom,
                    stack.into_any_element(),
                    crate::views::map_zoom::CopySource::Nothing,
                    px(side),
                    cx,
                );
                body = body.child(choice).child(art).child(
                    // `.map-analysis-facts`
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .pt(colors.space(2))
                        .text_size(px(12.))
                        .child(overlay.summary.clone())
                        .child(
                            div()
                                .text_color(colors.muted)
                                .child(overlay.explanation.clone()),
                        ),
                );
            }
        }
        body
    }
}
