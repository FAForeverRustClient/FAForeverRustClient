//! The calendar feed, a port of `ui/src/features/events/calendarFeed.ts`:
//! the catalogue, tournaments and released patches merged into one list of
//! occurrences. As in the web client it lives in the view, because the view
//! is its only consumer; recurrence expansion has no Rust original to call.

use std::collections::HashSet;

use faf_domain::state::{
    CalendarEvent, EventCategory, EventLink, EventOrigin, EventsQuery, Recurrence,
};

use super::calendar::{
    add_months_seconds, day_of_seconds, month_index, parse_iso_day, DAY_SECONDS,
};

/// Where an occurrence came from, and what the client can do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Catalogue,
    Tourney(String),
    Patch(String),
}

/// One thing on the calendar, at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The occurrence key reminders are stored against: `catalogue:<id>@<start>`,
    /// `tourney:<id>`, `patch:<id>`.
    pub id: String,
    pub title: String,
    pub summary: String,
    pub category: EventCategory,
    pub origin: EventOrigin,
    pub host: String,
    /// Unix seconds, UTC.
    pub starts_at: i64,
    /// Unix seconds, or 0 when nothing said.
    pub ends_at: i64,
    pub all_day: bool,
    pub links: Vec<EventLink>,
    pub source: Source,
}

/// What the feed needs of a tournament, copied out of `TourneyState`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TourneyRow {
    pub id: String,
    pub name: String,
    pub published: bool,
    pub abandoned: bool,
    pub event_date: Option<u32>,
    pub official: bool,
    pub series_name: String,
}

/// What the feed needs of a changelog release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseRow {
    pub id: String,
    pub kind: String,
    /// ISO `YYYY-MM-DD`, or empty for the rolling branches.
    pub date: String,
}

/// How many occurrences one recurring entry may contribute to one window: a
/// guard against a broken rule, not a policy.
const MAX_OCCURRENCES: i64 = 80;

/// Seconds in a week, for the weekly rule.
const WEEK_SECONDS: i64 = 7 * DAY_SECONDS;

/// How long an entry with no stated end counts as running.
const DEFAULT_LENGTH: i64 = 3_600;

/// Every start of one catalogue entry inside `[from, to)`.
///
/// Expanded in UTC, by exact weeks and by whole calendar months, each from the
/// original start so the monthly clamp is not sticky. The window is jumped to
/// rather than walked to.
pub fn occurrences(event: &CalendarEvent, from: i64, to: i64) -> Vec<i64> {
    let starts_at = i64::from(event.starts_at);
    let Some(rule) = event.recurrence else {
        return if starts_at >= from && starts_at < to {
            vec![starts_at]
        } else {
            Vec::new()
        };
    };
    let limit = if event.recurs_until > 0 {
        to.min(i64::from(event.recurs_until) + 1)
    } else {
        to
    };
    let first = first_index_at_or_after(starts_at, rule, from);
    let mut found = Vec::new();
    for index in first..first + MAX_OCCURRENCES {
        let at = occurrence_at(starts_at, rule, index);
        if at >= limit {
            break;
        }
        if at >= from {
            found.push(at);
        }
    }
    found
}

fn weekly_step(interval: u8) -> i64 {
    i64::from(interval.max(1)) * WEEK_SECONDS
}

fn occurrence_at(starts_at: i64, rule: Recurrence, index: i64) -> i64 {
    match rule {
        Recurrence::Weekly { interval } => starts_at + index * weekly_step(interval),
        Recurrence::Monthly => add_months_seconds(starts_at, index),
    }
}

/// A lower bound on the first index in the window, never past the answer.
fn first_index_at_or_after(starts_at: i64, rule: Recurrence, from: i64) -> i64 {
    if from <= starts_at {
        return 0;
    }
    match rule {
        Recurrence::Weekly { interval } => (from - starts_at) / weekly_step(interval),
        Recurrence::Monthly => {
            (month_index(day_of_seconds(from)) - month_index(day_of_seconds(starts_at))).max(0)
        }
    }
}

fn catalogue_entries(catalogue: &[CalendarEvent], from: i64, to: i64, out: &mut Vec<Entry>) {
    for event in catalogue {
        let length = i64::from(event.ends_at) - i64::from(event.starts_at);
        for starts_at in occurrences(event, from, to) {
            out.push(Entry {
                id: format!("catalogue:{}@{starts_at}", event.id),
                title: event.title.clone(),
                summary: event.summary.clone(),
                category: event.category,
                origin: event.origin,
                host: event.host.clone(),
                starts_at,
                // A repeat keeps the length of the first occurrence.
                ends_at: if length > 0 { starts_at + length } else { 0 },
                all_day: event.all_day,
                links: event.links.clone(),
                source: Source::Catalogue,
            });
        }
    }
}

