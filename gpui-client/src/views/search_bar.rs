//! The search and filter bar above every list: one order, one set of controls.
//!
//! 1. The question: a wide search field, what else belongs to it, and Clear in
//!    the top right corner.
//! 2. Where to look and, set apart by a line, the few filters used most, with
//!    the button for the others as the last of them. The saved searches and
//!    Search stand in the bottom right corner. While the filter panel is
//!    closed, one removable chip for each filter that is set inside it stands
//!    before them. A filter that is already in sight is marked in its own place
//!    instead.
//! 3. The filter panel, which then has the bottom right corner.
//!
//! Two lines as long as there is room; more only where they have to wrap.
//!
//! Nothing here keeps state or starts a search: a view hands over its
//! controls and keeps deciding when a change is searched for.

use std::rc::Rc;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::{Disableable, Selectable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::maps::vault::{self, FIELD_HEIGHT};
use crate::controls::Button;
use crate::i18n::{t, t_args};
use crate::menu::AccessibleMenu;
use crate::theme::{icon, tokens};

/// The main field wraps its neighbours onto the next line below this width.
const MAIN_WIDTH: f32 = 240.;
/// Wide enough for a name; a wider field only moves the buttons away from it.
const MAX_MAIN_WIDTH: f32 = 560.;
/// The least width of a column in the filter panel.
/// A slider with its value over it needs this much.
const COLUMN_WIDTH: f32 = 200.;
const MAX_COLUMN_WIDTH: f32 = 400.;
const MAX_COLUMNS: u16 = 7;
/// Below this the filters of the second line stand in even columns.
const NARROW: f32 = 620.;
/// Below this only the main field and Clear fit on the first line.
const ROOMY: f32 = 640.;
/// Below this the saved searches are a star without words, as long as they
/// share a line with the filters.
const WORDED: f32 = 1200.;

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
    main: Option<AnyElement>,
    sides: Vec<(f32, AnyElement)>,
    tools: Vec<AnyElement>,
    scopes: Option<AnyElement>,
    filters: Vec<AnyElement>,
    more: Option<AnyElement>,
    end: Vec<AnyElement>,
    clear: Option<AnyElement>,
    actions: Vec<AnyElement>,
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

    /// The field the bar is for.
    pub fn field(mut self, field: impl IntoElement) -> Self {
        self.main = Some(field.into_any_element());
        self
    }

    /// A second text field beside the main one. These move to the next line
    /// together, so none of them is left alone there.
    pub fn side(mut self, basis: f32, field: impl IntoElement) -> Self {
        self.sides.push((basis, field.into_any_element()));
        self
    }

    /// A choice that belongs to the search field, right beside the text fields.
    pub fn tool(mut self, tool: impl IntoElement) -> Self {
        self.tools.push(tool.into_any_element());
        self
    }

    /// The parts of the list to look in, one of which is chosen.
    pub fn scopes(mut self, scopes: impl IntoElement) -> Self {
        self.scopes = Some(scopes.into_any_element());
        self
    }

    /// The button for the filters that are out of sight, last of the filters.
    pub fn more(mut self, button: impl IntoElement) -> Self {
        self.more = Some(button.into_any_element());
        self
    }

    /// Takes everything back, in the top right corner.
    pub fn clear(mut self, button: impl IntoElement) -> Self {
        self.clear = Some(button.into_any_element());
        self
    }

    /// A button in the bottom right corner, the one that searches last.
    pub fn action(mut self, button: impl IntoElement) -> Self {
        self.actions.push(button.into_any_element());
        self
    }

    /// A filter in sight on the second line.
    pub fn filter(mut self, filter: impl IntoElement) -> Self {
        self.filters.push(filter.into_any_element());
        self
    }

    /// A filter that some lists do not have.
    pub fn filters(mut self, filters: impl IntoIterator<Item = AnyElement>) -> Self {
        self.filters.extend(filters);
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

    pub fn render(self, window: &Window, cx: &App) -> Div {
        let theme = tokens(cx);
        let gap = theme.space(2);
        let width = panel_width(window, cx);
        let narrow = width < NARROW;
        let stacked = width < ROOMY;
        let count = self.sides.len().saturating_sub(1) as f32;
        let sides_width =
            self.sides.iter().map(|(basis, _)| basis).sum::<f32>() + f32::from(gap) * count;
        let sides_limit = self
            .sides
            .iter()
            .map(|(basis, _)| vault::track_limit(*basis))
            .sum::<f32>()
            + f32::from(gap) * count;
        let sides = self.sides.into_iter().map(|(basis, field)| {
            vault::track(field, basis).when(stacked, |field| field.max_w_full())
        });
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
        let chips = self.panel.is_empty() && !self.chips.is_empty();
        // No wider than the fields can get, so the choice after them stays
        // right beside the last one.
        let sides = (sides_width > 0.).then(|| {
            div()
                .flex()
                .flex_grow(1.)
                .flex_shrink(1.)
                .flex_basis(px(sides_width))
                .when(!stacked, |sides| sides.max_w(px(sides_limit)))
                .min_w_0()
                .gap(gap)
                .children(sides)
                .into_any_element()
        });
        let fielded = sides.is_some();
        let beside: Vec<_> = sides
            .into_iter()
            .chain(self.tools.into_iter().map(|tool| {
                div()
                    .max_w_full()
                    .min_w_0()
                    .map(|cell| match stacked {
                        true => cell.flex_shrink(1.),
                        false => cell.flex_none(),
                    })
                    .child(tool)
                    .into_any_element()
            }))
            .collect();
        // In a narrow bar they get a line of their own, so that Clear stays in
        // the corner.
        let (beside, below) = if stacked {
            (Vec::new(), beside)
        } else {
            (beside, Vec::new())
        };
        let mut filters = self.filters;
        filters.extend(self.more);
        let bar = div()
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
                // Never wraps: the fields give way, so Clear keeps its corner.
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .gap(gap)
                    .children(self.lead.map(|lead| div().flex_none().child(lead)))
                    .children(self.main)
                    .children(beside)
                    .children(
                        self.clear
                            .map(|clear| div().flex_none().ml_auto().child(clear)),
                    ),
            )
            .when(!below.is_empty(), |bar| {
                // The choice stays beside the last field, even if both shrink.
                bar.child(
                    line()
                        .when(fielded, |row| row.flex_nowrap())
                        .gap_x(gap)
                        .children(below),
                )
            });
        let open = !self.panel.is_empty();
        let chips = chips.then(|| chip_row(self.chips, cx).into_any_element());
        // The corner belongs to the last line there is.
        let (mut end, mut foot) = (self.end, self.actions);
        let mut foot_chips = None;
        let bar = if narrow {
            foot_chips = chips;
            bar.children(self.scopes.map(|scopes| div().flex().child(scopes)))
                .when(!filters.is_empty(), |bar| bar.child(even(filters, cx)))
                .when(!end.is_empty(), |bar| {
                    bar.child(line().child(group(end).ml_auto()))
                })
        } else {
            if !open {
                end.append(&mut foot);
            }
            let end = (!end.is_empty()).then(|| group(end).flex_none());
            bar.when(
                self.scopes.is_some() || !filters.is_empty() || chips.is_some() || end.is_some(),
                |bar| bar.child(divided(self.scopes, filters, chips, end, cx)),
            )
        };
        bar.when(open, |bar| {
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
        .when(foot_chips.is_some() || !foot.is_empty(), |bar| {
            bar.child(
                line()
                    .gap_x(theme.space(4))
                    .children(foot_chips)
                    .when(!foot.is_empty(), |row| row.child(group(foot).ml_auto())),
            )
        })
    }
}

/// The scopes, the filters, and what is set out of sight with the controls at
/// the end, a line between them. All of it wraps as one text would. Each part
/// brings the line on its left along, and the one that starts a line has it
/// cut off at the edge, so none is left over there.
fn divided(
    scopes: Option<AnyElement>,
    filters: Vec<AnyElement>,
    chips: Option<AnyElement>,
    end: Option<Div>,
    cx: &App,
) -> Div {
    let theme = tokens(cx);
    let gap = theme.space(2);
    let line = px(1.);
    let scoped = scopes.is_some();
    let filtered = !filters.is_empty();
    let part = move |divided: bool| {
        div()
            .flex()
            .items_center()
            .max_w_full()
            .map(|part| match divided {
                true => part.pl(gap).border_l_1().border_color(theme.border_strong),
                false => part.pl(gap + line),
            })
    };
    let last = filters.len().saturating_sub(1);
    let chipped = chips.is_some();
    div().min_w_0().overflow_hidden().child(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .ml(-(gap + line))
            .gap_y(gap)
            .children(scopes.map(|scopes| {
                part(false)
                    .when(filtered || chipped, |part| part.pr(gap))
                    .child(scopes)
            }))
            .children(filters.into_iter().enumerate().map(|(index, filter)| {
                part(scoped && index == 0)
                    .when(chipped && index == last, |part| part.pr(gap))
                    .child(filter)
            }))
            .when(chipped || end.is_some(), |row| {
                // Together, so that Search stays beside the chips.
                row.child(
                    part(chipped && (scoped || filtered))
                        .flex_grow(1.)
                        .gap(theme.space(4))
                        .children(chips.map(|chips| div().min_w_0().child(chips)))
                        .children(end.map(|end| end.ml_auto())),
                )
            }),
    )
}

/// A choice of one among a few, the strip the tournaments use.
pub(in crate::views) fn switch<T: PartialEq + Copy + 'static>(
    id: &'static str,
    name: &str,
    options: Vec<(T, String)>,
    selected: T,
    action: impl Fn(T, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    super::settings::field_segmented_control(id, t(name), options, selected, action, tokens(cx))
        .into_any_element()
}

/// Filters of a narrow bar in two even columns, a last odd one over both.
pub(in crate::views) fn even(filters: Vec<AnyElement>, cx: &App) -> Div {
    let count = filters.len();
    div()
        .grid()
        .grid_cols(2)
        .w_full()
        .min_w_0()
        .gap(tokens(cx).space(2))
        .children(filters.into_iter().enumerate().map(|(index, filter)| {
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .when(count % 2 == 1 && index + 1 == count, |cell| {
                    cell.col_span(2)
                })
                .child(filter)
        }))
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
pub(in crate::views) fn side_field(state: &Entity<InputState>, name: &str, cx: &App) -> Input {
    input(state, name, cx)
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
        .h(FIELD_HEIGHT)
        .max_w_full()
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
    on: bool,
    cx: &App,
) -> Toggle {
    Toggle {
        button: marked(vault::button_text(id, label), on, cx)
            .h(FIELD_HEIGHT)
            .selected(on)
            .toggled(on),
        next: !on,
    }
}

/// A filter that is a button, pressed while it is on.
pub(in crate::views) struct Toggle {
    button: Button,
    next: bool,
}

impl Toggle {
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.button = self.button.tooltip(tooltip);
        self
    }

    /// Called with what the filter becomes.
    pub fn on_click(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        let next = self.next;
        self.button = self
            .button
            .on_click(move |_, window, cx| handler(&next, window, cx));
        self
    }
}

impl IntoElement for Toggle {
    type Element = <Button as IntoElement>::Element;

    fn into_element(self) -> Self::Element {
        self.button.into_element()
    }
}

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
    vault::button(id, key).h(FIELD_HEIGHT).disabled(!active)
}

/// Whether the saved searches have room for their words.
pub(in crate::views) fn worded(open: bool, window: &Window, cx: &App) -> bool {
    open || !(NARROW..WORDED).contains(&panel_width(window, cx))
}

/// The width the filter panel has for its fields.
pub(in crate::views) fn panel_width(window: &Window, cx: &App) -> f32 {
    f32::from(window.viewport_size().width)
        - crate::shell::rail_width(window, cx)
        - 2. * f32::from(crate::theme::page_padding(cx) + tokens(cx).space(3))
}

/// A yes or no filter in the filter panel: a box like the fields beside it,
/// level with them rather than with their captions.
pub(in crate::views) fn panel_toggle(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    checked: bool,
    cx: &App,
) -> Toggle {
    let mut toggle = quick_toggle(id, label, checked, cx);
    toggle.button = toggle.button.w_full();
    toggle
}

/// The fields of the filter panel in even columns, each with the number of
/// columns it takes. Rows line up in every tab.
pub(in crate::views) fn grid(
    fields: Vec<(u16, AnyElement)>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let gap = tokens(cx).space(3);
    let most = columns(panel_width(window, cx), f32::from(gap));
    let spans: Vec<_> = fields.iter().map(|(span, _)| *span).collect();
    let columns = fitting_columns(&spans, most);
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

/// Of up to `most` columns as many as take the fewest rows, and of those the
/// number that leaves the fewest gaps: the fields get wider instead of one of
/// them standing alone below the others.
fn fitting_columns(spans: &[u16], most: u16) -> u16 {
    let layout = |columns: u16| {
        let (mut rows, mut used, mut taken) = (1_u16, 0, 0);
        for span in spans {
            let span = (*span).clamp(1, columns);
            if used + span > columns {
                rows += 1;
                used = 0;
            }
            used += span;
            taken += span;
        }
        (rows, rows * columns - taken)
    };
    (1..=most.max(1))
        .min_by_key(|columns| layout(*columns))
        .unwrap_or(1)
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
    use super::{columns, fitting_columns};
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    #[test]
    fn the_filter_panel_fills_its_width_with_even_columns() {
        assert_eq!(columns(0., 12.), 1);
        assert_eq!(columns(412., 12.), 2);
        assert_eq!(columns(411., 12.), 1);
        assert_eq!(columns(4000., 12.), 7);
    }

    #[test]
    fn no_field_is_left_alone_in_the_last_row() {
        let many = [2, 1, 1, 2, 1, 1];
        assert_eq!(fitting_columns(&many, 7), 4);
        assert_eq!(fitting_columns(&many, 2), 2);
        assert_eq!(fitting_columns(&[1; 4], 7), 4);
        assert_eq!(fitting_columns(&[1; 4], 3), 2);
        assert_eq!(fitting_columns(&[2], 1), 1);
        assert_eq!(fitting_columns(&[], 5), 1);
    }
}
