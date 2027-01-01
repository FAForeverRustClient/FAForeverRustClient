//! Shared search layout and virtual results for the three native vaults.

pub(in crate::views) mod report;
pub(in crate::views) mod reviews;
pub(in crate::views) mod uploads;

use std::ops::Range;

use crate::controls::Button;
use gpui_kit::component::button::{ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Disableable, Selectable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args};
use crate::theme::tokens;

/// The web `.btn`'s `min-height`.
pub(in crate::views) const CONTROL_HEIGHT: Pixels = px(32.);
/// The search panel's inputs and its submit button (`.search-panel-submit`).
pub(in crate::views) const FIELD_HEIGHT: Pixels = px(34.);
/// Matching column starts and wrap points for the main text and select fields.
pub(in crate::views) const SEARCH_WIDTHS: [f32; 4] = [155., 130., 115., 130.];

/// Text and select controls share spare width and wrap at their usable size.
/// Keep buttons at their natural width, even when the captions are translated.
pub(in crate::views) fn track(control: impl IntoElement, basis: f32) -> Div {
    filter_track(px(basis)).child(control)
}

/// Each wrapped line distributes spare space independently. Bound the extra
/// width, including for groups, so a sparse line keeps related controls close.
pub(in crate::views) fn filter_track(basis: Pixels) -> Div {
    div()
        .flex_grow(1.)
        .flex_shrink(1.)
        .flex_basis(basis)
        .min_w_0()
        .max_w(basis + px(192.))
}

pub(in crate::views) const SLIDER_WIDTH: f32 = 180.;

/// Leave room for the range readout, then give spare width to the text fields.
pub(in crate::views) fn slider_track(control: impl IntoElement) -> AnyElement {
    track(control, SLIDER_WIDTH)
        .flex_grow(0.6)
        .max_w(px(256.))
        .into_any_element()
}

pub(in crate::views) fn search_field(
    key: &str,
    control: impl IntoElement,
    basis: f32,
    cx: &App,
) -> AnyElement {
    track(field(key, control, cx), basis).into_any_element()
}

pub(in crate::views) fn actions(buttons: Vec<AnyElement>, cx: &App) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .max_w_full()
        .flex_wrap()
        .items_center()
        .gap(tokens(cx).space(2))
        .children(buttons)
        .into_any_element()
}

pub(in crate::views) const MAX_PAGE_INDICATORS: u32 = 9;

/// "Upload map" or "Upload mod" from disk, at the end of a vault's section row
/// (`openUploadFromDisk` in `UploadDialog.tsx`): pick the folder to publish,
/// starting in the client's own maps or mods folder, then the publish dialog.
pub(in crate::views) fn upload_from_disk_button<V: 'static>(
    core: &Entity<crate::core::Core>,
    kind: faf_domain::state::UploadKind,
    cx: &mut Context<V>,
) -> Button {
    use faf_domain::state::{UploadKind, UploadRequest};

    let map = kind == UploadKind::Map;
    let core = core.clone();
    button(
        if map {
            "maps-upload-from-disk"
        } else {
            "mods-upload-from-disk"
        },
        if map {
            "maps.view.uploadFromDisk"
        } else {
            "mods.view.uploadFromDisk"
        },
    )
    .ghost()
    // Quiet until pointed at, as the web header action (`.maps-header-action`).
    .text_color(crate::theme::tokens(cx).muted)
    .icon(crate::theme::icon("upload").size(px(15.)))
    .on_click(cx.listener(move |_, _, window, cx| {
        let start = faf_app::infra::client_folder(if map { "maps" } else { "mods" })
            .map(|folder| folder.to_string_lossy().into_owned())
            .unwrap_or_default();
        let pick = crate::file_picker::Pick::folder(t(if map {
            "uploads.pick.map"
        } else {
            "uploads.pick.mod"
        }))
        .starting_at(&start);
        let core = core.clone();
        crate::file_picker::pick(pick, window, cx, move |_, path, window, cx| {
            let Some(folder_name) = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .filter(|name| !name.is_empty())
            else {
                return;
            };
            uploads::open(
                &core,
                UploadRequest {
                    kind,
                    display_name: folder_name.clone(),
                    folder_name,
                    ranked: false,
                    source_path: Some(path.to_string_lossy().into_owned()),
                    rename_to: String::new(),
                },
                window,
                cx,
            );
        });
    }))
}

/// The least height the results keep, in a window too short to give them the
/// whole page.
const MIN_BODY_HEIGHT: f32 = 320.;

/// A vault page: the section row and the search panel above the results,
/// which take the height left over and scroll on their own, so the tabs, the
/// search and the pages below the results stay in view (#900).
///
/// Only a window too short for [`MIN_BODY_HEIGHT`] below the search panel
/// scrolls the page as well: scrolling down then first moves the search panel
/// out of view, and scrolling up brings the results back to their top before
/// it returns. `results_at_top` says whether the results' list is at its top.
pub(in crate::views) fn page(
    source: impl IntoElement,
    search: impl IntoElement,
    body: impl IntoElement,
    scroll: &ScrollHandle,
    results_at_top: impl Fn() -> bool + 'static,
    cx: &App,
) -> Div {
    let theme = tokens(cx);
    // The outer offset only folds the search controls away. A second
    // thumb next to the results would represent that short offset alone.
    let page = div()
        .id("vault-page")
        .track_scroll(scroll)
        .size_full()
        .min_w_0()
        .min_h_0()
        .overflow_hidden()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .px(crate::theme::page_padding(cx))
        .pb(px(18.))
        .text_size(px(13.))
        // The page's top padding belongs to the header, and the gap below it
        // to the results, so the header leaves nothing behind when it has
        // scrolled away and the results keep their spacing at the top.
        .child(
            div()
                .flex()
                .flex_none()
                .flex_col()
                .pt(crate::theme::page_padding(cx))
                .gap(theme.space(4))
                .child(source)
                .child(search),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .pt(theme.space(3))
                .min_w_0()
                .min_h(px(MIN_BODY_HEIGHT))
                .child(body),
        );
    let scroll = scroll.clone();
    let wheel = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            let view = window.current_view();
            let line_height = window.line_height();
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || !hitbox.should_handle_scroll(window) {
                    return;
                }
                let delta = event.delta.pixel_delta(line_height).y;
                let offset = scroll.offset();
                let max = -scroll.max_offset().y;
                if delta < px(0.) && offset.y > max {
                    // Down: the search panel goes first, the results wait.
                    scroll.set_offset(point(offset.x, (offset.y + delta).max(max)));
                    cx.stop_propagation();
                    cx.notify(view);
                } else if delta > px(0.) && offset.y < px(0.) && !results_at_top() {
                    // Up: the results scroll on their own until their top, so
                    // the page's own move in this event is undone.
                    let scroll = scroll.clone();
                    cx.defer(move |cx| {
                        scroll.set_offset(offset);
                        cx.notify(view);
                    });
                }
            });
        },
    )
    .absolute()
    .size_full();
    div()
        .relative()
        .size_full()
        .min_w_0()
        .min_h_0()
        .child(wheel)
        .child(page)
}

