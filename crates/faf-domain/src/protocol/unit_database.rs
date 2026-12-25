//! The unit database: every unit of the installed game with the values a
//! player looks up and compares.
//!
//! The features, the grouping and the calculations follow the FAF unit
//! database (`unitdb.faforever.com`, FAForever/etfreeman-db, MIT; see
//! `THIRD_PARTY_NOTICES.md`). The values do not come from it: `infra` reads
//! the blueprints and the few Lua files that hold a game constant from the
//! game on this machine, so the numbers are those of the installed version.
//!
//! - [`weapons`] works out what a weapon does per firing cycle.
//! - [`catalogue`] sorts units into sections and types, and searches them.
//! - [`formula`] evaluates the statistics a player defines.
//! - [`projectiles`] reads what a weapon's projectile adds.

pub mod catalogue;
pub mod constants;
pub mod formula;
pub mod projectiles;
pub mod weapons;

use std::collections::HashMap;

use super::blueprint::{LuaKey, LuaTable, LuaValue};
use super::unit_history::without_localization;
pub use constants::{Cargo, GameConstants};
pub use projectiles::Projectile;
pub use weapons::{Weapon, WeaponGroup};

/// Categories that mark a unit no player builds.
const UNLISTED_CATEGORIES: [&str; 7] = [
    "OPERATION",
    "CIVILIAN",
    "CIVILLIAN",
    "INSIGNIFICANTUNIT",
    "UNTARGETABLE",
    "UNSELECTABLE",
    "TELEPORTBEACON",
];
/// Units without one of those categories that no player builds either.
const UNLISTED_UNITS: [&str; 9] = [
    "SRL0310", "XRB2309", "URB3103", "UEB5204", "URB5204", "UAB5204", "UXL0021", "UEB5208",
    "ZXA0002",
];
/// The satellite, which carries one of those categories and is built.
const LISTED_UNITS: [&str; 1] = ["XEA0002"];

/// The blueprint sections kept for the page and for a player's own formulas.
/// Weapons are read into [`Weapon`] instead, and the rest of a blueprint
/// (bones, sounds, effects) is most of its size and nothing shown.
const KEPT_SECTIONS: [&str; 9] = [
    "Defense",
    "Economy",
    "Intel",
    "Physics",
    "Air",
    "Transport",
    "Wreckage",
    "Enhancements",
    "SplitDamage",
];
const KEPT_VALUES: [&str; 6] = [
    "VeteranMassMult",
    "VeteranHealingMult",
    "VeteranMass",
    "SizeZ",
    "SizeY",
    "CollisionOffsetY",
];

/// The four things a unit can be filtered by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UnitClass {
    Base,
    Land,
    Air,
    Naval,
}

impl UnitClass {
    pub const ALL: [UnitClass; 4] = [Self::Base, Self::Land, Self::Air, Self::Naval];

    pub fn name(self) -> &'static str {
        match self {
            Self::Base => "Base",
            Self::Land => "Land",
            Self::Air => "Air",
            Self::Naval => "Naval",
        }
    }

    fn of(categories: &[String]) -> Option<Self> {
        let has = |name: &str| categories.iter().any(|category| category == name);
        if has("MOBILE") {
            return Some(if has("AIR") {
                Self::Air
            } else if has("NAVAL") {
                Self::Naval
            } else {
                Self::Land
            });
        }
        has("STRUCTURE").then_some(Self::Base)
    }
}

/// One unit of the database.
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    /// Upper-case blueprint id, e.g. `UEL0201`.
    pub id: String,
    pub name: Option<String>,
    pub description: String,
    /// Lower case: `uef`, `cybran`, `aeon`, `seraphim`.
    pub faction: String,
    pub class: Option<UnitClass>,
    /// 1 to 3, or 4 for an experimental. A commander, which has no tech
    /// level of its own, is listed with the first.
    pub tech: u8,
    /// Whether the blueprint names a tech level.
    pub has_tech: bool,
    pub strategic_icon: String,
    /// Where the unit stands: `land`, `amph`, `sea` or `air`.
    pub layer: String,
    pub categories: Vec<String>,
    pub abilities: Vec<String>,
    /// The row it shares with its counterparts, e.g. `T1 Land Scout`.
    pub kind: String,
    pub section: catalogue::Section,
    pub sort_order: i64,
    pub weapons: Vec<WeaponGroup>,
    /// Whether anything it fires can earn it veterancy.
    pub can_be_veteran: bool,
    /// What its silo weapons build.
    pub ammunition: Vec<Ammunition>,
    /// The kept sections of the blueprint.
    pub values: LuaTable,
}

/// A missile a unit builds before it can fire it.
#[derive(Debug, Clone, PartialEq)]
pub struct Ammunition {
    pub name: String,
    pub mass: f64,
    pub energy: f64,
    pub build_time: f64,
}

