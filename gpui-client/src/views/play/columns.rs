use super::*;
use gpui_kit::component::tooltip::Tooltip;

pub(super) const COUNT: usize = 6;
const DEFAULTS: [u32; COUNT] = [254, 96, 150, 80, 116, 68];
const FLOORS: [u32; COUNT] = [160, 68, 96, 78, 108, 64];
const ORDER: [usize; COUNT] = [0, 1, 2, 3, 4, 5];
const HEADINGS: [(&str, Option<CustomGameSort>); COUNT] = [
    ("lobby.browser.column.game", Some(CustomGameSort::Title)),
    ("lobby.browser.column.tags", None),
    ("lobby.browser.column.map", Some(CustomGameSort::Map)),
    (
        "lobby.browser.columnFull.players",
        Some(CustomGameSort::Players),
    ),
    (
        "lobby.browser.columnFull.rating",
        Some(CustomGameSort::Rating),
    ),
    ("lobby.browser.columnFull.age", Some(CustomGameSort::Age)),
];

/// The short labels the web header shows ("Ø Rating"); `HEADINGS` keeps
/// the full names for screen readers and the sort hint.
const SHORT_HEADINGS: [&str; COUNT] = [
    "lobby.browser.column.game",
    "lobby.browser.column.tags",
    "lobby.browser.column.map",
    "lobby.browser.column.players",
    "lobby.browser.column.rating",
    "lobby.browser.column.age",
];

fn stored_widths(saved: &[u32]) -> [u32; COUNT] {
    // Five widths predate the tags column. Keep them with their original headings.
    std::array::from_fn(|column| {
        let index = match (saved.len(), column) {
            (5, 1) => return DEFAULTS[1],
            (5, 2..) => column - 1,
            _ => column,
        };
        saved
            .get(index)
            .copied()
            .filter(|&width| width > 0)
            .unwrap_or(DEFAULTS[column])
            .max(FLOORS[column])
    })
}

fn fit_widths(widths: [u32; COUNT], space: f32) -> [u32; COUNT] {
    let requested = widths.iter().map(|&width| f64::from(width)).sum::<f64>();
    let minimum = f64::from(FLOORS.iter().sum::<u32>());
    let space = f64::from(space).max(minimum);
    if requested <= space {
        let mut drawn = widths;
        drawn[0] += (space - requested) as u32;
        return drawn;
    }
    let scale = ((space - minimum) / (requested - minimum)).max(0.);
    std::array::from_fn(|i| FLOORS[i] + (f64::from(widths[i] - FLOORS[i]) * scale) as u32)
}

fn trade(mut widths: [u32; COUNT], left: usize, right: usize, delta: i32) -> [u32; COUNT] {
    let delta = delta.clamp(
        -((widths[left] - FLOORS[left]) as i32),
        (widths[right] - FLOORS[right]) as i32,
    );
    widths[left] = widths[left].saturating_add_signed(delta);
    widths[right] = widths[right].saturating_add_signed(-delta);
    widths
}

#[derive(Clone, Copy)]
struct MoveColumn(usize);

#[derive(Clone, Copy)]
struct ResizeColumn {
    widths: [u32; COUNT],
    left: usize,
    right: usize,
}

struct ColumnGhost(String);

impl Render for ColumnGhost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx);
        div()
            .px(colors.space(2))
            .rounded(colors.radius("sm"))
            .bg(colors.surface_raised)
            .text_color(colors.text)
            .child(self.0.clone())
    }
}

impl PlayView {
    pub(super) fn column_order(&self) -> [usize; COUNT] {
        let saved = &self.preferences.column_order;
        if saved.len() == COUNT && ORDER.iter().all(|&i| saved.contains(&(i as u32))) {
            std::array::from_fn(|i| saved[i] as usize)
        } else {
            ORDER
        }
    }

    pub(super) fn column_widths(&self, cx: &App) -> [u32; COUNT] {
        let chrome = f32::from(tokens(cx).space(2)) * 2. + 2.;
        self.column_resizing
            .filter(|_| cx.has_active_drag())
            .or(self.column_drag)
            .unwrap_or_else(|| {
                fit_widths(
                    stored_widths(&self.preferences.column_widths),
                    self.list_width - chrome,
                )
            })
    }

