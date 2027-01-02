//! Shared UI primitives, formatting, and OS folder helpers for Settings.

use crate::menu::AccessibleMenu;
use std::path::Path;
use std::rc::Rc;

use crate::controls::Button;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::theme::{icon, Tokens};

/// A titled or untitled card holding related setting rows divided by hairlines.
pub fn settings_group(
    id: impl Into<ElementId>,
    title: Option<String>,
    items: Vec<AnyElement>,
    colors: &Tokens,
) -> Stateful<Div> {
    let header = title.map(|title| group_title(title, colors));
    group_with_header(id, header, items, colors)
}

fn group_title(title: String, colors: &Tokens) -> Div {
    div()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.text)
        .child(title)
}

pub(super) fn resettable_group(
    id: impl Into<ElementId>,
    title: String,
    reset: Button,
    items: Vec<AnyElement>,
    colors: &Tokens,
) -> Stateful<Div> {
    let label = crate::i18n::t("settings.category.reset");
    let reset = reset
        .ghost()
        .small()
        .text_color(colors.color("faction-uef"))
        .accessibility_label(format!("{label}, {title}"))
        .label(label);
    let header = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(colors.space(2))
        .child(group_title(title, colors))
        .child(reset);
    group_with_header(id, Some(header), items, colors)
}

fn group_with_header(
    id: impl Into<ElementId>,
    header: Option<Div>,
    items: Vec<AnyElement>,
    colors: &Tokens,
) -> Stateful<Div> {
    let mut body = div()
        .flex()
        .flex_col()
        .px(colors.space(4))
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
        .rounded(colors.radius("lg"));

    let last = items.len().saturating_sub(1);
    for (idx, item) in items.into_iter().enumerate() {
        let wrapper = div()
            .when(idx < last, |d| d.border_b_1().border_color(colors.border))
            .child(item);
        body = body.child(wrapper);
    }

    div()
        .id(id)
        .flex()
        .flex_col()
        .when_some(header, |this, header| {
            this.child(header.mb(colors.space(2)))
        })
        .child(body)
}

/// The hint's measure: the web `max-width: 64ch` at 12 px.
const HINT_MEASURE: f32 = 414.;

// A synchronous pass over the active page. It ends before layout and never
// holds the window or any preferences. Off-page widgets are not constructed.
struct RowSearch {
    query: super::sections::Query,
    anchor: Option<ScrollAnchor>,
    claimed: bool,
}