/// Whether a virtual list of results shows its first row from the top.
pub(in crate::views) fn list_at_top(list: &ListState) -> impl Fn() -> bool + 'static {
    let list = list.clone();
    move || list.logical_scroll_top() == ListOffset::default()
}

/// Whether a uniform list of results shows its first row from the top.
pub(in crate::views) fn uniform_at_top(
    list: &UniformListScrollHandle,
) -> impl Fn() -> bool + 'static {
    let list = list.clone();
    move || list.0.borrow().base_handle.offset().y >= px(0.)
}

pub(in crate::views) fn source_row(
    children: impl IntoIterator<Item = AnyElement>,
    cx: &App,
) -> Div {
    let theme = tokens(cx);
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(4.))
        .border_b_1()
        .border_color(theme.border)
        .children(children)
}

pub(in crate::views) fn source_button(
    id: impl Into<ElementId>,
    key: &str,
    selected: bool,
    cx: &App,
) -> Button {
    let colors = tokens(cx);
    let text = colors.text;
    let color = if selected { text } else { colors.muted };
    let label = t(key);
    // A tab of the web's SectionTabs: 42 px, 14 px sides, 13 px at weight
    // 550, muted until chosen, the text colour's underline (`source_tab`)
    // under the chosen one. The label is a child so the kit's button text size does not apply.
    crate::controls::button(id)
        .accessibility_label(label.clone())
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight(550.))
                .child(label),
        )
        .text_color(color)
        // The web's tab answers the pointer with its text alone, no box.
        .text()
        .toggled(selected)
        .h(px(42.))
        .px(px(14.))
        .rounded(px(0.))
}

/// A [`source_button`] with the line under the chosen one. Drawn over it: the
/// kit's button drops its border colour under the pointer, and the chosen tab
/// lost its line.
pub(in crate::views) fn source_tab(
    button: impl IntoElement,
    selected: bool,
    cx: &App,
) -> AnyElement {
    div()
        .relative()
        .flex_none()
        .mb(px(-1.))
        .child(button)
        .when(selected, |tab| {
            tab.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(2.))
                    .bg(tokens(cx).text),
            )
        })
        .into_any_element()
}

pub(in crate::views) fn search_panel(
    primary: Vec<AnyElement>,
    secondary: Vec<AnyElement>,
    advanced: Vec<AnyElement>,
    cx: &App,
) -> Div {
    let theme = tokens(cx);
    let controls = |children: Vec<AnyElement>, top: bool| {
        div()
            .min_w_0()
            .flex()
            .flex_wrap()
            .when(top, |row| row.items_center())
            .when(!top, |row| row.items_end())
            .gap(theme.space(2))
            .children(children)
    };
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
        .children((!primary.is_empty()).then(|| controls(primary, true)))
        .children((!secondary.is_empty()).then(|| controls(secondary, false)))
        .children((!advanced.is_empty()).then(|| {
            div()
                .border_t_1()
                .border_color(theme.border)
                .pt(theme.space(3))
                .flex()
                .flex_col()
                .gap(theme.space(3))
                .children(advanced)
        }))
}

/// Share each line between its fields, leaving room for the terrain action.
pub(in crate::views) fn advanced_row(fields: Vec<AnyElement>, cx: &App) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_start()
        .min_w_0()
        .gap(tokens(cx).space(3))
        .children(fields)
}

pub(in crate::views) fn results_toolbar(cx: &App) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .min_h(FIELD_HEIGHT)
        .px(px(2.))
        .gap(tokens(cx).space(3))
}

pub(in crate::views) fn result_count(icon: &str, label: String, cx: &App) -> Div {
    let colors = tokens(cx);
    div()
        .flex()
        .items_center()
        .gap(colors.space(2))
        .child(
            crate::theme::icon(icon)
                .size(px(16.))
                .text_color(colors.muted),
        )
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::BOLD)
                .text_color(colors.text)
                .child(label),
        )
}

/// The order of the results, over them at the right (`.maps-summary-sort`):
/// the label beside the select, which is at least 150 px wide.
pub(in crate::views) fn summary_sort(key: &str, control: impl IntoElement, cx: &App) -> Div {
    let theme = tokens(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.space(2))
        .text_size(px(12.))
        .text_color(theme.muted)
        .child(t(key))
        .child(div().min_w(px(150.)).child(control))
}

pub(in crate::views) fn input(
    window: &mut Window,
    cx: &mut App,
    placeholder_key: &str,
    value: impl Into<SharedString>,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(if placeholder_key.is_empty() {
                String::new()
            } else {
                t(placeholder_key)
            })
            .default_value(value)
    })
}

pub(in crate::views) fn field(key: &str, control: impl IntoElement, cx: &App) -> Div {
    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(label(key, cx))
        .child(control)
}

/// Captions for selectors and ranges in the filter panel.
pub(in crate::views) fn label(key: &str, cx: &App) -> Div {
    div()
        .text_color(tokens(cx).muted)
        .text_size(px(12.))
        .child(t(key))
}

/// Keep the primary emphasis for the submit button.
pub(in crate::views) fn preset(
    id: impl Into<ElementId>,
    key: &'static str,
    selected: bool,
) -> Button {
    use gpui_kit::component::Selectable;
    button(id, key)
        .px(px(10.))
        .selected(selected)
        .toggled(selected)
        .when(!selected, |button| button.ghost())
        .when(selected, |button| {
            button.raised().font_weight(FontWeight::SEMIBOLD)
        })
}

/// A line of state over the results, as the web `StatusNotice`: a failure is
/// a faintly washed panel with the alert icon and its action at the end; a
/// plain note is quiet text.
pub(in crate::views) fn notice(
    message: String,
    error: bool,
    action: Option<Button>,
    cx: &App,
) -> AnyElement {
    let theme = tokens(cx);
    if !error {
        return div()
            .text_size(px(12.))
            .text_color(theme.muted)
            .child(message)
            .children(action.map(|action| div().pt(theme.space(1)).child(action)))
            .into_any_element();
    }
    crate::notice::StatusNotice::new(
        SharedString::from(format!("notice-{message}")),
        crate::notice::Tone::Error,
        message,
    )
    .actions(action)
    .into_any_element()
}