    fn move_column(&self, from: usize, to: usize, cx: &App) {
        let mut order = self.column_order().to_vec();
        let source = order.iter().position(|&column| column == from).unwrap();
        let target = order.iter().position(|&column| column == to).unwrap();
        order.remove(source);
        order.insert(target, from);
        self.patch_browser(
            CustomGameBrowserPreferencesPatch {
                column_order: Some(order.into_iter().map(|i| i as u32).collect()),
                ..Default::default()
            },
            cx,
        );
    }

    fn save_widths(&mut self, widths: [u32; COUNT], cx: &App) {
        self.column_drag = Some(widths);
        self.patch_browser(
            CustomGameBrowserPreferencesPatch {
                column_widths: Some(widths.to_vec()),
                ..Default::default()
            },
            cx,
        );
    }

    pub(super) fn column_table(&self, contents: Div, cx: &Context<Self>) -> impl IntoElement {
        let width = self.column_widths(cx).iter().sum::<u32>() as f32
            + f32::from(tokens(cx).space(2)) * 2.
            + 2.;
        div()
            .id("custom-game-column-scroll")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_x_scroll()
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<ResizeColumn>, _, cx| {
                    let drag = event.drag(cx);
                    let delta =
                        f32::from(event.event.position.x - this.column_origin).round() as i32;
                    this.column_resizing = Some(trade(drag.widths, drag.left, drag.right, delta));
                    cx.notify();
                }),
            )
            .relative()
            .child(crate::views::replays::columns::on_release(
                cx,
                |this, cx| {
                    if let Some(widths) = this.column_resizing.take() {
                        this.save_widths(widths, cx);
                        cx.notify();
                    }
                },
            ))
            .child(contents.w(px(width)).h_full())
    }

    pub(super) fn list_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let order = self.column_order();
        let widths = self.column_widths(cx);
        div()
            .id("custom-game-column-header")
            .flex()
            .flex_none()
            .pl(colors.space(2) + px(1.))
            .pr(colors.space(2) + px(1.))
            .border_b_1()
            .border_color(colors.border)
            .children(order.into_iter().enumerate().map(|(position, column)| {
                let (key, sort) = HEADINGS[column];
                let title = t(key);
                let sorted = sort == Some(self.preferences.sort);
                let descending =
                    matches!(sort, Some(CustomGameSort::Players | CustomGameSort::Rating))
                        ^ self.preferences.sort_reversed;
                let short = t(SHORT_HEADINGS[column]).to_uppercase();
                let arrow = if !sorted {
                    "\u{21C5}"
                } else if descending {
                    "\u{2193}"
                } else {
                    "\u{2191}"
                };
                let description = t_args("lobby.browser.sortByColumn", &[("column", &title)]);
                let spoken = if sorted {
                    format!(
                        "{description} ({})",
                        t(if descending {
                            "lobby.browser.sortDescending"
                        } else {
                            "lobby.browser.sortAscending"
                        })
                    )
                } else {
                    description.clone()
                };
                let move_hint = t("lobby.browser.moveColumn");
                let ghost = title.clone();
                let previous = position.checked_sub(1).map(|i| order[i]);
                let next = order.get(position + 1).copied();
                let handle = div()
                    .id(("move-game-column", column))
                    .role(Role::Button)
                    .aria_label(format!("{move_hint}: {title}"))
                    .tab_index(0)
                    .flex_none()
                    .w(px(13.))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(colors.muted)
                    .cursor_grab()
                    .hover(|s| s.bg(colors.surface_hover))
                    .focus_visible(|s| s.bg(colors.surface_hover).text_color(colors.text))
                    .child("⠿")
                    .tooltip(move |window, cx| Tooltip::new(move_hint.clone()).build(window, cx))
                    .on_drag(MoveColumn(column), move |_, _, _, cx| {
                        cx.new(|_| ColumnGhost(ghost.clone()))
                    })
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        let target = match event.keystroke.key.as_str() {
                            "left" => previous,
                            "right" => next,
                            _ => return,
                        };
                        if let Some(target) = target {
                            this.move_column(column, target, cx);
                        }
                        cx.stop_propagation();
                    }));
                div()
                    .id(("game-column", column))
                    .role(Role::ColumnHeader)
                    .aria_label(title.clone())
                    .relative()
                    .flex_none()
                    .flex()
                    .items_center()
                    .w(px(widths[column] as f32))
                    .h(px(36.))
                    .when(previous.is_some(), |cell| cell.pl(px(8.)))
                    .drag_over::<MoveColumn>(move |s, _, _, _| s.bg(colors.surface_hover))
                    .on_drop(cx.listener(move |this, drag: &MoveColumn, _, cx| {
                        if drag.0 != column {
                            this.move_column(drag.0, column, cx);
                        }
                    }))
                    .children(previous.map(|left| {
                        let resize_label =
                            t_args("lobby.browser.resizeColumn", &[("column", &title)]);
                        let drag = ResizeColumn {
                            widths,
                            left,
                            right: column,
                        };
                        div()
                            .id(("resize-game-column", column))
                            .role(Role::Slider)
                            .aria_label(resize_label.clone())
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
                            .child(div().w(px(1.)).h(px(18.)).bg(colors.border))
                            .occlude()
                            .cursor_col_resize()
                            .hover(|s| s.bg(colors.surface_hover))
                            .focus_visible(|s| s.bg(colors.accent))
                            .tooltip(move |window, cx| {
                                Tooltip::new(resize_label.clone()).build(window, cx)
                            })
                            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                                if event.click_count() == 2 {
                                    this.column_drag = None;
                                    this.patch_browser(
                                        CustomGameBrowserPreferencesPatch {
                                            column_widths: Some(Vec::new()),
                                            column_order: Some(Vec::new()),
                                            ..Default::default()
                                        },
                                        cx,
                                    );
                                }
                            }))
                            .on_drag(drag, {
                                let view = cx.weak_entity();
                                move |_, _, window, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        this.column_origin = window.mouse_position().x;
                                        this.column_resizing = None;
                                        cx.notify();
                                    });
                                    cx.new(|_| ColumnGhost(String::new()))
                                }
                            })
                            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                let delta = match event.keystroke.key.as_str() {
                                    "left" => -8,
                                    "right" => 8,
                                    _ => return,
                                };
                                this.save_widths(trade(widths, left, column, delta), cx);
                                cx.stop_propagation();
                            }))
                    }))
                    .child(handle)
                    // The web head: small capitals in the subtle colour, an
                    // arrow that says which way a column orders, the active
                    // column as bright as its label with an accent arrow.
                    .child(match sort {
                        Some(sort) => div()
                            .id(("sort-game-column", column))
                            .role(Role::Button)
                            .aria_label(spoken)
                            .tab_index(0)
                            .min_w_0()
                            .h(px(32.))
                            .pl(px(2.))
                            .pr(px(3.))
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if sorted { colors.text } else { colors.subtle })
                            .cursor_pointer()
                            .hover(|s| s.text_color(colors.text))
                            .focus_visible(|s| s.text_color(colors.text).bg(colors.surface_hover))
                            .tooltip(move |window, cx| {
                                Tooltip::new(description.clone()).build(window, cx)
                            })
                            .on_click(cx.listener(move |this, _, _, cx| this.sort_by(sort, cx)))
                            .on_a11y_action(AccessibleAction::Click, {
                                let view = cx.weak_entity();
                                move |_, _, cx| {
                                    let _ = view.update(cx, |this, cx| this.sort_by(sort, cx));
                                }
                            })
                            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                    this.sort_by(sort, cx);
                                    cx.stop_propagation();
                                }
                            }))
                            .child(div().min_w_0().truncate().child(short))
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(if sorted { colors.accent } else { colors.subtle })
                                    .child(arrow),
                            )
                            .into_any_element(),
                        None => div()
                            .truncate()
                            .pl(px(2.))
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.subtle)
                            .child(short)
                            .into_any_element(),
                    })
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::rust_2021::test;

    #[test]
    fn custom_game_columns_keep_legacy_widths_and_trade_only_across_the_boundary() {
        let widths = stored_widths(&[270, 180, 90, 114, 65]);
        assert_eq!(widths, [270, 96, 180, 90, 114, 65]);
        assert_eq!(fit_widths(widths, 100.), FLOORS);
        let resized = trade(widths, 4, 2, 100);
        assert_eq!(resized, [270, 96, 96, 90, 198, 65]);
        assert_eq!(widths.iter().sum::<u32>(), resized.iter().sum::<u32>());
        assert_eq!(fit_widths(widths, 950.).iter().sum::<u32>(), 950);
    }
}