thread_local! {
    static ROW_SEARCH: std::cell::RefCell<Option<RowSearch>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn search_rows<T>(
    text: &str,
    anchor: Option<ScrollAnchor>,
    render: impl FnOnce() -> T,
) -> (T, bool) {
    struct Restore(Option<RowSearch>);
    impl Drop for Restore {
        fn drop(&mut self) {
            ROW_SEARCH.replace(self.0.take());
        }
    }
    let search = (!text.trim().is_empty()).then(|| RowSearch {
        query: super::sections::Query::new(text),
        anchor,
        claimed: false,
    });
    let _restore = Restore(ROW_SEARCH.replace(search));
    let out = render();
    let claimed = ROW_SEARCH.with_borrow(|current| current.as_ref().is_some_and(|s| s.claimed));
    (out, claimed)
}

pub(super) fn match_search(texts: &[&str]) -> (bool, Option<ScrollAnchor>) {
    ROW_SEARCH.with_borrow_mut(|current| {
        if let Some(search) = current {
            if texts.iter().any(|text| search.query.matches(text)) {
                let anchor = search.anchor.take();
                if anchor.is_some() {
                    search.claimed = true;
                }
                return (true, anchor);
            }
        }
        (false, None)
    })
}

/// Decorate any custom row or entity-backed panel with search highlight and
/// scroll-to-match anchoring when any of `texts` match the active search query.
pub(super) fn searchable_block(texts: &[&str], inner: impl IntoElement, colors: &Tokens) -> Div {
    let (hit, anchor) = match_search(texts);
    div()
        .relative()
        .when_some(anchor, |d, anchor| {
            d.child(
                div()
                    .absolute()
                    .id("settings-search-hit")
                    .anchor_scroll(Some(anchor)),
            )
        })
        .when(hit, |d| {
            d.rounded(colors.radius("lg"))
                .border_l_2()
                .border_color(colors.accent)
                .pl(px(6.))
        })
        .child(inner)
}

/// One setting row: label + optional badge/hint/warning on the left, controls
/// right-aligned on the right.
pub fn setting_row(
    label: String,
    hint: Option<String>,
    warning: Option<String>,
    badge: Option<String>,
    control: impl IntoElement,
    colors: &Tokens,
) -> Div {
    let mut texts = vec![label.as_str()];
    if let Some(ref h) = hint {
        texts.push(h.as_str());
    }
    if let Some(ref b) = badge {
        texts.push(b.as_str());
    }
    let (hit, anchor) = match_search(&texts);
    let label_line = div()
        .flex()
        .items_center()
        .flex_wrap()
        .gap(colors.space(2))
        .child(
            div()
                .text_size(crate::text_scale::body())
                .line_height(px(20.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.text)
                .child(label),
        )
        .when_some(badge, |this, badge_text| {
            this.child(experimental_badge(badge_text, colors))
        });

    let copy = div()
        .flex()
        .flex_col()
        .flex_grow(1.)
        .flex_basis(px(200.))
        .min_w_0()
        .gap(colors.space(1))
        .child(label_line)
        .when_some(hint, |this, hint_text| {
            this.child(
                div()
                    .max_w(px(HINT_MEASURE))
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .text_color(colors.muted)
                    .child(hint_text),
            )
        })
        .when_some(warning, |this, warn_text| {
            this.child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .text_color(colors.color("warn-text"))
                    .child(
                        div()
                            .flex_none()
                            .pt(px(1.))
                            .child(icon("alert").size(px(14.))),
                    )
                    .child(div().flex_1().min_w_0().child(warn_text)),
            )
        });

    div()
        .when_some(anchor, |row, anchor| {
            row.child(
                div()
                    .absolute()
                    .id("settings-search-hit")
                    .anchor_scroll(Some(anchor)),
            )
        })
        .when(hit, |d| {
            d.bg(colors.surface_raised)
                .border_l_2()
                .border_color(colors.accent)
                .pl(px(8.))
        })
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x(px(24.))
        .gap_y(px(8.))
        .min_h(px(56.))
        .py(px(12.))
        .child(copy)
        .child(
            div()
                .flex()
                .max_w_full()
                .min_w_0()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap(colors.space(2))
                .child(control),
        )
}

/// A padded vertical block inside a settings group.
pub fn setting_block(colors: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(colors.space(2))
        .py(px(14.))
        .min_w_0()
}

/// Experimental uppercase pill badge, 11 px floor.
pub fn experimental_badge(text: String, colors: &Tokens) -> Div {
    div()
        .px(px(6.))
        .py(px(2.))
        .line_height(px(11.))
        .rounded(colors.radius("sm"))
        .bg(colors.warn.opacity(0.12))
        .border_1()
        .border_color(colors.warn.opacity(0.35))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.color("warn-text"))
        .child(text.to_uppercase())
}

/// An on/off switch drawn as the web `.switch` (38 by 22): off, a raised
/// track with a strong hairline and a muted thumb; on, the accent with the
/// contrast thumb. GPUI Kit's switch paints one thumb colour for both states,
/// so it could not show the muted thumb.
/// What a switch does when flipped, with the new state.
type SwitchHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct SettingSwitch {
    id: ElementId,
    checked: bool,
    disabled: bool,
    label: String,
    on_change: SwitchHandler,
}

