//! The director's proposal queue and decision dialogs.

use std::time::{SystemTime, UNIX_EPOCH};

use faf_domain::state::tourney::{
    ProposalCard, ProposalQueue, RatingKind, SignupMode, TourneyAdmin, TourneyCategory,
};
use gpui_kit::component::input::Textarea;

use crate::i18n::t_count;
use crate::views::tournaments::shared::{ask_text, TextOptions};

use super::*;

const PROPOSAL_COLUMNS: [&str; 5] = [
    "tournaments.proposal.recentProposal",
    "tournaments.proposal.recentWhat",
    "tournaments.console.who",
    "tournaments.console.when",
    "tournaments.proposal.recentReason",
];

impl SitePages {
    pub(super) fn proposals(
        &self,
        queue: &ProposalQueue,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = tokens(cx).clone();
        let core = self.core.clone();
        let days = queue.days;
        let days_label = t("tournaments.proposal.daysLabel");
        column(&colors)
            .child(
                panel(&colors)
                    .child(
                        actions(&colors)
                            .child(heading(t("tournaments.proposal.consoleTitle")))
                            .child(badge(queue.pending.len().to_string(), &colors)),
                    )
                    .child(muted(
                        t_args(
                            "tournaments.proposal.consoleIntro",
                            &[("days", &days.to_string())],
                        ),
                        &colors,
                    ))
                    .when(queue.pending.is_empty(), |section| {
                        section.child(muted(t("tournaments.proposal.nothingWaiting"), &colors))
                    })
                    .children(
                        queue
                            .pending
                            .iter()
                            .map(|card| self.proposal_card(card, busy, &colors)),
                    ),
            )
            .child(
                panel(&colors)
                    .child(heading(t("tournaments.proposal.recentTitle")))
                    .when(queue.recent.is_empty(), |section| {
                        section.child(muted(t("tournaments.proposal.recentNone"), &colors))
                    })
                    .when(!queue.recent.is_empty(), |section| {
                        section.child(console_header(&PROPOSAL_COLUMNS, &colors))
                    })
                    .children(queue.recent.iter().enumerate().map(|(index, decision)| {
                        console_cells(
                            [
                                column(&colors)
                                    .gap_0()
                                    .child(
                                        self.event_button(
                                            ("tournament-proposal-decision", index),
                                            decision.name.clone(),
                                            decision.tournament_id.clone(),
                                        )
                                        .ghost()
                                        .max_w_full(),
                                    )
                                    .child(muted(
                                        t_args(
                                            "tournaments.proposal.recentBy",
                                            &[("name", &decision.proposer)],
                                        ),
                                        &colors,
                                    ))
                                    .into_any_element(),
                                badge(decision_label(&decision.act), &colors).into_any_element(),
                                decision.by_name.clone().into_any_element(),
                                date(decision.at, true).into_any_element(),
                                decision.reason.clone().into_any_element(),
                            ],
                            &colors,
                        )
                    })),
            )
            .child(
                panel(&colors)
                    .child(heading(t("tournaments.proposal.daysTitle")))
                    .child(muted(days_label.clone(), &colors))
                    .child(
                        actions(&colors)
                            .child(badge(days.to_string(), &colors))
                            .child(muted(
                                t_args(
                                    "tournaments.proposal.daysDefault",
                                    &[("days", &queue.days_default.to_string())],
                                ),
                                &colors,
                            ))
                            .child(
                                button("tournament-proposal-days", t("tournaments.maps.edit"))
                                    .disabled(busy)
                                    .on_click(move |_, window, cx| {
                                        let core = core.clone();
                                        ask_text(
                                            days_label.clone(),
                                            days.to_string(),
                                            TextOptions {
                                                title: Some(t("tournaments.proposal.daysSave")),
                                                numeric: true,
                                                max_length: Some(2),
                                                validator: Some(Rc::new(move |value| {
                                                    value.parse::<i32>().is_ok_and(|value| {
                                                        (7..=90).contains(&value) && value != days
                                                    })
                                                })),
                                            },
                                            window,
                                            cx,
                                            move |value, _, cx| {
                                                if let Ok(asked) = value.trim().parse::<i32>() {
                                                    if (7..=90).contains(&asked) && asked != days {
                                                        site_write(
                                                            &core,
                                                            SiteWrite::ProposalDays { days: asked },
                                                            cx,
                                                        );
                                                    }
                                                }
                                            },
                                        );
                                    }),
                            ),
                    ),
            )
    }

