use faf_domain::state::{
    own_review, Review, ReviewKind, ReviewSubmitStatus, ReviewSummary, ReviewTarget,
    ReviewsCommand, ReviewsStatus, MAX_SCORE, MIN_SCORE,
};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::{Disableable, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_args, t_count};
use crate::theme::tokens;

use super::{button, Grid};

pub(in crate::views) fn open(
    core: &Entity<Core>,
    target: ReviewTarget,
    window: &mut Window,
    cx: &mut App,
) {
    let kind = match target.kind {
        ReviewKind::Map => "reviews.mapReviews",
        ReviewKind::Mod => "reviews.modReviews",
        ReviewKind::Game => "reviews.gameReviews",
    };
    let title = t_args(
        "reviews.dialogAria",
        &[("kind", &t(kind)), ("name", &target.name)],
    );
    let view = cx.new(|cx| Reviews::new(core.clone(), target.clone(), window, cx));
    core.read(cx).dispatch(ReviewsCommand::Open { target });
    let core = core.clone();
    window.open_dialog(cx, move |dialog, window, _| {
        let core = core.clone();
        dialog
            .title(title.clone())
            .width((window.viewport_size().width - px(32.)).clamp(px(240.), px(720.)))
            .on_close(move |_, _, cx| core.read(cx).dispatch(ReviewsCommand::Close))
            .child(view.clone())
    });
}

struct Reviews {
    core: Entity<Core>,
    target: ReviewTarget,
    status: ReviewsStatus,
    submit: ReviewSubmitStatus,
    summary: ReviewSummary,
    own: Option<Review>,
    others: Vec<Review>,
    can_write: bool,
    score: i32,
    hover_score: Option<i32>,
    text: Entity<TextareaState>,
    grid: Grid,
    _subscriptions: [Subscription; 2],
}

impl Reviews {
    fn new(
        core: Entity<Core>,
        target: ReviewTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text =
            cx.new(|cx| TextareaState::new(window, cx).placeholder(t("reviews.placeholder")));
        let subscription = cx.subscribe_in(
            &core,
            window,
            |this, _, event: &StateChanged, window, cx| {
                if event.touches(Slice::Reviews) || event.touches(Slice::Auth) {
                    this.refresh(window, cx);
                }
            },
        );
        let editor = cx.subscribe(&text, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            core,
            target,
            status: ReviewsStatus::Loading,
            submit: ReviewSubmitStatus::Idle,
            summary: ReviewSummary::default(),
            own: None,
            others: Vec::new(),
            can_write: false,
            score: MAX_SCORE,
            hover_score: None,
            text,
            grid: Grid::default(),
            _subscriptions: [subscription, editor],
        }
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let own = self.core.read(cx).read(|state| {
            let reviews = &state.reviews;
            if reviews.target.as_ref() != Some(&self.target) {
                return self.own.clone();
            }
            self.status = reviews.status.clone();
            self.submit = reviews.submit.clone();
            self.summary = reviews.summary.clone();
            self.can_write = state.auth.player.is_some();
            let own = state
                .auth
                .player
                .as_ref()
                .and_then(|player| own_review(&reviews.reviews, &player.name));
            self.others = reviews
                .reviews
                .iter()
                .filter(|review| Some(review.id) != own.map(|review| review.id))
                .cloned()
                .collect();
            own.cloned()
        });
        self.grid
            .sync(1, self.others.iter().map(|review| review.id.to_string()));
        if own != self.own {
            self.score = own.as_ref().map_or(MAX_SCORE, |review| review.score);
            let value = own.as_ref().map_or("", |review| review.text.as_str());
            self.text
                .update(cx, |text, cx| text.set_value(value, window, cx));
            self.own = own;
        }
        cx.notify();
    }

    fn send(&self, command: ReviewsCommand, cx: &App) {
        self.core.read(cx).dispatch(command);
    }

