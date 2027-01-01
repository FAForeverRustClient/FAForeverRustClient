use super::*;
use gpui_kit::component::tooltip::Tooltip;

pub(in crate::views) const COUNT: usize = 8;
const ORDER: [usize; COUNT] = [0, 1, 2, 3, 4, 5, 6, 7];
const REPLAY_HEADINGS: [&str; COUNT] = [
    "replays.column.map",
    "replays.column.game",
    "replays.column.mod",
    "replays.column.played",
    "replays.column.players",
    "replays.column.rating",
    "replays.column.duration",
    "replays.column.replay",
];
const LIVE_HEADINGS: [&str; COUNT] = [
    "replays.live.column.map",
    "replays.column.started",
    "replays.column.game",
    "replays.column.players",
    "replays.column.rating",
    "replays.column.host",
    "replays.column.mods",
    "replays.column.watch",
];
const REPLAY_DEFAULTS: [u32; COUNT] = [48, 260, 110, 90, 70, 82, 126, 190];
const REPLAY_FLOORS: [u32; COUNT] = [44, 120, 56, 64, 40, 48, 56, 140];
const LIVE_DEFAULTS: [u32; COUNT] = [120, 110, 260, 84, 84, 150, 130, 128];
const LIVE_FLOORS: [u32; COUNT] = [60, 56, 120, 48, 48, 64, 56, 108];
/// How far spare room widens a column beyond its own width.
const MAX_GROWTH: f64 = 2.5;

/// What a list's columns stand in: one shape for the header and every row,
/// so a label and the figures under it start at the same pixel.
#[derive(Clone, Copy)]
pub(super) struct Frame {
    /// Either side of the header and of a row.
    pub padding: f32,
    /// Between two columns.
    pub gap: f32,
    /// Inside a cell, either side.
    pub cell: f32,
}

/// `.replay-list-row`: a grid with 16 px between its columns.
const REPLAY_FRAME: Frame = Frame {
    padding: 12.,
    gap: 16.,
    cell: 0.,
};
/// `.live-replay-table`: cells side by side, each with its own padding.
const LIVE_FRAME: Frame = Frame {
    padding: 0.,
    gap: 0.,
    cell: 8.,
};

impl Frame {
    /// What a row spends on anything but its columns.
    fn chrome(self) -> f32 {
        2. * self.padding + self.gap * (COUNT as f32 - 1.) + f32::from(crate::scrollbars::GUTTER)
    }
}

/// How one of the lists shares out its width.
#[derive(Clone, Copy)]
pub(in crate::views) struct Shape {
    pub defaults: [u32; COUNT],
    pub floors: [u32; COUNT],
    /// The column with the title, which takes what the others leave.
    pub flex: usize,
    /// The columns a wide window does not widen.
    pub fixed: &'static [usize],
}

const REPLAY_SHAPE: Shape = Shape {
    defaults: REPLAY_DEFAULTS,
    floors: REPLAY_FLOORS,
    flex: 1,
    fixed: &[0, 7],
};
const LIVE_SHAPE: Shape = Shape {
    defaults: LIVE_DEFAULTS,
    floors: LIVE_FLOORS,
    flex: 2,
    fixed: &[7],
};

/// Where the columns land in the space they have (`tableColumns.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::views) struct Fit {
    /// Each column's width on screen.
    pub drawn: [u32; COUNT],
    /// What a divider drag starts from: the drawn widths where the columns
    /// have their room, the stored ones where they are drawn narrower.
    pub origin: [u32; COUNT],
    /// The share of its stored width a column above its floor is drawn at.
    pub scale: f64,
}

#[derive(Default)]
pub(super) struct Columns {
    viewport: u32,
    origin: Pixels,
    resizing: Option<[u32; COUNT]>,
    /// The stored widths a drag ended on and whether they are the live list's,
    /// shown until the saved ones catch up.
    released: Option<(bool, [u32; COUNT])>,
}

#[derive(Clone, Copy)]
struct Move(usize);

#[derive(Clone, Copy)]
pub(in crate::views) struct Resize {
    pub origin: [u32; COUNT],
    pub scale: f64,
    pub left: usize,
    pub right: usize,
}

