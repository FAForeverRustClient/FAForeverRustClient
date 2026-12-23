//! Pieces the three Changelog sections share: panels, the empty state, a
//! status notice, a badge, the note's header, list rows, and remembering a
//! list's search the way the filter setting says.

use faf_domain::state::settings::FilterMemory;
use faf_domain::state::{AppState, SettingsCommand};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Disableable, Icon, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::text::plain_error;
use crate::core::Core;
use crate::i18n::t;
use crate::theme::{icon, tokens, Tokens};

/// The release list's width beside the note.
pub const SIDEBAR_WIDTH: f32 = 260.;
/// The window width at or below which the list stacks above the note
/// (`@media (max-width: 900px)` in `changelog.css`).
pub const STACK_BELOW: f32 = 900.;
/// A row in the release lists.
pub const LIST_ROW: f32 = 32.;

/// Whether the release list stacks above the note at this window width.
pub fn is_stacked(window: &Window) -> bool {
    f32::from(window.viewport_size().width) <= STACK_BELOW
}

/// Whether the window is in the compact stacked height band
/// (`@media (max-width: 900px) and (max-height: 600px)` in `changelog.css`).
pub fn is_compact_height(window: &Window) -> bool {
    let size = window.viewport_size();
    f32::from(size.width) <= STACK_BELOW && f32::from(size.height) <= 600.
}

/// The workspace's width in this window, beside the rail as the shell drew it.
pub fn workspace_width(window: &Window, cx: &App) -> f32 {
    (f32::from(window.viewport_size().width) - crate::shell::rail_width(window, cx)).max(200.)
}

/// The note surface's inline width, matching `@container changelog-note`.
pub fn note_width(window: &Window, cx: &App) -> f32 {
    let workspace = workspace_width(window, cx);
    let pad = f32::from(crate::theme::page_padding(cx)) * 2.;
    if is_stacked(window) {
        (workspace - pad).max(200.)
    } else {
        let gap = f32::from(tokens(cx).space(4));
        (workspace - pad - SIDEBAR_WIDTH - gap).max(200.)
    }
}

/// `amount` of `other` mixed into `base`, in sRGB like CSS `color-mix`.
pub fn mix_srgb(base: Hsla, other: Hsla, amount: f32) -> Hsla {
    let a = Rgba::from(base);
    let b = Rgba::from(other);
    let channel = |x: f32, y: f32| x + (y - x) * amount;
    Hsla::from(Rgba {
        r: channel(a.r, b.r),
        g: channel(a.g, b.g),
        b: channel(a.b, b.b),
        a: channel(a.a, b.a),
    })
}

/// A bordered surface, as the web client's `surface-panel`.
pub fn panel(colors: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .min_h_0()
        .min_w_0()
        .overflow_hidden()
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
        .rounded(colors.radius("lg"))
}

/// A search field with its accessible label (13 px icon for sidebar search).
pub fn search_field(state: &Entity<InputState>, aria_key: &str, colors: &Tokens) -> Input {
    search_field_with_icon(state, aria_key, 13., colors)
}

/// A search field with a custom leading icon size (e.g. 16 px in archive modal).
pub fn search_field_with_icon(
    state: &Entity<InputState>,
    aria_key: &str,
    icon_size: f32,
    colors: &Tokens,
) -> Input {
    Input::new(state)
        .small()
        .min_h(px(34.))
        .px(px(10.))
        .gap(px(8.))
        .text_size(px(13.))
        .bg(colors.surface)
        .prefix(icon("search").size(px(icon_size)).text_color(colors.muted))
        .aria_label(t(aria_key))
}

/// A failure said plainly, with the system's own wording kept as the
/// element's description for a bug report.
pub fn failure_line(id: impl Into<ElementId>, reason: &str, colors: &Tokens) -> Stateful<Div> {
    let plain = plain_error(reason);
    div()
        .id(id)
        .role(Role::Label)
        .aria_label(plain.clone())
        .aria_description(reason.to_string())
        .text_color(colors.muted)
        .child(plain)
}

