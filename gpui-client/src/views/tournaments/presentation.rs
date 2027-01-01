use faf_domain::state::tourney::{
    BracketKind, Competition, Currency, Prize, RatingGate, SeriesColour, TourneyCategory,
    TourneyStatus,
};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{language, t, t_args, t_count};
use crate::theme::Tokens;

pub(super) fn category_key(category: TourneyCategory) -> &'static str {
    match category {
        TourneyCategory::Official => "tournaments.list.official",
        TourneyCategory::Community => "tournaments.list.community",
    }
}

/// A stage and its tone. Green is the one thing going on right now; every other
/// stage is a fact, not a warning, and stays in grey.
pub(super) fn status(
    status: TourneyStatus,
    abandoned: bool,
    upcoming_signup: bool,
    colors: &Tokens,
) -> (&'static str, Hsla) {
    if abandoned {
        return ("tournaments.list.abandoned", colors.muted);
    }
    if upcoming_signup {
        return ("tournaments.status.notOpenYet", colors.subtle);
    }
    match status {
        TourneyStatus::Signup => ("tournaments.status.signup", colors.text),
        TourneyStatus::Draft => ("tournaments.status.draft", colors.text),
        TourneyStatus::Drafted => ("tournaments.status.drafted", colors.text),
        TourneyStatus::Running => ("tournaments.status.running", colors.color("ok-text")),
        TourneyStatus::Finished => ("tournaments.status.finished", colors.subtle),
        TourneyStatus::Unknown => ("tournaments.status.unknown", colors.muted),
    }
}

pub(super) fn series_tone(series: SeriesColour, plain: Hsla, colors: &Tokens) -> Hsla {
    match series {
        SeriesColour::Amber => colors.color("series-amber"),
        SeriesColour::Blue => colors.color("faction-uef"),
        SeriesColour::Green => colors.ok,
        SeriesColour::Red => colors.error,
        SeriesColour::Purple => colors.color("league-diamond"),
        SeriesColour::Plain => plain,
    }
}

pub(super) fn status_dot(label: String, tone: Hsla, running: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tone)
        .child(dot(px(7.), tone, running))
        .child(label)
}

/// A round mark, with a soft ring around it when `ringed`. The ring is a disc
/// of its own: a shadow's spread keeps the corners of the box it is cast from,
/// and around a dot this small it came out square.
pub(super) fn dot(size: Pixels, tone: Hsla, ringed: bool) -> Div {
    const RING: Pixels = px(3.);
    div()
        .relative()
        .flex_none()
        .size(size)
        .when(ringed, |mark| {
            mark.child(
                div()
                    .absolute()
                    .top(-RING)
                    .left(-RING)
                    .size(size + RING * 2.)
                    .rounded(size)
                    .bg(tone.opacity(0.25)),
            )
        })
        .child(div().absolute().inset_0().rounded(size / 2.).bg(tone))
}

pub(super) fn kind(competition: Competition, team_size: i32, bracket: BracketKind) -> String {
    if competition == Competition::FreeForAll {
        return t("tournaments.format.freeForAll");
    }
    let bracket = match bracket {
        BracketKind::Single => "tournaments.format.singleElimination",
        BracketKind::Double => "tournaments.format.doubleElimination",
        BracketKind::Swiss => "tournaments.bracketKind.swiss",
    };
    t_args(
        "tournaments.format.kind",
        &[
            ("size", &format!("{team_size}v{team_size}")),
            ("bracket", &t(bracket)),
        ],
    )
}

/// The format as a sentence starts it, "2v2 · single elimination", or
/// "FFA".
pub(super) fn format_line(
    competition: Competition,
    team_size: i32,
    bracket: BracketKind,
) -> String {
    if competition == Competition::FreeForAll {
        return t("tournaments.format.freeForAll");
    }
    let bracket = t(match bracket {
        BracketKind::Single => "tournaments.overview.singleElim",
        BracketKind::Double => "tournaments.overview.doubleElim",
        BracketKind::Swiss => "tournaments.overview.swiss",
    });
    format!("{team_size}v{team_size} · {bracket}")
}

