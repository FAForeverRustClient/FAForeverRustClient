use crate::checkbox::Checkbox;
use faf_domain::state::tourney::{ProposalArea, ProposalState, TourneyAdmin, TourneyProposal};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::WindowExt;

use super::news::{open_editor, EditOptions};
use super::*;
use crate::i18n::{t_args, t_count};
use crate::views::tournaments::site;

pub(super) fn render(
    event: &Tourney,
    state: &TourneyState,
    d: &DetailContext<'_>,
    organiser: bool,
) -> Option<Div> {
    let proposal = event.proposal.as_ref()?;
    let phase = proposal.state?;
    if d.display.player_view && event.viewer.organiser {
        return None;
    }
    let colors = d.colors;
    let busy = !ready_write(state);
    let admin = state.site.account.site_admin;
    let proposer = if proposal.by_name.is_empty() {
        t("tournaments.proposal.theProposer")
    } else {
        proposal.by_name.clone()
    };
    let labels = [
        ("name", proposer.clone()),
        ("by", proposer.clone()),
        ("proposed", present::date(proposal.proposed_at, true)),
        ("until", present::date(proposal.until, true)),
        ("left", remaining(proposal.until)),
    ];
    let values = labels.each_ref().map(|(key, val)| (*key, val.as_str()));
    let mut body = page_panel(colors).child(panel_label(
        "tourney-proposal-panel",
        t("tournaments.proposal.head"),
        colors,
    ));
    let mut controls = actions(colors);
    match phase {
        ProposalState::Draft if proposal.mine || proposal.organizer => {
            body = body
                .child(heading(
                    "tourney-proposal-heading",
                    t("tournaments.proposal.stateDraft"),
                ))
                .child(muted(t("tournaments.proposal.draftIntro"), colors))
                .children(proposal.last.as_ref().and_then(|step| {
                    let key = match step.act.as_str() {
                        "declined" => "tournaments.proposal.lastDeclined",
                        "timeout" => "tournaments.proposal.lastTimeout",
                        "released" => "tournaments.proposal.lastReleased",
                        "withdrawn" => "tournaments.proposal.lastWithdrawn",
                        _ => return None,
                    };
                    Some(muted(
                        t_args(
                            key,
                            &[
                                ("name", &step.by_name),
                                ("reason", &step.reason),
                                ("when", &present::date(step.at, true)),
                            ],
                        ),
                        colors,
                    ))
                }));
            if proposal.can_submit {
                let (id, name, core, proposal) = (
                    event.id.clone(),
                    event.name.clone(),
                    d.core.clone(),
                    proposal.clone(),
                );
                controls = controls.child(
                    button("proposal-submit", t("tournaments.proposal.submit"))
                        .primary()
                        .disabled(busy)
                        .on_click(move |_, window, cx| {
                            let form = cx.new(|cx| {
                                SubmitForm::new(
                                    core.clone(),
                                    id.clone(),
                                    name.clone(),
                                    &proposal,
                                    window,
                                    cx,
                                )
                            });
                            window.open_dialog(cx, move |dialog, window, cx| {
                                crate::controls::dialog_frame(dialog, cx)
                                    .title(t("tournaments.proposal.submitTitle"))
                                    .width(px(560.).min(window.viewport_size().width - px(32.)))
                                    .child(form.clone())
                            });
                        }),
                );
            }
            if proposal.can_drop {
                controls = controls.child(confirm(
                    "proposal-drop",
                    "tournaments.proposal.drop",
                    t("tournaments.proposal.dropConfirm"),
                    administer(&event.id, TourneyAdmin::ProposalDrop),
                    busy,
                    d.core,
                ));
            }
        }
        ProposalState::Proposed if proposal.mine || proposal.organizer || proposal.can_decide => {
            body = body
                .child(heading(
                    "tourney-proposal-heading",
                    t(if proposal.can_decide {
                        "tournaments.proposal.headDirector"
                    } else {
                        "tournaments.proposal.headWaiting"
                    }),
                ))
                .child(muted(
                    t_args(
                        if !proposal.can_decide {
                            "tournaments.proposal.waitingText"
                        } else {
                            "tournaments.proposal.directorText"
                        },
                        &values,
                    ),
                    colors,
                ))
                .when(!proposal.note.is_empty(), |p| {
                    p.child(div().child(t_args(
                        if proposal.mine {
                            "tournaments.proposal.yourNote"
                        } else {
                            "tournaments.proposal.theirNote"
                        },
                        &[("note", &proposal.note)],
                    )))
                })
                .child(answers(proposal, &proposer, colors));
            if proposal.can_withdraw {
                controls = controls.child(confirm(
                    "proposal-withdraw",
                    "tournaments.proposal.withdraw",
                    t("tournaments.proposal.withdrawConfirm"),
                    administer(&event.id, TourneyAdmin::ProposalWithdraw),
                    busy,
                    d.core,
                ));
            }
            if proposal.can_decide {
                body = body.child(muted(t("tournaments.proposal.directorHint"), colors));
                let take = site::ProposalTake {
                    event_id: event.id.clone(),
                    name: event.name.clone(),
                    by: proposer.clone(),
                    keep: proposal.keep,
                    lock_maps: proposal.lock_maps,
                    lock_format: proposal.lock_format,
                };
                let core = d.core.clone();
                let decline = reason_button(
                    "proposal-decline",
                    t("tournaments.proposal.decline"),
                    t_args("tournaments.proposal.declineReason", &values),
                    event,
                    busy,
                    d,
                    |reason| TourneyAdmin::ProposalDecline { reason },
                );
                controls = controls
                    .child(
                        button("proposal-take", t("tournaments.proposal.take"))
                            .primary()
                            .disabled(busy)
                            .on_click(move |_, window, cx| {
                                site::take_dialog(core.clone(), take.clone(), window, cx);
                            }),
                    )
                    .child(decline);
            }
        }
        ProposalState::Taken if proposal.mine || organiser || admin => {
            let when = present::date(proposal.taken_at, true);
            let by = [
                ("name", proposal.taken_by_name.as_str()),
                ("by", proposer.as_str()),
                ("when", when.as_str()),
                ("note", proposal.take_note.as_str()),
            ];
            body = body
                .child(heading(
                    "tourney-proposal-heading",
                    t("tournaments.proposal.headTaken"),
                ))
                .child(div().child(t_args(
                    match (proposal.mine, proposal.take_note.is_empty()) {
                        (true, true) => "tournaments.proposal.takenMine",
                        (true, false) => "tournaments.proposal.takenMineNote",
                        (false, true) => "tournaments.proposal.takenOther",
                        (false, false) => "tournaments.proposal.takenOtherNote",
                    },
                    &by,
                )))
                .when(proposal.mine, |p| {
                    p.child(muted(t("tournaments.proposal.theyRunIt"), colors))
                })
                .when(organiser || admin || proposal.mine, |p| {
                    p.child(muted(t("tournaments.proposal.secondDirector"), colors))
                });
            for (locked, area, mine, other, unlock, question, reason) in [
                (
                    proposal.lock_maps,
                    ProposalArea::Maps,
                    "tournaments.proposal.lockMineMaps",
                    "tournaments.proposal.lockOtherMaps",
                    "tournaments.proposal.unlockMineMaps",
                    "tournaments.proposal.unlockConfirmMaps",
                    "tournaments.proposal.unlockReasonMaps",
                ),
                (
                    proposal.lock_format,
                    ProposalArea::Format,
                    "tournaments.proposal.lockMineFormat",
                    "tournaments.proposal.lockOtherFormat",
                    "tournaments.proposal.unlockMineFormat",
                    "tournaments.proposal.unlockConfirmFormat",
                    "tournaments.proposal.unlockReasonFormat",
                ),
            ] {
                if !locked {
                    continue;
                }
                body = body.child(muted(
                    t_args(if proposal.mine { mine } else { other }, &values),
                    colors,
                ));
                let id = question;
                if proposal.can_unlock && proposal.mine {
                    controls = controls.child(confirm(
                        id,
                        unlock,
                        t(question),
                        administer(
                            &event.id,
                            TourneyAdmin::ProposalUnlock {
                                area,
                                reason: String::new(),
                            },
                        ),
                        busy,
                        d.core,
                    ));
                } else if proposal.can_unlock && admin {
                    controls = controls.child(reason_button(
                        id,
                        t("tournaments.proposal.liftAdmin"),
                        t_args(reason, &values),
                        event,
                        busy,
                        d,
                        move |reason| TourneyAdmin::ProposalUnlock { area, reason },
                    ));
                }
            }
            if proposal.can_release {
                let label = t_args("tournaments.proposal.releaseReason", &values);
                let question = t_args("tournaments.proposal.releaseConfirm", &values);
                let core = d.core.clone();
                let id = event.id.clone();
                controls = controls.child(
                    button(
                        "proposal-release",
                        t_args("tournaments.proposal.release", &values),
                    )
                    .danger()
                    .disabled(busy)
                    .on_click(move |_, window, cx| {
                        let core = core.clone();
                        let id = id.clone();
                        let question = question.clone();
                        shared::ask_text(
                            label.clone(),
                            "",
                            shared::TextOptions {
                                max_length: Some(300),
                                ..Default::default()
                            },
                            window,
                            cx,
                            move |reason, window, cx| {
                                let reason = reason.trim().to_owned();
                                if reason.is_empty() {
                                    return;
                                }
                                let core = core.clone();
                                let command =
                                    administer(&id, TourneyAdmin::ProposalRelease { reason });
                                shared::ask_confirm(
                                    question.clone(),
                                    true,
                                    window,
                                    cx,
                                    move |_, cx| {
                                        core.read(cx).dispatch(command.clone());
                                    },
                                );
                            },
                        );
                    }),
                );
            }
        }
        _ => return None,
    }
    Some(body.child(controls))
}