/// A whole surface with nothing to show: a title, a hint and an action.
pub fn empty_state(
    id: &str,
    title: String,
    hint: Option<AnyElement>,
    action: Option<Button>,
    colors: &Tokens,
) -> AnyElement {
    // The web `EmptyState`: the view's icon, the title at 14 px, the hint
    // small and quiet, the way out as the primary button.
    let glyph = if id.starts_with("units") {
        "units"
    } else {
        "changelog"
    };
    div()
        .id(SharedString::from(format!("{id}-empty")))
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .items_center()
        .justify_center()
        .gap(px(3.))
        .p(colors.space(4))
        .text_color(colors.subtle)
        .child(icon(glyph).size(px(20.)))
        .child(
            div()
                .id(SharedString::from(format!("{id}-empty-title")))
                .role(Role::Heading)
                .aria_level(2)
                .aria_label(title.clone())
                .mt(px(7.))
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .text_color(colors.text)
                .child(title),
        )
        .when_some(hint, |state, hint| {
            state.child(
                div()
                    .max_w(px(320.))
                    .text_center()
                    .text_size(px(12.))
                    .child(hint),
            )
        })
        .when_some(action, |state, action| {
            state.child(div().mt(colors.space(2)).child(action.primary()))
        })
        .into_any_element()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Info,
    Error,
}

/// A notice inside a surface, as the web client's `StatusNotice`.
pub fn notice(
    id: &str,
    tone: Tone,
    text: String,
    detail: Option<String>,
    action: Option<Button>,
    colors: &Tokens,
) -> AnyElement {
    let edge = match tone {
        Tone::Info => colors.border,
        Tone::Error => colors.error,
    };
    div()
        .id(SharedString::from(format!("{id}-notice")))
        .role(if tone == Tone::Error {
            Role::Alert
        } else {
            Role::Status
        })
        .aria_label(text.clone())
        .when_some(detail, |notice, detail| notice.aria_description(detail))
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(colors.space(3))
        .gap_y(colors.space(2))
        .pl(colors.space(3))
        .pr(colors.space(2))
        .py(colors.space(2))
        .bg(colors.surface)
        .border_1()
        .border_color(edge)
        .rounded(colors.radius("md"))
        .text_size(px(13.))
        .text_color(colors.muted)
        .child(
            icon(if tone == Tone::Error { "alert" } else { "info" })
                .size(px(15.))
                .text_color(if tone == Tone::Error {
                    colors.color("error-text")
                } else {
                    colors.muted
                }),
        )
        // `.status-notice-text` asks for 200 px, so in the narrow list the
        // text takes its own line under the icon, and the action keeps to
        // the right edge (`.status-notice-actions`).
        .child(div().flex_1().flex_basis(px(200.)).min_w_0().child(text))
        .when_some(action, |notice, action| {
            notice.child(div().ml_auto().child(action))
        })
        .into_any_element()
}

/// A small button in a notice: 12 px on a 28 px button.
pub fn action_button(id: impl Into<ElementId>, label: String) -> Button {
    crate::controls::button(id)
        .xsmall()
        .h(px(28.))
        .px(px(10.))
        .label(label)
}

/// A standard 32 px button for an empty state's primary action.
pub fn empty_action_button(id: impl Into<ElementId>, label: String) -> Button {
    crate::controls::button(id)
        .h(px(32.))
        .px(px(12.))
        .label(label)
}

