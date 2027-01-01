use std::cmp::Reverse;
use std::ops::Range;
use std::rc::Rc;

use faf_domain::state::tourney::{Tourney, TourneyPlayer, TourneyState};
use faf_domain::state::PlayerSummary;
use gpui_kit::base::actions::Confirm;
use gpui_kit::base::Popover;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::https_url;
use crate::core::Core;
use crate::i18n::{t, t_args};
use crate::theme::{icon, tokens, Tokens};
use crate::views::leaderboard::player_card;
use crate::views::player_menu::PlayerMenu;

const ROW_HEIGHT: f32 = 44.;
const NA: &str = "–";

/// A player's display name, small FAF avatar, and headline rating.
pub fn player_chip(
    player: &PlayerSummary,
    override_name: Option<&str>,
    hold_avatar: bool,
    colors: &Tokens,
) -> Div {
    chip(
        player,
        override_name,
        Look {
            avatar: true,
            hold_avatar,
            rating: true,
        },
        colors,
    )
}

/// What stands beside a name.
#[derive(Clone, Copy)]
struct Look {
    avatar: bool,
    /// Keep the avatar's place for an account without one.
    hold_avatar: bool,
    rating: bool,
}

/// An account's avatar, or its empty place.
pub fn avatar_slot(player: Option<&PlayerSummary>, colors: &Tokens) -> Div {
    div()
        .w(px(40.))
        .h(px(20.))
        .flex_none()
        .rounded(colors.radius("sm"))
        .overflow_hidden()
        .when_some(
            player.and_then(|player| https_url(&player.avatar_url)),
            |slot, url| {
                slot.child(
                    crate::http::pictures::img(url)
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
            },
        )
}

/// An account's rating in a column of its own, so that ratings in a list stand
/// under each other whatever the names before them.
pub fn rating_cell(player: Option<&PlayerSummary>, colors: &Tokens) -> Div {
    div()
        .w(px(34.))
        .flex_none()
        .text_right()
        .text_size(px(11.))
        .font_weight(FontWeight::NORMAL)
        .text_color(colors.muted)
        .children(
            player
                .and_then(PlayerSummary::headline_rating)
                .map(|rating| rating.to_string()),
        )
}

fn chip(player: &PlayerSummary, override_name: Option<&str>, look: Look, colors: &Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .gap(colors.space(2))
        .min_w_0()
        .when(
            look.avatar && (look.hold_avatar || !player.avatar_url.is_empty()),
            |chip| chip.child(avatar_slot(Some(player), colors)),
        )
        .child(
            div()
                .truncate()
                .child(override_name.unwrap_or(&player.login).to_owned()),
        )
        .when_some(
            player.headline_rating().filter(|_| look.rating),
            |chip, rating| {
                chip.child(
                    div()
                        .id(SharedString::from(format!(
                            "player-chip-rating-{}",
                            player.login
                        )))
                        .tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(t(
                                "tournaments.entrants.rating",
                            ))
                            .build(window, cx)
                        })
                        .flex_none()
                        .text_size(px(11.))
                        .text_color(colors.muted)
                        .child(rating.to_string()),
                )
            },
        )
}

/// An entrant's on-event label. Open the account by ID when known and fall
/// back to its login for older entries.
pub fn entrant_name(
    id: impl Into<ElementId>,
    name: &str,
    faf_id: Option<i32>,
    profile: Option<&PlayerSummary>,
    core: &Entity<Core>,
    cx: &App,
) -> AnyElement {
    let look = Look {
        avatar: true,
        hold_avatar: true,
        rating: true,
    };
    entrant(id.into(), name, faf_id, profile, look, core, cx)
}

/// [`entrant_name`] in a list with a rating column: the avatars stay in line
/// and the rating is not said twice.
pub fn entrant_name_unrated(
    id: impl Into<ElementId>,
    name: &str,
    faf_id: Option<i32>,
    profile: Option<&PlayerSummary>,
    core: &Entity<Core>,
    cx: &App,
) -> AnyElement {
    let look = Look {
        avatar: true,
        hold_avatar: true,
        rating: false,
    };
    entrant(id.into(), name, faf_id, profile, look, core, cx)
}

/// The name and nothing else, where the row draws the avatar and the rating
/// in places of their own.
pub fn entrant_name_only(
    id: impl Into<ElementId>,
    name: &str,
    faf_id: Option<i32>,
    profile: Option<&PlayerSummary>,
    core: &Entity<Core>,
    cx: &App,
) -> AnyElement {
    let look = Look {
        avatar: false,
        hold_avatar: false,
        rating: false,
    };
    entrant(id.into(), name, faf_id, profile, look, core, cx)
}

