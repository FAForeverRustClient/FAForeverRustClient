mod entrants;
mod form;
mod images;
mod lifecycle;
mod maps;
mod people;
mod settings;

use std::cell::RefCell;
use std::collections::HashMap;

use crate::controls::Button;
use faf_domain::state::tourney::{
    Tourney, TourneyAdmin, TourneyState, TourneyStatus, TourneyWrite,
};
use faf_domain::state::MapsState;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{Disableable, IconName, Selectable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::presentation::team_name;
use crate::core::Core;
use crate::i18n::{t, t_args};
use crate::theme::{tokens, Tokens};

use super::{event_frame::sections::DetailUi, shared, TournamentsView};
use form::{Dialog, Form};

pub(super) use settings::open_create;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::views::tournaments) enum Group {
    #[default]
    Home,
    Settings,
    Entrants,
    Teams,
    Maps,
    Organisers,
    Series,
    Bans,
    Chat,
}

impl Group {
    fn label(self) -> &'static str {
        match self {
            Self::Home => "tournaments.manage.back",
            Self::Settings => "tournaments.manage.settings",
            Self::Entrants => "tournaments.manage.entrants",
            Self::Teams => "tournaments.manage.teams",
            Self::Maps => "tournaments.manage.maps",
            Self::Organisers => "tournaments.manage.organisers",
            Self::Series => "tournaments.manage.series",
            Self::Bans => "tournaments.manage.bans",
            Self::Chat => "tournaments.manage.mutes",
        }
    }
}

pub(in crate::views::tournaments) fn render(
    event: &Tourney,
    state: &TourneyState,
    maps: &MapsState,
    core: &Entity<Core>,
    ui: &Entity<DetailUi>,
    cx: &Context<TournamentsView>,
) -> Div {
    let colors = tokens(cx);
    let ui_state = ui.read(cx);
    let panel = Manage {
        event,
        state,
        maps,
        core,
        colors,
        cx,
        lists: Some(&ui_state.manage_lists),
    };
    let group = ui_state.manage;
    let groups = [
        Group::Settings,
        Group::Entrants,
        Group::Teams,
        Group::Maps,
        Group::Organisers,
        Group::Series,
        Group::Bans,
        Group::Chat,
    ];
    let available = |group| match group {
        Group::Teams => event.may_shuffle_teams() && !event.teams.is_empty(),
        Group::Chat => !event.chat_mutes.is_empty(),
        _ => true,
    };
    let change_group = |target: Group| {
        let ui = ui.clone();
        let owner = cx.weak_entity();
        let settings = (target == Group::Settings).then(|| settings::edit_dialog(&panel));
        let format = (target == Group::Settings && event.may_edit_format())
            .then(|| settings::format::edit_dialog(&panel));
        let add = (target == Group::Entrants && event.status == TourneyStatus::Signup)
            .then(|| entrants::entry_dialog(&panel, false));
        let invite = (target == Group::Entrants).then(|| entrants::entry_dialog(&panel, true));
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            ui.update(cx, |ui, cx| {
                ui.manage = target;
                let mut open = |make: &dyn Fn() -> Dialog| make().inline(window, cx);
                ui.manage_lists.forms = GroupForms {
                    settings: settings.as_ref().map(|build| open(build)),
                    format: format.as_ref().map(|build| open(build)),
                    add: add.as_ref().map(|build| open(build)),
                    invite: invite.as_ref().map(|build| open(build)),
                };
            });
            let _ = owner.update(cx, |view, cx| {
                view.open_manage_group(cx);
            });
        }
    };
    if group != Group::Home && available(group) {
        let content = match group {
            Group::Settings => settings::render(&panel),
            Group::Entrants => entrants::render(&panel),
            Group::Teams => entrants::teams(&panel),
            Group::Maps => maps::render(&panel),
            Group::Organisers => people::organisers(&panel),
            Group::Series => people::series(&panel),
            Group::Bans => people::bans(&panel),
            Group::Chat => people::chat(&panel),
            Group::Home => unreachable!(),
        };
        return stack(colors)
            .child(
                actions(colors).child(
                    // `.tournament-back`
                    crate::controls::button(Group::Home.label())
                        .h(px(28.))
                        .px(px(12.))
                        .rounded(colors.radius("sm"))
                        .icon(crate::theme::icon("close").size(px(14.)))
                        .label(t(Group::Home.label()))
                        .text_size(px(12.))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(colors.muted)
                        .on_click(change_group(Group::Home)),
                ),
            )
            .child(content);
    }
    let shown: Vec<Group> = groups
        .into_iter()
        .filter(|group| available(*group))
        .collect();
    let odd = shown.len() % 2 == 1;
    let tiles = tile_grid(colors)
        .children(shown.into_iter().map(|group| {
            let note = match group {
                Group::Entrants => Some(("tournaments.manage.playersNote", event.players.len())),
                Group::Maps => Some(("tournaments.manage.mapsNote", event.map_db.len())),
                Group::Bans if !event.bans.is_empty() => {
                    Some(("tournaments.manage.bansNote", event.bans.len()))
                }
                Group::Chat => Some(("tournaments.manage.chatNote", event.chat_mutes.len())),
                _ => None,
            };
            let label = t(group.label());
            tile_column(
                crate::controls::button(group.label())
                    .accessibility_label(label.clone())
                    .h(px(48.))
                    .px(colors.space(4))
                    .bg(colors.surface_raised)
                    .border_color(colors.border)
                    .rounded(colors.radius("md"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .w_full()
                            .gap(colors.space(3))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(label.to_uppercase()),
                            )
                            .children(note.map(|(key, count)| {
                                muted(t_args(key, &[("count", &count.to_string())]), colors)
                            }))
                            .child(crate::theme::icon("chevronRight").size(px(16.))),
                    )
                    .on_click(change_group(group)),
            )
        }))
        // An odd last tile keeps its half of the row.
        .when(odd, |tiles| tiles.child(tile_column(div())));
    let notes_ui = ui.clone();
    let owner = cx.weak_entity();
    let show_notes = ui.read(cx).manage_notes;
    stack(colors)
        .child(
            tiles
                .id("tournaments.section.manage")
                .role(Role::Group)
                .aria_label(t("tournaments.section.manage")),
        )
        .child(lifecycle::render(&panel))
        .child(
            surface(colors)
                .child(
                    actions(colors).child(
                        button("organiser-notes", t("tournaments.notes.title"))
                            .toggled(show_notes)
                            .selected(show_notes)
                            .icon(if show_notes {
                                IconName::ChevronUp
                            } else {
                                IconName::ChevronDown
                            })
                            .on_click(move |_, _, cx| {
                                notes_ui.update(cx, |ui, _| ui.manage_notes = !show_notes);
                                let _ = owner.update(cx, |_, cx| cx.notify());
                            }),
                    ),
                )
                .when(show_notes, |card| {
                    card.children(
                        [
                            "tournaments.notes.maps",
                            "tournaments.notes.bestOf",
                            "tournaments.notes.news",
                            "tournaments.notes.running",
                            "tournaments.notes.corrections",
                        ]
                        .map(|key| muted(t(key), colors)),
                    )
                }),
        )
}