/// A muted list status line (`.changelog-list-note`: 13 px, 12 px by 8 px).
pub fn list_note(text: String, colors: &Tokens) -> Div {
    div()
        .py(colors.space(3))
        .px(colors.space(2))
        .text_size(px(13.))
        .text_color(colors.muted)
        .child(text)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BadgeTone {
    Neutral,
    Ok,
    Accent,
}

/// A badge, matching `.vault-badge` in `vault.css`.
pub fn badge(text: String, tone: BadgeTone, colors: &Tokens) -> Div {
    let (fg, bg, border) = match tone {
        BadgeTone::Neutral => (colors.muted, colors.surface_raised, colors.border),
        BadgeTone::Ok => (
            colors.color("ok-text"),
            colors.ok.opacity(0.12),
            colors.ok.opacity(0.25),
        ),
        BadgeTone::Accent => (
            colors.accent,
            colors.accent.opacity(0.12),
            colors.accent.opacity(0.25),
        ),
    };
    div()
        .flex_none()
        .px(px(6.))
        .py(px(2.))
        .rounded(colors.radius("sm"))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(px(11.))
        .font_weight(FontWeight(650.))
        .line_height(px(13.2))
        .text_color(fg)
        .child(text.to_uppercase())
}

/// Placeholder bars while a note loads, matching `.changelog-skeleton`.
pub fn note_skeleton(colors: &Tokens) -> Div {
    let bar = |width: f32, height: f32, mb: f32| {
        div()
            .h(px(height))
            .w(relative(width))
            .when(mb > 0., |bar| bar.mb(px(mb)))
            .rounded(colors.radius("sm"))
            .bg(colors.surface_raised)
    };
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(bar(0.4, 16., 6.))
        .child(bar(1.0, 12., 0.))
        .child(bar(1.0, 12., 0.))
        .child(bar(0.6, 12., 0.))
}

/// What a step button does when pressed.
pub type StepAction = Box<dyn Fn(&mut Window, &mut App)>;

/// One step button over the note: newer or older.
pub struct Step {
    pub id: &'static str,
    pub icon: Icon,
    pub label: String,
    pub tooltip: String,
    pub enabled: bool,
}

/// The note's header: title, a line of tags and the date, the newer and
/// older buttons, and the external page.
pub fn note_head(
    title: String,
    meta: Vec<AnyElement>,
    steps: [(Step, StepAction); 2],
    external: (String, Option<String>),
    compact: bool,
    colors: &Tokens,
) -> AnyElement {
    let (external_label, external_url) = external;
    let external_btn = crate::controls::button("changelog-external")
        .h(px(32.))
        .when(compact, |btn| btn.w(px(32.)).p(px(0.)))
        .when(!compact, |btn| btn.px(px(12.)))
        .accessibility_label(external_label.clone())
        .tooltip(external_label.clone())
        .disabled(external_url.is_none())
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .child(icon("external").size(px(13.)))
                .when(!compact, |row| {
                    row.child(div().text_size(px(12.)).child(external_label))
                }),
        )
        .when_some(external_url, |button, url| {
            button.on_click(move |_, _, cx| cx.open_url(&url))
        });

    div()
        .flex()
        .flex_wrap()
        .items_start()
        .justify_between()
        .gap(if compact {
            colors.space(2)
        } else {
            colors.space(4)
        })
        .when(compact, |head| head.px(px(14.)).py(px(12.)))
        .when(!compact, |head| head.px(px(24.)).pt(px(18.)).pb(px(16.)))
        .border_b_1()
        .border_color(colors.border)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(180.))
                .gap(px(6.))
                .child(
                    div()
                        .id("changelog-note-title")
                        .role(Role::Heading)
                        .aria_level(1)
                        .aria_label(title.clone())
                        .text_size(px(if compact { 18. } else { 20. }))
                        .font_weight(FontWeight::BOLD)
                        .line_height(px(if compact { 22.5 } else { 25. }))
                        .text_color(colors.text)
                        .child(title),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .min_h(px(18.))
                        .gap_x(colors.space(3))
                        .gap_y(px(6.))
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .children(meta),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(colors.space(2))
                .child(
                    // One framed pair with a hairline between (`.changelog-step`).
                    div()
                        .id("changelog-steps")
                        .role(Role::Group)
                        .flex()
                        .h(px(32.))
                        .overflow_hidden()
                        .border_1()
                        .border_color(colors.border)
                        .rounded(colors.radius("md"))
                        .children(
                            steps
                                .into_iter()
                                .enumerate()
                                .map(|(index, (step, action))| {
                                    crate::controls::button(step.id)
                                        .ghost()
                                        .w(px(32.))
                                        .h_full()
                                        .rounded(px(0.))
                                        .when(index > 0, |button| {
                                            button.border_l_1().border_color(colors.border)
                                        })
                                        .icon(step.icon.size(px(15.)))
                                        .tooltip(step.tooltip)
                                        .accessibility_label(step.label)
                                        .disabled(!step.enabled)
                                        .on_click(move |_, window, cx| action(window, cx))
                                }),
                        ),
                )
                .child(external_btn),
        )
        .into_any_element()
}

/// The header's shape while nothing is selected yet, so the reading area
/// does not move down when the first note arrives (`.changelog-head-skeleton`).
pub fn head_skeleton(colors: &Tokens) -> AnyElement {
    div()
        .px(px(24.))
        .pt(px(18.))
        .pb(px(16.))
        .border_b_1()
        .border_color(colors.border)
        .child(
            div()
                .flex()
                .flex_col()
                .justify_center()
                .min_h(px(49.))
                .gap(px(6.))
                .child(
                    div()
                        .w(px(220.))
                        .h(px(25.))
                        .rounded(colors.radius("sm"))
                        .bg(colors.surface_raised),
                )
                .child(
                    div()
                        .w(px(140.))
                        .h(px(18.))
                        .rounded(colors.radius("sm"))
                        .bg(colors.surface_raised),
                ),
        )
        .into_any_element()
}

