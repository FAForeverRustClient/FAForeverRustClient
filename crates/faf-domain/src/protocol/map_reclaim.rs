//! What there is to reclaim on a map at the start: every prop's mass and
//! energy, from its blueprint, added up and binned over the map.
//!
//! A prop's value is its blueprint's `Economy.ReclaimMassMax` and
//! `ReclaimEnergyMax`, the amount an engineer gets for reclaiming it whole.
//! Props whose blueprint is not found (a map shipping its own) count as
//! props without a value, and the caller says how many there were.

use super::blueprint::{LuaTable, LuaValue};
use super::lua_lex::{balanced_delim, find_lua_keyword, skip_quoted_string, skip_ws_and_comments};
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

/// What a thing to reclaim is, to tell the mass of a battlefield from that of
/// a forest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReclaimKind {
    Wreck,
    Tree,
    Rock,
    Other,
}

/// A prop's kind by its [`prop_key`]: its folder and its name say it, the
/// blueprint does not.
pub fn prop_kind(key: &str) -> ReclaimKind {
    let path = key.split_once("/props/").map_or(key, |(_, path)| path);
    let has = |words: &[&str]| words.iter().any(|word| path.contains(word));
    if has(&["wreck"]) {
        ReclaimKind::Wreck
    } else if has(&["tree", "bush", "fern", "logs/"]) {
        ReclaimKind::Tree
    } else if has(&["rock", "crys", "stone", "boulder"]) {
        ReclaimKind::Rock
    } else {
        ReclaimKind::Other
    }
}

/// Something on the map at the start of a game, and what reclaiming it gives.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reclaimable {
    pub kind: ReclaimKind,
    /// In ogrids.
    pub x: f32,
    pub z: f32,
    pub value: PropValue,
}

/// A unit the map leaves as a wreck.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedWreck {
    /// The unit's blueprint id, lower case.
    pub unit: String,
    pub x: f32,
    pub z: f32,
}

/// What a unit's wreck gives on dry ground.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WreckValue {
    pub value: PropValue,
    /// Aircraft lose nothing by lying in water.
    pub air: bool,
}

/// What is left of a wreck's value under or on water.
const SUNKEN: f32 = 0.6;

impl WreckValue {
    pub fn at(self, in_water: bool) -> PropValue {
        let left = if in_water && !self.air { SUNKEN } else { 1. };
        PropValue {
            mass: self.value.mass * left,
            energy: self.value.energy * left,
        }
    }
}

/// What a unit's wreck is worth, as `Unit:CreateWreckageProp` works it out.
/// `None` for a unit that leaves none.
pub fn wreck_value(blueprint: &LuaTable) -> Option<WreckValue> {
    blueprint.string(&["Wreckage", "Blueprint"])?;
    let number = |path: &[&str]| {
        blueprint
            .number(path)
            .filter(|value| value.is_finite() && *value > 0.)
            .unwrap_or(0.) as f32
    };
    let category = |name: &str| {
        blueprint.table(&["Categories"]).is_some_and(|categories| {
            categories
                .sequence()
                .any(|category| LuaValue::as_str(category) == Some(name))
        })
    };
    let by_tech = [("TECH2", 0.8), ("TECH3", 0.7), ("EXPERIMENTAL", 0.6)]
        .into_iter()
        .find_map(|(tech, share)| category(tech).then_some(share))
        .unwrap_or(0.9);
    Some(WreckValue {
        value: PropValue {
            mass: number(&["Economy", "BuildCostMass"])
                * number(&["Wreckage", "MassMult"])
                * by_tech,
            energy: number(&["Economy", "BuildCostEnergy"]) * number(&["Wreckage", "EnergyMult"]),
        },
        air: category("AIR"),
    })
}

/// The units in every army's `WRECKAGE` group of a `_save.lua`, which the game
/// turns into wrecks as the map loads. Groups of other names are the map
/// script's own business, which may or may not place them.
pub fn placed_wrecks(save: &str) -> Vec<PlacedWreck> {
    let bytes = save.as_bytes();
    let mut wrecks = Vec::new();
    let mut from = 0;
    while let Some(found) = save[from..].find("WRECKAGE") {
        let start = from + found;
        from = start + "WRECKAGE".len();
        let quote = |at: Option<&u8>| matches!(at, Some(b'\'' | b'"'));
        if start == 0 || !quote(bytes.get(start - 1)) || !quote(bytes.get(from)) {
            continue;
        }
        // `['WRECKAGE'] = GROUP {`
        let head: &[char] = &[']', '=', ' ', '\t', '\r', '\n'];
        let rest = save[from + 1..].trim_start_matches(head);
        let rest = rest.strip_prefix("GROUP").unwrap_or(rest).trim_start();
        let open = save.len() - rest.len();
        if let Some((group, end)) = balanced_delim(save, open, b'{', b'}') {
            wrecks_in(group, &mut wrecks);
            from = end;
        }
    }
    wrecks
}