impl Unit {
    pub fn number(&self, path: &[&str]) -> Option<f64> {
        self.values.number(path)
    }

    /// A number the game reads as "none" when it is 0.
    pub fn positive(&self, path: &[&str]) -> Option<f64> {
        self.number(path).filter(|value| *value != 0.0)
    }

    pub fn has_category(&self, name: &str) -> bool {
        self.categories.iter().any(|category| category == name)
    }

    /// "T2", "EXP", or nothing for a commander.
    pub fn tech_label(&self) -> &'static str {
        match (self.has_tech, self.tech) {
            (false, _) => "",
            (_, 4) => "EXP",
            (_, 3) => "T3",
            (_, 2) => "T2",
            _ => "T1",
        }
    }

    /// "Pillar: T2 Heavy Tank".
    pub fn full_name(&self) -> String {
        let line = self.subtitle();
        match &self.name {
            Some(name) => format!("{name}: {line}"),
            None => line,
        }
    }

    /// "T2 Heavy Tank"; an experimental says so in its description.
    pub fn subtitle(&self) -> String {
        match self.tech_label() {
            "" | "EXP" => self.description.clone(),
            tech => format!("{tech} {}", self.description),
        }
    }

    pub fn max_health(&self) -> f64 {
        self.number(&["Defense", "Health"])
            .or_else(|| self.number(&["Defense", "MaxHealth"]))
            .unwrap_or(0.0)
    }

    pub fn shield(&self) -> Option<&LuaTable> {
        self.values
            .table(&["Defense", "Shield"])
            .filter(|shield| shield.number(&["ShieldMaxHealth"]).unwrap_or(0.0) > 0.0)
    }

    pub fn shows_headquarters(&self) -> bool {
        self.description.ends_with("HQ")
    }
}

/// Every unit of the installed game.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UnitDatabase {
    pub constants: GameConstants,
    pub units: Vec<Unit>,
}

impl UnitDatabase {
    pub fn unit(&self, id: &str) -> Option<&Unit> {
        self.units.iter().find(|unit| unit.id == id)
    }
}

/// Read one unit, or `None` for one no player builds. `script` is the unit's
/// own Lua file, which only a unit with a scripted stun needs.
pub fn read_unit(
    id: &str,
    blueprint: &LuaTable,
    script: Option<&str>,
    projectiles: &HashMap<String, Projectile>,
) -> Option<Unit> {
    let id = id.to_ascii_uppercase();
    let categories = strings(blueprint.table(&["Categories"]));
    let unlisted = UNLISTED_UNITS.contains(&id.as_str())
        || categories
            .iter()
            .any(|category| UNLISTED_CATEGORIES.contains(&category.as_str()));
    if unlisted && !LISTED_UNITS.contains(&id.as_str()) {
        return None;
    }
    let faction = blueprint
        .string(&["General", "FactionName"])?
        .to_ascii_lowercase();
    let has = |name: &str| categories.iter().any(|category| category == name);
    let tech = [
        ("TECH1", 1),
        ("TECH2", 2),
        ("TECH3", 3),
        ("EXPERIMENTAL", 4),
    ]
    .into_iter()
    .find_map(|(name, level)| has(name).then_some(level));
    let description = without_localization(blueprint.string(&["Description"])).unwrap_or_default();

    let mut abilities: Vec<String> = strings(blueprint.table(&["Display", "Abilities"]))
        .iter()
        .filter_map(|ability| without_localization(Some(ability)))
        .collect();
    // Two things worth knowing that the blueprint says elsewhere.
    let mut added = Vec::new();
    if has("SNIPEMODE") && !abilities.iter().any(|ability| ability == "Snipemode") {
        added.push("Snipemode".to_owned());
    }
    if blueprint.flag(&["Transport", "CanFireFromTransport"]) {
        added.push("Fires from transport".to_owned());
    }
    abilities.splice(0..0, added);

    let mut values = LuaTable::default();
    for section in KEPT_SECTIONS.iter().chain(&KEPT_VALUES) {
        if let Some(value) = blueprint.get(section) {
            values.set(LuaKey::Name((*section).to_owned()), value.clone());
        }
    }
    if has("NAVAL") && values.get("Wreckage").is_none() {
        // What the game gives a ship whose blueprint has none.
        let mut wreckage = LuaTable::default();
        set_number(&mut wreckage, "MassMult", 0.9);
        set_number(&mut wreckage, "HealthMult", 0.9);
        values.set(LuaKey::Name("Wreckage".into()), LuaValue::Table(wreckage));
    }
    if id == "XRB2308" {
        // It sinks to its depth by script, so the blueprint does not have it.
        let mut physics = values.table(&["Physics"]).cloned().unwrap_or_default();
        set_number(&mut physics, "MaxHitboxDepth", 1.635);
        values.set(LuaKey::Name("Physics".into()), LuaValue::Table(physics));
    }

    let (kind, section) = catalogue::kind_and_section(&id, tech.unwrap_or(1), &description);
    let sort_order = catalogue::unit_order(&id, &kind, has("CRABEGG"));
    let weapons = weapons::read_weapons(&id, blueprint, script, projectiles);
    let can_be_veteran = weapons.iter().any(|weapon| {
        !weapon.fires_on_death
            && !matches!(weapon.category.as_str(), "Kamikaze" | "Death")
            && weapon.label != "DeathWeapon"
            && (weapon.damage != 0.0 || weapon.nuke.is_some())
    });
    let ammunition = weapons
        .iter()
        .filter_map(|weapon| weapon.ammunition.clone())
        .collect();

    Some(Unit {
        name: without_localization(blueprint.string(&["General", "UnitName"])),
        class: UnitClass::of(&categories),
        tech: tech.unwrap_or(1),
        has_tech: tech.is_some(),
        strategic_icon: blueprint
            .string(&["StrategicIconName"])
            .unwrap_or_default()
            .to_ascii_lowercase(),
        layer: blueprint
            .string(&["General", "Icon"])
            .unwrap_or_default()
            .to_ascii_lowercase(),
        id,
        description,
        faction,
        categories,
        abilities,
        kind,
        section,
        sort_order,
        weapons: weapons::grouped(weapons),
        can_be_veteran,
        ammunition,
        values,
    })
}

