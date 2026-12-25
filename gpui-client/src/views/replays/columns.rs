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
const REPLAY_FLOORS: [u32; COUNT] = [52, 120, 70, 64, 56, 64, 70, 148];
const LIVE_DEFAULTS: [u32; COUNT] = [120, 110, 260, 84, 84, 150, 130, 128];
const LIVE_FLOORS: [u32; COUNT] = [60, 64, 120, 56, 64, 64, 64, 108];

#[derive(Default)]
pub(super) struct Columns {
    viewport: u32,
    origin: Pixels,
    resizing: Option<[u32; COUNT]>,
    /// The widths a drag ended on and whether they are the live list's,
    /// shown until the saved ones catch up.
    released: Option<(bool, [u32; COUNT])>,
}

#[derive(Clone, Copy)]
struct Move(usize);

#[derive(Clone, Copy)]
pub(in crate::views) struct Resize {
    pub widths: [u32; COUNT],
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

pub(in crate::views) fn fit(
    saved: &[u32],
    defaults: [u32; COUNT],
    floors: [u32; COUNT],
    flex: usize,
    viewport: u32,
) -> [u32; COUNT] {
    let mut widths = std::array::from_fn(|ix| {
        saved
            .get(ix)
            .copied()
            .filter(|w| *w > 0)
            .unwrap_or(defaults[ix])
            .clamp(floors[ix], 2400)
    });
    let total: u32 = widths.iter().sum();
    if viewport >= total {
        widths[flex] += viewport - total;
        return widths;
    }
    widths[flex] -= (total - viewport).min(widths[flex] - floors[flex]);
    let requested: u32 = widths.iter().sum();
    let minimum: u32 = floors.iter().sum();
    if viewport < requested && requested > minimum {
        let scale = f64::from(viewport.saturating_sub(minimum)) / f64::from(requested - minimum);
        for (width, floor) in widths.iter_mut().zip(floors) {
            *width = floor + (f64::from(*width - floor) * scale).round() as u32;
        }
    }
    widths
}

pub(in crate::views) fn valid_order(saved: &[u32]) -> [usize; COUNT] {
    if saved.len() == COUNT && ORDER.iter().all(|index| saved.contains(&(*index as u32))) {
        std::array::from_fn(|index| saved[index] as usize)
    } else {
        ORDER
    }
}

pub(in crate::views) fn trade(mut drag: Resize, floor: [u32; COUNT], delta: i32) -> [u32; COUNT] {
    let delta = delta.clamp(
        -((drag.widths[drag.left] - floor[drag.left]) as i32),
        (drag.widths[drag.right] - floor[drag.right]) as i32,
    );
    drag.widths[drag.left] = drag.widths[drag.left].saturating_add_signed(delta);
    drag.widths[drag.right] = drag.widths[drag.right].saturating_add_signed(-delta);
    drag.widths
}

impl ReplaysView {
    fn is_live(&self) -> bool {
        self.source == ReplaysSection::Live
    }

    fn width_floor(&self) -> [u32; COUNT] {
        if self.is_live() {
            LIVE_FLOORS
        } else {
            REPLAY_FLOORS
        }
    }

    pub(super) fn column_layout(&self, cx: &App) -> ([usize; COUNT], [u32; COUNT]) {
        self.core.read(cx).read(|state| {
            let prefs = &state.settings.browsing;
            let (order, saved, defaults, flex) = if self.is_live() {
                (
                    &prefs.live_replay_order,
                    &prefs.live_replay_columns,
                    LIVE_DEFAULTS,
                    2,
                )
            } else {
                (
                    &prefs.replay_list_order,
                    &prefs.replay_list_columns,
                    REPLAY_DEFAULTS,
                    1,
                )
            };
            let widths = self
                .columns
                .resizing
                .filter(|_| cx.has_active_drag())
                .or_else(|| {
                    let (live, widths) = self.columns.released?;
                    (live == self.is_live() && saved.as_slice() != widths).then_some(widths)
                })
                .unwrap_or_else(|| {
                    fit(
                        saved,
                        defaults,
                        self.width_floor(),
                        flex,
                        self.columns.viewport,
                    )
                });
            (valid_order(order), widths)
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
        let (_, widths) = self.column_layout(cx);
        let gutter = tokens(cx).space(2) * 2. + crate::scrollbars::GUTTER;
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
                            f32::from((bounds.size.width - gutter).max(px(0.))).round() as u32;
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
                            Some(trade(*event.drag(cx), view.width_floor(), delta));
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(widths.iter().sum::<u32>() as f32) + gutter)
                            .h_full()
                            .child(contents),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn column_header(&self, cx: &mut Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        let (order, widths) = self.column_layout(cx);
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
            .px(colors.space(2))
            .border_b_1()
            .border_color(colors.border)
            .text_size(px(12.))
            .text_color(colors.muted)
            .children(order.into_iter().enumerate().map(|(position, column)| {
                let title = t(headings[column]);
                let previous = position.checked_sub(1).map(|index| order[index]);
                let next = order.get(position + 1).copied();
                let ghost = title.clone();
                let move_hint = format!("{}: {title}", t("lobby.browser.moveColumn"));
                let sort = Sort::column(self.source, column);
                let label = if sort.is_some_and(|(sort, _)| sort == selected) {
                    format!(
                        "{title} {}",
                        if descending { "\u{2193}" } else { "\u{2191}" }
                    )
                } else {
                    title.clone()
                };
                div()
                    .id(("replay-column", column))
                    .role(Role::ColumnHeader)
                    .aria_label(title.clone())
                    .relative()
                    .flex_none()
                    .flex()
                    .items_center()
                    .h(px(36.))
                    .w(px(widths[column] as f32))
                    .when(previous.is_some(), |cell| cell.pl(px(8.)))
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
                            .cursor_grab()
                            .flex_none()
                            .w(px(14.))
                            .text_center()
                            .child("\u{283f}")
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
                        crate::controls::button(("sort-replay-column", column))
                            .ghost()
                            .small()
                            .min_w_0()
                            .truncate()
                            .label(label)
                            .accessibility_label(aria)
                            .tooltip(sort_label)
                            .on_click(cx.listener(move |view, _, _, cx| match sort {
                                Sort::Online(index) => {
                                    view.online_form.set_column_sort(index, default_down);
                                    view.run_search(cx);
                                }
                                Sort::Local(index) => {
                                    view.local_form.set_column_sort(index, default_down);
                                    view.apply_local_search(cx);
                                }
                                Sort::Live(sort) => view.live_sort(sort, cx),
                            }))
                            .into_any_element()
                    } else {
                        div().min_w_0().truncate().child(label).into_any_element()
                    })
                    .children(previous.map(|left| {
                        let resize = Resize {
                            widths,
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
                            .left_0()
                            .w(px(8.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .occlude()
                            .cursor_col_resize()
                            .child(div().w(px(1.)).h(px(18.)).bg(colors.border))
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
                                let widths = trade(resize, view.width_floor(), delta);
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
        let widths = fit(&[], REPLAY_DEFAULTS, REPLAY_FLOORS, 1, 10);
        assert_eq!(widths, REPLAY_FLOORS);
        let resized = trade(
            Resize {
                widths: REPLAY_DEFAULTS,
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
}