/// Published, not abandoned tournaments, on their event date only.
fn tourney_entries(tourneys: &[TourneyRow], from: i64, to: i64, out: &mut Vec<Entry>) {
    for tourney in tourneys {
        if !tourney.published || tourney.abandoned {
            continue;
        }
        let starts_at = i64::from(tourney.event_date.unwrap_or(0));
        if starts_at < from || starts_at >= to {
            continue;
        }
        out.push(Entry {
            id: format!("tourney:{}", tourney.id),
            title: tourney.name.clone(),
            summary: String::new(),
            category: EventCategory::Tournament,
            origin: if tourney.official {
                EventOrigin::Official
            } else {
                EventOrigin::Community
            },
            host: tourney.series_name.clone(),
            starts_at,
            ends_at: 0,
            all_day: false,
            links: Vec::new(),
            source: Source::Tourney(tourney.id.clone()),
        });
    }
}

/// Dated releases, all-day, because a release is a date and not a moment.
fn patch_entries(releases: &[ReleaseRow], from: i64, to: i64, out: &mut Vec<Entry>) {
    for release in releases {
        let Some(day) = parse_iso_day(&release.date) else {
            continue;
        };
        let starts_at = day * DAY_SECONDS;
        if starts_at < from || starts_at >= to {
            continue;
        }
        out.push(Entry {
            id: format!("patch:{}", release.id),
            title: format!("{} {}", release.kind, release.id),
            summary: String::new(),
            category: EventCategory::Patch,
            origin: EventOrigin::Official,
            host: "FAForever".into(),
            starts_at,
            ends_at: 0,
            all_day: true,
            links: Vec::new(),
            source: Source::Patch(release.id.clone()),
        });
    }
}

/// Everything on the calendar inside one window, earliest first, ties broken
/// by title so the order does not depend on which source answered first.
pub fn build_feed(
    catalogue: &[CalendarEvent],
    tourneys: &[TourneyRow],
    releases: &[ReleaseRow],
    from: i64,
    to: i64,
) -> Vec<Entry> {
    let mut entries = Vec::new();
    catalogue_entries(catalogue, from, to, &mut entries);
    tourney_entries(tourneys, from, to, &mut entries);
    patch_entries(releases, from, to, &mut entries);
    entries.sort_by(|left, right| {
        left.starts_at.cmp(&right.starts_at).then_with(|| {
            left.title
                .to_lowercase()
                .cmp(&right.title.to_lowercase())
                .then_with(|| left.title.cmp(&right.title))
        })
    });
    entries
}

/// Whether an entry passes the tab's filters. `reminded` holds the occurrence
/// keys a reminder is set on.
pub fn matches(entry: &Entry, query: &EventsQuery, reminded: &HashSet<String>) -> bool {
    if query
        .category
        .is_some_and(|category| entry.category != category)
    {
        return false;
    }
    if query.origin.is_some_and(|origin| entry.origin != origin) {
        return false;
    }
    if query.only_reminders && !reminded.contains(&entry.id) {
        return false;
    }
    let text = query.text.trim().to_lowercase();
    text.is_empty()
        || entry.title.to_lowercase().contains(&text)
        || entry.host.to_lowercase().contains(&text)
        || entry.summary.to_lowercase().contains(&text)
}

/// The day an entry is drawn on: its calendar day when it is all-day, the
/// local day of its start otherwise.
pub fn day_of(entry: &Entry) -> i64 {
    if entry.all_day {
        day_of_seconds(entry.starts_at)
    } else {
        super::calendar::local_day(entry.starts_at)
    }
}

/// Whether an occurrence is over: at its stated end, an hour after its start
/// when it states none, and at the local end of its day when it is all-day.
pub fn has_passed(entry: &Entry, now: i64) -> bool {
    if entry.all_day {
        return now + crate::datetime::local_offset(now) >= (day_of(entry) + 1) * DAY_SECONDS;
    }
    let ends = if entry.ends_at > entry.starts_at {
        entry.ends_at
    } else {
        entry.starts_at + DEFAULT_LENGTH
    };
    now >= ends
}

#[cfg(test)]
mod tests {
    use super::super::calendar::{days_from_civil, iso_day};
    use super::*;
    use std::prelude::rust_2021::test;

    const HOUR: i64 = 3_600;
    const DAY: i64 = 24 * HOUR;
    const WEEK: i64 = 7 * DAY;

