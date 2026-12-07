//! Number, date, leaderboard-name and error formatting shared by the
//! leaderboard and the player card. Ports of `formatNumber` (`ui/src/i18n`),
//! `formatDate` (`ui/src/shared/format/dates.ts`), `leaderboardLabel`
//! (`ui/src/shared/playerRatings.ts`) and `plainError`
//! (`ui/src/shared/plainError.ts`).
//!
//! Dates are shown as the API sends them, cut to the day or the minute
//! (`2024-03-05`, `2024-03-05 18:42`): the client has no date library, and
//! month names in six languages are not worth one here.

use crate::i18n::{language, t, t_args};

/// `value` with the reader's thousands separator: "12,345" in English,
/// "12.345" in German, "12 345" in French, Polish and Russian.
pub fn number(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let separator = match language() {
        "de" | "es" => ".",
        "fr" | "pl" | "ru" => "\u{a0}",
        _ => ",",
    };
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push_str(separator);
        }
        grouped.push(digit);
    }
    if value < 0 {
        format!("-{grouped}")
    } else {
        grouped
    }
}

/// `value` with one decimal place, in the reader's notation ("4.7", "4,7").
pub fn decimal(value: f64) -> String {
    let text = format!("{value:.1}");
    match language() {
        "en" => text,
        _ => text.replace('.', ","),
    }
}

/// The local day of an RFC 3339 instant as a numeric date in the regional
/// order. The value itself when it does not parse, so empty stays empty.
pub fn date(value: &str) -> String {
    crate::datetime::date_of(value, value)
}

/// The local day and time of an RFC 3339 instant (`16.09.2026 18:05`), or
/// the value itself when it does not parse.
pub fn date_time(value: &str) -> String {
    crate::datetime::short_date_time_of(value, value)
}

/// A leaderboard's display name: "Global", "1v1", "1v1 League",
/// "4v4 No Share", and a readable fallback for a board this client does not
/// know ("tmm_4v4_fullShare" reads "4v4 Full Share").
pub fn leaderboard_label(technical_name: &str) -> String {
    if technical_name == "global" {
        return t("chat.rating.global");
    }
    if let Some(board) = technical_name.strip_suffix("_league") {
        return t_args(
            "leaderboard.name.league",
            &[("board", &leaderboard_label(board))],
        );
    }
    if matches!(
        technical_name,
        "tmm_4v4_share_until_death" | "4v4_share_until_death"
    ) {
        return t_args("leaderboard.name.noShare", &[("board", "4v4")]);
    }
    let known = match technical_name {
        "ladder_1v1" | "ladder1v1" => Some("1v1"),
        "tmm_2v2" | "ladder2v2" => Some("2v2"),
        "tmm_3v3" | "ladder3v3" => Some("3v3"),
        "tmm_4v4" | "tmm_4v4_full_share" | "ladder4v4" | "4v4_full_share" => Some("4v4"),
        _ => None,
    };
    if let Some(label) = known {
        return label.to_string();
    }
    pretty_leaderboard_name(technical_name)
}