pub(crate) fn strings(table: Option<&LuaTable>) -> Vec<String> {
    table
        .map(|table| {
            table
                .sequence()
                .filter_map(LuaValue::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn set_number(table: &mut LuaTable, name: &str, value: f64) {
    table.set(LuaKey::Name(name.to_owned()), LuaValue::Number(value));
}

/// One upgrade a commander can carry.
#[derive(Debug, Clone, PartialEq)]
pub struct Enhancement<'a> {
    pub name: String,
    /// `RCH`, `Back` or `LCH`.
    pub slot: &'a str,
    /// Whether another upgrade builds on this one, which then follows it.
    pub leads_on: bool,
    pub values: &'a LuaTable,
}

impl Unit {
    /// What a transport can carry, and the speed each costs it.
    pub fn slowed_by(&self, constants: &GameConstants) -> Vec<(Cargo, f64)> {
        const SLOTS: [&str; 3] = ["SlotsSmall", "SlotsMedium", "SlotsLarge"];
        if !self.has_category("TRANSPORTATION") {
            return Vec::new();
        }
        let slots = |name: &str| self.number(&["Transport", name]);
        // One that does not count its slots takes whatever fits.
        let counted = SLOTS.iter().any(|name| slots(name).is_some());
        let room = |name: &str| !counted || slots(name).is_some_and(|count| count > 0.);
        constants
            .cargo
            .iter()
            .copied()
            .filter(|(cargo, _)| match cargo {
                Cargo::Tech1 => room("SlotsSmall"),
                Cargo::Tech2 => room("SlotsMedium"),
                Cargo::Tech3 | Cargo::SupportCommander => room("SlotsLarge"),
                Cargo::Commander => self.has_category("CANTRANSPORTCOMMANDER"),
                Cargo::Experimental => !counted,
            })
            .collect()
    }

    /// The unit's upgrades, each followed by the ones that need it.
    pub fn enhancements(&self) -> Vec<Enhancement<'_>> {
        let Some(table) = self.values.table(&["Enhancements"]) else {
            return Vec::new();
        };
        let entries: Vec<(&str, &LuaTable, String)> = table
            .entries()
            .filter_map(|(key, value)| {
                let (LuaKey::Name(key), Some(values)) = (key, value.as_table()) else {
                    return None;
                };
                if values.get("RemoveEnhancements").is_some() {
                    return None;
                }
                let name = without_localization(values.string(&["Name"]))?;
                Some((key.as_str(), values, name))
            })
            .collect();
        let needs = |values: &LuaTable| {
            values
                .string(&["Prerequisite"])
                .and_then(|wanted| entries.iter().position(|(key, ..)| *key == wanted))
        };
        let mut order = Vec::with_capacity(entries.len());
        let mut pending: Vec<usize> = (0..entries.len())
            .rev()
            .filter(|index| needs(entries[*index].1).is_none())
            .collect();
        while let Some(index) = pending.pop() {
            if order.contains(&index) {
                continue;
            }
            order.push(index);
            pending.extend(
                (0..entries.len())
                    .rev()
                    .filter(|child| needs(entries[*child].1) == Some(index)),
            );
        }
        order
            .into_iter()
            .map(|index| {
                let (_, values, name) = &entries[index];
                Enhancement {
                    name: name.clone(),
                    slot: values.string(&["Slot"]).unwrap_or_default(),
                    leads_on: entries.iter().any(|entry| needs(entry.1) == Some(index)),
                    values,
                }
            })
            .collect()
    }
}

/// What a unit gains per veterancy level.
#[derive(Debug, Clone, PartialEq)]
pub struct Veterancy {
    /// Health added, and healed, per level.
    pub health: f64,
    /// An upgrade changes the unit's health, so the gain is a share of it.
    pub health_varies: bool,
    pub regeneration: f64,
    /// Mass to destroy per level, where every level asks for the same.
    pub mass: Option<f64>,
    /// Health healed at each level, where the blueprint lists it.
    pub healed: Vec<f64>,
    /// Mass to destroy at each level, where the blueprint lists it.
    pub masses: Vec<f64>,
}

/// What a wreck is worth.
#[derive(Debug, Clone, PartialEq)]
pub struct Wreckage {
    pub mass: Option<f64>,
    pub mass_in_water: Option<f64>,
    pub health: f64,
}

impl Unit {
    fn rank(&self) -> &'static str {
        if self.has_category("COMMAND") {
            "COMMAND"
        } else if self.has_category("SUBCOMMANDER") {
            "SUBCOMMANDER"
        } else {
            match self.tech {
                4 => "EXPERIMENTAL",
                3 => "TECH3",
                2 => "TECH2",
                _ => "TECH1",
            }
        }
    }

    pub fn veterancy_multiplier(&self, constants: &GameConstants) -> Option<f64> {
        self.number(&["VeteranMassMult"])
            .or_else(|| constants.veterancy_multipliers.get(self.rank()).copied())
    }

    pub fn veterancy(&self, constants: &GameConstants) -> Option<Veterancy> {
        if !self.can_be_veteran || self.values.get("Defense").is_none() {
            return None;
        }
        let row = match self.rank() {
            "SUBCOMMANDER" => 3,
            "COMMAND" => 2,
            "EXPERIMENTAL" => 4,
            _ => usize::from(self.tech - 1) + usize::from(self.has_category("NAVAL")),
        };
        let numbers = |name: &str| -> Vec<f64> {
            self.values
                .table(&[name])
                .map(|table| table.sequence().filter_map(LuaValue::as_number).collect())
                .unwrap_or_default()
        };
        let masses = numbers("VeteranMass");
        Some(Veterancy {
            health: (self.max_health() * 0.1).round(),
            health_varies: self
                .enhancements()
                .iter()
                .any(|upgrade| upgrade.values.number(&["NewHealth"]).unwrap_or(0.0) != 0.0),
            regeneration: constants
                .veterancy_regeneration
                .get(row)
                .and_then(|levels| levels.first())
                .copied()
                .unwrap_or(0.0),
            mass: self
                .veterancy_multiplier(constants)
                .filter(|_| masses.is_empty())
                .map(|share| share * self.positive(&["Economy", "BuildCostMass"]).unwrap_or(1.0)),
            healed: numbers("VeteranHealingMult")
                .into_iter()
                .map(|share| share * self.max_health())
                .collect(),
            masses,
        })
    }

    pub fn wreckage(&self, constants: &GameConstants) -> Option<Wreckage> {
        let health = self.positive(&["Wreckage", "HealthMult"])?;
        let mass = self.number(&["Economy", "BuildCostMass"]).unwrap_or(0.0)
            * self.number(&["Wreckage", "MassMult"]).unwrap_or(0.0)
            * constants.wreckage_share(self.tech);
        let on_water_only = self.layer == "sea";
        let on_land_only = self.layer == "land" && self.has_category("STRUCTURE");
        Some(Wreckage {
            mass: (!on_water_only).then_some(mass.round()),
            mass_in_water: (!on_land_only).then_some((mass * constants.wreckage_in_water).round()),
            health: (self.max_health() * health).round(),
        })
    }

    /// How far below the surface the unit can be hit, and whether shallow
    /// water makes that less. `None` for a unit that does not dive.
    pub fn hitbox_depth(&self) -> Option<(f64, bool)> {
        if !self.has_category("SUBMERSIBLE") {
            return None;
        }
        if let Some(depth) = self.positive(&["Physics", "MaxHitboxDepth"]) {
            return Some((depth, true));
        }
        let elevation = self
            .number(&["Physics", "Elevation"])
            .filter(|elevation| *elevation < 0.0)?;
        let depth = -(elevation
            + self.number(&["SizeY"])?
            + self.number(&["CollisionOffsetY"]).unwrap_or(0.0));
        Some(((depth * 1000.0).round() / 1000.0, false))
    }
}

#[cfg(test)]
mod tests;
