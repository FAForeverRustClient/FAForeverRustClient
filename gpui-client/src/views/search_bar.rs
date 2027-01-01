//! The search and filter bar above every list: one order, one set of controls.
//!
//! 1. The question: a wide search field, the other text fields beside it and
//!    the buttons that act on the search (Search, saved searches, filters).
//! 2. Where to look and the few filters used most, with Clear always at the
//!    end of the line.
//! 3. While the filter panel is closed, one removable chip for each filter
//!    that is set inside it. A filter that is already in sight is marked in
//!    its own place instead.
//! 4. The filter panel.
//!
//! Nothing here keeps state or starts a search: a view hands over its
//! controls and keeps deciding when a change is searched for.

use std::rc::Rc;

use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::{Disableable, Selectable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::maps::vault::{self, CONTROL_HEIGHT, FIELD_HEIGHT};
use crate::checkbox::Checkbox;
use crate::controls::Button;
use crate::i18n::{t, t_args};
use crate::menu::AccessibleMenu;
use crate::theme::{icon, tokens};

/// The main field wraps its neighbours onto the next line below this width.
const MAIN_WIDTH: f32 = 240.;
/// Wide enough for a name; a wider field only moves the buttons away from it.
const MAX_MAIN_WIDTH: f32 = 480.;
/// The least width of a column in the filter panel.
const COLUMN_WIDTH: f32 = 170.;
const MAX_COLUMN_WIDTH: f32 = 360.;
const MAX_COLUMNS: u16 = 7;

type Remove = Rc<dyn Fn(&mut Window, &mut App)>;

/// A filter that is set but out of sight, with the way to take it off again.
pub(in crate::views) struct Chip {
    name: String,
    value: String,
    remove: Remove,
}

impl Chip {
    pub fn new(
        name: impl Into<String>,
        value: impl Into<String>,
        remove: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            remove: Rc::new(remove),
        }
    }

    /// A filter that is on or off, where its name says all.
    pub fn flag(name: impl Into<String>, remove: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self::new("", name, remove)
    }

    fn text(&self) -> String {
        if self.name.is_empty() {
            self.value.clone()
        } else {
            format!("{}: {}", self.name, self.value)
        }
    }
}

#[derive(Default)]
pub(in crate::views) struct SearchBar {
    lead: Option<AnyElement>,
    fields: Vec<AnyElement>,
    tools: Vec<AnyElement>,
    scopes: Vec<AnyElement>,
    filters: Vec<AnyElement>,
    end: Vec<AnyElement>,
    chips: Vec<Chip>,
    panel: Vec<AnyElement>,
}

impl SearchBar {
    pub fn new() -> Self {
        Self::default()
    }

    /// The action of the page itself, in front of the search.
    pub fn lead(mut self, action: impl IntoElement) -> Self {
        self.lead = Some(action.into_any_element());
        self
    }

    /// The main field first, then the fields beside it.
    pub fn field(mut self, field: impl IntoElement) -> Self {
        self.fields.push(field.into_any_element());
        self
    }

    /// A button at the end of the first line.
    pub fn tool(mut self, tool: impl IntoElement) -> Self {
        self.tools.push(tool.into_any_element());
        self
    }

    /// The parts of the list to look in, one of which is chosen.
    pub fn scopes(mut self, scopes: impl IntoIterator<Item = AnyElement>) -> Self {
        self.scopes.extend(scopes);
        self
    }

    /// A filter in sight on the second line.
    pub fn filter(mut self, filter: impl IntoElement) -> Self {
        self.filters.push(filter.into_any_element());
        self
    }

    /// A control at the end of the second line.
    pub fn end(mut self, control: impl IntoElement) -> Self {
        self.end.push(control.into_any_element());
        self
    }

    /// The filters set in the panel. Hand them over whether it is open or
    /// not: they are drawn only while it is closed.
    pub fn chips(mut self, chips: Vec<Chip>) -> Self {
        self.chips = chips;
        self
    }

    /// The open filter panel.
    pub fn panel(mut self, panel: Vec<AnyElement>) -> Self {
        self.panel = panel;
        self
    }

    pub fn render(self, cx: &App) -> Div {
        let theme = tokens(cx);
        let gap = theme.space(2);
        let group = |children: Vec<AnyElement>| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .min_w_0()
                .max_w_full()
                .gap(gap)
                .children(children)
        };
        let line = || div().flex().flex_wrap().items_center().min_w_0().gap_y(gap);
        let second = !(self.scopes.is_empty() && self.filters.is_empty() && self.end.is_empty());
        let chips = self.panel.is_empty() && !self.chips.is_empty();
        div()
            .flex_none()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(theme.space(3))
            .p(theme.space(3))
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius("lg"))
            .child(
                line()
                    .gap_x(gap)
                    .children(self.lead)
                    .children(self.fields)
                    .when(!self.tools.is_empty(), |row| {
                        row.child(group(self.tools).flex_none())
                    }),
            )
            .when(second, |bar| {
                bar.child(
                    line()
                        .gap_x(theme.space(4))
                        .when(!self.scopes.is_empty(), |row| {
                            row.child(group(self.scopes).gap(px(4.)))
                        })
                        .when(!self.filters.is_empty(), |row| {
                            row.child(group(self.filters))
                        })
                        .when(!self.end.is_empty(), |row| {
                            row.child(group(self.end).ml_auto())
                        }),
                )
            })
            .when(chips, |bar| bar.child(chip_row(self.chips, cx)))
            .when(!self.panel.is_empty(), |bar| {
                bar.child(
                    div()
                        .border_t_1()
                        .border_color(theme.border)
                        .pt(theme.space(3))
                        .flex()
                        .flex_col()
                        .gap(theme.space(3))
                        .children(self.panel),
                )
            })
    }
}

