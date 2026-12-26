//! Small building blocks the Training tab's sections share: a pressable
//! surface with keyboard, hover, focus and accessibility wiring, filter chips,
//! section headings, labelled facts and the quiet empty-state panel.

use std::rc::Rc;

use crate::controls::Button;
use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::theme::Tokens;

/// What pressing something does. Shared between the click, the keyboard and
/// the screen reader's activation.
pub type Press = Rc<dyn Fn(&mut Window, &mut App)>;

/// A surface that acts like a button: a tab stop with a visible focus ring,
/// a hover state, Enter and Space, and a screen reader label.
pub fn pressable(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    colors: &Tokens,
    press: Press,
) -> Stateful<Div> {
    let (click, key, a11y) = (press.clone(), press.clone(), press);
    let hover = colors.surface_hover;
    let ring = colors.accent;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .tab_index(0)
        .cursor_pointer()
        .border_1()
        .border_color(colors.border.opacity(0.))
        .rounded(colors.radius("md"))
        .hover(move |style| style.bg(hover))
        .focus_visible(move |style| style.border_color(ring))
        .on_click(move |_, window, cx| click(window, cx))
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if event.keystroke.modifiers.modified() {
                return;
            }
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                key(window, cx);
                cx.stop_propagation();
            }
        })
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
            a11y(window, cx)
        })
}

/// A compact button with a label, the size the rest of the client uses.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    crate::controls::button(id)
        .h(px(32.))
        .px(px(12.))
        .label(label)
}

/// An icon-only button, labelled for screen readers and with a tooltip.
pub fn icon_button(id: impl Into<ElementId>, icon: &str, label: impl Into<SharedString>) -> Button {
    let label = label.into();
    crate::controls::button(id)
        .size(px(32.))
        .icon(glyph(icon))
        .tooltip(label.clone())
        .accessibility_label(label)
}

/// One of the web client's own outline icons, by its `Icon.tsx` name.
pub fn glyph(name: &str) -> Icon {
    crate::theme::icon(name)
}

pub fn icon(name: &str, size: f32) -> Icon {
    glyph(name).size(px(size))
}

/// A filter chip: on, off, or off and empty (it would find nothing).
pub fn chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    empty: bool,
    colors: &Tokens,
    press: Press,
) -> Stateful<Div> {
    let label = label.into();
    pressable(id, label.clone(), colors, press)
        .aria_toggled(if active {
            Toggled::True
        } else {
            Toggled::False
        })
        .px(px(13.))
        .py(px(5.))
        .line_height(px(17.))
        .rounded(colors.radius("pill"))
        .border_color(if active { colors.accent } else { colors.border })
        .when(empty && !active, |chip| chip.border_dashed())
        .bg(if active {
            colors.accent
        } else if empty {
            colors.surface_raised.opacity(0.)
        } else {
            colors.surface_raised
        })
        .text_size(px(12.))
        .font_weight(FontWeight(if active { 650. } else { 550. }))
        .text_color(if active {
            colors.accent_contrast
        } else if empty {
            colors.subtle
        } else {
            colors.muted
        })
        .child(label)
}

/// A labelled row of chips.
pub fn chip_row(label: String, colors: &Tokens, chips: Vec<Stateful<Div>>) -> Div {
    // The web `training-chip-row`: one label column in small capitals for
    // every row, so the chips of all rows start on one line.
    div()
        .flex()
        .items_center()
        .gap(colors.space(4))
        .child(
            div()
                .w(px(112.))
                .flex_none()
                .text_size(px(11.))
                .font_weight(FontWeight(650.))
                .text_color(colors.subtle)
                .child(label.to_uppercase()),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .flex_1()
                .min_w_0()
                .children(chips),
        )
}

/// A section's heading line, with room for tools at its far end.
pub fn section_head(title: String, colors: &Tokens) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(colors.space(3))
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::BOLD)
                .text_color(colors.text)
                .child(title),
        )
}

/// Facts as label over value, side by side with hairlines between them.
pub fn facts(
    id: impl Into<ElementId>,
    rows: Vec<(String, String)>,
    colors: &Tokens,
) -> Stateful<Div> {
    let count = rows.len();
    div()
        .id(id)
        .role(Role::List)
        .flex()
        .flex_wrap()
        .gap_y(colors.space(2))
        .children(rows.into_iter().enumerate().map(|(index, (label, value))| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .min_w(px(96.))
                .max_w(px(320.))
                .px(colors.space(3))
                .when(index + 1 < count, |fact| {
                    fact.border_r_1().border_color(colors.border)
                })
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(colors.muted)
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(colors.text)
                        .truncate()
                        .child(value),
                )
        }))
}

/// A panel for a section with nothing to list: an icon, a heading, a lead and
/// the ways out.
pub fn empty_panel(
    id: impl Into<ElementId>,
    glyph: &'static str,
    title: String,
    lead: Option<String>,
    actions: Vec<AnyElement>,
    colors: &Tokens,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Status)
        .flex()
        .flex_col()
        .items_center()
        .gap(colors.space(3))
        .p(colors.space(4))
        .py(px(64.))
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
        .rounded(colors.radius("lg"))
        .child(div().text_color(colors.muted).child(icon(glyph, 26.)))
        .child(
            div()
                .text_size(px(17.))
                .font_weight(FontWeight::BOLD)
                .text_color(colors.text)
                .child(title),
        )
        .when_some(lead, |panel, lead| {
            panel.child(
                div()
                    .max_w(px(360.))
                    .text_center()
                    .text_size(px(13.))
                    .line_height(px(21.))
                    .text_color(colors.muted)
                    .child(lead),
            )
        })
        .when(!actions.is_empty(), |panel| {
            panel.child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(colors.space(2))
                    .children(actions),
            )
        })
}

/// A one-line state under a heading: loading, nothing here, failed.
pub fn state_line(id: impl Into<ElementId>, text: String, colors: &Tokens) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Status)
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(colors.space(3))
        .px(colors.space(4))
        .py(colors.space(3))
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
        .rounded(colors.radius("md"))
        .text_size(px(13.))
        .text_color(colors.muted)
        .child(text)
}
