//! An installed map's pathing and reclaim over its preview: where each kind
//! of unit can go, which starts that joins or separates, and where the
//! reclaim is worth the trip. The map stays visible under it, and what every
//! mark on it means stands beside it ([`model`] works it out, [`draw`] draws
//! it).

mod draw;
mod model;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use faf_domain::protocol::navigation::{Ground, NavLayer};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::WindowExt;
use gpui_kit::prelude::*;

use crate::i18n::t_plural;
use crate::theme::Tokens;
use crate::views::leaderboard::format::number;
use crate::views::map_zoom;
use crate::views::play::maps::png_data_bytes;

use super::*;
use model::{area_name, Analysis, Layer, Verdict, REST, SIDE};

/// The legend's width beside the map, and the window width from which it
/// stands there rather than under it.
const LEGEND_WIDTH: f32 = 272.;
const SIDE_BY_SIDE: f32 = 800.;
/// What the dialog adds around its content (`map_zoom::preview_frame`).
const FRAME_WIDTH: f32 = 50.;
/// The zoom controls under the picture, which the legend ends level with.
const CONTROLS_HEIGHT: f32 = 44.;
const GROUNDS: [Ground; 3] = [Ground::Open, Ground::Steep, Ground::Blocked];
/// A start, an area's letter, and their marks in the legend.
const MARK: f32 = 20.;
/// How near what the pointer was on still counts, in pixels of the pictures.
/// Ground is full of specks a few pixels wide, and passing over one is not
/// pointing at it.
const STICKY: usize = 8;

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
        let game_path = self
            .core
            .read(cx)
            .read(|state| state.settings.game_path.clone());
        let folder = item.folder().to_owned();
        let name = item.name().to_owned();
        let load = cx.background_executor().spawn(async move {
            faf_app::infra::map_analysis::map_areas(&folder, &game_path).map(|mut map| {
                let base = png_data_bytes(&std::mem::take(&mut map.preview))
                    .map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes)));
                Loaded {
                    base,
                    analysis: Analysis::from(map),
                }
            })
        });
        let analysis = cx.new(|cx| {
            cx.on_release(|this: &mut AnalysisView, cx| {
                if let Some(Ok(loaded)) = this.result.take() {
                    if let Some(base) = loaded.base {
                        base.remove_asset(cx);
                    }
                }
                if let Some((_, old)) = this.drawn.take() {
                    cx.drop_image(old, None);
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
                pointed: None,
                on_map: false,
                drawn: None,
                picture: Rc::default(),
                zoom: cx.new(|cx| map_zoom::ZoomState::new(name, cx)),
                _load,
            }
        });
        window.open_dialog(cx, move |dialog, window, cx| {
            map_zoom::preview_frame(dialog, Shape::of(window).width(), cx).child(analysis.clone())
        });
    }
}

/// How the dialog fits the window: the map's side, and whether the legend has
/// room beside it.
#[derive(Clone, Copy)]
struct Shape {
    side: f32,
    beside: bool,
}

impl Shape {
    fn of(window: &Window) -> Self {
        let width = f32::from(window.viewport_size().width);
        let side = map_zoom::preview_side(window, true);
        let beside = width >= SIDE_BY_SIDE;
        Self {
            side: if beside {
                side.min(width - 2. * FRAME_WIDTH - LEGEND_WIDTH)
            } else {
                side
            },
            beside,
        }
    }

    fn width(self) -> f32 {
        if self.beside {
            self.side + 16. + LEGEND_WIDTH
        } else {
            self.side
        }
    }
}

struct AnalysisView {
    title: String,
    result: Option<Result<Loaded, String>>,
    /// The layer shown, or the reclaim after the last of them.
    selected: usize,
    /// What the pointer is on, on the map or in the legend: a cell value of
    /// the layer, or the index of a reclaim spot.
    pointed: Option<u8>,
    /// Whether the pointer is there on the map, rather than in the legend.
    on_map: bool,
    /// The picture over the map and what it was drawn for.
    drawn: Option<(Drawn, Arc<RenderImage>)>,
    /// Where the map was last laid out, zoomed or not.
    picture: Rc<Cell<Bounds<Pixels>>>,
    /// The pan and zoom of the picture.
    zoom: Entity<map_zoom::ZoomState>,
    _load: Task<()>,
}

