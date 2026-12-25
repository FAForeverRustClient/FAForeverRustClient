//! The game constants the database's values depend on, read out of the Lua
//! files that hold them. A constant that is not found where it is expected
//! keeps the value the game has had since 3841, so a rearranged file costs
//! precision in one line and not the whole page.

use std::collections::BTreeMap;

use crate::protocol::blueprint::{parse_blueprint, LuaKey, LuaTable, LuaValue};

/// What a transport can have on board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cargo {
    Tech1,
    Tech2,
    Tech3,
    SupportCommander,
    Commander,
    Experimental,
}

/// The branches of the game's script that give each its speed reduction.
const CARGO: [(Cargo, &str, f64); 6] = [
    (Cargo::Tech1, "if isLand and isTech1 then", 0.15),
    (Cargo::Tech2, "if isLand and isTech2 then", 0.3),
    (Cargo::Tech3, "if isLand and isTech3 then", 0.6),
    (Cargo::SupportCommander, "if isSACU then", 1.0),
    (Cargo::Commander, "if isACU then", 1.0),
    (
        Cargo::Experimental,
        "if isLand and isExperimental then",
        1.0,
    ),
];

#[derive(Debug, Clone, PartialEq)]
pub struct GameConstants {
    /// The installed game version, `"3841"`; empty when it is not known.
    pub version: String,
    /// The share of a hit on one shield that reaches those overlapping it.
    pub shield_overspill: f64,
    pub shield_recharge_time: f64,
    /// Energy per point of overcharge damage.
    pub overcharge_energy: f64,
    /// Mass to destroy per level, as a share of the unit's own cost.
    pub veterancy_multipliers: BTreeMap<String, f64>,
    /// Regeneration per level: T1, T2, T3 and commander, support commander,
    /// experimental.
    pub veterancy_regeneration: Vec<Vec<f64>>,
    /// The share of its mass a wreck keeps, by tech level.
    pub wreckage_shares: [f64; 4],
    pub wreckage_in_water: f64,
    /// How much speed a transport loses per unit on board.
    pub cargo: Vec<(Cargo, f64)>,
}

impl Default for GameConstants {
    fn default() -> Self {
        Self {
            version: String::new(),
            shield_overspill: 0.15,
            shield_recharge_time: 5.0,
            overcharge_energy: 6.0,
            veterancy_multipliers: [
                ("TECH1", 2.0),
                ("TECH2", 1.5),
                ("TECH3", 1.25),
                ("SUBCOMMANDER", 2.0),
                ("EXPERIMENTAL", 2.0),
                ("COMMAND", 2.0),
            ]
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
            veterancy_regeneration: [1.0, 3.0, 6.0, 9.0, 25.0]
                .into_iter()
                .map(|step| (1..=5).map(|level| step * f64::from(level)).collect())
                .collect(),
            wreckage_shares: [0.9, 0.8, 0.7, 0.6],
            wreckage_in_water: 0.6,
            cargo: CARGO
                .iter()
                .map(|(cargo, _, loss)| (*cargo, *loss))
                .collect(),
        }
    }
}

/// The Lua files, as text, that hold the constants.
#[derive(Debug, Clone, Default)]
pub struct ConstantSources {
    /// `lua/version.lua`
    pub version: String,
    /// `lua/shield.lua`
    pub shield: String,
    /// `lua/shared/overcharge.lua`
    pub overcharge: String,
    /// `lua/system/blueprints-units.lua`
    pub blueprints: String,
    /// `lua/defaultcomponents.lua`
    pub components: String,
    /// `lua/sim/Unit.lua`
    pub unit: String,
}

impl GameConstants {
    pub fn read(sources: &ConstantSources) -> Self {
        let mut constants = Self::default();
        if let Some(version) = after(&sources.version, "local Version")
            .and_then(|rest| rest.trim_start().strip_prefix('='))
        {
            constants.version = version
                .chars()
                .skip_while(|letter| !letter.is_ascii_digit() && *letter != '\n')
                .take_while(char::is_ascii_digit)
                .collect();
        }
        let set = |target: &mut f64, found: Option<f64>| {
            if let Some(found) = found {
                *target = found;
            }
        };
        set(
            &mut constants.shield_overspill,
            number_after(&sources.shield, "spec.ShieldSpillOverDamageMod or"),
        );
        set(
            &mut constants.shield_recharge_time,
            number_after(&sources.shield, "spec.ShieldRechargeTime or"),
        );
        set(
            &mut constants.overcharge_energy,
            number_after(&sources.overcharge, "local energyRatio ="),
        );
        if let Some(table) = table_after(&sources.blueprints, "local TechToVetMultipliers =") {
            for (key, value) in table.entries() {
                if let (LuaKey::Name(name), Some(value)) = (key, value.as_number()) {
                    constants.veterancy_multipliers.insert(name.clone(), value);
                }
            }
        }
        if let Some(table) = table_after(&sources.components, "local VeterancyRegenBuffs =") {
            let rows: Vec<Vec<f64>> = table
                .sequence()
                .filter_map(LuaValue::as_table)
                .map(|row| row.sequence().filter_map(LuaValue::as_number).collect())
                .collect();
            if rows.len() == constants.veterancy_regeneration.len() {
                constants.veterancy_regeneration = rows;
            }
        }
        for (share, tech) in constants.wreckage_shares.iter_mut().zip([
            "tech_category == 'TECH1'",
            "tech_category == 'TECH2'",
            "tech_category == 'TECH3'",
            "tech_category == 'EXPERIMENTAL'",
        ]) {
            set(
                share,
                after(&sources.unit, tech).and_then(|rest| number_after(rest, "mass_tech_mult =")),
            );
        }
        set(
            &mut constants.wreckage_in_water,
            after(&sources.unit, "if layer == 'Water' or layer == 'Sub'")
                .and_then(|rest| number_after(rest, "mass = mass *")),
        );
        if let Some(branches) = after(
            &sources.blueprints,
            "unit.Physics.TransportSpeedReduction then",
        ) {
            for ((_, branch, _), (_, loss)) in CARGO.iter().zip(&mut constants.cargo) {
                set(
                    loss,
                    after(branches, branch).and_then(|rest| {
                        number_after(rest, "unit.Physics.TransportSpeedReduction =")
                    }),
                );
            }
        }
        constants
    }

    pub(super) fn wreckage_share(&self, tech: u8) -> f64 {
        self.wreckage_shares[usize::from(tech.clamp(1, 4) - 1)]
    }
}

pub(super) fn after<'a>(text: &'a str, marker: &str) -> Option<&'a str> {
    text.find(marker)
        .map(|position| &text[position + marker.len()..])
}

/// The number written right after `marker`.
pub(super) fn number_after(text: &str, marker: &str) -> Option<f64> {
    let rest = after(text, marker)?.trim_start();
    let end = rest
        .find(|letter: char| !letter.is_ascii_digit() && letter != '.')
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// The table constructor written right after `marker`.
fn table_after(text: &str, marker: &str) -> Option<LuaTable> {
    let rest = after(text, marker)?.trim_start();
    let mut depth = 0usize;
    let end = rest.char_indices().find_map(|(index, letter)| {
        match letter {
            '{' => depth += 1,
            '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index + 1);
                }
            }
            _ => {}
        }
        None
    })?;
    parse_blueprint(&format!("ConstantBlueprint {}", &rest[..end])).ok()
}
