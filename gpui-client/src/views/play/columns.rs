use super::*;
use gpui_kit::component::tooltip::Tooltip;

pub(super) const COUNT: usize = 6;
const DEFAULTS: [u32; COUNT] = [254, 96, 150, 74, 80, 80];
const FLOORS: [u32; COUNT] = [160, 40, 96, 36, 36, 36];
/// The game column, which takes the odd room, and the tags column.
const GAME: usize = 0;
const TAGS: usize = 1;
/// How wide the tags are at least once the list has room to spare.
const TAGS_COMFORT: u32 = 150;
/// How far spare room widens a column beyond its own width.
const MAX_GROWTH: f64 = 2.5;
/// The gap between two columns, and the padding either side of the header
/// and of every row.
pub(super) const GAP: f32 = 16.;
pub(super) const PADDING: f32 = 12.;
/// The list panel's border and the room its scrollbar takes.
const FRAME: f32 = 14.;
/// What a row spends on anything but its columns.
const CHROME: f32 = GAP * (COUNT as f32 - 1.) + 2. * PADDING + FRAME;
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

/// Where a set of columns lands in the space it has, as the web
/// `fitColumns` and `withSpareRoom`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit {
    /// Each column's width on screen.
    drawn: [u32; COUNT],
    /// What a divider drag starts from: the drawn widths where the columns
    /// have their room, the stored ones where they are drawn narrower.
    origin: [u32; COUNT],
    /// The share of its stored width a column above its floor is drawn at.
    scale: f64,
}

/// The columns fitted into `space`. Spare room first widens the tags to a
/// comfortable width, then every column in proportion, and what is left goes
/// to the game column. Too little narrows them in proportion, each down to
/// its floor.
fn fit_widths(widths: [u32; COUNT], space: f32) -> Fit {
    let widths: [u32; COUNT] = std::array::from_fn(|i| widths[i].max(FLOORS[i]));
    let total = |set: &[u32; COUNT]| f64::from(set.iter().sum::<u32>());
    let space = f64::from(space.floor());
    let mut drawn = widths;
    if space <= 0. {
        return Fit {
            drawn,
            origin: widths,
            scale: 1.,
        };
    }
    let scale = if total(&FLOORS) >= space {
        drawn = FLOORS;
        (0..COUNT).fold(1_f64, |scale, i| {
            scale.min(f64::from(FLOORS[i]) / f64::from(widths[i]))
        })
    } else if total(&widths) <= space {
        let spare = (space - total(&drawn)) as u32;
        drawn[TAGS] += TAGS_COMFORT.saturating_sub(drawn[TAGS]).min(spare);
        let factor = (space / total(&drawn)).min(MAX_GROWTH);
        for width in &mut drawn[1..] {
            *width = (f64::from(*width) * factor) as u32;
        }
        1.
    } else {
        // A column the scale would take below its floor is held there, and
        // the others share what is left, until nothing new reaches a floor.
        let mut held = [false; COUNT];
        loop {
            let sum = |of: bool, set: &[u32; COUNT]| -> f64 {
                (0..COUNT)
                    .filter(|&i| held[i] == of)
                    .map(|i| f64::from(set[i]))
                    .sum()
            };
            let scale = (space - sum(true, &FLOORS)) / sum(false, &widths);
            let below: [bool; COUNT] = std::array::from_fn(|i| {
                held[i] || f64::from(widths[i]) * scale < f64::from(FLOORS[i])
            });
            if below == held {
                drawn = std::array::from_fn(|i| {
                    FLOORS[i].max(if held[i] {
                        0
                    } else {
                        (f64::from(widths[i]) * scale) as u32
                    })
                });
                break scale;
            }
            held = below;
        }
    };
    drawn[GAME] += (space - total(&drawn)).max(0.) as u32;
    Fit {
        drawn,
        origin: if scale < 1. { widths } else { drawn },
        scale,
    }
}

/// `widths` with the divider between two columns moved by `delta` pixels on
/// screen, which are more of a stored width while the list is drawn at a
/// `scale` below one.
fn trade(
    mut widths: [u32; COUNT],
    left: usize,
    right: usize,
    delta: i32,
    scale: f64,
) -> [u32; COUNT] {
    let room = |column: usize| {
        let floor = (f64::from(FLOORS[column]) / scale).ceil() as u32;
        widths[column].saturating_sub(floor) as i32
    };
    let delta = ((f64::from(delta) / scale).round() as i32).clamp(-room(left), room(right));
    widths[left] = widths[left].saturating_add_signed(delta);
    widths[right] = widths[right].saturating_add_signed(-delta);
    widths
}

