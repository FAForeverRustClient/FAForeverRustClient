//! Dropdown menus a screen reader can open.
//!
//! GPUI Kit's `DropdownMenu::dropdown_menu` opens its popover when the
//! pointer presses the trigger or when Enter or Space reach it, but the
//! trigger button itself has no click listener. GPUI reports the
//! accessibility Click action (UI Automation's Invoke) only for elements with
//! one, so Narrator and other screen readers could not open these menus.
//!
//! `accessible_menu` gives the trigger a click listener that does nothing.
//! That is enough: GPUI then reports Click, and a screen reader's Click on an
//! element without an accessibility handler is replayed as a left press and
//! release at the element's centre, which the kit's popover already opens on.
//! The button does not stop that press, so pointer, keyboard, focus and the
//! menu itself behave exactly as with `dropdown_menu`.

use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu, PopupMenu};
use gpui_kit::*;

/// `dropdown_menu` with an accessible click: the same builder, popover and
/// look.
pub trait AccessibleMenu: Sized {
    /// A menu anchored at the trigger's top left corner.
    fn accessible_menu(
        self,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> impl IntoElement {
        self.accessible_menu_with_anchor(Anchor::TopLeft, build)
    }

    /// A menu anchored at the given corner of the trigger.
    fn accessible_menu_with_anchor(
        self,
        anchor: impl Into<Anchor>,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> impl IntoElement;
}

impl AccessibleMenu for Button {
    fn accessible_menu_with_anchor(
        self,
        anchor: impl Into<Anchor>,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> impl IntoElement {
        self.on_click(|_, _, _| {})
            .dropdown_menu_with_anchor(anchor, build)
    }
}
