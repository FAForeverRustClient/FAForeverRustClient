//! Chat tab: what each team said among themselves and what was said to
//! everyone, in columns of their own side by side.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use faf_domain::state::replays::{ReplayAnalysis, ReplayDetails};
use faf_domain::state::settings::{BrowsingPreferencesPatch, ReplayChatTransfers};
use faf_domain::state::SettingsCommand;
use gpui_kit::component::input::Input;
use gpui_kit::component::Sizable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::checkbox::Checkbox;
use crate::i18n::t;
use crate::theme::tokens;
use crate::views::leaderboard::format;

use super::layout::{empty_state, tab_pane, table_card, table_head};
use super::model::{
    chat_lanes, chat_senders, format_chat_time, is_transfer_message, player_color_hsla, two_teams,
    ChatIndex, ChatLane, ChatSender,
};
use super::{multi_select_popover, select_dropdown, ReplayInsightsDialog};

/// A lane narrower than this is hard to read. Where they do not all fit, one
/// is shown at a time.
const LANE_MIN_WIDTH: f32 = 270.;
/// A new heading over a player's next line after this many seconds.
const NEW_HEADING_AFTER: u32 = 90;

/// The Chat tab's rows, kept between frames and worked out again only when
/// the replay or a filter changes. A hover redraws the dialog; it should not
/// search 20,000 lines.
pub(super) struct ChatPane {
    details: Arc<ReplayDetails>,
    /// Whether the analysis was there to say who is in which team.
    analysed: bool,
    index: ChatIndex,
    teams: Rc<HashMap<String, i32>>,
    colors: Rc<HashMap<String, Hsla>>,
    /// Transfers choice, search text and senders the lanes are for.
    filter: Option<(ReplayChatTransfers, String, Vec<String>)>,
    lanes: Vec<Lane>,
    senders: Vec<ChatSender>,
}

#[derive(Clone)]
struct Lane {
    id: ChatLane,
    /// Positions in `details.chat_messages`.
    rows: Rc<Vec<usize>>,
    /// Only the rows in view are drawn: a replay can hold 20,000 lines.
    list: ListState,
}

impl ReplayInsightsDialog {
    fn chat_pane(
        &self,
        details: &Arc<ReplayDetails>,
        analysis: Option<&Arc<ReplayAnalysis>>,
    ) -> ChatPane {
        // The analysis knows who was in which team. Until it is read, allied
        // lines share a lane.
        let (teams, colors) = match analysis {
            Some(analysis) => (
                analysis
                    .armies
                    .iter()
                    .map(|army| (army.name.clone(), army.team))
                    .collect(),
                analysis
                    .armies
                    .iter()
                    .map(|army| (army.name.clone(), player_color_hsla(army.color)))
                    .collect(),
            ),
            None => (HashMap::new(), HashMap::new()),
        };
        ChatPane {
            details: details.clone(),
            analysed: analysis.is_some(),
            index: ChatIndex::new(&details.chat_messages),
            teams: Rc::new(teams),
            colors: Rc::new(colors),
            filter: None,
            lanes: Vec::new(),
            senders: Vec::new(),
        }
    }