    fn proposal_card(&self, card: &ProposalCard, busy: bool, colors: &Tokens) -> Div {
        let by = t_args(
            "tournaments.proposal.cardBy",
            &[
                ("name", &card.by_name),
                ("when", &date(card.proposed_at, true)),
                ("left", &time_left(card.until)),
            ],
        );
        let format = crate::views::tournaments::presentation::format_line(
            card.competition,
            card.team_size,
            card.bracket_kind,
        );
        let when = match card.event_date {
            Some(event_date) if card.event_days > 1 => format!(
                "{} ({})",
                date(Some(event_date), false),
                t_count("tournaments.proposal.eventDays", i64::from(card.event_days)),
            ),
            Some(event_date) => date(Some(event_date), false),
            None => t("tournaments.proposal.noDate"),
        };
        let mut signups = t(match card.signup_mode {
            SignupMode::Open => "tournaments.form.signupOpen",
            SignupMode::Request => "tournaments.form.signupRequest",
            SignupMode::Invite => "tournaments.form.signupInvite",
        });
        if card.max_teams > 0 {
            signups = format!(
                "{signups}, {}",
                t_count("tournaments.overview.capMax", i64::from(card.max_teams))
            );
        }
        let mut rating = t(match card.rating_kind {
            RatingKind::Global => "tournaments.rating.global",
            RatingKind::Ladder1v1 => "tournaments.rating.ladder",
            RatingKind::Team2v2 => "tournaments.rating.team2v2",
            RatingKind::Team3v3 => "tournaments.rating.team3v3",
            RatingKind::Team4v4 => "tournaments.rating.team4v4",
            RatingKind::Combined => "tournaments.rating.combined",
            RatingKind::None => "tournaments.rating.none",
        });
        if card.rating_kind != RatingKind::None {
            let max = card
                .max_rating
                .map_or_else(|| t("tournaments.proposal.any"), |ceil| ceil.to_string());
            rating = format!("{rating} {}–{max}", card.min_rating.unwrap_or(0));
        }
        let mut maps = vec![if card.map_count > 0 {
            t_count("tournaments.proposal.mapCount", i64::from(card.map_count))
        } else {
            t("tournaments.proposal.noMaps")
        }];
        maps.extend(card.pools.iter().cloned());
        let rewards = [
            card.prize
                .map(crate::views::tournaments::presentation::prize_text)
                .unwrap_or_default(),
            card.rewards.clone(),
        ]
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        let facts = [
            ("tournaments.proposal.factFormat", format),
            ("tournaments.proposal.factWhen", when),
            ("tournaments.proposal.factSignups", signups),
            ("tournaments.proposal.factRating", rating),
            ("tournaments.proposal.factMaps", maps.join(" · ")),
            (
                "tournaments.proposal.factRewards",
                if rewards.is_empty() {
                    t("tournaments.proposal.noRewards")
                } else {
                    rewards
                },
            ),
        ];
        let take = card.clone();
        let core_take = self.core.clone();
        let core_decline = self.core.clone();
        let decline_id = card.tournament_id.clone();
        let decline = t_args(
            "tournaments.proposal.declineReason",
            &[("name", &card.by_name)],
        );
        panel(colors)
            .child(
                actions(colors)
                    .child(
                        self.event_button(
                            scoped_id("tournament-proposal-title", &card.tournament_id),
                            card.name.clone(),
                            card.tournament_id.clone(),
                        )
                        .ghost(),
                    )
                    .child(muted(by, colors)),
            )
            .when(!card.note.is_empty(), |panel| {
                panel.child(div().child(card.note.clone()))
            })
            .child(
                actions(colors).children(facts.into_iter().map(|(label, value)| {
                    column(colors)
                        .gap_0()
                        .min_w(px(130.))
                        .child(muted(t(label), colors).text_size(px(12.)))
                        .child(div().child(value))
                })),
            )
            .when(!card.description.is_empty(), |panel| {
                panel.child(muted(card.description.clone(), colors))
            })
            .child(muted(
                t(if card.lock_maps {
                    "tournaments.proposal.answerMapsKeep"
                } else {
                    "tournaments.proposal.answerMapsFree"
                }),
                colors,
            ))
            .child(muted(
                t(if card.lock_format {
                    "tournaments.proposal.answerFormatKeep"
                } else {
                    "tournaments.proposal.answerFormatFree"
                }),
                colors,
            ))
            .child(muted(
                t_args(
                    if card.keep {
                        "tournaments.proposal.theyKeep"
                    } else {
                        "tournaments.proposal.theyHandOver"
                    },
                    &[("name", &card.by_name)],
                ),
                colors,
            ))
            .when(card.mine, |panel| {
                panel.child(muted(t("tournaments.proposal.mineNote"), colors))
            })
            .when(!card.mine, |panel| {
                panel.child(
                    actions(colors)
                        .child(self.event_button(
                            scoped_id("tournament-proposal-open", &card.tournament_id),
                            t("tournaments.proposal.open"),
                            card.tournament_id.clone(),
                        ))
                        .child(
                            button(
                                scoped_id("tournament-proposal-take", &card.tournament_id),
                                t("tournaments.proposal.take"),
                            )
                            .primary()
                            .disabled(busy)
                            .on_click(move |_, window, cx| {
                                take_dialog(
                                    core_take.clone(),
                                    ProposalTake::from(&take),
                                    window,
                                    cx,
                                )
                            }),
                        )
                        .child(
                            button(
                                scoped_id("tournament-proposal-decline", &card.tournament_id),
                                t("tournaments.proposal.decline"),
                            )
                            .danger()
                            .disabled(busy)
                            .on_click(move |_, window, cx| {
                                let core = core_decline.clone();
                                let id = decline_id.clone();
                                ask_text(
                                    decline.clone(),
                                    String::new(),
                                    TextOptions {
                                        max_length: Some(300),
                                        ..Default::default()
                                    },
                                    window,
                                    cx,
                                    move |value, _, cx| {
                                        let reason = value.trim().to_owned();
                                        if !reason.is_empty() {
                                            core.read(cx).dispatch(TourneyWrite::Administer {
                                                tournament_id: id.clone(),
                                                change: TourneyAdmin::ProposalDecline { reason },
                                            });
                                        }
                                    },
                                );
                            }),
                        ),
                )
            })
    }
}

