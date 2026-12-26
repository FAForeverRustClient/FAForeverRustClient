//! The tab's three forms: the replay review request (`ReplayReviewDialog.tsx`),
//! the submission editor beside its live preview (`ContributePanel.tsx`), and
//! declining a submission (`RejectDialog.tsx`), with the composed post each
//! hands the player (`PostPreview.tsx`). The forms own their drafts while they
//! are typed into; the state learns them when it matters, as in the web
//! client. What a request or a submission must contain is the domain's
//! `review_problem` and `contribution_problem`.

use crate::menu::AccessibleMenu;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use faf_domain::state::guides::{
    GuideSubmission, GuidesAuthStatus, GuidesCommand, RejectReason, SubmitStatus,
};
use faf_domain::state::training::{
    contribution_problem, review_problem, ContributionDraft, ContributionProblem, ForumPost,
    ReviewProblem, ReviewRequestDraft, TrainingCommand, TrainingKind, TrainingLevel, TrainingTopic,
};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::text::TextView;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable, Selectable, Sizable, WindowExt};

use super::editor::{self, AttachProblem, FigureAlign, FormatAction, PictureLine, TOOLBAR_ACTIONS};
use super::model::{self, GuideSegment};
use super::*;
use crate::file_picker::{self, Pick};
use crate::theme::Tokens;

const KEEP_AFTER: Duration = Duration::from_millis(700);
const FACTIONS: [(&str, &str); 4] = [
    ("uef", "factions.uef"),
    ("aeon", "factions.aeon"),
    ("cybran", "factions.cybran"),
    ("seraphim", "factions.seraphim"),
];

thread_local! {
    /// Review drafts by the replay they are about, for this session: Escape
    /// or a click beside the dialog keeps what was typed for next time.
    static KEPT_REVIEWS: RefCell<HashMap<String, ReviewRequestDraft>> = RefCell::new(HashMap::new());
}

fn review_key(draft: &ReviewRequestDraft) -> String {
    if let Some(id) = draft.replay_id {
        return format!("id:{id}");
    }
    if !draft.replay_link.trim().is_empty() {
        return format!("link:{}", draft.replay_link.trim());
    }
    if !draft.replay_file.trim().is_empty() {
        return format!("file:{}", draft.replay_file.trim());
    }
    "blank".into()
}

fn line_input(
    window: &mut Window,
    cx: &mut App,
    value: &str,
    placeholder: Option<String>,
) -> Entity<InputState> {
    let value = value.to_string();
    cx.new(|cx| {
        let state = InputState::new(window, cx).default_value(value);
        match placeholder {
            Some(placeholder) => state.placeholder(placeholder),
            None => state,
        }
    })
}

fn text_area(
    window: &mut Window,
    cx: &mut App,
    value: &str,
    placeholder: String,
    rows: usize,
) -> Entity<TextareaState> {
    let value = value.to_string();
    cx.new(|cx| {
        TextareaState::new(window, cx)
            .rows(rows)
            .placeholder(placeholder)
            .default_value(value)
    })
}

/// A labelled field.
fn field(label: String, required: bool, control: impl IntoElement, colors: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .flex_1()
        .min_w(px(160.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(colors.space(2))
                .text_size(px(11.))
                .font_weight(FontWeight(650.))
                .text_color(colors.subtle)
                .child(label.to_uppercase())
                .when(required, |label| {
                    label.child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.muted)
                            .child(crate::i18n::label("training.required")),
                    )
                }),
        )
        .child(control)
}

fn problem_line(id: impl Into<ElementId>, text: String, colors: &Tokens) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Alert)
        .text_size(px(12.))
        .text_color(colors.color("warn-text"))
        .child(text)
}

fn copy_text(text: String, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}

// ---------------------------------------------------------------------------
// The composed post
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Destination {
    Discord,
    Github,
}

/// A form that shows a composed post: told when the text or the title was
/// copied, and asked to send the submission when the client can.
trait PostHost: Sized + 'static {
    fn copied(&mut self, body: bool, cx: &mut Context<Self>);
    fn submit(&mut self, _cx: &mut Context<Self>) {}
}

/// How a composed post is offered.
struct PostOptions<'a> {
    destination: Destination,
    /// Where our own submission stands, when the client can send it itself.
    submit: Option<&'a SubmitStatus>,
    /// Whether the text and the title were copied.
    copied: (bool, bool),
}

/// What the client wrote for the player to send, and the ways to send it.
fn post_preview<V: PostHost>(
    scope: &'static str,
    post: &ForumPost,
    options: PostOptions,
    colors: &Tokens,
    cx: &mut Context<V>,
) -> impl IntoElement {
    let to_discord = options.destination == Destination::Discord;
    let (copied_body, copied_title) = options.copied;
    let copy_body = if to_discord {
        post.body.clone()
    } else {
        format!("{}\n\n{}", post.title, post.body)
    };
    let (sending, sent, failed) = match options.submit {
        Some(SubmitStatus::Sending) => (true, None, None),
        Some(SubmitStatus::Sent { url }) => (false, Some(url.clone()), None),
        Some(SubmitStatus::Failed { reason }) => (false, None, Some(reason.clone())),
        _ => (false, None, None),
    };
    let can_submit = options.submit.is_some();
    let on_copied = |body: bool, this: &mut V, cx: &mut Context<V>| this.copied(body, cx);
    let mut actions: Vec<AnyElement> = Vec::new();
    if to_discord {
        let (text, done) = (copy_body.clone(), on_copied);
        actions.push(
            ui::button(
                SharedString::from(format!("{scope}-copy-post")),
                t(if copied_body {
                    "training.post.copied"
                } else {
                    "training.post.copyForDiscord"
                }),
            )
            .primary()
            .icon(ui::glyph(if copied_body { "check" } else { "copy" }))
            .on_click(cx.listener(move |this, _, _, cx| {
                copy_text(text.clone(), cx);
                done(true, this, cx);
            }))
            .into_any_element(),
        );
    }
    if can_submit && sent.is_none() {
        actions.push(
            ui::button(
                SharedString::from(format!("{scope}-send")),
                t(if sending {
                    "training.post.sending"
                } else {
                    "training.post.send"
                }),
            )
            .primary()
            .icon(ui::glyph("upload"))
            .disabled(sending)
            .on_click(cx.listener(|this, _, _, cx| this.submit(cx)))
            .into_any_element(),
        );
    }
    if let Some(url) = sent.clone() {
        actions.push(
            ui::button(
                SharedString::from(format!("{scope}-sent")),
                t("training.post.sent"),
            )
            .primary()
            .icon(ui::glyph("check"))
            .on_click(move |_, _, cx| TrainingView::open_url(&url, cx))
            .into_any_element(),
        );
    }
    if sent.is_none() {
        if post.url.is_empty() {
            actions.push(
                div()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(crate::i18n::label("training.post.noDestination"))
                    .into_any_element(),
            );
        } else {
            let (url, text, done) = (post.url.clone(), copy_body.clone(), on_copied);
            actions.push(
                ui::button(
                    SharedString::from(format!("{scope}-open")),
                    t(if to_discord {
                        "training.post.openDiscord"
                    } else {
                        "training.post.open"
                    }),
                )
                .icon(ui::glyph(if to_discord { "discord" } else { "external" }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if to_discord {
                        copy_text(text.clone(), cx);
                        done(true, this, cx);
                    }
                    TrainingView::open_url(&url, cx);
                }))
                .into_any_element(),
            );
        }
    }
    if !to_discord {
        let (text, done) = (copy_body.clone(), on_copied);
        actions.push(
            ui::button(
                SharedString::from(format!("{scope}-copy")),
                t(if copied_body {
                    "training.post.copied"
                } else {
                    "training.post.copy"
                }),
            )
            .icon(ui::glyph(if copied_body { "check" } else { "copy" }))
            .on_click(cx.listener(move |this, _, _, cx| {
                copy_text(text.clone(), cx);
                done(true, this, cx);
            }))
            .into_any_element(),
        );
    }
    let subject: AnyElement = if to_discord {
        let (title, done) = (post.title.clone(), on_copied);
        ui::pressable(
            SharedString::from(format!("{scope}-copy-title")),
            format!("{}: {}", t("training.post.copyTitle"), post.title),
            colors,
            {
                let view = cx.weak_entity();
                std::rc::Rc::new(move |_, cx| {
                    copy_text(title.clone(), cx);

                    let _ = view.update(cx, |this, cx| done(false, this, cx));
                })
            },
        )
        .flex()
        .flex_wrap()
        .items_center()
        .gap(colors.space(2))
        .p(px(4.))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(post.title.clone()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(ui::icon(if copied_title { "check" } else { "copy" }, 13.))
                .child(t(if copied_title {
                    "training.post.copied"
                } else {
                    "training.post.copyTitle"
                })),
        )
        .into_any_element()
    } else {
        div()
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(post.title.clone())
            .into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .gap(colors.space(3))
        .p(colors.space(3))
        .bg(colors.surface_raised)
        .border_1()
        .border_color(colors.border)
        .rounded(colors.radius("md"))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(crate::i18n::label("training.post.title")),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(t(if to_discord {
                    "training.post.leadDiscord"
                } else {
                    "training.post.lead"
                })),
        )
        .child(crate::scrollbars::panel(
            div()
                .id(SharedString::from(format!("{scope}-post-body")))
                .flex()
                .flex_col()
                .gap(colors.space(2))
                .max_h(px(320.))
                .overflow_y_scroll()
                .p(colors.space(3))
                .bg(colors.surface)
                .rounded(colors.radius("sm"))
                .child(subject)
                .child(
                    TextView::markdown(
                        SharedString::from(format!("{scope}-post-text")),
                        post.body.clone(),
                    )
                    .selectable(true),
                ),
            None,
        ))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(colors.space(2))
                .children(actions),
        )
        .children(failed.map(|reason| {
            problem_line(
                SharedString::from(format!("{scope}-failed")),
                reason,
                colors,
            )
        }))
}

