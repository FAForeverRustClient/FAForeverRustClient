//! Checkbox labels as the web client draws them.
//!
//! The web client's checkbox labels (`.toolbar-check`, `.option-check`,
//! `.check-field`, `.chat-toggle`) are 12 px in the muted colour; the search
//! panels' (`.search-panel-check`) are 13 px. The kit's own label takes the
//! body size and text colour instead.
//!
//! The kit's `Checkbox::label` also puts the text in a box that clips at 1.25
//! times the text size. Where Inter is not installed the client draws in the
//! system font (Segoe UI on Windows), whose letters reach about 1.33 times
//! the size, so the bottoms of g, p, y and the like were cut off. The label
//! here sits in its own line box of 1.35, which fits them.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::*;

use crate::theme::tokens;

/// The web client's usual checkbox label size.
const LABEL_SIZE: f32 = 12.;
/// The search panels' checkbox label size (`.search-panel-check`).
const SEARCH_PANEL_LABEL_SIZE: f32 = 12.;

pub trait CheckboxText {
    /// The visible label, which is also what a screen reader announces, as
    /// with `Checkbox::label`: 12 px, muted.
    fn text_label(self, cx: &App, label: impl Into<SharedString>) -> Self;

    /// A label in a vault or replay search panel: 12 px, text colour.
    fn search_panel_label(self, cx: &App, label: impl Into<SharedString>) -> Self;
}

impl CheckboxText for Checkbox {
    fn text_label(self, cx: &App, label: impl Into<SharedString>) -> Self {
        labelled(self, label.into(), LABEL_SIZE, tokens(cx).muted)
    }

    fn search_panel_label(self, cx: &App, label: impl Into<SharedString>) -> Self {
        labelled(self, label.into(), SEARCH_PANEL_LABEL_SIZE, tokens(cx).text)
    }
}

fn labelled(checkbox: Checkbox, label: SharedString, size: f32, color: Hsla) -> Checkbox {
    checkbox.accessibility_label(label.clone()).child(
        div()
            .text_size(px(size))
            .line_height(relative(1.35))
            .text_color(color)
            .child(label),
    )
}
