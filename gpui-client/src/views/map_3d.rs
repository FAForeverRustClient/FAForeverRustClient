//! The 3D view's dialog (`Map3dDialog.tsx`), the ways to move in it
//! (`controls.ts`) and the button that opens it (`View3dButton.tsx`).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::sync::Arc;

use crate::checkbox::Checkbox;
use crate::controls::Button;
use faf_domain::state::training::official_map_name;
use faf_domain::state::{MapListStatus, MapsCommand};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::dialog::DialogEntrance;
use gpui_kit::component::WindowExt;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::Core;
use crate::i18n::{t, t_args};
use crate::map3d::{start, Command, Event, Failure, Picture, Shown, EVERYTHING};
use crate::theme::{icon, tokens};

mod wrap;

const WHEEL_STEP: f32 = 1.0015;
/// What a line of the wheel counts as, in pixels.
const LINE_PIXELS: f32 = 33.;
const KEY_ZOOM: f32 = 1.2;
const KEY_MOVE: f32 = 0.06;
const KEY_TURN: f32 = 0.05;

type Layer = (&'static str, fn(&mut Shown) -> &mut bool);

const LAYERS: [Layer; 8] = [
    ("maps.view3d.water", |shown| &mut shown.water),
    ("maps.view3d.decals", |shown| &mut shown.decals),
    ("maps.view3d.props", |shown| &mut shown.props),
    ("maps.view3d.shadows", |shown| &mut shown.shadows),
    ("maps.view3d.fog", |shown| &mut shown.fog),
    ("maps.view3d.sky", |shown| &mut shown.sky),
    ("maps.view3d.glow", |shown| &mut shown.glow),
    ("maps.view3d.border", |shown| &mut shown.border),
];

/// The folder the map is in, or `None` while it is not installed. A game can
/// name a map without its version.
fn installed_folder(name: &str, installed: &[&str]) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    let key = name.to_lowercase();
    let versions = format!("{key}.");
    let find = |fits: &dyn Fn(&str) -> bool| {
        installed
            .iter()
            .find(|folder| fits(&folder.to_lowercase()))
            .map(|folder| (*folder).to_owned())
    };
    find(&|folder| folder == key)
        .or_else(|| find(&|folder| folder.starts_with(&versions)))
        .or_else(|| official_map_name(name).map(|_| name.to_owned()))
}

/// The way into the 3D view from an enlarged map picture, for a map that is
/// on this computer.
pub(in crate::views) fn view_button(
    id: impl Into<ElementId>,
    core: &Entity<Core>,
    folder: &str,
    title: &str,
    cx: &App,
) -> Option<Button> {
    let (found, unread) = core.read(cx).read(|state| {
        let installed: Vec<&str> = state
            .maps
            .installed
            .iter()
            .map(|map| map.folder_name.as_str())
            .collect();
        (
            installed_folder(folder, &installed),
            state.maps.installed_status == MapListStatus::Idle,
        )
    });
    if unread {
        core.read(cx).dispatch(MapsCommand::LoadInstalled);
    }
    let folder = found?;
    let core = core.clone();
    let title = title.to_owned();
    Some(
        crate::controls::button(id)
            .ghost()
            .icon(icon("box").size(px(15.)))
            .label(crate::i18n::label("maps.view3d.open"))
            .accessibility_label(t_args("maps.view3d.openNamed", &[("name", &title)]))
            .on_click(move |_, window, cx| {
                open(&core, folder.clone(), title.clone(), window, cx);
            }),
    )
}

/// `min(94vw, 1900px)` by `94vh`.
fn panel_size(window: &Window) -> Size<f32> {
    let size = window.viewport_size();
    size_of(f32::from(size.width), f32::from(size.height))
}

fn size_of(width: f32, height: f32) -> Size<f32> {
    size((width * 0.94).min(1900.), height * 0.94)
}

pub(in crate::views) fn open(
    core: &Entity<Core>,
    folder: String,
    title: String,
    window: &mut Window,
    cx: &mut App,
) {
    let game_path = core.read(cx).read(|state| state.settings.game_path.clone());
    show(folder, game_path, title, window, cx);
}

