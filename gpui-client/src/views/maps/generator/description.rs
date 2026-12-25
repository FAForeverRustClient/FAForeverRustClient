//! A generated map's description as rows, as the web's
//! `shared/generatedMapDescription.ts`: the generator writes its settings as
//! `key: value` lines with the escapes left in, each one up to twice, and
//! `null` where it had nothing to say.

use super::presentation::{format_map_size, format_symmetry, title_case};
use crate::i18n::t;

#[derive(Clone, Copy)]
enum Shape {
    Words,
    Verbatim,
    Size,
    Teams,
    Symmetry,
}

/// The settings with a label, in the order their rows appear.
const KNOWN: [(&str, &str, Shape); 17] = [
    ("mapsize", "maps.generate.mapSize", Shape::Size),
    ("spawns", "maps.generate.spawns", Shape::Verbatim),
    ("numteams", "maps.generate.teams", Shape::Teams),
    ("style", "maps.generate.styleOfGame", Shape::Words),
    ("terrainstyle", "maps.generate.terrain", Shape::Words),
    ("biome", "maps.generate.biome", Shape::Words),
    ("texturestyle", "maps.generate.texture", Shape::Words),
    ("resourcestyle", "maps.generate.resources", Shape::Words),
    ("propstyle", "maps.generate.props", Shape::Words),
    (
        "reclaimdensity",
        "maps.generate.reclaimDensity",
        Shape::Verbatim,
    ),
    (
        "resourcedensity",
        "maps.generate.resourceDensity",
        Shape::Verbatim,
    ),
    ("symmetry", "maps.generate.symmetry", Shape::Symmetry),
    (
        "terrainsymmetry",
        "maps.generate.terrainSymmetry",
        Shape::Symmetry,
    ),
    (
        "teamsymmetry",
        "maps.generate.teamSymmetry",
        Shape::Symmetry,
    ),
    (
        "spawnsymmetry",
        "maps.generate.spawnSymmetry",
        Shape::Symmetry,
    ),
    (
        "generatorversion",
        "maps.generate.generatorVersion",
        Shape::Verbatim,
    ),
    ("seed", "maps.generate.seed", Shape::Verbatim),
];

/// Known settings a description needs before it counts as the generator's.
const ENOUGH: usize = 2;

struct Setting {
    key: String,
    raw_key: String,
    value: String,
}

/// The description as label and value, or nothing when it is ordinary text.
pub fn description_rows(description: &str) -> Vec<(String, String)> {
    let mut settings: Vec<Setting> = Vec::new();
    let lines = description.replace("\\r", "\n").replace("\\n", "\n");
    for line in lines.split(['\r', '\n']) {
        let Some((raw_key, value)) = line.split_once(':') else {
            continue;
        };
        for (raw_key, value) in expand(raw_key.trim(), value.trim()) {
            let key = canonical(raw_key);
            if key.is_empty() || says_nothing(value) {
                continue;
            }
            // The later line wins: the first `Style` is the one asked for,
            // the second the one used.
            match settings.iter_mut().find(|setting| setting.key == key) {
                Some(setting) => {
                    setting.raw_key = raw_key.into();
                    setting.value = value.into();
                }
                None => settings.push(Setting {
                    key,
                    raw_key: raw_key.into(),
                    value: value.into(),
                }),
            }
        }
    }
    let is_known = |setting: &Setting| KNOWN.iter().any(|(key, _, _)| *key == setting.key);
    if settings.iter().filter(|setting| is_known(setting)).count() < ENOUGH {
        return Vec::new();
    }
    KNOWN
        .iter()
        .filter_map(|(key, label, shape)| {
            let setting = settings.iter().find(|setting| setting.key == *key)?;
            Some((t(label), rendered(&setting.value, *shape)))
        })
        .chain(
            settings
                .iter()
                .filter(|setting| !is_known(setting))
                .map(|setting| (humanised(&setting.raw_key), setting.value.clone())),
        )
        .collect()
}

fn says_nothing(value: &str) -> bool {
    value.is_empty()
        || ["null", "none", "n/a"]
            .iter()
            .any(|nothing| value.eq_ignore_ascii_case(nothing))
}

