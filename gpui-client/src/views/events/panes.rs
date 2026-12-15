//! The three ways the calendar is drawn: the month grid (`EventMonth.tsx`),
//! the week columns (`EventWeek.tsx`) and the upcoming agenda
//! (`EventUpcoming.tsx`), with the chip one entry is drawn as in a day
//! (`EventChip.tsx`).

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, IconName, Sizable};

use super::calendar::{civil_from_days, iso_day, month_grid, week_days};
use super::feed::{has_passed, Entry};
use super::present::{
    category_color, category_label, day_number, entry_start, entry_time, full_date, month_short,
    relative_day, weekday_names, weekday_short,
};
use super::*;

/// Chips one month square draws before it starts counting the rest.
const CHIPS_PER_DAY: usize = 2;

/// Reserve both entries before the catalogue arrives. The overflow count
/// shares the day heading, so a busy day never pushes later weeks down.
const SQUARE_HEIGHT: f32 = 116.;

/// The smallest height of a week column.
const WEEK_COLUMN_HEIGHT: f32 = 320.;

/// Width of the agenda's date column.
const AGENDA_DATE_WIDTH: f32 = 112.;

/// Width of the agenda's time column, wide enough for "19:00 - 23:00".
const AGENDA_TIME_WIDTH: f32 = 104.;

/// Width of the agenda's category and host column.
const AGENDA_META_WIDTH: f32 = 180.;

/// Opacity of an entry that is already over.
const PAST_OPACITY: f32 = 0.55;

/// Activate an entry: open it in the detail panel.
fn select(core: &Entity<Core>, id: &str, cx: &App) {
    core.read(cx).dispatch(EventsCommand::Select {
        occurrence_id: Some(id.to_string()),
    });
}

/// The words that say what a chip's colour says, for its tooltip and name.
fn chip_words(entry: &Entry) -> String {
    [
        t(category_label(entry.category)),
        entry_time(entry),
        entry.title.clone(),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" \u{b7} ")
}

/// A small coloured dot saying what kind of entry this is.
fn dot(entry: &Entry, cx: &App) -> Div {
    div()
        .flex_none()
        .size(px(7.))
        .rounded_full()
        .bg(tokens(cx).color(category_color(entry.category)))
}

/// Give a clickable element the role, keyboard and screen-reader activation
/// of a button that opens `id`.
fn activatable(
    element: Stateful<Div>,
    core: &Entity<Core>,
    id: &str,
    selected: bool,
    label: String,
) -> Stateful<Div> {
    let (click, a11y, key) = (core.clone(), core.clone(), core.clone());
    let (click_id, a11y_id, key_id) = (id.to_string(), id.to_string(), id.to_string());
    element
        .role(Role::Button)
        .aria_label(label)
        .aria_toggled(if selected {
            Toggled::True
        } else {
            Toggled::False
        })
        .tab_index(0)
        .cursor_pointer()
        .on_click(move |_, _, cx| select(&click, &click_id, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
            select(&a11y, &a11y_id, cx)
        })
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                select(&key, &key_id, cx);
                cx.stop_propagation();
            }
        })
}