pub(super) fn rating_line(rating: &RatingGate) -> String {
    let individual = match (rating.min, rating.max) {
        (Some(min), Some(max)) => t_args(
            "tournaments.list.ratingRange",
            &[("min", &min.to_string()), ("max", &max.to_string())],
        ),
        (Some(min), None) => t_args("tournaments.list.ratingMin", &[("min", &min.to_string())]),
        (None, Some(max)) => t_args("tournaments.list.ratingMax", &[("max", &max.to_string())]),
        _ => String::new(),
    };
    match rating.max_team {
        Some(cap) => {
            let team = t_args("tournaments.list.teamCap", &[("cap", &cap.to_string())]);
            join_facts([individual, team])
        }
        None => individual,
    }
}

pub(super) fn field_limits(solo: bool, min: i32, max: i32) -> String {
    let (range, minimum, maximum) = if solo {
        (
            "tournaments.list.playersRange",
            "tournaments.list.playersMin",
            "tournaments.list.playersMax",
        )
    } else {
        (
            "tournaments.list.teamsRange",
            "tournaments.list.teamsMin",
            "tournaments.list.teamsMax",
        )
    };
    match (min > 0, max > 0) {
        (true, true) => t_args(
            range,
            &[("min", &min.to_string()), ("max", &max.to_string())],
        ),
        (true, false) => t_count(minimum, i64::from(min)),
        (false, true) => t_count(maximum, i64::from(max)),
        _ => String::new(),
    }
}

pub(super) fn join_facts<const N: usize>(parts: [String; N]) -> String {
    parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

pub(super) fn countdown(moment: Option<u32>, now: u32) -> Option<String> {
    let delta = moment?.checked_sub(now).filter(|left| *left > 0)?;
    let days = (delta / 86_400).to_string();
    let hours = ((delta / 3_600) % 24).to_string();
    let minutes = ((delta / 60) % 60).to_string();
    Some(if delta >= 86_400 {
        t_args(
            "duration.daysHoursMinutes",
            &[("days", &days), ("hours", &hours), ("minutes", &minutes)],
        )
    } else if delta >= 3_600 {
        t_args(
            "duration.hoursMinutes",
            &[("hours", &hours), ("minutes", &minutes)],
        )
    } else {
        t_args("duration.minutes", &[("minutes", &minutes)])
    })
}

/// A countdown to read at a glance: no minutes on anything a day or more away.
pub(super) fn countdown_short(moment: Option<u32>, now: u32) -> Option<String> {
    let left = moment?.checked_sub(now)?;
    if left < 86_400 {
        return countdown(moment, now);
    }
    let days = (left / 86_400).to_string();
    let hours = ((left / 3_600) % 24).to_string();
    Some(t_args(
        "duration.daysHours",
        &[("days", &days), ("hours", &hours)],
    ))
}

/// When something happens, as somebody would say it: "Today, 18:00",
/// "Sat, Jan 9, 18:00", and the year only when it is not this one.
pub(super) fn moment(timestamp: Option<u32>, now: u32) -> String {
    let Some(seconds) = timestamp else {
        return t("tournaments.noDate");
    };
    format!(
        "{}, {}",
        day(seconds, now),
        crate::datetime::time(i64::from(seconds))
    )
}

/// The day of [`moment`] alone.
pub(super) fn day(seconds: u32, now: u32) -> String {
    use crate::datetime::{
        day_month, days_from_civil, local, relative_day_word, short_date, weekday_short,
    };
    let seconds = i64::from(seconds);
    let (at, today) = (local(seconds), local(i64::from(now)));
    let offset = days_from_civil(at.year, at.month, at.day)
        - days_from_civil(today.year, today.month, today.day);
    match relative_day_word(offset) {
        Some(word) => word,
        None if at.year == today.year => {
            format!("{}, {}", weekday_short(at.weekday), day_month(seconds))
        }
        None => short_date(seconds),
    }
}

pub(super) fn prize_text(prize: Prize) -> String {
    let (group, decimal) = match language() {
        "de" => ('.', ','),
        "fr" | "pl" | "ru" => ('\u{202f}', ','),
        _ => (',', '.'),
    };
    let abs = i64::from(prize.amount_cents).abs();
    let whole = (abs / 100).to_string();
    let mut number = String::new();
    for (index, digit) in whole.char_indices() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            number.push(group);
        }
        number.push(digit);
    }
    let cents = abs % 100;
    if cents > 0 {
        number.push(decimal);
        number.push_str(&format!("{cents:02}"));
        if cents % 10 == 0 {
            number.pop();
        }
    }
    let prefix = if prize.amount_cents < 0 { "-" } else { "" };
    match prize.currency {
        Currency::Usd => format!("{prefix}\u{24}{number}"),
        Currency::Eur => format!("{prefix}€{number}"),
        Currency::Rub => format!("{prefix}{number} ₽"),
    }
}