struct Loaded {
    base: Option<Arc<Image>>,
    analysis: Analysis,
}

#[derive(PartialEq)]
struct Drawn {
    selected: usize,
    pointed: Option<u8>,
    /// The theme's, which can change under an open dialog.
    colors: [Hsla; 3],
}

impl AnalysisView {
    fn point_at(&mut self, pointed: Option<u8>, on_map: bool, cx: &mut Context<Self>) {
        if (self.pointed, self.on_map) != (pointed, on_map) {
            self.pointed = pointed;
            self.on_map = on_map;
            cx.notify();
        }
    }

    /// What the map brings out by dimming the rest: only what the legend's
    /// pointer is on. Under a pointer crossing the map that would flash the
    /// whole picture at every border, so there only the legend answers.
    fn brought_out(&self) -> Option<u8> {
        self.pointed.filter(|_| !self.on_map)
    }

    /// What lies under `position` on the map.
    fn under(&self, position: Point<Pixels>) -> Option<u8> {
        let Some(Ok(Loaded { analysis, .. })) = &self.result else {
            return None;
        };
        let bounds = self.picture.get();
        let x = (position.x - bounds.left()) / bounds.size.width.max(px(1.));
        let y = (position.y - bounds.top()) / bounds.size.height.max(px(1.));
        if !(0. ..1.).contains(&x) || !(0. ..1.).contains(&y) {
            return None;
        }
        match analysis.layers.get(self.selected) {
            Some(layer) => {
                let (column, row) = ((x * SIDE as f32) as usize, (y * SIDE as f32) as usize);
                let near = |middle: usize| {
                    (middle.saturating_sub(STICKY)..=(middle + STICKY).min(SIDE - 1)).step_by(2)
                };
                let stays = self.on_map
                    && self.pointed.is_some()
                    && near(row).any(|row| {
                        near(column).any(|column| layer.at(column, row) == self.pointed)
                    });
                if stays {
                    self.pointed
                } else {
                    layer.at(column, row)
                }
            }
            None => analysis
                .reclaim
                .spots
                .iter()
                .position(|spot| (spot.at[0] - x).hypot(spot.at[1] - y) <= spot.radius)
                .map(|index| index as u8),
        }
    }

    /// The picture over the map for what is selected and pointed at, drawn
    /// again only when that changes.
    fn drawing(&mut self, window: &mut Window, cx: &mut App) -> Option<Arc<RenderImage>> {
        let Some(Ok(Loaded { analysis, .. })) = &self.result else {
            return None;
        };
        let colors = tokens(cx).clone();
        let layer = analysis.layers.get(self.selected);
        let wanted = Drawn {
            selected: self.selected,
            // The spots are drawn over the picture, not in it.
            pointed: self.brought_out().filter(|_| layer.is_some()),
            colors: GROUNDS.map(|ground| draw::ground_color(ground, &colors)),
        };
        if let Some((drawn, image)) = &self.drawn {
            if *drawn == wanted {
                return Some(image.clone());
            }
        }
        let image = match layer {
            Some(layer) => draw::pathing(layer, wanted.pointed, &colors),
            None => draw::reclaim(&analysis.reclaim, &colors),
        }?;
        if let Some((_, old)) = self.drawn.replace((wanted, image.clone())) {
            cx.drop_image(old, Some(window));
        }
        Some(image)
    }

