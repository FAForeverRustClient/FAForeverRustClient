//! Composing an event submission, a port of
//! `ui/src/features/events/eventSubmission.ts`: from the form to a catalogue
//! entry in a fenced `json` block, inside a prefilled GitHub issue the player
//! sends from their own browser. The client never posts it.
//!
//! Like the web client, the typed date and time are read in the reader's own
//! zone and converted to UTC.

use faf_domain::state::{EventCategory, EventOrigin};

/// How often the event repeats, in the shapes the catalogue can express.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftRecurrence {
    None,
    Weekly,
    Fortnightly,
    Monthly,
}

pub const RECURRENCES: [(DraftRecurrence, &str); 4] = [
    (DraftRecurrence::None, "events.submit.recurrence.none"),
    (DraftRecurrence::Weekly, "events.submit.recurrence.weekly"),
    (
        DraftRecurrence::Fortnightly,
        "events.submit.recurrence.fortnightly",
    ),
    (DraftRecurrence::Monthly, "events.submit.recurrence.monthly"),
];

pub const ORIGINS: [(EventOrigin, &str); 2] = [
    (EventOrigin::Community, "events.origin.community"),
    (EventOrigin::Official, "events.origin.official"),
];

/// What the form holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventDraft {
    pub title: String,
    /// `YYYY-MM-DD`.
    pub day: String,
    /// `HH:MM` in local time, or empty for a whole-day entry.
    pub time: String,
    /// `HH:MM`, or empty. Ignored when `time` is empty.
    pub end_time: String,
    pub category: EventCategory,
    pub origin: EventOrigin,
    pub host: String,
    pub summary: String,
    pub link_label: String,
    pub link_url: String,
    pub recurrence: DraftRecurrence,
}

impl Default for EventDraft {
    fn default() -> Self {
        Self {
            title: String::new(),
            day: String::new(),
            time: String::new(),
            end_time: String::new(),
            category: EventCategory::Meetup,
            origin: EventOrigin::Community,
            host: String::new(),
            summary: String::new(),
            link_label: String::new(),
            link_url: String::new(),
            recurrence: DraftRecurrence::None,
        }
    }
}

/// A summary is a line or two on a card, not the event's rules page.
const SUMMARY_LIMIT: usize = 280;

/// The wire spelling of a category in the catalogue document.
pub fn category_wire(category: EventCategory) -> &'static str {
    match category {
        EventCategory::Patch => "patch",
        EventCategory::Tournament => "tournament",
        EventCategory::Meetup => "meetup",
        EventCategory::Cgn => "cgn",
        EventCategory::LadderPool => "ladderPool",
        EventCategory::Other => "other",
    }
}

fn origin_wire(origin: EventOrigin) -> &'static str {
    match origin {
        EventOrigin::Official => "official",
        EventOrigin::Community => "community",
    }
}

