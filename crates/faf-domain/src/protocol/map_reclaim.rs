//! What there is to reclaim on a map at the start: every prop's mass and
//! energy, from its blueprint, added up and binned over the map, and the
//! wrecks the map's save file places.
//!
//! A prop's value is its blueprint's `Economy.ReclaimMassMax` and
//! `ReclaimEnergyMax`, the amount an engineer gets for reclaiming it whole.
//! Props whose blueprint is not found (a map shipping its own) count as
//! props without a value, and the caller says how many there were.

use super::blueprint::LuaTable;
use super::scmap::ScmapProp;

/// The value of one prop blueprint.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PropValue {
    pub mass: f32,
    pub energy: f32,
}

/// A prop blueprint's reclaim value.
pub fn prop_value(blueprint: &LuaTable) -> PropValue {
    let number = |key: &str| {
        blueprint
            .number(&["Economy", key])
            .filter(|value| value.is_finite() && *value > 0.0)
            .unwrap_or(0.0) as f32
    };
    PropValue {
        mass: number("ReclaimMassMax"),
        energy: number("ReclaimEnergyMax"),
    }
}

/// How a prop's blueprint path is looked up: lower case, forward slashes, no
/// leading slash. `/env/Evergreen/Props/Trees/Pine06_s1_prop.bp` and the
/// archive's `env/evergreen/props/trees/pine06_s1_prop.bp` are one key.
pub fn prop_key(path: &str) -> String {
    path.replace('\\', "/")
        .trim_start_matches('/')
        .to_ascii_lowercase()
}

/// What a map has to reclaim when a game starts on it, in whole amounts.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MapReclaim {
    /// The trees and the rocks.
    pub props: PropValue,
    /// The units that start as wrecks.
    pub wrecks: PropValue,
}

/// A unit the map starts with as a wreck.
#[derive(Debug, Clone, PartialEq)]
pub struct Wreck {
    /// The unit's id in lower case, `uel0202`.
    pub unit: String,
    pub x: f32,
    pub z: f32,
}

/// The wrecks in a map's save file: every unit in an army's `WRECKAGE` group,
/// which the game places and destroys at once (`InitializeArmies` in
/// `lua/sim/ScenarioUtilities.lua`). A save file is generated and its layout does
/// not vary, so this reads it as text.
pub fn wrecks(save: &str) -> Vec<Wreck> {
    let mut found = Vec::new();
    let mut rest = save;
    while let Some(at) = rest.find("['WRECKAGE']") {
        rest = &rest[at..];
        let group = &rest[..group_end(rest)];
        rest = &rest[group.len()..];
        for unit in group.split("type = '").skip(1) {
            let Some((id, unit)) = unit.split_once('\'') else {
                continue;
            };
            let place = unit
                .split_once("Position = {")
                .and_then(|(_, place)| place.split_once('}'))
                .map_or("", |(place, _)| place);
            let mut place = place.split(',').map(|number| number.trim().parse::<f32>());
            if let (Some(Ok(x)), Some(Ok(_)), Some(Ok(z))) =
                (place.next(), place.next(), place.next())
            {
                found.push(Wreck {
                    unit: id.to_ascii_lowercase(),
                    x,
                    z,
                });
            }
        }
    }
    found
}

/// Where the first `{ ... }` of a text ends, or the text's end.
fn group_end(text: &str) -> usize {
    let mut depth = 0_usize;
    for (at, byte) in text.bytes().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' if depth <= 1 => return at + 1,
            b'}' => depth -= 1,
            _ => {}
        }
    }
    text.len()
}

/// What the wreck of a unit is worth, as `CreateWreckageProp` in the game's
/// `lua/sim/Unit.lua` has it: a share of its cost, less mass the higher its tech
/// is, and less of both in the water. Aircraft fall in, but don't count as there.
pub fn wreck_value(unit: &LuaTable, in_water: bool) -> PropValue {
    if unit.string(&["Wreckage", "Blueprint"]).is_none() {
        return PropValue::default();
    }
    let number = |names: [&str; 2]| unit.number(&names).unwrap_or(0.0).max(0.0) as f32;
    let is = |category: &str| {
        unit.table(&["Categories"]).is_some_and(|categories| {
            categories
                .sequence()
                .any(|value| value.as_str() == Some(category))
        })
    };
    let kept = if is("TECH2") {
        0.8
    } else if is("TECH3") {
        0.7
    } else if is("EXPERIMENTAL") {
        0.6
    } else {
        0.9
    };
    let sunk = if in_water && !is("AIR") { 0.6 } else { 1.0 };
    PropValue {
        mass: number(["Economy", "BuildCostMass"]) * number(["Wreckage", "MassMult"]) * kept * sunk,
        energy: number(["Economy", "BuildCostEnergy"]) * number(["Wreckage", "EnergyMult"]) * sunk,
    }
}

/// The map's reclaim, in total and binned.
#[derive(Debug, Clone, PartialEq)]
pub struct ReclaimSummary {
    pub mass: f64,
    pub energy: f64,
    /// Props on the map, and how many of them have a blueprint found.
    pub props: usize,
    pub valued: usize,
    /// Ogrids per side of one bin.
    pub bin: u32,
    pub columns: u32,
    pub rows: u32,
    /// Mass per bin, row by row.
    pub mass_bins: Vec<f32>,
}