pub fn setting_switch(
    id: impl Into<ElementId>,
    checked: bool,
    disabled: bool,
    label: String,
    on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> SettingSwitch {
    SettingSwitch {
        id: id.into(),
        checked,
        disabled,
        label,
        on_change: Rc::new(on_change),
    }
}

impl RenderOnce for SettingSwitch {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = crate::theme::tokens(cx).clone();
        let checked = self.checked;
        let disabled = self.disabled;
        let (click, key, a11y) = (
            self.on_change.clone(),
            self.on_change.clone(),
            self.on_change,
        );
        div()
            .id(self.id)
            .role(Role::Switch)
            .aria_label(self.label)
            .aria_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
            .when(!disabled, |node| node.tab_index(0).cursor_pointer())
            .when(disabled, |node| node.opacity(0.45))
            .flex_none()
            .w(px(38.))
            .h(px(22.))
            .p(px(3.))
            .flex()
            .items_center()
            .when(checked, |node| node.justify_end())
            .rounded_full()
            .border_1()
            .map(|track| {
                if checked {
                    track.bg(colors.accent).border_color(colors.accent)
                } else {
                    track
                        .bg(colors.surface_raised)
                        .border_color(colors.border_strong)
                }
            })
            .focus_visible(|style| style.border_color(colors.text))
            .when(!disabled, |node| {
                node.on_click(move |_, window, cx| click(!checked, window, cx))
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            key(!checked, window, cx);
                            cx.stop_propagation();
                        }
                    })
                    .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                        a11y(!checked, window, cx)
                    })
            })
            .child(div().size(px(14.)).rounded_full().bg(if checked {
                colors.accent_contrast
            } else {
                colors.muted
            }))
    }
}

/// A dropdown of the settings page (`.settings-select`), drawn as a field.
#[allow(clippy::too_many_arguments)]
pub fn settings_select<T: PartialEq + Clone + 'static>(
    id: impl Into<ElementId>,
    current_label: String,
    accessible: String,
    choices: Vec<(T, String)>,
    selected: T,
    disabled: bool,
    min_width: f32,
    on_select: impl Fn(T, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on_select = Rc::new(on_select);
    Button::new(id)
        .min_w(px(min_width))
        .max_w_full()
        .h(px(34.))
        .label(current_label.clone())
        .accessibility_label(format!("{accessible}: {current_label}"))
        .disabled(disabled)
        .dropdown_caret(true)
        .font_weight(FontWeight::NORMAL)
        .field()
        .accessible_menu(move |menu, _, _| {
            choices.iter().fold(menu, |menu, (choice, text)| {
                let select = on_select.clone();
                let choice = choice.clone();
                let is_selected = choice == selected;
                menu.item(
                    PopupMenuItem::new(text.clone())
                        .checked(is_selected)
                        .on_click(move |_, window, cx| select(choice.clone(), window, cx)),
                )
            })
        })
}

/// A horizontal segmented button group (e.g. Density, Scale, Columns,
/// Sidebar), as the web `.settings-segmented`: a raised strip with a hairline,
/// the choices as quiet text and the chosen one on the hover surface.
pub fn segmented_control<T: PartialEq + Copy + 'static>(
    group_id: &'static str,
    accessible: String,
    options: Vec<(T, String)>,
    selected: T,
    on_select: impl Fn(T, &mut Window, &mut App) + 'static,
    colors: &Tokens,
) -> impl IntoElement {
    segments(
        group_id,
        accessible,
        options,
        selected,
        on_select,
        colors,
        Strip::Plain,
    )
}

/// The same strip as tall as the text fields of a search bar.
pub fn field_segmented_control<T: PartialEq + Copy + 'static>(
    group_id: &'static str,
    accessible: String,
    options: Vec<(T, String)>,
    selected: T,
    on_select: impl Fn(T, &mut Window, &mut App) + 'static,
    colors: &Tokens,
) -> impl IntoElement {
    segments(
        group_id,
        accessible,
        options,
        selected,
        on_select,
        colors,
        Strip::Field,
    )
}

