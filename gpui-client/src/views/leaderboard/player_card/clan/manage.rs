//! Clan management on your own card's Clan tab, a port of
//! `ui/src/features/player-card/ClanManagement.tsx`: founding or joining a
//! clan, and for its leader editing it, inviting, handing over, removing and
//! closing it down; plus leaving, drawn among the clan's header actions.
//!
//! Which controls are drawn comes from `identity.is_leader`. That is not a
//! permission: the server answers 403 whatever this file believes.
//! Confirmations happen in place rather than in a dialog, because the card is
//! already one.

use std::time::Duration;

use faf_domain::state::{
    ClanAction, ClanActionStatus, ClanCommand, ClanDraft, ClanDraftProblem, ClanState, ClanStatus,
    MAX_CLAN_TAG,
};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{Disableable, Icon, IconName, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::super::{parts, PlayerCard};
use crate::i18n::{t, t_args};
use crate::theme::tokens;
use crate::views::leaderboard::format;

#[derive(Default)]
pub(in super::super) struct State {
    name: Option<Entity<InputState>>,
    tag: Option<Entity<InputState>>,
    description: Option<Entity<TextareaState>>,
    /// The draft the form was last filled from, so it refills when the clan
    /// underneath changes (after a rename it holds what the clan now says).
    form_for: Option<ClanDraft>,
    token: Option<Entity<TextareaState>>,
    invite: Option<Entity<InputState>>,
    invite_task: Option<Task<()>>,
    invitation: Option<Entity<TextareaState>>,
    invitation_for: String,
    copied: bool,
    confirm_disband: bool,
    confirm_leave: bool,
    /// The failed write whose notice was dismissed.
    dismissed: Option<ClanActionStatus>,
    _subscriptions: Vec<Subscription>,
}

fn action_key(action: ClanAction) -> &'static str {
    match action {
        ClanAction::Creating => "clan.action.creating",
        ClanAction::Editing => "clan.action.editing",
        ClanAction::Inviting => "clan.action.inviting",
        ClanAction::Joining => "clan.action.joining",
        ClanAction::Removing => "clan.action.removing",
        ClanAction::Leaving => "clan.action.leaving",
        ClanAction::HandingOver => "clan.action.handingOver",
        ClanAction::Disbanding => "clan.action.disbanding",
    }
}

fn problem_key(problem: ClanDraftProblem) -> &'static str {
    match problem {
        ClanDraftProblem::NameMissing => "clan.problem.nameMissing",
        ClanDraftProblem::TagMissing => "clan.problem.tagMissing",
        ClanDraftProblem::TagTooLong => "clan.problem.tagTooLong",
    }
}

fn busy(clan: &ClanState) -> bool {
    matches!(clan.action, ClanActionStatus::Working { .. })
}

/// Read the clan again on every visit to the tab, as the web tab does on
/// mounting: the first frame the tab is drawn after it was not.
pub(in super::super) fn load_on_visit(card: &PlayerCard, window: &mut Window, cx: &mut App) {
    let mut fresh = false;
    window.use_keyed_state("player-card-clan-visit", cx, |_, _| {
        fresh = true;
    });
    if fresh {
        card.send(ClanCommand::Load, cx);
    }
}

/// Everything below the clan view on your own card.
pub(in super::super) fn render(
    card: &mut PlayerCard,
    window: &mut Window,
    cx: &mut Context<PlayerCard>,
) -> AnyElement {
    let colors = tokens(cx).clone();
    let clan = card.read(cx, |state| state.clan.clone());
    match &clan.status {
        ClanStatus::Failed { reason } => {
            let core = card.core().clone();
            return parts::failure(
                "clan-failure",
                reason,
                "errors.cause.unknown",
                move |_, cx| core.read(cx).dispatch(ClanCommand::Load),
                cx,
            )
            .into_any_element();
        }
        ClanStatus::Ready => {}
        _ => {
            return div()
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(crate::i18n::label("clan.loading"))
                .into_any_element();
        }
    }
    let busy = busy(&clan);
    let identity = &clan.identity;
    let mut panels: Vec<AnyElement> = Vec::new();
    if let Some(banner) = action_banner(card, &clan.action, cx) {
        panels.push(banner);
    }
    if !identity.in_a_clan() {
        panels.push(form_panel(
            card,
            &clan,
            "clan.create.title",
            Some("clan.create.hint"),
            window,
            cx,
        ));
        panels.push(join_panel(card, busy, window, cx));
    } else if identity.is_leader {
        panels.push(form_panel(card, &clan, "clan.edit.title", None, window, cx));
        panels.push(invite_panel(card, &clan, window, cx));
        panels.push(roster_panel(&clan, cx));
        panels.push(disband_panel(card, &clan, cx));
    }
    div()
        .flex()
        .flex_col()
        .gap(colors.space(3))
        .mt(colors.space(3))
        .children(panels)
        .into_any_element()
}