fn entrant(
    id: ElementId,
    name: &str,
    faf_id: Option<i32>,
    profile: Option<&PlayerSummary>,
    look: Look,
    core: &Entity<Core>,
    cx: &App,
) -> AnyElement {
    let target = PlayerTarget {
        name: profile
            .map_or(name, |player| player.login.as_str())
            .to_owned(),
        id: faf_id.or(profile.map(|player| player.id)),
        core: core.clone(),
    };
    let label = t_args("tournaments.entrants.openCard", &[("name", name)]);
    let child = profile.map_or_else(
        || div().truncate().child(name.to_owned()),
        |player| chip(player, Some(name), look, tokens(cx)),
    );
    EntrantName {
        id,
        target,
        label,
        child,
    }
    .into_any_element()
}

#[derive(IntoElement)]
struct EntrantName {
    id: ElementId,
    target: PlayerTarget,
    label: String,
    child: Div,
}

struct EntrantMenu {
    trigger: FocusHandle,
    menu: Option<Entity<PopupMenu>>,
    _dismiss: Option<Subscription>,
}

impl EntrantMenu {
    fn show(&mut self, target: &PlayerTarget, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_some() {
            return;
        }
        let trigger = self.trigger.clone();
        let menu = PopupMenu::build(window, cx, |menu, _, cx| {
            target.menu(menu.action_context(trigger), cx)
        });
        self._dismiss =
            Some(
                cx.subscribe_in(&menu, window, |state, _, _: &DismissEvent, _, cx| {
                    state.close();
                    cx.notify();
                }),
            );
        self.menu = Some(menu);
        cx.notify();
    }

    fn close(&mut self) {
        self.menu = None;
        self._dismiss = None;
    }
}

impl RenderOnce for EntrantName {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| EntrantMenu {
            trigger: cx.focus_handle(),
            menu: None,
            _dismiss: None,
        });
        let menu = state.read(cx).menu.clone();
        let trigger = state.read(cx).trigger.clone();
        let colors = tokens(cx);
        let hover = colors.surface_hover;
        let ring = colors.accent;
        let radius = colors.radius("sm");
        let click_target = self.target.clone();
        let keyboard_target = self.target.clone();
        let a11y_target = self.target.clone();
        let key_state = state.clone();
        let key_target = self.target.clone();
        let popup = Popover::new(self.id.clone())
            .mouse_button(MouseButton::Right)
            .open(menu.is_some())
            .min_w_0()
            .on_open_change(move |open, window, cx| {
                state.update(cx, |state, cx| {
                    if *open {
                        state.show(&self.target, window, cx);
                        if let Some(menu) = &state.menu {
                            menu.focus_handle(cx).focus(window, cx);
                        }
                    } else {
                        state.close();
                        cx.notify();
                    }
                });
            })
            .trigger_with(move |menu_open, _, _| {
                div()
                    .id("entrant-name")
                    .role(Role::Button)
                    .aria_label(self.label)
                    .track_focus(&trigger)
                    .tab_index(0)
                    .cursor_pointer()
                    .min_w_0()
                    .border_1()
                    .border_color(ring.opacity(0.))
                    .rounded(radius)
                    .when(menu_open, |trigger| trigger.bg(hover))
                    .hover(move |style| style.bg(hover))
                    .focus_visible(move |style| style.border_color(ring))
                    .active(move |style| style.bg(hover))
                    .on_click(move |_, window, cx| {
                        click_target.open(window, cx);
                        cx.stop_propagation();
                    })
                    .on_action(move |_: &Confirm, window, cx| {
                        keyboard_target.open(window, cx);
                        cx.stop_propagation();
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let key = &event.keystroke;
                        if matches!(key.key.as_str(), "context-menu" | "menu")
                            || (key.key == "f10" && key.modifiers.shift)
                        {
                            key_state.update(cx, |state, cx| state.show(&key_target, window, cx));
                            cx.stop_propagation();
                        }
                    })
                    .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                        a11y_target.open(window, cx);
                    })
                    .child(self.child)
                    .into_any_element()
            });
        if let Some(menu) = menu {
            popup
                .track_focus(&menu.focus_handle(cx))
                .content(move |_, _, _| menu)
        } else {
            popup
        }
    }
}

#[derive(Clone)]
struct PlayerTarget {
    name: String,
    id: Option<i32>,
    core: Entity<Core>,
}