/// "Could not load map vault: Map vault is unavailable in offline mode.",
/// as the web's `LoadStatusNotice` words a failure.
pub(in crate::views) fn failure_text(key: &str, reason: &str) -> String {
    format!(
        "{}: {}",
        t(key),
        crate::views::leaderboard::format::plain_error(reason)
    )
}

pub(in crate::views) fn button(id: impl Into<ElementId>, key: &'static str) -> Button {
    button_text(id, crate::i18n::label(key))
}

pub(in crate::views) fn button_text(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
) -> Button {
    crate::controls::button(id)
        .h(CONTROL_HEIGHT)
        .px(px(12.))
        .label(label)
}

/// A search panel's select (`.search-panel-control`): as tall as the inputs
/// beside it, the field's width, its value at 13 px on the field background.
/// The kit sets a button label in its own size, so the value is a child and
/// the name is given separately.
pub(in crate::views) fn field_select(
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
    cx: &App,
) -> Button {
    let value = value.into();
    let colors = tokens(cx);
    crate::controls::button(id)
        .w_full()
        .h(FIELD_HEIGHT)
        .bg(colors.bg)
        .border_color(colors.border)
        .font_weight(FontWeight::NORMAL)
        .accessibility_label(value.clone())
        .child(div().min_w_0().truncate().text_size(px(13.)).child(value))
        .dropdown_caret(true)
}

/// The trigger of a filter that takes several values, as the web's
/// `MultiSelect`: the summary on the left and the filter mark on the right,
/// where a single select shows its caret. A filter that holds a value has the
/// stronger border, as `.multi-select-trigger.is-active`.
pub(in crate::views) fn field_multi_select(
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
    active: bool,
    cx: &App,
) -> Button {
    multi_select_trigger(id, value.into(), active, px(13.), cx)
        .w_full()
        .h(FIELD_HEIGHT)
}

/// The same trigger for a toolbar, as `.multi-select.is-inline`: 140 to 220
/// px wide, 32 px tall, 12 px text, with its label beside it rather than
/// above.
pub(in crate::views) fn inline_multi_select(
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
    active: bool,
    cx: &App,
) -> Button {
    multi_select_trigger(id, value.into(), active, px(12.), cx)
        .min_w(px(140.))
        .max_w(px(220.))
        .h(px(32.))
}

fn multi_select_trigger(
    id: impl Into<ElementId>,
    value: SharedString,
    active: bool,
    text_size: Pixels,
    cx: &App,
) -> Button {
    let colors = tokens(cx);
    crate::controls::button(id)
        .bg(colors.bg)
        .border_color(match active {
            true => colors.border_strong,
            false => colors.border,
        })
        .font_weight(FontWeight::NORMAL)
        .accessibility_label(value.clone())
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .justify_between()
                .gap(colors.space(2))
                .child(div().min_w_0().truncate().text_size(text_size).child(value))
                .child(crate::theme::icon("filter").size(px(13.)).flex_none()),
        )
}

pub(in crate::views) fn submit(id: impl Into<ElementId>) -> Button {
    submit_text(id, crate::i18n::label("designSystem.searchPanel.search"))
}

pub(in crate::views) fn submit_text(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
) -> Button {
    button_text(id, label)
        .h(FIELD_HEIGHT)
        .primary()
        .icon(crate::theme::icon("search").size(px(15.)))
}

/// Installed tiles place a square preview on the left beside stacked details
/// and a bottom-right action row.
pub(in crate::views) fn installed_grid(window: &Window, cx: &App) -> (usize, Pixels, Pixels) {
    let gap = tokens(cx).space(2);
    let (columns, width) = grid_metrics(window, cx, px(0.), 340., f32::from(gap));
    (columns, width, gap)
}

pub(in crate::views) fn installed_tile(id: SharedString, cx: &App) -> Stateful<Div> {
    let colors = tokens(cx);
    let hover_bg = colors.surface_raised;
    let hover_border = colors.border_strong;
    div()
        .id(id)
        .role(Role::ListItem)
        .w_full()
        .min_w_0()
        .flex()
        .items_stretch()
        .p(px(8.))
        .gap(px(10.))
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
        .rounded(colors.radius("lg"))
        .hover(move |style| style.bg(hover_bg).border_color(hover_border))
}

pub(in crate::views) fn installed_body() -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(6.))
}

pub(in crate::views) fn installed_actions() -> Div {
    div().flex().items_center().justify_end().gap(px(4.))
}

/// Computes CSS `repeat(auto-fill, minmax(min_card_width, 1fr))` column count
/// and exact card pixel width from the real sidebar width and workspace padding.
pub(in crate::views) fn grid_metrics(
    window: &Window,
    cx: &App,
    reserved: Pixels,
    min_card_width: f32,
    gap: f32,
) -> (usize, Pixels) {
    let rail = crate::shell::rail_width(window, cx);
    let available = (f32::from(window.viewport_size().width)
        - rail
        - 2. * f32::from(crate::theme::page_padding(cx))
        - f32::from(crate::scrollbars::GUTTER)
        - f32::from(reserved))
    .max(min_card_width);
    let columns = ((available + gap) / (min_card_width + gap)).floor().max(1.) as usize;
    let card_width =
        ((available - gap * (columns.saturating_sub(1) as f32)) / (columns as f32)).max(120.);
    (columns, px(card_width))
}

/// Renders one row of a fixed-height `uniform_list` grid with equal-width cells
/// and invisible filler slots on the last row so tail cards keep the same width.
pub(in crate::views) fn uniform_grid_row(
    columns: usize,
    gap: Pixels,
    children: impl IntoIterator<Item = AnyElement>,
) -> Div {
    let cell = || div().flex_1().min_w_0();
    div()
        .w_full()
        .flex()
        .items_stretch()
        .gap(gap)
        .pb(gap)
        .children(
            children
                .into_iter()
                .map(|child| cell().child(child))
                .chain(std::iter::repeat_with(cell))
                .take(columns.max(1)),
        )
}

