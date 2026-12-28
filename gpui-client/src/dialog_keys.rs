//! Enter in a dialog.
//!
//! The kit binds Enter to a dialog's OK, and OK closes a dialog that says
//! nothing else about it. A text field passes Enter on once it has reported
//! it, so searching for a player in the player card closed the card (#910),
//! and Enter in any other form closed the form. The web client's dialogs do
//! not listen for Enter at all: the focused field or button does.
//!
//! So Enter means nothing to a dialog here. A question whose OK it should
//! press puts [`confirms_on_enter`] in the dialog.

use gpui_kit::prelude::*;
use gpui_kit::*;

/// The kit's own name for a dialog (`gpui_base::dialog`).
const DIALOG: &str = "Dialog";
const QUESTION: &str = "FafQuestion";

/// Call after `gpui_kit::init`: of two bindings in one context the later wins.
pub fn install(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", NoAction, Some(DIALOG)),
        KeyBinding::new(
            "enter",
            gpui_kit::base::actions::Confirm { secondary: false },
            Some(QUESTION),
        ),
    ]);
}

/// Holds the focus of a question without fields, where Enter is its OK. Focus
/// `handle` when the dialog opens; Tab moves on to the buttons as always.
pub fn confirms_on_enter(handle: &FocusHandle) -> impl IntoElement {
    div()
        .absolute()
        .size_0()
        .key_context(QUESTION)
        .track_focus(handle)
}