    /// The 14th of March 2026, 19:00 UTC.
    fn start() -> i64 {
        days_from_civil(2026, 3, 14) * DAY + 19 * HOUR
    }

    fn event() -> CalendarEvent {
        CalendarEvent {
            id: "cgn".into(),
            title: "Community Game Night".into(),
            summary: "Setons, all welcome.".into(),
            category: EventCategory::Cgn,
            origin: EventOrigin::Community,
            host: "Setons Clutch".into(),
            starts_at: start() as u32,
            ..CalendarEvent::default()
        }
    }

    fn weekly(interval: u8) -> CalendarEvent {
        CalendarEvent {
            recurrence: Some(Recurrence::Weekly { interval }),
            ..event()
        }
    }

    fn release(id: &str, date: &str) -> ReleaseRow {
        ReleaseRow {
            id: id.into(),
            kind: "Game Patch".into(),
            date: date.into(),
        }
    }

    fn tourney(id: &str, official: bool) -> TourneyRow {
        TourneyRow {
            id: id.into(),
            name: format!("Cup {id}"),
            published: true,
            abandoned: false,
            event_date: Some((start() + DAY) as u32),
            official,
            series_name: String::new(),
        }
    }

    fn days(found: &[i64]) -> Vec<String> {
        found
            .iter()
            .map(|at| iso_day(day_of_seconds(*at)))
            .collect()
    }

    #[test]
    fn gives_a_one_off_entry_exactly_one_occurrence_inside_the_window() {
        let s = start();
        assert_eq!(occurrences(&event(), s - DAY, s + DAY), [s]);
        assert!(occurrences(&event(), s + DAY, s + WEEK).is_empty());
        // Half open: an event exactly on `to` belongs to the next window.
        assert!(occurrences(&event(), s - DAY, s).is_empty());
    }

    #[test]
    fn repeats_weekly_and_skips_the_ones_before_the_window() {
        let s = start();
        assert_eq!(
            occurrences(&weekly(1), s, s + 3 * WEEK),
            [s, s + WEEK, s + 2 * WEEK]
        );
        assert_eq!(
            occurrences(&weekly(1), s + WEEK, s + 3 * WEEK),
            [s + WEEK, s + 2 * WEEK]
        );
    }

    #[test]
    fn honours_a_fortnightly_interval() {
        let s = start();
        assert_eq!(
            occurrences(&weekly(2), s, s + 5 * WEEK),
            [s, s + 2 * WEEK, s + 4 * WEEK]
        );
    }

    #[test]
    fn stops_repeating_at_the_stated_end() {
        let s = start();
        let until = CalendarEvent {
            recurs_until: (s + WEEK) as u32,
            ..weekly(1)
        };
        assert_eq!(occurrences(&until, s, s + 5 * WEEK), [s, s + WEEK]);
    }

    #[test]
    fn repeats_monthly_on_the_same_date_not_every_thirty_days() {
        let jan31 = days_from_civil(2026, 1, 31) * DAY + 19 * HOUR;
        let monthly = CalendarEvent {
            starts_at: jan31 as u32,
            recurrence: Some(Recurrence::Monthly),
            ..event()
        };
        let found = occurrences(&monthly, jan31, days_from_civil(2026, 6, 1) * DAY);
        assert_eq!(
            days(&found),
            [
                "2026-01-31",
                "2026-02-28",
                "2026-03-31",
                "2026-04-30",
                "2026-05-31"
            ]
        );
    }

    #[test]
    fn cannot_be_made_to_expand_without_bound_by_a_broken_rule() {
        let s = start();
        let forever = days_from_civil(2199, 1, 1) * DAY;
        assert_eq!(occurrences(&weekly(1), s, forever).len(), 80);
    }

    #[test]
    fn jumps_to_the_window_rather_than_walking_to_it() {
        let s = start();
        let from = s + 200 * WEEK;
        assert_eq!(
            occurrences(&weekly(1), from, from + 2 * WEEK),
            [from, from + WEEK]
        );
    }

    #[test]
    fn jumps_to_the_window_for_a_monthly_rule_too() {
        let monthly = CalendarEvent {
            recurrence: Some(Recurrence::Monthly),
            ..event()
        };
        let from = days_from_civil(2034, 3, 1) * DAY;
        let to = days_from_civil(2034, 5, 1) * DAY;
        assert_eq!(
            days(&occurrences(&monthly, from, to)),
            ["2034-03-14", "2034-04-14"]
        );
    }