struct SubmitForm {
    core: Entity<Core>,
    event_id: String,
    name: String,
    days: i32,
    maps_free: bool,
    format_free: bool,
    keep: bool,
    note: Entity<TextareaState>,
    _note_updates: Subscription,
}

impl SubmitForm {
    fn new(
        core: Entity<Core>,
        event_id: String,
        name: String,
        proposal: &TourneyProposal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let note = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(3)
                .placeholder(t("tournaments.proposal.notePlaceholder"))
                .default_value(proposal.note.clone())
        });
        let note_updates = cx.subscribe(&note, |_, _, _: &InputEvent, cx| cx.notify());
        Self {
            core,
            event_id,
            name,
            days: if proposal.days > 0 { proposal.days } else { 28 },
            maps_free: !proposal.lock_maps,
            format_free: !proposal.lock_format,
            keep: proposal.keep,
            note,
            _note_updates: note_updates,
        }
    }

    fn can_submit(&self, cx: &App) -> bool {
        self.note.read(cx).value().encode_utf16().count() <= 1000
            && self.core.read(cx).read(|state| {
                ready_write(&state.tourney)
                    && state.tourney.open_event().is_some_and(|event| {
                        event.id == self.event_id
                            && event
                                .proposal
                                .as_ref()
                                .is_some_and(|proposal| proposal.can_submit)
                    })
            })
    }
}