/// The sliding window of consecutive page numbers (`getPageItems` in
/// `ui/src/design-system/Pagination.tsx`). Empty when only one page exists.
pub(in crate::views) fn page_items(current: u32, total: u32, max_visible: u32) -> Vec<u32> {
    if total <= 1 || max_visible == 0 {
        return Vec::new();
    }
    if total <= max_visible {
        return (1..=total).collect();
    }
    let half = (max_visible - 1) / 2;
    let start = current
        .saturating_sub(half)
        .max(1)
        .min(total - max_visible + 1);
    (start..start + max_visible).collect()
}

/// Keep the ordinary page window; optionally append the authoritative last
/// page and a gap marker without inventing a final page from partial results.
fn pager_number_items(
    current: u32,
    effective_total: u32,
    known_total: Option<u32>,
    show_last_page: bool,
) -> Vec<Option<u32>> {
    let mut items: Vec<_> = page_items(current, effective_total, MAX_PAGE_INDICATORS)
        .into_iter()
        .map(Some)
        .collect();
    if let Some(last) = known_total.filter(|&last| show_last_page && last == effective_total) {
        if let Some(previous) = items.last().copied().flatten().filter(|&p| p < last) {
            if previous.saturating_add(1) < last {
                items.push(None);
            }
            items.push(Some(last));
        }
    }
    items
}

/// Creates the page-jump input for `pager`.
pub(in crate::views) fn pager_input(window: &mut Window, cx: &mut App) -> Entity<InputState> {
    input(window, cx, "designSystem.pagination.goToPlaceholder", "")
}

/// Parses a page number typed into the jump input, clamped to `1..=highest`.
pub(in crate::views) fn parse_jump_page(raw: &str, total_pages: Option<u32>) -> Option<u32> {
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    let entered = digits.parse::<u32>().ok()?;
    let target = entered.max(1);
    Some(match total_pages {
        Some(total) => target.min(total.max(1)),
        None => target,
    })
}

pub(in crate::views) struct PagerSpec<'a> {
    pub id: &'static str,
    pub current_page: u32,
    pub total_pages: Option<u32>,
    pub has_more: bool,
    pub show_last_page: bool,
    pub disabled: bool,
    pub jump: &'a Entity<InputState>,
    pub aria_label: String,
}

/// Port of `ui/src/design-system/Pagination.tsx` + `pagination.css`.
/// Supports both known totals (Maps, Mods, Local Replays, Online Replays with
/// totals) and unknown totals driven by `has_more` (filtered Online Replays).
pub(in crate::views) fn pager<V: 'static>(
    spec: PagerSpec<'_>,
    view: WeakEntity<V>,
    on_page: fn(&mut V, u32, &mut Window, &mut Context<V>),
    cx: &App,
) -> Option<AnyElement> {
    let unknown_total = spec.total_pages.is_none();
    let current = spec.current_page.max(1);
    if !unknown_total && spec.total_pages.unwrap_or(0) <= 1 && !spec.has_more {
        return None;
    }
    if unknown_total && current <= 1 && !spec.has_more {
        return None;
    }

    let reach = if spec.has_more {
        current.saturating_add(1)
    } else {
        current
    };
    let effective_total = match spec.total_pages {
        None => reach,
        Some(total) => total.max(reach),
    };
    let items = pager_number_items(
        current,
        effective_total,
        spec.total_pages,
        spec.show_last_page,
    );
    let show_ends = !unknown_total && effective_total > MAX_PAGE_INDICATORS;
    let known_total = spec.total_pages.unwrap_or(1).max(1);

    let colors = tokens(cx).clone();
    let id = spec.id;
    let disabled = spec.disabled;
    let go = move |page: u32| {
        let view = view.clone();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |this, cx| on_page(this, page, window, cx));
        }
    };
    let last_label = t_args(
        "designSystem.pagination.lastPage",
        &[("page", &known_total.to_string())],
    );

    let nav = div()
        .id(id)
        .role(Role::Navigation)
        .aria_label(spec.aria_label)
        .flex()
        .flex_wrap()
        .items_center()
        .justify_center()
        .gap(colors.space(1))
        .when(unknown_total, |nav| {
            nav.child(
                div()
                    .min_w(px(76.))
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .text_center()
                    .child(t_args(
                        "designSystem.pagination.page",
                        &[("page", &current.to_string())],
                    )),
            )
        })
        .when(show_ends, |nav| {
            nav.child(
                crate::controls::button((id, 0usize))
                    .ghost()
                    .w(px(36.))
                    .h(px(32.))
                    .px_0()
                    .border_1()
                    .border_color(colors.border)
                    .rounded(colors.radius("md"))
                    .text_color(colors.muted)
                    .accessibility_label(t("designSystem.pagination.firstPage"))
                    .tooltip(t("designSystem.pagination.firstPage"))
                    .disabled(disabled || current <= 1)
                    .child(div().text_size(px(14.)).child("«"))
                    .on_click(go(1)),
            )
        })
        .children(items.into_iter().map(|item| {
            let Some(page) = item else {
                return div()
                    .flex_none()
                    .w(px(24.))
                    .text_center()
                    .text_color(colors.muted)
                    .text_size(px(12.))
                    .child("…")
                    .into_any_element();
            };
            let active = page == current;
            let number = page.to_string();
            let width = if spec.show_last_page {
                px((number.len() as f32 * 7. + 10.).max(36.))
            } else {
                px(36.)
            };
            crate::controls::button((id, page as usize + 1))
                .ghost()
                .w(width)
                .h(px(32.))
                .px_0()
                .border_1()
                .border_color(if active {
                    colors.border_strong
                } else {
                    colors.border
                })
                .rounded(colors.radius("md"))
                .when(active, |btn| {
                    btn.bg(colors.surface_raised)
                        .text_color(colors.text)
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!active, |btn| btn.text_color(colors.muted))
                .accessibility_label(t_args(
                    "designSystem.pagination.page",
                    &[("page", &page.to_string())],
                ))
                .selected(active)
                .disabled(disabled && !active)
                .child(div().text_size(px(12.)).child(number))
                .on_click(go(page))
                .into_any_element()
        }))
        .when(show_ends && !spec.show_last_page, |nav| {
            nav.child(
                crate::controls::button((id, usize::MAX))
                    .ghost()
                    .w(px(36.))
                    .h(px(32.))
                    .px_0()
                    .border_1()
                    .border_color(colors.border)
                    .rounded(colors.radius("md"))
                    .text_color(colors.muted)
                    .accessibility_label(last_label.clone())
                    .tooltip(last_label.clone())
                    .disabled(disabled || current >= known_total)
                    .child(div().text_size(px(14.)).child("»"))
                    .on_click(go(known_total)),
            )
        })
        .child(
            div().w(px(64.)).ml(colors.space(2)).child(
                Input::new(spec.jump)
                    .small()
                    .min_h(px(32.))
                    .bg(colors.bg)
                    .text_size(px(12.))
                    .aria_label(t("designSystem.pagination.goTo")),
            ),
        );

    Some(
        div()
            .flex()
            .w_full()
            .justify_center()
            .pt(px(6.))
            // Use 4 px of the page's bottom padding only when the pager is present.
            .mb(px(-4.))
            .child(nav)
            .into_any_element(),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::views) enum TagTone {
    Neutral,
    Ok,
    Accent,
    Danger,
}

/// Uppercase pill tag matching `.map-vault-type` and `.mod-vault-type`.
pub(in crate::views) fn tag_badge(label: impl Into<String>, tone: TagTone, cx: &App) -> Div {
    let colors = tokens(cx);
    let (fg, bg, border) = match tone {
        TagTone::Neutral => (colors.muted, colors.surface_raised, colors.border),
        TagTone::Ok => (
            colors.color("ok-text"),
            colors.ok.opacity(0.12),
            colors.ok.opacity(0.25),
        ),
        TagTone::Accent => (
            colors.text,
            colors.accent.opacity(0.12),
            colors.accent.opacity(0.25),
        ),
        TagTone::Danger => (
            colors.color("error-text"),
            colors.error.opacity(0.12),
            colors.error.opacity(0.30),
        ),
    };
    div()
        .flex_none()
        .px(px(6.))
        .py(px(2.))
        .rounded(colors.radius("sm"))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(fg)
        .text_size(px(11.))
        .font_weight(FontWeight(650.))
        .line_height(relative(1.2))
        .child(label.into().to_uppercase())
}

/// Top-right "Featured" badge over vault card art (`.vault-featured-badge`).
pub(in crate::views) fn featured_badge(label: String, cx: &App) -> Stateful<Div> {
    let colors = tokens(cx);
    div()
        .id("vault-featured-badge")
        .tooltip(|window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(t("designSystem.featured.title"))
                .build(window, cx)
        })
        .absolute()
        .top(px(8.))
        .right(px(8.))
        .px(px(8.))
        .py(px(2.))
        .rounded(colors.radius("sm"))
        .border_1()
        .border_color(colors.border)
        .bg(colors.bg.opacity(0.82))
        .text_color(colors.text)
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .line_height(relative(1.4))
        .child(label)
}

