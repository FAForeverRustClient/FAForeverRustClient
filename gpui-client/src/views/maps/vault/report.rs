use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::WindowExt;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::t;
use crate::theme::tokens;

use super::button;

const VAULT_SUPPORT: &str = "https://discord.gg/vvMBTncG3p";

pub(in crate::views) fn open(
    kind: &'static str,
    name: String,
    facts: Vec<(&'static str, String)>,
    window: &mut Window,
    cx: &mut App,
) {
    let mut lines = vec![format!("{}: {name}", t(kind))];
    lines.extend(
        facts
            .into_iter()
            .filter(|(_, value)| !value.trim().is_empty())
            .map(|(key, value)| format!("{}: {value}", t(key))),
    );
    let report = cx.new(|_| Report {
        details: lines.join("\n").into(),
        copied: false,
    });
    window.open_dialog(cx, move |dialog, window, _| {
        dialog
            .title(t("vault.report.title"))
            .width((window.viewport_size().width - px(32.)).clamp(px(240.), px(520.)))
            .child(report.clone())
    });
}

struct Report {
    details: SharedString,
    copied: bool,
}

impl Render for Report {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = tokens(cx).clone();
        let copy = if self.copied {
            "vault.report.copied"
        } else {
            "vault.report.copy"
        };
        div()
            .flex()
            .flex_col()
            .gap(theme.space(3))
            .text_size(px(13.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.space(2))
                    .p(theme.space(3))
                    .rounded(theme.radius("md"))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.surface_raised)
                    .child(gpui_kit::base::SelectableText::new(
                        "vault-report-details",
                        self.details.clone(),
                    ))
                    .child(div().self_end().child(button("report-copy", copy).on_click(
                        cx.listener(|this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                this.details.to_string(),
                            ));
                            this.copied = true;
                            cx.notify();
                        }),
                    ))),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t("vault.report.lead")),
            )
            .child(
                div()
                    .text_color(theme.muted)
                    .child(t("vault.report.instructions")),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap(theme.space(2))
                    .child(button("report-cancel", "vault.report.cancel").on_click(
                        |_, window, cx| {
                            window.close_dialog(cx);
                        },
                    ))
                    .child(
                        button("report-support", "vault.report.headToDiscord")
                            .primary()
                            .on_click(|_, _, cx| cx.open_url(VAULT_SUPPORT)),
                    ),
            )
    }
}
