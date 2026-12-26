//! The submission form, a port of `ui/src/features/events/EventSubmitDialog.tsx`:
//! what the catalogue needs, asked once. The button opens a prefilled GitHub
//! issue in the browser; the player sends it. Times are typed in local time
//! and converted to UTC (see `submission.rs`).

use std::cell::Cell;

use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{Disableable, WindowExt};

use super::submission::{
    submission_block, submission_issue_url, submission_problem, DraftRecurrence, EventDraft,
    ORIGINS, RECURRENCES,
};
use super::*;

/// Widest the dialog gets, as `.event-submit-modal`.
const DIALOG_WIDTH: f32 = 620.;

/// Smallest width of a field before the form wraps to fewer columns.
const FIELD_MIN_WIDTH: f32 = 160.;

/// Open the form, unless a dialog is already open.
pub(super) fn open(submit_url: String, window: &mut Window, cx: &mut Context<EventsView>) {
    if window.has_active_dialog(cx) {
        return;
    }
    let form = cx.new(|cx| SubmitForm::new(submit_url, window, cx));
    let first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            form.read(cx).title.focus_handle(cx).focus(window, cx);
        }
        dialog
            .title(t("events.submit.title"))
            .width(px(
                (f32::from(window.viewport_size().width) - 40.).min(DIALOG_WIDTH)
            ))
            .child(form.clone())
    });
}

struct SubmitForm {
    submit_url: String,
    title: Entity<InputState>,
    day: Entity<InputState>,
    time: Entity<InputState>,
    end_time: Entity<InputState>,
    host: Entity<InputState>,
    summary: Entity<TextareaState>,
    link_label: Entity<InputState>,
    link_url: Entity<InputState>,
    category: EventCategory,
    origin: EventOrigin,
    recurrence: DraftRecurrence,
    preview: bool,
    _subscriptions: Vec<Subscription>,
}

fn text_input(window: &mut Window, cx: &mut App, placeholder: String) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
}

impl SubmitForm {
    fn new(submit_url: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let title = text_input(window, cx, t("events.submit.namePlaceholder"));
        // Typed in the regional order, with the pattern while empty and a
        // calendar to pick from, as the web form's `DateInput`.
        let day = crate::views::date_input::date_state("", window, cx);
        let time = text_input(window, cx, "19:00".into());
        let end_time = text_input(window, cx, "23:00".into());
        let host = text_input(window, cx, t("events.submit.hostPlaceholder"));
        let summary = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(2)
                .placeholder(t("events.submit.summaryPlaceholder"))
        });
        let link_label = text_input(window, cx, t("events.submit.linkLabelPlaceholder"));
        let link_url = text_input(window, cx, "https://discord.gg/...".into());
        let mut subscriptions: Vec<Subscription> = [
            &title,
            &day,
            &time,
            &end_time,
            &host,
            &link_label,
            &link_url,
        ]
        .into_iter()
        .map(|input| {
            cx.subscribe(input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
        })
        .collect();
        subscriptions.push(cx.subscribe(&summary, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        }));
        let draft = EventDraft::default();
        Self {
            submit_url,
            title,
            day,
            time,
            end_time,
            host,
            summary,
            link_label,
            link_url,
            category: draft.category,
            origin: draft.origin,
            recurrence: draft.recurrence,
            preview: false,
            _subscriptions: subscriptions,
        }
    }

    fn draft(&self, cx: &App) -> EventDraft {
        let value = |input: &Entity<InputState>| input.read(cx).value().to_string();
        EventDraft {
            title: value(&self.title),
            day: crate::views::date_input::date_value(&self.day, cx),
            time: value(&self.time),
            end_time: value(&self.end_time),
            category: self.category,
            origin: self.origin,
            host: value(&self.host),
            summary: self.summary.read(cx).value().to_string(),
            link_label: value(&self.link_label),
            link_url: value(&self.link_url),
            recurrence: self.recurrence,
        }
    }
}

/// A labelled field: the label over the control, as `.event-submit-form label`.
fn field(label: String, control: impl IntoElement, wide: bool, cx: &App) -> Div {
    let colors = tokens(cx);
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .min_w_0()
        .when(wide, |node| node.w_full())
        .when(!wide, |node| {
            node.flex_1()
                .flex_basis(px(FIELD_MIN_WIDTH))
                .min_w(px(FIELD_MIN_WIDTH))
        })
        .child(
            div()
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(label),
        )
        .child(control)
}

fn input(state: &Entity<InputState>, label: &str, bg: Hsla) -> Input {
    Input::new(state)
        .small()
        .min_h(px(32.))
        .bg(bg)
        .text_size(crate::text_scale::body())
        .aria_label(label.to_string())
}

