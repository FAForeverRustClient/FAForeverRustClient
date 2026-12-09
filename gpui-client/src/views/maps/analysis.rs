use std::sync::Arc;

use faf_domain::native::MapAnalysis;
use faf_domain::protocol::navigation::NavLayer;
use gpui_kit::component::WindowExt;
use gpui_kit::prelude::*;

use crate::views::play::maps::png_data_bytes;

use super::*;

impl MapsView {
    pub(super) fn show_analysis(
        &self,
        item: &MapItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let game_path = self
            .core
            .read(cx)
            .read(|state| state.settings.game_path.clone());
        let folder = item.folder().to_owned();
        let name = item.name().to_owned();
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
                result: None,
                selected: 0,
                _load,
            }
        });
        window.open_dialog(cx, move |dialog, window, _| {
            dialog
                .title(name.clone())
                .width(window.viewport_size().width.min(px(700.)) - px(32.))
                .child(analysis.clone())
        });
    }
}

struct AnalysisView {
    result: Option<Result<AnalysisPictures, String>>,
    selected: usize,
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
        let height = (window.viewport_size().height - px(290.)).clamp(px(140.), px(470.));
        let mut body = div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .text_size(px(13.))
            .child(
                div()
                    .text_color(colors.muted)
                    .child(t("maps.analysis.kicker")),
            );
        match &self.result {
            None => body = body.child(t("maps.analysis.reading")),
            Some(Err(reason)) => {
                body = body.child(div().text_color(colors.error).child(reason.clone()))
            }
            Some(Ok(pictures)) => {
                let overlay = &pictures.overlays[self.selected];
                let choice = div()
                    .id("map-analysis-layers")
                    .role(Role::Group)
                    .aria_label(t("maps.analysis.viewsAria"))
                    .flex()
                    .flex_wrap()
                    .gap(colors.space(1))
                    .children(pictures.overlays.iter().enumerate().map(|(index, layer)| {
                        vault::button(("map-analysis-layer", index), layer.label)
                            .selected(self.selected == index)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.selected = index;
                                cx.notify();
                            }))
                    }));
                let art =
                    div()
                        .id("map-analysis-image")
                        .role(Role::Image)
                        .aria_label(t(overlay.label))
                        .relative()
                        .h(height)
                        .w_full()
                        .overflow_hidden()
                        .rounded(colors.radius("md"))
                        .bg(colors.surface_raised)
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
                body = body
                    .child(choice)
                    .child(art)
                    .child(overlay.summary.clone())
                    .child(
                        div()
                            .text_color(colors.muted)
                            .child(overlay.explanation.clone()),
                    );
            }
        }
        body
    }
}
