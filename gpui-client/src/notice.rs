//! One line of state above a list or a panel, as the web client's
//! `StatusNotice` (`ui/src/design-system/status-notice.css`): an icon, a
//! sentence and the way out on the right. A failure carries the error colour
//! on its icon, its border and a faint wash, never on the text alone.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::controls::Button;
use crate::theme::{color_mix, icon, tokens};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// A fact worth a line, neither progress nor failure.
    Info,
    /// Something is on its way.
    Busy,
    /// Something failed; give it a way out in `action`.
    Error,
}

#[derive(IntoElement)]
pub struct StatusNotice {
    id: ElementId,
    tone: Tone,
    text: SharedString,
    detail: Option<SharedString>,
    actions: Vec<Button>,
}

impl StatusNotice {
    pub fn new(id: impl Into<ElementId>, tone: Tone, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            tone,
            text: text.into(),
            detail: None,
            actions: Vec::new(),
        }
    }

    /// The reason as it was sent, shown on hover, so a bug report can still
    /// quote the original. Nothing to show when it is empty.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        let detail = detail.into();
        self.detail = (!detail.trim().is_empty()).then_some(detail);
        self
    }

    /// The way out: Retry, Reconnect, Clear filters. The notice sizes it.
    pub fn action(mut self, action: Button) -> Self {
        self.actions.push(action);
        self
    }

    pub fn actions(mut self, actions: impl IntoIterator<Item = Button>) -> Self {
        self.actions.extend(actions);
        self
    }
}

impl RenderOnce for StatusNotice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let error = self.tone == Tone::Error;
        let error_text = colors.color("error-text");
        div()
            .id(self.id)
            .role(if error { Role::Alert } else { Role::Status })
            .aria_label(self.text.clone())
            .when_some(self.detail.clone(), |notice, detail| {
                notice.aria_description(detail)
            })
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap_x(colors.space(3))
            .gap_y(colors.space(2))
            .min_h(px(40.))
            .pl(colors.space(3))
            .pr(colors.space(2))
            .py(colors.space(2))
            .border_1()
            .rounded(colors.radius("md"))
            .text_size(px(13.))
            .line_height(relative(1.4))
            .map(|notice| {
                if error {
                    notice
                        .text_color(colors.text)
                        .bg(colors.surface.blend(colors.error.opacity(0.08)))
                        .border_color(color_mix(colors.error, 0.4, colors.border))
                } else {
                    notice
                        .text_color(colors.muted)
                        .bg(colors.surface)
                        .border_color(colors.border)
                }
            })
            .child(
                icon(match self.tone {
                    Tone::Info => "info",
                    Tone::Busy => "refresh",
                    Tone::Error => "alert",
                })
                .size(px(15.))
                .flex_none()
                .text_color(if error { error_text } else { colors.muted }),
            )
            .child(
                div()
                    .id("status-notice-text")
                    .flex_1()
                    .flex_basis(px(240.))
                    .min_w_0()
                    .when_some(self.detail, |text, detail| {
                        text.tooltip(move |window, cx| {
                            Tooltip::new(detail.clone()).build(window, cx)
                        })
                    })
                    .child(self.text),
            )
            .when(!self.actions.is_empty(), |notice| {
                notice.child(
                    div()
                        .flex()
                        .flex_none()
                        .gap(colors.space(2))
                        .ml_auto()
                        // `.status-notice-actions > button`.
                        .children(
                            self.actions
                                .into_iter()
                                .map(|action| action.h(px(28.)).px(px(10.)).text_size(px(12.))),
                        ),
                )
            })
    }
}