    #[test]
    fn treats_a_zero_interval_as_weekly_rather_than_looping_on_the_spot() {
        let s = start();
        assert_eq!(occurrences(&weekly(0), s, s + 2 * WEEK), [s, s + WEEK]);
    }

    #[test]
    fn merges_the_three_sources_earliest_first() {
        let s = start();
        let feed = build_feed(
            &[event()],
            &[tourney("t1", true)],
            &[release("3837", "2026-03-14")],
            s - WEEK,
            s + WEEK,
        );
        let ids: Vec<_> = feed.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "patch:3837".to_string(),
                format!("catalogue:cgn@{s}"),
                "tourney:t1".to_string()
            ]
        );
        assert_eq!(feed[2].origin, EventOrigin::Official);
    }

    #[test]
    fn leaves_out_hidden_called_off_and_undated_entries() {
        let s = start();
        let hidden = TourneyRow {
            published: false,
            ..tourney("hidden", false)
        };
        let off = TourneyRow {
            abandoned: true,
            ..tourney("off", false)
        };
        let undated = TourneyRow {
            event_date: None,
            ..tourney("undated", false)
        };
        let feed = build_feed(
            &[],
            &[hidden, off, undated, tourney("on", false)],
            &[release("fafbeta", "")],
            s - WEEK,
            s + WEEK,
        );
        let ids: Vec<_> = feed.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(ids, ["tourney:on"]);
    }

    #[test]
    fn gives_a_repeat_its_own_occurrence_key_and_keeps_its_length() {
        let s = start();
        let long = CalendarEvent {
            ends_at: (s + 3 * HOUR) as u32,
            ..weekly(1)
        };
        let feed = build_feed(&[long], &[], &[], s, s + 2 * WEEK);
        assert_eq!(feed[1].id, format!("catalogue:cgn@{}", s + WEEK));
        assert_eq!(feed[1].ends_at, s + WEEK + 3 * HOUR);
    }

    #[test]
    fn filters_by_category_origin_text_and_reminders() {
        let s = start();
        let feed = build_feed(
            &[event()],
            &[tourney("t1", true)],
            &[release("3837", "2026-03-14")],
            s - WEEK,
            s + WEEK,
        );
        let none = HashSet::new();
        let ids = |query: EventsQuery, reminded: &HashSet<String>| -> Vec<String> {
            feed.iter()
                .filter(|entry| matches(entry, &query, reminded))
                .map(|entry| entry.id.clone())
                .collect()
        };
        assert_eq!(ids(EventsQuery::default(), &none).len(), 3);
        assert_eq!(
            ids(
                EventsQuery {
                    category: Some(EventCategory::Cgn),
                    ..EventsQuery::default()
                },
                &none
            ),
            [format!("catalogue:cgn@{s}")]
        );
        assert_eq!(
            ids(
                EventsQuery {
                    origin: Some(EventOrigin::Official),
                    ..EventsQuery::default()
                },
                &none
            ),
            ["patch:3837", "tourney:t1"]
        );
        assert_eq!(
            ids(
                EventsQuery {
                    text: "SETONS".into(),
                    ..EventsQuery::default()
                },
                &none
            )
            .len(),
            1
        );
        let mine = HashSet::from(["tourney:t1".to_string()]);
        let only = EventsQuery {
            only_reminders: true,
            ..EventsQuery::default()
        };
        assert_eq!(ids(only.clone(), &mine), ["tourney:t1"]);
        assert!(ids(only, &none).is_empty());
    }

    #[test]
    fn treats_an_entry_with_no_stated_end_as_an_hour_long() {
        let s = start();
        let feed = build_feed(&[event()], &[], &[], s, s + DAY);
        assert!(!has_passed(&feed[0], s + 30 * 60));
        assert!(has_passed(&feed[0], s + HOUR));
    }

    #[test]
    fn respects_a_stated_end() {
        let s = start();
        let long = CalendarEvent {
            ends_at: (s + 4 * HOUR) as u32,
            ..event()
        };
        let feed = build_feed(&[long], &[], &[], s, s + DAY);
        assert!(!has_passed(&feed[0], s + 3 * HOUR));
        assert!(has_passed(&feed[0], s + 4 * HOUR));
    }

    #[test]
    fn keeps_an_all_day_entry_until_the_end_of_its_utc_day() {
        let midnight = days_from_civil(2026, 3, 14) * DAY;
        let feed = build_feed(
            &[],
            &[],
            &[release("3837", "2026-03-14")],
            midnight,
            midnight + DAY,
        );
        assert!(!has_passed(&feed[0], midnight + 23 * HOUR));
        assert!(has_passed(&feed[0], midnight + DAY));
    }
}