/// What a write is doing, or why it was refused, in the server's own
/// sentence where it wrote one (through `plain_error`, which rewords only a
/// transport failure). The reason as sent is on hover.
fn action_banner(
    card: &PlayerCard,
    action: &ClanActionStatus,
    cx: &mut Context<PlayerCard>,
) -> Option<AnyElement> {
    let colors = tokens(cx).clone();
    match action {
        ClanActionStatus::Working { action } => Some(
            div()
                .id("clan-banner")
                .role(Role::Status)
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(t(action_key(*action)))
                .into_any_element(),
        ),
        ClanActionStatus::Failed { reason, .. }
            if card.clan.manage.dismissed.as_ref() != Some(action) =>
        {
            let failed = action.clone();
            Some(
                div()
                    .id("clan-action-failure")
                    .role(Role::Alert)
                    .flex()
                    .items_center()
                    .gap(colors.space(3))
                    .px(colors.space(3))
                    .py(colors.space(2))
                    .rounded(colors.radius("md"))
                    .border_1()
                    .border_color(colors.error.opacity(0.4))
                    .bg(colors.error.opacity(0.08))
                    .text_color(colors.color("error-text"))
                    .child(div().flex_1().min_w_0().child(format::plain_error(reason)))
                    .when(!reason.trim().is_empty(), |this| {
                        this.tooltip(parts::tip(reason.trim().to_string()))
                    })
                    .child(
                        crate::controls::button("clan-action-dismiss")
                            .small()
                            .label(crate::i18n::label("common.dismiss"))
                            .on_click(cx.listener(move |card, _, _, cx| {
                                card.clan.manage.dismissed = Some(failed.clone());
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            )
        }
        _ => None,
    }
}

fn section(title: &str, hint: Option<&str>, cx: &App) -> Div {
    let colors = tokens(cx).clone();
    parts::panel(cx)
        .flex()
        .flex_col()
        .gap(colors.space(2))
        .p(colors.space(3))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(t(title)),
        )
        .when_some(hint, |this, hint| {
            this.child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(t(hint)),
            )
        })
}

fn field(label: &str, control: impl IntoElement, cx: &App) -> Div {
    let colors = tokens(cx);
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .min_w_0()
        .text_size(px(12.))
        .child(div().text_color(colors.muted).child(t(label)))
        .child(control)
}

/// Redraw the card as a field is typed into, so the form's problem and
/// buttons follow it; Enter in a single-line field sends the form.
fn watch_input(
    card: &mut PlayerCard,
    input: &Entity<InputState>,
    submit_on_enter: bool,
    cx: &mut Context<PlayerCard>,
) {
    card.clan.manage._subscriptions.push(cx.subscribe(
        input,
        move |card, _, event: &InputEvent, cx| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } if submit_on_enter => submit_form(card, cx),
            _ => {}
        },
    ));
}

fn watch_textarea(
    card: &mut PlayerCard,
    input: &Entity<TextareaState>,
    cx: &mut Context<PlayerCard>,
) {
    card.clan
        .manage
        ._subscriptions
        .push(cx.subscribe(input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        }));
}