/// The same strip over the full width of a narrow popup, its choices closer
/// together and sharing the room (`.host-map-filter-choice`).
pub fn filling_segmented_control<T: PartialEq + Copy + 'static>(
    group_id: &'static str,
    accessible: String,
    options: Vec<(T, String)>,
    selected: T,
    on_select: impl Fn(T, &mut Window, &mut App) + 'static,
    colors: &Tokens,
) -> impl IntoElement {
    segments(
        group_id,
        accessible,
        options,
        selected,
        on_select,
        colors,
        Strip::Filling,
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Strip {
    Plain,
    Filling,
    Field,
}

fn segments<T: PartialEq + Copy + 'static>(
    group_id: &'static str,
    accessible: String,
    options: Vec<(T, String)>,
    selected: T,
    on_select: impl Fn(T, &mut Window, &mut App) + 'static,
    colors: &Tokens,
    strip: Strip,
) -> impl IntoElement {
    let filling = strip == Strip::Filling;
    let height = if strip == Strip::Field { 28. } else { 30. };
    let on_select = Rc::new(on_select);
    div()
        .id(group_id)
        .role(Role::Group)
        .aria_label(accessible)
        .flex()
        .flex_wrap()
        .items_center()
        .p(px(2.))
        .bg(colors.surface_raised)
        .border_1()
        .border_color(colors.border)
        .rounded(colors.radius("md"))
        .children(options.into_iter().enumerate().map(|(ix, (value, label))| {
            let active = value == selected;
            let (click, key, a11y) = (on_select.clone(), on_select.clone(), on_select.clone());
            div()
                .id((group_id, ix))
                .role(Role::Button)
                .aria_label(label.clone())
                .aria_toggled(if active {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .tab_index(0)
                .min_h(px(height))
                .px(px(if filling { 7. } else { 11. }))
                .flex()
                .items_center()
                .when(filling, |item| item.flex_grow(1.).justify_center())
                .text_size(px(14.))
                .rounded(colors.radius("sm"))
                .cursor_pointer()
                .map(|item| {
                    if active {
                        item.text_color(colors.text).bg(colors.surface_hover)
                    } else {
                        item.text_color(colors.muted)
                            .hover(|style| style.text_color(colors.text))
                    }
                })
                .focus_visible(|style| style.border_1().border_color(colors.accent))
                .on_click(move |_, window, cx| click(value, window, cx))
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        key(value, window, cx);
                        cx.stop_propagation();
                    }
                })
                .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                    a11y(value, window, cx)
                })
                .child(label)
        }))
}

/// A plain number field (`.number-input`): type a number or step it with the
/// arrow keys. What is typed counts as soon as it is a number; leaving the
/// field shows the value in force again, so an abandoned edit cannot leave it
/// blank.
#[derive(IntoElement)]
pub struct NumberField {
    id: &'static str,
    value: u32,
    min: u32,
    max: u32,
    step: u32,
    disabled: bool,
    accessible: String,
    on_change: NumberHandler,
}

type NumberHandler = Rc<dyn Fn(u32, &mut Window, &mut App)>;

#[allow(clippy::too_many_arguments)]
pub fn number_field(
    id: &'static str,
    value: u32,
    min: u32,
    max: u32,
    step: u32,
    disabled: bool,
    accessible: String,
    on_change: impl Fn(u32, &mut Window, &mut App) + 'static,
) -> NumberField {
    NumberField {
        id,
        value,
        min,
        max,
        step,
        disabled,
        accessible,
        on_change: Rc::new(on_change),
    }
}

struct NumberDraft {
    input: Entity<InputState>,
    /// Being typed in, so the field keeps what is typed.
    editing: bool,
    on_change: NumberHandler,
    range: (u32, u32),
    _events: Subscription,
}

impl RenderOnce for NumberField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = crate::theme::tokens(cx).clone();
        let shown = self.value.to_string();
        let draft = window.use_keyed_state(self.id, cx, |window, cx| {
            let input = cx.new(|cx| InputState::new(window, cx).default_value(shown.clone()));
            let _events = cx.subscribe_in(
                &input,
                window,
                |this: &mut NumberDraft, input, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        this.editing = true;
                        if let Ok(value) = input.read(cx).value().trim().parse::<u32>() {
                            let value = value.clamp(this.range.0, this.range.1);
                            this.on_change.clone()(value, window, cx);
                        }
                    }
                    InputEvent::Blur => {
                        this.editing = false;
                        cx.notify();
                    }
                    _ => {}
                },
            );
            NumberDraft {
                input,
                editing: false,
                on_change: self.on_change.clone(),
                range: (self.min, self.max),
                _events,
            }
        });
        draft.update(cx, |draft, _| draft.on_change = self.on_change.clone());
        let input = draft.read(cx).input.clone();
        if !draft.read(cx).editing && input.read(cx).value().as_ref() != shown {
            input.update(cx, |input, cx| input.set_value(shown, window, cx));
        }
        let (value, min, max, step) = (self.value, self.min, self.max, self.step);
        let (on_change, disabled) = (self.on_change, self.disabled);
        div()
            .w(px(58.))
            .flex_none()
            .when(disabled, |field| field.opacity(0.45))
            .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                let next = match event.keystroke.key.as_str() {
                    "up" => value.saturating_add(step).min(max),
                    "down" => value.saturating_sub(step).max(min),
                    _ => return,
                };
                if !disabled {
                    draft.update(cx, |draft, _| draft.editing = false);
                    on_change(next, window, cx);
                }
                cx.stop_propagation();
            })
            .child(
                Input::new(&input)
                    .small()
                    .h(px(28.))
                    .px(px(6.))
                    .text_size(px(12.))
                    .bg(colors.bg)
                    .border_color(colors.border_strong)
                    .rounded(colors.radius("sm"))
                    .disabled(disabled)
                    .aria_label(self.accessible),
            )
    }
}