fn show(
    folder: String,
    game_path: String,
    title: String,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Map3dView> {
    let view = cx.new(|cx| Map3dView::new(folder, game_path, title, cx));
    let opened = view.clone();
    let focus = view.read(cx).focus.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        let colors = tokens(cx);
        let panel = panel_size(window);
        dialog
            .centered()
            .entrance(DialogEntrance::None)
            .width(px(panel.width))
            .px(px(24.))
            .py(px(20.))
            .bg(colors.surface)
            .border_color(colors.border)
            .rounded(colors.radius("xl"))
            .child(view.clone())
    });
    // The keys belong to the picture from the start.
    window.defer(cx, move |window, cx| window.focus(&focus, cx));
    opened
}

enum Status {
    Loading,
    Details,
    Ready,
    Failed(Failure),
}

struct Map3dView {
    title: String,
    status: Status,
    substitute: bool,
    shown: Shown,
    picture: Option<Arc<RenderImage>>,
    /// Pictures that were replaced, to be given back with the next frame.
    outdated: Vec<Arc<RenderImage>>,
    #[cfg(test)]
    received: usize,
    commands: Sender<Command>,
    stage: Rc<Cell<Bounds<Pixels>>>,
    asked_size: [u32; 2],
    focus: FocusHandle,
    held: bool,
    over: bool,
    /// The space bar is down: the mouse turns the view, with or without a
    /// button.
    tilting: bool,
    pointer: Option<Point<Pixels>>,
    /// The cursor was just brought back in on the other side of the picture.
    jump: Option<wrap::Jump>,
    _events: Task<()>,
}