/// An id derived from the title and the day, stable because reminders are
/// stored against it.
pub fn draft_id(draft: &EventDraft) -> String {
    let mut slug = String::new();
    for character in draft.title.to_lowercase().chars() {
        if character.is_ascii_lowercase() || character.is_ascii_digit() {
            slug.push(character);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    let day = draft.day.trim();
    if slug.is_empty() {
        day.to_string()
    } else {
        format!("{slug}-{day}")
    }
}

fn valid_day(day: &str) -> bool {
    super::calendar::parse_iso_day(day).is_some()
}

/// `HH:MM` as minutes after midnight, or `None`.
fn clock(time: &str) -> Option<u32> {
    let (hours, minutes) = time.trim().split_once(':')?;
    let digits = |part: &str, width: std::ops::RangeInclusive<usize>| {
        (width.contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| part.parse::<u32>().ok())
            .flatten()
    };
    let (hours, minutes) = (digits(hours, 1..=2)?, digits(minutes, 2..=2)?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

/// A local `YYYY-MM-DD` plus `HH:MM` as the document's UTC timestamp, or
/// `None`.
fn utc_timestamp(day: &str, time: &str) -> Option<String> {
    let days = super::calendar::parse_iso_day(day)?;
    let minutes = clock(time)?;
    let typed = days * super::calendar::DAY_SECONDS + i64::from(minutes) * 60;
    // The offset in force at the typed moment: guess from the typed time as if
    // it were UTC, then ask again at the instant that guess gives, which
    // settles on the right side of a summer time change.
    let offset = crate::datetime::local_offset(typed - crate::datetime::local_offset(typed));
    let at = crate::datetime::LocalTime::at(typed - offset, 0);
    Some(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:00Z",
        at.year, at.month, at.day, at.hour, at.minute
    ))
}

/// What is wrong with the draft, as a message key, or `None`.
pub fn submission_problem(draft: &EventDraft) -> Option<&'static str> {
    if draft.title.trim().is_empty() {
        return Some("events.submit.problem.noTitle");
    }
    if !valid_day(&draft.day) {
        return Some("events.submit.problem.noDate");
    }
    let timed = !draft.time.trim().is_empty();
    if timed && clock(&draft.time).is_none() {
        return Some("events.submit.problem.noDate");
    }
    if timed && !draft.end_time.trim().is_empty() {
        match (clock(&draft.time), clock(&draft.end_time)) {
            (Some(start), Some(end)) if end > start => {}
            _ => return Some("events.submit.problem.badEnd"),
        }
    }
    let url = draft.link_url.trim();
    let plain_https = url
        .strip_prefix("https://")
        .is_some_and(|rest| !rest.is_empty() && !rest.chars().any(char::is_whitespace));
    if !url.is_empty() && !plain_https {
        return Some("events.submit.problem.badUrl");
    }
    None
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into())
}

/// The catalogue entry a valid draft describes, as `JSON.stringify(entry,
/// null, 2)` writes it: only what was stated, in the web client's key order.
pub fn entry_json(draft: &EventDraft) -> String {
    let timed = !draft.time.trim().is_empty();
    let mut fields: Vec<(&str, String)> = vec![
        ("id", json_string(&draft_id(draft))),
        ("title", json_string(draft.title.trim())),
        ("category", json_string(category_wire(draft.category))),
        ("origin", json_string(origin_wire(draft.origin))),
        (
            "startsAt",
            json_string(&if timed {
                utc_timestamp(&draft.day, &draft.time).unwrap_or_else(|| draft.day.trim().into())
            } else {
                draft.day.trim().into()
            }),
        ),
    ];
    let summary = draft
        .summary
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !summary.is_empty() {
        let capped: String = summary.chars().take(SUMMARY_LIMIT).collect();
        fields.push(("summary", json_string(&capped)));
    }
    if !draft.host.trim().is_empty() {
        fields.push(("host", json_string(draft.host.trim())));
    }
    if timed && !draft.end_time.trim().is_empty() {
        if let Some(end) = utc_timestamp(&draft.day, &draft.end_time) {
            fields.push(("endsAt", json_string(&end)));
        }
    }
    if !timed {
        fields.push(("allDay", "true".into()));
    }
    let weekly = |interval: u8| {
        format!("{{\n    \"weekly\": {{\n      \"interval\": {interval}\n    }}\n  }}")
    };
    match draft.recurrence {
        DraftRecurrence::None => {}
        DraftRecurrence::Weekly => fields.push(("recurrence", weekly(1))),
        DraftRecurrence::Fortnightly => fields.push(("recurrence", weekly(2))),
        DraftRecurrence::Monthly => fields.push(("recurrence", json_string("monthly"))),
    }
    let url = draft.link_url.trim();
    if !url.is_empty() {
        let label = match draft.link_label.trim() {
            "" => "Open",
            label => label,
        };
        fields.push((
            "links",
            format!(
                "[\n    {{\n      \"label\": {},\n      \"url\": {}\n    }}\n  ]",
                json_string(label),
                json_string(url)
            ),
        ));
    }
    let body = fields
        .iter()
        .map(|(key, value)| format!("  \"{key}\": {value}"))
        .collect::<Vec<_>>()
        .join(",\n");
    format!("{{\n{body}\n}}")
}

/// The `json` block the catalogue workflow reads.
pub fn submission_block(draft: &EventDraft) -> String {
    format!("```json\n{}\n```", entry_json(draft))
}

pub fn submission_title(draft: &EventDraft) -> String {
    format!("Event: {}", draft.title.trim())
}

/// The issue body: a sentence for the person reading it, then the block.
pub fn submission_body(draft: &EventDraft) -> String {
    let when = if draft.time.trim().is_empty() {
        "Times are UTC. This is a whole-day entry.".to_string()
    } else {
        let end = match draft.end_time.trim() {
            "" => String::new(),
            end => format!(" to {end}"),
        };
        format!(
            "Times are UTC. Local time as entered: {} {}{end}.",
            draft.day.trim(),
            draft.time.trim()
        )
    };
    [
        "Submitted from the FAForever client. The block below is the catalogue entry;",
        "the bot commits it as it stands, so edit the block rather than the prose.",
        "",
        &when,
        "",
        &submission_block(draft),
    ]
    .join("\n")
}

/// `application/x-www-form-urlencoded`, as `URLSearchParams` writes it.
fn form_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn path_segment_ok(segment: &str) -> bool {
    !segment.is_empty()
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
}

/// The catalogue's submission address, if it is a GitHub new-issue page. It
/// comes out of a remote document, so anything else is refused.
pub fn issue_base(submit_url: &str) -> Option<String> {
    let mut trimmed = submit_url.trim();
    trimmed = trimmed.strip_suffix('/').unwrap_or(trimmed);
    trimmed = trimmed.strip_suffix("/choose").unwrap_or(trimmed);
    trimmed = trimmed.strip_suffix('/').unwrap_or(trimmed);
    let rest = trimmed.strip_prefix("https://github.com/")?;
    let parts: Vec<&str> = rest.split('/').collect();
    match parts.as_slice() {
        [owner, repo, "issues", "new"] if path_segment_ok(owner) && path_segment_ok(repo) => {
            Some(trimmed.to_string())
        }
        _ => None,
    }
}

/// GitHub's new-issue page with the whole submission already in it.
pub fn submission_issue_url(submit_url: &str, draft: &EventDraft) -> Option<String> {
    let base = issue_base(submit_url)?;
    Some(format!(
        "{base}?title={}&body={}&labels=event",
        form_encode(&submission_title(draft)),
        form_encode(&submission_body(draft))
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::rust_2021::test;

    const NEW_ISSUE: &str = "https://github.com/FAForeverRustClient/events/issues/new";

    fn draft() -> EventDraft {
        EventDraft {
            title: "Community Game Night 43".into(),
            day: "2026-10-04".into(),
            time: "18:00".into(),
            end_time: "22:00".into(),
            category: EventCategory::Cgn,
            origin: EventOrigin::Community,
            host: "FAF Dojo".into(),
            summary: "Setons, all welcome.".into(),
            link_label: "Join the Discord".into(),
            link_url: "https://discord.gg/example".into(),
            recurrence: DraftRecurrence::None,
        }
    }

    #[test]
    fn accepts_a_filled_form() {
        assert_eq!(submission_problem(&draft()), None);
    }

    #[test]
    fn insists_on_a_title_and_a_date() {
        let no_title = EventDraft {
            title: "  ".into(),
            ..draft()
        };
        assert_eq!(
            submission_problem(&no_title),
            Some("events.submit.problem.noTitle")
        );
        for day in ["", "04.10.2026", "2026-02-31"] {
            let bad = EventDraft {
                day: day.into(),
                ..draft()
            };
            assert_eq!(
                submission_problem(&bad),
                Some("events.submit.problem.noDate")
            );
        }
        let bad_time = EventDraft {
            time: "25:00".into(),
            ..draft()
        };
        assert_eq!(
            submission_problem(&bad_time),
            Some("events.submit.problem.noDate")
        );
    }

    #[test]
    fn refuses_an_end_before_the_start_rather_than_guessing() {
        let late = EventDraft {
            time: "22:00".into(),
            end_time: "02:00".into(),
            ..draft()
        };
        assert_eq!(
            submission_problem(&late),
            Some("events.submit.problem.badEnd")
        );
    }

    #[test]
    fn needs_no_time_at_all_which_makes_it_a_whole_day() {
        let whole = EventDraft {
            time: String::new(),
            end_time: "22:00".into(),
            ..draft()
        };
        assert_eq!(submission_problem(&whole), None);
        let json = entry_json(&whole);
        assert!(json.contains("\"startsAt\": \"2026-10-04\""));
        assert!(json.contains("\"allDay\": true"));
        assert!(!json.contains("endsAt"));
    }

    #[test]
    fn refuses_a_link_that_is_not_plain_https() {
        for url in [
            "discord.gg/example",
            "http://example.invalid",
            "https://a b",
        ] {
            let bad = EventDraft {
                link_url: url.into(),
                ..draft()
            };
            assert_eq!(
                submission_problem(&bad),
                Some("events.submit.problem.badUrl")
            );
        }
    }

    #[test]
    fn writes_the_entry_like_json_stringify_with_two_spaces() {
        let json = entry_json(&EventDraft {
            recurrence: DraftRecurrence::Fortnightly,
            ..draft()
        });
        let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
        assert_eq!(parsed["id"], "community-game-night-43-2026-10-04");
        assert_eq!(parsed["startsAt"], "2026-10-04T18:00:00Z");
        assert_eq!(parsed["endsAt"], "2026-10-04T22:00:00Z");
        assert_eq!(parsed["recurrence"]["weekly"]["interval"], 2);
        assert_eq!(parsed["links"][0]["label"], "Join the Discord");
        assert!(json.starts_with("{\n  \"id\": "));
        assert!(json.contains(
            "\n  \"recurrence\": {\n    \"weekly\": {\n      \"interval\": 2\n    }\n  },"
        ));
    }

    #[test]
    fn states_only_what_was_filled_in() {
        let bare = EventDraft {
            host: String::new(),
            summary: String::new(),
            end_time: String::new(),
            link_url: String::new(),
            ..draft()
        };
        let parsed: serde_json::Value = serde_json::from_str(&entry_json(&bare)).unwrap();
        let mut keys: Vec<_> = parsed.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["category", "id", "origin", "startsAt", "title"]);
    }

    #[test]
    fn spells_monthly_and_labels_an_unlabelled_link() {
        let json = entry_json(&EventDraft {
            recurrence: DraftRecurrence::Monthly,
            link_label: String::new(),
            ..draft()
        });
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["recurrence"], "monthly");
        assert_eq!(parsed["links"][0]["label"], "Open");
    }

    #[test]
    fn collapses_and_caps_a_long_summary() {
        let json = entry_json(&EventDraft {
            summary: format!("a\n\nb {}", "x".repeat(400)),
            ..draft()
        });
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        let summary = parsed["summary"].as_str().unwrap();
        assert_eq!(summary.chars().count(), 280);
        assert!(summary.starts_with("a b "));
    }

    #[test]
    fn derives_an_id_that_is_stable_and_survives_a_url() {
        assert_eq!(draft_id(&draft()), "community-game-night-43-2026-10-04");
        let punctuated = EventDraft {
            title: "CGN #43: Setons!".into(),
            ..draft()
        };
        assert_eq!(draft_id(&punctuated), "cgn-43-setons-2026-10-04");
        let empty = EventDraft {
            title: "!!!".into(),
            ..draft()
        };
        assert_eq!(draft_id(&empty), "2026-10-04");
    }

    #[test]
    fn carries_the_entry_in_a_json_block_and_says_the_times_are_utc() {
        let url = submission_issue_url(NEW_ISSUE, &draft()).expect("a GitHub address");
        assert!(url.starts_with(&format!("{NEW_ISSUE}?title=Event%3A+Community")));
        assert!(url.ends_with("&labels=event"));
        let body = submission_body(&draft());
        assert!(body.contains("Times are UTC"));
        assert!(body.contains("2026-10-04 18:00 to 22:00"));
        let block = submission_block(&draft());
        assert!(block.starts_with("```json\n"));
        assert!(block.ends_with("\n```"));
    }

    #[test]
    fn trims_the_template_chooser_and_refuses_anything_else() {
        let chooser = format!("{NEW_ISSUE}/choose");
        assert_eq!(issue_base(&chooser).as_deref(), Some(NEW_ISSUE));
        assert_eq!(
            issue_base(&format!("{NEW_ISSUE}/")).as_deref(),
            Some(NEW_ISSUE)
        );
        assert_eq!(issue_base("https://example.invalid/new"), None);
        assert_eq!(issue_base("http://github.com/a/b/issues/new"), None);
        assert_eq!(issue_base("https://github.com/a/b/c/issues/new"), None);
        assert_eq!(issue_base(""), None);
    }

    #[test]
    fn form_encodes_like_url_search_params() {
        assert_eq!(form_encode("a b&c=d/é"), "a+b%26c%3Dd%2F%C3%A9");
        assert_eq!(form_encode("*-._~"), "*-._%7E");
    }
}