/// Built while the state's read lock is held, so nothing drawn from here may
/// read the state again through `core`: a second read waits behind a writer
/// that is itself waiting for the first one.
pub(super) struct Manage<'a> {
    event: &'a Tourney,
    state: &'a TourneyState,
    maps: &'a MapsState,
    core: &'a Entity<Core>,
    colors: &'a Tokens,
    cx: &'a App,
    lists: Option<&'a Lists>,
}

#[derive(Default)]
pub(in crate::views::tournaments) struct Lists {
    rows: RefCell<HashMap<&'static str, (Vec<String>, ListState)>>,
    forms: GroupForms,
}

#[derive(Default)]
struct GroupForms {
    settings: Option<Entity<Form>>,
    format: Option<Entity<Form>>,
    add: Option<Entity<Form>>,
    invite: Option<Entity<Form>>,
}

impl Manage<'_> {
    fn busy(&self) -> bool {
        self.state.pending.is_some()
    }

    fn admin(&self, change: TourneyAdmin) -> TourneyWrite {
        admin(self.event.id.clone(), change)
    }

    fn write(&self, key: &str, command: TourneyWrite) -> Button {
        self.write_named(key, t(key), command)
    }

    fn write_named(
        &self,
        id: impl Into<SharedString>,
        label: String,
        command: TourneyWrite,
    ) -> Button {
        let core = self.core.clone();
        button(id.into(), label)
            .disabled(self.busy())
            .on_click(move |_, _, cx| {
                if !core.read(cx).read(|state| state.tourney.pending.is_some()) {
                    core.read(cx).dispatch(command.clone());
                }
            })
    }

    fn confirm(&self, key: &str, question: String, command: TourneyWrite, danger: bool) -> Button {
        let core = self.core.clone();
        button(SharedString::from(key.to_owned()), t(key))
            .disabled(self.busy())
            .when(danger, |button| button.danger())
            .on_click(move |_, window, cx| {
                let core = core.clone();
                let command = command.clone();
                shared::ask_confirm(question.clone(), danger, window, cx, move |_, cx| {
                    if !core.read(cx).read(|state| state.tourney.pending.is_some()) {
                        core.read(cx).dispatch(command.clone());
                    }
                });
            })
    }

    fn open(&self, key: &str, dialog: impl Fn(&mut Window, &mut App) + 'static) -> Button {
        self.open_named(key.to_owned(), t(key), dialog)
    }

    fn open_named(
        &self,
        id: String,
        label: String,
        dialog: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Button {
        button(SharedString::from(id), label)
            .disabled(self.busy())
            .on_click(move |_, window, cx| dialog(window, cx))
    }

    fn dialog_button(&self, key: &str, make: impl Fn() -> Dialog + 'static) -> Button {
        self.open(key, move |window, cx| make().open(window, cx))
    }

    fn rows(
        &self,
        key: &'static str,
        ids: Vec<String>,
        render: impl Fn(&Manage<'_>, &str) -> Option<AnyElement> + 'static,
    ) -> Div {
        let Some(lists) = self.lists.filter(|_| ids.len() > 8) else {
            return div().children(ids.into_iter().filter_map(|id| render(self, &id)));
        };
        let mut lists = lists.rows.borrow_mut();
        let (previous, items) = lists
            .entry(key)
            .or_insert_with(|| (Vec::new(), ListState::new(0, ListAlignment::Top, px(160.))));
        if previous != &ids {
            let head = previous
                .iter()
                .zip(&ids)
                .take_while(|(old, new)| old == new)
                .count();
            let tail = previous[head..]
                .iter()
                .rev()
                .zip(ids[head..].iter().rev())
                .take_while(|(old, new)| old == new)
                .count();
            items.splice(head..previous.len() - tail, ids.len() - head - tail);
            previous.clone_from(&ids);
        }
        let core = self.core.clone();
        let tournament_id = self.event.id.clone();
        div().child(crate::scrollbars::variable(
            items.clone(),
            list(items.clone(), move |index, _, cx| {
                let core = &core;
                core.read(cx)
                    .read(|app| {
                        let state = &app.tourney;
                        let event = state
                            .open_event()
                            .filter(|event| event.id == tournament_id)?;
                        let panel = Manage {
                            event,
                            state,
                            maps: &app.maps,
                            core,
                            colors: tokens(cx),
                            cx,
                            lists: None,
                        };
                        render(&panel, ids.get(index)?)
                    })
                    .unwrap_or_else(|| div().into_any_element())
            })
            .h(px(390.)),
        ))
    }
}

fn admin(tournament_id: String, change: TourneyAdmin) -> TourneyWrite {
    TourneyWrite::Administer {
        tournament_id,
        change,
    }
}

fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    crate::controls::button(id)
        .h(px(32.))
        .px(px(12.))
        .label(label)
}