/// One line as its settings: `SymmetrySettings[teamSymmetry=ZX, ...]` holds
/// several.
fn expand<'a>(raw_key: &'a str, value: &'a str) -> Vec<(&'a str, &'a str)> {
    let fields: Vec<_> = value
        .strip_suffix(']')
        .and_then(|record| record.split_once('['))
        .filter(|(name, _)| {
            name.starts_with(|c: char| c.is_ascii_alphabetic())
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        })
        .into_iter()
        .flat_map(|(_, fields)| fields.split(','))
        .filter_map(|field| field.split_once('='))
        .map(|(key, value)| (key.trim(), value.trim()))
        .filter(|(key, value)| !key.is_empty() && !value.is_empty())
        .collect();
    if fields.is_empty() {
        vec![(raw_key, value)]
    } else {
        fields
    }
}

/// `Terrain Symmetry` and `terrainSymmetry` are one setting.
fn canonical(raw_key: &str) -> String {
    let key: String = raw_key
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    match key.as_str() {
        "biomename" => "biome".into(),
        "mexdensity" => "resourcedensity".into(),
        _ => key,
    }
}

fn rendered(value: &str, shape: Shape) -> String {
    match shape {
        Shape::Words => title_case(value),
        Shape::Symmetry => format_symmetry(value),
        Shape::Teams if value == "0" => t("maps.generate.asymmetric"),
        Shape::Size => match value.parse::<u32>() {
            Ok(units) if units > 0 => format_map_size(units),
            _ => value.into(),
        },
        Shape::Teams | Shape::Verbatim => value.into(),
    }
}

/// A key the client has no label for: `blockSize` reads "Block size".
fn humanised(raw_key: &str) -> String {
    let mut spaced = String::new();
    let mut previous = ' ';
    for c in raw_key.chars() {
        if c.is_ascii_uppercase() && (previous.is_ascii_lowercase() || previous.is_ascii_digit()) {
            spaced.push(' ');
        }
        spaced.push(if c == '_' || c == '-' { ' ' } else { c });
        previous = c;
    }
    let words = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    title_case(&words)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::rust_2021::test;

    /// The same real description as the web test's.
    const REAL: &str = "Seed: -2207507018540207222\\r\\nSeed: -2207507018540207222\\r\\nSpawns: 12\\r\\nMap Size: 1024\\r\\nNum Teams: 2\\r\\nTerrain Symmetry: null\\r\\nStyle: null\\r\\nStyle: FRACTAL_LAND\\r\\nSymmetry Settings: SymmetrySettings[terrainSymmetry=ZX, teamSymmetry=ZX, spawnSymmetry=ZX]\\r\\nBiome: CRYSTALLINE\\r\\nTerrainStyle: FRACTAL_LAND\\r\\nResourceStyle: BASIC\\r\\nPropStyle: NEUTRAL_CIV\\r\\n";

    #[test]
    fn a_generated_map_s_description_reads_as_the_web_s_rows() {
        let expected = [
            ("maps.generate.mapSize", "20 km (1024×1024)"),
            ("maps.generate.spawns", "12"),
            ("maps.generate.teams", "2"),
            ("maps.generate.styleOfGame", "Fractal land"),
            ("maps.generate.terrain", "Fractal land"),
            ("maps.generate.biome", "Crystalline"),
            ("maps.generate.resources", "Basic"),
            ("maps.generate.props", "Neutral civ"),
            ("maps.generate.terrainSymmetry", "ZX"),
            ("maps.generate.teamSymmetry", "ZX"),
            ("maps.generate.spawnSymmetry", "ZX"),
            ("maps.generate.seed", "-2207507018540207222"),
        ]
        .map(|(label, value)| (t(label), value.to_string()));
        assert_eq!(description_rows(REAL), expected);
    }

    #[test]
    fn unknown_settings_follow_and_ordinary_text_has_no_rows() {
        let rows = description_rows("Spawns: 4\nblockSize: 8\nNum Teams: 0");
        assert_eq!(rows[1].1, t("maps.generate.asymmetric"));
        assert_eq!(rows[2], ("Block size".into(), "8".into()));
        assert!(description_rows("A balanced battleground for 4 players.").is_empty());
        assert!(description_rows("Style: aggressive").is_empty());
    }
}