fn decision_label(action: &str) -> String {
    t(match action {
        "taken" => "tournaments.proposal.actTaken",
        "declined" => "tournaments.proposal.actDeclined",
        "timeout" => "tournaments.proposal.actTimeout",
        "withdrawn" => "tournaments.proposal.actWithdrawn",
        "released" => "tournaments.proposal.actReleased",
        "unlocked maps" => "tournaments.proposal.actUnlockedMaps",
        "unlocked format" => "tournaments.proposal.actUnlockedFormat",
        _ => return action.to_owned(),
    })
}

fn time_left(until: Option<u32>) -> String {
    let Some(until) = until else {
        return t("common.notAvailable");
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |clock| clock.as_secs());
    let days = u64::from(until).saturating_sub(now) / 86_400;
    if days == 0 {
        t("tournaments.proposal.lessThanADay")
    } else {
        t_count("tournaments.proposal.daysLeft", days as i64)
    }
}

#[derive(Clone)]
pub(in crate::views::tournaments) struct ProposalTake {
    pub event_id: String,
    pub name: String,
    pub by: String,
    pub keep: bool,
    pub lock_maps: bool,
    pub lock_format: bool,
}

impl From<&ProposalCard> for ProposalTake {
    fn from(card: &ProposalCard) -> Self {
        Self {
            event_id: card.tournament_id.clone(),
            name: card.name.clone(),
            by: card.by_name.clone(),
            keep: card.keep,
            lock_maps: card.lock_maps,
            lock_format: card.lock_format,
        }
    }
}