/// The form's three fields, made on first use.
fn form_inputs(
    card: &mut PlayerCard,
    window: &mut Window,
    cx: &mut Context<PlayerCard>,
) -> (
    Entity<InputState>,
    Entity<InputState>,
    Entity<TextareaState>,
) {
    let manage = &card.clan.manage;
    if let (Some(name), Some(tag), Some(description)) =
        (&manage.name, &manage.tag, &manage.description)
    {
        return (name.clone(), tag.clone(), description.clone());
    }
    let name = cx.new(|cx| InputState::new(window, cx));
    let tag = cx.new(|cx| {
        InputState::new(window, cx).validate(|text, _| text.chars().count() <= MAX_CLAN_TAG)
    });
    let description = cx.new(|cx| TextareaState::new(window, cx).rows(3));
    watch_input(card, &name, true, cx);
    watch_input(card, &tag, true, cx);
    watch_textarea(card, &description, cx);
    let manage = &mut card.clan.manage;
    manage.name = Some(name.clone());
    manage.tag = Some(tag.clone());
    manage.description = Some(description.clone());
    (name, tag, description)
}

/// The draft as typed.
fn typed_draft(card: &PlayerCard, cx: &App) -> Option<ClanDraft> {
    let manage = &card.clan.manage;
    Some(ClanDraft {
        name: manage.name.as_ref()?.read(cx).value().to_string(),
        tag: manage.tag.as_ref()?.read(cx).value().to_string(),
        description: manage.description.as_ref()?.read(cx).value().to_string(),
    })
}

/// Found the clan, or save the leader's changes to it.
fn submit_form(card: &mut PlayerCard, cx: &mut Context<PlayerCard>) {
    let Some(draft) = typed_draft(card, cx) else {
        return;
    };
    let (in_a_clan, working) = card.read(cx, |state| {
        (state.clan.identity.in_a_clan(), busy(&state.clan))
    });
    if working || draft.problem().is_some() {
        return;
    }
    card.send(
        if in_a_clan {
            ClanCommand::Edit { draft }
        } else {
            ClanCommand::Create { draft }
        },
        cx,
    );
}

/// Founding a clan, or editing it: one form, since the server takes the same
/// three fields either way.
fn form_panel(
    card: &mut PlayerCard,
    clan: &ClanState,
    title: &str,
    hint: Option<&str>,
    window: &mut Window,
    cx: &mut Context<PlayerCard>,
) -> AnyElement {
    let colors = tokens(cx).clone();
    let busy = busy(clan);
    let (name, tag, description) = form_inputs(card, window, cx);
    let initial = if clan.identity.in_a_clan() {
        ClanDraft {
            name: clan
                .clan
                .as_ref()
                .map_or_else(|| clan.identity.clan_name.clone(), |c| c.name.clone()),
            tag: clan
                .clan
                .as_ref()
                .map_or_else(|| clan.identity.clan_tag.clone(), |c| c.tag.clone()),
            description: clan
                .clan
                .as_ref()
                .map(|c| c.description.clone())
                .unwrap_or_default(),
        }
    } else {
        ClanDraft::default()
    };
    if card.clan.manage.form_for.as_ref() != Some(&initial) {
        name.update(cx, |input, cx| {
            input.set_value(initial.name.clone(), window, cx)
        });
        tag.update(cx, |input, cx| {
            input.set_value(initial.tag.clone(), window, cx)
        });
        description.update(cx, |input, cx| {
            input.set_value(initial.description.clone(), window, cx)
        });
        card.clan.manage.form_for = Some(initial);
    }
    let problem = typed_draft(card, cx).and_then(|draft| draft.problem());
    let submit = if clan.identity.in_a_clan() {
        "clan.edit.submit"
    } else {
        "clan.create.submit"
    };
    section(title, hint, cx)
        .child(
            div()
                .flex()
                .gap(colors.space(2))
                .child(
                    field(
                        "clan.field.name",
                        Input::new(&name).small().bg(colors.bg).disabled(busy),
                        cx,
                    )
                    .flex_1(),
                )
                .child(
                    field(
                        "clan.field.tag",
                        Input::new(&tag).small().bg(colors.bg).disabled(busy),
                        cx,
                    )
                    .w(px(90.))
                    .flex_none(),
                ),
        )
        .child(field(
            "clan.field.description",
            Textarea::new(&description).bg(colors.bg).disabled(busy),
            cx,
        ))
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(colors.space(2))
                .text_size(px(12.))
                .when_some(problem, |this, problem| {
                    this.child(
                        div()
                            .text_color(colors.muted)
                            .child(t(problem_key(problem))),
                    )
                })
                .child(
                    crate::controls::button("clan-form-submit")
                        .primary()
                        .small()
                        .disabled(busy || problem.is_some())
                        .label(t(submit))
                        .on_click(cx.listener(|card, _, _, cx| submit_form(card, cx))),
                ),
        )
        .into_any_element()
}