// ---------------------------------------------------------------------------
// Replay review request
// ---------------------------------------------------------------------------

pub(super) fn open_review_dialog(
    core: Entity<Core>,
    view: WeakEntity<TrainingView>,
    window: &mut Window,
    cx: &mut Context<TrainingView>,
) {
    let form = cx.new(|cx| ReviewForm::new(core, window, cx));
    let first = std::cell::Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            form.read(cx).goal.focus_handle(cx).focus(window, cx);
        }
        let view = view.clone();
        dialog
            .title(t("training.review.title"))
            // `.training-dialog`: 720 px wide, 24 px inside.
            .width(px((f32::from(window.viewport_size().width) - 40.).min(720.)))
            .p(px(24.))
            .on_close(move |_, _, cx| {
                let _ = view.update(cx, |this, cx| this.review_dialog_closed(cx));
            })
            .child(form.clone())
    });
}

pub(super) struct ReviewForm {
    core: Entity<Core>,
    base: ReviewRequestDraft,
    key: String,
    replay: Entity<InputState>,
    lines: Vec<(&'static str, Entity<InputState>)>,
    goal: Entity<TextareaState>,
    struggle: Entity<TextareaState>,
    stale: bool,
    post: Option<ForumPost>,
    copied: (bool, bool),
    _subscriptions: Vec<Subscription>,
}

impl ReviewForm {
    fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let prefilled = core
            .read(cx)
            .read(|state| state.training.review.clone())
            .unwrap_or_default();
        let key = review_key(&prefilled);
        let draft = KEPT_REVIEWS
            .with(|kept| kept.borrow().get(&key).cloned())
            .unwrap_or_else(|| prefilled.clone());
        let replay = line_input(
            window,
            cx,
            &model::replay_reference(&draft),
            Some(t("training.review.replayPlaceholder")),
        );
        let lines = vec![
            ("player", line_input(window, cx, &draft.player, None)),
            (
                "rating",
                line_input(window, cx, &draft.rating, Some("1150".into())),
            ),
            (
                "gameMode",
                line_input(window, cx, &draft.game_mode, Some("1v1".into())),
            ),
            ("map", line_input(window, cx, &draft.map, None)),
            ("faction", line_input(window, cx, &draft.faction, None)),
            ("playedAt", line_input(window, cx, &draft.played_at, None)),
        ];
        let goal = text_area(
            window,
            cx,
            &draft.goal,
            t("training.review.goalPlaceholder"),
            3,
        );
        let struggle = text_area(
            window,
            cx,
            &draft.struggle,
            t("training.review.strugglePlaceholder"),
            3,
        );
        let mut subscriptions = Vec::new();
        for input in std::iter::once(&replay).chain(lines.iter().map(|(_, input)| input)) {
            subscriptions.push(cx.subscribe_in(input, window, |this, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.changed(cx);
                }
            }));
        }
        for area in [&goal, &struggle] {
            subscriptions.push(cx.subscribe_in(area, window, |this, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.changed(cx);
                }
            }));
        }
        subscriptions.push(cx.subscribe(&core, |this, core, event: &StateChanged, cx| {
            if event.touches(Slice::Training) {
                let post = core
                    .read(cx)
                    .read(|state| state.training.review_post.clone());
                if post != this.post {
                    this.post = post;
                    cx.notify();
                }
            }
        }));
        Self {
            core,
            base: draft,
            key,
            replay,
            lines,
            goal,
            struggle,
            stale: false,
            post: None,
            copied: (false, false),
            _subscriptions: subscriptions,
        }
    }

    fn draft(&self, cx: &App) -> ReviewRequestDraft {
        let typed_replay = self.replay.read(cx).value().to_string();
        let mut draft = if typed_replay == model::replay_reference(&self.base) {
            self.base.clone()
        } else {
            model::with_replay(self.base.clone(), &typed_replay)
        };
        for (name, input) in &self.lines {
            let value = input.read(cx).value().to_string();
            match *name {
                "player" => draft.player = value,
                "rating" => draft.rating = value,
                "gameMode" => draft.game_mode = value,
                "map" => draft.map = value,
                "faction" => draft.faction = value,
                _ => draft.played_at = value,
            }
        }
        draft.goal = self.goal.read(cx).value().to_string();
        draft.struggle = self.struggle.read(cx).value().to_string();
        draft
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        let draft = self.draft(cx);
        KEPT_REVIEWS.with(|kept| kept.borrow_mut().insert(self.key.clone(), draft));
        self.stale = true;
        self.copied = (false, false);
        cx.notify();
    }

    fn compose(&mut self, cx: &mut Context<Self>) {
        let draft = self.draft(cx);
        if review_problem(&draft).is_some() {
            return;
        }
        KEPT_REVIEWS.with(|kept| kept.borrow_mut().insert(self.key.clone(), draft.clone()));
        self.core.read(cx).dispatch(TrainingCommand::ComposeReview {
            draft: Box::new(draft),
        });
        self.stale = false;
        cx.notify();
    }
}