    /// The map with everything on it, filling whatever it is put in.
    fn map(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let drawing = self.drawing(window, cx);
        let Some(Ok(Loaded { base, analysis })) = &self.result else {
            return div().into_any_element();
        };
        let colors = tokens(cx).clone();
        let measured = self.picture.clone();
        let brought_out = self.brought_out();
        let marks: Vec<AnyElement> = match analysis.layers.get(self.selected) {
            Some(layer) => layer
                .areas
                .iter()
                .enumerate()
                .map(|(index, area)| {
                    let quiet = brought_out.is_some_and(|at| usize::from(at) != index + 1);
                    mark_at(area.at, letter(index, &colors))
                        .when(quiet, |mark| mark.opacity(0.45))
                        .into_any_element()
                })
                .collect(),
            None => spot_marks(analysis, brought_out, &colors),
        };
        div()
            .id("map-analysis-picture")
            .relative()
            .size_full()
            .children(
                base.as_ref()
                    .map(|base| img(base.clone()).size_full().object_fit(ObjectFit::Contain)),
            )
            .children(drawing.map(|drawing| {
                img(ImageSource::Render(drawing))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill)
            }))
            .child(
                canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .inset_0()
                    .size_full(),
            )
            .children(marks)
            .children(analysis.starts.iter().map(|start| {
                mark_at(start.at, start_mark(start.slot.to_string(), &colors)).into_any_element()
            }))
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
                let under = view.under(event.position);
                view.point_at(under, true, cx);
            }))
            .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
                // The legend may have the pointer already: entering it is told
                // before leaving the map is.
                if !hovered && view.on_map {
                    view.point_at(None, false, cx);
                }
            }))
            .into_any_element()
    }

    /// A line of the legend, which brings out its part of the map while the
    /// pointer is on it, and is brought out by it.
    fn row(
        &self,
        at: u8,
        mark: impl IntoElement,
        title: String,
        facts: Vec<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = tokens(cx);
        div()
            .id(("map-analysis-row", usize::from(at)))
            .role(Role::ListItem)
            .aria_label(format!("{title}: {}", facts.join(", ")))
            .flex()
            .gap(colors.space(2))
            .px(colors.space(2))
            .py(colors.space(1))
            .rounded(colors.radius("sm"))
            .when(self.pointed == Some(at), |row| row.bg(colors.surface_hover))
            .on_hover(cx.listener(move |view, hovered: &bool, _, cx| {
                if *hovered {
                    view.point_at(Some(at), false, cx);
                } else if !view.on_map && view.pointed == Some(at) {
                    view.point_at(None, false, cx);
                }
            }))
            .child(mark)
            .child(described(title, facts, colors))
            .into_any_element()
    }

    fn pathing_legend(&self, analysis: &Analysis, layer: &Layer, cx: &mut Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        let whole = |share: f32| t_args("maps.analysis.share", &[("share", &percent(share))]);
        let mut rows: Vec<AnyElement> = Vec::new();
        for (index, area) in layer.areas.iter().enumerate() {
            let mut facts = Vec::new();
            if !area.starts.is_empty() {
                let slots: Vec<String> = area.starts.iter().map(u32::to_string).collect();
                facts.push(t_plural(
                    "maps.analysis.starts",
                    area.starts.len() as i64,
                    &[("slots", &slots.join(", "))],
                ));
            } else if layer.layer != NavLayer::Naval && !analysis.starts.is_empty() {
                facts.push(t("maps.analysis.noStart"));
            }
            let mut size = whole(area.share);
            if area.mass > 0 {
                let mass = t_count("maps.analysis.massPoints", i64::from(area.mass));
                size = format!("{mass} · {size}");
            }
            facts.push(size);
            rows.push(self.row(
                index as u8 + 1,
                letter(index, &colors),
                t_args("maps.analysis.area", &[("name", &area_name(index))]),
                facts,
                cx,
            ));
        }
        if layer.rest > 0 {
            rows.push(self.row(
                REST,
                chip(colors.muted, &colors),
                t_count("maps.analysis.smallAreas", layer.rest as i64),
                vec![whole(layer.rest_share)],
                cx,
            ));
        }
        let beyond = match layer.layer {
            NavLayer::Naval => "maps.analysis.beyond.naval",
            _ if !analysis.has_water => "maps.analysis.beyond.cliffs",
            NavLayer::Land => "maps.analysis.beyond.land",
            NavLayer::Hover => "maps.analysis.beyond.cliffs",
            NavLayer::Amphibious => "maps.analysis.beyond.amphibious",
        };
        let passable = |ground, name: &str, share: f32| {
            div()
                .id(ElementId::Name(name.to_owned().into()))
                .role(Role::ListItem)
                .flex()
                .gap(colors.space(2))
                .px(colors.space(2))
                .py(colors.space(1))
                .child(swatch(ground, &colors))
                .child(described(t(name), vec![whole(share)], &colors))
                .into_any_element()
        };
        let mut grounds = vec![passable(
            Ground::Open,
            "maps.analysis.ground.open",
            layer.open_share,
        )];
        if layer.steep_share > 0. {
            grounds.push(passable(
                Ground::Steep,
                "maps.analysis.ground.steep",
                layer.steep_share,
            ));
        }
        let blocked = (1. - layer.open_share - layer.steep_share).max(0.);
        grounds.push(self.row(
            0,
            swatch(Ground::Blocked, &colors),
            t("maps.analysis.ground.blocked"),
            vec![format!("{} · {}", t(beyond), whole(blocked))],
            cx,
        ));
        legend(&colors)
            .child(headline(
                verdict(layer.verdict(), analysis.starts.len()),
                &colors,
            ))
            .child(list("map-analysis-ground", grounds))
            .children((!rows.is_empty()).then(|| list("map-analysis-legend", rows)))
            .children((!analysis.starts.is_empty()).then(|| start_key(&colors)))
            .child(note(
                t(if analysis.has_water {
                    "maps.analysis.pathingNote"
                } else {
                    "maps.analysis.pathingNoteDry"
                }),
                &colors,
            ))
    }

    fn reclaim_legend(&self, analysis: &Analysis, cx: &mut Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        let reclaim = &analysis.reclaim;
        let whole = |amount: f64| number(amount.round() as i64);
        let total = |label: &str, amount: f64| {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(t(label)),
                )
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(whole(amount)),
                )
        };
        let rows: Vec<AnyElement> = reclaim
            .spots
            .iter()
            .enumerate()
            .map(|(index, spot)| {
                self.row(
                    index as u8,
                    chip(colors.color("on-picture"), &colors).rounded_full(),
                    t_args("maps.analysis.spotMass", &[("mass", &whole(spot.mass))]),
                    vec![t_args(
                        "maps.analysis.spotShare",
                        &[("share", &percent(spot.share))],
                    )],
                    cx,
                )
            })
            .collect();
        let unknown = reclaim.props.saturating_sub(reclaim.valued);
        let mut source = t_args(
            if unknown == 0 {
                "maps.analysis.props"
            } else {
                "maps.analysis.propsUnknown"
            },
            &[
                ("count", &number(reclaim.props as i64)),
                ("unknown", &number(unknown as i64)),
            ],
        );
        if reclaim.wrecks {
            source = format!("{source} {}", t("maps.analysis.wrecks"));
        }
        legend(&colors)
            .child(
                div()
                    .flex()
                    .gap(colors.space(4))
                    .px(colors.space(2))
                    .child(total("units.cost.mass", reclaim.mass))
                    .child(total("units.cost.energy", reclaim.energy)),
            )
            .map(|legend| {
                if rows.is_empty() {
                    return legend.child(headline(t("maps.analysis.noMass"), &colors));
                }
                legend
                    .child(scale(&colors))
                    .child(headline(t("maps.analysis.spots"), &colors))
                    .child(list("map-analysis-legend", rows))
            })
            .children((!analysis.starts.is_empty()).then(|| start_key(&colors)))
            .child(note(source, &colors))
    }
}