pub(in crate::views) fn detail_dialog_width(window: &Window) -> Pixels {
    (window.viewport_size().width - px(48.)).clamp(px(1.), px(510.))
}

/// The artwork and description scroll together. Keep the action area in reach.
#[derive(IntoElement)]
pub(in crate::views) struct DetailSidebar {
    pub key: SharedString,
    pub name: String,
    pub artwork: AnyElement,
    pub aspect: f32,
    pub favorite: Button,
    pub report: Option<Button>,
    pub body: Div,
    pub actions: Div,
    pub primary: Option<AnyElement>,
    pub dialog: bool,
}

impl RenderOnce for DetailSidebar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = tokens(cx);
        let picture = div()
            .relative()
            .w_full()
            .aspect_ratio(self.aspect)
            .flex_none()
            .rounded_t(colors.radius("lg"))
            .overflow_hidden()
            .bg(colors.sidebar)
            .child(div().absolute().inset_0().child(self.artwork));
        let heading = div()
            .flex()
            .items_start()
            .gap(colors.space(1))
            .child(
                div()
                    .id("vault-sidebar-heading")
                    .role(Role::Heading)
                    .aria_label(self.name.clone())
                    .flex_1()
                    .min_w_0()
                    .text_size(px(18.))
                    .line_height(relative(1.25))
                    .font_weight(FontWeight::BOLD)
                    .child(self.name.clone()),
            )
            .child(self.favorite)
            .children(self.report);
        // Keep scroll positions separate even when two versions share a title.
        div()
            .id(self.key)
            .role(Role::Region)
            .aria_label(self.name.clone())
            .flex()
            .flex_col()
            .when(!self.dialog, |frame| frame.flex_1())
            .when(self.dialog, |frame| {
                frame.max_h((window.viewport_size().height - px(96.)).max(px(200.)))
            })
            .min_h_0()
            .overflow_hidden()
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("lg"))
            .text_size(colors.font_size)
            .child(crate::scrollbars::panel(
                div()
                    .id("vault-sidebar-scroll")
                    .when(!self.dialog, |scroll| scroll.flex_1())
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .child(picture)
                    .child(
                        div()
                            .flex_none()
                            .p(colors.space(4))
                            .flex()
                            .flex_col()
                            .gap(colors.space(3))
                            .child(heading)
                            .child(self.body),
                    ),
                None,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .px(colors.space(2))
                    .pb(colors.space(2))
                    .gap(colors.space(2))
                    .child(self.actions)
                    .children(self.primary),
            )
    }
}

pub(in crate::views) fn action_grid(
    actions: Vec<Button>,
    columns: u16,
    compact: bool,
    cx: &App,
) -> Div {
    let colors = tokens(cx);
    div()
        .grid()
        .grid_cols(columns)
        .gap(colors.space(1))
        .border_t_1()
        .border_color(colors.border)
        .pt(colors.space(2))
        .children(
            actions
                .into_iter()
                .map(|action| action.when(compact, |button| button.px(colors.space(2)))),
        )
}

/// The map dialog: its picture across the panel, then who made it,
/// its facts, the whole description and the actions one to a line. The panel
/// scrolls inside itself when the window is too short for it.
#[derive(IntoElement)]
pub(in crate::views) struct Inspector {
    /// Shown in a dialog of its own rather than beside the results.
    pub dialog: bool,
    pub id: &'static str,
    pub name: String,
    pub artwork: AnyElement,
    /// Width over height of the picture beside the results.
    pub aspect: f32,
    pub bylines: Vec<String>,
    pub report: Option<Button>,
    pub badges: Div,
    pub facts: Vec<(String, String, bool)>,
    pub description: Div,
    pub actions: Vec<Button>,
    pub primary: AnyElement,
}

