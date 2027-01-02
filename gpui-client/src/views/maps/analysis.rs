//! An installed map's pathing and reclaim over its preview: where each kind
//! of unit can go, and where the reclaim is worth the trip. The map stays visible under it, and what every
//! mark on it means stands beside it ([`model`] works it out, [`draw`] draws
//! it).

mod draw;
mod model;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use faf_domain::protocol::map_reclaim::{PropValue, ReclaimKind};
use faf_domain::protocol::navigation::{Ground, NavLayer};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::WindowExt;
use gpui_kit::prelude::*;

use crate::checkbox::Checkbox;
use crate::theme::Tokens;
use crate::views::leaderboard::format::number;
use crate::views::map_zoom;
use crate::views::play::maps::png_data_bytes;

use super::*;
use model::{Analysis, Corners, Layer, KINDS, SIDE};

/// The legend's width beside the map, and the window width from which it
/// stands there rather than under it.
const LEGEND_WIDTH: f32 = 272.;
const SIDE_BY_SIDE: f32 = 800.;
/// What the dialog adds around its content (`map_zoom::preview_frame`).
const FRAME_WIDTH: f32 = 50.;
/// The zoom controls under the picture, which the legend ends level with.
const CONTROLS_HEIGHT: f32 = 44.;
const GROUNDS: [Ground; 3] = [Ground::Open, Ground::Steep, Ground::Blocked];
/// A start, and the marks in the legend.
const MARK: f32 = 20.;
/// A column of mass or energy in the legend: room for seven digits.
const COLUMN: f32 = 60.;
/// A box smaller than this many pixels a side was a click.
const LEAST_BOX: f32 = 4.;
/// How long the pointer rests on the map before the legend says what is there.
/// Ground is full of specks a few pixels wide, and a legend that followed every
/// one the pointer crosses would flicker.
const REST_TIME: Duration = Duration::from_millis(150);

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
                resting: None,
                boxed: None,
                boxing: false,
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
    /// What the pointer is on, on the map or in the legend.
    pointed: Option<Ground>,
    /// Whether the pointer is there on the map, rather than in the legend.
    on_map: bool,
    /// Waits for the pointer to rest on the map.
    resting: Option<Task<()>>,
    /// The box drawn on the reclaim view, from where the pointer went down.
    boxed: Option<Corners>,
    /// Whether it is still being drawn.
    boxing: bool,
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
    pointed: Option<Ground>,
    /// The kinds of reclaim shown.
    kinds: [bool; KINDS.len()],
    /// The theme's, which can change under an open dialog.
    colors: [Hsla; 3],
}

impl AnalysisView {
    /// Has the legend answer once the pointer stays where it is.
    fn rest_at(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.resting = Some(cx.spawn(async move |view: WeakEntity<Self>, cx| {
            cx.background_executor().timer(REST_TIME).await;
            let _ = view.update(cx, |view, cx| {
                let under = view.under(position);
                view.point_at(under, true, cx);
            });
        }));
    }

    fn point_at(&mut self, pointed: Option<Ground>, on_map: bool, cx: &mut Context<Self>) {
        if (self.pointed, self.on_map) != (pointed, on_map) {
            self.pointed = pointed;
            self.on_map = on_map;
            cx.notify();
        }
    }

    /// What the map brings out by dimming the rest: only what the legend's
    /// pointer is on. Under a pointer crossing the map that would flash the
    /// whole picture at every border, so there only the legend answers.
    fn brought_out(&self) -> Option<Ground> {
        self.pointed.filter(|_| !self.on_map)
    }

    /// Where `position` is on the map, in shares of it, beyond its edges too.
    fn share_at(&self, position: Point<Pixels>) -> [f32; 2] {
        let bounds = self.picture.get();
        [
            (position.x - bounds.left()) / bounds.size.width.max(px(1.)),
            (position.y - bounds.top()) / bounds.size.height.max(px(1.)),
        ]
    }

    /// The ground under `position` on the map.
    fn under(&self, position: Point<Pixels>) -> Option<Ground> {
        let Some(Ok(Loaded { analysis, .. })) = &self.result else {
            return None;
        };
        let [x, y] = self.share_at(position);
        if !(0. ..1.).contains(&x) || !(0. ..1.).contains(&y) {
            return None;
        }
        let (column, row) = ((x * SIDE as f32) as usize, (y * SIDE as f32) as usize);
        analysis.layers.get(self.selected)?.at(column, row)
    }

    fn start_box(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let at = self.share_at(position);
        self.boxed = Some([at, at]);
        self.boxing = true;
        cx.notify();
    }