/// Runs `finish` when the mouse button is released during a drag, wherever the
/// pointer is. A drop target is not enough for a resize: the handle under the
/// pointer blocks the table behind it, so the drop never reached the table and
/// the columns sprang back.
pub(in crate::views) fn on_release<V: 'static>(
    cx: &Context<V>,
    finish: fn(&mut V, &mut Context<V>),
) -> impl IntoElement {
    let view = cx.weak_entity();
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && cx.has_active_drag() {
                    let _ = view.update(cx, finish);
                }
            });
        },
    )
    .absolute()
    .size_full()
}

pub(in crate::views) struct Ghost(pub String);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx);
        div()
            .px(colors.space(2))
            .rounded(colors.radius("sm"))
            .bg(colors.surface_raised)
            .child(self.0.clone())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Online(usize),
    Local(usize),
    Live(live::Sort),
}

impl Sort {
    fn column(source: ReplaysSection, column: usize) -> Option<(Self, bool)> {
        match source {
            ReplaysSection::Online => match column {
                1 => Some((Self::Online(4), false)),
                3 => Some((Self::Online(0), true)),
                5 => Some((Self::Online(7), true)),
                6 => Some((Self::Online(2), true)),
                7 => Some((Self::Online(5), true)),
                _ => None,
            },
            ReplaysSection::Local => match column {
                0 => Some((Self::Local(2), false)),
                1 => Some((Self::Local(1), false)),
                3 => Some((Self::Local(0), true)),
                4 => Some((Self::Local(3), true)),
                _ => None,
            },
            ReplaysSection::Live => match column {
                1 => Some((Self::Live(live::Sort::Started), true)),
                2 => Some((Self::Live(live::Sort::Title), false)),
                3 => Some((Self::Live(live::Sort::Players), true)),
                4 => Some((Self::Live(live::Sort::Rating), true)),
                5 => Some((Self::Live(live::Sort::Host), false)),
                6 => Some((Self::Live(live::Sort::Mods), true)),
                _ => None,
            },
        }
    }
}

pub(in crate::views) fn stored_widths(saved: &[u32], shape: &Shape) -> [u32; COUNT] {
    std::array::from_fn(|ix| {
        saved
            .get(ix)
            .copied()
            .filter(|width| *width > 0)
            .unwrap_or(shape.defaults[ix])
            .clamp(shape.floors[ix], 2400)
    })
}

/// The columns fitted into `space`. Spare room widens every column in
/// proportion, up to a limit and but for the fixed ones, and what is left
/// goes to the title. Too little narrows them in proportion, each down to
/// its floor.
pub(in crate::views) fn fit(widths: [u32; COUNT], shape: &Shape, space: u32) -> Fit {
    let floors = shape.floors;
    let widths: [u32; COUNT] = std::array::from_fn(|ix| widths[ix].max(floors[ix]));
    let total = |set: &[u32; COUNT]| set.iter().sum::<u32>();
    if space == 0 {
        return Fit {
            drawn: widths,
            origin: widths,
            scale: 1.,
        };
    }
    let mut drawn = widths;
    let scale = if total(&floors) >= space {
        drawn = floors;
        (0..COUNT).fold(1_f64, |scale, ix| {
            scale.min(f64::from(floors[ix]) / f64::from(widths[ix]))
        })
    } else if total(&widths) <= space {
        let factor = (f64::from(space) / f64::from(total(&widths))).min(MAX_GROWTH);
        for (ix, width) in drawn.iter_mut().enumerate() {
            if ix != shape.flex && !shape.fixed.contains(&ix) {
                *width = (f64::from(*width) * factor) as u32;
            }
        }
        1.
    } else {
        // A column the scale would take below its floor is held there, and
        // the others share what is left, until nothing new reaches a floor.
        let mut held = [false; COUNT];
        loop {
            let sum = |of: bool, set: &[u32; COUNT]| -> f64 {
                (0..COUNT)
                    .filter(|&ix| held[ix] == of)
                    .map(|ix| f64::from(set[ix]))
                    .sum()
            };
            let scale = (f64::from(space) - sum(true, &floors)) / sum(false, &widths);
            let below: [bool; COUNT] = std::array::from_fn(|ix| {
                held[ix] || f64::from(widths[ix]) * scale < f64::from(floors[ix])
            });
            if below == held {
                drawn = std::array::from_fn(|ix| {
                    if held[ix] {
                        floors[ix]
                    } else {
                        floors[ix].max((f64::from(widths[ix]) * scale) as u32)
                    }
                });
                break scale;
            }
            held = below;
        }
    };
    drawn[shape.flex] += space.saturating_sub(total(&drawn));
    Fit {
        drawn,
        origin: if scale < 1. { widths } else { drawn },
        scale,
    }
}