    pub(super) fn render_chat_pane(
        &mut self,
        details: &Arc<ReplayDetails>,
        analysis: Option<&Arc<ReplayAnalysis>>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = tokens(cx).clone();
        let messages = &details.chat_messages;
        if !matches!(
            &self.chat_pane,
            Some(pane) if Arc::ptr_eq(&pane.details, details)
                && pane.analysed == analysis.is_some()
        ) {
            self.chat_pane = Some(self.chat_pane(details, analysis));
        }
        let pane = self.chat_pane.as_mut().expect("set above");
        let has_transfers = pane.index.has_transfers;
        let show_transfers = self.chat_transfers != ReplayChatTransfers::Hide;
        let filter = (
            if show_transfers {
                ReplayChatTransfers::Show
            } else {
                ReplayChatTransfers::Hide
            },
            self.chat_search.trim().to_lowercase(),
            self.chat_from.clone(),
        );
        if pane.filter.as_ref() != Some(&filter) {
            let before_from = pane.index.matching(filter.0, &filter.1);
            pane.senders = chat_senders(messages, before_from.iter().map(|&ix| &messages[ix]));
            let rows: Vec<usize> = before_from
                .into_iter()
                .filter(|&ix| {
                    filter.2.is_empty() || filter.2.iter().any(|name| name == &messages[ix].sender)
                })
                .collect();
            pane.lanes = chat_lanes(messages, &rows, &pane.teams)
                .into_iter()
                .map(|(id, rows)| Lane {
                    id,
                    list: ListState::new(rows.len(), ListAlignment::Top, px(400.)),
                    rows: Rc::new(rows),
                })
                .collect();
            pane.filter = Some(filter);
        }
        let lanes = pane.lanes.clone();
        let teams = pane.teams.clone();
        let player_colors = pane.colors.clone();
        let gaps = lanes.len().saturating_sub(1) as f32 * 12.;
        let side_by_side = lanes.len() as f32 * LANE_MIN_WIDTH + gaps <= width;
        let shown = lanes
            .iter()
            .position(|lane| Some(lane.id) == self.chat_lane)
            .unwrap_or(0);

        let mut toolbar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(colors.space(3));
        if !side_by_side {
            let weak = cx.weak_entity();
            toolbar = toolbar.child(select_dropdown(
                "replay-chat-lane",
                t("replays.insights.channel"),
                lanes[shown].id,
                lanes
                    .iter()
                    .map(|lane| {
                        let lines = format::number(lane.rows.len() as i64);
                        (lane.id, format!("{} ({lines})", lane.id.title()))
                    })
                    .collect(),
                move |next, _, cx| {
                    let _ = weak.update(cx, |dialog, cx| {
                        dialog.chat_lane = Some(next);
                        cx.notify();
                    });
                },
            ));
        }
        if has_transfers {
            toolbar = toolbar.child(
                Checkbox::new("replay-chat-transfers")
                    .text_label(cx, t("replays.insights.showTransfers"))
                    .checked(show_transfers)
                    .on_click(cx.listener(|dialog, checked: &bool, _, cx| {
                        let transfers = if *checked {
                            ReplayChatTransfers::Show
                        } else {
                            ReplayChatTransfers::Hide
                        };
                        dialog.chat_transfers = transfers;
                        dialog.remember_chat_transfers(transfers, cx);
                        cx.notify();
                    })),
            );
        }
        if pane.senders.len() > 1 {
            let options: Vec<(String, String, Option<String>)> = pane
                .senders
                .iter()
                .map(|s| (s.name.clone(), s.name.clone(), Some(s.lines.to_string())))
                .collect();
            let weak = cx.weak_entity();
            toolbar = toolbar.child(multi_select_popover(
                "replay-chat-from",
                t("replays.insights.from"),
                t("replays.insights.everyone"),
                options,
                self.chat_from.clone(),
                move |next, _, cx| {
                    let _ = weak.update(cx, |dialog, cx| {
                        dialog.chat_from = next;
                        cx.notify();
                    });
                },
                cx,
            ));
        }
        toolbar = toolbar.child(
            div().w(px(220.)).child(
                Input::new(&self.chat_search_input)
                    .small()
                    .min_h(px(32.))
                    .bg(colors.surface)
                    .text_size(crate::text_scale::body())
                    .aria_label(crate::i18n::label("replays.insights.searchChat")),
            ),
        );

        if lanes.is_empty() {
            return tab_pane(
                Some(toolbar.into_any_element()),
                empty_state(
                    "chat",
                    t(if messages.is_empty() {
                        "replays.detail.noChat"
                    } else {
                        "replays.insights.noChatMatch"
                    }),
                    cx,
                ),
                cx,
            );
        }

        let visible = if side_by_side {
            lanes
        } else {
            vec![lanes[shown].clone()]
        };
        let cards: Vec<AnyElement> = visible
            .into_iter()
            .enumerate()
            .map(|(lane_ix, lane)| {
                lane_card(
                    lane_ix,
                    lane,
                    details.clone(),
                    teams.clone(),
                    player_colors.clone(),
                    cx,
                )
                .into_any_element()
            })
            .collect();
        tab_pane(
            Some(toolbar.into_any_element()),
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .gap(colors.space(3))
                .children(cards),
            cx,
        )
    }