impl Render for SubmitForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = crate::theme::tokens(cx).clone();
        let label = t("tournaments.proposal.noteLabel");
        div()
            .id("proposal-submit-scroll")
            .pr(crate::scrollbars::GUTTER)
            .max_h((window.viewport_size().height - px(160.)).max(px(180.)))
            .overflow_y_scrollbar()
            .child(
                stack(&colors)
                    .child(heading("proposal-name", self.name.clone()))
                    .child(muted(
                        t_args(
                            "tournaments.proposal.submitIntro",
                            &[("days", &self.days.to_string())],
                        ),
                        &colors,
                    ))
                    .child(heading(
                        "proposal-map-format",
                        t("tournaments.proposal.mayChange"),
                    ))
                    .child(
                        Checkbox::new("proposal-map-free")
                            .text_label(cx, t("tournaments.proposal.mayChangeMaps"))
                            .checked(self.maps_free)
                            .on_click(cx.listener(|form, checked: &bool, _, cx| {
                                form.maps_free = *checked;
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("proposal-format-free")
                            .text_label(cx, t("tournaments.proposal.mayChangeFormatShort"))
                            .checked(self.format_free)
                            .on_click(cx.listener(|form, checked: &bool, _, cx| {
                                form.format_free = *checked;
                                cx.notify();
                            })),
                    )
                    .child(muted(
                        t("tournaments.proposal.mayChangeFormatHint"),
                        &colors,
                    ))
                    .child(muted(t("tournaments.proposal.mayChangeHint"), &colors))
                    .child(heading("proposal-after", t("tournaments.proposal.after")))
                    .child(
                        actions(&colors).child(crate::views::settings::segmented_control(
                            "proposal-keep",
                            t("tournaments.proposal.after"),
                            vec![
                                (false, t("tournaments.proposal.handOverShort")),
                                (true, t("tournaments.proposal.keepMe")),
                            ],
                            self.keep,
                            {
                                let form = cx.weak_entity();
                                move |keep, _, cx: &mut App| {
                                    let _ = form.update(cx, |form, cx| {
                                        form.keep = keep;
                                        cx.notify();
                                    });
                                }
                            },
                            &colors,
                        )),
                    )
                    .child(muted(t("tournaments.proposal.handOverHint"), &colors))
                    .child(div().child(label.clone()))
                    .child(Textarea::new(&self.note).aria_label(label))
                    .child(muted(t("tournaments.proposal.frozenHint"), &colors))
                    .child(
                        actions(&colors)
                            .justify_end()
                            .child(
                                button("proposal-submit-cancel", t("common.cancel"))
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                button(
                                    "proposal-submit-confirm",
                                    t("tournaments.proposal.propose"),
                                )
                                .primary()
                                .disabled(!self.can_submit(cx))
                                .on_click(cx.listener(
                                    |form, _, window, cx| {
                                        if form.can_submit(cx) {
                                            let change = TourneyAdmin::ProposalSubmit {
                                                lock_maps: !form.maps_free,
                                                lock_format: !form.format_free,
                                                keep: form.keep,
                                                note: form.note.read(cx).value().trim().to_owned(),
                                            };
                                            form.core
                                                .read(cx)
                                                .dispatch(administer(&form.event_id, change));
                                            window.close_dialog(cx);
                                        }
                                    },
                                )),
                            ),
                    ),
            )
    }
}

fn administer(id: &str, change: TourneyAdmin) -> TourneyWrite {
    TourneyWrite::Administer {
        tournament_id: id.to_owned(),
        change,
    }
}

fn reason_button(
    id: impl Into<ElementId>,
    title: String,
    label: String,
    event: &Tourney,
    busy: bool,
    d: &DetailContext<'_>,
    change: impl Fn(String) -> TourneyAdmin + 'static,
) -> Button {
    let change = std::rc::Rc::new(change);
    let core = d.core.clone();
    let event = event.id.clone();
    button(id, title.clone())
        .disabled(busy)
        .on_click(move |_, window, cx| {
            let id = event.clone();
            let change = change.clone();
            open_editor(
                EditOptions {
                    title: title.clone(),
                    placeholder: label.clone(),
                    submit: t("tournaments.dialog.confirm"),
                    value: String::new(),
                    flags: vec![],
                    limit: 300,
                    required: true,
                    preview: None,
                    help: vec![label.clone()],
                },
                core.clone(),
                window,
                cx,
                move |reason, _| administer(&id, change(reason)),
            );
        })
}

fn answers(proposal: &TourneyProposal, proposer: &str, colors: &Tokens) -> Div {
    stack(colors).children(
        [
            t(if proposal.lock_maps {
                "tournaments.proposal.answerMapsKeep"
            } else {
                "tournaments.proposal.answerMapsFree"
            }),
            t(if proposal.lock_format {
                "tournaments.proposal.answerFormatKeep"
            } else {
                "tournaments.proposal.answerFormatFree"
            }),
            t_args(
                if proposal.mine {
                    if proposal.keep {
                        "tournaments.proposal.youKeep"
                    } else {
                        "tournaments.proposal.youHandOver"
                    }
                } else if proposal.keep {
                    "tournaments.proposal.theyKeep"
                } else {
                    "tournaments.proposal.theyHandOver"
                },
                &[("name", proposer)],
            ),
        ]
        .map(|answer| muted(answer, colors)),
    )
}

fn remaining(until: Option<u32>) -> String {
    let days = until
        .unwrap_or_default()
        .saturating_sub(super::super::super::unix_now())
        / 86_400;
    if days == 0 {
        t("tournaments.proposal.lessThanADay")
    } else {
        t_count("tournaments.proposal.daysLeft", i64::from(days))
    }
}
