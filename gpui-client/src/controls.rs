//! Kit buttons drawn with the web client's button text.
//!
//! The web client's buttons (`.btn-primary`, `.btn-ghost`, `.btn-danger`)
//! write their label at weight 500; the kit's leave it at the body weight.
//! Every button in the client starts here so the weight is set once. A button
//! that the web draws at the body weight (a select, a list row) sets
//! `FontWeight::NORMAL` after this.

use gpui_kit::component::button::Button;
use gpui_kit::component::Disableable;
use gpui_kit::prelude::*;
use gpui_kit::*;

/// A kit button with the web client's label weight.
pub fn button(id: impl Into<ElementId>) -> Button {
    Button::new(id).font_weight(FontWeight::MEDIUM)
}

/// A button label sized to the active body density (14 px Comfortable, 13 px
/// Compact), bypassing the kit's fixed `text_sm` (14 px) label wrapper.
pub trait ControlLabel: Sized {
    fn body_label(self, label: impl Into<SharedString>) -> Self;
}

impl ControlLabel for Button {
    fn body_label(self, label: impl Into<SharedString>) -> Self {
        let label = label.into();
        self.accessibility_label(label.clone()).child(
            div()
                .min_w_0()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(crate::text_scale::body())
                .child(label),
        )
    }
}

/// The web client's disabled primary button: the same white block at 60 %
/// (`.btn-primary:disabled { opacity: 0.6 }`). The kit's own disabled
/// primary is a faint tint with grey text, which reads as a different button.
pub trait PrimaryDisabled: Sized {
    fn primary_disabled(self, disabled: bool, cx: &App) -> Self;
}

impl PrimaryDisabled for Button {
    fn primary_disabled(self, disabled: bool, cx: &App) -> Self {
        let colors = crate::theme::tokens(cx);
        let (accent, contrast) = (colors.accent, colors.accent_contrast);
        self.disabled(disabled).when(disabled, |button| {
            button.bg(accent).text_color(contrast).opacity(0.6)
        })
    }
}