/// A tournament date in local time and the client language, as the web
/// client's `formatDateTime` / `formatDate` write it: `Aug 8, 2026, 6:00 PM`
/// with the time, `Aug 8, 2026` without.
pub(super) fn date(timestamp: Option<u32>, show_time: bool) -> String {
    let Some(seconds) = timestamp else {
        return t("tournaments.noDate");
    };
    if show_time {
        crate::datetime::date_time(i64::from(seconds))
    } else {
        crate::datetime::short_date(i64::from(seconds))
    }
}

/// A team's name as entrant lists show it, or its ID when it has none.
pub(super) fn team_name(event: &faf_domain::state::tourney::Tourney, id: &str) -> String {
    event
        .team(id)
        .map(|team| team.display_name(&event.players))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| id.to_string())
}

/// The UTC day of a timestamp as `YYYY-MM-DD`, for a date field to read.
pub(super) fn iso_day(seconds: u32) -> String {
    let (year, month, day) = calendar_day(seconds);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Gregorian date for a UTC timestamp. Used by the archive's year headings.
pub(super) fn calendar_day(seconds: u32) -> (u32, u32, u32) {
    let mut days = seconds / 86_400;
    let mut year = 1970;
    loop {
        let months = month_days(year);
        let year_days = months.iter().sum();
        if days < year_days {
            for (index, month_days) in months.into_iter().enumerate() {
                if days < month_days {
                    return (year, index as u32 + 1, days + 1);
                }
                days -= month_days;
            }
        }
        days -= year_days;
        year += 1;
    }
}

fn month_days(year: u32) -> [u32; 12] {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ]
}