    fn remember_chat_transfers(&self, transfers: ReplayChatTransfers, cx: &App) {
        self.send(
            SettingsCommand::PatchBrowsing {
                patch: Box::new(BrowsingPreferencesPatch {
                    replay_chat_transfers: Some(transfers),
                    ..Default::default()
                }),
            },
            cx,
        );
    }
}

/// One lane: its name and its lines, a player's consecutive ones under a
/// single heading with their name and the time.
fn lane_card(
    lane_ix: usize,
    lane: Lane,
    details: Arc<ReplayDetails>,
    teams: Rc<HashMap<String, i32>>,
    player_colors: Rc<HashMap<String, Hsla>>,
    cx: &App,
) -> Div {
    let colors = tokens(cx).clone();
    let Lane { id, rows, list } = lane;
    // In the talk to everyone the colour of a line says whose side it is from.
    let sides = (id == ChatLane::All)
        .then(|| two_teams(teams.values().copied()))
        .flatten();
    let side_colors =
        [colors.color("faction-uef"), colors.error].map(|color| readable(color, colors.surface));
    let head = table_head(&colors)
        .justify_between()
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text)
                .child(id.title()),
        )
        .child(div().flex_none().child(format::number(rows.len() as i64)));
    let body = crate::scrollbars::variable(
        list.clone(),
        gpui_kit::list(list, move |ix, _, _| {
            let message = &details.chat_messages[rows[ix]];
            let heading = ix == 0 || {
                let before = &details.chat_messages[rows[ix - 1]];
                before.sender != message.sender
                    || message.time_seconds.saturating_sub(before.time_seconds) > NEW_HEADING_AFTER
            };
            let name_color = player_colors
                .get(&message.sender)
                .filter(|_| id != ChatLane::All)
                .map_or(colors.text, |color| readable(*color, colors.surface));
            let side_color = sides.and_then(|sides| {
                let team = teams.get(&message.sender)?;
                let side = sides.iter().position(|side| side == team)?;
                Some(side_colors[side])
            });
            div()
                .id(("replay-chat-row", lane_ix * 1_000_000 + ix))
                .w_full()
                .px(px(14.))
                .when(heading, |row| row.pt(px(10.)))
                .when(ix + 1 == rows.len(), |row| row.pb(px(10.)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .pb(px(3.))
                        .when(heading, |line| {
                            line.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(name_color)
                                            .child(message.sender.clone()),
                                    )
                                    .child(div().flex_1())
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_size(px(11.))
                                            .text_color(colors.muted)
                                            .font_family(colors.mono_font_family.clone())
                                            .child(format_chat_time(message.time_seconds)),
                                    ),
                            )
                        })
                        .child(
                            div()
                                .w_full()
                                .text_size(px(13.))
                                .when_some(side_color, |text, color| text.text_color(color))
                                .when(is_transfer_message(&message.message), |text| {
                                    text.text_color(colors.muted)
                                })
                                .child(message.message.clone()),
                        ),
                )
                .into_any_element()
        })
        .flex_1()
        .min_h_0(),
    );
    table_card(true, cx).min_w_0().child(head).child(body)
}

/// A player's colour, moved away from the background far enough to read a name
/// in it: the game has dark blues and greens.
fn readable(color: Hsla, background: Hsla) -> Hsla {
    Hsla {
        l: if background.l < 0.5 {
            color.l.max(0.66)
        } else {
            color.l.min(0.38)
        },
        ..color
    }
}