#[derive(Clone, Copy)]
struct MoveColumn(usize);

#[derive(Clone, Copy)]
struct ResizeColumn {
    origin: [u32; COUNT],
    scale: f64,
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

    /// Whether the list would have to draw its columns narrower than they are
    /// in `space`, as the web `emptyDetailGivesWay`.
    pub(super) fn columns_squeezed(&self, space: f32) -> bool {
        let wanted: u32 = stored_widths(&self.preferences.column_widths).iter().sum();
        space < wanted as f32 + CHROME
    }

    fn column_fit(&self, cx: &App) -> Fit {
        let widths = self
            .column_resizing
            .filter(|_| cx.has_active_drag())
            .or(self.column_drag)
            .unwrap_or_else(|| stored_widths(&self.preferences.column_widths));
        fit_widths(widths, self.list_width - CHROME)
    }

    pub(super) fn column_widths(&self, cx: &App) -> [u32; COUNT] {
        self.column_fit(cx).drawn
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
        let width = self.column_widths(cx).iter().sum::<u32>() as f32 + CHROME - 2.;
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
                    this.column_resizing =
                        Some(trade(drag.origin, drag.left, drag.right, delta, drag.scale));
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
        let Fit {
            drawn: widths,
            origin,
            scale,
        } = self.column_fit(cx);
        div()
            .id("custom-game-column-header")
            .flex()
            .flex_none()
            .px(px(PADDING))
            .gap(px(GAP))
            .bg(colors.sidebar)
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
                let label_ghost = title.clone();
                let previous = position.checked_sub(1).map(|i| order[i]);
                let next = order.get(position + 1).copied();
                let handle = div()
                    .id(("move-game-column", column))
                    .role(Role::Button)
                    .aria_label(format!("{move_hint}: {title}"))
                    .tab_index(0)
                    // The whole cell under its label, without a mark of its
                    // own, as the web header drags anywhere.
                    .absolute()
                    .inset_0()
                    .cursor_grab()
                    .focus_visible(|s| s.bg(colors.surface_hover))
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
                    .h(px(35.))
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
                            origin,
                            scale,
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
                            .left(px(-14.))
                            .w(px(12.))
                            .group("game-column-divider")
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .id("game-column-divider-line")
                                    .w(px(1.))
                                    .h(px(14.))
                                    .bg(colors.border)
                                    .group_hover("game-column-divider", |line| {
                                        line.h(px(19.)).bg(colors.muted)
                                    }),
                            )
                            .occlude()
                            .cursor_col_resize()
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
                                this.save_widths(trade(origin, left, column, delta, scale), cx);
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
                            .on_drag(MoveColumn(column), move |_, _, _, cx| {
                                cx.new(|_| ColumnGhost(label_ghost.clone()))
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
        assert_eq!(fit_widths(widths, 100.).drawn, FLOORS);
        let resized = trade(widths, 4, 2, 100, 1.);
        assert_eq!(resized, [270, 96, 96, 90, 198, 65]);
        assert_eq!(widths.iter().sum::<u32>(), resized.iter().sum::<u32>());
    }

    #[test]
    fn spare_room_widens_every_column_before_the_game_column_takes_the_rest() {
        let fit = fit_widths(DEFAULTS, 1100.);
        assert_eq!(fit.drawn.iter().sum::<u32>(), 1100);
        assert_eq!(fit.drawn[TAGS], 209);
        assert_eq!(fit.drawn[2], 209);
        assert_eq!((fit.origin, fit.scale), (fit.drawn, 1.));
        let vast = fit_widths(DEFAULTS, 5000.);
        assert_eq!(vast.drawn[1..], [375, 375, 185, 200, 200]);
        assert_eq!(vast.drawn.iter().sum::<u32>(), 5000);
    }

    #[test]
    fn a_narrow_list_scales_its_columns_down_to_their_floors() {
        let fit = fit_widths([160, 958, 959, 185, 200, 200], 822.);
        assert_eq!(fit.drawn.iter().sum::<u32>(), 822);
        assert!(fit.drawn[GAME] >= FLOORS[GAME] && fit.scale < 1.);
        assert_eq!(fit.drawn[4], fit.drawn[5]);
        // At half scale a stored width moves twice as far as the pointer.
        let resized = trade([400, 200, 300, 148, 160, 160], 1, 2, 10, 0.5);
        assert_eq!((resized[1], resized[2]), (220, 280));
    }
}