pub use crate::notice::Tone as NoticeTone;

/// Callback attached to an inline status notice action button.
pub type NoticeAction = Rc<dyn Fn(&mut Window, &mut App)>;

/// Inline status banner matching `StatusNotice`.
pub fn status_notice(
    id: &'static str,
    tone: NoticeTone,
    message: String,
    action: Option<(String, NoticeAction)>,
) -> crate::notice::StatusNotice {
    crate::notice::StatusNotice::new(id, tone, message).actions(action.map(|(label, callback)| {
        crate::controls::button((id, 0usize))
            .label(label)
            .on_click(move |_, window, cx| callback(window, cx))
    }))
}

/// A binary byte count formatted to match `ui/src/shared/format/formatBytes.ts`.
pub fn format_bytes(bytes: f64) -> String {
    if !bytes.is_finite() || bytes <= 0.0 {
        return "0 B".to_string();
    }
    if bytes < 1024.0 {
        return format!("{} B", bytes.round() as u64);
    }
    if bytes < 1024.0 * 1024.0 {
        return format!("{} KB", (bytes / 1024.0).round() as u64);
    }
    if bytes < 1024.0 * 1024.0 * 1024.0 {
        return format!("{:.1} MB", bytes / (1024.0 * 1024.0));
    }
    format!("{:.2} GB", bytes / (1024.0 * 1024.0 * 1024.0))
}

/// Installer size matching `ui/src/shared/format/installerSize.ts`. Empty when 0.
pub fn format_installer_size(bytes: u32) -> String {
    if bytes == 0 {
        return String::new();
    }
    let mb = f64::from(bytes) / (1024.0 * 1024.0);
    if mb >= 1.0 {
        format!("{mb:.1} MB")
    } else {
        let kb = (f64::from(bytes) / 1024.0).round().max(1.0) as u64;
        format!("{kb} KB")
    }
}

pub use crate::errors::plain_error;

/// The local time of an RFC 3339 timestamp with seconds, on the given clock
/// (`18:05:09`, `6:05:09 PM`). Empty when unreadable.
pub fn format_clock_seconds(rfc3339: &str, use_24_hour: bool) -> String {
    crate::datetime::parse_instant(rfc3339)
        .map(|seconds| crate::datetime::clock_with_seconds(seconds, use_24_hour))
        .unwrap_or_default()
}

/// The local time of an RFC 3339 timestamp, on the given clock (`18:05`).
/// Empty when unreadable.
pub fn format_clock(rfc3339: &str, use_24_hour: bool) -> String {
    crate::datetime::parse_instant(rfc3339)
        .map(|seconds| crate::datetime::clock(seconds, use_24_hour))
        .unwrap_or_default()
}

/// The local numeric date and time of an RFC 3339 timestamp
/// (`16.09.2026 18:05`). Empty when unreadable.
pub fn format_short_datetime(rfc3339: &str, use_24_hour: bool) -> String {
    crate::datetime::parse_instant(rfc3339)
        .map(|seconds| crate::datetime::short_date_time_on(seconds, use_24_hour))
        .unwrap_or_default()
}