impl Map3dView {
    fn new(folder: String, game_path: String, title: String, cx: &mut Context<Self>) -> Self {
        let (commands, mut events) = start(folder, game_path);
        let _events = cx.spawn(async move |view: WeakEntity<Self>, cx| {
            while let Some(event) = events.recv().await {
                if view
                    .update(cx, |view, cx| {
                        view.receive(event);
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
        });
        cx.on_release(|view: &mut Self, cx| {
            for image in view.outdated.drain(..).chain(view.picture.take()) {
                cx.drop_image(image, None);
            }
        })
        .detach();
        Self {
            title,
            status: Status::Loading,
            substitute: false,
            shown: EVERYTHING,
            picture: None,
            outdated: Vec::new(),
            #[cfg(test)]
            received: 0,
            commands,
            stage: Rc::new(Cell::new(Bounds::default())),
            asked_size: [0; 2],
            focus: cx.focus_handle(),
            held: false,
            over: false,
            tilting: false,
            pointer: None,
            jump: None,
            _events,
        }
    }

    /// A drawing thread that has stopped has said why already.
    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    fn receive(&mut self, event: Event) {
        match event {
            Event::Details { substitute } => {
                self.substitute = substitute;
                self.status = Status::Details;
            }
            Event::Ready => self.status = Status::Ready,
            Event::Failed(failure) => self.status = Status::Failed(failure),
            Event::Picture(Picture { size, pixels }) => {
                let Some(buffer) = image::RgbaImage::from_raw(size[0], size[1], pixels) else {
                    return;
                };
                let next = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
                self.outdated.extend(self.picture.replace(next));
                #[cfg(test)]
                {
                    self.received += 1;
                }
            }
        }
    }

    /// Every move of the mouse in the window, and past it while a button is
    /// held: a drag does not end where the picture does.
    fn turn_or_move(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        let position = event.position;
        if self.jump.is_some_and(|jump| jump.precedes(position)) {
            return;
        }
        self.jump = None;
        // Let go where this window did not hear of it, such as over another
        // program that took the focus.
        if self.held && event.pressed_button.is_none() {
            self.held = false;
            cx.notify();
        }
        let last = self.pointer.replace(position);
        let stage = self.stage.get();
        let width = f32::from(stage.size.width);
        let Some(last) = last.filter(|_| width > 0.) else {
            return;
        };
        let (dx, dy) = (
            f32::from(position.x - last.x) / width,
            f32::from(position.y - last.y) / width,
        );
        if self.tilting {
            self.send(Command::Turn(dx, dy));
        } else if self.held {
            self.send(Command::Shove(dx, dy));
        }
        // Without a button, only a cursor that was over the picture is kept
        // there: the space bar also works while it is elsewhere.
        if window.is_window_active() && (self.held || (self.tilting && stage.contains(&last))) {
            self.jump = wrap::carry_on(position, stage, window.scale_factor());
            if let Some(jump) = self.jump {
                self.pointer = Some(jump.to);
            }
        }
    }

    fn zoom_at(&self, pixels: f32, position: Point<Pixels>) {
        let stage = self.stage.get();
        if stage.size.width <= px(0.) || stage.size.height <= px(0.) {
            return;
        }
        let at = [
            (position.x - stage.origin.x) / stage.size.width,
            (position.y - stage.origin.y) / stage.size.height,
        ];
        self.send(Command::ZoomAt(WHEEL_STEP.powf(pixels), at));
    }

    /// Whether the key does something here.
    fn press(&self, event: &KeyDownEvent) -> bool {
        let keys = event.keystroke.modifiers;
        if keys.control || keys.alt || keys.platform {
            return false;
        }
        let go = |x: f32, y: f32| {
            if keys.shift {
                Command::Turn(x * KEY_TURN, y * KEY_TURN)
            } else {
                Command::Shove(x * KEY_MOVE, y * KEY_MOVE)
            }
        };
        self.send(match event.keystroke.key.as_str() {
            "left" => go(1., 0.),
            "right" => go(-1., 0.),
            "up" => go(0., 1.),
            "down" => go(0., -1.),
            "+" | "=" => Command::Zoom(1. / KEY_ZOOM),
            "-" => Command::Zoom(KEY_ZOOM),
            "home" => Command::Reset,
            _ => return false,
        });
        true
    }

    fn stage(&mut self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = tokens(cx).clone();
        let measured = self.stage.clone();
        let view = cx.entity().downgrade();
        let moved = view.clone();
        let left = view.clone();
        let ratio = window.scale_factor().min(2.);
        let busy = match self.status {
            Status::Loading => Some("maps.view3d.loading"),
            Status::Details => Some("maps.view3d.loadingDetails"),
            Status::Ready | Status::Failed(_) => None,
        };
        div()
            .id("map-3d-stage")
            .role(Role::Application)
            .aria_label(t_args("maps.view3d.stageAria", &[("name", &self.title)]))
            .track_focus(&self.focus)
            .tab_index(0)
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .bg(colors.color("picture-backdrop"))
            .border_1()
            .border_color(colors.border)
            .focus_visible(|style| style.border_color(colors.accent))
            .cursor(if self.tilting {
                CursorStyle::ResizeUpRightDownLeft
            } else if self.held {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .child(
                canvas(
                    move |bounds, _, cx| {
                        if measured.replace(bounds) == bounds {
                            return;
                        }
                        let pixels = |side: Pixels| (f32::from(side) * ratio).round() as u32;
                        let size = [
                            pixels(bounds.size.width).max(1),
                            pixels(bounds.size.height).max(1),
                        ];
                        let _ = view.update(cx, |view, _| {
                            if view.asked_size != size {
                                view.asked_size = size;
                                view.send(Command::Resize(size));
                            }
                        });
                    },
                    // The window's own moves: an element only hears of those
                    // over it, which ended every drag at the dialog's edge.
                    move |_, _, window, _| {
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = moved
                                    .update(cx, |view, cx| view.turn_or_move(event, window, cx));
                            }
                        });
                        window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = left.update(cx, |view, _| {
                                    if !view.held {
                                        view.pointer = None;
                                    }
                                });
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(self.picture.as_ref().map(|picture| {
                img(ImageSource::Render(picture.clone()))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill)
            }))
            .children(busy.map(|label| {
                div()
                    .id("map-3d-loading")
                    .role(Role::Status)
                    .absolute()
                    .top(colors.space(2))
                    .left(colors.space(2))
                    .flex()
                    .items_center()
                    .gap(colors.space(2))
                    .px(colors.space(2))
                    .py(colors.space(1))
                    .text_size(px(13.))
                    .bg(colors.surface)
                    .child(icon("refresh").size(px(15.)))
                    .child(t(label))
            }))
            .on_hover(cx.listener(|view, over: &bool, _, _| view.over = *over))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::hold))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::hold))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::let_go))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::let_go))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::let_go))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::let_go))
            .on_scroll(cx.listener(|view, event: &ScrollEvent, _, cx| {
                // Positive scrolls down, as in a browser.
                let pixels = match event.delta {
                    ScrollDelta::Lines(lines) => -lines.y * LINE_PIXELS,
                    ScrollDelta::Pixels(pixels) => -f32::from(pixels.y),
                };
                view.zoom_at(pixels, event.position);
                cx.stop_propagation();
            }))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                if view.press(event) {
                    cx.stop_propagation();
                }
            }))
    }

    fn hold(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.held = true;
        self.pointer = Some(event.position);
        self.jump = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn let_go(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.held {
            self.held = false;
            cx.notify();
        }
    }

    fn footer(&mut self, cx: &mut Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        let layers = LAYERS.map(|(label, layer)| {
            let mut shown = self.shown;
            Checkbox::new(label)
                .accessibility_label(t(label))
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(relative(1.35))
                        .child(t(label)),
                )
                .checked(*layer(&mut shown))
                .on_click(cx.listener(move |view, on: &bool, _, cx| {
                    *layer(&mut view.shown) = *on;
                    view.send(Command::Show(view.shown));
                    cx.notify();
                }))
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(colors.space(2))
            .child(
                div()
                    .id("map-3d-layers")
                    .role(Role::Group)
                    .aria_label(t("maps.view3d.layersAria"))
                    .flex()
                    .flex_wrap()
                    .gap_x(colors.space(4))
                    .gap_y(colors.space(1))
                    .children(layers),
            )
            .child(
                crate::controls::button("map-3d-reset")
                    .ghost()
                    .icon(icon("refresh").size(px(15.)))
                    .label(crate::i18n::label("maps.view3d.reset"))
                    .on_click(cx.listener(|view, _, _, _| view.send(Command::Reset))),
            )
    }
}

fn explain(failure: &Failure) -> String {
    match failure {
        Failure::NoOpenGl(_) => t("maps.view3d.noOpenGl"),
        Failure::PictureLost(_) => t("maps.view3d.pictureLost"),
        Failure::Other(reason) => crate::errors::plain_error(reason),
    }
}

impl Render for Map3dView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        for image in std::mem::take(&mut self.outdated) {
            cx.drop_image(image, Some(window));
            // Only a picture that made it to the window makes room for the
            // next, so a minimised client draws nothing.
            self.send(Command::Next);
        }
        let header = super::map_zoom::preview_header(
            self.title.clone(),
            None,
            Some(t("maps.view3d.controls").into_any_element()),
            cx,
        );
        let mut body = div()
            .id("map-3d")
            .flex()
            .flex_col()
            .w_full()
            // The panel without its padding and border.
            .h(px(panel_size(window).height - 42.))
            .gap(colors.space(2))
            // Before anything in the dialog sees it: the button that has the
            // focus would be pressed by the space bar.
            .capture_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "space"
                    && (view.over || view.tilting || view.focus.is_focused(window))
                {
                    if !view.tilting {
                        view.tilting = true;
                        cx.notify();
                    }
                    cx.stop_propagation();
                }
            }))
            .capture_key_up(cx.listener(|view, event: &KeyUpEvent, _, cx| {
                if event.keystroke.key == "space" && view.tilting {
                    view.tilting = false;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(header);
        if !window.is_window_active() {
            self.tilting = false;
        }
        if let Status::Failed(failure) = &self.status {
            return body.child(super::maps::vault::notice(explain(failure), true, None, cx));
        }
        body = body.child(self.stage(window, cx)).child(self.footer(cx));
        if self.substitute {
            body = body.child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(t("maps.view3d.substitute")),
            );
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::rust_2021::test;

    #[test]
    fn a_map_is_found_with_and_without_its_version() {
        let installed = ["Some_Map.v0001", "other.v0002"];
        let find = |name| installed_folder(name, &installed);
        assert_eq!(find("some_map.v0001").as_deref(), Some("Some_Map.v0001"));
        assert_eq!(find("some_map").as_deref(), Some("Some_Map.v0001"));
        assert_eq!(find("some"), None);
        assert_eq!(find(""), None);
        assert_eq!(find("scmp_009").as_deref(), Some("scmp_009"));
    }

    #[test]
    fn the_dialog_takes_most_of_the_window_up_to_a_width() {
        assert_eq!(size_of(1000., 800.), size(940., 752.));
        assert_eq!(size_of(3840., 1000.).width, 1900.);
    }

    struct Host;

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().bg(tokens(cx).bg)
        }
    }

    /// The dialog over an empty window, with `MAP3D_FOLDER` and `MAP3D_GAME`
    /// as in the engine's own test, and pictures of the window in `MAP3D_OUT`.
    #[test]
    #[ignore = "opens a desktop window; needs an installed map and a graphics card"]
    fn live_dialog() {
        use std::time::Duration;
        let env = |name| std::env::var(name).unwrap_or_default();
        gpui_kit::application()
            .with_assets(gpui_kit::assets::Assets)
            .run(move |cx| {
                gpui_kit::init(cx);
                crate::theme::Tokens::load("forgeDark").install(cx);
                let bounds = Bounds::centered(None, size(px(1280.), px(860.)), cx);
                let (handle, _host) = gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        ..Default::default()
                    },
                    cx,
                    |_, cx| cx.new(|_| Host),
                )
                .expect("a window");
                cx.spawn(async move |cx| {
                    let out = std::path::PathBuf::from(env("MAP3D_OUT"));
                    let wait = |cx: &mut AsyncApp, millis| {
                        cx.background_executor()
                            .timer(Duration::from_millis(millis))
                    };
                    let mut opened = None;
                    cx.update(|cx| {
                        let _ = handle.update(cx, |_, window, cx| {
                            opened = Some(show(
                                env("MAP3D_FOLDER"),
                                env("MAP3D_GAME"),
                                "Live check".into(),
                                window,
                                cx,
                            ));
                        });
                    });
                    let view = opened.expect("the dialog");
                    for _ in 0..100 {
                        wait(cx, 100).await;
                        if cx.update(|cx| {
                            matches!(view.read(cx).status, Status::Ready | Status::Failed(_))
                        }) {
                            break;
                        }
                    }
                    let shot = |name: &str, cx: &mut AsyncApp| {
                        crate::views::training::live_tests::capture_window_png(
                            &handle,
                            &out.join(name),
                            cx,
                        );
                    };
                    wait(cx, 300).await;
                    let first = cx.update(|cx| view.read(cx).received);
                    wait(cx, 2000).await;
                    let second = cx.update(|cx| view.read(cx).received);
                    println!("{} pictures a second", (second - first) / 2);
                    shot("whole.png", cx);
                    cx.update(|cx| {
                        view.update(cx, |view, cx| {
                            view.send(Command::Zoom(0.15));
                            view.send(Command::Turn(0.1, -0.2));
                            view.shown.water = false;
                            view.shown.border = false;
                            view.send(Command::Show(view.shown));
                            cx.notify();
                        });
                    });
                    wait(cx, 1000).await;
                    shot("near.png", cx);
                    cx.update(|cx| {
                        let _ = handle.update(cx, |_, window, cx| window.close_dialog(cx));
                    });
                    drop(view);
                    wait(cx, 500).await;
                    shot("closed.png", cx);
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
    }
}
