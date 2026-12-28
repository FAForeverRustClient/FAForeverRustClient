//! Recent matchmaker games table under the queues card.

use crate::controls::Button;
use faf_domain::state::replays::VaultStatus;
use faf_domain::state::settings::BrowsingPreferencesPatch;
use faf_domain::state::{ReplayCommand, SettingsCommand};
use gpui_kit::component::menu::ContextMenuExt;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::Disableable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args};
use crate::theme::tokens;
use crate::views::leaderboard::player_card;
use crate::views::replays::columns::{
    fit, on_release, stored_widths, trade, valid_order, Fit, Ghost, Resize, Shape, COUNT,
};

use super::model::{format_signed_rating, recent_game_side, OutcomeKind};
use super::party::player_context_menu_for_game;
use super::MatchmakerView;

/// The designed widths (`MatchmakerRecentGames.tsx`): the picture, the map,
/// the mode, the other team, when, the result, the rating change and the two
/// replay buttons. The map column takes what the others leave.
const DEFAULT_WIDTHS: [u32; COUNT] = [64, 220, 70, 220, 110, 96, 80, 150];
const FLOORS: [u32; COUNT] = [60, 88, 36, 80, 40, 56, 42, 76];
const MAP_COLUMN: usize = 1;
const REPLAY_COLUMN: usize = 7;
const SHAPE: Shape = Shape {
    defaults: DEFAULT_WIDTHS,
    floors: FLOORS,
    flex: MAP_COLUMN,
    // The picture and the buttons keep their width on a wide window.
    fixed: &[0, REPLAY_COLUMN],
};
const HEADINGS: [&str; COUNT] = [
    "lobby.matchmaker.recent.column.preview",
    "lobby.matchmaker.recent.column.map",
    "lobby.matchmaker.recent.column.mode",
    "lobby.matchmaker.recent.column.opponents",
    "lobby.matchmaker.recent.column.when",
    "lobby.matchmaker.recent.column.result",
    "lobby.matchmaker.recent.ratingChange",
    "lobby.matchmaker.recent.column.replay",
];

/// What the table's columns need between two frames.
#[derive(Default)]
pub(super) struct Columns {
    viewport: u32,
    origin: Pixels,
    resizing: Option<[u32; COUNT]>,
    /// The stored widths a drag ended on, shown until the saved ones catch up.
    released: Option<[u32; COUNT]>,
}

#[derive(Clone, Copy)]
struct MoveColumn(usize);

impl MatchmakerView {
    fn recent_layout(&self, cx: &App) -> ([usize; COUNT], Fit) {
        self.core.read(cx).read(|state| {
            let saved = &state.settings.browsing;
            let widths = self
                .recent_columns
                .resizing
                .filter(|_| cx.has_active_drag())
                .or_else(|| {
                    self.recent_columns
                        .released
                        .filter(|widths| saved.matchmaker_recent_columns.as_slice() != widths)
                })
                .unwrap_or_else(|| stored_widths(&saved.matchmaker_recent_columns, &SHAPE));
            (
                valid_order(&saved.matchmaker_recent_order),
                fit(widths, &SHAPE, self.recent_columns.viewport),
            )
        })
    }

    fn save_recent_columns(&mut self, order: Option<Vec<u32>>, widths: Option<Vec<u32>>, cx: &App) {
        if let Some(widths) = &widths {
            self.recent_columns.released = widths.as_slice().try_into().ok();
        }
        self.send(
            SettingsCommand::PatchBrowsing {
                patch: Box::new(BrowsingPreferencesPatch {
                    matchmaker_recent_columns: widths,
                    matchmaker_recent_order: order,
                    ..Default::default()
                }),
            },
            cx,
        );
    }