    fn drag_box(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let to = self.share_at(position).map(|share| share.clamp(0., 1.));
        if let Some(boxed) = self.boxed.as_mut().filter(|_| self.boxing) {
            boxed[1] = to;
            cx.notify();
        }
    }

    /// Keep the box, unless it was only a click: that takes the old one away.
    fn end_box(&mut self, cx: &mut Context<Self>) {
        let size = self.picture.get().size;
        let large = |[from, to]: &Corners| {
            (to[0] - from[0]).abs() * size.width >= px(LEAST_BOX)
                && (to[1] - from[1]).abs() * size.height >= px(LEAST_BOX)
        };
        self.boxed = self.boxed.filter(large);
        self.boxing = false;
        cx.notify();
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
            pointed: self.brought_out().filter(|_| layer.is_some()),
            kinds: analysis.reclaim.shown(),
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
        let reclaim_shown = self.selected >= analysis.layers.len();
        let boxed = self
            .boxed
            .filter(|_| reclaim_shown)
            .map(|boxed| box_mark(boxed, analysis.reclaim.within(boxed), &colors));
        let boxing = self.boxing.then(|| cx.entity().downgrade());
        div()
            .id("map-analysis-picture")
            .relative()
            .size_full()
            .children(
                // Grey under the reclaim, whose colours are then the only ones.
                base.as_ref().map(|base| {
                    img(base.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain)
                        .grayscale(reclaim_shown)
                }),
            )
            .children(drawing.map(|drawing| {
                img(ImageSource::Render(drawing))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill)
            }))
            .child(
                canvas(
                    move |bounds, _, _| measured.set(bounds),
                    move |_, _, window, _| {
                        if let Some(view) = boxing {
                            follow_box(view, window);
                        }
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .children(boxed)
            .children(analysis.starts.iter().map(|start| {
                mark_at(
                    start.at,
                    start_mark(start.slot.to_string(), window, &colors),
                )
                .into_any_element()
            }))
            .when(reclaim_shown, |picture| {
                picture.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|view, event: &MouseDownEvent, _, cx| {
                        // The second click of a double click zooms.
                        if event.click_count == 1 {
                            view.start_box(event.position, cx);
                        }
                    }),
                )
            })
            .when(!reclaim_shown, |picture| {
                picture.on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
                    view.rest_at(event.position, cx);
                }))
            })
            .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
                if *hovered {
                    return;
                }
                view.resting = None;
                // The legend may have the pointer already: entering it is told
                // before leaving the map is.
                if view.on_map {
                    view.point_at(None, false, cx);
                }
            }))
            .into_any_element()
    }

    /// A line of the legend, which brings out its part of the map while the
    /// pointer is on it, and is brought out by it.
    fn row(
        &self,
        at: Ground,
        mark: impl IntoElement,
        title: String,
        facts: Vec<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = tokens(cx);
        div()
            .id(ElementId::Name(format!("map-analysis-{at:?}").into()))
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

    fn pathing_legend(
        &self,
        analysis: &Analysis,
        layer: &Layer,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = tokens(cx).clone();
        let whole = |share: f32| t_args("maps.analysis.share", &[("share", &percent(share))]);
        let beyond = match layer.layer {
            NavLayer::Naval => "maps.analysis.beyond.naval",
            _ if !analysis.has_water => "maps.analysis.beyond.cliffs",
            NavLayer::Land => "maps.analysis.beyond.land",
            NavLayer::Hover => "maps.analysis.beyond.cliffs",
            NavLayer::Amphibious => "maps.analysis.beyond.amphibious",
        };
        let blocked = (1. - layer.open_share - layer.steep_share).max(0.);
        let mut grounds = vec![(
            Ground::Open,
            "maps.analysis.ground.open",
            whole(layer.open_share),
        )];
        if layer.steep_share > 0. {
            grounds.push((
                Ground::Steep,
                "maps.analysis.ground.steep",
                whole(layer.steep_share),
            ));
        }
        grounds.push((
            Ground::Blocked,
            "maps.analysis.ground.blocked",
            format!("{} · {}", t(beyond), whole(blocked)),
        ));
        let grounds = grounds
            .into_iter()
            .map(|(ground, name, fact)| {
                let mark = swatch(ground, &colors);
                self.row(ground, mark, t(name), vec![fact], cx)
            })
            .collect();
        legend(&colors)
            .child(list("map-analysis-legend", grounds))
            .children((!analysis.starts.is_empty()).then(|| start_key(window, &colors)))
    }

    fn reclaim_legend(&self, analysis: &Analysis, window: &Window, cx: &mut Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        let reclaim = &analysis.reclaim;
        let filters: Vec<AnyElement> = KINDS
            .into_iter()
            .zip(reclaim.shown())
            .enumerate()
            .map(|(index, (kind, shown))| (index, kind, shown, reclaim.of_kind(kind)))
            // The rest is only worth a line where there is any.
            .filter(|(_, kind, _, value)| {
                *kind != ReclaimKind::Other || *value != PropValue::default()
            })
            .map(|(index, kind, shown, value)| {
                let name = t(kind_text(kind));
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(colors.space(2))
                    .child(
                        Checkbox::new(("map-analysis-kind", index))
                            .accessibility_label(name.clone())
                            .child(div().text_size(px(13.)).line_height(px(MARK)).child(name))
                            .checked(shown)
                            .on_click(cx.listener(move |view, on: &bool, _, cx| {
                                if let Some(Ok(loaded)) = &mut view.result {
                                    loaded.analysis.reclaim.show(index, *on);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(columns(whole(value.mass), whole(value.energy), &colors))
                    .into_any_element()
            })
            .collect();
        legend(&colors)
            .child(totals(
                t("maps.analysis.wholeMap"),
                reclaim.whole(),
                &colors,
            ))
            .children(
                self.boxed
                    .map(|boxed| totals(t("maps.analysis.inBox"), reclaim.within(boxed), &colors)),
            )
            .child(
                div()
                    .id("map-analysis-kinds")
                    .role(Role::Group)
                    .aria_label(t("maps.analysis.kinds"))
                    .flex()
                    .flex_col()
                    .gap(colors.space(1))
                    .px(colors.space(2))
                    .child(div().flex().justify_end().child(columns(
                        t("units.cost.mass"),
                        t("units.cost.energy"),
                        &colors,
                    )))
                    .children(filters),
            )
            .child(scale(&colors))
            .children((!analysis.starts.is_empty()).then(|| start_key(window, &colors)))
    }
}

/// While a box is drawn it follows the pointer wherever that goes, over the
/// map's edge too.
fn follow_box(view: WeakEntity<AnalysisView>, window: &mut Window) {
    let dragged = view.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture {
            let _ = dragged.update(cx, |view, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    view.drag_box(event.position, cx);
                } else {
                    view.end_box(cx);
                }
            });
        }
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
            let _ = view.update(cx, |view, cx| {
                view.drag_box(event.position, cx);
                view.end_box(cx);
            });
        }
    });
}