pub(in crate::views) fn valid_order(saved: &[u32]) -> [usize; COUNT] {
    if saved.len() == COUNT && ORDER.iter().all(|index| saved.contains(&(*index as u32))) {
        std::array::from_fn(|index| saved[index] as usize)
    } else {
        ORDER
    }
}

/// The stored widths with a divider moved by `delta` pixels on screen, which
/// are more of a stored width while the list is drawn at a scale below one.
pub(in crate::views) fn trade(drag: Resize, floors: [u32; COUNT], delta: i32) -> [u32; COUNT] {
    let mut widths = drag.origin;
    let room = |column: usize| {
        let floor = (f64::from(floors[column]) / drag.scale).ceil() as u32;
        widths[column].saturating_sub(floor) as i32
    };
    let delta =
        ((f64::from(delta) / drag.scale).round() as i32).clamp(-room(drag.left), room(drag.right));
    widths[drag.left] = widths[drag.left].saturating_add_signed(delta);
    widths[drag.right] = widths[drag.right].saturating_add_signed(-delta);
    widths
}

impl ReplaysView {
    fn is_live(&self) -> bool {
        self.source == ReplaysSection::Live
    }

    fn shape(&self) -> &'static Shape {
        if self.is_live() {
            &LIVE_SHAPE
        } else {
            &REPLAY_SHAPE
        }
    }

    pub(super) fn column_frame(&self) -> Frame {
        if self.is_live() {
            LIVE_FRAME
        } else {
            REPLAY_FRAME
        }
    }

    pub(super) fn column_layout(&self, cx: &App) -> ([usize; COUNT], Fit) {
        self.core.read(cx).read(|state| {
            let prefs = &state.settings.browsing;
            let (order, saved) = if self.is_live() {
                (&prefs.live_replay_order, &prefs.live_replay_columns)
            } else {
                (&prefs.replay_list_order, &prefs.replay_list_columns)
            };
            let shape = self.shape();
            let widths = self
                .columns
                .resizing
                .filter(|_| cx.has_active_drag())
                .or_else(|| {
                    let (live, widths) = self.columns.released?;
                    (live == self.is_live() && saved.as_slice() != widths).then_some(widths)
                })
                .unwrap_or_else(|| stored_widths(saved, shape));
            (
                valid_order(order),
                fit(widths, shape, self.columns.viewport),
            )
        })
    }

    fn patch_columns(&mut self, order: Option<Vec<u32>>, widths: Option<Vec<u32>>, cx: &App) {
        if let Some(widths) = &widths {
            let widths = <[u32; COUNT]>::try_from(widths.as_slice()).ok();
            self.columns.released = widths.map(|widths| (self.is_live(), widths));
        }
        self.patch(
            if self.is_live() {
                BrowsingPreferencesPatch {
                    live_replay_columns: widths,
                    live_replay_order: order,
                    ..Default::default()
                }
            } else {
                BrowsingPreferencesPatch {
                    replay_list_columns: widths,
                    replay_list_order: order,
                    ..Default::default()
                }
            },
            cx,
        );
    }

    fn move_column(&mut self, from: usize, to: usize, cx: &App) {
        let (order, _) = self.column_layout(cx);
        let mut order = order.to_vec();
        let from = order
            .iter()
            .position(|column| *column == from)
            .unwrap_or_default();
        let to = order
            .iter()
            .position(|column| *column == to)
            .unwrap_or_default();
        let moved = order.remove(from);
        order.insert(to, moved);
        self.patch_columns(
            Some(order.into_iter().map(|column| column as u32).collect()),
            None,
            cx,
        );
    }

    pub(super) fn column_table(
        &self,
        contents: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (_, Fit { drawn, .. }) = self.column_layout(cx);
        let chrome = px(self.column_frame().chrome());
        let weak = cx.weak_entity();
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let width =
                            f32::from((bounds.size.width - chrome).max(px(0.))).floor() as u32;
                        if weak
                            .upgrade()
                            .is_some_and(|view| view.read(cx).columns.viewport != width)
                        {
                            let weak = weak.clone();
                            window.defer(cx, move |_, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    view.columns.viewport = width;
                                    cx.notify();
                                });
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(on_release(cx, |view, cx| {
                if let Some(widths) = view.columns.resizing.take() {
                    view.patch_columns(None, Some(widths.to_vec()), cx);
                    cx.notify();
                }
            }))
            .child(
                div()
                    .id("replay-column-scroll")
                    .size_full()
                    .overflow_x_scroll()
                    .on_drag_move(cx.listener(|view, event: &DragMoveEvent<Resize>, _, cx| {
                        let delta =
                            f32::from(event.event.position.x - view.columns.origin).round() as i32;
                        view.columns.resizing =
                            Some(trade(*event.drag(cx), view.shape().floors, delta));
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(drawn.iter().sum::<u32>() as f32) + chrome)
                            .h_full()
                            .child(contents),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn column_header(&self, cx: &mut Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        let (
            order,
            Fit {
                drawn: widths,
                origin,
                scale,
            },
        ) = self.column_layout(cx);
        let frame = self.column_frame();
        let headings = if self.is_live() {
            LIVE_HEADINGS
        } else {
            REPLAY_HEADINGS
        };
        let (selected, descending) = match self.source {
            ReplaysSection::Online => {
                let index = search::ONLINE_SORTS
                    .iter()
                    .position(|(sort, _)| *sort == self.online_query.sort_by)
                    .unwrap_or_default();
                (Sort::Online(index), self.online_query.sort_descending)
            }
            ReplaysSection::Local => {
                let (index, descending) = self.local_filters.sort();
                (Sort::Local(index), descending)
            }
            ReplaysSection::Live => (Sort::Live(self.live.sort), self.live.descending),
        };
        div()
            .flex()
            .flex_none()
            .px(px(frame.padding))
            .gap(px(frame.gap))
            .bg(colors.sidebar)
            .border_b_1()
            .border_color(colors.border)
            .text_size(px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.subtle)
            .children(order.into_iter().enumerate().map(|(position, column)| {
                let title = t(headings[column]);
                let previous = position.checked_sub(1).map(|index| order[index]);
                let next = order.get(position + 1).copied();
                let ghost = title.clone();
                let move_hint = format!("{}: {title}", t("lobby.browser.moveColumn"));
                let sort = Sort::column(self.source, column);
                let sorted = sort.is_some_and(|(sort, _)| sort == selected);
                // The live table marks every column it can order; the vault's
                // lists only the one they are ordered by.
                let arrow = match (sorted, descending) {
                    (true, true) => Some("\u{2193}"),
                    (true, false) => Some("\u{2191}"),
                    _ => (sort.is_some() && self.is_live()).then_some("\u{21C5}"),
                };
                let label = title.to_uppercase();
                let label_ghost = title.clone();
                div()
                    .id(("replay-column", column))
                    .role(Role::ColumnHeader)
                    .aria_label(title.clone())
                    .relative()
                    .flex_none()
                    .flex()
                    .items_center()
                    .h(px(35.))
                    .w(px(widths[column] as f32))
                    .px(px(frame.cell))
                    .drag_over::<Move>(move |style, _, _, _| style.bg(colors.surface_hover))
                    .on_drop(cx.listener(move |view, drag: &Move, _, cx| {
                        if drag.0 != column {
                            view.move_column(drag.0, column, cx);
                        }
                    }))
                    .child(
                        div()
                            .id(("move-replay-column", column))
                            .role(Role::Button)
                            .aria_label(move_hint.clone())
                            .tab_index(0)
                            // The whole cell under its label, as the web
                            // header drags anywhere.
                            .absolute()
                            .inset_0()
                            .cursor_grab()
                            .focus_visible(|style| style.bg(colors.surface_hover))
                            .tooltip(move |window, cx| {
                                Tooltip::new(move_hint.clone()).build(window, cx)
                            })
                            .on_drag(Move(column), move |_, _, _, cx| {
                                cx.new(|_| Ghost(ghost.clone()))
                            })
                            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, _, cx| {
                                let target = match event.keystroke.key.as_str() {
                                    "left" => previous,
                                    "right" => next,
                                    _ => return,
                                };
                                if let Some(target) = target {
                                    view.move_column(column, target, cx);
                                }
                                cx.stop_propagation();
                            })),
                    )
                    .child(if let Some((sort, default_down)) = sort {
                        let sort_label =
                            t_args("lobby.browser.sortByColumn", &[("column", &title)]);
                        let aria = if sort == selected {
                            format!(
                                "{sort_label} ({})",
                                t(if descending {
                                    "lobby.browser.sortDescending"
                                } else {
                                    "lobby.browser.sortAscending"
                                })
                            )
                        } else {
                            sort_label.clone()
                        };
                        let order_by = move |view: &mut Self, cx: &mut Context<Self>| match sort {
                            Sort::Online(index) => {
                                view.online_form.set_column_sort(index, default_down);
                                view.apply_result_order(true, cx);
                            }
                            Sort::Local(index) => {
                                view.local_form.set_column_sort(index, default_down);
                                view.apply_result_order(false, cx);
                            }
                            Sort::Live(sort) => view.live_sort(sort, cx),
                        };
                        let weak = cx.weak_entity();
                        div()
                            .id(("sort-replay-column", column))
                            .role(Role::Button)
                            .aria_label(aria)
                            .tab_index(0)
                            .min_w_0()
                            .h(px(32.))
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .when(sorted, |label| label.text_color(colors.text))
                            .cursor_pointer()
                            .hover(|style| style.text_color(colors.text))
                            .focus_visible(|style| {
                                style.text_color(colors.text).bg(colors.surface_hover)
                            })
                            .tooltip(move |window, cx| {
                                Tooltip::new(sort_label.clone()).build(window, cx)
                            })
                            .on_drag(Move(column), move |_, _, _, cx| {
                                cx.new(|_| Ghost(label_ghost.clone()))
                            })
                            .on_click(cx.listener(move |view, _, _, cx| order_by(view, cx)))
                            .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| order_by(view, cx));
                            })
                            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, _, cx| {
                                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                    order_by(view, cx);
                                    cx.stop_propagation();
                                }
                            }))
                            .child(div().min_w_0().truncate().child(label))
                            .children(arrow.map(|arrow| {
                                div()
                                    .flex_none()
                                    .when(sorted, |arrow| arrow.text_color(colors.accent))
                                    .child(arrow)
                            }))
                            .into_any_element()
                    } else {
                        div().min_w_0().truncate().child(label).into_any_element()
                    })
                    .children(previous.map(|left| {
                        let resize = Resize {
                            origin,
                            scale,
                            left,
                            right: column,
                        };
                        let weak = cx.weak_entity();
                        let hint = t_args("lobby.browser.resizeColumn", &[("column", &title)]);
                        div()
                            .id(("resize-replay-column", column))
                            .role(Role::Slider)
                            .aria_label(hint.clone())
                            .aria_value(widths[column].to_string())
                            .tab_index(0)
                            .absolute()
                            .top_0()
                            .bottom_0()
                            // Centred on the boundary it moves.
                            .left(px(-6. - frame.gap / 2.))
                            .w(px(12.))
                            .group("replay-column-divider")
                            .flex()
                            .items_center()
                            .justify_center()
                            .occlude()
                            .cursor_col_resize()
                            .child(
                                div()
                                    .id("replay-column-divider-line")
                                    .w(px(1.))
                                    .h(px(14.))
                                    .bg(colors.border)
                                    .group_hover("replay-column-divider", |line| {
                                        line.h(px(23.)).bg(colors.muted)
                                    }),
                            )
                            .focus_visible(|style| style.bg(colors.accent))
                            .tooltip(move |window, cx| Tooltip::new(hint.clone()).build(window, cx))
                            .on_drag(resize, move |_, _, window, cx| {
                                let _ = weak.update(cx, |view, _| {
                                    view.columns.origin = window.mouse_position().x;
                                    view.columns.resizing = None;
                                });
                                cx.new(|_| Ghost(String::new()))
                            })
                            .on_click(cx.listener(|view, event: &ClickEvent, _, cx| {
                                if event.click_count() == 2 {
                                    view.patch_columns(Some(Vec::new()), Some(Vec::new()), cx);
                                }
                            }))
                            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, _, cx| {
                                let delta = match event.keystroke.key.as_str() {
                                    "left" => -8,
                                    "right" => 8,
                                    _ => return,
                                };
                                let widths = trade(resize, view.shape().floors, delta);
                                view.patch_columns(None, Some(widths.to_vec()), cx);
                                cx.stop_propagation();
                            }))
                    }))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn replay_columns_restore_layout_and_hold_floors_when_fitted_or_resized() {
        let stored = stored_widths(&[], &REPLAY_SHAPE);
        assert_eq!(stored, REPLAY_DEFAULTS);
        assert_eq!(fit(stored, &REPLAY_SHAPE, 10).drawn, REPLAY_FLOORS);
        let resized = trade(
            Resize {
                origin: REPLAY_DEFAULTS,
                scale: 1.,
                left: 1,
                right: 2,
            },
            REPLAY_FLOORS,
            500,
        );
        assert_eq!(resized[2], REPLAY_FLOORS[2]);
        assert_eq!(
            resized.iter().sum::<u32>(),
            REPLAY_DEFAULTS.iter().sum::<u32>()
        );
        assert_eq!(valid_order(&[7, 0, 1, 2, 3, 4, 5, 6])[0], 7);
        assert_eq!(valid_order(&[0; COUNT]), ORDER);
    }

    #[::core::prelude::v1::test]
    fn a_divider_follows_the_pointer_in_a_list_drawn_at_a_scale() {
        let stored = [52, 1034, 350, 348, 70, 82, 126, 190];
        let before = fit(stored, &REPLAY_SHAPE, 1600);
        assert!(before.scale < 1.);
        let drag = |delta| {
            trade(
                Resize {
                    origin: before.origin,
                    scale: before.scale,
                    left: 2,
                    right: 3,
                },
                REPLAY_FLOORS,
                delta,
            )
        };
        let after = fit(drag(40), &REPLAY_SHAPE, 1600);
        assert!((after.drawn[2] as i32 - before.drawn[2] as i32 - 40).abs() <= 2);
        let after = fit(drag(5000), &REPLAY_SHAPE, 1600);
        assert!((after.drawn[3] as i32 - REPLAY_FLOORS[3] as i32).abs() <= 2);
    }

    #[::core::prelude::v1::test]
    fn columns_fill_the_list_and_keep_the_pictures_and_buttons_their_width() {
        for shape in [&REPLAY_SHAPE, &LIVE_SHAPE] {
            for space in [700, 1000, 1400, 2200, 5000] {
                let drawn = fit(shape.defaults, shape, space).drawn;
                assert_eq!(drawn.iter().sum::<u32>(), space);
                assert!((0..COUNT).all(|ix| drawn[ix] >= shape.floors[ix]));
            }
            let vast = fit(shape.defaults, shape, 5000).drawn;
            for &column in shape.fixed {
                assert_eq!(vast[column], shape.defaults[column]);
            }
        }
        assert_eq!(fit(REPLAY_DEFAULTS, &REPLAY_SHAPE, 5000).drawn[2], 275);
    }
}