/// Redeeming an invitation somebody sent: the whole link works as well as
/// the token in it.
fn join_panel(
    card: &mut PlayerCard,
    busy: bool,
    window: &mut Window,
    cx: &mut Context<PlayerCard>,
) -> AnyElement {
    let colors = tokens(cx).clone();
    let token = match &card.clan.manage.token {
        Some(token) => token.clone(),
        None => {
            let token = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .rows(3)
                    .placeholder(t("clan.join.tokenPlaceholder"))
            });
            watch_textarea(card, &token, cx);
            card.clan.manage.token = Some(token.clone());
            token
        }
    };
    let typed = token.read(cx).value().to_string();
    section("clan.join.title", Some("clan.join.hint"), cx)
        .child(field(
            "clan.join.token",
            Textarea::new(&token).bg(colors.bg).disabled(busy),
            cx,
        ))
        .child(
            div().flex().justify_end().gap(colors.space(2)).child(
                crate::controls::button("clan-join-submit")
                    .primary()
                    .small()
                    .disabled(busy || typed.trim().is_empty())
                    .label(crate::i18n::label("clan.join.submit"))
                    .on_click(cx.listener(move |card, _, _, cx| {
                        card.send(
                            ClanCommand::AcceptInvitation {
                                token: typed.clone(),
                            },
                            cx,
                        );
                    })),
            ),
        )
        .into_any_element()
}

