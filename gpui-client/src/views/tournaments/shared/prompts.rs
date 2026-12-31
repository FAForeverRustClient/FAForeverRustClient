use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::button::{ButtonVariant, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable, Sizable, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::t;
use crate::theme::tokens;

/// Ask for confirmation with the native alert dialog.
pub fn ask_confirm(
    question: impl Into<String>,
    danger: bool,
    window: &mut Window,
    cx: &mut App,
    on_confirm: impl Fn(&mut Window, &mut App) + 'static,
) {
    let question = question.into();
    let on_confirm = Rc::new(on_confirm);
    let enter = cx.focus_handle();
    let first = Cell::new(true);
    window.open_alert_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            enter.focus(window, cx);
        }
        let on_confirm = on_confirm.clone();
        dialog
            .centered()
            .confirm()
            .child(crate::dialog_keys::confirms_on_enter(&enter))
            .title(t("tournaments.dialog.confirmTitle"))
            .description(question.clone())
            .cancel_text(t("common.cancel"))
            .ok_text(t("tournaments.dialog.confirm"))
            .ok_variant(if danger {
                ButtonVariant::Danger
            } else {
                ButtonVariant::Primary
            })
            .width(px(420.).min(window.viewport_size().width - px(32.)))
            .on_ok(move |_, window, cx| {
                let run = on_confirm.clone();
                window.defer(cx, move |window, cx| run(window, cx));
                true
            })
    });
}

/// Optional heading, numeric validation and length limit for a short answer.
#[derive(Default)]
pub struct TextOptions {
    pub title: Option<String>,
    pub numeric: bool,
    pub max_length: Option<usize>,
    pub validator: Option<AnswerValidator>,
}

type AnswerValidator = Rc<dyn Fn(&str) -> bool>;

type Save = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// Prompt with a selected prefill, then pass one trimmed, nonempty answer back.
pub fn ask_text(
    question: impl Into<String>,
    value: impl Into<String>,
    options: TextOptions,
    window: &mut Window,
    cx: &mut App,
    save: impl Fn(String, &mut Window, &mut App) + 'static,
) {
    let question = question.into();
    let title = options.title.clone().unwrap_or_else(|| question.clone());
    let value = value.into();
    let form = cx.new(|cx| TextPrompt::new(question, value, options, Rc::new(save), window, cx));
    let first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            let input = form.read(cx).input.clone();
            input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        }
        let colors = tokens(cx);
        crate::controls::dialog_frame(dialog, cx)
            .title(title.clone())
            .centered()
            .p(colors.space(3) * 2.)
            .rounded(colors.radius("xl"))
            .width(px(420.).min(window.viewport_size().width - px(32.)))
            .child(form.clone())
    });
}

struct TextPrompt {
    question: String,
    show_question: bool,
    numeric: bool,
    max_length: usize,
    validator: Option<AnswerValidator>,
    input: Entity<InputState>,
    save: Save,
    submitted: bool,
    _input_changes: Subscription,
}

impl TextPrompt {
    fn new(
        question: String,
        value: String,
        options: TextOptions,
        save: Save,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let max_length = options.max_length.unwrap_or(60);
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(value)
                .validate(move |text, _| text.encode_utf16().count() <= max_length)
        });
        let changes = cx.subscribe_in(
            &input,
            window,
            |this, input, event, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. }
                    if input.update(cx, |input, cx| {
                        input.marked_text_range(window, cx).is_none()
                    }) =>
                {
                    this.submit(window, cx);
                }
                _ => {}
            },
        );
        Self {
            question,
            show_question: options.title.is_some(),
            numeric: options.numeric,
            max_length,
            validator: options.validator,
            input,
            save,
            submitted: false,
            _input_changes: changes,
        }
    }

    fn answer(&self, cx: &App) -> Option<String> {
        let value = self.input.read(cx).value();
        let answer = value.trim();
        (!answer.is_empty()
            && value.encode_utf16().count() <= self.max_length
            && (!self.numeric || answer.parse::<f64>().is_ok_and(f64::is_finite))
            && self
                .validator
                .as_ref()
                .is_none_or(|validate| validate(answer)))
        .then(|| answer.to_string())
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.submitted {
            return;
        }
        if let Some(answer) = self.answer(cx) {
            self.submitted = true;
            window.close_dialog(cx);
            (self.save)(answer, window, cx);
        }
    }
}

impl Render for TextPrompt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx);
        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .when(self.show_question, |form| {
                form.child(div().text_color(colors.muted).child(self.question.clone()))
            })
            .child(
                Input::new(&self.input)
                    .small()
                    .min_h(px(38.))
                    .text_size(crate::text_scale::body())
                    .bg(colors.surface_raised)
                    .rounded(colors.radius("sm"))
                    .aria_label(self.question.clone()),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(colors.space(2))
                    .child(
                        crate::controls::button("tourney-prompt-cancel")
                            .h(px(32.))
                            .label(t("common.cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        crate::controls::button("tourney-prompt-save")
                            .h(px(32.))
                            .primary()
                            .label(t("tournaments.ffa.save"))
                            .disabled(self.answer(cx).is_none())
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
    }
}