pub(super) fn parse_utc_minute(value: &str) -> Option<u32> {
    let (day, time) = value.split_once([' ', 'T'])?;
    let [year, month, day]: [_; 3] = day.split('-').collect::<Vec<_>>().try_into().ok()?;
    let (hour, minute) = time.split_once(':')?;
    if [year.len(), month.len(), day.len(), hour.len(), minute.len()] != [4, 2, 2, 2, 2]
        || ![year, month, day, hour, minute]
            .iter()
            .all(|part| part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    let year: u32 = year.parse().ok()?;
    let month: usize = month.parse().ok()?;
    let day: u32 = day.parse().ok()?;
    let hour: u32 = hour.parse().ok()?;
    let minute: u32 = minute.parse().ok()?;
    if !(1970..=2106).contains(&year) || !(1..=12).contains(&month) || hour > 23 || minute > 59 {
        return None;
    }
    let months = month_days(year);
    if !(1..=months[month - 1]).contains(&day) {
        return None;
    }
    let years = (1970..year).flat_map(month_days).sum::<u32>();
    let days = years + months[..month - 1].iter().sum::<u32>() + day - 1;
    days.checked_mul(86_400)?
        .checked_add(hour * 3_600 + minute * 60)
}

pub(super) fn event_days(days: &[String]) -> Vec<&str> {
    let mut days: Vec<_> = days
        .iter()
        .map(String::as_str)
        .filter(|day| {
            let bytes = day.as_bytes();
            bytes.len() == 10
                && bytes[4] == b'-'
                && bytes[7] == b'-'
                && bytes
                    .iter()
                    .enumerate()
                    .all(|(i, digit)| i == 4 || i == 7 || digit.is_ascii_digit())
        })
        .collect();
    days.sort_unstable();
    days.dedup();
    days
}

pub(super) fn badge(label: String, foreground: Hsla, colors: &Tokens) -> Div {
    div()
        .px(colors.space(1))
        .rounded(colors.radius("sm"))
        .bg(colors.surface_raised)
        .text_color(foreground)
        .text_size(px(11.))
        .child(label)
}

/// The event days as runs of consecutive days, "12–13 Oct & 19 Oct 2026":
/// each end says only as much of its month and year as the next end does not
/// repeat. The web client's `eventDaysLabel`; `days` as `event_days` gives them.
pub(super) fn event_days_label(days: &[&str]) -> String {
    use crate::datetime::{civil_from_days, days_from_civil, month_short};
    let parse = |day: &str| -> Option<(i64, u32, u32)> {
        Some((
            day.get(0..4)?.parse().ok()?,
            day.get(5..7)?.parse().ok()?,
            day.get(8..10)?.parse().ok()?,
        ))
    };
    let dates: Vec<_> = days.iter().filter_map(|day| parse(day)).collect();
    let mut runs: Vec<Vec<(i64, u32, u32)>> = Vec::new();
    for date in dates {
        let follows = runs.last().and_then(|run| run.last()).is_some_and(|last| {
            civil_from_days(days_from_civil(last.0, last.1, last.2) + 1) == date
        });
        match runs.last_mut() {
            Some(run) if follows => run.push(date),
            _ => runs.push(vec![date]),
        }
    }
    let ends: Vec<_> = runs
        .iter()
        .flat_map(|run| {
            let last = (run.len() > 1).then(|| run[run.len() - 1]);
            std::iter::once(run[0]).chain(last)
        })
        .collect();
    let format = |index: usize| {
        let (year, month, date) = ends[index];
        let next = ends.get(index + 1);
        let is_last = next.is_none();
        let need_year = is_last || next.is_some_and(|next| next.0 != year);
        let need_month = need_year || next.is_some_and(|next| next.1 != month);
        let mut text = date.to_string();
        if need_month {
            text.push(' ');
            text.push_str(month_short(month));
        }
        if need_year {
            text.push_str(&format!(" {year}"));
        }
        text
    };
    let mut index = 0;
    runs.iter()
        .map(|run| {
            let first = format(index);
            index += 1;
            if run.len() == 1 {
                return first;
            }
            let last = format(index);
            index += 1;
            format!("{first}–{last}")
        })
        .collect::<Vec<_>>()
        .join(" & ")
}

#[cfg(test)]
mod tests {
    use super::{countdown_short, event_days_label, moment};

    #[test]
    fn moments_say_the_day_the_way_people_do() {
        let _language = crate::i18n::lock_language();
        crate::i18n::set_language("en");
        // Friday, 1 January 2027, 12:00 UTC.
        let now = 1_798_804_800;
        assert!(moment(Some(now + 3_600), now).starts_with("Today, "));
        assert!(moment(Some(now + 86_400), now).starts_with("Tomorrow, "));
        assert!(moment(Some(now + 3 * 86_400), now).starts_with("Mon, Jan 4, "));
        assert!(moment(Some(now - 2 * 86_400), now).starts_with("Dec 30, 2026, "));
        assert_eq!(
            countdown_short(Some(now + 2 * 86_400 + 5 * 3_600), now).as_deref(),
            Some("2d 5h")
        );
        assert_eq!(countdown_short(Some(now), now), None);
    }

    #[test]
    fn day_runs_name_only_what_changes() {
        crate::i18n::set_language("en");
        assert_eq!(event_days_label(&[]), "");
        assert_eq!(event_days_label(&["2026-10-12"]), "12 Oct 2026");
        assert_eq!(
            event_days_label(&["2026-10-12", "2026-10-13", "2026-10-19"]),
            "12–13 & 19 Oct 2026"
        );
        assert_eq!(
            event_days_label(&["2026-10-31", "2026-11-01", "2027-01-02"]),
            "31 Oct–1 Nov 2026 & 2 Jan 2027"
        );
    }
}