impl PlayerTarget {
    fn open(&self, window: &mut Window, cx: &mut App) {
        player_card::open(&self.core, self.id, self.name.clone(), None, window, cx);
    }

    fn menu(&self, menu: PopupMenu, cx: &App) -> PopupMenu {
        PlayerMenu::new(&self.core, self.name.clone())
            .id(self.id)
            .build(menu, cx)
    }
}

type RowAction = Rc<dyn Fn(&TourneyPlayer, &mut Window, &mut App) -> AnyElement>;

/// A trailing per-player control, for example the draft's Pick button.
pub struct PlayerTableAction {
    pub heading: String,
    pub render: RowAction,
}

/// Virtual entrant table shared by Players and Teams.
pub struct PlayerTable<'a> {
    pub event: &'a Tourney,
    pub state: &'a TourneyState,
    pub players: Vec<&'a TourneyPlayer>,
    pub show_team: bool,
    pub show_standing: bool,
    pub action: Option<PlayerTableAction>,
}

#[derive(Clone, Copy)]
enum Column {
    Rank,
    Player,
    Discord,
    Rating,
    Team,
    Standing,
    Action,
}

impl Column {
    fn label(self) -> &'static str {
        match self {
            Self::Rank => "tournaments.entrants.rank",
            Self::Player => "tournaments.entrants.player",
            Self::Discord => "tournaments.entrants.discord",
            Self::Rating => "tournaments.entrants.ratingColumn",
            Self::Team => "tournaments.entrants.team",
            Self::Standing => "tournaments.entrants.standing",
            Self::Action => "",
        }
    }

    /// As wide as its longest entry, give or take: a row then shares out what is
    /// left evenly between its columns, and no two are further apart than others.
    fn width(self, rows: &[RosterRow]) -> Pixels {
        let text = |text: &str| text.chars().count() as f32 * 7.4;
        let longest = |of: &dyn Fn(&RosterRow) -> f32| rows.iter().map(of).fold(0., f32::max);
        let content: f32 = match self {
            Self::Rank => 24.,
            Self::Rating => longest(&|row| {
                let capped = row.player.rating_actual.is_some()
                    && row.player.rating_actual != row.player.rating;
                if capped {
                    84.
                } else {
                    34.
                }
            }),
            Self::Action => 64.,
            Self::Player => longest(&|row| {
                let player = &row.player;
                let marks = [player.pending, player.late, player.manual]
                    .into_iter()
                    .filter(|mark| *mark)
                    .count() as f32;
                let note = if player.note.is_empty() {
                    0.
                } else {
                    text(&player.note) + 18.
                };
                56. + text(&player.name) + note + marks * 64.
            })
            .min(340.),
            Self::Team => longest(&|row| row.team.as_deref().map_or(20., text)).min(260.),
            Self::Discord => longest(&|row| text(&row.player.discord) + 20.).min(220.),
            Self::Standing => longest(&|row| {
                let seed = if row.seed.is_some() { 56. } else { 0. };
                let checked = if row.checked_in { 92. } else { 0. };
                let place = if row.place.is_some() { 76. } else { 0. };
                seed + checked + place
            }),
        };
        px(content.max(text(&t(self.label()))) + 16.)
    }
}

/// The cells of one row: the rank, and the rest spread over the row with the
/// same space between any two.
fn cells<E: IntoElement>(
    columns: &[(Column, Pixels)],
    mut cell: impl FnMut(usize, Column, Div) -> E,
) -> Div {
    let mut made = columns.iter().enumerate().map(|(index, &(column, width))| {
        cell(index, column, div().w(width).min_w_0().overflow_hidden()).into_any_element()
    });
    let rank = made.next();
    div().flex().w_full().items_center().children(rank).child(
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .justify_between()
            .children(made),
    )
}

struct RosterRow {
    player: TourneyPlayer,
    profile: Option<PlayerSummary>,
    team: Option<String>,
    seed: Option<i32>,
    checked_in: bool,
    place: Option<i32>,
    own_team: bool,
}