/// Add up the props of a `width` by `height` map, binned `bin` ogrids a side.
pub fn summarize_reclaim(
    props: &[ScmapProp],
    width: u32,
    height: u32,
    bin: u32,
    value: impl Fn(&str) -> Option<PropValue>,
) -> ReclaimSummary {
    let bin = bin.max(1);
    let columns = width.div_ceil(bin).max(1);
    let rows = height.div_ceil(bin).max(1);
    let mut summary = ReclaimSummary {
        mass: 0.0,
        energy: 0.0,
        props: props.len(),
        valued: 0,
        bin,
        columns,
        rows,
        mass_bins: vec![0.0; (columns * rows) as usize],
    };
    for prop in props {
        let Some(worth) = value(&prop_key(&prop.blueprint)) else {
            continue;
        };
        summary.valued += 1;
        summary.mass += f64::from(worth.mass);
        summary.energy += f64::from(worth.energy);
        if !(prop.x.is_finite() && prop.z.is_finite()) || prop.x < 0.0 || prop.z < 0.0 {
            continue;
        }
        let (column, row) = (prop.x as u32 / bin, prop.z as u32 / bin);
        if column < columns && row < rows {
            summary.mass_bins[(row * columns + column) as usize] += worth.mass;
        }
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::super::blueprint::parse_blueprint;
    use super::*;

    fn prop(blueprint: &str, x: f32, z: f32) -> ScmapProp {
        ScmapProp {
            blueprint: blueprint.into(),
            x,
            z,
        }
    }

    #[test]
    fn a_prop_blueprint_is_worth_its_reclaim_maxima() {
        let rock = parse_blueprint(
            "PropBlueprint { Economy = { ReclaimEnergyMax = 0, ReclaimMassMax = 24, ReclaimTime = 9 } }",
        )
        .unwrap();
        assert_eq!(
            prop_value(&rock),
            PropValue {
                mass: 24.0,
                energy: 0.0
            }
        );
    }

    #[test]
    fn the_wrecks_are_the_units_in_the_wreckage_groups() {
        let save = "Armies = {
  ['ARMY_1'] = { ['Units'] = GROUP { Units = {
    ['INITIAL'] = GROUP { Units = { ['UNIT_1'] = { type = 'uel0001', Position = { 1.0, 2.0, 3.0 }, }, }, },
  }, }, },
  ['NEUTRAL_CIVILIAN'] = { ['Units'] = GROUP { Units = {
    ['WRECKAGE'] = GROUP { orders = '', Units = {
      ['UNIT_63'] = { type = 'URS0201', orders = '', Position = { 500.500000, 17.5, 12.25 }, },
      ['UNIT_64'] = { type = 'uel0202', Position = { 5.0, 20.0, 6.0 }, },
    }, },
    ['TOWN'] = GROUP { Units = { ['UNIT_9'] = { type = 'uec1101', Position = { 1, 2, 3 }, }, }, },
  }, }, },
}";
        let wreck = |unit: &str, x, z| Wreck {
            unit: unit.into(),
            x,
            z,
        };
        assert_eq!(
            wrecks(save),
            [wreck("urs0201", 500.5, 12.25), wreck("uel0202", 5.0, 6.0)]
        );
        assert_eq!(wrecks("['WRECKAGE'] = GROUP { cut off"), []);
    }

    #[test]
    fn a_wreck_is_worth_a_share_that_falls_with_its_tech_and_in_the_water() {
        let unit = |categories: &str, wreckage: &str| {
            parse_blueprint(&format!(
                "UnitBlueprint {{ Categories = {{ {categories} }}, Economy = {{ BuildCostEnergy = 500, BuildCostMass = 1000 }}, Wreckage = {{ {wreckage} }} }}"
            ))
            .unwrap()
        };
        let mass = |unit: &LuaTable, in_water| wreck_value(unit, in_water).mass.round();
        let left = "Blueprint = '/props/wreck.bp', EnergyMult = 0, MassMult = 0.9";
        let destroyer = unit("'NAVAL', 'TECH2'", left);
        assert_eq!(mass(&destroyer, false), 720.0);
        assert_eq!(mass(&destroyer, true), 432.0);
        assert_eq!(wreck_value(&destroyer, true).energy, 0.0);
        assert_eq!(mass(&unit("'LAND', 'TECH3'", left), false), 630.0);
        assert_eq!(mass(&unit("'AIR', 'TECH1'", left), true), 810.0);
        assert_eq!(mass(&unit("'EXPERIMENTAL'", left), false), 540.0);
        assert_eq!(mass(&unit("'LAND', 'TECH1'", "MassMult = 0.9"), false), 0.0);
    }

    #[test]
    fn props_add_up_and_fall_into_their_bins() {
        let props = [
            prop("/env/Evergreen/Props/Rocks/Rock01_prop.bp", 1.0, 1.0),
            prop("/env/Evergreen/Props/Rocks/Rock01_prop.bp", 20.0, 1.0),
            prop("/env/Evergreen/Props/Trees/Pine06_s1_prop.bp", 20.0, 3.0),
            prop("/maps/own/props/statue_prop.bp", 5.0, 5.0),
        ];
        let summary = summarize_reclaim(&props, 32, 16, 16, |key| match key {
            "env/evergreen/props/rocks/rock01_prop.bp" => Some(PropValue {
                mass: 10.0,
                energy: 0.0,
            }),
            "env/evergreen/props/trees/pine06_s1_prop.bp" => Some(PropValue {
                mass: 0.0,
                energy: 6.0,
            }),
            _ => None,
        });
        assert_eq!((summary.props, summary.valued), (4, 3));
        assert_eq!((summary.mass, summary.energy), (20.0, 6.0));
        assert_eq!((summary.columns, summary.rows), (2, 1));
        assert_eq!(summary.mass_bins, [10.0, 10.0]);
    }
}
