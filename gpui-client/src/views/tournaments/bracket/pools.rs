use crate::menu::AccessibleMenu;
use gpui_kit::component::scroll::ScrollableElement;
use std::rc::Rc;

use gpui_kit::component::menu::PopupMenuItem;

use super::*;
use presentation::{round_pool, PoolSource};

pub(in crate::views::tournaments::event_frame::sections) fn choice<
    T: Clone + PartialEq + 'static,
>(
    id: impl Into<ElementId>,
    current: String,
    label: String,
    selected: T,
    choices: Vec<(T, String)>,
    busy: bool,
    on_select: impl Fn(T, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    choice_button(
        button(id, current.clone()),
        current,
        label,
        selected,
        choices,
        busy,
        on_select,
    )
}

fn choice_button<T: Clone + PartialEq + 'static>(
    trigger: Button,
    current: String,
    label: String,
    selected: T,
    choices: Vec<(T, String)>,
    busy: bool,
    on_select: impl Fn(T, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on_select = Rc::new(on_select);
    trigger
        .tooltip(label.clone())
        .accessibility_label(format!("{label}: {current}"))
        .dropdown_caret(true)
        .font_weight(FontWeight::NORMAL)
        .disabled(busy)
        .accessible_menu(move |menu, _, _| {
            choices.iter().fold(menu, |menu, (value, label)| {
                let selected = *value == selected;
                let value = value.clone();
                let on_select = on_select.clone();
                menu.item(
                    PopupMenuItem::new(label.clone())
                        .checked(selected)
                        .on_click(move |_, window, cx| on_select(value.clone(), window, cx)),
                )
            })
        })
}

pub(super) fn best_of(
    event: &Tourney,
    current: i32,
    make: impl Fn(i32) -> TourneyAdmin,
    busy: bool,
    d: &DetailContext<'_>,
) -> impl IntoElement {
    let label = |value| numbered("tournaments.matches.bestOf", "count", value);
    let core = d.core.clone();
    choice_button(
        button("round-best-of", label(current)).compact().h(px(22.)),
        label(current),
        format!(
            "{} · {}",
            t("tournaments.bracket.roundBestOf"),
            t("tournaments.bracket.roundBestOfHint")
        ),
        current,
        [1, 3, 5, 7]
            .into_iter()
            .map(|value| (value, label(value)))
            .collect(),
        busy,
        {
            let choices = [1, 3, 5, 7].map(|value| (value, admin(event, make(value))));
            move |value, _, cx| {
                if let Some((_, command)) = choices.iter().find(|(bo, _)| *bo == value) {
                    core.read(cx).dispatch(command.clone());
                }
            }
        },
    )
}

pub(super) fn round_tools(
    event: &Tourney,
    (side, round): (BracketSide, i32),
    title: &str,
    best_of: i32,
    state: &TourneyState,
    d: &DetailContext<'_>,
    organiser: bool,
) -> Div {
    let colors = d.colors;
    let key = format!("{}:{round}", side.as_wire());
    let busy = !ready_write(state);
    let mut tools = actions(colors)
        .flex_nowrap()
        .gap(colors.space(1))
        .flex_none();
    if event.veto.enabled {
        if let Some((pool, source)) =
            round_pool(event, side, round, None).filter(|(pool, _)| organiser || pool.published)
        {
            let name = match source {
                PoolSource::Semis => format!("{} {}", pool.name, t("tournaments.mapblock.semis")),
                PoolSource::Default => {
                    format!("{} {}", pool.name, t("tournaments.mapblock.default"))
                }
                _ => pool.name.clone(),
            };
            let label = t_args("tournaments.mapblock.pickTitle", &[("round", title)]);
            let hint = t_args("tournaments.bracket.poolHint", &[("name", &pool.name)]);
            let source_hint = match source {
                PoolSource::Semis => Some(t("tournaments.mapblock.semisHint")),
                PoolSource::Default => Some(t("tournaments.mapblock.defaultHint")),
                _ => None,
            };
            let hint = [Some(hint), source_hint]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(
                    "
",
                );
            let pool_id = pool.id.clone();
            let maps = pool.map_ids.len();
            let core = d.core.clone();
            let ui = d.ui.clone();
            let event_id = event.id.clone();
            let player_view = d.display.player_view;
            tools = tools.child(
                // How many maps the round is played on; the pool's name never
                // fitted beside the round's and is in the hint.
                button(
                    "round-pool",
                    t_count("tournaments.bracket.poolCount", pool.map_ids.len() as i64),
                )
                .icon(crate::theme::icon("maps").size(px(14.)))
                .accessibility_label(name.clone())
                .compact()
                .h(px(26.))
                .px(px(8.))
                .text_size(px(12.))
                .tooltip(hint)
                .on_click(move |_, window, cx| {
                    let core = core.clone();
                    let ui = ui.clone();
                    let event_id = event_id.clone();
                    let pool_id = pool_id.clone();
                    let label = label.clone();
                    window.open_dialog(cx, move |dialog, window, cx| {
                        crate::controls::dialog_frame(dialog, cx)
                            .title(label.clone())
                            .width(pool_width(maps).min(window.viewport_size().width - px(32.)))
                            .child(core.read(cx).read(|state| {
                                let colors = crate::theme::tokens(cx);
                                let Some(event) = state
                                    .tourney
                                    .open_event()
                                    .filter(|event| event.id == event_id)
                                else {
                                    return div().into_any_element();
                                };
                                let Some(pool) = event.map_pools.iter().find(|pool| {
                                    pool.id == pool_id && (organiser || pool.published)
                                }) else {
                                    return div().into_any_element();
                                };
                                let visible = event.pool_maps(pool);
                                let mut display = TourneyDisplay::default();
                                display.player_view = player_view;
                                let context = DetailContext {
                                    core: &core,
                                    display: &display,
                                    ui: &ui,
                                    width: pool_width(maps) - px(48.),
                                    narrow: window.viewport_size().width < px(650.),
                                    narrow_rules: window.viewport_size().width <= px(520.),
                                    colors,
                                };
                                // Few maps are shown larger than many.
                                let columns = match (context.narrow, visible.len()) {
                                    (true, _) => 2,
                                    (false, 0..=6) => 3,
                                    _ => 4,
                                };
                                div()
                                    .id("round-pool-maps")
                                    .pr(crate::scrollbars::GUTTER)
                                    .max_h((window.viewport_size().height - px(170.)).max(px(160.)))
                                    .overflow_y_scrollbar()
                                    .child(
                                        stack(colors)
                                            .gap(px(24.))
                                            .pt(px(4.))
                                            .child(if visible.is_empty() {
                                                muted(t("tournaments.pools.empty"), colors)
                                                    .into_any_element()
                                            } else {
                                                maps::grid(
                                                    &ui.read(cx).map_grids,
                                                    &format!("round:{pool_id}"),
                                                    visible,
                                                    event,
                                                    state,
                                                    &context,
                                                    organiser,
                                                    maps::GridLook::Large(columns),
                                                )
                                            })
                                            .child(veto_order(event, pool, colors)),
                                    )
                                    .into_any_element()
                            }))
                    });
                }),
            );
        } else {
            tools = tools.child(
                button("round-pool", t("tournaments.mapblock.noMaps"))
                    .icon(crate::theme::icon("maps").size(px(14.)))
                    .compact()
                    .h(px(26.))
                    .max_w(px(94.))
                    .disabled(true)
                    .tooltip(t("tournaments.mapblock.noPools")),
            );
        }
        if organiser {
            let core = d.core.clone();
            let event_id = event.id.clone();
            let selected = event.pool_for_round(&key).map(|pool| pool.id.clone());
            let choices = event
                .map_pools
                .iter()
                .map(|pool| {
                    let bo = pool.best_of.unwrap_or(1);
                    let mut summary = t_args(
                        "tournaments.pools.summary",
                        &[
                            ("maps", &pool.map_ids.len().to_string()),
                            ("bo", &bo.to_string()),
                        ],
                    );
                    if bo != best_of {
                        summary = format!(
                            "{summary} · {}",
                            numbered("tournaments.mapblock.notBo", "bo", best_of)
                        );
                    }
                    (pool.id.clone(), format!("{} · {summary}", pool.name))
                })
                .collect::<Vec<_>>();
            let title = t_args("tournaments.mapblock.pickTitle", &[("round", title)]);
            tools = tools.child(
                crate::controls::button("round-pool-change")
                    .icon(crate::theme::icon("edit").size(px(14.)))
                    .accessibility_label(t("tournaments.mapblock.change"))
                    .tooltip(t("tournaments.mapblock.change"))
                    .compact()
                    .size(px(26.))
                    .disabled(busy)
                    .on_click(move |_, window, cx| {
                        let form = cx.new(|_| PoolPicker {
                            core: core.clone(),
                            event_id: event_id.clone(),
                            round_key: key.clone(),
                            best_of,
                            choices: choices.clone(),
                            selected: selected.clone(),
                        });
                        let title = title.clone();
                        window.open_dialog(cx, move |dialog, window, cx| {
                            crate::controls::dialog_frame(dialog, cx)
                                .title(title.clone())
                                .width(px(520.).min(window.viewport_size().width - px(32.)))
                                .child(form.clone())
                        });
                    }),
            );
        }
        return tools;
    }

    let maps_for = |key: &str| {
        event
            .round_maps
            .iter()
            .find(|maps| maps.round == key)
            .map(|maps| maps.map_ids.as_slice())
    };
    let pinned = maps_for(&key).unwrap_or_default();
    let fallback_key = format!("wb:{}", round - 1);
    let shown = if side == BracketSide::ThirdPlace && pinned.is_empty() {
        maps_for(&fallback_key).unwrap_or_default()
    } else {
        pinned
    };
    if !shown.is_empty() || organiser {
        let title = t_args("tournaments.mapblock.mapsTitle", &[("round", title)]);
        let title_hint = title.clone();
        let current = pinned.to_vec();
        let all = event
            .map_db
            .iter()
            .filter(|map| organiser || (map.published && !map.masked))
            .map(|map| (map.id.clone(), map.name.clone()))
            .collect::<Vec<_>>();
        let names = shown
            .iter()
            .map(|id| {
                all.iter()
                    .find(|(map, _)| map == id)
                    .map(|(_, name)| name.clone())
                    .unwrap_or_else(|| t("tournaments.mapblock.none"))
            })
            .collect::<Vec<_>>();
        let core = d.core.clone();
        let event_id = event.id.clone();
        // The web's `RoundMaps`: one button lists the maps, the organiser's
        // pencil edits them.
        let open = move |editing: bool, window: &mut Window, cx: &mut App| {
            let editor = cx.new(|_| MapEditor {
                title: title.clone(),
                names: names.clone(),
                core: core.clone(),
                event_id: event_id.clone(),
                side,
                round,
                best_of,
                maps: current
                    .iter()
                    .cloned()
                    .map(Some)
                    .chain(std::iter::repeat(None))
                    .take((best_of.clamp(1, 9) as usize).max(current.len()).min(9))
                    .collect(),
                all: all.clone(),
                organiser: editing,
            });
            let title = title.clone();
            window.open_dialog(cx, move |dialog, window, cx| {
                crate::controls::dialog_frame(dialog, cx)
                    .title(title.clone())
                    .width(px(520.).min(window.viewport_size().width - px(32.)))
                    .child(editor.clone())
            });
        };
        let open = Rc::new(open);
        let list = open.clone();
        tools = tools.child(
            button(
                "round-maps",
                if shown.is_empty() {
                    t("tournaments.mapblock.noMaps")
                } else {
                    t_count("tournaments.mapblock.mapCount", shown.len() as i64)
                },
            )
            .icon(crate::theme::icon("maps").size(px(14.)))
            .compact()
            .h(px(26.))
            .tooltip(if shown.is_empty() {
                t("tournaments.mapblock.noMaps")
            } else if side == BracketSide::ThirdPlace && pinned.is_empty() {
                t("tournaments.mapblock.semisHint")
            } else {
                title_hint.clone()
            })
            .disabled(shown.is_empty())
            .on_click(move |_, window, cx| list(false, window, cx)),
        );
        if organiser {
            tools = tools.child(
                crate::controls::button("round-maps-edit")
                    .icon(crate::theme::icon("edit").size(px(14.)))
                    .accessibility_label(t("tournaments.mapblock.edit"))
                    .tooltip(t("tournaments.mapblock.edit"))
                    .compact()
                    .size(px(26.))
                    .disabled(busy)
                    .on_click(move |_, window, cx| open(true, window, cx)),
            );
        }
    }
    tools
}

struct PoolPicker {
    core: Entity<Core>,
    event_id: String,
    round_key: String,
    best_of: i32,
    choices: Vec<(String, String)>,
    selected: Option<String>,
}

impl PoolPicker {
    fn save(&self, pool_id: String, window: &mut Window, cx: &mut App) {
        let valid = self.core.read(cx).read(|state| {
            ready_write(&state.tourney)
                && state.tourney.open_event().is_some_and(|event| {
                    event.id == self.event_id
                        && event.viewer.organiser
                        && (pool_id.is_empty()
                            || event.map_pools.iter().any(|pool| pool.id == pool_id))
                })
        });
        if valid {
            self.core.read(cx).dispatch(TourneyWrite::AssignPool {
                tournament_id: self.event_id.clone(),
                round_key: self.round_key.clone(),
                pool_id,
            });
            window.close_dialog(cx);
        }
    }
}

impl Render for PoolPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = crate::theme::tokens(cx).clone();
        let empty = self.choices.is_empty();
        stack(&colors)
            .child(muted(
                if empty {
                    t("tournaments.mapblock.noPoolsYet")
                } else {
                    numbered("tournaments.mapblock.pickHint", "bo", self.best_of)
                },
                &colors,
            ))
            .when(!empty, |body| {
                body.child(
                    div()
                        .id("round-pool-choices")
                        .pr(crate::scrollbars::GUTTER)
                        .max_h(px(320.))
                        .overflow_y_scrollbar()
                        .child(stack(&colors).children(self.choices.iter().enumerate().map(
                            |(index, (id, name))| {
                                let id = id.clone();
                                button(("round-pool-option", index), name.clone())
                                    .selected(self.selected.as_ref() == Some(&id))
                                    .on_click(cx.listener(move |form, _, _, cx| {
                                        form.selected = Some(id.clone());
                                        cx.notify();
                                    }))
                            },
                        ))),
                )
            })
            .child(
                actions(&colors)
                    .justify_end()
                    .child(
                        button("round-pool-cancel", t("tournaments.pools.cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .when(!empty, |row| {
                        row.child(
                            button("round-pool-default", t("tournaments.mapblock.useDefault"))
                                .on_click(cx.listener(|form, _, window, cx| {
                                    form.save(String::new(), window, cx)
                                })),
                        )
                        .child(
                            button("round-pool-save", t("tournaments.pools.save"))
                                .primary()
                                .disabled(self.selected.is_none())
                                .on_click(cx.listener(|form, _, window, cx| {
                                    if let Some(id) = form.selected.clone() {
                                        form.save(id, window, cx);
                                    }
                                })),
                        )
                    }),
            )
    }
}