impl PlayerTable<'_> {
    /// Keep the scroll viewport bounded and create only the rows GPUI draws.
    pub fn render(
        mut self,
        id: impl Into<SharedString>,
        max_height: Pixels,
        core: &Entity<Core>,
        cx: &App,
    ) -> AnyElement {
        let id = id.into();
        let colors = tokens(cx);
        let mut columns = vec![Column::Rank, Column::Player];
        if self.players.iter().any(|player| !player.discord.is_empty()) {
            columns.push(Column::Discord);
        }
        columns.push(Column::Rating);
        if self.show_team {
            columns.push(Column::Team);
        }
        if self.show_standing {
            columns.push(Column::Standing);
        }
        if self.action.is_some() {
            columns.push(Column::Action);
        }
        self.players.sort_by_key(|player| Reverse(player.rating));
        let teams_by_id: std::collections::HashMap<
            &str,
            (&faf_domain::state::tourney::TourneyTeam, String),
        > = self
            .event
            .teams
            .iter()
            .map(|team| {
                let name = team.display_name(&self.event.players);
                let label = if name.is_empty() {
                    team.id.clone()
                } else {
                    name
                };
                (team.id.as_str(), (team, label))
            })
            .collect();
        let rows: Vec<_> = self
            .players
            .into_iter()
            .map(|player| {
                let team_entry = player.team_id.as_deref().and_then(|id| teams_by_id.get(id));
                let team = team_entry.map(|(team, _)| *team);
                RosterRow {
                    player: player.clone(),
                    profile: self.state.profile_of(player).cloned(),
                    team: team_entry.map(|(_, label)| label.clone()),
                    seed: team.and_then(|team| (team.seed > 0).then_some(team.seed)),
                    checked_in: team.is_some_and(|team| team.checked_in),
                    place: team.and_then(|team| team.final_rank),
                    own_team: team.is_some_and(|team| {
                        self.event.viewer.member_team_id.as_deref() == Some(team.id.as_str())
                    }),
                }
            })
            .collect();
        let columns: Vec<_> = columns
            .into_iter()
            .map(|column| (column, column.width(&rows)))
            .collect();
        let core = core.clone();
        let len = rows.len();
        // Rows end before the scrollbar, so their rules never run through it.
        let scrolls = px(ROW_HEIGHT * len as f32) > max_height;
        let header = div()
            .flex()
            .items_start()
            .h(px(26.))
            .when(scrolls, |header| header.pr(crate::scrollbars::GUTTER))
            .id("roster-head")
            .role(Role::Row)
            .border_b_1()
            .border_color(colors.border)
            .child(cells(&columns, |index, column, cell| {
                let label = if matches!(column, Column::Action) {
                    self.action
                        .as_ref()
                        .map_or_else(String::new, |action| action.heading.clone())
                } else {
                    t(column.label())
                };
                cell.px(colors.space(2))
                    .truncate()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .font_weight(FontWeight::SEMIBOLD)
                    .id(("roster-column", index))
                    .role(Role::ColumnHeader)
                    .aria_label(label.clone())
                    .child(label)
            }));
        let action = self.action;
        let list = crate::scrollbars::uniform(
            uniform_list(
                "roster-rows",
                len,
                move |range: Range<usize>, window, cx| {
                    range
                        .map(|index| {
                            rows[index].render(index, &columns, action.as_ref(), &core, window, cx)
                        })
                        .collect::<Vec<_>>()
                },
            )
            .w_full()
            .h(px(ROW_HEIGHT * len as f32).min(max_height)),
            None,
        );
        let list = if scrolls { list.with_gutter() } else { list };
        div()
            .id(id)
            .role(Role::Table)
            .flex()
            .flex_col()
            .min_w_0()
            .text_size(px(13.))
            .child(header)
            .child(list)
            .into_any_element()
    }
}

impl RosterRow {
    fn render(
        &self,
        rank: usize,
        columns: &[(Column, Pixels)],
        action: Option<&PlayerTableAction>,
        core: &Entity<Core>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let palette = tokens(cx).clone();
        let target = PlayerTarget {
            core: core.clone(),
            id: self.player.faf_id,
            name: self
                .profile
                .as_ref()
                .map_or(&self.player.name, |player| &player.login)
                .clone(),
        };
        div()
            .id(("roster-row", rank))
            .role(Role::Row)
            .w_full()
            .flex()
            .items_center()
            .h(px(ROW_HEIGHT))
            .when(rank > 0, |row| {
                row.border_t_1().border_color(palette.border.opacity(0.6))
            })
            .when(self.own_team, |row| row.bg(palette.surface_raised))
            .child(cells(columns, |index, column, cell| {
                let content = match column {
                    Column::Rank => div()
                        .text_color(palette.muted)
                        .child((rank + 1).to_string())
                        .into_any_element(),
                    Column::Player => self.identity(core, cx).into_any_element(),
                    Column::Discord => div()
                        .flex()
                        .items_center()
                        .gap(palette.space(1))
                        .min_w_0()
                        .text_color(palette.muted)
                        .when(!self.player.discord.is_empty(), |cell| {
                            cell.child(icon("discord").size(px(13.)))
                        })
                        .child(div().truncate().child(if self.player.discord.is_empty() {
                            NA.to_owned()
                        } else {
                            self.player.discord.clone()
                        }))
                        .into_any_element(),
                    Column::Rating => self.rating_cell(&palette).into_any_element(),
                    Column::Team => div()
                        .text_color(palette.muted)
                        .truncate()
                        .child(self.team.clone().unwrap_or_else(|| NA.to_owned()))
                        .into_any_element(),
                    Column::Standing => self.standing(&palette).into_any_element(),
                    Column::Action => action.map_or_else(
                        || div().into_any_element(),
                        |action| (action.render)(&self.player, window, cx),
                    ),
                };
                cell.px(palette.space(2))
                    .id(("roster-cell", index))
                    .role(Role::Cell)
                    .child(content)
            }))
            .context_menu(move |menu, _, cx| target.menu(menu, cx))
            .into_any_element()
    }

