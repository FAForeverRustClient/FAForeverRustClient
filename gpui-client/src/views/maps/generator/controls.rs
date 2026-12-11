//! Reusable form rows and pickers for the map generator dialog.
//!
//! Mirrors `GenerateMapControls.tsx`, `MultiSelect.tsx` and `RangeSlider.tsx`
//! using GPUI Kit primitives (`Button`, `Slider`) and the shared multi-select.

use crate::menu::AccessibleMenu;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::slider::{Slider, SliderState};
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::theme::{icon, tokens};

pub(super) const CONTROL_HEIGHT: Pixels = px(34.);
const LABEL_WIDTH: Pixels = px(154.);

/// One labelled option row with a fixed 154 px label column, optional info
/// tooltip, optional superseded dimming, and a flexible control column.
pub(super) fn row(
    id: impl Into<ElementId>,
    label: String,
    hint: Option<String>,
    superseded: bool,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    row_aligned(id, label, hint, superseded, px(0.), control, cx)
}

/// Labelled row with a vertical label offset (for density sliders whose 16 px
/// readout sits above the 34 px track).
pub(super) fn density_row(
    id: impl Into<ElementId>,
    label: String,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    row_aligned(id, label, None, false, px(16.), control, cx)
}

fn row_aligned(
    id: impl Into<ElementId>,
    label: String,
    hint: Option<String>,
    superseded: bool,
    label_top_offset: Pixels,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    let colors = tokens(cx);
    let label_col = div()
        .w(LABEL_WIDTH)
        .flex_none()
        .min_h(CONTROL_HEIGHT)
        .mt(label_top_offset)
        .flex()
        .items_center()
        .gap(px(4.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(label),
        )
        .children(hint.map(|hint_text| {
            Button::new((id.into(), "hint"))
                .ghost()
                .xsmall()
                .w(px(16.))
                .h(px(20.))
                .p_0()
                .icon(icon("info").size(px(13.)).text_color(colors.subtle))
                .accessibility_label(hint_text.clone())
                .tooltip(hint_text)
        }));

    div()
        .flex()
        .items_start()
        .gap(px(6.))
        .min_w_0()
        .when(superseded, |node| node.opacity(0.55))
        .child(label_col)
        .child(div().flex_1().min_w_0().child(control))
}

/// Two-column form grid matching `.generate-map-grid-2col` (`gap: 14px 20px`).
pub(super) fn two_col_grid(items: Vec<AnyElement>) -> Div {
    let mut rows = div().flex().flex_col().gap(px(14.));
    let mut iter = items.into_iter();
    while let Some(left) = iter.next() {
        let right = iter.next();
        rows = rows.child(
            div()
                .flex()
                .items_start()
                .gap(px(20.))
                .min_w_0()
                .child(div().flex_1().flex_basis(px(0.)).min_w_0().child(left))
                .child(match right {
                    Some(item) => div().flex_1().flex_basis(px(0.)).min_w_0().child(item),
                    None => div().flex_1().flex_basis(px(0.)).min_w_0(),
                }),
        );
    }
    rows
}

/// Horizontal 1 px divider between option groups, absorbing spare column height
/// just like `.generate-map-divider { margin: auto 0; }`.
pub(super) fn divider(cx: &App) -> Div {
    div()
        .w_full()
        .flex_1()
        .min_h(px(13.))
        .flex()
        .items_center()
        .child(div().w_full().h(px(1.)).bg(tokens(cx).border))
}

/// Recessed `--color-bg` frame shared by generator inputs and triggers.
pub(super) fn recessed_box(child: impl IntoElement, cx: &App) -> Div {
    let colors = tokens(cx);
    div()
        .flex_1()
        .min_w_0()
        .bg(colors.bg)
        .rounded(colors.radius("md"))
        .child(child)
}

/// Single-select dropdown menu backed by the client's `AccessibleMenu` trigger, styled as
/// `.select-trigger` (`bg: --color-bg`, `border: --color-border`, 34 px).
pub(super) fn select_menu<T: Clone + PartialEq + 'static>(
    id: impl Into<ElementId>,
    aria_label: String,
    current: T,
    choices: Vec<(T, String)>,
    disabled: bool,
    on_select: impl Fn(T, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let colors = tokens(cx);
    let current_label = choices
        .iter()
        .find(|(value, _)| *value == current)
        .map(|(_, label)| label.clone())
        .unwrap_or_default();
    let on_select = Rc::new(on_select);
    div()
        .w_full()
        .bg(colors.bg)
        .rounded(colors.radius("md"))
        .child(
            Button::new(id)
                .ghost()
                .w_full()
                .h(CONTROL_HEIGHT)
                .px(px(10.))
                .border_1()
                .border_color(colors.border)
                .rounded(colors.radius("md"))
                .disabled(disabled)
                .accessibility_label(format!("{aria_label}: {current_label}"))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(colors.space(2))
                        .min_w_0()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.))
                                .text_color(colors.text)
                                .child(current_label),
                        )
                        .child(
                            icon("chevronDown")
                                .size(px(13.))
                                .flex_none()
                                .text_color(colors.muted),
                        ),
                )
                .accessible_menu(move |menu, _, _| {
                    choices.iter().fold(menu, |menu, (value, label)| {
                        let value = value.clone();
                        let checked = value == current;
                        let select = on_select.clone();
                        menu.item(
                            PopupMenuItem::new(label.clone())
                                .checked(checked)
                                .on_click(move |_, window, cx| select(value.clone(), window, cx)),
                        )
                    })
                }),
        )
}

/// The shared multi-select (`views/multi_select.rs`) for the generator's
/// option lists, whose values are their labels. Selecting nothing means
/// "random / any" (`any_label`).
#[allow(clippy::too_many_arguments)]
pub(super) fn multi_select(
    id: &'static str,
    label: String,
    options: Vec<String>,
    selected: Vec<String>,
    any_label: String,
    disabled: bool,
    on_change: impl Fn(Vec<String>, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let options = options
        .into_iter()
        .map(|option| (option.clone(), option))
        .collect();
    crate::views::multi_select::multi_select(
        id, label, options, selected, any_label, disabled, on_change, cx,
    )
}

/// Closed-scale density range slider (`0..=127` bins) with live percentage
/// readout above the 34 px track (`.generate-map-row-density`).
pub(super) fn density_slider(
    label: String,
    readout: String,
    unbounded: bool,
    slider: &Entity<SliderState>,
    disabled: bool,
    cx: &App,
) -> Div {
    let colors = tokens(cx);
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .child(
            div()
                .h(px(16.))
                .pr(px(4.))
                .flex()
                .items_center()
                .justify_end()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if unbounded {
                    colors.subtle
                } else {
                    colors.text
                })
                .child(readout),
        )
        .child(
            div()
                .h(CONTROL_HEIGHT)
                .mx(px(4.))
                .flex()
                .items_center()
                .child(
                    Slider::new(slider)
                        .horizontal()
                        .w_full()
                        // Unbounded, the kit's fill would cover the whole
                        // track: draw it in the rail's strong border colour,
                        // as `.range-slider.is-unbounded` drops the fill.
                        .when(unbounded, |slider| slider.bg(colors.border_strong))
                        .disabled(disabled)
                        .accessibility_label(label),
                ),
        )
}
