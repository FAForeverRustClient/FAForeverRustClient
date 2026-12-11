use gpui_kit::component::dialog::{Dialog, DialogEntrance};

use super::*;
use crate::theme::{icon, Tokens};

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
        .child(icon(glyph).size(px(15.)))
        .child(t(key).to_uppercase())
}

pub(super) fn host_width(window: &Window) -> f32 {
    (f32::from(window.viewport_size().width) - 48.).clamp(240., 1440.)
}

pub(super) fn host_grid_height(window: &Window) -> f32 {
    ((f32::from(window.viewport_size().height) * 0.94).min(1000.) - 222.).max(260.)
}
