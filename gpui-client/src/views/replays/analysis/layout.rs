//! The frame every Insights tab shares: the sizes of the dialog and its
//! side navigation, a pane's toolbar, table cards, empty states and the small
//! player marks.

use gpui_kit::component::button::ButtonVariants;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::theme::{icon, tokens, Tokens};

/// The navigation beside the contents, and its icon-only form.
const RAIL_WIDTH: f32 = 204.;
const RAIL_WIDTH_COMPACT: f32 = 56.;
/// Below this dialog width the navigation shows icons only.
const RAIL_COMPACT_BELOW: f32 = 900.;
/// Below this dialog height the heading band is lower.
const HEADER_COMPACT_BELOW: f32 = 620.;

/// `min(1480px, 96vw)`.
pub(super) fn dialog_width(window: &Window) -> f32 {
    (f32::from(window.viewport_size().width) * 0.96).min(1480.)
}

/// `92vh` less the 1 px border on both sides.
pub(super) fn dialog_height(window: &Window) -> f32 {
    (f32::from(window.viewport_size().height) * 0.92 - 2.).max(320.)
}

pub(super) fn rail_is_compact(window: &Window) -> bool {
    dialog_width(window) < RAIL_COMPACT_BELOW
}

pub(super) fn rail_width(window: &Window) -> f32 {
    if rail_is_compact(window) {
        RAIL_WIDTH_COMPACT
    } else {
        RAIL_WIDTH
    }
}

/// Clear space around a tab's contents. Never less than the scrollbar that
/// stands in it, see [`beside_scrollbar`].
pub(super) fn content_padding(window: &Window) -> f32 {
    if rail_is_compact(window) {
        16.
    } else {
        20.
    }
}

/// The heading band with the map and the game's facts.
pub(super) fn header_height(window: &Window) -> f32 {
    if dialog_height(window) < HEADER_COMPACT_BELOW {
        64.
    } else {
        84.
    }
}

/// What is left for a tab's contents beside the navigation.
pub(super) fn content_width(window: &Window) -> f32 {
    (dialog_width(window) - 2. - rail_width(window) - 2. * content_padding(window)).max(200.)
}

/// What is left for a tab's contents under the heading.
pub(super) fn content_height(window: &Window) -> f32 {
    (dialog_height(window) - header_height(window) - 2. * content_padding(window)).max(200.)
}

/// A tab's contents under its tools. The navigation names the tab, so the
/// contents carry no title.
pub(super) fn tab_pane(tools: Option<AnyElement>, body: impl IntoElement, cx: &App) -> AnyElement {
    let colors = tokens(cx);
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap(colors.space(3))
        .children(tools.map(|tools| {
            div()
                .flex()
                .flex_none()
                .justify_end()
                .min_h(px(32.))
                .child(div().min_w_0().child(tools))
        }))
        .child(body)
        .into_any_element()
}

/// Room for a scrolling body whose scrollbar stands in the dialog's padding,
/// beside the cards. The body keeps [`GUTTER`](crate::scrollbars::GUTTER) clear
/// on its right, so its cards end where everything else does.
pub(super) fn beside_scrollbar(body: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .mr(-crate::scrollbars::GUTTER)
        .child(body)
}

/// A table's column: its share of the row, so the columns spread evenly.
pub(super) fn column(share: f32) -> Div {
    div().w(relative(share)).min_w_0()
}

/// A rounded card for rows. `fill` gives it the rest of the pane, which a
/// virtual list needs: it has no height of its own and would collapse (#904).
pub(super) fn table_card(fill: bool, cx: &App) -> Div {
    let colors = tokens(cx);
    div()
        .flex()
        .flex_col()
        .when(fill, |card| card.flex_1())
        .min_h_0()
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
        .rounded(colors.radius("lg"))
        .overflow_hidden()
}

/// The quiet line of column names over a table's rows.
pub(super) fn table_head(colors: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(colors.space(3))
        .px(px(14.))
        .h(px(34.))
        .border_b_1()
        .border_color(colors.border)
        .text_size(px(12.))
        .text_color(colors.muted)
}

/// One row under [`table_head`], on the same columns.
pub(super) fn table_row(id: impl Into<ElementId>, colors: &Tokens) -> Stateful<Div> {
    let hover = colors.surface_hover;
    div()
        .id(id)
        .w_full()
        .flex()
        .items_center()
        .gap(colors.space(3))
        .px(px(14.))
        .py(px(8.))
        .border_b_1()
        .border_color(colors.border.opacity(0.5))
        .hover(move |style| style.bg(hover))
        .text_size(px(13.))
}

/// A line over the rows that belong together, such as a team's.
pub(super) fn group_head(title: String, colors: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .px(px(14.))
        .py(px(6.))
        .bg(colors.surface_raised)
        .border_b_1()
        .border_color(colors.border.opacity(0.5))
        .text_size(px(12.))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
}

/// What a tab shows in place of its contents, in the middle of the pane.
pub(super) fn empty_state(icon_name: &str, text: String, cx: &App) -> Div {
    let colors = tokens(cx);
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(colors.space(3))
        .px(colors.space(4))
        .py(px(56.))
        .text_size(px(13.))
        .text_color(colors.muted)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(44.))
                .rounded(px(22.))
                .bg(colors.surface_raised)
                .child(icon(icon_name).size(px(20.))),
        )
        .child(div().max_w(px(460.)).text_center().child(text))
}

/// The dot in a player's in-game colour.
pub(super) fn player_dot(color: Hsla, colors: &Tokens) -> Div {
    div()
        .size(px(10.))
        .flex_none()
        .rounded(px(5.))
        .bg(color)
        .border_1()
        .border_color(colors.border_strong)
}

/// A player in a chart's legend. Pressing it hides or shows them.
pub(super) fn player_pill(
    id: impl Into<ElementId>,
    name: String,
    color: Hsla,
    hidden: bool,
    cx: &App,
) -> crate::controls::Button {
    let colors = tokens(cx);
    crate::controls::button(id)
        .ghost()
        .h(px(28.))
        .px(px(10.))
        .border_1()
        .border_color(colors.border)
        .rounded(colors.radius("pill"))
        .bg(colors.surface_raised)
        .when(hidden, |pill| pill.opacity(0.45))
        .accessibility_label(name.clone())
        .toggled(!hidden)
        .child(
            div()
                .flex()
                .items_center()
                .min_w_0()
                .gap(px(6.))
                .text_size(px(12.))
                .child(player_dot(color, colors))
                .child(div().min_w_0().truncate().child(name)),
        )
}

/// The box around a row of [`segment`]s.
pub(super) fn segments(id: impl Into<ElementId>, colors: &Tokens) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .gap(px(2.))
        .p(px(3.))
        .rounded(colors.radius("md"))
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
}

/// One choice of a segmented control, as a tab. The caller adds the click and
/// the arrow keys.
pub(super) fn segment(
    id: impl Into<ElementId>,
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
        .track_focus(&focus.clone().tab_stop(active))
        .flex()
        .flex_none()
        .items_center()
        .h(px(26.))
        .px(px(12.))
        .rounded(colors.radius("sm"))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if active { text } else { colors.muted })
        .when(active, |tab| tab.bg(colors.surface_raised))
        .hover(move |style| style.text_color(text))
        .focus_visible(move |style| style.bg(hover).text_color(text))
        .cursor_pointer()
        .child(label)
}
