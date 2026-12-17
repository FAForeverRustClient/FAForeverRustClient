//! What a league division, a tier and a season are called, a port of
//! `ui/src/shared/leagueNames.ts`. The state carries identifiers (`bronze`,
//! `II`, `12`); naming them is the catalogue's job.

use gpui_kit::*;

use crate::i18n::{t, t_args};
use crate::theme::tokens;

/// A division's name: "Bronze", "Silber", ... A key this client has never
/// seen is shown capitalised; an empty one is a placement without a division.
pub fn division_label(division: &str) -> String {
    let key = division.trim().to_lowercase();
    if key.is_empty() {
        return t("leagues.division.none");
    }
    match key.as_str() {
        "bronze" | "silver" | "gold" | "diamond" | "master" | "grandmaster" => {
            t(&format!("leagues.division.{key}"))
        }
        _ => capitalised(&key),
    }
}

/// A tier's name, division then subdivision: "Bronze II".
pub fn tier_label(division: &str, subdivision: &str) -> String {
    let numeral = subdivision.trim();
    let name = division_label(division);
    if numeral.is_empty() {
        name
    } else {
        t_args(
            "leagues.tier",
            &[("division", &name), ("subdivision", numeral)],
        )
    }
}

/// What a season is called: "Season 12".
pub fn season_label(season_number: i32) -> String {
    t_args("leagues.season", &[("number", &season_number.to_string())])
}

/// Whether a division is the top one, which the distribution chart labels by
/// its abbreviation.
pub fn is_grandmaster(division: &str) -> bool {
    division.trim().eq_ignore_ascii_case("grandmaster")
}

/// The division's colour token, the web client's `is-bronze` and siblings.
pub fn division_color(division: &str, cx: &App) -> Hsla {
    let colors = tokens(cx);
    match division.trim().to_lowercase().as_str() {
        key @ ("bronze" | "silver" | "gold" | "diamond" | "master" | "grandmaster") => {
            colors.color(&format!("league-{key}"))
        }
        _ => colors.muted,
    }
}

/// `master_of_arms` reads "Master Of Arms": separators become spaces and every
/// word starts with a capital.
fn capitalised(key: &str) -> String {
    let mut out = String::with_capacity(key.len());
    let mut word_start = true;
    let mut last_separator = false;
    for ch in key.chars() {
        if ch == '_' || ch == '-' {
            if !last_separator {
                out.push(' ');
            }
            last_separator = true;
            word_start = true;
            continue;
        }
        last_separator = false;
        if word_start && ch.is_alphanumeric() {
            out.extend(ch.to_uppercase());
        } else {
            out.push(ch);
        }
        word_start = !ch.is_alphanumeric();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    #[test]
    fn names_divisions_and_tiers() {
        let _guard = crate::i18n::lock_language();
        crate::i18n::set_language("en");
        assert_eq!(division_label("Bronze"), "Bronze");
        assert_eq!(division_label(""), "Placement");
        assert_eq!(division_label("master_of-arms"), "Master Of Arms");
        assert_eq!(tier_label("gold", "II"), "Gold II");
        assert_eq!(tier_label("grandmaster", ""), "Grandmaster");
        assert_eq!(season_label(12), "Season 12");
        assert!(is_grandmaster(" GrandMaster "));
    }
}