/// An element centred on a place of the map, as large at every zoom.
fn mark_at(at: [f32; 2], mark: impl IntoElement) -> Div {
    div()
        .absolute()
        .left(relative(at[0]))
        .top(relative(at[1]))
        .size_0()
        .flex()
        .items_center()
        .justify_center()
        .child(mark)
}

/// The square an area's letter stands in, on the map and in the legend.
fn chip(edge: Hsla, colors: &Tokens) -> Div {
    div()
        .flex_none()
        .size(px(MARK))
        .flex()
        .items_center()
        .justify_center()
        .rounded(colors.radius("sm"))
        .border_2()
        .border_color(edge)
        .bg(colors.color("map-border"))
        .text_color(colors.color("on-picture"))
        .text_size(px(12.))
        .line_height(px(14.))
        .font_weight(FontWeight::BOLD)
}

fn letter(index: usize, colors: &Tokens) -> Div {
    chip(colors.color("on-picture"), colors).child(area_name(index))
}

/// A kind of ground's colour in the legend.
fn swatch(ground: Ground, colors: &Tokens) -> Div {
    div()
        .flex_none()
        .size(px(MARK))
        .rounded(colors.radius("sm"))
        .bg(draw::ground_color(ground, colors))
}

/// A start position: round and light, where the areas are square and dark.
fn start_mark(label: String, colors: &Tokens) -> Div {
    div()
        .flex_none()
        .min_w(px(MARK))
        .h(px(MARK))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_2()
        .border_color(colors.color("map-border"))
        .bg(colors.color("on-picture"))
        .text_color(colors.color("map-border"))
        .text_size(px(11.))
        .line_height(px(14.))
        .font_weight(FontWeight::BOLD)
        .child(label)
}