fn chip_row(chips: Vec<Chip>, cx: &App) -> impl IntoElement {
    let theme = tokens(cx).clone();
    div()
        .id("active-filters")
        .role(Role::Group)
        .aria_label(t("designSystem.searchPanel.active"))
        .flex()
        .flex_wrap()
        .items_center()
        .min_w_0()
        .gap(px(6.))
        .children(chips.into_iter().enumerate().map(move |(index, chip)| {
            let filter = chip.text();
            let remove = chip.remove;
            crate::controls::button(("active-filter", index))
                .h(px(26.))
                .max_w_full()
                .px(px(9.))
                .rounded(theme.radius("pill"))
                .bg(theme.surface_raised)
                .border_color(theme.border_strong)
                .font_weight(FontWeight::NORMAL)
                .accessibility_label(t_args(
                    "designSystem.searchPanel.removeFilter",
                    &[("filter", &filter)],
                ))
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .when(!chip.name.is_empty(), |row| {
                            row.child(div().flex_none().text_color(theme.muted).child(chip.name))
                        })
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(theme.text)
                                .child(chip.value),
                        )
                        .child(
                            icon("close")
                                .size(px(11.))
                                .flex_none()
                                .text_color(theme.muted),
                        ),
                )
                .on_click(move |_, window, cx| remove(window, cx))
        }))
}

/// A text field of the bar. Its placeholder names it, so it has no caption.
pub(in crate::views) fn input(state: &Entity<InputState>, name: &str, cx: &App) -> Input {
    Input::new(state)
        .small()
        .h(FIELD_HEIGHT)
        .min_h(FIELD_HEIGHT)
        .bg(tokens(cx).bg)
        .text_size(px(13.))
        .aria_label(t(name))
}

/// The field the bar is for: first, widest and with the search mark.
pub(in crate::views) fn main_field(state: &Entity<InputState>, name: &str, cx: &App) -> Div {
    vault::track(
        input(state, name, cx).prefix(icon("search").size(px(15.)).text_color(tokens(cx).muted)),
        MAIN_WIDTH,
    )
    .flex_grow(3.)
    .max_w(px(MAX_MAIN_WIDTH))
}

/// A second text field beside the main one.
pub(in crate::views) fn side_field(
    state: &Entity<InputState>,
    name: &str,
    basis: f32,
    cx: &App,
) -> Div {
    vault::track(input(state, name, cx), basis)
}

/// The button of a choice on the second line: its name, then its value. As
/// wide as the widest of `values`, so choosing another moves nothing. A
/// filter that is set is marked.
pub(in crate::views) fn quick_button(
    id: impl Into<ElementId>,
    name: &str,
    value: String,
    active: bool,
    values: impl IntoIterator<Item = String>,
    cx: &App,
) -> Button {
    let theme = tokens(cx);
    let name = t(name);
    let content = |value: String, weight: FontWeight| {
        div()
            .flex()
            .min_w_0()
            .gap(px(6.))
            .whitespace_nowrap()
            .child(
                div()
                    .flex_none()
                    .text_color(theme.muted)
                    .child(name.clone()),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.text)
                    .font_weight(weight)
                    .child(value),
            )
    };
    let shown = content(
        value.clone(),
        if active {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        },
    );
    let widest: Vec<_> = values
        .into_iter()
        .map(|value| {
            div()
                .h_0()
                .overflow_hidden()
                .invisible()
                .child(content(value, FontWeight::MEDIUM))
        })
        .collect();
    marked(crate::controls::button(id), active, cx)
        .h(CONTROL_HEIGHT)
        .max_w(px(280.))
        .px(px(10.))
        .font_weight(FontWeight::NORMAL)
        .accessibility_label(format!("{name}: {value}"))
        .child(
            div()
                .min_w_0()
                .text_size(px(12.))
                .child(shown)
                .children(widest),
        )
        .dropdown_caret(true)
}

/// A single choice on the second line. `unset` is the value that filters
/// nothing. With nothing to choose from it keeps its place, switched off.
pub(in crate::views) fn quick_select<T: Copy + PartialEq + 'static>(
    id: impl Into<ElementId>,
    name: &str,
    current: T,
    unset: T,
    options: Vec<(T, String)>,
    action: impl Fn(T, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let value = options
        .iter()
        .find(|(value, _)| *value == current)
        .map(|(_, label)| label.clone())
        .unwrap_or_default();
    let values = options.iter().map(|(_, label)| label.clone());
    let action = Rc::new(action);
    let single = options.len() < 2;
    quick_button(id, name, value, current != unset, values, cx)
        .disabled(single)
        .accessible_menu(move |menu, _, _| {
            options.iter().fold(menu, |menu, (value, label)| {
                let value = *value;
                let action = action.clone();
                menu.item(
                    PopupMenuItem::new(label.clone())
                        .checked(value == current)
                        .on_click(move |_, window, cx| action(value, window, cx)),
                )
            })
        })
        .into_any_element()
}

