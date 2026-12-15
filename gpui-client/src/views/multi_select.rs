//! The checkbox list behind a trigger, as `ui/src/design-system/MultiSelect.tsx`:
//! the map generator's style pickers and the Training contribution's topics,
//! game modes and factions.

use gpui_kit::component::scroll::ScrollableElement;
use std::rc::Rc;

use crate::checkbox::CheckboxText;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::Disableable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_count};
use crate::theme::{icon, tokens};

/// The trigger's height, as the web `.search-panel-control`.
const CONTROL_HEIGHT: Pixels = px(34.);

/// A multi-select trigger with its checkbox popover.
///
/// `options` are `(value, label)` pairs and `selected` holds values, as the
/// web component's `MultiSelectOption` (values compare without regard to
/// ASCII case). Selecting nothing shows `any_label`, one choice shows its
/// label, more show the count; the trigger's border strengthens while
/// anything is chosen and its filter icon sits at the right edge.
#[allow(clippy::too_many_arguments)]
pub(in crate::views) fn multi_select(
    id: &'static str,
    label: String,
    options: Vec<(String, String)>,
    selected: Vec<String>,
    any_label: String,
    disabled: bool,
    on_change: impl Fn(Vec<String>, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let colors = tokens(cx);
    let summary = match selected.as_slice() {
        [] => any_label,
        [only] => options
            .iter()
            .find(|(value, _)| value.eq_ignore_ascii_case(only))
            .map_or_else(|| only.clone(), |(_, label)| label.clone()),
        many => t_count("designSystem.multiSelect.count", many.len() as i64),
    };
    let active_border = if selected.is_empty() {
        colors.border
    } else {
        colors.border_strong
    };
    let trigger = crate::controls::button(SharedString::from(format!("{id}-trigger")))
        .ghost()
        .w_full()
        .h(CONTROL_HEIGHT)
        .px(px(10.))
        .bg(colors.bg)
        .border_1()
        .border_color(active_border)
        .rounded(colors.radius("md"))
        .disabled(disabled)
        .accessibility_label(format!("{label}: {summary}"))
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
                        .child(summary),
                )
                .child(
                    icon("filter")
                        .size(px(13.))
                        .flex_none()
                        .text_color(colors.muted),
                ),
        );

    if disabled {
        return trigger.into_any_element();
    }

    let on_change = Rc::new(on_change);
    let mut trigger_style = StyleRefinement::default();
    trigger_style.size.width = Some(relative(1.0).into());
    Popover::new(id)
        .anchor(Anchor::TopLeft)
        .trigger_style(trigger_style)
        .trigger(trigger)
        .content(move |_, _, cx| {
            let colors = tokens(cx).clone();
            let options = options.clone();
            let selected = selected.clone();
            let on_change = on_change.clone();
            div()
                .flex()
                .flex_col()
                .gap(colors.space(1))
                .w(px(240.))
                .when(options.is_empty(), |node| {
                    node.child(
                        div()
                            .p(colors.space(2))
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(t("designSystem.multiSelect.empty")),
                    )
                })
                .when(!options.is_empty(), |node| {
                    let selected_for_list = selected.clone();
                    let change_for_list = on_change.clone();
                    node.child(
                        div()
                            .id(SharedString::from(format!("{id}-scroll")))
                            .max_h(px(240.))
                            .overflow_y_scrollbar()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .children(options.into_iter().enumerate().map(
                                |(ix, (value, label))| {
                                    let is_checked = selected_for_list
                                        .iter()
                                        .any(|entry| entry.eq_ignore_ascii_case(&value));
                                    let current = selected_for_list.clone();
                                    let change = change_for_list.clone();
                                    div().px(colors.space(1)).py(px(3.)).child(
                                        Checkbox::new((id, ix))
                                            .text_label(cx, label)
                                            .checked(is_checked)
                                            .on_click(move |checked: &bool, window, cx| {
                                                let mut next = current.clone();
                                                if *checked {
                                                    if !next.iter().any(|entry| {
                                                        entry.eq_ignore_ascii_case(&value)
                                                    }) {
                                                        next.push(value.clone());
                                                    }
                                                } else {
                                                    next.retain(|entry| {
                                                        !entry.eq_ignore_ascii_case(&value)
                                                    });
                                                }
                                                change(next, window, cx);
                                            }),
                                    )
                                },
                            )),
                    )
                })
                .when(!selected.is_empty(), |node| {
                    let clear = on_change.clone();
                    node.child(
                        div()
                            .pt(colors.space(1))
                            .border_t_1()
                            .border_color(colors.border)
                            .child(
                                crate::controls::button(SharedString::from(format!("{id}-clear")))
                                    .w_full()
                                    .ghost()
                                    .h(px(28.))
                                    .label(t("designSystem.multiSelect.clear"))
                                    .on_click(move |_, window, cx| clear(Vec::new(), window, cx)),
                            ),
                    )
                })
                .into_any_element()
        })
        .into_any_element()
}