// Render after the view has returned. This keeps the inspector layout
// off the call stack that constructs the rest of the vault.
impl RenderOnce for Inspector {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let dialog = self.dialog;
        let aspect = self.aspect;
        let colors = tokens(cx);
        let title = div()
            .id(SharedString::from(format!("{}-heading", self.id)))
            .role(Role::Heading)
            .aria_label(self.name.clone())
            .flex_1()
            .min_w_0()
            .text_size(px(20.))
            .line_height(relative(1.25))
            .font_weight(FontWeight::BOLD)
            .child(self.name.clone());
        let picture = div()
            .relative()
            .flex_none()
            .w_full()
            .map(|frame| {
                if dialog {
                    frame.h(px(260.))
                } else {
                    frame.aspect_ratio(aspect)
                }
            })
            .overflow_hidden()
            .bg(colors.sidebar)
            .rounded_t(colors.radius("lg"))
            .border_b_1()
            .border_color(colors.border)
            // An absolute frame has a height the picture can fill; one that
            // only follows from the panel's width does not count as one.
            .child(div().absolute().inset_0().child(self.artwork));
        let head = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(6.))
            .p(colors.space(4))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(colors.space(2))
                    .min_w_0()
                    .child(title)
                    .children(self.report),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .children(self.bylines),
            )
            .child(self.badges);
        let body = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(colors.space(4))
            .p(colors.space(4))
            .child(self.description)
            .child(detail_actions(self.actions, self.primary, cx));
        let panel = crate::scrollbars::panel(
            div()
                .id(self.id)
                .role(Role::Region)
                .aria_label(self.name.clone())
                .w_full()
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .bg(colors.surface)
                .border_1()
                .border_color(colors.border)
                .rounded(colors.radius("lg"))
                .text_size(colors.font_size)
                .child(picture)
                .child(head)
                .child(facts_strip(self.facts, cx).flex_none())
                .child(body),
            None,
        );
        // Named after the item, so another selection starts at its top.
        div()
            .id(SharedString::from(format!("{}-{}", self.id, self.name)))
            .relative()
            .w_full()
            .min_h_0()
            .flex()
            .flex_col()
            .when(dialog, |frame| {
                frame.max_h((window.viewport_size().height - px(96.)).max(px(200.)))
            })
            .child(panel)
            .when(!dialog, |frame| {
                frame.child(rounded_corners(colors.radius("lg"), colors.bg))
            })
    }
}

/// One action to a line, so a label is never cut, and the one the panel is
/// for last.
pub(in crate::views) fn detail_actions(actions: Vec<Button>, primary: AnyElement, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(tokens(cx).space(2))
        .child(div().flex().flex_col().gap(px(2.)).children(actions))
        .child(primary)
}

/// The web's `FactsStrip` with two columns: a tinted band of figures, each
/// under its label in small capitals. Long labels and values wrap.
pub(in crate::views) fn facts_strip(facts: Vec<(String, String, bool)>, cx: &App) -> Div {
    let colors = tokens(cx);
    div()
        .grid()
        .grid_cols(2)
        .gap_y(colors.space(3))
        .py(px(14.))
        .px(colors.space(4))
        .bg(colors.surface.blend(colors.bg.opacity(0.45)))
        .border_t_1()
        .border_b_1()
        .border_color(colors.border)
        .children(
            facts
                .iter()
                .enumerate()
                .map(|(index, (key, value, unknown))| {
                    fact_cell(index % 2, key, value, *unknown, false, cx)
                }),
        )
}

/// One figure of a facts strip, with a hairline before all but the first in
/// its row.
pub(in crate::views) fn fact_cell(
    col: usize,
    label: &str,
    value: &str,
    unknown: bool,
    emphasis: bool,
    cx: &App,
) -> Div {
    let colors = tokens(cx);
    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(3.))
        // Room for "Abweichung" in a third of the leaderboard's panel.
        .pr(px(2.))
        .when(col > 0, |cell| {
            cell.pl(px(8.)).border_l_1().border_color(colors.border)
        })
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight(650.))
                .text_color(if emphasis { colors.text } else { colors.subtle })
                .child(label.to_uppercase()),
        )
        .child(
            div()
                .text_size(px(15.))
                .font_weight(if unknown {
                    FontWeight::MEDIUM
                } else if emphasis {
                    FontWeight::BOLD
                } else {
                    FontWeight::SEMIBOLD
                })
                .text_color(if unknown { colors.muted } else { colors.text })
                .child(value.to_owned()),
        )
}

pub(in crate::views) fn detail_action(
    id: impl Into<ElementId>,
    icon_name: &str,
    label: String,
    danger: bool,
    cx: &App,
) -> Button {
    let colors = tokens(cx);
    let fg = if danger {
        colors.color("error-text")
    } else {
        colors.text
    };
    let icon_fg = if danger { fg } else { colors.muted };
    detail_action_frame(id, cx)
        .text_color(fg)
        .accessibility_label(label.clone())
        .tooltip(label.clone())
        .child(detail_action_content(
            crate::theme::icon(icon_name)
                .size(px(15.))
                .flex_none()
                .text_color(icon_fg),
            label,
            cx,
        ))
}

pub(in crate::views) fn detail_action_frame(id: impl Into<ElementId>, cx: &App) -> Button {
    let colors = tokens(cx);
    crate::controls::button(id)
        .ghost()
        .w_full()
        .h(px(32.))
        .px(colors.space(3))
        .rounded(colors.radius("md"))
}

pub(in crate::views) fn detail_action_content(
    icon: impl IntoElement,
    label: impl Into<SharedString>,
    _cx: &App,
) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(8.))
        .min_w_0()
        .child(icon)
        .child(
            div()
                .truncate()
                .min_w_0()
                .text_size(px(13.))
                .child(label.into()),
        )
}

/// Copies a description, and says for two seconds that it did.
#[derive(IntoElement)]
struct DescriptionCopy {
    id: SharedString,
    text: String,
}

impl RenderOnce for DescriptionCopy {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let copied = window.use_keyed_state(self.id.clone(), cx, |_, _| None::<Task<()>>);
        let done = copied.read(cx).is_some();
        let colors = tokens(cx);
        let label = t(if done {
            "vault.descriptionCopied"
        } else {
            "vault.copyDescription"
        });
        let glyph = crate::theme::icon(if done { "check" } else { "copy" }).size(px(13.));
        let text = self.text;
        crate::controls::button(self.id)
            .ghost()
            .size(px(22.))
            .flex_none()
            .rounded(colors.radius("sm"))
            .text_color(if done {
                colors.color("ok-text")
            } else {
                colors.muted
            })
            .icon(glyph)
            .accessibility_label(label.clone())
            .tooltip(label)
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                copied.update(cx, |state, cx| {
                    *state = Some(cx.spawn(async move |state, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(2))
                            .await;
                        let _ = state.update(cx, |state, cx| {
                            *state = None;
                            cx.notify();
                        });
                    }));
                    cx.notify();
                });
            })
    }
}