fn stack(colors: &Tokens) -> Div {
    div().flex().flex_col().min_w_0().gap(colors.space(3))
}

fn actions(colors: &Tokens) -> Div {
    div().flex().flex_wrap().items_center().gap(colors.space(2))
}

fn tile_grid(colors: &Tokens) -> Div {
    div().flex().flex_wrap().gap(colors.space(3))
}

fn tile_column(tile: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_basis(px(320.))
        .flex_grow(1.)
        .min_w_0()
        .max_w_full()
        .child(tile)
}

fn muted(label: impl Into<SharedString>, colors: &Tokens) -> Div {
    div().text_color(colors.muted).child(label.into())
}

fn card(key: &'static str, colors: &Tokens) -> Div {
    let title = t(key);
    surface(colors).child(
        div()
            .id(key)
            .role(Role::Heading)
            .aria_level(3)
            .aria_label(title.clone())
            .pb(colors.space(2))
            .border_b_1()
            .border_color(colors.border)
            .text_size(px(12.))
            .text_color(colors.muted)
            .font_weight(FontWeight::SEMIBOLD)
            .child(title.to_uppercase()),
    )
}

/// A heading inside a card, as the web's plain `h5` and `h6`.
fn subheading(key: &'static str, colors: &Tokens) -> Stateful<Div> {
    let title = t(key);
    div()
        .id(key)
        .role(Role::Heading)
        .aria_level(4)
        .aria_label(title.clone())
        .text_size(px(12.))
        .text_color(colors.text)
        .font_weight(FontWeight::SEMIBOLD)
        .child(title)
}

fn surface(colors: &Tokens) -> Div {
    stack(colors)
        .pt(colors.space(3))
        .px(colors.space(4))
        .pb(colors.space(4))
        .bg(colors.surface_raised)
        .border_1()
        .border_color(colors.border)
        .rounded(colors.radius("md"))
}

fn row(colors: &Tokens, name: impl Into<SharedString>) -> Div {
    actions(colors)
        .py(colors.space(2))
        .border_b_1()
        .border_color(colors.border)
        .child(div().flex_1().min_w_0().child(name.into()))
}

fn is_full_bracket(count: usize) -> bool {
    count >= 4 && count.is_power_of_two()
}
