//! How an entry is worded and dated on screen, a port of
//! `ui/src/features/events/eventPresentation.ts`.
//!
//! Dates follow the client language and times the local zone and the
//! player's clock, through `crate::datetime`, as the web client's `Intl` does.

use faf_domain::state::{EventCategory, EventOrigin, WeekStart};

use super::calendar::{civil_from_days, local_day, week_days, weekday, DAY_SECONDS};
use super::feed::Entry;
use crate::datetime::{self, LocalTime};

/// Every category, in the order the filter offers them, with its label key
/// and its colour token (`--color-event-*`).
pub const CATEGORIES: [(EventCategory, &str, &str); 6] = [
    (
        EventCategory::Tournament,
        "events.category.tournament",
        "event-tournament",
    ),
    (EventCategory::Cgn, "events.category.cgn", "event-cgn"),
    (
        EventCategory::Meetup,
        "events.category.meetup",
        "event-meetup",
    ),
    (EventCategory::Patch, "events.category.patch", "event-patch"),
    (
        EventCategory::LadderPool,
        "events.category.ladderPool",
        "event-ladderPool",
    ),
    (EventCategory::Other, "events.category.other", "event-other"),
];

fn category_row(category: EventCategory) -> (EventCategory, &'static str, &'static str) {
    CATEGORIES
        .into_iter()
        .find(|(candidate, _, _)| *candidate == category)
        .unwrap_or(CATEGORIES[5])
}

/// The label key for one category.
pub fn category_label(category: EventCategory) -> &'static str {
    category_row(category).1
}

/// The colour token for one category.
pub fn category_color(category: EventCategory) -> &'static str {
    category_row(category).2
}

/// The label key for one origin.
pub fn origin_label(origin: EventOrigin) -> &'static str {
    match origin {
        EventOrigin::Official => "events.origin.official",
        EventOrigin::Community => "events.origin.community",
    }
}

/// The lead times a reminder can be set to, in minutes, with their labels.
pub const LEAD_TIMES: [(u32, &str); 4] = [
    (7 * 24 * 60, "events.lead.week"),
    (24 * 60, "events.lead.day"),
    (2 * 60, "events.lead.hours"),
    (15, "events.lead.minutes"),
];

/// The lead time a new reminder starts with: a day.
pub const DEFAULT_LEAD: u32 = LEAD_TIMES[1].0;

/// The label key for one lead time.
pub fn lead_label(minutes: u32) -> &'static str {
    LEAD_TIMES
        .iter()
        .find(|(candidate, _)| *candidate == minutes)
        .map_or("events.lead.minutes", |(_, key)| key)
}

fn local_date(days: i64) -> LocalTime {
    LocalTime::at(days * DAY_SECONDS, 0)
}

/// "March 2026", for the month view's heading, in the client language.
pub fn month_title(anchor: i64) -> String {
    let (year, month, _) = civil_from_days(anchor);
    datetime::month_title(year, month)
}

/// "Nov 30 - Dec 6, 2026", or "9 - Mar 15, 2026" within a month, in the
/// client language, as the web's `weekTitle`.
pub fn week_title(anchor: i64, week_start: WeekStart) -> String {
    let days = week_days(anchor, week_start);
    datetime::day_span(&local_date(days[0]), &local_date(days[6]))
}

/// The seven short weekday names, starting on the configured day.
pub fn weekday_names(week_start: WeekStart) -> [&'static str; 7] {
    let offset = match week_start {
        WeekStart::Sunday => 0,
        WeekStart::Monday => 1,
    };
    std::array::from_fn(|index| datetime::weekday_short((index as u32 + offset) % 7))
}

/// "Tue", for the agenda's date column.
pub fn weekday_short(days: i64) -> &'static str {
    datetime::weekday_short(weekday(days))
}

/// "Oct", for the agenda's date column.
pub fn month_short(days: i64) -> &'static str {
    datetime::month_short(civil_from_days(days).1)
}

/// The day of the month.
pub fn day_number(days: i64) -> u32 {
    civil_from_days(days).2
}

/// "Wednesday, September 30, 2026", for the detail panel and accessible names.
pub fn full_date(days: i64) -> String {
    datetime::full_date(&local_date(days))
}

/// "Today" or "Tomorrow" in the player's language, or an empty string for any
/// other day, as the web's `relativeDay`.
pub fn relative_day(days: i64, now: i64) -> String {
    datetime::relative_day_word(days - local_day(now)).unwrap_or_default()
}

/// The local time of day of a Unix second, on the player's clock.
pub fn clock(seconds: i64) -> String {
    datetime::time(seconds)
}

/// The start time alone, or an empty string for an all-day entry.
pub fn entry_start(entry: &Entry) -> String {
    if entry.all_day {
        String::new()
    } else {
        clock(entry.starts_at)
    }
}

/// "19:00 - 23:00" when the end is stated, the start alone otherwise, and an
/// empty string for an all-day entry.
pub fn entry_time(entry: &Entry) -> String {
    if entry.all_day {
        return String::new();
    }
    let start = clock(entry.starts_at);
    if entry.ends_at <= entry.starts_at {
        start
    } else {
        format!("{start} - {}", clock(entry.ends_at))
    }
}

#[cfg(test)]
mod tests {
    use super::super::calendar::parse_iso_day;
    use super::*;
    use std::prelude::rust_2021::test;

    fn day(value: &str) -> i64 {
        parse_iso_day(value).unwrap()
    }

    #[test]
    fn titles_the_month_and_the_week() {
        let _lock = crate::i18n::lock_language();
        crate::i18n::set_language("en");
        assert_eq!(month_title(day("2026-03-14")), "March 2026");
        assert_eq!(
            week_title(day("2026-03-11"), WeekStart::Monday),
            "9 - Mar 15, 2026"
        );
        assert_eq!(
            week_title(day("2026-03-02"), WeekStart::Monday),
            "2 - Mar 8, 2026"
        );
        assert_eq!(
            week_title(day("2026-03-01"), WeekStart::Monday),
            "Feb 23 - Mar 1, 2026"
        );
    }

    #[test]
    fn names_the_weekdays_from_the_configured_first_day() {
        let _lock = crate::i18n::lock_language();
        crate::i18n::set_language("en");
        assert_eq!(weekday_names(WeekStart::Monday)[0], "Mon");
        assert_eq!(weekday_names(WeekStart::Monday)[6], "Sun");
        assert_eq!(weekday_names(WeekStart::Sunday)[0], "Sun");
        assert_eq!(
            full_date(day("2026-09-30")),
            "Wednesday, September 30, 2026"
        );
        crate::i18n::set_language("de");
        assert_eq!(weekday_names(WeekStart::Monday)[0], "Mo.");
        assert_eq!(month_title(day("2026-03-14")), "März 2026");
        crate::i18n::set_language("en");
    }

    #[test]
    fn writes_the_time_of_day() {
        let _lock = crate::i18n::lock_language();
        crate::i18n::set_language("en");
        let at = day("2026-03-14") * DAY_SECONDS + 19 * 3_600 + 5 * 60;
        assert_eq!(clock(at), "19:05");
        assert_eq!(clock(-60), "23:59");
    }

    #[test]
    fn every_category_has_a_label_and_a_colour() {
        for (category, label, color) in CATEGORIES {
            assert_eq!(category_label(category), label);
            assert_eq!(category_color(category), color);
        }
        assert_eq!(lead_label(15), "events.lead.minutes");
        assert_eq!(lead_label(DEFAULT_LEAD), "events.lead.day");
    }
}