fn pretty_leaderboard_name(technical_name: &str) -> String {
    let rest = technical_name
        .strip_prefix("tmm_")
        .or_else(|| technical_name.strip_prefix("ladder_"))
        .unwrap_or(technical_name);
    let mut spaced = String::with_capacity(rest.len() + 4);
    let mut previous: Option<char> = None;
    for ch in rest.chars() {
        if ch == '_' {
            spaced.push(' ');
        } else {
            if ch.is_ascii_uppercase()
                && previous.is_some_and(|p| p.is_ascii_lowercase() || p.is_ascii_digit())
            {
                spaced.push(' ');
            }
            spaced.push(ch);
        }
        previous = Some(ch);
    }
    spaced
        .split(' ')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// One plain sentence for a failure `reason`, in the client's language. The
/// reason itself belongs in a tooltip, for a bug report.
pub fn plain_error(reason: &str) -> String {
    let raw = reason.trim();
    if raw.is_empty() {
        return t("errors.cause.unknown");
    }
    let lower = raw.to_lowercase();
    let os_error = |codes: &[u32]| {
        codes
            .iter()
            .any(|code| contains_word(&lower, &format!("os error {code}")))
    };
    let any = |needles: &[&str]| needles.iter().any(|needle| lower.contains(needle));
    let cause = if os_error(&[5, 13, 30])
        || any(&[
            "permission denied",
            "access is denied",
            "read-only file system",
        ]) {
        Some("errors.cause.locked")
    } else if os_error(&[32, 33, 16]) || any(&["used by another process", "resource busy"]) {
        Some("errors.cause.inUse")
    } else if os_error(&[112, 28]) || any(&["no space left", "not enough space on the disk"]) {
        Some("errors.cause.diskFull")
    } else if os_error(&[2, 3])
        || any(&[
            "cannot find the file",
            "cannot find the path",
            "no such file or directory",
        ])
    {
        Some("errors.cause.missing")
    } else if any(&[
        "not logged in",
        "not signed in",
        "no token",
        "no access token",
    ]) {
        Some("errors.cause.signIn")
    } else if os_error(&[10060, 110]) || any(&["timed out", "timeout", "time out"]) {
        Some("errors.cause.timeout")
    } else if os_error(&[10061, 10065, 11001, 111, 113])
        || any(&[
            "error sending request",
            "connection refused",
            "connection reset",
            "dns error",
            "failed to lookup",
            "network is unreachable",
        ])
    {
        Some("errors.cause.offline")
    } else {
        http_status(&lower).and_then(|status| match status {
            404 | 410 => Some("errors.cause.notFound"),
            401 | 403 => Some("errors.cause.refused"),
            429 => Some("errors.cause.busy"),
            500.. => Some("errors.cause.server"),
            _ => None,
        })
    };
    match cause {
        Some(key) => t(key),
        None => tidy(raw),
    }
}

/// Whether `needle` occurs in `haystack` and is not followed by another digit,
/// so "os error 2" does not match "os error 21".
fn contains_word(haystack: &str, needle: &str) -> bool {
    haystack.match_indices(needle).any(|(index, _)| {
        !haystack[index + needle.len()..]
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_digit())
    })
}

/// The HTTP status in a reason ("status 404", "HTTP 503"), when it carries one.
fn http_status(lower: &str) -> Option<u16> {
    for marker in ["status", "http"] {
        for (index, _) in lower.match_indices(marker) {
            let rest = &lower[index + marker.len()..];
            let digits: String = rest
                .chars()
                .skip_while(|ch| !ch.is_ascii_digit())
                .take_while(char::is_ascii_digit)
                .collect();
            let gap = rest
                .find(|ch: char| ch.is_ascii_digit())
                .unwrap_or(usize::MAX);
            if gap <= 4 && digits.len() == 3 {
                if let Ok(status) = digits.parse::<u16>() {
                    if (100..600).contains(&status) {
                        return Some(status);
                    }
                }
            }
        }
    }
    None
}

/// A capital at the start and a full stop at the end.
fn tidy(reason: &str) -> String {
    let mut chars = reason.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut sentence: String = first.to_uppercase().chain(chars).collect();
    if !sentence.ends_with(['.', '!', '?']) {
        sentence.push('.');
    }
    sentence
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    #[test]
    fn groups_thousands() {
        let _guard = crate::i18n::lock_language();
        crate::i18n::set_language("en");
        assert_eq!(number(0), "0");
        assert_eq!(number(999), "999");
        assert_eq!(number(1_000), "1,000");
        assert_eq!(number(-1_234_567), "-1,234,567");
    }

    #[test]
    fn names_leaderboards() {
        let _guard = crate::i18n::lock_language();
        crate::i18n::set_language("en");
        assert_eq!(leaderboard_label("ladder_1v1"), "1v1");
        assert_eq!(leaderboard_label("tmm_4v4_fullShare"), "4v4 Full Share");
        assert_eq!(leaderboard_label("tmm_2v2"), "2v2");
    }

    #[test]
    fn says_errors_plainly() {
        let _guard = crate::i18n::lock_language();
        crate::i18n::set_language("en");
        assert_eq!(
            plain_error("error sending request for url (https://api.example)"),
            t("errors.cause.offline")
        );
        assert_eq!(plain_error("HTTP status 404"), t("errors.cause.notFound"));
        assert_eq!(plain_error("os error 21"), "Os error 21.");
        assert_eq!(plain_error("bad thing"), "Bad thing.");
    }

    #[test]
    fn keeps_unreadable_dates_as_they_are() {
        assert_eq!(date(""), "");
        assert_eq!(date("soon"), "soon");
        assert_eq!(date_time("soon"), "soon");
        assert!(date("2024-03-05T18:42:11Z").contains("2024"));
    }
}
