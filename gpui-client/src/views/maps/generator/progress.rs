//! Progress text and failure notices for map generation.
//!
//! Mirrors `ui/src/features/maps/GeneratorProgress.tsx` and
//! `ui/src/shared/components/GeneratorFailure.tsx`.

use faf_domain::state::GeneratorStatus;
use gpui_kit::component::button::Button;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args};
use crate::theme::{icon, tokens};
use crate::views::leaderboard::format::plain_error;

/// Plain-language failure sentence wrapping the cleaned-up reason.
pub(in crate::views) fn failure_message(reason: &str) -> String {
    let plain = plain_error(reason);
    t_args("replays.detail.generationFailed", &[("error", &plain)])
}

/// Narrate a [`GeneratorStatus`] for the dialog loading state or Maps tab bar.
pub(in crate::views) fn format_progress(status: &GeneratorStatus) -> Option<String> {
    match status {
        GeneratorStatus::Idle => None,
        GeneratorStatus::Preparing => Some(t("maps.generate.preparing")),
        GeneratorStatus::ResolvingVersion => Some(t("maps.generate.lookingUp")),
        GeneratorStatus::Downloading {
            version,
            downloaded_bytes,
            total_bytes,
        } => {
            if let Some(total) = total_bytes.filter(|value| *value > 0) {
                let percent = (u64::from(*downloaded_bytes) * 100 / u64::from(total)).min(100);
                Some(t_args(
                    "maps.generate.downloadingPercent",
                    &[("version", version), ("percent", &percent.to_string())],
                ))
            } else {
                Some(t_args("maps.generate.downloading", &[("version", version)]))
            }
        }
        GeneratorStatus::Generating { version, detail } => Some(t_args(
            "maps.generate.generatingWith",
            &[("version", version), ("detail", detail)],
        )),
        GeneratorStatus::Generated { maps } => {
            Some(t_args("maps.generate.ready", &[("maps", &maps.join(", "))]))
        }
        GeneratorStatus::Cancelled => Some(t("maps.generate.cancelled")),
        GeneratorStatus::Failed { reason } => Some(failure_message(reason)),
    }
}

/// Error notice for a failed generator run: web `StatusNotice` (`is-error`)
/// with alert icon, plain sentence, raw reason on hover tooltip, and optional
/// Retry and Dismiss actions.
pub(in crate::views) fn failure_notice(
    id: impl Into<ElementId>,
    reason: &str,
    retry: Option<Button>,
    dismiss: Option<Button>,
    cx: &App,
) -> AnyElement {
    let colors = tokens(cx);
    let message = failure_message(reason);
    let raw_detail = reason.to_string();
    let has_actions = retry.is_some() || dismiss.is_some();
    div()
        .id(id)
        .role(Role::Alert)
        .aria_label(message.clone())
        .flex()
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
        .border_color(colors.border.blend(colors.error.opacity(0.4)))
        .bg(colors.surface.blend(colors.error.opacity(0.08)))
        .child(
            icon("alert")
                .size(px(15.))
                .flex_none()
                .text_color(colors.color("error-text")),
        )
        .child(
            div()
                .id("generator-failure-text")
                .flex_1()
                .min_w(px(140.))
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(colors.text)
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(raw_detail.clone()).build(window, cx)
                })
                .child(message),
        )
        .when(has_actions, |node| {
            node.child(
                div()
                    .flex_none()
                    .ml_auto()
                    .flex()
                    .items_center()
                    .gap(colors.space(2))
                    .children(retry.map(|btn| btn.h(px(28.)).px(px(10.)).text_size(px(12.))))
                    .children(dismiss.map(|btn| btn.h(px(28.)).px(px(10.)).text_size(px(12.)))),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use faf_domain::state::GeneratorStatus;

    use super::{failure_message, format_progress};
    use crate::i18n::{lock_language, set_language};

    #[test]
    fn failure_message_rewords_transport_errors_plainly() {
        let _lock = lock_language();
        set_language("en");

        let raw = "error sending request for url (https://github.com/FAForever/Neroxis-Map-Generator/releases/download/1.12.0/NeroxisGen_1.12.0.jar)";
        let sentence = failure_message(raw);
        assert!(!sentence.contains("error sending request"));
        assert!(sentence.starts_with("Could not generate map:"));

        let exit_code = failure_message("the generator exited with code 1");
        assert!(exit_code.contains("The generator exited with code 1."));
    }

    #[test]
    fn format_progress_covers_every_stage() {
        let _lock = lock_language();
        set_language("en");

        assert!(format_progress(&GeneratorStatus::Idle).is_none());
        assert!(format_progress(&GeneratorStatus::Preparing).is_some());
        assert!(format_progress(&GeneratorStatus::ResolvingVersion).is_some());
        assert_eq!(
            format_progress(&GeneratorStatus::Downloading {
                version: "1.22.2".into(),
                downloaded_bytes: 50,
                total_bytes: Some(200),
            })
            .as_deref(),
            Some("Downloading map generator 1.22.2: 25%")
        );
        assert_eq!(
            format_progress(&GeneratorStatus::Downloading {
                version: "1.22.2".into(),
                downloaded_bytes: 50,
                total_bytes: None,
            })
            .as_deref(),
            Some("Downloading map generator 1.22.2")
        );
        assert_eq!(
            format_progress(&GeneratorStatus::Cancelled).as_deref(),
            Some("Generation cancelled.")
        );
    }
}
