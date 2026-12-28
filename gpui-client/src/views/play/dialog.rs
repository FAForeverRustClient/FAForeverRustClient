use gpui_kit::component::dialog::{Dialog, DialogEntrance};

use super::*;
use crate::theme::{icon, Tokens};
use gpui_kit::component::Icon;

pub(super) fn surface(dialog: Dialog, width: f32, padding: f32, cx: &App) -> Dialog {
    let colors = tokens(cx);
    dialog
        .centered()
        .entrance(DialogEntrance::None)
        .width(px(width))
        .p(px(padding))
        .bg(colors.surface)
        .border_color(colors.border)
        .rounded(colors.radius("xl"))
}

pub(super) fn title(text: String, size: f32) -> Div {
    div()
        .pr(px(24.))
        .text_size(px(size))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

/// Sets `dialog`'s heading paired with [`close_button`] and hides `gpui-kit`'s
/// built-in close button.
pub(super) fn titled(dialog: Dialog, text: String, size: f32, cx: &App) -> Dialog {
    dialog.close_button(false).title(
        div()
            .w_full()
            .flex()
            .items_start()
            .gap(px(8.))
            .child(title(text, size).pr_0().min_w_0().flex_1())
            .child(close_button(cx)),
    )
}

/// A dialog's close button, matching `gpui-kit`'s built-in one with a
/// pointing-hand cursor.
fn close_button(cx: &App) -> impl IntoElement {
    let colors = tokens(cx);
    let (hover, accent, text, muted, radius) = (
        colors.surface_hover,
        colors.accent,
        colors.text,
        colors.muted,
        colors.radius("sm"),
    );
    gpui_kit::base::DialogClose::new()
        .flex_none()
        .trigger(move |button| {
            button
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(gpui_kit::transparent_black())
                .rounded(radius)
                .text_color(muted)
                .cursor_pointer()
                .hover(move |style| style.bg(hover).text_color(text))
                .focus_visible(move |style| style.bg(hover).border_color(accent).text_color(text))
                .accessibility_label(t("common.close"))
                .child(icon("close").size(px(14.)))
        })
}

pub(super) fn footer(colors: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .flex_wrap()
        .items_center()
        .justify_end()
        .gap(colors.space(2))
        .pt(colors.space(3))
        .border_t_1()
        .border_color(colors.border)
}

pub(super) fn host_column(colors: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .min_h_0()
        .gap(colors.space(2))
        .p(px(10.))
        .rounded(colors.radius("lg"))
        .border_1()
        .border_color(colors.border)
}

pub(super) fn column_title(key: &str, glyph: &'static str, colors: &Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .min_h(px(22.))
        .gap(px(7.))
        .text_color(colors.muted)
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(icon(glyph).size(px(14.)))
        .child(t(key).to_uppercase())
}

pub(super) fn host_width(window: &Window) -> f32 {
    (f32::from(window.viewport_size().width) - 32.).clamp(240., 1440.)
}

pub(super) fn host_grid_height(window: &Window) -> f32 {
    ((f32::from(window.viewport_size().height) * 0.94).min(1000.) - 222.).max(260.)
}

/// The strip around a column's [`host_tab`]s (`.section-tabs`).
pub(super) fn host_tabs(id: &'static str, key: &'static str, colors: &Tokens) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::TabList)
        .aria_label(crate::i18n::label(key))
        .flex()
        .flex_none()
        .gap(px(4.))
        .border_b_1()
        .border_color(colors.border)
}

/// One tab of a host column (`.host-map-tabs button`): words over a 2 px
/// underline, without a box, the tabs sharing the width. The caller adds the
/// click and the arrow keys.
pub(super) fn host_tab(
    id: &'static str,
    label: String,
    active: bool,
    focus: &FocusHandle,
    colors: &Tokens,
) -> Stateful<Div> {
    let (text, hover) = (colors.text, colors.surface_hover);
    div()
        .id(id)
        .role(Role::Tab)
        .aria_label(label.clone())
        .aria_selected(active)
        // One Tab stop for the strip; arrows move between the tabs.
        .track_focus(&focus.clone().tab_stop(active))
        .flex_1()
        .min_w_0()
        .h(px(30.))
        .mb(px(-1.))
        .px(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.))
        .font_weight(FontWeight(550.))
        .border_b_2()
        .border_color(text.opacity(if active { 1. } else { 0. }))
        .text_color(if active { text } else { colors.muted })
        .hover(move |style| style.text_color(text))
        .focus_visible(move |style| style.bg(hover).text_color(text))
        .cursor_pointer()
        .child(div().min_w_0().truncate().child(label))
}

/// A host column's search field (`.host-column-search`).
pub(super) fn host_search(state: &Entity<InputState>, key: &str, colors: &Tokens) -> Input {
    input(state, key)
        .min_h(px(28.))
        .h(px(28.))
        .text_size(px(11.))
        .gap(px(8.))
        .bg(colors.bg)
        .prefix(icon("search").size(px(13.)).text_color(colors.muted))
}

/// The button beside it (`.host-map-filter-button`), filled while `count` is
/// not zero.
pub(super) fn host_menu_button(
    id: &'static str,
    key: &str,
    glyph: &'static str,
    count: usize,
    colors: &Tokens,
) -> Button {
    let label = t(key);
    let name = if count > 0 {
        format!("{label} ({count})")
    } else {
        label.clone()
    };
    crate::controls::button(id)
        .h(px(28.))
        .px(px(10.))
        .rounded(colors.radius("md"))
        .font_weight(FontWeight(550.))
        .accessibility_label(name)
        .map(|button| {
            if count > 0 {
                button.primary()
            } else {
                button.bg(colors.bg).border_color(colors.border_strong)
            }
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(11.5))
                .child(icon(glyph).size(px(13.)))
                .child(label)
                .when(count > 0, |row| {
                    row.child(
                        div()
                            .min_w(px(15.))
                            .h(px(15.))
                            .px(px(4.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(colors.radius("pill"))
                            .bg(colors.color("accent-glow"))
                            .text_size(px(11.))
                            .child(count.to_string()),
                    )
                }),
        )
}

/// A button under a host column's list (`.host-col-action-btn`).
pub(super) fn host_action(id: &'static str, key: &'static str, glyph: Option<Icon>) -> Button {
    let label = crate::i18n::label(key);
    crate::controls::button(id)
        .h(px(35.))
        .px(px(10.))
        .font_weight(FontWeight(550.))
        .accessibility_label(label.clone())
        .child(
            div()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(7.))
                .text_size(px(12.5))
                .children(glyph)
                .child(div().min_w_0().truncate().child(label)),
        )
}

/// A short field in the row over the columns (`.host-password-input`,
/// `.number-input`).
pub(super) fn small_input(state: &Entity<InputState>, key: &str, colors: &Tokens) -> Input {
    input(state, key)
        .min_h(px(28.))
        .h(px(28.))
        .text_size(px(12.))
        .rounded(colors.radius("sm"))
        .bg(colors.bg)
}

/// The accent edge of the chosen row in a list (`.host-map-row.active`). The
/// row is `relative`.
pub(super) fn chosen_edge(colors: &Tokens) -> Div {
    div()
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .w(px(3.))
        .bg(colors.accent)
}