    fn move_recent_column(&mut self, from: usize, to: usize, cx: &App) {
        let mut order = self.recent_layout(cx).0.to_vec();
        let place = |order: &[usize], column| order.iter().position(|entry| *entry == column);
        let (Some(source), Some(target)) = (place(&order, from), place(&order, to)) else {
            return;
        };
        order.remove(source);
        order.insert(target, from);
        self.save_recent_columns(
            Some(order.into_iter().map(|column| column as u32).collect()),
            None,
            cx,
        );
    }

    /// The headings: dragged to move a column (or Alt and an arrow key), the
    /// rule before one dragged to resize it, a double click to start over.
    fn recent_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let (
            order,
            Fit {
                drawn: widths,
                origin,
                scale,
            },
        ) = self.recent_layout(cx);
        div()
            .flex()
            .bg(colors.sidebar)
            .border_b_1()
            .border_color(colors.border)
            .text_size(px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.subtle)
            .children(order.into_iter().enumerate().map(|(position, column)| {
                let title = t(HEADINGS[column]);
                let previous = position.checked_sub(1).map(|index| order[index]);
                let next = order.get(position + 1).copied();
                let ghost = title.clone();
                let move_hint = t("lobby.browser.moveColumn");
                div()
                    .id(("recent-mm-column", column))
                    .role(Role::ColumnHeader)
                    .aria_label(title.clone())
                    .tab_index(0)
                    .relative()
                    .flex_none()
                    .flex()
                    .items_center()
                    .w(px(widths[column] as f32))
                    .h(px(36.))
                    .px(colors.space(2))
                    .focus_visible(|cell| cell.bg(colors.surface_hover))
                    .drag_over::<MoveColumn>(move |cell, _, _, _| cell.bg(colors.surface_hover))
                    .on_drop(cx.listener(move |this, drag: &MoveColumn, _, cx| {
                        if drag.0 != column {
                            this.move_recent_column(drag.0, column, cx);
                        }
                    }))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        if !event.keystroke.modifiers.alt {
                            return;
                        }
                        let target = match event.keystroke.key.as_str() {
                            "left" => previous,
                            "right" => next,
                            _ => return,
                        };
                        if let Some(target) = target {
                            this.move_recent_column(column, target, cx);
                        }
                        cx.stop_propagation();
                    }))
                    .child(
                        div()
                            .id(("move-recent-mm-column", column))
                            .size_full()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .cursor_grab()
                            .tooltip(move |window, cx| {
                                Tooltip::new(move_hint.clone()).build(window, cx)
                            })
                            .on_drag(MoveColumn(column), move |_, _, _, cx| {
                                cx.new(|_| Ghost(ghost.clone()))
                            })
                            .when(column != 0, |cell| {
                                cell.child(div().min_w_0().truncate().child(title.to_uppercase()))
                            }),
                    )
                    .children(previous.map(|left| {
                        let label = t_args(
                            "lobby.browser.resizeColumn",
                            &[(
                                "column",
                                &t(HEADINGS[if left == MAP_COLUMN { column } else { left }]),
                            )],
                        );
                        let drag = Resize {
                            origin,
                            scale,
                            left,
                            right: column,
                        };
                        div()
                            .id(("resize-recent-mm-column", column))
                            .role(Role::Slider)
                            .aria_label(label.clone())
                            .aria_value(widths[column].to_string())
                            .tab_index(0)
                            .absolute()
                            .top_0()
                            .bottom_0()
                            // Centred on the boundary it moves.
                            .left(px(-6.))
                            .w(px(12.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(div().w(px(1.)).h(px(14.)).bg(colors.border))
                            .occlude()
                            .cursor_col_resize()
                            .focus_visible(|handle| handle.bg(colors.accent))
                            .tooltip(move |window, cx| {
                                Tooltip::new(label.clone()).build(window, cx)
                            })
                            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                                if event.click_count() == 2 {
                                    this.save_recent_columns(
                                        Some(Vec::new()),
                                        Some(Vec::new()),
                                        cx,
                                    );
                                }
                            }))
                            .on_drag(drag, {
                                let view = cx.weak_entity();
                                move |_, _, window, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        this.recent_columns.origin = window.mouse_position().x;
                                        this.recent_columns.resizing = None;
                                        cx.notify();
                                    });
                                    cx.new(|_| Ghost(String::new()))
                                }
                            })
                            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                let delta = match event.keystroke.key.as_str() {
                                    "left" => -8,
                                    "right" => 8,
                                    _ => return,
                                };
                                let widths = trade(drag, FLOORS, delta);
                                this.save_recent_columns(None, Some(widths.to_vec()), cx);
                                cx.stop_propagation();
                            }))
                    }))
            }))
    }

    /// The table in its frame: measures the room it has, and scrolls sideways
    /// once every column is at its narrowest.
    fn recent_table(&self, rows: Vec<AnyElement>, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let width = self.recent_layout(cx).1.drawn.iter().sum::<u32>();
        let view = cx.weak_entity();
        div()
            .relative()
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("sm"))
            .overflow_hidden()
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let width = f32::from(bounds.size.width).floor() as u32;
                        if view
                            .upgrade()
                            .is_some_and(|view| view.read(cx).recent_columns.viewport != width)
                        {
                            let view = view.clone();
                            window.defer(cx, move |_, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    this.recent_columns.viewport = width;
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
            .child(on_release(cx, |this, cx| {
                if let Some(widths) = this.recent_columns.resizing.take() {
                    this.save_recent_columns(None, Some(widths.to_vec()), cx);
                    cx.notify();
                }
            }))
            .child(
                div()
                    .id("recent-mm-scroll")
                    .w_full()
                    .overflow_x_scroll()
                    .on_drag_move(cx.listener(|this, event: &DragMoveEvent<Resize>, _, cx| {
                        let columns = &mut this.recent_columns;
                        let delta =
                            f32::from(event.event.position.x - columns.origin).round() as i32;
                        columns.resizing = Some(trade(*event.drag(cx), FLOORS, delta));
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(width as f32))
                            .flex()
                            .flex_col()
                            .child(self.recent_header(cx))
                            .child(
                                div()
                                    .id("recent-mm-list")
                                    .role(Role::List)
                                    .flex()
                                    .flex_col()
                                    .children(rows),
                            ),
                    ),
            )
    }

    pub(super) fn render_recent_games(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        if self.recent_games.is_empty() {
            let status_text = match &self.recent_status {
                VaultStatus::Failed { reason } => {
                    t_args("lobby.matchmaker.recent.failed", &[("reason", reason)])
                }
                VaultStatus::Loading | VaultStatus::Idle => t("lobby.matchmaker.recent.loading"),
                VaultStatus::Ready => t("lobby.matchmaker.recent.empty"),
            };
            let failed = matches!(self.recent_status, VaultStatus::Failed { .. });
            return div()
                .id("matchmaker-recent-compact")
                .p(colors.space(3))
                .bg(colors.surface)
                .border_1()
                .border_color(colors.border)
                .rounded(colors.radius("md"))
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(colors.space(3))
                .child(
                    div()
                        .id("matchmaker-recent-title")
                        .role(Role::Heading)
                        .aria_level(2)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(crate::i18n::label("lobby.matchmaker.recent.title")),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(160.))
                        .truncate()
                        .text_size(px(12.))
                        .text_color(if failed { colors.error } else { colors.muted })
                        .child(status_text),
                )
                .when(failed, |el| {
                    el.child(
                        crate::controls::button("recent-games-retry")
                            .h(px(30.))
                            .label(crate::i18n::label("common.retry"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.send(ReplayCommand::LoadRecentMatchmaker, cx);
                            })),
                    )
                })
                .children(self.results_button(30., cx));
        }

        let failed_reason = match &self.recent_status {
            VaultStatus::Failed { reason } => Some(reason.clone()),
            _ => None,
        };
        let (order, Fit { drawn: widths, .. }) = self.recent_layout(cx);
        // Watch keeps its label only at the column's designed width; narrower,
        // both buttons are icons (`compactActions` in the web table).
        let compact = widths[REPLAY_COLUMN] < DEFAULT_WIDTHS[REPLAY_COLUMN];
        let rows: Vec<AnyElement> =
            self.recent_games
                .iter()
                .map(|game| {
                    let side = recent_game_side(game, &self.own_name);
                    let map_name = self.maps.display_name(&game.map).to_owned();
                    let art = self.art.image(&self.core, &self.maps, &game.map, false, cx);
                    let change = side.me.as_ref().and_then(|me| me.rating_change);
                    let outcome_color = match side.outcome {
                        OutcomeKind::Victory => colors.ok,
                        OutcomeKind::Defeat => colors.error,
                        OutcomeKind::Draw | OutcomeKind::Unknown => colors.muted,
                    };
                    let change_color = match change {
                        Some(delta) if delta > 0 => colors.ok,
                        Some(delta) if delta < 0 => colors.error,
                        _ => colors.muted,
                    };
                    let uid = game.uid;
                    let available = game.replay_available;
                    let age = super::ClockLabel::Age(game.start_time.clone());

                    let opponents_hint = side.opponents.join(", ");
                    let map_hint = map_name.clone();
                    let open_hint = t_args(
                        "lobby.matchmaker.recent.openAria",
                        &[("id", &uid.to_string())],
                    );
                    let watch =
                        crate::controls::button(("recent-watch", uid as usize))
                            .h(px(28.))
                            .icon(crate::theme::icon("play").size(px(13.)))
                            .map(|button| {
                                if compact {
                                    button.w(px(28.)).px_0().accessibility_label(
                                        crate::i18n::label("lobby.matchmaker.recent.watch"),
                                    )
                                } else {
                                    button
                                        .label(crate::i18n::label("lobby.matchmaker.recent.watch"))
                                }
                            })
                            .tooltip(t(if available {
                                "lobby.matchmaker.recent.watchHint"
                            } else {
                                "lobby.matchmaker.recent.notYetAvailable"
                            }))
                            .disabled(!available)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.send(ReplayCommand::WatchVault { uid }, cx);
                            }));
                    let open = crate::controls::button(("recent-vault", uid as usize))
                        .h(px(28.))
                        .when(compact, |button| button.w(px(28.)).px_0())
                        .icon(crate::theme::icon("replays").size(px(13.)))
                        .accessibility_label(open_hint.clone())
                        .tooltip(open_hint)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            crate::views::replays::show_replay(&this.core, uid, cx);
                        }));

                    // In designed order here, drawn in the stored one.
                    let mut cells: [Option<AnyElement>; COUNT] = [
                        Some(
                            div()
                                .size(px(44.))
                                .flex_none()
                                .bg(colors.bg)
                                .border_1()
                                .border_color(colors.border)
                                .rounded(colors.radius("sm"))
                                .overflow_hidden()
                                .child(art)
                                .into_any_element(),
                        ),
                        Some(
                            div()
                                .id(("recent-mm-map", uid as usize))
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .tooltip(move |window, cx| {
                                    Tooltip::new(map_hint.clone()).build(window, cx)
                                })
                                .child(map_name)
                                .into_any_element(),
                        ),
                        Some(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.muted)
                                .child(side.mode)
                                .into_any_element(),
                        ),
                        Some(
                            div()
                                .id(("recent-mm-opponents", uid as usize))
                                .min_w_0()
                                .overflow_hidden()
                                .flex()
                                .items_center()
                                .tooltip(move |window, cx| {
                                    Tooltip::new(opponents_hint.clone()).build(window, cx)
                                })
                                .children(side.opponents.into_iter().enumerate().map(
                                    |(idx, opponent)| {
                                        let name_color =
                                            if self.friends.contains(&opponent.to_lowercase()) {
                                                colors.color("friend")
                                            } else if self.foes.contains(&opponent.to_lowercase()) {
                                                colors.color("foe")
                                            } else {
                                                colors.text
                                            };
                                        let core = self.core.clone();
                                        let target = opponent.clone();
                                        div()
                                            .flex()
                                            .min_w_0()
                                            .when(idx > 0, |entry| entry.child(",\u{a0}"))
                                            .child(
                                                div()
                                                    .id(("recent-opp", (uid as usize) * 16 + idx))
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_color(name_color)
                                                    .cursor_pointer()
                                                    .context_menu(move |menu, _, cx| {
                                                        player_context_menu_for_game(
                                                            menu,
                                                            &core,
                                                            &target,
                                                            None,
                                                            Some(uid),
                                                            cx,
                                                        )
                                                    })
                                                    .child(
                                                        div()
                                                            .id("text")
                                                            .truncate()
                                                            .hover(|name| name.underline())
                                                            .child(opponent),
                                                    ),
                                            )
                                    },
                                ))
                                .into_any_element(),
                        ),
                        Some(
                            div()
                                .truncate()
                                .text_color(colors.muted)
                                .child(age)
                                .into_any_element(),
                        ),
                        Some(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(outcome_color)
                                .child(side.outcome.label())
                                .into_any_element(),
                        ),
                        Some(
                            div()
                                .truncate()
                                .text_color(change_color)
                                .child(change.map(format_signed_rating).unwrap_or_default())
                                .into_any_element(),
                        ),
                        Some(
                            div()
                                .flex()
                                .gap(colors.space(1))
                                .child(watch)
                                .child(open)
                                .into_any_element(),
                        ),
                    ];

                    div()
                        .id(("recent-mm-game", uid as usize))
                        .role(Role::ListItem)
                        .h(px(56.))
                        .border_b_1()
                        .border_color(colors.border)
                        .flex()
                        .items_center()
                        .text_size(px(12.))
                        .hover(|s| s.bg(colors.surface_raised))
                        .children(order.into_iter().map(|column| {
                            div()
                                .flex_none()
                                .w(px(widths[column] as f32))
                                .px(colors.space(2))
                                .overflow_hidden()
                                .children(cells[column].take())
                        }))
                        .into_any_element()
                })
                .collect();

        div()
            .id("matchmaker-recent-games")
            .p(px(20.))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("md"))
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(colors.space(3))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(colors.muted)
                                    .child(crate::i18n::label("lobby.matchmaker.recent.kicker")),
                            )
                            .child(
                                div()
                                    .id("matchmaker-recent-title")
                                    .role(Role::Heading)
                                    .aria_level(2)
                                    .text_size(px(17.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(crate::i18n::label("lobby.matchmaker.recent.title")),
                            ),
                    )
                    .children(self.results_button(32., cx)),
            )
            .when_some(failed_reason, |el, reason| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(colors.space(2))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(colors.error)
                                .child(t_args(
                                    "lobby.matchmaker.recent.failed",
                                    &[("reason", &reason)],
                                )),
                        )
                        .child(
                            crate::controls::button("recent-games-retry-list")
                                .h(px(28.))
                                .label(crate::i18n::label("common.retry"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.send(ReplayCommand::LoadRecentMatchmaker, cx);
                                })),
                        ),
                )
            })
            .child(self.recent_table(rows, cx))
    }
}

impl MatchmakerView {
    /// "View results on profile": the signed-in player's own card, opened on
    /// its Results tab (`MatchmakerRecentGames.tsx`).
    fn results_button(&self, height: f32, cx: &mut Context<Self>) -> Option<Button> {
        if self.own_name.is_empty() {
            return None;
        }
        Some(
            crate::controls::button("recent-games-open-results")
                .h(px(height))
                .label(crate::i18n::label("lobby.matchmaker.recent.openResults"))
                .tooltip(crate::i18n::label(
                    "lobby.matchmaker.recent.openResultsHint",
                ))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_own_profile(Some(player_card::CardTab::Results), window, cx);
                })),
        )
    }
}
