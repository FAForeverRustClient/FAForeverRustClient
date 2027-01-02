//! Events tab: upgrades, headquarters, experimentals and each player's last
//! action. With two teams, each has its own side of one time axis.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use faf_domain::state::replays::ReplayAnalysis;
use faf_domain::state::ReplayArmy;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::t;
use crate::theme::{tokens, Tokens};

use super::icons::{faction_icon, faction_key, icon_chain};
use super::layout::{empty_state, tab_pane, table_card, table_head, table_row};
use super::model::{
    format_game_time, replay_timeline, team_title, two_teams, ReplayEventKind, ReplayTimelineEvent,
    EVENT_KINDS, TICKS_PER_SECOND,
};
use super::{multi_select_popover, ReplayInsightsDialog};

const TIME_WIDTH: f32 = 76.;
/// Narrower than this, two sides would cut most descriptions short, and the
/// events follow each other in one column.
const SIDES_FROM: f32 = 640.;

/// The tab's rows, kept between frames: see
/// [`ChatPane`](super::chat_pane::ChatPane).
pub(super) struct EventsPane {
    analysis: Arc<ReplayAnalysis>,
    timeline: Rc<Vec<ReplayTimelineEvent>>,
    armies: Rc<HashMap<i32, ReplayArmy>>,
    /// The teams on the two sides, where the game had two.
    sides: Option<[i32; 2]>,
    /// What the rows are for.
    filter: Option<EventFilter>,
    rows: Rc<Vec<EventRow>>,
}

/// Chosen players and kinds, and the teams on the two sides.
type EventFilter = (Vec<i32>, Vec<ReplayEventKind>, Option<[i32; 2]>);

/// Positions in the timeline, left and right of the time.
type EventRow = [Option<usize>; 2];

impl EventsPane {
    fn new(analysis: &Arc<ReplayAnalysis>) -> Self {
        let armies: HashMap<i32, ReplayArmy> = analysis
            .armies
            .iter()
            .filter(|army| army.source >= 0)
            .map(|army| (army.source, army.clone()))
            .collect();
        Self {
            analysis: analysis.clone(),
            timeline: Rc::new(replay_timeline(analysis)),
            sides: two_teams(armies.values().map(|army| army.team)),
            armies: Rc::new(armies),
            filter: None,
            rows: Rc::default(),
        }
    }

    fn rows_for(
        &self,
        players: &[i32],
        kinds: &[ReplayEventKind],
        sides: Option<[i32; 2]>,
    ) -> Vec<EventRow> {
        let mut rows: Vec<EventRow> = Vec::new();
        for (ix, event) in self.timeline.iter().enumerate() {
            if !(players.is_empty() || players.contains(&event.source))
                || !(kinds.is_empty() || kinds.contains(&event.kind))
            {
                continue;
            }
            let Some([_, right]) = sides else {
                rows.push([Some(ix), None]);
                continue;
            };
            let side = usize::from(
                self.armies
                    .get(&event.source)
                    .is_some_and(|army| army.team == right),
            );
            // Two events of the same second share a row when they are on
            // different sides.
            let second = event.tick / TICKS_PER_SECOND;
            if let Some(last) = rows.last_mut() {
                let beside = last[1 - side]
                    .is_some_and(|other| self.timeline[other].tick / TICKS_PER_SECOND == second);
                if last[side].is_none() && beside {
                    last[side] = Some(ix);
                    continue;
                }
            }
            let mut row = [None, None];
            row[side] = Some(ix);
            rows.push(row);
        }
        rows
    }
}