/// The box on the map, and what is in it on its lower edge, or on its upper
/// one where the map ends below.
fn box_mark([from, to]: Corners, value: PropValue, colors: &Tokens) -> Div {
    let (left, right) = (from[0].min(to[0]), from[0].max(to[0]));
    let (top, bottom) = (from[1].min(to[1]), from[1].max(to[1]));
    let light = colors.color("on-picture");
    let label = div()
        .flex_none()
        .px(px(8.))
        .rounded(colors.radius("sm"))
        .bg(colors.color("map-border"))
        .text_color(light)
        .text_size(px(12.))
        .line_height(px(20.))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(t_args(
            "maps.analysis.boxMass",
            &[("mass", &whole(value.mass))],
        ))
        .child(div().w(px(1.)).h(px(12.)).bg(light.opacity(0.5)))
        .child(t_args(
            "maps.analysis.boxEnergy",
            &[("energy", &whole(value.energy))],
        ));
    let line = div()
        .absolute()
        .left(px(-2.))
        .right(px(-2.))
        .h(px(20.))
        .flex()
        .justify_center()
        .child(label);
    div()
        .absolute()
        .left(relative(left))
        .top(relative(top))
        .w(relative(right - left))
        .h(relative(bottom - top))
        .border_2()
        .border_color(light)
        .bg(light.opacity(0.12))
        .child(if bottom < 0.94 {
            line.bottom(px(-26.))
        } else if top > 0.06 {
            line.top(px(-26.))
        } else {
            line.bottom(px(4.))
        })
}

fn whole(amount: f32) -> String {
    number(amount.round() as i64)
}

/// Mass and energy in two columns with a line between them, which stand under
/// each other from row to row whatever the numbers.
fn columns(mass: String, energy: String, colors: &Tokens) -> Div {
    let column = |text: String| {
        div()
            .w(px(COLUMN))
            .flex()
            .justify_end()
            .whitespace_nowrap()
            .child(text)
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(12.))
        .text_color(colors.muted)
        .child(column(mass))
        .child(div().w(px(1.)).h(px(MARK)).bg(colors.border))
        .child(column(energy))
}