fn veto_order(event: &Tourney, pool: &MapPool, colors: &Tokens) -> Div {
    let mut body =
        stack(colors).child(heading("round-veto-order", t("tournaments.vetoPlan.title")));
    if !event.veto.enabled {
        return body.child(muted(t("tournaments.vetoPlan.off"), colors));
    }
    if pool.sequence.is_empty() {
        return body.child(muted(t("tournaments.vetoPlan.noOrder"), colors));
    }
    let sides = t(match event.veto.team_a {
        VetoTeamA::LowerA => "tournaments.vetoPlan.lowerA",
        VetoTeamA::LowerB => "tournaments.vetoPlan.lowerB",
        VetoTeamA::Random => "tournaments.vetoPlan.random",
        VetoTeamA::Manual => "tournaments.vetoPlan.manual",
    });
    let mode = t(if event.veto.mode == VetoMode::Continuous {
        "tournaments.vetoPlan.continuous"
    } else {
        "tournaments.vetoPlan.upfront"
    });
    // One step after the other on a line from left to right: who does what, and
    // which game a picked map is played in. Last comes the map nobody took.
    let mut game = 0;
    let mut steps = pool
        .sequence
        .iter()
        .map(|entry| {
            let team = t(if entry.team == PoolSide::A {
                "tournaments.pools.teamA"
            } else {
                "tournaments.pools.teamB"
            });
            if entry.action == PoolAction::Ban {
                return (t("tournaments.veto.logBan"), "error-text", team, None);
            }
            game += 1;
            (t("tournaments.veto.logPick"), "ok-text", team, Some(game))
        })
        .collect::<Vec<_>>();
    steps.push((
        t("tournaments.veto.logDecider"),
        "accent",
        t("tournaments.vetoPlan.lastStanding"),
        Some(game + 1),
    ));
    let count = steps.len();
    let columns = if count <= 10 { count } else { 8 };
    let line = |from: f32, to: f32| {
        div()
            .absolute()
            .top(px(15.))
            .left(relative(from))
            .right(relative(1. - to))
            .h(px(2.))
            .bg(colors.border_strong)
    };
    let steps = steps
        .into_iter()
        .enumerate()
        .map(|(index, (action, tone, who, game))| {
            let tone = colors.color(tone);
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .items_center()
                .text_center()
                .child(
                    div()
                        .relative()
                        .w_full()
                        .flex()
                        .justify_center()
                        .when(index > 0, |rail| rail.child(line(0., 0.5)))
                        .when(index + 1 < count, |rail| rail.child(line(0.5, 1.)))
                        .child(
                            div()
                                .relative()
                                .size(px(32.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .border_2()
                                .border_color(tone)
                                .bg(colors.surface)
                                .text_size(px(13.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(tone)
                                .child((index + 1).to_string()),
                        ),
                )
                .child(
                    div()
                        .pt(px(8.))
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tone)
                        .child(action),
                )
                .child(
                    div()
                        .max_w_full()
                        .px(px(4.))
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .child(who),
                )
                .children(game.map(|game| {
                    muted(
                        t_args("tournaments.veto.game", &[("game", &game.to_string())]),
                        colors,
                    )
                    .text_size(px(12.))
                    .line_height(px(18.))
                }))
        });
    let note = |text: String| muted(text, colors).text_size(px(13.)).line_height(px(18.));
    body = body
        .child(note(sides))
        .child(
            div()
                .grid()
                .grid_cols(columns as u16)
                .gap_y(px(20.))
                .py(px(20.))
                .rounded(colors.radius("lg"))
                .border_1()
                .border_color(colors.border)
                .children(steps),
        )
        .child(note(mode));
    body
}

/// How wide the window with a round's maps is: four columns need more room
/// than three.
fn pool_width(maps: usize) -> Pixels {
    px(if maps <= 6 { 960. } else { 1120. })
}

struct MapEditor {
    title: String,
    names: Vec<String>,
    core: Entity<Core>,
    event_id: String,
    side: BracketSide,
    round: i32,
    best_of: i32,
    maps: Vec<Option<String>>,
    all: Vec<(String, String)>,
    organiser: bool,
}

impl Render for MapEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = crate::theme::tokens(cx);
        let mut body = stack(colors);
        if !self.names.is_empty() {
            body = body
                .child(heading("round-map-current", self.title.clone()))
                .children(self.names.iter().enumerate().map(|(i, name)| {
                    div().child(format!(
                        "{} · {name}",
                        numbered("tournaments.mapblock.gameLabel", "number", i as i32 + 1)
                    ))
                }));
        }
        if !self.organiser {
            return body.child(
                button("round-maps-close", t("common.close"))
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            );
        }
        if self.all.is_empty() {
            return body
                .child(muted(t("tournaments.mapblock.noDatabase"), colors))
                .child(
                    button("round-maps-close", t("tournaments.pools.cancel"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                );
        }
        let choices: Vec<_> = std::iter::once((None, t("tournaments.mapblock.none")))
            .chain(
                self.all
                    .iter()
                    .map(|(id, name)| (Some(id.clone()), name.clone())),
            )
            .collect();
        let entity = cx.entity();
        body = body.child(muted(
            numbered("tournaments.mapblock.mapsHint", "bo", self.best_of),
            colors,
        ));
        for (index, selected) in self.maps.iter().enumerate() {
            let current = choices
                .iter()
                .find(|(id, _)| id == selected)
                .map(|(_, name)| name.clone())
                .unwrap_or_else(|| t("tournaments.mapblock.none"));
            let entity = entity.clone();
            let label = numbered("tournaments.mapblock.gameLabel", "number", index as i32 + 1);
            body = body.child(
                actions(colors)
                    .child(div().flex_1().child(label.clone()))
                    .child(choice(
                        ("round-map-choice", index),
                        current,
                        label,
                        selected.clone(),
                        choices.clone(),
                        false,
                        move |id, _, cx| {
                            entity.update(cx, |form, cx| {
                                form.maps[index] = id;
                                cx.notify();
                            })
                        },
                    )),
            );
        }
        body.child(
            actions(colors)
                .justify_end()
                .child(
                    button("round-map-cancel", t("tournaments.pools.cancel"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .child(
                    button("round-map-save", t("tournaments.mapblock.saveMaps"))
                        .primary()
                        .on_click(cx.listener(|this, _, window, cx| {
                            let current = this.core.read(cx).read(|state| {
                                state.tourney.pending.is_none()
                                    && state.tourney.open_event().is_some_and(|event| {
                                        event.id == this.event_id && event.viewer.organiser
                                    })
                            });
                            if current {
                                this.core.read(cx).dispatch(TourneyWrite::Administer {
                                    tournament_id: this.event_id.clone(),
                                    change: TourneyAdmin::SetMaps {
                                        bracket: this.side,
                                        round: this.round,
                                        map_ids: this.maps.iter().flatten().cloned().collect(),
                                    },
                                });
                                window.close_dialog(cx);
                            }
                        })),
                ),
        )
    }
}