fn wrecks_in(group: &str, wrecks: &mut Vec<PlacedWreck>) {
    let bytes = group.as_bytes();
    let after_equals = |at: usize| {
        let at = skip_ws_and_comments(bytes, at);
        (bytes.get(at) == Some(&b'=')).then(|| skip_ws_and_comments(bytes, at + 1))
    };
    let mut next = find_lua_keyword(bytes, 0, b"type");
    while let Some(found) = next {
        let after = found + "type".len();
        next = find_lua_keyword(bytes, after, b"type");
        let unit = after_equals(after).and_then(|start| {
            let end = skip_quoted_string(bytes, start)?;
            group.get(start + 1..end - 1)
        });
        let position = find_lua_keyword(bytes, after, b"Position")
            .filter(|at| next.is_none_or(|next| *at < next))
            .and_then(|at| after_equals(at + "Position".len()))
            .and_then(|open| balanced_delim(group, open, b'{', b'}'))
            .map(|(numbers, _)| {
                let numbers = numbers.split(',').map(|part| part.trim().parse::<f32>());
                numbers.map_while(Result::ok).collect::<Vec<_>>()
            });
        if let (Some(unit), Some([x, _, z])) = (unit, position.as_deref()) {
            wrecks.push(PlacedWreck {
                unit: unit.to_ascii_lowercase(),
                x: *x,
                z: *z,
            });
        }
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
    fn the_folder_and_the_name_say_what_a_prop_is() {
        let kind = |path: &str| prop_kind(&prop_key(path));
        for (path, expected) in [
            (
                "/env/Evergreen/Props/Trees/Groups/Pine06_Group1_prop.bp",
                ReclaimKind::Tree,
            ),
            (
                "/env/Evergreen/Props/Bush/EG_Bush01_prop.bp",
                ReclaimKind::Tree,
            ),
            (
                "/env/Lava/Props/Rocks/LavaRock01_prop.bp",
                ReclaimKind::Rock,
            ),
            (
                "/env/Crystalline/Props/Rocks/CrysCrystal01_prop.bp",
                ReclaimKind::Rock,
            ),
            (
                "/env/Wreckage/Props/Generic/Wreckage01_prop.bp",
                ReclaimKind::Wreck,
            ),
            (
                "/env/Common/Props/Geysers/Geyser01_prop.bp",
                ReclaimKind::Other,
            ),
        ] {
            assert_eq!(kind(path), expected, "{path}");
        }
    }

    #[test]
    fn a_wreck_gives_less_the_higher_its_tech_and_in_water() {
        let unit = |categories: &str| {
            parse_blueprint(&format!(
                "UnitBlueprint {{ Categories = {{ {categories} }},
                   Economy = {{ BuildCostMass = 1000, BuildCostEnergy = 500 }},
                   Wreckage = {{ Blueprint = '/props/x_prop.bp', MassMult = 0.5, EnergyMult = 0 }} }}"
            ))
            .unwrap()
        };
        let tank = wreck_value(&unit("'LAND', 'TECH2'")).unwrap();
        assert!((tank.at(false).mass - 400.).abs() < 0.01);
        assert!((tank.at(true).mass - 240.).abs() < 0.01);
        let bomber = wreck_value(&unit("'AIR', 'TECH1'")).unwrap();
        assert!((bomber.at(true).mass - 450.).abs() < 0.01);
        let none = parse_blueprint("UnitBlueprint { Economy = { BuildCostMass = 9 } }").unwrap();
        assert_eq!(wreck_value(&none), None);
    }

    #[test]
    fn only_the_units_of_a_wreckage_group_are_wrecks() {
        let save = r"
            ['ARMY_1'] = {
              ['Units'] = GROUP {
                Units = {
                  ['WRECKAGE'] = GROUP {
                    orders = '',
                    Units = {
                      ['More'] = GROUP {
                        Units = {
                          ['UNIT_63'] = {
                            type = 'URS0201',
                            orders = '',
                            Position = { 489.5, 17.5, 495.5 },
                            Orientation = { 0, 6.5, 0 },
                          },
                        },
                      },
                    },
                  },
                  ['INITIAL'] = GROUP {
                    Units = {
                      ['ARMY_1 WRECKAGE Unit 1'] = {
                        type = 'ual0001',
                        Position = { 1, 2, 3 },
                      },
                    },
                  },
                },
              },
            },
            ['WRECKAGE'] = GROUP { Units = { } },";
        let found = placed_wrecks(save);
        assert_eq!(
            found,
            [PlacedWreck {
                unit: "urs0201".into(),
                x: 489.5,
                z: 495.5
            }]
        );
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
