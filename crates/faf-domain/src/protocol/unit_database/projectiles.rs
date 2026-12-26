//! What a projectile adds to the weapon that fires it: the fragments it
//! splits into, its own health and cost, and the few effects that only its
//! script knows about.

use std::collections::HashMap;

use crate::protocol::blueprint::{LuaKey, LuaTable, LuaValue};
use crate::protocol::unit_history::without_localization;

use super::constants::after;
use super::strings;

/// When a projectile releases the ones it carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Split {
    EnteringWater,
    /// Shot down before it lands.
    Destroyed,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Projectile {
    pub fragments: f64,
    /// Lower-case file name of the fragment, which may split again.
    pub fragment: Option<String>,
    pub health: f64,
    pub description: Option<String>,
    pub mass: f64,
    pub energy: f64,
    pub build_time: f64,
    pub categories: Vec<String>,
    pub children: Option<u32>,
    pub child: Option<String>,
    pub split: Option<Split>,
    pub deflects_missiles: bool,
    /// Weapon values the game's developers note in the script for the unit
    /// database (`-- UnitDatabaseData: {...}`).
    pub noted: Vec<(String, LuaValue)>,
}

/// `/projectiles/TDFGauss01/TDFGauss01_proj.bp` → `tdfgauss01`.
pub fn projectile_key(path: &str) -> Option<String> {
    let file = path.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
    ["_proj.bp", "_script.lua"]
        .iter()
        .find_map(|suffix| file.strip_suffix(suffix))
        .map(str::to_owned)
}

impl Projectile {
    pub fn read(blueprint: &LuaTable) -> Self {
        let number = |path: &[&str]| blueprint.number(path).unwrap_or(0.0);
        Self {
            fragments: number(&["Physics", "Fragments"]),
            fragment: blueprint
                .string(&["Physics", "FragmentId"])
                .and_then(projectile_key),
            health: number(&["Defense", "Health"]),
            description: without_localization(blueprint.string(&["Description"])),
            mass: number(&["Economy", "BuildCostMass"]),
            energy: number(&["Economy", "BuildCostEnergy"]),
            build_time: number(&["Economy", "BuildTime"]),
            categories: strings(blueprint.table(&["Categories"])),
            ..Self::default()
        }
    }

    /// Add what the projectile's script says. `other` reads another script
    /// of the game by its path, which a note can take values from.
    pub fn read_script(&mut self, script: &str, other: &dyn Fn(&str) -> Option<String>) {
        self.children = assigned(script, "ChildCount").and_then(|rest| {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        });
        self.split = if after(script, "OnEnterWater").is_some_and(|rest| rest.contains("OnSplit")) {
            Some(Split::EnteringWater)
        } else {
            script
                .contains("CLOATacticalMissileProjectile")
                .then_some(Split::Destroyed)
        };
        let compact: String = script
            .chars()
            .filter(|letter| !letter.is_whitespace())
            .collect();
        self.deflects_missiles = compact.contains("ClassProjectile(AIMFlareProjectile)");
        self.child = assigned(script, "ChildProjectileBlueprint").and_then(|rest| {
            let quote = rest.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
            projectile_key(rest[1..].split(quote).next()?)
        });
        self.noted = noted_values(script, other).unwrap_or_default();
    }

    pub(super) fn has_cost(&self) -> bool {
        self.mass > 0.0 || self.energy > 0.0 || self.build_time > 0.0
    }
}

/// The text after `name =`, for the first place that assigns it.
fn assigned<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = text;
    loop {
        rest = after(rest, name)?;
        if let Some(value) = rest.trim_start().strip_prefix('=') {
            return Some(value.trim_start());
        }
    }
}

/// How many pieces a shell is in the end, its fragments' fragments included.
pub(super) fn fragment_count(first: &Projectile, all: &HashMap<String, Projectile>) -> f64 {
    let mut count = first.fragments;
    let mut next = first.fragment.as_deref();
    // The chains are two long; the bound only stops one that names itself.
    for _ in 0..8 {
        let Some(piece) = next
            .and_then(|key| all.get(key))
            .filter(|piece| piece.fragments > 0.0)
        else {
            break;
        };
        count *= piece.fragments;
        next = piece.fragment.as_deref();
    }
    count
}

/// `-- UnitDatabaseData: {"files": [...], "tooltip": "... ${Name} ..."}`:
/// weapon values as JSON, where `${Name}` is a constant at the top of the
/// script or of one of the files named.
fn noted_values(
    script: &str,
    other: &dyn Fn(&str) -> Option<String>,
) -> Option<Vec<(String, LuaValue)>> {
    let json = script.lines().find_map(|line| {
        line.trim()
            .strip_prefix("--")?
            .trim_start()
            .strip_prefix("UnitDatabaseData:")
    })?;
    let serde_json::Value::Object(note) = serde_json::from_str(json.trim()).ok()? else {
        return None;
    };
    let mut constants = top_level_constants(script);
    for file in note.get("files").and_then(|files| files.as_array())? {
        if let Some(text) = file.as_str().and_then(other) {
            constants.extend(top_level_constants(&text));
        }
    }
    let mut values = Vec::new();
    for (key, value) in &note {
        let value = match value {
            _ if key == "files" => continue,
            serde_json::Value::Number(number) => LuaValue::Number(number.as_f64()?),
            serde_json::Value::Bool(flag) => LuaValue::Bool(*flag),
            serde_json::Value::String(text) => filled_in(text, &constants)?,
            _ => continue,
        };
        // A time noted in simulation ticks is a tenth of it in seconds.
        match (key.strip_suffix("Ticks"), &value) {
            (Some(name), LuaValue::Number(ticks)) => {
                values.push((name.to_owned(), LuaValue::Number(ticks / 10.0)));
            }
            _ => values.push((key.clone(), value)),
        }
    }
    Some(values)
}

fn top_level_constants(script: &str) -> HashMap<String, String> {
    script
        .lines()
        .filter_map(|line| {
            let (name, value) = line.strip_prefix("local ")?.split_once('=')?;
            let value = value.split("--").next()?.trim();
            let literal = value.parse::<f64>().is_ok()
                || matches!(value, "true" | "false")
                || value.starts_with(['"', '\'']);
            literal.then(|| {
                (
                    name.trim().to_owned(),
                    value.trim_matches(['"', '\'']).to_owned(),
                )
            })
        })
        .collect()
}

/// `text` with its placeholders replaced, as a number if it was nothing else.
/// `None` when a constant is missing: half a sentence helps nobody.
fn filled_in(text: &str, constants: &HashMap<String, String>) -> Option<LuaValue> {
    let mut result = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        result.push_str(&rest[..start]);
        let (name, tail) = rest[start + 2..].split_once('}')?;
        result.push_str(constants.get(name)?);
        rest = tail;
    }
    let only_a_constant = result.is_empty() && rest.is_empty() && !text.is_empty();
    result.push_str(rest);
    let whole = text.starts_with("${") && text.find('}') == Some(text.len() - 1);
    if whole || only_a_constant {
        if let Ok(number) = result.parse() {
            return Some(LuaValue::Number(number));
        }
    }
    Some(LuaValue::String(result))
}

pub(super) fn overlay(weapon: &LuaTable, noted: &[(String, LuaValue)]) -> LuaTable {
    let mut result = weapon.clone();
    for (name, value) in noted {
        result.set(LuaKey::Name(name.clone()), value.clone());
    }
    result
}