    /// The tournament's own rating, which decides seeding, with the account's
    /// actual rating beside it where the event capped it.
    fn rating_cell(&self, palette: &Tokens) -> Stateful<Div> {
        let hint = |key: &'static str| {
            move |window: &mut Window, cx: &mut App| {
                gpui_kit::component::tooltip::Tooltip::new(t(key)).build(window, cx)
            }
        };
        let cell = div()
            .id(SharedString::from(format!(
                "roster-rating-{}",
                self.player.id
            )))
            .flex()
            .gap(palette.space(1));
        match (self.player.rating, self.player.rating_actual) {
            (Some(rating), actual) => cell
                .tooltip(hint("tournaments.entrants.rating"))
                .child(rating.to_string())
                .children(actual.filter(|actual| *actual != rating).map(|actual| {
                    div()
                        .id(SharedString::from(format!(
                            "roster-rating-actual-{}",
                            self.player.id
                        )))
                        .text_color(palette.muted)
                        .child(format!("({actual})"))
                        .tooltip(hint("tournaments.entrants.capped"))
                })),
            _ => cell.text_color(palette.muted).child(NA),
        }
    }

    fn identity(&self, core: &Entity<Core>, cx: &App) -> Div {
        let colors = tokens(cx);
        div()
            .flex()
            .items_center()
            .gap(colors.space(1))
            .min_w_0()
            .font_weight(FontWeight::MEDIUM)
            .child(entrant_name_unrated(
                SharedString::from(format!("roster-entrant-{}", self.player.id)),
                &self.player.name,
                self.player.faf_id,
                self.profile.as_ref(),
                core,
                cx,
            ))
            .when(!self.player.note.is_empty(), |row| {
                row.child(
                    div()
                        .truncate()
                        .text_color(colors.muted)
                        .child(format!("({})", self.player.note)),
                )
            })
            .when(self.player.pending, |row| {
                row.child(badge(
                    t("tournaments.entrants.pending"),
                    colors.warn,
                    colors,
                ))
            })
            .when(self.player.late, |row| {
                row.child(badge(t("tournaments.entrants.late"), colors.muted, colors))
            })
            .when(self.player.manual, |row| {
                row.child(
                    badge(t("tournaments.entrants.manualShort"), colors.muted, colors)
                        .id("manual-entrant")
                        .aria_label(t("tournaments.entrants.manual")),
                )
            })
    }

    fn standing(&self, colors: &Tokens) -> Div {
        div()
            .flex()
            .items_center()
            .gap(colors.space(1))
            .when_some(self.seed, |cell, seed| {
                cell.child(div().text_color(colors.muted).truncate().child(t_args(
                    "tournaments.entrants.seed",
                    &[("seed", &seed.to_string())],
                )))
            })
            .when(self.checked_in, |cell| {
                cell.child(badge(
                    t("tournaments.entrants.checkedIn"),
                    colors.ok,
                    colors,
                ))
            })
            .when_some(self.place, |cell, place| {
                cell.child(badge(
                    t_args(
                        "tournaments.entrants.finalRank",
                        &[("rank", &place.to_string())],
                    ),
                    colors.muted,
                    colors,
                ))
            })
    }
}

fn badge(label: String, ink: Hsla, colors: &Tokens) -> Div {
    div()
        .px(colors.space(1))
        .rounded(colors.radius("pill"))
        .bg(colors.surface_raised)
        .text_color(ink)
        .text_size(px(11.))
        .truncate()
        .child(label)
}
