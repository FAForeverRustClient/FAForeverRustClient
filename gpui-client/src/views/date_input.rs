//! A date field in the regional format with a calendar one click away, as
//! `ui/src/design-system/DateInput.tsx`.
//!
//! The field is typed in the order the system's region writes dates (or the
//! client language's, where the system names none), shows that pattern while
//! empty, and is read back as ISO with `datetime::date_field_value`. The
//! calendar button inside its right edge opens a month to pick the day from;
//! picking writes the day into the field as typing would, so the views that
//! listen for changes hear it.

use gpui_kit::base::{Calendar, CalendarEvent, CalendarItemKind, CalendarState, Date};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::popover::{Popover, PopoverState};
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;
use jiff::civil::{self, Weekday};

use crate::datetime;
use crate::i18n::t;
use crate::theme::{icon, tokens};
use faf_domain::state::WeekStart;

/// A new field for a date given as ISO `yyyy-mm-dd` (or empty), showing it
/// in the regional order with the pattern as its placeholder.
pub fn date_state(iso: &str, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    let text = datetime::date_field_text(iso);
    cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(datetime::date_field_placeholder())
            .default_value(text)
    })
}

/// Put an ISO day (or empty) into a field made by [`date_state`], in the
/// regional order and without telling its listeners.
pub fn set_date(state: &Entity<InputState>, iso: &str, window: &mut Window, cx: &mut App) {
    let text = datetime::date_field_text(iso);
    state.update(cx, |input, cx| input.set_value(text, window, cx));
}

/// The ISO day a field made by [`date_state`] holds, or empty while it holds
/// none or only part of one.
pub fn date_value(state: &Entity<InputState>, cx: &App) -> String {
    datetime::date_field_value(&state.read(cx).value())
}

/// `input` (built on `state`) with the calendar button inside its right
/// edge, as the web's `.date-input-button`.
pub fn date_input(
    id: impl Into<SharedString>,
    state: &Entity<InputState>,
    input: Input,
    disabled: bool,
    cx: &App,
) -> Input {
    input.suffix(calendar_button(id.into(), state, disabled, false, cx))
}