/// A selectable row in a release list.
pub fn list_row(
    id: SharedString,
    label: String,
    selected: bool,
    focus: &FocusHandle,
    colors: &Tokens,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::ListItem)
        .aria_label(label)
        .aria_selected(selected)
        .track_focus(focus)
        .min_h(px(30.))
        .w_full()
        .flex()
        .items_center()
        .gap(colors.space(2))
        .px(colors.space(2))
        .rounded(colors.radius("sm"))
        .text_size(px(13.))
        .cursor_pointer()
        .border_1()
        .border_color(if selected {
            colors.border_strong
        } else {
            colors.border_strong.opacity(0.)
        })
        .when(selected, |row| row.bg(colors.surface_raised))
        .text_color(if selected { colors.text } else { colors.muted })
        .when(!selected, |row| {
            row.hover(|row| row.bg(colors.surface_hover).text_color(colors.text))
        })
        .focus_visible(|row| {
            row.bg(colors.surface_hover)
                .border_1()
                .border_color(colors.accent)
        })
}

/// A list's remembered search as stored, read when the list is built. The
/// backend clears stored filters at startup unless the setting keeps them.
pub fn stored_filter(state: &AppState, key: &str) -> Option<serde_json::Value> {
    if state.settings.general.filter_memory == FilterMemory::Never {
        return None;
    }
    state
        .settings
        .browsing
        .remembered_filters
        .get(key)
        .and_then(|raw| serde_json::from_str(raw).ok())
}

// All three searches patch the same remembered_filters map. Batch text
// edits together, keeping filtering synchronous and discrete choices immediate.
#[derive(Default)]
struct PendingFilters {
    edits: std::collections::BTreeMap<String, String>,
    timer: Option<Task<()>>,
}

impl Global for PendingFilters {}

fn filter_patch(
    state: &AppState,
    edits: std::collections::BTreeMap<String, String>,
) -> Option<SettingsCommand> {
    if state.settings.general.filter_memory != FilterMemory::Restart || edits.is_empty() {
        return None;
    }
    Some(SettingsCommand::PatchRememberedFilters {
        changes: edits
            .into_iter()
            .map(|(key, value)| (key, Some(value)))
            .collect(),
    })
}

pub fn flush_filters(core: &Entity<Core>, cx: &mut App) {
    let pending = cx.default_global::<PendingFilters>();
    pending.timer = None;
    let edits = std::mem::take(&mut pending.edits);
    if edits.is_empty() {
        return;
    }
    let save = core
        .read(cx)
        .dispatch_from_state_and_wait(move |state| filter_patch(state, edits).map(Into::into));
    crate::local_save::enqueue_async(cx, async move {
        let _ = save.await;
    });
}

pub fn remember_search(core: &Entity<Core>, key: &str, value: String, cx: &mut App) {
    if !core
        .read(cx)
        .read(|s| s.settings.general.filter_memory == FilterMemory::Restart)
    {
        return;
    }
    let core = core.clone();
    let timer = cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(200))
            .await;
        cx.update(|cx| flush_filters(&core, cx));
    });
    let pending = cx.default_global::<PendingFilters>();
    pending
        .edits
        .insert(key.to_owned(), serde_json::Value::String(value).to_string());
    pending.timer = Some(timer);
}

pub fn persist_filter(core: &Entity<Core>, key: &str, value: serde_json::Value, cx: &mut App) {
    cx.default_global::<PendingFilters>()
        .edits
        .insert(key.to_owned(), value.to_string());
    flush_filters(core, cx);
}

/// Whether filters are forgotten when a list is left.
pub fn forgets_filters(core: &Entity<Core>, cx: &App) -> bool {
    core.read(cx)
        .read(|state| state.settings.general.filter_memory == FilterMemory::Never)
}

/// The colours a muted secondary line uses.
pub fn muted_line(text: String, cx: &App) -> Div {
    let colors = tokens(cx);
    div()
        .text_size(px(12.))
        .text_color(colors.muted)
        .child(text)
}

#[cfg(test)]
mod tests {
    use super::{filter_patch, AppState, FilterMemory, SettingsCommand};
    use std::collections::BTreeMap;

    #[test]
    fn queued_search_patches_keep_other_filters_and_respect_memory_changes() {
        let mut state = AppState::default();
        state.settings.general.filter_memory = FilterMemory::Restart;
        let edits = BTreeMap::from([("changelog.search".to_string(), r#""last""#.to_string())]);
        let key = "changelog.units.tech";
        state
            .settings
            .browsing
            .remembered_filters
            .insert(key.into(), "2".into());
        let Some(SettingsCommand::PatchRememberedFilters { changes }) =
            filter_patch(&state, edits.clone())
        else {
            panic!("expected a changed search");
        };
        assert!(!changes.contains_key(key));
        assert_eq!(
            changes["changelog.search"].as_ref(),
            Some(&edits["changelog.search"])
        );
        assert!(filter_patch(&state, BTreeMap::new()).is_none());
        state.settings.general.filter_memory = FilterMemory::Never;
        assert!(filter_patch(&state, edits).is_none());
    }
}