/// A ring around each place worth the trip, with its mass on the rim.
fn spot_marks(analysis: &Analysis, pointed: Option<u8>, colors: &Tokens) -> Vec<AnyElement> {
    let light = colors.color("on-picture");
    let mut marks = Vec::new();
    for (index, spot) in analysis.reclaim.spots.iter().enumerate() {
        let quiet = pointed.is_some_and(|at| usize::from(at) != index);
        let [x, y] = spot.at;
        // Above the ring, unless a start stands there or the map ends.
        let free = |at: f32| {
            (0.03..0.97).contains(&at)
                && analysis
                    .starts
                    .iter()
                    .all(|start| (start.at[0] - x).abs() > 0.06 || (start.at[1] - at).abs() > 0.04)
        };
        let rim = if !free(y - spot.radius) && free(y + spot.radius) {
            y + spot.radius
        } else {
            y - spot.radius
        };
        marks.push(
            div()
                .absolute()
                .left(relative(x - spot.radius))
                .top(relative(y - spot.radius))
                .size(relative(2. * spot.radius))
                .rounded_full()
                .border_2()
                .border_color(light)
                .when(quiet, |ring| ring.opacity(0.45))
                .into_any_element(),
        );
        marks.push(
            mark_at(
                [x, rim],
                div()
                    .flex_none()
                    .px(px(6.))
                    .rounded_full()
                    .bg(colors.color("map-border"))
                    .text_color(light)
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(number(spot.mass.round() as i64)),
            )
            .when(quiet, |mark| mark.opacity(0.45))
            .into_any_element(),
        );
    }
    marks
}

fn legend(colors: &Tokens) -> Div {
    div().flex().flex_col().gap(colors.space(3)).w_full()
}