impl Render for ReviewForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let draft = self.draft(cx);
        let problem = review_problem(&draft);
        let labels: HashMap<&str, &str> = [
            ("player", "training.review.player"),
            ("rating", "training.review.rating"),
            ("gameMode", "training.review.mode"),
            ("map", "training.review.map"),
            ("faction", "training.review.faction"),
            ("playedAt", "training.review.played"),
        ]
        .into_iter()
        .collect();
        let post = self.post.clone().filter(|_| !self.stale);
        let key = self.key.clone();
        div()
            .id("training-review-form")
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .text_size(px(13.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(crate::i18n::label("training.review.lead")),
            )
            .child(field(
                t("training.review.replay"),
                false,
                Input::new(&self.replay)
                    .bg(colors.bg)
                    .aria_label(crate::i18n::label("training.review.replay")),
                &colors,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(colors.space(3))
                    .children(self.lines.iter().map(|(name, input)| {
                        let label = t(labels[name]);
                        field(
                            label.clone(),
                            false,
                            Input::new(input).bg(colors.bg).aria_label(label),
                            &colors,
                        )
                    })),
            )
            .child(field(
                t("training.review.goal"),
                true,
                Textarea::new(&self.goal)
                    .bg(colors.bg)
                    .aria_label(crate::i18n::label("training.review.goal")),
                &colors,
            ))
            .child(field(
                t("training.review.struggle"),
                false,
                Textarea::new(&self.struggle)
                    .bg(colors.bg)
                    .aria_label(crate::i18n::label("training.review.struggle")),
                &colors,
            ))
            .children(problem.map(|problem| {
                problem_line(
                    "training-review-problem",
                    t(match problem {
                        ReviewProblem::NoReplay => "training.review.problem.noReplay",
                        ReviewProblem::NoGoal => "training.review.problem.noGoal",
                    }),
                    &colors,
                )
            }))
            .child(
                // `.training-form-actions`: 8 px clear of the form, 12 px apart.
                div()
                    .flex()
                    .mt(px(8.))
                    .gap(colors.space(3))
                    .child(
                        ui::button("training-review-compose", t("training.review.compose"))
                            .primary()
                            .icon(ui::glyph("edit"))
                            .disabled(problem.is_some())
                            .on_click(cx.listener(|this, _, _, cx| this.compose(cx))),
                    )
                    .child(
                        // The one deliberate way to throw the draft away.
                        ui::button("training-review-cancel", t("common.cancel")).on_click(
                            cx.listener(move |this, _, _, cx| {
                                KEPT_REVIEWS.with(|kept| kept.borrow_mut().remove(&key));
                                this.core.read(cx).dispatch(TrainingCommand::CloseReview);
                            }),
                        ),
                    ),
            )
            .children(post.map(|post| {
                post_preview(
                    "training-review",
                    &post,
                    PostOptions {
                        destination: Destination::Discord,
                        submit: None,
                        copied: self.copied,
                    },
                    &colors,
                    cx,
                )
            }))
    }
}

impl PostHost for ReviewForm {
    fn copied(&mut self, body: bool, cx: &mut Context<Self>) {
        if body {
            // The clipboard is the delivery to Discord.
            self.copied.0 = true;
            KEPT_REVIEWS.with(|kept| kept.borrow_mut().remove(&self.key));
        } else {
            self.copied.1 = true;
        }
        cx.notify();
    }
}

// ---------------------------------------------------------------------------
// Declining a submission
// ---------------------------------------------------------------------------

pub(super) fn open_reject_dialog(
    core: Entity<Core>,
    submission: &GuideSubmission,
    window: &mut Window,
    cx: &mut Context<TrainingView>,
) {
    let form = cx.new(|cx| RejectForm::new(core, submission, window, cx));
    window.open_dialog(cx, move |dialog, window, _| {
        dialog
            .title(t("training.reject.title"))
            .width(px(f32::from(window.viewport_size().width).min(560.) - 40.))
            .child(form.clone())
    });
}

pub(super) struct RejectForm {
    core: Entity<Core>,
    number: i32,
    title: String,
    reason: Option<RejectReason>,
    note: Entity<TextareaState>,
}

fn reason_key(reason: RejectReason) -> &'static str {
    match reason {
        RejectReason::Duplicate => "training.reject.reason.duplicate",
        RejectReason::IncorrectInformation => "training.reject.reason.incorrectInformation",
        RejectReason::PoorQuality => "training.reject.reason.poorQuality",
        RejectReason::Outdated => "training.reject.reason.outdated",
        RejectReason::WrongCategorisation => "training.reject.reason.wrongCategorisation",
    }
}

impl RejectForm {
    fn new(
        core: Entity<Core>,
        submission: &GuideSubmission,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            core,
            number: submission.number,
            title: submission.title.clone(),
            reason: None,
            note: text_area(window, cx, "", t("training.reject.notePlaceholder"), 3),
        }
    }
}