/// The whole description with its lines and links: the panel around it
/// scrolls.
pub(in crate::views) fn detail_description(
    id: &'static str,
    title: String,
    description: Option<String>,
    empty: String,
    cx: &App,
) -> Div {
    let colors = tokens(cx);
    let description = description
        .map(|text| text.replace("\r\n", "\n").replace('\r', "\n"))
        .filter(|text| !text.trim().is_empty());
    // `.vault-description-copy`: a 22 px icon button, muted until hovered.
    let copy = description.clone().map(|text| DescriptionCopy {
        id: SharedString::from(format!("{id}-copy")),
        text,
    });
    let text = description.unwrap_or(empty);
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .min_w_0()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .min_h(px(22.))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(11.))
                        .font_weight(FontWeight(650.))
                        .text_color(colors.subtle)
                        .child(title.to_uppercase()),
                )
                .children(copy),
        )
        .child(
            div()
                .min_w_0()
                .text_size(px(12.5))
                .line_height(relative(1.45))
                .text_color(colors.muted)
                .child(linked_text(id, text, cx)),
        )
}

fn linked_text(id: &'static str, text: String, cx: &App) -> impl IntoElement {
    let colors = tokens(cx);
    let links = https_ranges(&text);
    let link_style = HighlightStyle {
        color: Some(colors.accent),
        underline: Some(UnderlineStyle {
            color: Some(colors.accent),
            thickness: px(1.),
            wavy: false,
        }),
        ..Default::default()
    };
    let highlights = links
        .iter()
        .map(|range| (range.clone(), link_style))
        .collect::<Vec<_>>();
    let addresses = links
        .iter()
        .map(|range| text[range.clone()].to_owned())
        .collect::<Vec<_>>();
    InteractiveText::new(
        SharedString::from(format!("{id}-text")),
        StyledText::new(text).with_highlights(highlights),
    )
    .on_click(links, move |which, _, cx| {
        if let Some(address) = addresses
            .get(which)
            .and_then(|address| crate::urls::https_link(address))
        {
            cx.open_url(&address);
        }
    })
}

/// The HTTPS addresses in a run of plain text, as `linkifyText` in
/// `ui/src/shared/linkify.ts` finds them: `https://` and what follows up to a
/// space, a quote or an angle bracket, less the punctuation a sentence puts
/// after an address.
fn https_ranges(text: &str) -> Vec<Range<usize>> {
    const SCHEME: &str = "https://";
    let stops = |c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'');
    let mut ranges = Vec::new();
    let mut from = 0;
    while let Some(found) = text[from..].find(SCHEME) {
        let start = from + found;
        let rest = start + SCHEME.len();
        let run_end = text[rest..]
            .char_indices()
            .find(|&(_, c)| stops(c))
            .map_or(text.len(), |(at, _)| rest + at);
        let mut end = run_end;
        while let Some(last) = text[rest..end].chars().next_back() {
            if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}') {
                end -= last.len_utf8();
            } else {
                break;
            }
        }
        // The pattern needs a character after the scheme and a last one that
        // is not punctuation: two at least.
        if text[rest..end].chars().nth(1).is_some() {
            ranges.push(start..end);
            from = end;
        } else {
            from = rest;
        }
    }
    ranges
}