pub(in crate::views::tournaments) fn take_dialog(
    core: Entity<Core>,
    card: ProposalTake,
    window: &mut Window,
    cx: &mut App,
) {
    let form = cx.new(|cx| TakeForm {
        core,
        card,
        category: TourneyCategory::Official,
        note: cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(3)
                .placeholder(t("tournaments.proposal.takeNotePlaceholder"))
        }),
    });
    window.open_dialog(cx, move |dialog, window, cx| {
        crate::controls::dialog_frame(dialog, cx)
            .title(t("tournaments.proposal.takeConfirm"))
            .width(window.viewport_size().width.min(px(560.)) - px(32.))
            .child(form.clone())
    });
}

struct TakeForm {
    core: Entity<Core>,
    card: ProposalTake,
    category: TourneyCategory,
    note: Entity<TextareaState>,
}

impl Render for TakeForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let card = &self.card;
        let key = match (card.lock_maps, card.lock_format) {
            (true, true) => "tournaments.proposal.takeLocksBoth",
            (true, false) => "tournaments.proposal.takeLocksMaps",
            (false, true) => "tournaments.proposal.takeLocksFormat",
            (false, false) => "tournaments.proposal.takeFree",
        };
        let label = t_args("tournaments.proposal.takeNoteLabel", &[("by", &card.by)]);
        column(&colors)
            .child(heading(card.name.clone()))
            .child(muted(
                t_args(
                    if card.keep {
                        "tournaments.proposal.takeKeep"
                    } else {
                        "tournaments.proposal.takeHandOver"
                    },
                    &[("by", &card.by)],
                ),
                &colors,
            ))
            .child(muted(t_args(key, &[("by", &card.by)]), &colors))
            .child(field(
                t("tournaments.proposal.runAs"),
                actions(&colors).child(crate::views::settings::segmented_control(
                    "tournament-take-category",
                    t("tournaments.proposal.runAs"),
                    vec![
                        (
                            TourneyCategory::Official,
                            t("tournaments.proposal.runOfficialShort"),
                        ),
                        (
                            TourneyCategory::Community,
                            t("tournaments.proposal.runCommunity"),
                        ),
                    ],
                    self.category,
                    {
                        let this = cx.weak_entity();
                        move |category, _, cx: &mut App| {
                            let _ = this.update(cx, |this, cx| {
                                this.category = category;
                                cx.notify();
                            });
                        }
                    },
                    &colors,
                )),
                &colors,
            ))
            .child(muted(t("tournaments.proposal.runOfficialHint"), &colors))
            .child(field(
                label.clone(),
                Textarea::new(&self.note).bg(colors.bg).aria_label(label),
                &colors,
            ))
            .child(muted(t("tournaments.proposal.takePublishHint"), &colors))
            .child(
                actions(&colors)
                    .justify_end()
                    .child(
                        button("tournament-take-cancel", t("common.cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        button(
                            "tournament-take-confirm",
                            t("tournaments.proposal.takeConfirm"),
                        )
                        .primary()
                        .disabled(super::busy(&self.core, cx))
                        .on_click(cx.listener(|this, _, window, cx| {
                            if !super::busy(&this.core, cx) {
                                this.core.read(cx).dispatch(TourneyWrite::Administer {
                                    tournament_id: this.card.event_id.clone(),
                                    change: TourneyAdmin::ProposalTake {
                                        category: this.category,
                                        note: this
                                            .note
                                            .read(cx)
                                            .value()
                                            .trim()
                                            .chars()
                                            .take(300)
                                            .collect(),
                                    },
                                });
                                window.close_dialog(cx);
                            }
                        })),
                    ),
            )
    }
}