impl Render for RejectForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let reason = self.reason;
        div()
            .id("training-reject-form")
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .text_size(px(13.))
            .child(
                div()
                    .text_color(colors.muted)
                    .child(t_args("training.reject.lead", &[("title", &self.title)])),
            )
            .child(
                div()
                    .id("training-reject-reasons")
                    .role(Role::RadioGroup)
                    .aria_label(crate::i18n::label("training.reject.reason"))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(crate::i18n::label("training.reject.reason"))
                            .child(
                                div()
                                    .text_color(colors.subtle)
                                    .child(crate::i18n::label("training.required")),
                            ),
                    )
                    .children(
                        RejectReason::ALL
                            .iter()
                            .enumerate()
                            .map(|(index, &candidate)| {
                                let checked = reason == Some(candidate);
                                let view = cx.weak_entity();
                                ui::pressable(
                                    ("training-reject-reason", index),
                                    t(reason_key(candidate)),
                                    &colors,
                                    std::rc::Rc::new(move |_, cx| {
                                        let _ = view.update(cx, |this, cx| {
                                            this.reason = Some(candidate);
                                            cx.notify();
                                        });
                                    }),
                                )
                                .role(Role::RadioButton)
                                .aria_toggled(if checked {
                                    Toggled::True
                                } else {
                                    Toggled::False
                                })
                                .flex()
                                .items_center()
                                .gap(colors.space(2))
                                .px(colors.space(2))
                                .py(px(4.))
                                .child(
                                    div()
                                        .size(px(14.))
                                        .rounded_full()
                                        .border_1()
                                        .border_color(if checked {
                                            colors.accent
                                        } else {
                                            colors.border_strong
                                        })
                                        .when(checked, |dot| dot.bg(colors.accent)),
                                )
                                .child(t(reason_key(candidate)))
                            }),
                    ),
            )
            .child(field(
                t("training.reject.note"),
                false,
                Textarea::new(&self.note)
                    .bg(colors.bg)
                    .aria_label(crate::i18n::label("training.reject.note")),
                &colors,
            ))
            .child(
                div()
                    .flex()
                    .gap(colors.space(2))
                    .child(
                        ui::button("training-reject-confirm", t("training.reject.confirm"))
                            .primary()
                            .icon(ui::glyph("close"))
                            .disabled(reason.is_none())
                            .on_click(cx.listener(|this, _, window, cx| {
                                let Some(reason) = this.reason else {
                                    return;
                                };
                                let note = this.note.read(cx).value().to_string();
                                this.core.read(cx).dispatch(GuidesCommand::Reject {
                                    number: this.number,
                                    reason,
                                    note,
                                });
                                window.close_dialog(cx);
                            })),
                    )
                    .child(
                        ui::button("training-reject-cancel", t("common.cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
            )
    }
}

// ---------------------------------------------------------------------------
// Contributing
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Line {
    Title,
    Summary,
    RatingMin,
    RatingMax,
    Maps,
    Url,
}

pub(crate) struct ContributeForm {
    core: Entity<Core>,
    pub(super) draft: ContributionDraft,
    /// The draft the state was last told about, so its echo is not mistaken
    /// for a draft from elsewhere.
    sent: Option<ContributionDraft>,
    lines: Vec<(Line, Entity<InputState>)>,
    pub(super) body: Entity<TextareaState>,
    caption_input: Entity<InputState>,
    caption_syncing: bool,
    pub(super) active_picture: Option<PictureLine>,
    attach_problem: Option<AttachProblem>,
    syncing: bool,
    stale: bool,
    keep: Option<Task<()>>,
    post: Option<ForumPost>,
    submit: SubmitStatus,
    signed_in: bool,
    modes: Vec<String>,
    author: String,
    copied: bool,
    _subscriptions: Vec<Subscription>,
}

impl ContributeForm {
    pub(super) fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let draft = core
            .read(cx)
            .read(|state| state.training.contribution.clone())
            .unwrap_or_default();
        let lines = vec![
            (
                Line::Title,
                line_input(
                    window,
                    cx,
                    &draft.title,
                    Some(t("training.contribute.namePlaceholder")),
                ),
            ),
            (
                Line::Summary,
                line_input(
                    window,
                    cx,
                    &draft.summary,
                    Some(t("training.contribute.summaryPlaceholder")),
                ),
            ),
            (
                Line::RatingMin,
                line_input(window, cx, &draft.rating_min, Some("800".into())),
            ),
            (
                Line::RatingMax,
                line_input(window, cx, &draft.rating_max, Some("1200".into())),
            ),
            (
                Line::Maps,
                line_input(
                    window,
                    cx,
                    &draft.maps.join(", "),
                    Some(t("training.contribute.mapsPlaceholder")),
                ),
            ),
            (
                Line::Url,
                line_input(
                    window,
                    cx,
                    &draft.url,
                    Some("https://www.youtube.com/watch?v=...".into()),
                ),
            ),
        ];
        let body = text_area(
            window,
            cx,
            &draft.body,
            t("training.contribute.bodyPlaceholder"),
            16,
        );
        let caption_input = line_input(
            window,
            cx,
            "",
            Some(t("training.editor.captionPlaceholder")),
        );
        let mut subscriptions = Vec::new();
        for (line, input) in &lines {
            let line = *line;
            subscriptions.push(
                cx.subscribe_in(input, window, move |this, input, event, _, cx| {
                    if !matches!(event, InputEvent::Change) || this.syncing {
                        return;
                    }
                    let value = input.read(cx).value().to_string();
                    match line {
                        Line::Title => this.draft.title = value,
                        Line::Summary => this.draft.summary = value,
                        Line::RatingMin => this.draft.rating_min = value,
                        Line::RatingMax => this.draft.rating_max = value,
                        Line::Maps => this.draft.maps = model::split_maps(&value),
                        Line::Url => this.draft.url = value,
                    }
                    this.changed(cx);
                }),
            );
        }
        subscriptions.push(
            cx.subscribe_in(&body, window, |this, body, event, window, cx| {
                if matches!(event, InputEvent::Change) && !this.syncing {
                    this.draft.body = body.read(cx).value().to_string();
                    this.sync_active_picture(window, cx);
                    this.changed(cx);
                }
            }),
        );
        subscriptions.push(cx.subscribe_in(
            &caption_input,
            window,
            |this, input, event, window, cx| {
                if matches!(event, InputEvent::Change) && !this.caption_syncing {
                    let alt = input.read(cx).value().to_string();
                    this.edit_active_picture(Some(&alt), None, window, cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &core,
            window,
            |this, _, event: &StateChanged, window, cx| this.refresh(event, window, cx),
        ));
        let mut form = Self {
            core,
            sent: Some(draft.clone()),
            draft,
            lines,
            body,
            caption_input,
            caption_syncing: false,
            active_picture: None,
            attach_problem: None,
            syncing: false,
            stale: false,
            keep: None,
            post: None,
            submit: SubmitStatus::Idle,
            signed_in: false,
            modes: Vec::new(),
            author: String::new(),
            copied: false,
            _subscriptions: subscriptions,
        };
        form.refresh(&StateChanged([Slice::All].into()), window, cx);
        form
    }

    fn refresh(&mut self, event: &StateChanged, window: &mut Window, cx: &mut Context<Self>) {
        let training = event.touches(Slice::Training);
        let guides = event.touches(Slice::Guides);
        let auth = event.touches(Slice::Auth);
        if !(training || guides || auth) {
            return;
        }
        let mut incoming = None;
        self.core.read(cx).read(|state| {
            if training {
                self.post = state.training.contribution_post.clone();
                self.modes = model::mode_options(&state.training.resources);
                incoming = state.training.contribution.clone();
            }
            if guides {
                self.submit = state.guides.submit.clone();
                self.signed_in = matches!(state.guides.auth, GuidesAuthStatus::SignedIn { .. });
            }
            if auth {
                self.author = state
                    .auth
                    .player
                    .as_ref()
                    .map(|player| player.name.clone())
                    .unwrap_or_default();
            }
        });
        // A draft from elsewhere (a reset, another open) replaces the form's.
        if let Some(incoming) = incoming {
            if Some(&incoming) != self.sent.as_ref() && incoming != self.draft {
                self.load(incoming, window, cx);
            }
        }
        cx.notify();
    }

    fn load(&mut self, draft: ContributionDraft, window: &mut Window, cx: &mut Context<Self>) {
        self.syncing = true;
        for (line, input) in &self.lines {
            let value = match line {
                Line::Title => draft.title.clone(),
                Line::Summary => draft.summary.clone(),
                Line::RatingMin => draft.rating_min.clone(),
                Line::RatingMax => draft.rating_max.clone(),
                Line::Maps => draft.maps.join(", "),
                Line::Url => draft.url.clone(),
            };
            input.update(cx, |state, cx| state.set_value(value, window, cx));
        }
        let body = draft.body.clone();
        self.body
            .update(cx, |state, cx| state.set_value(body, window, cx));
        self.syncing = false;
        self.sent = Some(draft.clone());
        self.draft = draft;
        self.stale = false;
    }

    /// Keep the half-written draft in the state after a pause in typing, so
    /// it survives looking something up elsewhere.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.stale = true;
        self.copied = false;
        self.keep = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(KEEP_AFTER).await;
            let _ = this.update(cx, |this, cx| {
                this.keep = None;
                let draft = this.draft.clone();
                this.sent = Some(draft.clone());
                this.core
                    .read(cx)
                    .dispatch(TrainingCommand::ChangeContribution {
                        draft: Box::new(draft),
                    });
            });
        }));
        cx.notify();
    }

    fn blocked(&self) -> bool {
        contribution_problem(&self.draft).is_some()
            || model::rating_problem(&self.draft.rating_min, &self.draft.rating_max).is_some()
    }

    fn compose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked() {
            return;
        }
        self.keep = None;
        let ready = model::normalise_ratings(self.draft.clone());
        if ready != self.draft {
            self.load(ready.clone(), window, cx);
        }
        self.sent = Some(ready.clone());
        self.draft = ready.clone();
        self.core
            .read(cx)
            .dispatch(TrainingCommand::ComposeContribution {
                draft: Box::new(ready),
            });
        self.stale = false;
        cx.notify();
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.keep = None;
        self.sent = None;
        self.active_picture = None;
        self.attach_problem = None;
        editor::clear_attachments();
        let core = self.core.read(cx);
        core.dispatch(TrainingCommand::CloseContribution);
        core.dispatch(TrainingCommand::OpenContribution);
    }

    fn sync_active_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let caret = self.body.read(cx).selected_range().start;
        let next = editor::picture_at(&self.draft.body, caret);
        if next != self.active_picture {
            if let Some(pic) = &next {
                if self.caption_input.read(cx).value().as_ref() != pic.alt {
                    let alt = pic.alt.clone();
                    self.caption_syncing = true;
                    self.caption_input
                        .update(cx, |input, cx| input.set_value(alt, window, cx));
                    self.caption_syncing = false;
                }
            }
            self.active_picture = next;
        }
    }

    fn write_body(
        &mut self,
        next_value: String,
        sel_start: usize,
        sel_end: usize,
        focus_body: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.syncing = true;
        self.body.update(cx, |body, cx| {
            body.set_value(next_value.clone(), window, cx);
            body.set_selected_range(sel_start..sel_end, cx);
            if focus_body {
                body.focus(window, cx);
            }
        });
        self.syncing = false;
        self.draft.body = next_value;
        self.sync_active_picture(window, cx);
        self.changed(cx);
    }

    pub(super) fn run_format(
        &mut self,
        action: FormatAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.body.read(cx).selected_range();
        let result = editor::apply_action(&self.draft.body, range.start, range.end, action);
        self.write_body(result.value, result.start, result.end, true, window, cx);
    }

    fn insert_block_at_caret(
        &mut self,
        snippet: &str,
        caret_in_snippet: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if snippet.is_empty() {
            return;
        }
        let range = self.body.read(cx).selected_range();
        let result = editor::insert_block(
            &self.draft.body,
            range.start,
            range.end,
            snippet,
            caret_in_snippet,
        );
        self.write_body(result.value, result.start, result.end, true, window, cx);
    }

    pub(super) fn insert_faction_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let snippet = editor::faction_tabs(&t("training.editor.tabsTitle"));
        let caret = snippet
            .find("### ")
            .and_then(|first| snippet[first..].find("\n\n").map(|off| first + off + 2));
        self.insert_block_at_caret(&snippet, caret, window, cx);
    }

    pub(super) fn edit_active_picture(
        &mut self,
        new_alt: Option<&str>,
        new_align: Option<Option<FigureAlign>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(picture) = self.active_picture.clone() else {
            return;
        };
        let updated = editor::with_picture(&self.draft.body, &picture, new_alt, new_align);
        let hold = picture.start;
        self.syncing = true;
        self.body.update(cx, |body, cx| {
            body.set_value(updated.clone(), window, cx);
            body.set_selected_range(hold..hold, cx);
        });
        self.syncing = false;
        self.draft.body = updated;
        self.active_picture = editor::picture_at(&self.draft.body, hold);
        if let Some(pic) = &self.active_picture {
            if self.caption_input.read(cx).value().as_ref() != pic.alt {
                let alt = pic.alt.clone();
                self.caption_syncing = true;
                self.caption_input
                    .update(cx, |input, cx| input.set_value(alt, window, cx));
                self.caption_syncing = false;
            }
        }
        self.changed(cx);
    }

    fn pick_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        file_picker::pick(
            Pick::file(t("training.editor.image")).filter(
                t("training.contribute.images"),
                &["png", "jpg", "jpeg", "gif", "webp"],
            ),
            window,
            cx,
            |this, path, window, cx| this.attach_paths(&[path], window, cx),
        );
    }

    pub(super) fn attach_paths(
        &mut self,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut inserted = Vec::new();
        let mut problem = None;
        for path in paths {
            match editor::attach_path(path) {
                Ok(attachment) => inserted.push(editor::image_markdown(&attachment.name)),
                Err(err) => problem = Some(err),
            }
        }
        self.attach_problem = problem;
        if !inserted.is_empty() {
            let snippet = inserted.join("\n\n");
            // Land caret on the first inserted picture so the picture bar opens immediately.
            self.insert_block_at_caret(&snippet, Some(0), window, cx);
        } else {
            cx.notify();
        }
    }

    fn attach_pasted_image(&mut self, bytes: Vec<u8>, window: &mut Window, cx: &mut Context<Self>) {
        match editor::attach_bytes("pasted-image.png", bytes) {
            Ok(attachment) => {
                self.attach_problem = None;
                let snippet = editor::image_markdown(&attachment.name);
                self.insert_block_at_caret(&snippet, Some(0), window, cx);
            }
            Err(err) => {
                self.attach_problem = Some(err);
                cx.notify();
            }
        }
    }

    fn remove_attachment(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        editor::detach(name);
        let updated = editor::without_image(&self.draft.body, name);
        let end = updated.len();
        self.write_body(updated, end, end, false, window, cx);
    }

    fn set(&mut self, change: impl FnOnce(&mut ContributionDraft), cx: &mut Context<Self>) {
        change(&mut self.draft);
        self.changed(cx);
    }

    fn input(&self, line: Line) -> &Entity<InputState> {
        &self
            .lines
            .iter()
            .find(|(held, _)| *held == line)
            .expect("every line has an input")
            .1
    }

    /// A labelled multi-select over `(value, label)` options, as the web
    /// contribution form's `MultiSelect` fields; `apply` stores the chosen
    /// values in the draft.
    #[allow(clippy::too_many_arguments)]
    fn tag_select(
        &self,
        id: &'static str,
        label_key: &str,
        options: Vec<(String, String)>,
        selected: Vec<String>,
        apply: impl Fn(&mut ContributionDraft, Vec<String>) + 'static,
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> Div {
        let view = cx.weak_entity();
        let label = t(label_key);
        let control = crate::views::multi_select::multi_select(
            id,
            label.clone(),
            options,
            selected,
            t("common.any"),
            false,
            move |values, _, cx| {
                let _ = view.update(cx, |this, cx| this.set(|draft| apply(draft, values), cx));
            },
            cx,
        );
        // One cell of the web `.training-tag-row` grid (180 px at least).
        field(label, false, control, colors).min_w(px(180.))
    }

    fn form(&self, stacked: bool, colors: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let problem = contribution_problem(&self.draft);
        let rating_issue = model::rating_problem(&self.draft.rating_min, &self.draft.rating_max);
        let view = cx.weak_entity();
        let kind = self.draft.kind;
        let kind_menu = ui::button("training-contribute-kind", t(&model::kind_key(kind)))
            .h(px(33.))
            .px(px(10.))
            .bg(colors.bg)
            .text_size(px(13.))
            .select_arrow()
            .font_weight(FontWeight::NORMAL)
            .accessible_menu({
                let view = view.clone();
                move |menu, _, _| {
                    TrainingKind::ALL
                        .iter()
                        .filter(|option| **option != TrainingKind::Lesson)
                        .fold(menu, |menu, &option| {
                            let view = view.clone();
                            menu.item(
                                PopupMenuItem::new(t(&model::kind_key(option)))
                                    .checked(option == kind)
                                    .on_click(move |_, _, cx| {
                                        let _ = view.update(cx, |this, cx| {
                                            this.set(|draft| draft.kind = option, cx)
                                        });
                                    }),
                            )
                        })
                }
            });
        let level = self.draft.level;
        let level_menu = ui::button(
            "training-contribute-level",
            level.map_or(t("training.contribute.noLevel"), |level| {
                t(model::level_key(level))
            }),
        )
        .h(px(33.))
        .px(px(10.))
        .bg(colors.bg)
        .text_size(px(13.))
        .select_arrow()
        .font_weight(FontWeight::NORMAL)
        .accessible_menu(move |menu, _, _| {
            std::iter::once(None)
                .chain(TrainingLevel::ALL.iter().copied().map(Some))
                .fold(menu, |menu, option| {
                    let view = view.clone();
                    let label = option.map_or(t("training.contribute.noLevel"), |level| {
                        t(model::level_key(level))
                    });
                    menu.item(PopupMenuItem::new(label).checked(option == level).on_click(
                        move |_, _, cx| {
                            let _ = view
                                .update(cx, |this, cx| this.set(|draft| draft.level = option, cx));
                        },
                    ))
                })
        });
        // Topics are chosen by their place in the list; game modes and
        // factions by their names, as the draft stores them.
        let topics = self.tag_select(
            "training-contribute-topics",
            "training.contribute.topics",
            TrainingTopic::ALL
                .iter()
                .enumerate()
                .map(|(index, &topic)| (index.to_string(), t(&model::topic_key(topic))))
                .collect(),
            self.draft
                .topics
                .iter()
                .filter_map(|held| TrainingTopic::ALL.iter().position(|topic| topic == held))
                .map(|index| index.to_string())
                .collect(),
            |draft, values| {
                draft.topics = values
                    .iter()
                    .filter_map(|value| value.parse::<usize>().ok())
                    .filter_map(|index| TrainingTopic::ALL.get(index).copied())
                    .collect();
            },
            colors,
            cx,
        );
        let modes = self.tag_select(
            "training-contribute-modes",
            "training.contribute.modes",
            self.modes
                .iter()
                .map(|mode| (mode.clone(), mode.clone()))
                .collect(),
            self.draft.game_modes.clone(),
            |draft, values| draft.game_modes = values,
            colors,
            cx,
        );
        let factions = self.tag_select(
            "training-contribute-factions",
            "training.contribute.factions",
            FACTIONS
                .iter()
                .map(|(name, key)| ((*name).to_string(), t(key)))
                .collect(),
            self.draft.factions.clone(),
            |draft, values| draft.factions = values,
            colors,
            cx,
        );
        let section = |title: &str| {
            div()
                .flex()
                .flex_col()
                .gap(colors.space(3))
                .py(colors.space(4))
                .when(title != "training.contribute.section.what", |section| {
                    section
                        .mt(colors.space(3))
                        .border_t_1()
                        .border_color(colors.border)
                })
                .child(
                    div()
                        .mb(colors.space(1))
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(colors.text)
                        .child(t(title).to_uppercase()),
                )
        };
        let line = |line: Line, key: &str, required: bool| {
            let label = t(key);
            field(
                label.clone(),
                required,
                Input::new(self.input(line))
                    .small()
                    .min_h(px(38.))
                    .px(px(12.))
                    .bg(colors.surface_raised)
                    .text_size(crate::text_scale::body())
                    .aria_label(label),
                colors,
            )
        };
        let attached = editor::attachments();
        let toolbar = div()
            .id("training-editor-toolbar")
            .role(Role::Toolbar)
            .aria_label(crate::i18n::label("training.contribute.body"))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .children(TOOLBAR_ACTIONS.iter().map(|entry| {
                let label = t(entry.key);
                let action = entry.action;
                let tip = label.clone();
                div()
                    .id(SharedString::from(format!("training-editor-{}", entry.id)))
                    .role(Role::Button)
                    .aria_label(label)
                    .tab_index(0)
                    .cursor_pointer()
                    .min_w(px(26.))
                    .h(px(26.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(colors.radius("sm"))
                    .bg(colors.surface_raised)
                    .border_1()
                    .border_color(colors.border)
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.muted)
                    .hover(|s| s.bg(colors.surface_hover).text_color(colors.text))
                    .focus_visible(|s| s.border_color(colors.accent))
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.run_format(action, window, cx)),
                    )
                    .child(entry.glyph)
            }))
            .child(
                ui::icon_button("training-editor-tabs", "grid", t("training.editor.tabs"))
                    .size(px(26.))
                    .bg(colors.surface_raised)
                    .text_color(colors.muted)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.insert_faction_tabs(window, cx)),
                    ),
            )
            .child(
                ui::icon_button(
                    "training-editor-image",
                    "upload",
                    t("training.editor.image"),
                )
                .size(px(26.))
                .bg(colors.surface_raised)
                .text_color(colors.muted)
                .on_click(cx.listener(|this, _, window, cx| this.pick_image(window, cx))),
            );

        let form_weak = cx.weak_entity();
        let body_area = Textarea::new(&self.body)
            .bg(colors.surface_raised)
            .aria_label(crate::i18n::label("training.contribute.body"))
            .on_paste(move |clipboard, window, cx| {
                let Some(image) = clipboard.entries().iter().find_map(|entry| match entry {
                    ClipboardEntry::Image(image) => Some(image.bytes.clone()),
                    _ => None,
                }) else {
                    return false;
                };
                let form = form_weak.clone();
                window.defer(cx, move |window, cx| {
                    let _ = form.update(cx, |this, cx| this.attach_pasted_image(image, window, cx));
                });
                true
            });

        let picture_bar =
            self.active_picture.as_ref().map(|pic| {
                let current_align = pic.align;
                let placements: [(Option<FigureAlign>, &'static str); 4] = [
                    (None, "training.editor.align.full"),
                    (Some(FigureAlign::Left), "training.editor.align.left"),
                    (Some(FigureAlign::Center), "training.editor.align.center"),
                    (Some(FigureAlign::Right), "training.editor.align.right"),
                ];
                div()
                    .id("training-picture-bar")
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(colors.space(2))
                    .px(colors.space(3))
                    .py(px(6.))
                    .bg(colors.surface_raised)
                    .border_1()
                    .border_color(colors.accent.opacity(0.35))
                    .rounded(colors.radius("md"))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(colors.text)
                            .child(t("training.editor.picture").to_uppercase()),
                    )
                    .child(
                        div().flex_1().min_w(px(160.)).child(
                            Input::new(&self.caption_input)
                                .small()
                                .min_h(px(30.))
                                .bg(colors.bg)
                                .text_size(crate::text_scale::body())
                                .aria_label(crate::i18n::label("training.editor.caption")),
                        ),
                    )
                    .child(
                        div()
                            .id("training-picture-align")
                            .role(Role::Group)
                            .flex()
                            .gap(px(2.))
                            .p(px(2.))
                            .bg(colors.surface)
                            .border_1()
                            .border_color(colors.border)
                            .rounded(colors.radius("sm"))
                            .children(placements.into_iter().enumerate().map(
                                |(ix, (align, key))| {
                                    let active = align == current_align;
                                    let label = t(key);
                                    let ink = if active {
                                        colors.accent_contrast
                                    } else {
                                        colors.text
                                    };
                                    crate::controls::button(("training-picture-align-btn", ix))
                                        .child(placement_glyph(align, ink))
                                        .h(px(26.))
                                        .px(px(8.))
                                        .when(active, |btn| btn.primary())
                                        .selected(active)
                                        .toggled(active)
                                        .tooltip(label.clone())
                                        .accessibility_label(label)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.edit_active_picture(None, Some(align), window, cx)
                                        }))
                                },
                            )),
                    )
            });

        let attachments_list = (!attached.is_empty()).then(|| {
            div()
                .id("training-attachments")
                .role(Role::List)
                .aria_label(crate::i18n::label("training.contribute.images"))
                .flex()
                .flex_wrap()
                .gap(colors.space(2))
                .children(attached.iter().enumerate().map(|(ix, att)| {
                    let name = att.name.clone();
                    let remove_name = att.name.clone();
                    let remove_label =
                        t_args("training.contribute.removeImage", &[("name", &att.name)]);
                    div()
                        .id(("training-attachment", ix))
                        .role(Role::ListItem)
                        .flex()
                        .items_center()
                        .gap(colors.space(2))
                        .w(px(210.))
                        .p(px(6.))
                        .bg(colors.surface_raised)
                        .border_1()
                        .border_color(colors.border)
                        .rounded(colors.radius("sm"))
                        .child(
                            div()
                                .size(px(40.))
                                .flex_none()
                                .rounded(colors.radius("sm"))
                                .overflow_hidden()
                                .bg(colors.color("picture-backdrop"))
                                .child(
                                    crate::http::pictures::img(att.image.clone())
                                        .size_full()
                                        .object_fit(ObjectFit::Cover),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(colors.text)
                                        .truncate()
                                        .child(name),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(colors.muted)
                                        .child(editor::file_size_label(att.size)),
                                ),
                        )
                        .child(
                            ui::icon_button(
                                ("training-attachment-remove", ix),
                                "close",
                                remove_label,
                            )
                            .size(px(26.))
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.remove_attachment(&remove_name, window, cx)
                                },
                            )),
                        )
                }))
        });
        div()
            .flex()
            .flex_col()
            .when(stacked, |node| node.w_full().min_w_0())
            .when(!stacked, |node| node.flex_1().min_w(px(320.)))
            .pt(colors.space(4))
            .px(px(28.))
            .pb(colors.space(3))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("lg"))
            .child(ui::section_head(t("training.contribute.title"), colors).mb(px(24.)))
            .child(
                section("training.contribute.section.what")
                    .child(line(Line::Title, "training.contribute.name", true))
                    .child(line(Line::Summary, "training.contribute.summary", false))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(colors.space(3))
                            .child(field(
                                t("training.contribute.kind"),
                                false,
                                kind_menu,
                                colors,
                            ))
                            .child(field(
                                t("training.contribute.level"),
                                false,
                                level_menu,
                                colors,
                            )),
                    ),
            )
            .child(
                section("training.contribute.section.audience")
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(colors.space(3))
                            .child(line(
                                Line::RatingMin,
                                "training.contribute.ratingMin",
                                false,
                            ))
                            .child(line(
                                Line::RatingMax,
                                "training.contribute.ratingMax",
                                false,
                            )),
                    )
                    .children(rating_issue.map(|issue| {
                        problem_line("training-contribute-rating-problem", t(issue.key()), colors)
                    }))
                    // The web `.training-tag-row`: the three pickers and the
                    // maps field share one row that wraps at 180 px a cell.
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_end()
                            .gap(colors.space(3))
                            .child(topics)
                            .child(modes)
                            .child(factions)
                            .child(
                                line(Line::Maps, "training.contribute.maps", false).min_w(px(180.)),
                            ),
                    ),
            )
            .child(
                section("training.contribute.section.content")
                    .child(line(Line::Url, "training.contribute.url", false))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(colors.muted)
                            .child(crate::i18n::label("training.contribute.urlHint")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                                this.attach_paths(paths.paths(), window, cx);
                            }))
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    this.sync_active_picture(window, cx);
                                    cx.notify();
                                }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .gap(colors.space(2))
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .font_weight(FontWeight(650.))
                                            .text_color(colors.subtle)
                                            .child(t("training.contribute.body").to_uppercase()),
                                    )
                                    .child(toolbar),
                            )
                            .child(body_area)
                            .children(picture_bar)
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(colors.muted)
                                    .child(crate::i18n::label("training.editor.hint")),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(colors.muted)
                            .child(crate::i18n::label("training.contribute.imagesHint")),
                    )
                    .children(self.attach_problem.map(|problem| {
                        problem_line("training-attach-problem", t(problem.key()), colors)
                    }))
                    .children(attachments_list),
            )
            .children(problem.map(|problem| {
                problem_line(
                    "training-contribute-problem",
                    t(match problem {
                        ContributionProblem::NoTitle => "training.contribute.problem.noTitle",
                        ContributionProblem::NoContent => "training.contribute.problem.noContent",
                        ContributionProblem::BadUrl => "training.contribute.problem.badUrl",
                    }),
                    colors,
                )
            }))
            .child(
                div()
                    .flex()
                    .gap(colors.space(3))
                    .mt(colors.space(3))
                    .pt(colors.space(3))
                    .border_t_1()
                    .border_color(colors.border)
                    .child(
                        ui::button(
                            "training-contribute-compose",
                            t("training.contribute.compose"),
                        )
                        .primary()
                        .icon(ui::glyph("edit"))
                        .disabled(self.blocked())
                        .on_click(cx.listener(|this, _, window, cx| this.compose(window, cx))),
                    )
                    .child(
                        ui::button("training-contribute-reset", t("training.contribute.reset"))
                            .on_click(cx.listener(|this, _, _, cx| this.reset(cx))),
                    ),
            )
    }

    fn preview(&self, stacked: bool, colors: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let draft = &self.draft;
        let preview = TrainingResource {
            id: "contribution-preview".into(),
            title: if draft.title.is_empty() {
                t("training.contribute.untitled")
            } else {
                draft.title.clone()
            },
            summary: draft.summary.clone(),
            kind: draft.kind,
            level: draft.level,
            url: draft.url.clone(),
            author: self.author.clone(),
            game_modes: draft.game_modes.clone(),
            topics: draft.topics.clone(),
            maps: draft.maps.clone(),
            factions: draft.factions.clone(),
            ..Default::default()
        };
        let mut facts: Vec<(String, String)> = Vec::new();
        if let Some(level) = draft.level {
            facts.push((t("training.detail.level"), t(model::level_key(level))));
        }
        let value = |text: &str| match model::parse_rating(text) {
            model::RatingInput::Value(value) => i32::try_from(value).ok(),
            _ => None,
        };
        if let Some(band) = model::band(value(&draft.rating_min), value(&draft.rating_max)) {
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
        if !draft.game_modes.is_empty() {
            facts.push((t("training.detail.modes"), draft.game_modes.join(", ")));
        }
        if !draft.maps.is_empty() {
            facts.push((t("training.detail.maps"), draft.maps.join(", ")));
        }
        if !draft.factions.is_empty() {
            facts.push((
                t("training.detail.factions"),
                draft
                    .factions
                    .iter()
                    .map(|name| model::faction_key(name).map_or(name.clone(), t))
                    .collect::<Vec<_>>()
                    .join(", "),
            ));
        }
        if !draft.topics.is_empty() {
            facts.push((
                t("training.detail.topics"),
                draft
                    .topics
                    .iter()
                    .map(|topic| t(&model::topic_key(*topic)))
                    .collect::<Vec<_>>()
                    .join(", "),
            ));
        }
        let post = self.post.clone().filter(|_| !self.stale);
        let has_attachments = !editor::attachments().is_empty();
        let outline = model::guide_outline(&draft.body);
        let segments = model::guide_segments(&outline.body);
        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .when(stacked, |node| node.w_full().min_w_0())
            .when(!stacked, |node| node.flex_1().min_w(px(320.)).self_start())
            // A panel as tall as what it shows, under a small-capital
            // eyebrow, as the web preview.
            .pt(colors.space(4))
            .px(px(28.))
            .pb(colors.space(4))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("lg"))
            .child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight(650.))
                    .text_color(colors.subtle)
                    .child(t("training.contribute.preview").to_uppercase()),
            )
            .children(post.map(|post| {
                div()
                    .flex()
                    .flex_col()
                    .gap(colors.space(2))
                    .when(!self.signed_in && has_attachments, |wrap| {
                        wrap.child(problem_line(
                            "training-contribute-images-signin",
                            t("training.contribute.imagesNeedSignIn"),
                            colors,
                        ))
                    })
                    .child(post_preview(
                        "training-contribute",
                        &post,
                        PostOptions {
                            destination: Destination::Github,
                            // Only offered when the client can send it itself;
                            // everybody else opens it prefilled in a browser.
                            submit: self.signed_in.then_some(&self.submit),
                            copied: (self.copied, false),
                        },
                        colors,
                        cx,
                    ))
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .p(px(9.))
                    .w(px(300.))
                    .child(cards::art(
                        "training-contribute-art",
                        &preview,
                        true,
                        None,
                        &HashMap::new(),
                        colors,
                    ))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_clamp(2)
                            .text_ellipsis()
                            .child(preview.title.clone()),
                    )
                    .when(!preview.summary.is_empty(), |card| {
                        card.child(
                            div()
                                .text_size(px(12.))
                                .text_color(colors.muted)
                                .line_clamp(2)
                                .text_ellipsis()
                                .child(preview.summary.clone()),
                        )
                    })
                    .when(
                        preview.summary.is_empty() && !preview.author.is_empty(),
                        |card| {
                            card.child(
                                div()
                                    .mt(px(-5.))
                                    .text_size(px(12.))
                                    .text_color(colors.muted)
                                    .child(preview.author.clone()),
                            )
                        },
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(11.))
                    .font_weight(FontWeight(650.))
                    .text_color(colors.muted)
                    .child(ui::icon(cards::kind_icon(draft.kind), 13.))
                    .child(t(&model::kind_key(draft.kind)).to_uppercase()),
            )
            .when(!facts.is_empty(), |aside| {
                aside.child(ui::facts("training-contribute-facts", facts, colors))
            })
            .child(if draft.body.trim().is_empty() {
                div()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(crate::i18n::label("training.contribute.previewEmpty"))
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .gap(colors.space(3))
                    .text_size(px(15.))
                    .children(segments.into_iter().enumerate().map(|(index, segment)| {
                        match segment {
                            GuideSegment::Markdown(text) => {
                                TextView::markdown(("training-contribute-text", index), text)
                                    .selectable(true)
                                    .on_link_click(|href, _, _, cx| {
                                        TrainingView::open_url(href, cx)
                                    })
                                    .image_source(|uri| {
                                        if let Some(local) = editor::local_image(uri.as_ref()) {
                                            ImageSource::from(local)
                                        } else if let Some(url) = model::https_url(uri.as_ref()) {
                                            ImageSource::from(url)
                                        } else {
                                            ImageSource::from(std::sync::Arc::new(
                                                Image::from_bytes(ImageFormat::Png, Vec::new()),
                                            ))
                                        }
                                    })
                                    .into_any_element()
                            }
                            GuideSegment::Video { href, label } => {
                                detail::video_line(1000 + index, &href, &label, colors)
                                    .into_any_element()
                            }
                        }
                    }))
                    .into_any_element()
            })
    }
}