/// Two optional date bounds, with the same regional format and calendar as a
/// single date field, inside one border.
pub fn search_range(
    from: (&'static str, &Entity<InputState>),
    to: (&'static str, &Entity<InputState>),
    stacked: bool,
    window: &Window,
    cx: &App,
) -> Div {
    let colors = tokens(cx);
    let bound = |(id, state): (&'static str, &Entity<InputState>), key| {
        let focused = state.read(cx).focus_handle(cx).is_focused(window);
        let label = t(key);
        let input = Input::new(state)
            .small()
            .appearance(false)
            .h(px(30.))
            .min_h(px(30.))
            .text_size(px(13.))
            .aria_label(label.clone())
            .prefix(
                div()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(label),
            )
            .border_1()
            .border_color(if focused { colors.accent } else { colors.bg })
            .rounded(colors.radius("sm"));
        div()
            .flex_1()
            .min_w_0()
            .child(date_input(id, state, input, false, cx))
    };
    div()
        .flex()
        .when(stacked, |row| row.flex_col())
        .when(!stacked, |row| row.items_center())
        .bg(colors.bg)
        .border_1()
        .border_color(colors.border)
        .rounded(colors.radius("md"))
        .p(px(1.))
        .child(bound(from, "designSystem.dateRange.from"))
        .child(
            div()
                .flex_none()
                .when(stacked, |line| line.w_full().h(px(1.)))
                .when(!stacked, |line| line.w(px(1.)).h(px(22.)))
                .bg(colors.border),
        )
        .child(bound(to, "designSystem.dateRange.to"))
}

/// A calendar for a local date and time field. Picking a day keeps the
/// entered wall-clock time, so changing the date never resets the deadline.
pub fn date_time_input(
    id: impl Into<SharedString>,
    state: &Entity<InputState>,
    input: Input,
    disabled: bool,
    cx: &App,
) -> Input {
    input.suffix(calendar_button(id.into(), state, disabled, true, cx))
}

/// Display an ISO local timestamp in the same regional order as the date-only field.
pub fn date_time_text(iso: &str) -> String {
    iso.split_once(' ').map_or_else(
        || iso.to_owned(),
        |(day, time)| format!("{} {time}", datetime::date_field_text(day)),
    )
}

/// Keep unfinished input visible to the form validator. A blank entry stays blank.
pub fn date_time_value(text: &str) -> String {
    let (day, time) = split_date_time(text);
    let date = datetime::date_field_value(day);
    match time {
        Some(time) if !date.is_empty() => format!("{date} {time}"),
        _ => text.to_owned(),
    }
}

fn split_date_time(text: &str) -> (&str, Option<&str>) {
    let text = text.trim();
    if let Some((date, time)) = text.rsplit_once(char::is_whitespace) {
        if time.contains(':') {
            return (date.trim_end(), Some(time));
        }
    }
    if text.contains(':') && !text.contains(char::is_whitespace) {
        return ("", Some(text));
    }
    (text, None)
}

fn calendar_button(
    id: SharedString,
    state: &Entity<InputState>,
    disabled: bool,
    with_time: bool,
    cx: &App,
) -> AnyElement {
    let colors = tokens(cx);
    let label = t("common.pickDate");
    let button = crate::controls::button(SharedString::from(format!("{id}-pick")))
        .ghost()
        .xsmall()
        .w(px(24.))
        .h(px(24.))
        .p_0()
        .rounded(colors.radius("sm"))
        .icon(icon("calendar").size(px(14.)).text_color(colors.muted))
        .accessibility_label(label.clone())
        .tooltip(label)
        .disabled(disabled);
    if disabled {
        return button.into_any_element();
    }
    let state = state.clone();
    // A click listener that does nothing, as `menu::AccessibleMenu` gives the
    // dropdown triggers: with one, UI Automation offers Invoke, and a screen
    // reader's Invoke is replayed as the press the popover opens on.
    let button = button.on_click(|_, _, _| {});
    Popover::new(SharedString::from(format!("{id}-calendar")))
        .anchor(Anchor::TopRight)
        .trigger(button)
        .content(move |_, window, cx| {
            let popover = cx.entity().downgrade();
            let field = state.clone();
            let host = window.use_keyed_state(
                SharedString::from(format!("{id}-calendar-host")),
                cx,
                move |window, cx| CalendarHost::new(field, with_time, window, cx),
            );
            // Open on the field's day, as the web calendar opens on its value.
            let value = state.read(cx).value();
            let day = if with_time {
                split_date_time(&value).0
            } else {
                &value
            };
            let shown = Date::Single(datetime::parse_date_field(day).and_then(
                |(year, month, day)| {
                    civil::Date::new(
                        i16::try_from(year).ok()?,
                        i8::try_from(month).ok()?,
                        i8::try_from(day).ok()?,
                    )
                    .ok()
                },
            ));
            let calendar = host.update(cx, |host, _| {
                host.popover = Some(popover);
                host.calendar.clone()
            });
            if calendar.read(cx).date() != shown {
                calendar.update(cx, |calendar, cx| calendar.set_date(shown, window, cx));
            }
            month_view(&id, &calendar, cx)
        })
        .into_any_element()
}

/// Holds the calendar behind one field while its popover lives, and writes
/// the picked day into the field.
struct CalendarHost {
    calendar: Entity<CalendarState>,
    popover: Option<WeakEntity<PopoverState>>,
    _picked: Subscription,
}

impl CalendarHost {
    fn new(
        field: Entity<InputState>,
        with_time: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let calendar = cx.new(|cx| CalendarState::new(window, cx));
        let picked = cx.subscribe_in(
            &calendar,
            window,
            move |host: &mut Self, _, event: &CalendarEvent, window, cx| {
                let CalendarEvent::Selected(Date::Single(Some(day))) = event else {
                    return;
                };
                let iso = format!("{:04}-{:02}-{:02}", day.year(), day.month(), day.day());
                let text = if with_time {
                    let value = field.read(cx).value();
                    let time = split_date_time(&value).1.unwrap_or("00:00");
                    format!("{} {time}", datetime::date_field_text(&iso))
                } else {
                    datetime::date_field_text(&iso)
                };
                field.update(cx, |input, cx| input.replace_all(text, window, cx));
                if let Some(popover) = host.popover.as_ref().and_then(WeakEntity::upgrade) {
                    popover.update(cx, |popover, cx| popover.dismiss(window, cx));
                }
            },
        );
        Self {
            calendar,
            popover: None,
            _picked: picked,
        }
    }
}

/// The first day of the week the client shows (Settings, Events), kept by the
/// shell so a calendar opened from any field starts its weeks where the
/// Events grid does. The web's picker follows the system, which the setting
/// defaults to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FirstWeekday(pub WeekStart);

impl Global for FirstWeekday {}

/// The month to pick from, in the client language and the client's tokens.
fn month_view(id: &str, calendar: &Entity<CalendarState>, cx: &App) -> AnyElement {
    let colors = tokens(cx).clone();
    // Not the language: an English client on a German system writes its
    // dates day first and starts its weeks on Monday.
    let first_day = match cx.try_global::<FirstWeekday>().map(|first| first.0) {
        Some(WeekStart::Sunday) => Weekday::Sunday,
        _ => Weekday::Monday,
    };
    Calendar::new(SharedString::from(format!("{id}-month")), calendar)
        .first_day_of_week(first_day)
        .label(|kind, value| match kind {
            CalendarItemKind::Previous => "‹".into(),
            CalendarItemKind::Next => "›".into(),
            CalendarItemKind::MonthToggle | CalendarItemKind::Month => {
                datetime::month_name(value.clamp(1, 12) as u32).into()
            }
            CalendarItemKind::Weekday => datetime::weekday_short(value.rem_euclid(7) as u32).into(),
            _ => value.to_string().into(),
        })
        .item({
            let colors = colors.clone();
            move |item, state, _, _| {
                let kind = state.kind();
                let item = match kind {
                    CalendarItemKind::Previous => {
                        item.clear_children().child(icon("arrowLeft").size(px(14.)))
                    }
                    CalendarItemKind::Next => item
                        .clear_children()
                        .child(icon("arrowRight").size(px(14.))),
                    _ => item,
                };
                let wide = matches!(
                    kind,
                    CalendarItemKind::Month
                        | CalendarItemKind::MonthToggle
                        | CalendarItemKind::Year
                        | CalendarItemKind::YearToggle
                );
                item.h(px(30.))
                    .when(!wide, |item| item.w(px(30.)))
                    .when(
                        matches!(kind, CalendarItemKind::Month | CalendarItemKind::Year),
                        |item| item.w_full().my(px(2.)),
                    )
                    .when(
                        matches!(
                            kind,
                            CalendarItemKind::MonthToggle | CalendarItemKind::YearToggle
                        ),
                        |item| item.px(px(8.)).font_weight(FontWeight::MEDIUM),
                    )
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(colors.radius("sm"))
                    .text_size(px(12.))
                    .text_color(colors.text)
                    .when(kind == CalendarItemKind::Weekday, |item| {
                        item.text_size(px(11.)).text_color(colors.muted)
                    })
                    .when(state.is_muted(), |item| {
                        item.text_color(colors.subtle)
                            .when(state.is_disabled(), |item| item.opacity(0.5))
                    })
                    .when(
                        !state.is_active()
                            && !state.is_disabled()
                            && kind != CalendarItemKind::Weekday,
                        |item| item.hover(|style| style.bg(colors.surface_hover)),
                    )
                    .when(state.is_today() && !state.is_active(), |item| {
                        item.border_1().border_color(colors.border_strong)
                    })
                    .when(state.is_active(), |item| {
                        item.bg(colors.accent).text_color(colors.accent_contrast)
                    })
                    .into_any_element()
            }
        })
        .p(colors.space(2))
        .gap(px(2.))
        .w(px(248.))
        .into_any_element()
}