impl EventsView {
    /// One entry inside a day: a dot (or a bell when a reminder is set), the
    /// start time, and the title under them.
    fn chip(&self, place: &str, entry: &Entry, cx: &App) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let selected = self.selected.as_deref() == Some(entry.id.as_str());
        let reminded = self.reminded.contains(&entry.id);
        let time = entry_start(entry);
        let month = place == "month";
        let words = chip_words(entry);
        let tooltip = words.clone();
        let label = if reminded {
            format!("{words} \u{b7} {}", t("events.reminder.set"))
        } else {
            words
        };
        let mark = if reminded {
            div()
                .flex_none()
                .w(px(11.))
                .flex()
                .justify_center()
                .text_color(colors.color(category_color(entry.category)))
                .child(Icon::new(IconName::Bell).with_size(px(11.)))
        } else {
            div()
                .flex_none()
                .w(px(11.))
                .h(px(15.))
                .flex()
                .items_center()
                .justify_center()
                .child(dot(entry, cx))
        };
        let element = div()
            .id(SharedString::from(format!(
                "event-chip-{place}-{}",
                entry.id
            )))
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(1.))
            .px(px(5.))
            .py(px(if month { 2. } else { 4. }))
            .text_size(px(12.))
            .line_height(px(16.))
            .rounded(colors.radius("sm"))
            .border_1()
            .border_color(if selected {
                colors.accent
            } else {
                colors.accent.opacity(0.)
            })
            .bg(if selected {
                colors.color("accent-glow")
            } else {
                colors.surface_raised
            })
            .hover(|style| style.bg(colors.surface_hover))
            .focus_visible(|style| style.border_color(colors.accent))
            .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx));
        activatable(element, &self.core, &entry.id, selected, label)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(4.))
                    .min_w_0()
                    .child(mark)
                    .when(!time.is_empty(), |node| {
                        node.child(
                            div()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(colors.muted)
                                .child(time.clone()),
                        )
                    })
                    // An untimed entry's title beside the mark, on up to two
                    // lines as a timed one's under it.
                    .when(time.is_empty(), |node| {
                        node.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .line_clamp(2)
                                .text_ellipsis()
                                .overflow_hidden()
                                .font_weight(FontWeight::MEDIUM)
                                .child(entry.title.clone()),
                        )
                    }),
            )
            .when(!time.is_empty(), |node| {
                node.child(
                    div()
                        .line_clamp(if month { 1 } else { 2 })
                        .text_ellipsis()
                        .overflow_hidden()
                        .font_weight(FontWeight::MEDIUM)
                        .child(entry.title.clone()),
                )
            })
    }

    /// The month grid: six weeks of squares, each with its day's entries.
    pub(super) fn month(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let squares = month_grid(self.anchor, self.week_start);
        let (_, shown_month, _) = civil_from_days(self.anchor);
        let today = today(self.now);
        let head = div()
            .flex()
            .border_b_1()
            .border_color(colors.border)
            .children(weekday_names(self.week_start).into_iter().map(|name| {
                div()
                    .flex_1()
                    .min_w_0()
                    .px(px(8.))
                    .pt(px(8.))
                    .pb(px(7.))
                    .truncate()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.subtle)
                    .child(name.to_uppercase())
            }));
        let mut rows = Vec::with_capacity(6);
        for (row, week) in squares.chunks(7).enumerate() {
            let mut cells = Vec::with_capacity(7);
            for (column, &day) in week.iter().enumerate() {
                let outside = civil_from_days(day).1 != shown_month;
                cells.push(self.square(day, outside, day == today, column < 6, cx));
            }
            rows.push(
                div()
                    .flex()
                    .h(px(SQUARE_HEIGHT))
                    .flex_none()
                    .when(row < 5, |node| {
                        node.border_b_1().border_color(colors.border)
                    })
                    .children(cells),
            );
        }
        div()
            .min_w_0()
            .overflow_hidden()
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("lg"))
            .child(head)
            .children(rows)
    }

    fn square(
        &self,
        day: i64,
        outside: bool,
        is_today: bool,
        right_border: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = tokens(cx).clone();
        let indices = self.by_day.get(&day).map_or(&[][..], Vec::as_slice);
        let hidden = indices.len().saturating_sub(CHIPS_PER_DAY);
        let mut chips = Vec::with_capacity(CHIPS_PER_DAY);
        for &index in indices.iter().take(CHIPS_PER_DAY) {
            chips.push(self.chip("month", &self.entries[index], cx));
        }
        let open_day = move |this: &mut Self, cx: &mut Context<Self>| {
            this.send(EventsCommand::SetAnchor { day: iso_day(day) }, cx);
            this.set_view(CalendarView::Week, cx);
        };
        let core = self.core.clone();
        let number = div()
            .id(("event-day", day as u64))
            .role(Role::Button)
            .aria_label(t_args("events.openDay", &[("day", &full_date(day))]))
            .tab_index(0)
            .flex_none()
            .self_start()
            .min_w(px(24.))
            .h(px(22.))
            .px(px(5.))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.))
            .rounded(colors.radius("sm"))
            .cursor_pointer()
            .map(|node| {
                if is_today {
                    node.bg(colors.accent)
                        .text_color(colors.accent_contrast)
                        .font_weight(FontWeight::BOLD)
                } else if outside {
                    node.text_color(colors.subtle)
                        .hover(|style| style.bg(colors.surface_hover))
                } else {
                    node.text_color(colors.text)
                        .font_weight(FontWeight::MEDIUM)
                        .hover(|style| style.bg(colors.surface_hover))
                }
            })
            .focus_visible(|style| style.border_1().border_color(colors.accent))
            .on_click(cx.listener(move |this, _, _, cx| open_day(this, cx)))
            .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                let core = core.read(cx);
                core.dispatch(EventsCommand::SetAnchor { day: iso_day(day) });
                core.dispatch(EventsCommand::SetView {
                    view: CalendarView::Week,
                });
            })
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    open_day(this, cx);
                    cx.stop_propagation();
                }
            }))
            .child(day_number(day).to_string());
        let more = (hidden > 0).then(|| {
            let fallback = format!("+{hidden}");
            // A plural entry the current catalogue reader skips; the count
            // alone says it until it can read them.
            let text = match t_args("events.moreOnDay", &[("count", &hidden.to_string())]) {
                text if text == "events.moreOnDay" => fallback,
                text => text,
            };
            div()
                .id(("event-day-more", day as u64))
                .role(Role::Button)
                .aria_label(text.clone())
                .tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
                .tab_index(0)
                .px(px(3.))
                .py(px(1.))
                .text_size(px(11.))
                .text_color(colors.muted)
                .rounded(colors.radius("sm"))
                .cursor_pointer()
                .hover(|style| style.text_color(colors.text).underline())
                .focus_visible(|style| style.border_1().border_color(colors.accent))
                .on_click(cx.listener(move |this, _, _, cx| open_day(this, cx)))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        open_day(this, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(format!("+{hidden}"))
        });
        div()
            .flex_1()
            .flex_basis(px(0.))
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(4.))
            .when(right_border, |node| {
                node.border_r_1().border_color(colors.border)
            })
            .when(outside, |node| node.bg(colors.bg))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .child(number)
                    .children(more),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .min_w_0()
                    .children(chips),
            )
            .into_any_element()
    }

    /// The week view: seven day columns, each a list in time order.
    pub(super) fn week(&self, cx: &App) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let names = weekday_names(self.week_start);
        let today = today(self.now);
        div()
            .flex()
            .min_w_0()
            .overflow_hidden()
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("lg"))
            .children(
                week_days(self.anchor, self.week_start)
                    .into_iter()
                    .enumerate()
                    .map(|(index, day)| {
                        let indices = self.by_day.get(&day).map_or(&[][..], Vec::as_slice);
                        let is_today = day == today;
                        div()
                            .id(("event-week-day", day as u64))
                            .role(Role::Group)
                            .aria_label(full_date(day))
                            .flex_1()
                            .flex_basis(px(0.))
                            .min_w_0()
                            .min_h(px(WEEK_COLUMN_HEIGHT))
                            .flex()
                            .flex_col()
                            .gap(colors.space(2))
                            .py(colors.space(2))
                            .px(px(6.))
                            .when(index < 6, |node| {
                                node.border_r_1().border_color(colors.border)
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(1.))
                                    .px(px(2.))
                                    .pb(colors.space(2))
                                    .border_b_1()
                                    .border_color(colors.border)
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(11.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(colors.subtle)
                                            .child(names[index].to_uppercase()),
                                    )
                                    .child(
                                        div().flex().child(
                                            div()
                                                .px(px(if is_today { 7. } else { 0. }))
                                                .text_size(px(17.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .rounded(colors.radius("sm"))
                                                .when(is_today, |node| {
                                                    node.bg(colors.accent)
                                                        .text_color(colors.accent_contrast)
                                                })
                                                .child(day_number(day).to_string()),
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.))
                                    .when(indices.is_empty(), |node| {
                                        node.child(
                                            div()
                                                .px(px(2.))
                                                .text_size(px(11.))
                                                .text_color(colors.subtle)
                                                .child(crate::i18n::label("events.week.nothing")),
                                        )
                                    })
                                    .children(
                                        indices.iter().map(|&index| {
                                            self.chip("week", &self.entries[index], cx)
                                        }),
                                    ),
                            )
                    }),
            )
    }

    /// The upcoming agenda, one virtual row per day, or what empty means.
    pub(super) fn upcoming(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        if self.agenda.is_empty() {
            if !self.settled() {
                return div().flex_1().into_any_element();
            }
            let filtered = self.query.filtered();
            return div()
                .id("events-upcoming-empty")
                .role(Role::Status)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(colors.space(2))
                .p(colors.space(4))
                .bg(colors.surface)
                .border_1()
                .border_color(colors.border)
                .rounded(colors.radius("lg"))
                .text_center()
                .child(
                    div()
                        .text_color(colors.muted)
                        .child(Icon::new(IconName::Calendar).with_size(px(20.))),
                )
                .when(filtered, |node| {
                    node.aria_label(crate::i18n::label("events.emptyFiltered"))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(crate::i18n::label("events.emptyFiltered")),
                        )
                        .child(clear_button(cx))
                })
                .when(!filtered, |node| {
                    node.aria_label(crate::i18n::label("events.upcoming.emptyTitle"))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(crate::i18n::label("events.upcoming.emptyTitle")),
                        )
                        .child(
                            div()
                                .max_w(px(420.))
                                .text_color(colors.muted)
                                .child(crate::i18n::label("events.upcoming.emptyHint")),
                        )
                })
                .into_any_element();
        }
        // As tall as its days, with the note right under it, as the web
        // panel; it scrolls only when the workspace is shorter, as the month
        // and the week do.
        let cx: &App = cx;
        crate::scrollbars::panel(
            div()
                .id("events-agenda")
                .role(Role::List)
                .flex()
                .flex_col()
                .min_h_0()
                .overflow_y_scroll()
                .bg(colors.surface)
                .border_1()
                .border_color(colors.border)
                .rounded(colors.radius("lg"))
                .children((0..self.agenda.len()).map(|row| self.agenda_day(row, window, cx))),
            None,
        )
        .into_any_element()
    }

    fn agenda_day(&self, row: usize, window: &Window, cx: &App) -> AnyElement {
        let colors = tokens(cx).clone();
        let Some((day, indices)) = self.agenda.get(row) else {
            return div().into_any_element();
        };
        let viewport = f32::from(window.viewport_size().width);
        let rail = crate::shell::rail_width(window, cx);
        let workspace = (viewport - rail - 56.).max(200.);
        let agenda_width = if viewport <= STACK_BELOW {
            workspace
        } else {
            let panel = (workspace * PANEL_SHARE).clamp(PANEL_MIN, PANEL_MAX);
            (workspace - panel - 16.).max(200.)
        };
        let show_meta = agenda_width > 620.;
        let narrow_agenda = agenda_width <= 420.;
        let day = *day;
        let relative = relative_day(day, self.now);
        let is_today = day == today(self.now);
        div()
            .id(("event-agenda-day", day as u64))
            .w_full()
            .flex()
            .when(row > 0, |node| {
                node.border_t_1().border_color(colors.border)
            })
            .child(
                div()
                    .id(("event-agenda-date", day as u64))
                    .role(Role::Heading)
                    .aria_level(2)
                    .aria_label(full_date(day))
                    .flex_none()
                    .flex()
                    .items_start()
                    // Narrow, the date stacks in an 88 px column, as the
                    // web's `@container event-agenda (max-width: 420px)`.
                    .when(narrow_agenda, |date| {
                        date.w(px(88.)).flex_col().gap(px(4.)).p(px(10.))
                    })
                    .when(!narrow_agenda, |date| {
                        date.w(px(AGENDA_DATE_WIDTH))
                            .gap(px(8.))
                            .px(px(12.))
                            .py(px(11.))
                    })
                    .border_r_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .min_w(px(24.))
                            .text_size(px(20.))
                            .line_height(px(20.))
                            .font_weight(if is_today {
                                FontWeight::BOLD
                            } else {
                                FontWeight::SEMIBOLD
                            })
                            .child(day_number(day).to_string()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .text_size(px(11.))
                            .line_height(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.muted)
                            .child(
                                div()
                                    .truncate()
                                    .when(!relative.is_empty(), |node| node.text_color(colors.text))
                                    .child(if relative.is_empty() {
                                        weekday_short(day).to_uppercase()
                                    } else {
                                        relative.to_uppercase()
                                    }),
                            )
                            .child(div().child(month_short(day).to_uppercase())),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .p(px(4.))
                    .children(indices.iter().map(|&index| {
                        self.agenda_row(&self.entries[index], show_meta, narrow_agenda, cx)
                    })),
            )
            .into_any_element()
    }

    fn agenda_row(
        &self,
        entry: &Entry,
        show_meta: bool,
        narrow_agenda: bool,
        cx: &App,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let selected = self.selected.as_deref() == Some(entry.id.as_str());
        let reminded = self.reminded.contains(&entry.id);
        let past = has_passed(entry, self.now);
        // A blank in a time column reads as missing data.
        let time = match entry_time(entry) {
            time if time.is_empty() => t("events.detail.allDay"),
            time => time,
        };
        let meta = [t(category_label(entry.category)), entry.host.clone()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" \u{b7} ");
        let mut label = format!("{time}, {}, {meta}", entry.title);
        if reminded {
            label = format!("{label}, {}", t("events.reminder.set"));
        }
        let element = div()
            .id(SharedString::from(format!("event-agenda-row-{}", entry.id)))
            .w_full()
            .min_h(px(36.))
            .flex()
            .items_center()
            .gap(px(14.))
            .px(px(10.))
            .rounded(colors.radius("md"))
            .border_1()
            .border_color(if selected {
                colors.accent
            } else {
                colors.accent.opacity(0.)
            })
            .when(selected, |node| node.bg(colors.color("accent-glow")))
            .when(past, |node| node.opacity(PAST_OPACITY))
            .hover(|style| style.bg(colors.surface_hover))
            .focus_visible(|style| style.border_color(colors.accent));
        activatable(element, &self.core, &entry.id, selected, label)
            .when(!narrow_agenda, |row| {
                row.child(
                    div()
                        .flex_none()
                        .w(px(AGENDA_TIME_WIDTH))
                        .truncate()
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(time.clone()),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    // Narrow, the time goes above the title, as the web's
                    // `"time bell" "title title"` areas.
                    .when(narrow_agenda, |col| {
                        col.child(
                            div()
                                .text_size(px(12.))
                                .text_color(colors.muted)
                                .truncate()
                                .child(time),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(dot(entry, cx))
                            .child(div().min_w_0().truncate().child(entry.title.clone())),
                    ),
            )
            .when(show_meta, |row| {
                row.child(
                    div()
                        .flex_none()
                        .w(px(AGENDA_META_WIDTH))
                        .truncate()
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(meta),
                )
            })
            .child(
                div()
                    .flex_none()
                    .w(px(16.))
                    .flex()
                    .justify_end()
                    .text_color(if selected { colors.text } else { colors.muted })
                    .when(reminded, |node| {
                        node.child(Icon::new(IconName::Bell).with_size(px(13.)))
                    }),
            )
    }
}