impl PostHost for ContributeForm {
    fn copied(&mut self, _body: bool, cx: &mut Context<Self>) {
        self.copied = true;
        cx.notify();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let draft = model::normalise_ratings(self.draft.clone());
        let images = editor::draft_images_for(&draft.body);
        self.core.read(cx).dispatch(GuidesCommand::Submit {
            draft: Box::new(draft),
            images,
        });
    }
}

impl Render for ContributeForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let stacked = window.viewport_size().width <= px(1100.);
        div()
            .id("training-contribute")
            .flex()
            .when(stacked, |node| node.flex_col().items_stretch())
            .when(!stacked, |node| node.flex_wrap().items_start())
            .gap(colors.space(4))
            .text_size(px(13.))
            .child(self.form(stacked, &colors, cx))
            .child(self.preview(stacked, &colors, cx))
    }
}

/// The web editor's placement picture (`MarkdownField.tsx`, a 16 by 14
/// outline drawing): the picture as a frame, text as lines beside or below.
fn placement_glyph(align: Option<FigureAlign>, ink: Hsla) -> Div {
    const STROKE: f32 = 1.4;
    let frame = |x: f32, y: f32, w: f32, h: f32| {
        div()
            .absolute()
            .left(px(x - STROKE / 2.))
            .top(px(y - STROKE / 2.))
            .w(px(w + STROKE))
            .h(px(h + STROKE))
            .border(px(STROKE))
            .border_color(ink)
            .rounded(px(1.5))
    };
    let line = |x1: f32, x2: f32, y: f32| {
        div()
            .absolute()
            .left(px(x1 - STROKE / 2.))
            .top(px(y - STROKE / 2.))
            .w(px(x2 - x1 + STROKE))
            .h(px(STROKE))
            .rounded_full()
            .bg(ink)
    };
    let parts = match align {
        None => vec![frame(2., 3., 12., 7.)],
        Some(FigureAlign::Left) => vec![
            frame(2., 3., 6., 5.),
            line(10., 14., 4.),
            line(10., 14., 7.),
            line(2., 14., 11.),
        ],
        Some(FigureAlign::Center) => vec![frame(4.5, 3., 7., 5.), line(2., 14., 11.)],
        Some(FigureAlign::Right) => vec![
            frame(8., 3., 6., 5.),
            line(2., 6., 4.),
            line(2., 6., 7.),
            line(2., 14., 11.),
        ],
    };
    div()
        .relative()
        .flex_none()
        .w(px(16.))
        .h(px(14.))
        .children(parts)
}