fn kind_text(kind: ReclaimKind) -> &'static str {
    match kind {
        ReclaimKind::Wreck => "maps.analysis.kind.wrecks",
        ReclaimKind::Tree => "maps.analysis.kind.trees",
        ReclaimKind::Rock => "maps.analysis.kind.rocks",
        ReclaimKind::Other => "maps.analysis.kind.other",
    }
}

/// The mass and energy of the map or of the box, under its name.
fn totals(title: String, value: PropValue, colors: &Tokens) -> Div {
    let total = |label: &str, amount: f32| {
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
    div()
        .flex()
        .flex_col()
        .gap(colors.space(1))
        .child(headline(title, colors))
        .child(
            div()
                .flex()
                .gap(colors.space(4))
                .px(colors.space(2))
                .child(total("units.cost.mass", value.mass))
                .child(total("units.cost.energy", value.energy)),
        )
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

/// A number whose digits, not their line, are centred in a round mark: fonts
/// leave more room above digits than below, which shows in one this small.
fn digits(label: String, size: f32, window: &Window, colors: &Tokens) -> Div {
    let text = window.text_system();
    let font = text.resolve_font(&Font {
        weight: FontWeight::BOLD,
        ..font(colors.font_family.clone())
    });
    let (ascent, descent) = (
        f32::from(text.ascent(font, px(size))),
        f32::from(text.descent(font, px(size))).abs(),
    );
    let low = (ascent - descent - f32::from(text.cap_height(font, px(size)))) / 2.;
    div()
        .relative()
        .top(px(-low))
        .text_size(px(size))
        .line_height(px(size + 3.))
        .font_weight(FontWeight::BOLD)
        .child(label)
}

/// A kind of ground's colour in the legend.
fn swatch(ground: Ground, colors: &Tokens) -> Div {
    div()
        .flex_none()
        .size(px(MARK))
        .rounded(colors.radius("sm"))
        .bg(draw::ground_color(ground, colors))
}

/// A start position.
fn start_mark(label: String, window: &Window, colors: &Tokens) -> Div {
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
        .child(digits(label, 11., window, colors))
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

fn start_key(window: &Window, colors: &Tokens) -> Div {
    div()
        .flex()
        .gap(colors.space(2))
        .px(colors.space(2))
        .child(start_mark("1".into(), window, colors))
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
                .children(draw::reclaim_colors().map(|shade| {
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

fn layer_text(layer: NavLayer) -> &'static str {
    match layer {
        NavLayer::Land => "maps.analysis.land",
        NavLayer::Hover => "maps.analysis.hover",
        NavLayer::Amphibious => "maps.analysis.amphibious",
        NavLayer::Naval => "maps.analysis.naval",
    }
}

impl Render for AnalysisView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let shape = Shape::of(window);
        // `.map-preview-dialog-header`: the map's name.
        let header = map_zoom::preview_header(self.title.clone(), None, None, cx);
        let body = div()
            .id("map-analysis")
            .flex()
            .flex_col()
            .w(px(shape.width()))
            .max_w_full()
            .gap(colors.space(2))
            .child(header);
        let views = match &self.result {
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
                let layers = analysis.layers.iter().map(|layer| layer_text(layer.layer));
                layers.chain(["maps.analysis.reclaim"]).collect::<Vec<_>>()
            }
        };

        let view = cx.entity().downgrade();
        let choice = div()
            .flex()
            .child(crate::views::settings::segmented_control(
                "map-analysis-layers",
                t("maps.analysis.viewsAria"),
                views
                    .iter()
                    .enumerate()
                    .map(|(index, label)| (index, t(label)))
                    .collect(),
                self.selected,
                move |index, _, cx| {
                    let _ = view.update(cx, |view, cx| {
                        view.selected = index;
                        view.pointed = None;
                        view.resting = None;
                        cx.notify();
                    });
                },
                &colors,
            ));
        // One zoom for every view: the same corner compared between them.
        // Dragging draws a box on the reclaim view.
        let boxes = self.selected + 1 == views.len();
        self.zoom.update(cx, |zoom, _| {
            zoom.show(&self.title);
            zoom.draw_on(boxes);
        });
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
            Some(layer) => self.pathing_legend(analysis, layer, window, cx),
            None => self.reclaim_legend(analysis, window, cx),
        };
        let body = body.child(choice.pb(colors.space(1)));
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