fn headline(text: String, colors: &Tokens) -> Div {
    div()
        .px(colors.space(2))
        .text_size(px(14.))
        .line_height(px(19.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

fn note(text: String, colors: &Tokens) -> Div {
    div()
        .px(colors.space(2))
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(colors.muted)
        .child(text)
}

fn list(id: &'static str, rows: Vec<AnyElement>) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::List)
        .flex()
        .flex_col()
        .children(rows)
}

fn described(title: String, facts: Vec<String>, colors: &Tokens) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(div().text_size(px(13.)).line_height(px(MARK)).child(title))
        .children(facts.into_iter().map(|fact| {
            div()
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(colors.muted)
                .child(fact)
        }))
}

fn start_key(colors: &Tokens) -> Div {
    div()
        .flex()
        .gap(colors.space(2))
        .px(colors.space(2))
        .child(start_mark("1".into(), colors))
        .child(described(t("maps.analysis.startKey"), Vec::new(), colors))
}

/// The shades of the reclaim from little mass to much.
fn scale(colors: &Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .gap(colors.space(2))
        .px(colors.space(2))
        .text_size(px(12.))
        .text_color(colors.muted)
        .child(t("maps.analysis.lessMass"))
        .child(
            div()
                .flex_1()
                .flex()
                .gap(px(2.))
                .children(draw::reclaim_colors(colors).map(|shade| {
                    div()
                        .flex_1()
                        .h(px(12.))
                        .rounded(colors.radius("sm"))
                        .bg(shade)
                })),
        )
        .child(t("maps.analysis.moreMass"))
}

/// A share as whole percent, without calling a little of something none.
fn percent(share: f32) -> String {
    let percent = (share * 100.).round();
    if percent < 1. && share > 0. {
        "<1".into()
    } else {
        format!("{percent:.0}")
    }
}

fn verdict(verdict: Verdict, starts: usize) -> String {
    match verdict {
        Verdict::Connected => t_count("maps.analysis.verdict.connected", starts as i64),
        Verdict::Split(areas) => t_count("maps.analysis.verdict.split", areas as i64),
        Verdict::Stranded(starts) => t_count("maps.analysis.verdict.stranded", starts as i64),
        Verdict::Areas(areas) => t_count("maps.analysis.verdict.areas", areas as i64),
        Verdict::Nowhere => t("maps.analysis.verdict.nowhere"),
    }
}

/// A layer's name, and the units that move that way.
fn layer_texts(layer: NavLayer) -> (&'static str, &'static str) {
    match layer {
        NavLayer::Land => ("maps.analysis.land", "maps.analysis.units.land"),
        NavLayer::Hover => ("maps.analysis.hover", "maps.analysis.units.hover"),
        NavLayer::Amphibious => ("maps.analysis.amphibious", "maps.analysis.units.amphibious"),
        NavLayer::Naval => ("maps.analysis.naval", "maps.analysis.units.naval"),
    }
}

impl Render for AnalysisView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let shape = Shape::of(window);
        // `.map-preview-dialog-header`: the map's name over the kicker.
        let header = map_zoom::preview_header(
            self.title.clone(),
            None,
            Some(t("maps.analysis.kicker").into_any_element()),
            cx,
        );
        let body = div()
            .id("map-analysis")
            .flex()
            .flex_col()
            .w(px(shape.width()))
            .max_w_full()
            .gap(colors.space(2))
            .child(header);
        let (views, picked) = match &self.result {
            None => {
                return body.child(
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
            Some(Err(reason)) => return body.child(vault::notice(reason.clone(), true, None, cx)),
            Some(Ok(Loaded { analysis, .. })) => {
                let views: Vec<(&str, &str)> = analysis
                    .layers
                    .iter()
                    .map(|layer| layer_texts(layer.layer))
                    .chain([("maps.analysis.reclaim", "maps.analysis.units.reclaim")])
                    .collect();
                let picked = views[self.selected.min(views.len() - 1)];
                (views, picked)
            }
        };

        let view = cx.entity().downgrade();
        let choice = div()
            .flex()
            .child(crate::views::settings::segmented_control(
                "map-analysis-layers",
                t("maps.analysis.viewsAria"),
                views
                    .into_iter()
                    .enumerate()
                    .map(|(index, (label, _))| (index, t(label)))
                    .collect(),
                self.selected,
                move |index, _, cx| {
                    let _ = view.update(cx, |view, cx| {
                        view.selected = index;
                        view.pointed = None;
                        cx.notify();
                    });
                },
                &colors,
            ));
        // One zoom for every view: the same corner compared between them.
        self.zoom.update(cx, |zoom, _| zoom.show(&self.title));
        let map = self.map(window, cx);
        let art = map_zoom::zoomable(
            &self.zoom,
            map,
            map_zoom::CopySource::Nothing,
            px(shape.side),
            cx,
        );
        let Some(Ok(Loaded { analysis, .. })) = &self.result else {
            return body;
        };
        let legend = match analysis.layers.get(self.selected) {
            Some(layer) => self.pathing_legend(analysis, layer, cx),
            None => self.reclaim_legend(analysis, cx),
        };
        let body = body.child(choice).child(
            div()
                .pb(colors.space(1))
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(t(picked.1)),
        );
        if shape.beside {
            body.child(
                div()
                    .flex()
                    .items_start()
                    .gap(colors.space(4))
                    .child(div().flex_none().w(px(shape.side)).child(art))
                    .child(
                        div()
                            .flex_none()
                            .w(px(LEGEND_WIDTH))
                            .max_h(px(shape.side + CONTROLS_HEIGHT))
                            .overflow_y_scrollbar()
                            .child(legend),
                    ),
            )
        } else {
            body.child(
                div()
                    .max_h(window.viewport_size().height * 0.88 - px(150.))
                    .overflow_y_scrollbar()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(colors.space(3))
                            .child(art)
                            .child(legend),
                    ),
            )
        }
    }
}
