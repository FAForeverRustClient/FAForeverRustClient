//! The submission queue, for whoever maintains the catalogue
//! (`GuidesQueue.tsx`, `queueNotices.ts`): signing in to GitHub with a device
//! code, the pending submissions, accepting and declining them.

use faf_domain::state::guides::{GuideSubmission, GuidesAuthStatus, GuidesCommand, GuidesStatus};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::text::TextView;
use gpui_kit::component::Disableable;

use super::model;
use super::*;
use crate::theme::Tokens;

impl TrainingView {
    pub(super) fn queue(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let Some(me) = self.guides.identity().cloned() else {
            return self.no_access(&colors, cx).into_any_element();
        };
        let state = &self.guides;
        let busy = state.write.busy_number();
        let mut notices: Vec<(String, bool)> = Vec::new();
        if !me.can_commit {
            notices.push((
                t_args(
                    "training.queue.notMaintainer",
                    &[("login", &me.login), ("repo", &state.repo)],
                ),
                true,
            ));
        }
        if let GuidesStatus::Failed { reason } = &state.status {
            notices.push((
                t_args("training.queue.loadFailed", &[("reason", reason)]),
                true,
            ));
        }
        if let Some((number, reason)) = model::write_failure(state) {
            notices.push((
                t_args(
                    "training.queue.writeFailed",
                    &[("number", &number.to_string()), ("reason", &reason)],
                ),
                true,
            ));
        }
        if let Some((accepted, number)) = model::settled_notice(state) {
            notices.push((
                t_args(
                    if accepted {
                        "training.queue.acceptedNotice"
                    } else {
                        "training.queue.declinedNotice"
                    },
                    &[("number", &number.to_string())],
                ),
                false,
            ));
        }
        let rows: AnyElement = if state.submissions.is_empty() {
            div()
                .text_size(px(13.))
                .text_color(colors.muted)
                .child(if state.status == GuidesStatus::Loading {
                    t("training.queue.loading")
                } else {
                    t("training.queue.empty")
                })
                .into_any_element()
        } else {
            div()
                .id("training-queue-list")
                .role(Role::List)
                .flex()
                .flex_col()
                .children(
                    state
                        .submissions
                        .iter()
                        .map(|submission| self.submission_row(submission, busy, &colors, cx)),
                )
                .into_any_element()
        };
        div()
            .id("training-queue")
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .p(colors.space(4))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("lg"))
            .child(
                ui::section_head(t("training.queue.title"), &colors).child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(colors.space(2))
                        .child(
                            ui::button("training-queue-refresh", t("training.queue.refresh"))
                                .icon(ui::glyph("refresh"))
                                .disabled(state.status == GuidesStatus::Loading)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.send(GuidesCommand::LoadQueue, cx)
                                })),
                        )
                        .when(!me.avatar_url.is_empty(), |account| {
                            account.children(
                                model::https_url(&me.avatar_url)
                                    .map(|url| img(url).size(px(28.)).rounded_full()),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(me.login.clone()),
                                )
                                .child(div().text_size(px(11.)).text_color(colors.muted).child(t(
                                    if me.can_commit {
                                        "training.queue.maintainer"
                                    } else {
                                        "training.queue.signedInOnly"
                                    },
                                ))),
                        )
                        .child(
                            ui::button("training-queue-sign-out", t("training.queue.signOut"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.send(GuidesCommand::SignOut, cx)
                                })),
                        ),
                ),
            )
            .children(
                notices
                    .into_iter()
                    .enumerate()
                    .map(|(index, (text, problem))| {
                        div()
                            .id(("training-queue-notice", index))
                            .role(if problem { Role::Alert } else { Role::Status })
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(13.))
                            .text_color(if problem {
                                colors.color("warn-text")
                            } else {
                                colors.color("ok-text")
                            })
                            .when(!problem, |line| line.child(ui::icon("check", 14.)))
                            .child(text)
                    }),
            )
            .child(rows)
            .into_any_element()
    }

    fn submission_row(
        &self,
        submission: &GuideSubmission,
        busy: Option<i32>,
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let number = submission.number;
        let expanded = self.expanded_submission == Some(number);
        let working = busy == Some(number);
        let acceptable = submission.is_acceptable();
        let foreign = submission
            .pull
            .as_ref()
            .is_some_and(|pull| !pull.foreign.is_empty());
        let pictures = submission.pull.as_ref().map_or(0, |pull| pull.images.len());
        let author = if submission.author.is_empty() {
            t("training.queue.someone")
        } else {
            submission.author.clone()
        };
        let tag = if foreign {
            Some(t("training.queue.foreign"))
        } else if !acceptable {
            Some(t("training.queue.needsHand"))
        } else {
            None
        };
        let accept_hint = if foreign {
            Some(t("training.queue.foreignHint"))
        } else if !acceptable {
            Some(t("training.queue.needsHandHint"))
        } else {
            None
        };
        let url = submission.url.clone();
        let mut accept = ui::button(
            SharedString::from(format!("training-queue-accept-{number}")),
            t(if working {
                "training.queue.working"
            } else {
                "training.queue.accept"
            }),
        )
        .primary()
        .icon(ui::glyph("check"))
        .disabled(working || !acceptable || busy.is_some())
        .on_click(
            cx.listener(move |this, _, _, cx| this.send(GuidesCommand::Accept { number }, cx)),
        );
        if let Some(hint) = accept_hint.clone() {
            accept = accept.tooltip(hint);
        }
        let toggle = self.action(cx, move |this, _, cx| {
            this.expanded_submission = if expanded { None } else { Some(number) };
            cx.notify();
        });
        div()
            .id(SharedString::from(format!("training-queue-row-{number}")))
            .role(Role::ListItem)
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .py(colors.space(3))
            .border_t_1()
            .border_color(colors.border)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(colors.space(3))
                    .child(
                        ui::pressable(
                            SharedString::from(format!("training-queue-title-{number}")),
                            submission.title.clone(),
                            colors,
                            toggle,
                        )
                        .aria_expanded(expanded)
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(4.))
                        .py(px(2.))
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(ui::icon(
                            if expanded {
                                "chevronDown"
                            } else {
                                "chevronRight"
                            },
                            14.,
                        ))
                        .child(submission.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(t_args("training.queue.by", &[("author", &author)])),
                    )
                    .when(pictures > 0, |head| {
                        head.child(tag_pill(
                            t_count("training.queue.pictures", pictures as i64),
                            colors,
                        ))
                    })
                    .children(tag.map(|tag| tag_pill(tag, colors))),
            )
            .when(expanded, |row| {
                row.child(self.submission_detail(submission, colors))
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(colors.space(2))
                    .when(!url.is_empty(), |actions| {
                        actions.child(
                            ui::button(
                                SharedString::from(format!("training-queue-github-{number}")),
                                t("training.queue.onGithub"),
                            )
                            .icon(ui::glyph("external"))
                            .on_click(move |_, _, cx| Self::open_url(&url, cx)),
                        )
                    })
                    .child(accept)
                    .child(
                        ui::button(
                            SharedString::from(format!("training-queue-reject-{number}")),
                            t("training.queue.reject"),
                        )
                        .icon(ui::glyph("close"))
                        .disabled(working || busy.is_some())
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                let Some(submission) = this.guides.submission(number).cloned()
                                else {
                                    return;
                                };
                                forms::open_reject_dialog(
                                    this.core.clone(),
                                    &submission,
                                    window,
                                    cx,
                                );
                            },
                        )),
                    ),
            )
    }

    fn submission_detail(&self, submission: &GuideSubmission, colors: &Tokens) -> impl IntoElement {
        let number = submission.number;
        let mut facts: Vec<(String, String)> = Vec::new();
        if let Some(entry) = &submission.entry {
            facts.push((t("training.queue.entryId"), entry.id.clone()));
            if !entry.url.is_empty() {
                facts.push((t("training.contribute.url"), entry.url.clone()));
            }
            if let Some(level) = entry.level {
                facts.push((t("training.detail.level"), t(model::level_key(level))));
            }
            if !entry.game_modes.is_empty() {
                facts.push((t("training.detail.modes"), entry.game_modes.join(", ")));
            }
            if !entry.maps.is_empty() {
                facts.push((t("training.detail.maps"), entry.maps.join(", ")));
            }
            if !entry.topics.is_empty() {
                facts.push((
                    t("training.contribute.topics"),
                    entry
                        .topics
                        .iter()
                        .map(|topic| t(&model::topic_key(*topic)))
                        .collect::<Vec<_>>()
                        .join(", "),
                ));
            }
            if let Some(band) = model::band(entry.rating_min, entry.rating_max) {
                facts.push((
                    t("training.detail.rating"),
                    match band {
                        model::Band::UpTo(max) => {
                            t_args("training.band.upTo", &[("max", &max.to_string())])
                        }
                        model::Band::From(min) => {
                            t_args("training.band.from", &[("min", &min.to_string())])
                        }
                        model::Band::Between(min, max) => t_args(
                            "training.band.between",
                            &[("min", &min.to_string()), ("max", &max.to_string())],
                        ),
                    },
                ));
            }
        }
        let foreign = submission
            .pull
            .as_ref()
            .map(|pull| pull.foreign.clone())
            .unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .pl(colors.space(4))
            .max_w(px(760.))
            .when(!submission.summary.is_empty(), |detail| {
                detail.child(
                    TextView::markdown(
                        SharedString::from(format!("training-queue-summary-{number}")),
                        submission.summary.clone(),
                    )
                    .selectable(true),
                )
            })
            .when(!facts.is_empty(), |detail| {
                detail.child(ui::facts(
                    SharedString::from(format!("training-queue-facts-{number}")),
                    facts,
                    colors,
                ))
            })
            .when(!foreign.is_empty(), |detail| {
                detail.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .text_size(px(12.))
                        .child(
                            div()
                                .text_color(colors.muted)
                                .child(t("training.queue.foreignHint")),
                        )
                        .children(foreign.into_iter().map(|path| {
                            div()
                                .font_family(colors.mono_font_family.clone())
                                .child(path)
                        })),
                )
            })
            .when_some(submission.guide.clone(), |detail, guide| {
                detail.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(colors.space(2))
                        .pt(colors.space(2))
                        .border_t_1()
                        .border_color(colors.border)
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(t("training.queue.readGuide")),
                        )
                        .child(
                            TextView::markdown(
                                SharedString::from(format!("training-queue-guide-{number}")),
                                guide,
                            )
                            .selectable(true)
                            .image_source(|_| {
                                ImageSource::from(std::sync::Arc::new(Image::from_bytes(
                                    ImageFormat::Png,
                                    Vec::new(),
                                )))
                            }),
                        ),
                )
            })
    }

    fn no_access(&self, colors: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let discord = self.guides_discord();
        let sign_in = |label: &str| {
            ui::button("training-queue-sign-in", t(label))
                .primary()
                .icon(ui::glyph("github"))
                .on_click(cx.listener(|this, _, _, cx| this.send(GuidesCommand::SignIn, cx)))
                .into_any_element()
        };
        let (reason, mut actions): (String, Vec<AnyElement>) = match &self.guides.auth {
            GuidesAuthStatus::Unconfigured => (t("training.queue.unconfigured"), Vec::new()),
            GuidesAuthStatus::Waiting { login } => {
                let code = login.user_code.clone();
                let uri = login.verification_uri.clone();
                (
                    t("training.queue.deviceLead"),
                    vec![
                        div()
                            .flex()
                            .items_center()
                            .gap(colors.space(2))
                            .child(
                                div()
                                    .px(colors.space(3))
                                    .py(colors.space(2))
                                    .rounded(colors.radius("md"))
                                    .bg(colors.surface_raised)
                                    .font_family(colors.mono_font_family.clone())
                                    .text_size(px(20.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(code.clone()),
                            )
                            .child(
                                ui::icon_button(
                                    "training-queue-copy-code",
                                    "copy",
                                    t("training.queue.copyCode"),
                                )
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(code.clone()))
                                }),
                            )
                            .into_any_element(),
                        ui::button("training-queue-open-github", t("training.queue.openGithub"))
                            .primary()
                            .icon(ui::glyph("external"))
                            .on_click(move |_, _, cx| Self::open_url(&uri, cx))
                            .into_any_element(),
                        ui::button("training-queue-cancel", t("common.cancel"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.send(GuidesCommand::CancelSignIn, cx)
                            }))
                            .into_any_element(),
                    ],
                )
            }
            GuidesAuthStatus::Failed { reason } => {
                (reason.clone(), vec![sign_in("training.queue.tryAgain")])
            }
            _ => (
                t("training.queue.signedOutLead"),
                vec![sign_in("training.queue.signIn")],
            ),
        };
        if let Some(discord) = discord {
            actions.push(
                ui::button(
                    "training-queue-request-access",
                    t("training.queue.requestAccess"),
                )
                .icon(ui::glyph("chat"))
                .on_click(move |_, _, cx| Self::open_url(&discord, cx))
                .into_any_element(),
            );
        }
        ui::empty_panel(
            "training-no-access",
            "lock",
            t("training.queue.noAccess"),
            Some(reason),
            actions,
            colors,
        )
    }

    fn guides_discord(&self) -> Option<String> {
        let url = &self.training.links.discord_url;
        (!url.is_empty()).then(|| url.clone())
    }
}

fn tag_pill(text: String, colors: &Tokens) -> Div {
    div()
        .px(px(8.))
        .py(px(1.))
        .rounded(colors.radius("pill"))
        .border_1()
        .border_color(colors.border)
        .text_size(px(11.))
        .text_color(colors.muted)
        .child(text)
}