/// A yes or no filter on the second line, framed like the selects beside it.
pub(in crate::views) fn quick_toggle(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    checked: bool,
    cx: &App,
) -> Checkbox {
    marked(Checkbox::new(id), checked, cx)
        .checked(checked)
        .search_panel_label(cx, label)
        .h(CONTROL_HEIGHT)
        .px(px(10.))
        .border_1()
        .rounded(tokens(cx).radius("md"))
}

/// A filter that is set stands off the bar; one that is not lies in it.
fn marked<E: Styled>(control: E, active: bool, cx: &App) -> E {
    let theme = tokens(cx);
    if active {
        control
            .bg(theme.surface_raised)
            .border_color(theme.border_strong)
    } else {
        control.bg(theme.bg).border_color(theme.border)
    }
}

/// Opens the filter panel and says how many filters are set inside it. Its
/// width does not follow the number or the state.
pub(in crate::views) fn more_button(
    id: impl Into<ElementId>,
    open: bool,
    count: usize,
    cx: &App,
) -> Button {
    let more = t("designSystem.searchPanel.more");
    let fewer = t("designSystem.searchPanel.fewer");
    let counted = |count: usize| {
        t_args(
            "designSystem.searchPanel.moreCount",
            &[("count", &count.to_string())],
        )
    };
    let label = match (open, count) {
        (true, _) => fewer.clone(),
        (false, 0) => more.clone(),
        (false, count) => counted(count),
    };
    vault::button_text(id, label)
        .widest([more, fewer, counted(8)])
        .h(FIELD_HEIGHT)
        .icon(icon("filter").size(px(15.)))
        .selected(open)
        .aria_expanded(open)
        .when(open || count > 0, |button| {
            button.border_color(tokens(cx).border_strong)
        })
}

/// Clears the whole search. It keeps its place while there is nothing to
/// clear, so the controls beside it never move.
pub(in crate::views) fn clear_button(
    id: impl Into<ElementId>,
    key: &'static str,
    active: bool,
) -> Button {
    vault::button(id, key)
        .ghost()
        .icon(icon("close").size(px(13.)))
        .disabled(!active)
}

/// The width the filter panel has for its fields.
pub(in crate::views) fn panel_width(window: &Window, cx: &App) -> f32 {
    f32::from(window.viewport_size().width)
        - crate::shell::rail_width(window, cx)
        - 2. * f32::from(crate::theme::page_padding(cx) + tokens(cx).space(3))
}

/// A checkbox in the filter panel, level with the fields beside it rather
/// than with their captions.
pub(in crate::views) fn beside(control: impl IntoElement) -> AnyElement {
    div()
        .min_h(FIELD_HEIGHT)
        .flex()
        .items_center()
        .child(control)
        .into_any_element()
}

/// The fields of the filter panel in even columns, each with the number of
/// columns it takes. Rows line up in every tab.
pub(in crate::views) fn grid(
    fields: Vec<(u16, AnyElement)>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let gap = tokens(cx).space(3);
    let columns = columns(panel_width(window, cx), f32::from(gap));
    div()
        .grid()
        .grid_cols(columns)
        .min_w_0()
        .max_w(px(MAX_COLUMN_WIDTH * f32::from(columns)))
        .gap(gap)
        .children(fields.into_iter().map(|(span, field)| {
            // At the foot of the row: a caption with a switch in it is taller.
            div()
                .min_w_0()
                .col_span(span.clamp(1, columns))
                .flex()
                .flex_col()
                .justify_end()
                .child(field)
        }))
        .into_any_element()
}

fn columns(width: f32, gap: f32) -> u16 {
    (((width + gap) / (COLUMN_WIDTH + gap)) as u16).clamp(1, MAX_COLUMNS)
}

/// Two optional bounds in words: "4 to 8", "From 4", "Up to 8". Empty when
/// neither is set.
pub(in crate::views) fn range_text(low: &str, high: &str) -> Option<String> {
    match (low.trim(), high.trim()) {
        ("", "") => None,
        (low, "") => Some(t_args("common.rangeFrom", &[("low", low)])),
        ("", high) => Some(t_args("common.rangeUpTo", &[("high", high)])),
        (low, high) => Some(t_args(
            "common.rangeBetween",
            &[("low", low), ("high", high)],
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::columns;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    #[test]
    fn the_filter_panel_fills_its_width_with_even_columns() {
        assert_eq!(columns(0., 12.), 1);
        assert_eq!(columns(352., 12.), 2);
        assert_eq!(columns(351., 12.), 1);
        assert_eq!(columns(4000., 12.), 7);
    }
}