impl Render for SubmitForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let draft = self.draft(cx);
        let problem = submission_problem(&draft);
        let url = problem
            .is_none()
            .then(|| submission_issue_url(&self.submit_url, &draft))
            .flatten();
        let untimed = draft.time.trim().is_empty();

        let weak = cx.weak_entity();
        let category = choice_menu(
            "event-submit-category",
            t(super::present::category_label(self.category)),
            t("events.submit.category"),
            CATEGORIES
                .iter()
                .map(|&(category, key, _)| (category, t(key)))
                .collect(),
            self.category,
            false,
            move |category, _, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.category = category;
                    cx.notify();
                });
            },
        );
        let weak = cx.weak_entity();
        let origin = choice_menu(
            "event-submit-origin",
            t(super::present::origin_label(self.origin)),
            t("events.submit.origin"),
            ORIGINS
                .iter()
                .map(|&(origin, key)| (origin, t(key)))
                .collect(),
            self.origin,
            false,
            move |origin, _, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.origin = origin;
                    cx.notify();
                });
            },
        );
        let weak = cx.weak_entity();
        let recurrence_label = RECURRENCES
            .iter()
            .find(|(recurrence, _)| *recurrence == self.recurrence)
            .map_or_else(String::new, |(_, key)| t(key));
        let recurrence = choice_menu(
            "event-submit-recurrence",
            recurrence_label,
            t("events.submit.recurrence"),
            RECURRENCES
                .iter()
                .map(|&(recurrence, key)| (recurrence, t(key)))
                .collect(),
            self.recurrence,
            false,
            move |recurrence, _, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.recurrence = recurrence;
                    cx.notify();
                });
            },
        );

        let name = t("events.submit.name");
        let day = t("events.submit.day");
        let start = t("events.submit.time");
        let end = t("events.submit.endTime");
        let host = t("events.submit.host");
        let summary = t("events.submit.summary");
        let link_label = t("events.submit.linkLabel");
        let link_url = t("events.submit.linkUrl");
        let form = div()
            .flex()
            .flex_wrap()
            .gap(colors.space(3))
            .child(field(
                name.clone(),
                input(&self.title, &name, colors.bg),
                true,
                cx,
            ))
            .child(field(
                day.clone(),
                crate::views::date_input::date_input(
                    "event-submit-day",
                    &self.day,
                    input(&self.day, &day, colors.bg),
                    false,
                    cx,
                ),
                false,
                cx,
            ))
            .child(field(
                start.clone(),
                input(&self.time, &start, colors.bg),
                false,
                cx,
            ))
            .child(field(
                end.clone(),
                input(&self.end_time, &end, colors.bg).disabled(untimed),
                false,
                cx,
            ))
            .child(field(t("events.submit.category"), category, false, cx))
            .child(field(t("events.submit.origin"), origin, false, cx))
            .child(field(t("events.submit.recurrence"), recurrence, false, cx))
            .child(field(
                host.clone(),
                input(&self.host, &host, colors.bg),
                false,
                cx,
            ))
            .child(field(
                summary.clone(),
                Textarea::new(&self.summary)
                    .bg(colors.bg)
                    .aria_label(summary),
                true,
                cx,
            ))
            .child(field(
                link_label.clone(),
                input(&self.link_label, &link_label, colors.bg),
                false,
                cx,
            ))
            .child(field(
                link_url.clone(),
                input(&self.link_url, &link_url, colors.bg),
                true,
                cx,
            ));

        // The entry itself, shown on request: somebody who knows the format can
        // check it, and somebody who does not can see the client did the work.
        let preview = self.preview;
        // `.event-submit-preview pre`: the raw entry on the raised surface,
        // 12 px inside, in the code font.
        let preview_block = preview.then(|| {
            crate::scrollbars::panel(
                div()
                    .id("event-submit-preview-text")
                    .max_h(px(220.))
                    .overflow_y_scroll()
                    .p(colors.space(3))
                    .bg(colors.surface_raised)
                    .border_1()
                    .border_color(colors.border)
                    .rounded(colors.radius("sm"))
                    .text_size(px(12.))
                    .font_family(
                        gpui_kit::component::Theme::global(cx)
                            .mono_font_family
                            .clone(),
                    )
                    .child(submission_block(&draft)),
                None,
            )
        });

        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .text_size(px(13.))
            .child(
                div()
                    .text_color(colors.muted)
                    .child(crate::i18n::label("events.submit.intro")),
            )
            .child(form)
            .child(
                // `<details>`: a quiet 12 px disclosure line, not a button.
                div()
                    .id("event-submit-preview")
                    .role(Role::Button)
                    .aria_label(crate::i18n::label("events.submit.preview"))
                    .aria_expanded(preview)
                    .mt(px(4.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .hover(|style| style.text_color(colors.text))
                    .child(
                        crate::theme::icon(if preview {
                            "chevronDown"
                        } else {
                            "chevronRight"
                        })
                        .size(px(12.)),
                    )
                    .child(crate::i18n::label("events.submit.preview"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.preview = !preview;
                        cx.notify();
                    })),
            )
            .children(preview_block)
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(crate::i18n::label("events.submit.explain")),
            )
            .children(problem.map(|key| {
                let message = t(key);
                div()
                    .id("event-submit-problem")
                    .role(Role::Alert)
                    .aria_label(message.clone())
                    .text_size(px(12.))
                    .text_color(colors.color("error-text"))
                    .child(message)
            }))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(colors.space(2))
                    .child(
                        crate::controls::button("event-submit-cancel")
                            .h(px(32.))
                            .label(crate::i18n::label("common.cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        crate::controls::button("event-submit-open")
                            .h(px(32.))
                            .primary()
                            .icon(IconName::ExternalLink)
                            .label(crate::i18n::label("events.submit.open"))
                            .disabled(url.is_none())
                            .on_click(move |_, window, cx| {
                                if let Some(url) = &url {
                                    cx.open_url(url);
                                    window.close_dialog(cx);
                                }
                            }),
                    ),
            )
    }
}