/// Invite somebody: find the account, generate the token, hand it over.
/// Nothing is stored server side, so the token has to actually be delivered.
fn invite_panel(
    card: &mut PlayerCard,
    clan: &ClanState,
    window: &mut Window,
    cx: &mut Context<PlayerCard>,
) -> AnyElement {
    let colors = tokens(cx).clone();
    let busy = busy(clan);
    let query = match &card.clan.manage.invite {
        Some(query) => query.clone(),
        None => {
            let query = cx.new(|cx| {
                InputState::new(window, cx).placeholder(t("clan.invite.searchPlaceholder"))
            });
            // Debounced: this searches the whole account directory and the
            // field is typed into a character at a time.
            card.clan.manage._subscriptions.push(cx.subscribe(
                &query,
                |card, input, event: &InputEvent, cx| {
                    if !matches!(event, InputEvent::Change) {
                        return;
                    }
                    let text = input.read(cx).value().to_string();
                    card.clan.manage.invite_task = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(250))
                            .await;
                        let _ = this.update(cx, |card, cx| {
                            card.send(ClanCommand::SearchCandidates { query: text }, cx);
                        });
                    }));
                },
            ));
            card.clan.manage.invite = Some(query.clone());
            query
        }
    };
    let candidates = clan.candidates.iter().map(|candidate| {
        let (player_id, login) = (candidate.id, candidate.login.clone());
        list_row(cx)
            .child(div().min_w_0().truncate().child(candidate.login.clone()))
            .when_some(candidate.global_rating, |this, rating| {
                this.child(
                    div()
                        .text_size(px(11.))
                        .text_color(colors.muted)
                        .child(format!("({rating})")),
                )
            })
            .child(div().flex_1())
            .child(
                crate::controls::button(("clan-invite", player_id as u64))
                    .small()
                    .disabled(busy)
                    .label(crate::i18n::label("clan.invite.generate"))
                    .on_click(cx.listener(move |card, _, _, cx| {
                        card.send(
                            ClanCommand::Invite {
                                player_id,
                                login: login.clone(),
                            },
                            cx,
                        );
                    })),
            )
    });
    let candidates: Vec<Div> = candidates.collect();
    let invitation = clan.invitation.as_ref().map(|invitation| {
        let view = match &card.clan.manage.invitation {
            Some(view) => view.clone(),
            None => {
                let view = cx.new(|cx| TextareaState::new(window, cx).rows(3));
                card.clan.manage.invitation = Some(view.clone());
                view
            }
        };
        if card.clan.manage.invitation_for != invitation.token {
            view.update(cx, |input, cx| {
                input.set_value(invitation.token.clone(), window, cx)
            });
            card.clan.manage.invitation_for = invitation.token.clone();
        }
        let token = invitation.token.clone();
        let copied = card.clan.manage.copied;
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .p(colors.space(2))
            .rounded(colors.radius("sm"))
            .bg(colors.bg)
            .text_size(px(12.))
            .child(t_args("clan.invite.ready", &[("name", &invitation.login)]))
            .child(Textarea::new(&view).bg(colors.bg).readonly(true))
            .child(
                div()
                    .flex()
                    .gap(colors.space(2))
                    .child({
                        use crate::controls::ControlLabel;
                        crate::controls::button("clan-invitation-copy")
                            .h(px(28.))
                            .px(px(10.))
                            .icon(Icon::new(if copied {
                                IconName::Check
                            } else {
                                IconName::Copy
                            }))
                            .body_label(t(if copied {
                                "clan.invite.copied"
                            } else {
                                "clan.invite.copy"
                            }))
                            .on_click(cx.listener(move |card, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(token.clone()));
                                card.clan.manage.copied = true;
                                cx.notify();
                                cx.spawn(async move |this, cx| {
                                    cx.background_executor().timer(Duration::from_secs(2)).await;
                                    let _ = this.update(cx, |card, cx| {
                                        card.clan.manage.copied = false;
                                        cx.notify();
                                    });
                                })
                                .detach();
                            }))
                    })
                    .child({
                        use crate::controls::ControlLabel;
                        crate::controls::button("clan-invitation-done")
                            .h(px(28.))
                            .px(px(10.))
                            .body_label(crate::i18n::label("clan.invite.done"))
                            .on_click(cx.listener(|card, _, _, cx| {
                                card.send(ClanCommand::ClearInvitation, cx);
                            }))
                    }),
            )
    });
    section("clan.invite.title", Some("clan.invite.hint"), cx)
        .child(field(
            "clan.invite.search",
            Input::new(&query).small().bg(colors.bg).disabled(busy),
            cx,
        ))
        .when(!candidates.is_empty(), |this| {
            this.child(div().flex().flex_col().gap(px(4.)).children(candidates))
        })
        .children(invitation)
        .into_any_element()
}

fn list_row(cx: &App) -> Div {
    let colors = tokens(cx);
    div()
        .flex()
        .items_center()
        .gap(colors.space(2))
        .px(px(8.))
        .py(px(5.))
        .rounded(colors.radius("sm"))
        .bg(colors.surface_raised)
        .text_size(px(12.))
}

/// Handing over and removing, for everyone but you: the server refuses
/// either aimed at yourself.
fn roster_panel(clan: &ClanState, cx: &mut Context<PlayerCard>) -> AnyElement {
    let busy = busy(clan);
    let others: Vec<_> = clan
        .clan
        .iter()
        .flat_map(|clan| clan.members.iter())
        .filter(|member| member.player_id != clan.identity.player_id)
        .collect();
    let body = if others.is_empty() {
        div()
            .text_size(px(12.))
            .text_color(tokens(cx).muted)
            .child(crate::i18n::label("clan.roster.aloneHint"))
            .into_any_element()
    } else {
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(others.into_iter().map(|member| {
                let player_id = member.player_id;
                list_row(cx)
                    .child(div().min_w_0().truncate().child(member.login.clone()))
                    .child(div().flex_1())
                    .child(
                        crate::controls::button(("clan-hand-over", player_id as u64))
                            .small()
                            .disabled(busy)
                            .tooltip(crate::i18n::label("clan.roster.handOverHint"))
                            .label(crate::i18n::label("clan.roster.handOver"))
                            .on_click(cx.listener(move |card, _, _, cx| {
                                card.send(ClanCommand::HandOver { player_id }, cx);
                            })),
                    )
                    .child(
                        crate::controls::button(("clan-remove", player_id as u64))
                            .small()
                            .danger()
                            .disabled(busy)
                            .label(crate::i18n::label("clan.roster.remove"))
                            .on_click(cx.listener(move |card, _, _, cx| {
                                card.send(ClanCommand::Remove { player_id }, cx);
                            })),
                    )
            }))
            .into_any_element()
    };
    section("clan.roster.manageTitle", None, cx)
        .child(body)
        .into_any_element()
}