/// The page background over the corners of a rounded panel whose content
/// reaches its edges. The web panel's `overflow` clips the picture at its top,
/// and the facts band scrolling past, to the rounded outline; GPUI clips to
/// the rectangle, which left their square corners outside the border's curve.
/// Laid over the panel as its last sibling in a `relative` frame of its size.
pub(in crate::views) fn rounded_corners(radius: Pixels, outside: Hsla) -> impl IntoElement {
    // A quarter circle as one cubic Bezier curve.
    const KAPPA: f32 = 0.552_284_8;
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let radius = radius
                .min(bounds.size.width / 2.)
                .min(bounds.size.height / 2.);
            let reach = radius * (1. - KAPPA);
            let origin = bounds.origin;
            let (right, bottom) = (origin.x + bounds.size.width, origin.y + bounds.size.height);
            for (corner, sx, sy) in [
                (origin, 1., 1.),
                (point(right, origin.y), -1., 1.),
                (point(origin.x, bottom), 1., -1.),
                (point(right, bottom), -1., -1.),
            ] {
                let mut builder = PathBuilder::fill();
                builder.move_to(corner);
                builder.line_to(point(corner.x + radius * sx, corner.y));
                builder.cubic_bezier_to(
                    point(corner.x, corner.y + radius * sy),
                    point(corner.x + reach * sx, corner.y),
                    point(corner.x, corner.y + reach * sy),
                );
                builder.close();
                if let Ok(path) = builder.build() {
                    window.paint_path(path, outside);
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// Square icon-only button for card footers and installed rows (`28px` or `30px`),
/// with optional danger styling for uninstall actions.
pub(in crate::views) fn square_icon_button(
    id: impl Into<ElementId>,
    icon_name: &str,
    size: Pixels,
    danger: bool,
    cx: &App,
) -> Button {
    let colors = tokens(cx);
    let btn = crate::controls::button(id)
        .w(size)
        .h(size)
        .px_0()
        .rounded(colors.radius("sm"))
        .border_1();
    if danger {
        let err_text = colors.color("error-text");
        // The ghost variant clears the border on hover. Keep the outline
        // stable and vary only the tint as the pointer moves and presses.
        btn.custom(
            ButtonCustomVariant::new(cx)
                .color(colors.error.opacity(0.45))
                .foreground(err_text)
                .hover(colors.error.opacity(0.14))
                .active(colors.error.opacity(0.22)),
        )
        .bg(colors.error.opacity(0.06))
        .child(
            crate::theme::icon(icon_name)
                .size(px(14.))
                .text_color(err_text),
        )
    } else {
        btn.ghost()
            .border_color(colors.border)
            .text_color(colors.muted)
            .child(crate::theme::icon(icon_name).size(px(14.)))
    }
}

pub(in crate::views) struct Grid {
    pub list: ListState,
    columns: usize,
    keys: Vec<String>,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            list: ListState::new(0, ListAlignment::Top, px(250.)),
            columns: 1,
            keys: Vec::new(),
        }
    }
}

impl Grid {
    pub fn sync(&mut self, columns: usize, keys: impl IntoIterator<Item = String>) {
        let columns = columns.max(1);
        let keys: Vec<_> = keys.into_iter().collect();
        let old_rows = self.keys.chunks(self.columns);
        let new_rows = keys.chunks(columns);
        let old_count = old_rows.len();
        let new_count = new_rows.len();
        let prefix = old_rows
            .clone()
            .zip(new_rows.clone())
            .take_while(|(old, new)| old == new)
            .count();
        let suffix = old_rows
            .rev()
            .zip(new_rows.rev())
            .take(old_count.min(new_count) - prefix)
            .take_while(|(old, new)| old == new)
            .count();
        if old_count == 0 {
            // Rows that fill an empty list start it at the top. A splice would
            // move a scroll position set beforehand (`rewind`, item 0) past
            // the inserted rows, to the end of the list.
            self.list.reset(new_count);
        } else if prefix + suffix < old_count.max(new_count) {
            self.list
                .splice(prefix..old_count - suffix, new_count - prefix - suffix);
        }
        self.columns = columns;
        self.keys = keys;
    }

    pub fn row(&self, index: usize) -> Range<usize> {
        let first = index * self.columns;
        first..(first + self.columns).min(self.keys.len())
    }

    pub fn row_element(&self, children: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
        let theme = tokens(cx);
        // A flex box of its own, so a card fills the height of its row.
        let cell = || div().flex().flex_1().min_w_0();
        div()
            .w_full()
            .flex()
            .items_stretch()
            .gap(theme.space(2))
            .pb(theme.space(2))
            .children(
                children
                    .into_iter()
                    .map(|child| cell().child(child))
                    .chain(std::iter::repeat_with(cell))
                    .take(self.columns),
            )
    }
}

pub(in crate::views) fn format_bytes(bytes: u32) -> String {
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1_048_575 => format!("{} KB", (bytes + 512) / 1024),
        1_048_576..=1_073_741_823 => format!("{:.1} MB", f64::from(bytes) / 1_048_576.),
        _ => format!("{:.2} GB", f64::from(bytes) / 1_073_741_824.),
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{px, ListOffset};

    use super::{
        https_ranges, page_items, pager_number_items, parse_jump_page, Grid, MAX_PAGE_INDICATORS,
    };

    #[test]
    fn vault_description_links_https_addresses_without_trailing_punctuation() {
        let text = "Forum (see https://forum.faforever.com/t/1). Also http://x.dev and https://a.b/c?d=1, done";
        let found = https_ranges(text)
            .into_iter()
            .map(|range| &text[range])
            .collect::<Vec<_>>();
        assert_eq!(
            found,
            ["https://forum.faforever.com/t/1", "https://a.b/c?d=1"]
        );
        assert!(https_ranges("only https:// and https://x.").is_empty());
        let text = "Ünïcode https://example.org/ü\nnext";
        let found = https_ranges(text);
        assert_eq!(&text[found[0].clone()], "https://example.org/ü");
    }

    #[test]
    fn vault_grid_splices_rows_and_keeps_the_anchor() {
        let mut grid = Grid::default();
        grid.sync(2, ["a", "b", "c", "d", "e"].map(str::to_owned));
        assert_eq!(grid.list.item_count(), 3);
        assert_eq!(grid.row(2), 4..5);
        grid.list.scroll_to(ListOffset {
            item_ix: 1,
            offset_in_item: px(0.),
        });

        grid.sync(2, ["x", "y", "a", "b", "c", "d", "e"].map(str::to_owned));
        assert_eq!(grid.list.item_count(), 4);
        assert_eq!(grid.list.logical_scroll_top().item_ix, 2);
        assert_eq!(grid.row(3), 6..7);

        grid.sync(3, ["x", "y", "a", "b", "c", "d", "e"].map(str::to_owned));
        assert_eq!(grid.list.item_count(), 3);
        assert_eq!(grid.row(2), 6..7);

        grid.sync(3, []);
        assert_eq!(grid.list.item_count(), 0);
    }

    #[test]
    fn replay_pagination_last_page_is_unique_and_authoritative() {
        let pages = |current, total, known| pager_number_items(current, total, known, true);
        assert!(pages(1, 1, Some(1)).is_empty());
        assert_eq!(pages(1, 5, Some(5)), (1..=5).map(Some).collect::<Vec<_>>());
        let mut distant = (1..=9).map(Some).collect::<Vec<_>>();
        distant.extend([None, Some(34)]);
        assert_eq!(pages(1, 34, Some(34)), distant);
        let mut adjacent = (1..=9).map(Some).collect::<Vec<_>>();
        adjacent.push(Some(10));
        assert_eq!(pages(1, 10, Some(10)), adjacent);
        assert_eq!(
            pages(34, 34, Some(34)),
            (26..=34).map(Some).collect::<Vec<_>>()
        );
        assert_eq!(
            pages(30, 34, Some(34)),
            (26..=34).map(Some).collect::<Vec<_>>()
        );
        assert_eq!(pages(1, 34, None), (1..=9).map(Some).collect::<Vec<_>>());
        // The API may report more rows than the prior total indicated.
        assert_eq!(
            pages(34, 35, Some(34)),
            (27..=35).map(Some).collect::<Vec<_>>()
        );
        assert_eq!(
            pager_number_items(1, 34, Some(34), false),
            (1..=9).map(Some).collect::<Vec<_>>()
        );
        assert_eq!(parse_jump_page("42", Some(34)), Some(34));
        assert_eq!(parse_jump_page("34", Some(5)), Some(5));
    }

    #[test]
    fn vault_pagination_window_matches_web_component() {
        assert!(page_items(1, 1, MAX_PAGE_INDICATORS).is_empty());
        assert_eq!(page_items(1, 5, MAX_PAGE_INDICATORS), vec![1, 2, 3, 4, 5]);
        assert_eq!(
            page_items(1, 20, MAX_PAGE_INDICATORS),
            (1..=9).collect::<Vec<_>>()
        );
        assert_eq!(
            page_items(10, 20, MAX_PAGE_INDICATORS),
            (6..=14).collect::<Vec<_>>()
        );
        assert_eq!(
            page_items(20, 20, MAX_PAGE_INDICATORS),
            (12..=20).collect::<Vec<_>>()
        );
        assert_eq!(parse_jump_page(" 42 ", Some(20)), Some(20));
        assert_eq!(parse_jump_page("0", Some(20)), Some(1));
        assert_eq!(parse_jump_page("15", None), Some(15));
        assert_eq!(parse_jump_page("abc", Some(20)), None);
    }
}