/// The local numeric date and time of a Unix second (`16.09.2026 18:05`).
pub fn format_unix_short_datetime(seconds: u32, use_24_hour: bool) -> String {
    crate::datetime::short_date_time_on(i64::from(seconds), use_24_hour)
}

/// Validate that a URL is plain HTTPS without embedded credentials before
/// opening it in the system browser.
pub fn open_https_url(url: &str, cx: &mut App) {
    let trimmed = url.trim();
    if let Some(rest) = trimmed.strip_prefix("https://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if !authority.is_empty() && !authority.contains('@') && !authority.contains(':') {
            cx.open_url(trimmed);
        }
    }
}

/// Open a local folder in the operating system's file manager, or reveal a file
/// in its parent folder when `reveal_file` is true.
pub fn open_folder_in_file_manager(path: &Path, reveal_file: bool) -> Result<(), String> {
    if !reveal_file {
        std::fs::create_dir_all(path)
            .map_err(|error| format!("could not create {}: {error}", path.display()))?;
    } else if !path.exists() {
        return Err(format!(
            "could not reveal {}: file not found",
            path.display()
        ));
    }

    #[cfg(target_os = "windows")]
    {
        let mut command = std::process::Command::new("explorer");
        if reveal_file {
            command.arg("/select,").arg(path);
        } else {
            command.arg(path);
        }
        command
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("could not open {}: {error}", path.display()))
    }

    #[cfg(target_os = "macos")]
    {
        let mut command = std::process::Command::new("open");
        if reveal_file {
            command.arg("-R").arg(path);
        } else {
            command.arg(path);
        }
        command
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("could not open {}: {error}", path.display()))
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = if reveal_file {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        std::process::Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("could not open {}: {error}", target.display()))
    }
}

/// Last path segment (file name) across Windows and Unix separators.
pub fn file_name_of(path: &str) -> &str {
    path.trim()
        .rsplit(['/', '\\'])
        .next()
        .filter(|part| !part.is_empty())
        .unwrap_or(path)
}

/// Parse `#rrggbb` into `Hsla`.
pub fn parse_hex_color(hex: &str) -> Option<Hsla> {
    let raw = hex.trim().strip_prefix('#')?;
    if raw.len() != 6 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&raw[0..2], 16).ok()?;
    let g = u8::from_str_radix(&raw[2..4], 16).ok()?;
    let b = u8::from_str_radix(&raw[4..6], 16).ok()?;
    Some(
        Rgba {
            r: f32::from(r) / 255.0,
            g: f32::from(g) / 255.0,
            b: f32::from(b) / 255.0,
            a: 1.0,
        }
        .into(),
    )
}

/// Format an `Hsla` color as lowercase `#rrggbb`, matching `faf-domain`'s
/// `normalize_color`.
pub fn hsla_to_hex(color: Hsla) -> String {
    let rgba = Rgba::from(color);
    let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", ch(rgba.r), ch(rgba.g), ch(rgba.b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::rust_2021::test;

    #[test]
    fn formats_bytes_and_installer_sizes() {
        assert_eq!(format_bytes(0.0), "0 B");
        assert_eq!(format_bytes(-5.0), "0 B");
        assert_eq!(format_bytes(512.0), "512 B");
        assert_eq!(format_bytes(2048.0), "2 KB");
        assert_eq!(format_bytes(1.5 * 1024.0 * 1024.0), "1.5 MB");
        assert_eq!(format_bytes(2.25 * 1024.0 * 1024.0 * 1024.0), "2.25 GB");

        assert_eq!(format_installer_size(0), "");
        assert_eq!(format_installer_size(512), "1 KB");
        assert_eq!(format_installer_size(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn leaves_unreadable_timestamps_empty() {
        assert_eq!(format_clock_seconds("yesterday", true), "");
        assert_eq!(format_clock("", false), "");
        assert!(!format_short_datetime("2026-10-08", true).is_empty());
    }

    #[test]
    fn hex_color_round_trips() {
        let color = parse_hex_color("#87cefa").expect("valid hex");
        assert_eq!(hsla_to_hex(color), "#87cefa");
        assert!(parse_hex_color("not-a-color").is_none());
    }
}