    fn distribution(&self, cx: &App) -> Div {
        let theme = tokens(cx);
        let average = if self.summary.total == 0 {
            t("common.notAvailable")
        } else {
            format!(
                "{:.1} / {MAX_SCORE}",
                self.summary.average_tenths as f32 / 10.
            )
        };
        div()
            .flex()
            .gap(px(24.))
            .items_center()
            .p(theme.space(4))
            .bg(theme.surface_raised)
            .rounded(theme.radius("md"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.space(1))
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(average),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.muted)
                            .child(Text::new(
                                "review-count".into(),
                                t_count("reviews.count", self.summary.total.into()).into(),
                            )),
                    ),
            )
            .child(div().flex_1().flex().flex_col().gap(px(6.)).children(
                (MIN_SCORE..=MAX_SCORE).rev().map(|score| {
                    div()
                        .flex()
                        .items_center()
                        .gap(theme.space(2))
                        .text_size(px(12.))
                        .child(format!("{score} ★"))
                        .child(
                            div()
                                .flex_1()
                                .h(px(8.))
                                .rounded_full()
                                .bg(theme.border)
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_full()
                                        .bg(theme.color("rating"))
                                        .w(relative(self.summary.percentage(score) / 100.)),
                                ),
                        )
                        .child(
                            div()
                                .min_w(theme.space(4))
                                .text_color(theme.muted)
                                .child(self.summary.count(score).to_string()),
                        )
                }),
            ))
    }

    fn editor(&self, cx: &mut Context<Self>) -> Div {
        let theme = tokens(cx).clone();
        let saving = self.submit == ReviewSubmitStatus::Saving;
        let text = self.text.read(cx).value();
        let length = text.encode_utf16().count();
        let post_key = if saving {
            "reviews.saving"
        } else if self.own.is_some() {
            "reviews.update"
        } else {
            "reviews.post"
        };
        div()
            .flex()
            .flex_col()
            .gap(theme.space(3))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(theme.space(2))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(t(
                        if self.own.is_some() {
                            "reviews.yours"
                        } else {
                            "reviews.write"
                        },
                    )))
                    .child(
                        div()
                            .id("review-score-picker")
                            .role(Role::Group)
                            .aria_label(crate::i18n::label("reviews.yourScore"))
                            .flex()
                            .gap(theme.space(1))
                            .children((MIN_SCORE..=MAX_SCORE).map(|score| {
                                // Every star up to the score is lit, not only
                                // the one that was pressed.
                                let lit = score <= self.hover_score.unwrap_or(self.score);
                                div()
                                    .id(("review-score-preview", score as usize))
                                    .on_hover(cx.listener(move |view, hovered: &bool, _, cx| {
                                        if *hovered && view.submit != ReviewSubmitStatus::Saving {
                                            view.hover_score = Some(score);
                                        } else if view.hover_score == Some(score) {
                                            view.hover_score = None;
                                        }
                                        cx.notify();
                                    }))
                                    .child(
                                        crate::controls::button(("review-score", score as usize))
                                            .h(px(34.))
                                            .ghost()
                                            .child(
                                                div()
                                                    .flex()
                                                    .text_color(if lit {
                                                        theme.color("rating")
                                                    } else {
                                                        theme.subtle
                                                    })
                                                    .child(crate::theme::star(lit).size(px(22.))),
                                            )
                                            .accessibility_label(t_count(
                                                "reviews.starsAria",
                                                score.into(),
                                            ))
                                            .toggled(score == self.score)
                                            .disabled(saving)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.score = score;
                                                cx.notify();
                                            })),
                                    )
                            })),
                    ),
            )
            .child(
                Textarea::new(&self.text)
                    .h(px(92.))
                    .bg(tokens(cx).bg)
                    .aria_label(crate::i18n::label("reviews.placeholder"))
                    .readonly(saving),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_end()
                    .gap(theme.space(2))
                    .when(self.submit == ReviewSubmitStatus::Saved, |row| {
                        row.child(
                            div()
                                .text_color(theme.ok)
                                .child(crate::i18n::label("reviews.saved")),
                        )
                    })
                    .when(self.own.is_some(), |row| {
                        row.child(
                            button("review-withdraw", "reviews.withdraw")
                                .disabled(saving)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.send(ReviewsCommand::Delete, cx)
                                })),
                        )
                    })
                    .child(
                        button("review-submit", post_key)
                            .primary()
                            .disabled(saving || length > 2000)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.send(
                                    ReviewsCommand::Submit {
                                        score: this.score,
                                        text: text.to_string(),
                                    },
                                    cx,
                                )
                            })),
                    ),
            )
            .when(length > 2000, |form| {
                form.child(div().text_color(theme.error).child(t_args(
                    "reporting.characterCount",
                    &[("count", &length.to_string()), ("max", "2000")],
                )))
            })
            .when(
                matches!(self.submit, ReviewSubmitStatus::Failed { .. }),
                |form| {
                    form.child(
                        div()
                            .text_color(theme.error)
                            .child(crate::i18n::label("reviews.saveFailed")),
                    )
                },
            )
    }

    fn row(&mut self, index: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let review = &self.others[index];
        let theme = tokens(cx);
        let player = if review.player.is_empty() {
            t("reviews.unknownPlayer")
        } else {
            review.player.clone()
        };
        let text = review.text.trim();
        let filled = review.score.clamp(0, MAX_SCORE);
        div()
            .id(("vault-review", index))
            // A list row is only as wide as its content without this.
            .w_full()
            .flex()
            .flex_col()
            .gap(theme.space(2))
            .p(theme.space(4))
            .when(index + 1 < self.others.len(), |row| {
                row.border_b_1().border_color(theme.border)
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space(3))
                    .child(
                        div()
                            .id(("vault-review-score", index))
                            .role(Role::Image)
                            .aria_label(score_label(&review.score.to_string()))
                            .flex()
                            .flex_none()
                            .gap(px(2.))
                            .children((MIN_SCORE..=MAX_SCORE).map(|step| {
                                let on = step <= filled;
                                div()
                                    .flex()
                                    .text_color(if on {
                                        theme.color("rating")
                                    } else {
                                        theme.subtle
                                    })
                                    .child(crate::theme::star(on).size(px(14.)))
                            })),
                    )
                    // One width for every version, so the names line up.
                    .child(
                        div()
                            .flex_none()
                            .min_w(px(VERSION_WIDTH))
                            .text_size(px(12.))
                            .text_color(theme.muted)
                            .when(!review.version.is_empty(), |cell| {
                                cell.child(t_args(
                                    "reviews.version",
                                    &[("version", &review.version)],
                                ))
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(player),
                    ),
            )
            .when(!text.is_empty(), |row| {
                row.child(
                    div()
                        .w_full()
                        .line_height(relative(1.55))
                        .child(text.to_owned()),
                )
            })
            .into_any_element()
    }
}

/// Room for "version 100" in the longest of the client's languages.
const VERSION_WIDTH: f32 = 84.;

/// The list takes what a tall window has left beside the rest of the dialog,
/// and never less than a quarter of a small one.
fn list_height(viewport: Pixels) -> Pixels {
    let quarter = (viewport * 0.25).clamp(px(84.), px(220.));
    (viewport * 0.8 - px(490.)).clamp(quarter, px(480.))
}

fn score_label(score: &str) -> String {
    t_args(
        "reviews.scoreAria",
        &[("score", score), ("of", &MAX_SCORE.to_string())],
    )
}

impl Render for Reviews {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = tokens(cx).clone();
        let other_heading = if self.others.is_empty() {
            t("reviews.noOthers")
        } else {
            t_count("reviews.otherReviews", self.others.len() as i64)
        };
        let body = match self.status {
            ReviewsStatus::Idle | ReviewsStatus::Loading => div()
                .text_color(theme.muted)
                .child(crate::i18n::label("reviews.loading")),
            ReviewsStatus::Failed { .. } => div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(theme.space(2))
                .child(
                    div()
                        .text_color(theme.error)
                        .child(crate::i18n::label("reviews.loadFailed")),
                )
                .child(
                    button("reviews-retry", "common.retry").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.send(
                                ReviewsCommand::Open {
                                    target: this.target.clone(),
                                },
                                cx,
                            );
                        },
                    )),
                ),
            ReviewsStatus::Ready => div()
                .flex()
                .flex_col()
                .gap(px(20.))
                .child(self.distribution(cx))
                .child(if self.can_write {
                    self.editor(cx)
                } else {
                    div()
                        .text_color(theme.muted)
                        .child(crate::i18n::label("reviews.signIn"))
                })
                .child(
                    div()
                        .id("review-other-heading")
                        .role(Role::Heading)
                        .aria_level(2)
                        .aria_label(other_heading.clone())
                        .text_color(theme.muted)
                        .child(other_heading),
                )
                .when(!self.others.is_empty(), |panel| {
                    let height = list_height(window.viewport_size().height);
                    panel.child(
                        div()
                            .w_full()
                            .overflow_hidden()
                            .border_1()
                            .border_color(theme.border)
                            .rounded(theme.radius("md"))
                            .child(crate::scrollbars::variable(
                                self.grid.list.clone(),
                                list(self.grid.list.clone(), cx.processor(Self::row))
                                    .w_full()
                                    .h(height),
                            )),
                    )
                }),
        };
        div()
            .flex()
            .flex_col()
            .gap(theme.space(3))
            .text_size(px(13.))
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::list_height;

    #[test]
    fn the_list_grows_with_the_window() {
        assert_eq!(list_height(px(600.)), px(150.));
        assert!(list_height(px(1000.)) > px(220.));
        assert_eq!(list_height(px(1385.)), px(480.));
    }
}