/// Closing the clan down, the leader's way out besides handing it over.
fn disband_panel(card: &PlayerCard, clan: &ClanState, cx: &mut Context<PlayerCard>) -> AnyElement {
    let colors = tokens(cx).clone();
    let busy = busy(clan);
    let controls = if card.clan.manage.confirm_disband {
        div()
            .flex()
            .items_center()
            .justify_end()
            .gap(colors.space(2))
            .text_size(px(12.))
            .child(t_args(
                "clan.disband.confirm",
                &[("name", &clan.identity.clan_name)],
            ))
            .child(
                crate::controls::button("clan-disband-cancel")
                    .small()
                    .label(crate::i18n::label("clan.cancel"))
                    .on_click(cx.listener(|card, _, _, cx| {
                        card.clan.manage.confirm_disband = false;
                        cx.notify();
                    })),
            )
            .child(
                crate::controls::button("clan-disband-confirm")
                    .small()
                    .danger()
                    .disabled(busy)
                    .label(crate::i18n::label("clan.disband.submit"))
                    .on_click(cx.listener(|card, _, _, cx| {
                        card.clan.manage.confirm_disband = false;
                        card.send(ClanCommand::Disband, cx);
                        cx.notify();
                    })),
            )
    } else {
        div().flex().justify_end().child(
            crate::controls::button("clan-disband")
                .small()
                .danger()
                .disabled(busy)
                .label(crate::i18n::label("clan.disband.submit"))
                .on_click(cx.listener(|card, _, _, cx| {
                    card.clan.manage.confirm_disband = true;
                    cx.notify();
                })),
        )
    };
    section("clan.disband.title", Some("clan.disband.hint"), cx)
        .child(controls)
        .into_any_element()
}

/// Leaving, for a member who is not the leader, confirmed in place. Drawn as
/// soon as the card's clan is there; held disabled until the clan slice has
/// the roster the service deletes the membership from.
pub(in super::super) fn leave_action(
    card: &PlayerCard,
    clan_name: &str,
    cx: &mut Context<PlayerCard>,
) -> AnyElement {
    let colors = tokens(cx).clone();
    let unavailable = card.read(cx, |state| busy(&state.clan) || state.clan.clan.is_none());
    if card.clan.manage.confirm_leave {
        return div()
            .flex()
            .items_center()
            .gap(colors.space(2))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(t_args("clan.leave.confirm", &[("name", clan_name)])),
            )
            .child(
                crate::controls::button("clan-leave-cancel")
                    .small()
                    .label(crate::i18n::label("clan.cancel"))
                    .on_click(cx.listener(|card, _, _, cx| {
                        card.clan.manage.confirm_leave = false;
                        cx.notify();
                    })),
            )
            .child(
                crate::controls::button("clan-leave-confirm")
                    .small()
                    .danger()
                    .disabled(unavailable)
                    .label(crate::i18n::label("clan.leave.submit"))
                    .on_click(cx.listener(|card, _, _, cx| {
                        card.clan.manage.confirm_leave = false;
                        card.send(ClanCommand::Leave, cx);
                        cx.notify();
                    })),
            )
            .into_any_element();
    }
    crate::controls::button("clan-leave")
        .small()
        .danger()
        .disabled(unavailable)
        .tooltip(t_args("clan.leave.hint", &[("name", clan_name)]))
        .label(crate::i18n::label("clan.leave.submit"))
        .on_click(cx.listener(|card, _, _, cx| {
            card.clan.manage.confirm_leave = true;
            cx.notify();
        }))
        .into_any_element()
}