impl ReplayInsightsDialog {
    pub(super) fn render_events_pane(
        &mut self,
        analysis: &Arc<ReplayAnalysis>,
        game_path: &str,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = tokens(cx).clone();
        if !matches!(&self.events_pane, Some(pane) if Arc::ptr_eq(&pane.analysis, analysis)) {
            self.events_pane = Some(EventsPane::new(analysis));
        }
        let pane = self.events_pane.as_mut().expect("set above");
        if pane.timeline.is_empty() {
            return tab_pane(
                None,
                empty_state("flag", t("replays.insights.noEvents"), cx),
                cx,
            );
        }
        let sides = pane.sides.filter(|_| width >= SIDES_FROM);
        let filter = (self.event_players.clone(), self.event_kinds.clone(), sides);
        if pane.filter.as_ref() != Some(&filter) {
            let rows = pane.rows_for(&filter.0, &filter.1, sides);
            self.events_list.reset(rows.len());
            pane.rows = Rc::new(rows);
            pane.filter = Some(filter);
        }
        let rows = pane.rows.clone();
        let timeline = pane.timeline.clone();
        let armies = pane.armies.clone();

        let player_options: Vec<(String, String, Option<String>)> = analysis
            .armies
            .iter()
            .filter(|a| a.source >= 0)
            .map(|a| (a.source.to_string(), a.name.clone(), None))
            .collect();
        let selected_players: Vec<String> =
            self.event_players.iter().map(ToString::to_string).collect();
        let weak = cx.weak_entity();
        let players_filter = multi_select_popover(
            "replay-events-players",
            t("replays.events.players"),
            t("replays.insights.everyone"),
            player_options,
            selected_players,
            move |next, _, cx| {
                let _ = weak.update(cx, |dialog, cx| {
                    dialog.event_players = next
                        .into_iter()
                        .filter_map(|v| v.parse::<i32>().ok())
                        .collect();
                    cx.notify();
                });
            },
            cx,
        );

        let kind_options: Vec<(String, String, Option<String>)> = EVENT_KINDS
            .into_iter()
            .map(|k| (k.key().to_owned(), t(k.label_key()), None))
            .collect();
        let selected_kinds: Vec<String> = self
            .event_kinds
            .iter()
            .map(|k| k.key().to_owned())
            .collect();
        let weak = cx.weak_entity();
        let kinds_filter = multi_select_popover(
            "replay-events-kinds",
            t("replays.events.types"),
            t("common.any"),
            kind_options,
            selected_kinds,
            move |next, _, cx| {
                let _ = weak.update(cx, |dialog, cx| {
                    dialog.event_kinds = EVENT_KINDS
                        .into_iter()
                        .filter(|k| next.iter().any(|key| key == k.key()))
                        .collect();
                    cx.notify();
                });
            },
            cx,
        );
        let toolbar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(colors.space(3))
            .child(players_filter)
            .child(kinds_filter);

        if rows.is_empty() {
            return tab_pane(
                Some(toolbar.into_any_element()),
                empty_state("filter", t("replays.events.empty"), cx),
                cx,
            );
        }

        let time_column = || div().w(px(TIME_WIDTH)).flex_none().text_center();
        let team_head = |team: i32| {
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text)
                .child(team_title(team))
        };
        let header = match sides {
            Some([left, right]) => table_head(&colors)
                .child(team_head(left).text_right())
                .child(time_column().child(crate::i18n::label("replays.detail.chatTime")))
                .child(team_head(right)),
            None => table_head(&colors)
                .child(time_column().child(crate::i18n::label("replays.detail.chatTime")))
                .child(
                    div()
                        .flex_1()
                        .child(crate::i18n::label("replays.insights.event")),
                ),
        };
        let body = {
            let colors = colors.clone();
            let game_path = game_path.to_owned();
            crate::scrollbars::variable(
                self.events_list.clone(),
                list(self.events_list.clone(), move |ix, _, cx| {
                    let row = rows[ix];
                    let time = row
                        .into_iter()
                        .flatten()
                        .next()
                        .map_or(0, |event| timeline[event].tick);
                    let cell = |side: usize| {
                        div().flex_1().min_w_0().children(row[side].map(|event| {
                            event_cell(
                                (ix * 2 + side, sides.is_some() && side == 0),
                                &timeline[event],
                                armies.get(&timeline[event].source),
                                sides.is_none(),
                                &game_path,
                                &colors,
                                cx,
                            )
                        }))
                    };
                    let time = time_column()
                        .text_color(colors.muted)
                        .text_size(px(12.))
                        .font_family(colors.mono_font_family.clone())
                        .child(format_game_time(time));
                    let line = table_row(("replay-event-row", ix), &colors).py(px(5.));
                    if sides.is_some() {
                        line.child(cell(0)).child(time).child(cell(1))
                    } else {
                        line.child(time).child(cell(0))
                    }
                    .into_any_element()
                })
                .flex_1()
                .min_h_0(),
            )
        };

        tab_pane(
            Some(toolbar.into_any_element()),
            table_card(true, cx).child(header).child(body),
            cx,
        )
    }
}

/// One event: its picture, what happened, and who did it. `mirrored` puts
/// the picture on the right, towards the time.
fn event_cell(
    (id, mirrored): (usize, bool),
    event: &ReplayTimelineEvent,
    army: Option<&ReplayArmy>,
    with_team: bool,
    game_path: &str,
    colors: &Tokens,
    cx: &App,
) -> Div {
    let faction = army.map_or(0, |a| a.faction);
    let mut addresses = Vec::new();
    if let (Some(enh), Some(fkey)) = (&event.enhancement, faction_key(faction)) {
        addresses.push(format!("enhancement-{fkey}_{enh}"));
    }
    if let Some(unit) = &event.unit {
        addresses.push(format!("unit-{unit}"));
    }
    let emblem = faction_icon(faction, px(20.), cx);
    let fallback = Rc::new(move || {
        div()
            .size(px(30.))
            .flex()
            .items_center()
            .justify_center()
            .children(emblem.clone())
            .into_any_element()
    });
    let picture = div()
        .size(px(30.))
        .flex_none()
        .rounded(colors.radius("sm"))
        .overflow_hidden()
        .child(icon_chain(game_path, addresses, px(30.), fallback));

    let last_command = event.kind == ReplayEventKind::LastCommand;
    let description = if last_command {
        t("replays.events.lastCommand")
    } else {
        event.text.clone()
    };
    let name = army.map_or_else(|| t("replays.insights.unknownPlayer"), |a| a.name.clone());
    let who = match army.filter(|a| with_team && a.team > 1) {
        Some(army) => format!("{name} · {}", team_title(army.team)),
        None => name,
    };
    let text = div()
        .id(("replay-event-description", id))
        .flex_1()
        .min_w_0()
        .when(mirrored, |text| text.text_right())
        .when(last_command, |node| {
            node.tooltip(|window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(t("replays.events.lastCommandHint"))
                    .build(window, cx)
            })
        })
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(description),
        )
        .child(
            div()
                .truncate()
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(who),
        );
    let cell = div().flex().items_center().gap(px(10.)).min_w_0();
    if mirrored {
        cell.child(text).child(picture)
    } else {
        cell.child(picture).child(text)
    }
}
