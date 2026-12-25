//! The weapon table of a unit card: which columns it has, what stands in a
//! cell and what a cell explains when pointed at. Follows the FAF unit
//! database (`useWeaponColumns.js`, `weaponStats.js`, `weaponTooltips.js`).

use faf_domain::protocol::unit_database::weapons::{
    Cycle, Extra, Launched, Stun, StunTrigger, Weapon,
};
use faf_domain::protocol::unit_database::{GameConstants, Unit};

use super::numbers::{compact, plain, round, short};
use super::preferences::Preferences;
use crate::i18n::{t, t_args, t_count};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Type,
    Dps,
    DpsPerCost,
    Health,
    ShieldDps,
    ShieldDpsPerCost,
    Range,
    Area,
    Deploy,
    Dot,
    Velocity,
    Tolerance,
    Yaw,
    Randomness,
    RandomnessMoving,
    Cycle,
    ShieldCycle,
}

const NONE: &str = "-";

#[derive(Debug, Clone, PartialEq)]
pub struct Head {
    pub column: Column,
    pub text: String,
    /// What an abbreviated head stands for.
    pub tip: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub text: String,
    pub tip: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub cells: Vec<Cell>,
}

/// A line of the table, and the weapons it sums up where it has several.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub name: String,
    pub total: Row,
    pub weapons: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub heads: Vec<Head>,
    pub groups: Vec<Group>,
}

struct Writer<'a> {
    preferences: &'a Preferences,
    constants: &'a GameConstants,
    /// The unit's cost that damage is set against.
    cost: Option<f64>,
}

pub fn table(unit: &Unit, preferences: &Preferences, constants: &GameConstants) -> Option<Table> {
    if unit.weapons.is_empty() {
        return None;
    }
    let writer = Writer {
        preferences,
        constants,
        cost: unit.number(&["Economy", preferences.damage_cost.blueprint_key()]),
    };
    let all: Vec<&Weapon> = unit
        .weapons
        .iter()
        .flat_map(|group| &group.weapons)
        .collect();
    let columns = columns(&all, preferences);
    let deploys = all.iter().any(|weapon| weapon.deploys);
    Some(Table {
        heads: columns
            .iter()
            .map(|column| writer.head(*column, deploys))
            .collect(),
        groups: unit
            .weapons
            .iter()
            .map(|group| {
                let weapons: Vec<&Weapon> = group.weapons.iter().collect();
                if let [weapon] = weapons[..] {
                    return Group {
                        name: group.name.clone(),
                        total: writer.row(weapon, &columns, group.name.clone()),
                        weapons: Vec::new(),
                    };
                }
                Group {
                    name: group.name.clone(),
                    total: writer.total(&weapons, &columns, &group.name),
                    weapons: writer.merged(&weapons, &columns),
                }
            })
            .collect(),
    })
}

fn columns(weapons: &[&Weapon], preferences: &Preferences) -> Vec<Column> {
    let any = |test: fn(&Weapon) -> bool| weapons.iter().any(|weapon| test(weapon));
    let to_shields = any(|weapon| weapon.dps_to_shields.is_some());
    [
        (Column::Type, true),
        (Column::Dps, any(|weapon| weapon.dps.is_some())),
        (Column::DpsPerCost, any(|weapon| weapon.dps.is_some())),
        (Column::Health, any(shows_health)),
        (Column::ShieldDps, to_shields),
        (Column::ShieldDpsPerCost, to_shields),
        (Column::Range, any(|weapon| weapon.range.is_some())),
        (
            Column::Area,
            any(|weapon| weapon.damage_radius.is_some() || weapon.nuke.is_some()),
        ),
        (Column::Deploy, any(|weapon| weapon.unpack.is_some())),
        (Column::Dot, any(|weapon| weapon.dot_time.is_some())),
        (
            Column::Velocity,
            preferences.muzzle_velocity
                && any(|weapon| weapon.muzzle_velocity.is_some() || weapon.beam),
        ),
        (
            Column::Tolerance,
            preferences.firing_tolerance && any(|weapon| weapon.tolerance.is_some()),
        ),
        (
            Column::Yaw,
            preferences.turret_yaw && any(|weapon| weapon.yaw.is_some()),
        ),
        (
            Column::Randomness,
            any(|weapon| weapon.randomness.is_some()),
        ),
        (
            Column::RandomnessMoving,
            any(|weapon| weapon.randomness_moving.is_some()),
        ),
        (Column::Cycle, true),
        (Column::ShieldCycle, to_shields),
    ]
    .into_iter()
    .filter_map(|(column, shown)| shown.then_some(column))
    .collect()
}

/// A missile's health matters to whoever has to shoot it down.
fn shows_health(weapon: &Weapon) -> bool {
    weapon.projectile_health.is_some()
        && !matches!(
            weapon.category.as_str(),
            "Defense" | "Torpedo" | "Depth charge"
        )
}

fn seconds(value: f64) -> String {
    t_args("units.seconds", &[("value", &plain(round(value, 1)))])
}

/// The distinct values of a column, in order.
fn distinct(texts: impl Iterator<Item = Option<String>>) -> String {
    let mut found: Vec<String> = Vec::new();
    for text in texts.flatten() {
        if !found.contains(&text) {
            found.push(text);
        }
    }
    if found.is_empty() {
        NONE.into()
    } else {
        found.join(", ")
    }
}

impl Writer<'_> {
    fn head(&self, column: Column, deploys: bool) -> Head {
        let cost = t(self.preferences.damage_cost.label_key());
        let fraction = |to_shields: bool| {
            let rate = t(match (self.preferences.damage_per_minute, to_shields) {
                (false, false) => "units.weapon.dps",
                (true, false) => "units.weapon.dpm",
                (false, true) => "units.weapon.dpsToShields",
                (true, true) => "units.weapon.dpmToShields",
            });
            if self.preferences.damage_inverted {
                format!("{cost} / {rate}")
            } else {
                format!("{rate} / {cost}")
            }
        };
        let (text, tip) = match column {
            Column::Type => (t("units.weapon.type"), None),
            Column::Dps => (t("units.weapon.dps"), Some("units.weapon.dpsTip")),
            Column::DpsPerCost => (fraction(false), None),
            Column::Health => (t("units.weapon.health"), Some("units.weapon.healthTip")),
            Column::ShieldDps => (
                t("units.weapon.dpsToShields"),
                Some("units.weapon.dpsToShieldsTip"),
            ),
            Column::ShieldDpsPerCost => (fraction(true), Some("units.weapon.dpsToShieldsTip")),
            Column::Range => (t("units.weapon.range"), None),
            Column::Area => (t("units.weapon.area"), Some("units.weapon.areaTip")),
            Column::Deploy if deploys => (t("units.weapon.deploy"), Some("units.weapon.deployTip")),
            Column::Deploy => (t("units.weapon.unpack"), None),
            Column::Dot => (t("units.weapon.dot"), Some("units.weapon.dotTip")),
            Column::Velocity => (t("units.weapon.velocity"), Some("units.weapon.velocityTip")),
            Column::Tolerance => (
                t("units.weapon.tolerance"),
                Some("units.weapon.toleranceTip"),
            ),
            Column::Yaw => (t("units.weapon.yaw"), Some("units.weapon.yawTip")),
            Column::Randomness => (
                t("units.weapon.randomness"),
                Some("units.weapon.randomnessTip"),
            ),
            Column::RandomnessMoving => (
                t("units.weapon.randomnessMoving"),
                Some("units.weapon.randomnessMovingTip"),
            ),
            Column::Cycle => (t("units.weapon.cycle"), None),
            Column::ShieldCycle => (t("units.weapon.shieldCycle"), None),
        };
        Head {
            column,
            text,
            tip: tip.map(t),
        }
    }

    /// Damage per second against the unit's cost, as the player set it up.
    fn efficiency(&self, dps: f64) -> Option<String> {
        let rate = dps
            * if self.preferences.damage_per_minute {
                60.
            } else {
                1.
            };
        let cost = self.cost?;
        let value = if self.preferences.damage_inverted {
            cost / rate
        } else {
            rate / cost
        };
        value.is_finite().then(|| compact(value))
    }

    fn cycle_text(damage: f64, every: Option<f64>) -> String {
        let damage = t_args("units.weapon.damage", &[("damage", &short(damage))]);
        match every {
            Some(every) => format!(
                "{damage}\n{}",
                t_args(
                    "units.weapon.every",
                    &[("seconds", &plain(round(every, 1)))]
                )
            ),
            None => damage,
        }
    }

    /// A column's value for one weapon; `None` where it has none.
    fn value(&self, weapon: &Weapon, column: Column) -> Option<String> {
        let every = weapon.cycle_time.filter(|_| !weapon.once);
        match column {
            Column::Type => None,
            Column::Dps => weapon.dps.map(compact),
            Column::DpsPerCost => weapon.dps.and_then(|dps| self.efficiency(dps)),
            Column::Health => weapon.projectile_health.map(short),
            Column::ShieldDps => weapon.dps_to_shields.map(compact),
            Column::ShieldDpsPerCost => weapon.dps_to_shields.and_then(|dps| self.efficiency(dps)),
            Column::Range => {
                weapon
                    .range
                    .filter(|range| *range != 0.)
                    .map(|range| match weapon.min_range {
                        Some(least) => format!("{}\u{2011}{}", plain(least), short(range)),
                        None => compact(range),
                    })
            }
            Column::Area => match &weapon.nuke {
                Some(nuke) if weapon.damage_radius.is_none() => Some(format!(
                    "{}\u{2011}{}",
                    plain(nuke.inner_radius),
                    short(nuke.outer_radius)
                )),
                _ => weapon.damage_radius.map(compact),
            },
            Column::Deploy => weapon.unpack.map(|(unpack, pack)| {
                // A part of a tick is a whole one.
                let ticks = |value: f64| seconds((value * 10. - 1e-9).ceil() / 10.);
                if unpack == pack {
                    ticks(unpack)
                } else {
                    format!(
                        "{}\n{}",
                        t_args("units.weapon.unpacks", &[("time", &ticks(unpack))]),
                        t_args("units.weapon.packs", &[("time", &ticks(pack))])
                    )
                }
            }),
            Column::Dot => weapon.dot_time.map(seconds),
            Column::Velocity if weapon.beam => Some("\u{221e}".into()),
            Column::Velocity => weapon.muzzle_velocity.map(compact),
            Column::Tolerance => weapon.tolerance.map(compact),
            Column::Yaw => weapon.yaw.map(compact),
            Column::Randomness => weapon.randomness.map(compact),
            Column::RandomnessMoving => weapon.randomness_moving.map(compact),
            Column::Cycle => Some(Self::cycle_text(weapon.shot_damage * weapon.shots, every)),
            Column::ShieldCycle => (weapon.shield_damage != 0.).then(|| {
                Self::cycle_text(
                    (weapon.shot_damage + weapon.shield_damage) * weapon.shots,
                    every,
                )
            }),
        }
    }

    fn tip(&self, weapon: &Weapon, column: Column) -> Option<String> {
        let text = match column {
            Column::Type => about(weapon, self.constants),
            Column::Dot => over_time(weapon),
            Column::Cycle => cycle(weapon),
            Column::ShieldCycle => {
                let mut lines = vec![t_args(
                    "units.weapon.shieldBonus",
                    &[("damage", &short(weapon.shield_damage))],
                )];
                lines.extend(Some(cycle(weapon)).filter(|text| !text.is_empty()));
                lines.join("\n\n")
            }
            _ => String::new(),
        };
        (!text.is_empty()).then_some(text)
    }

    fn row(&self, weapon: &Weapon, columns: &[Column], name: String) -> Row {
        Row {
            cells: columns
                .iter()
                .map(|column| Cell {
                    text: if *column == Column::Type {
                        name.clone()
                    } else {
                        self.value(weapon, *column).unwrap_or_else(|| NONE.into())
                    },
                    tip: self.tip(weapon, *column),
                })
                .collect(),
        }
    }

    /// The weapons of a line, those that read the same counted together.
    fn merged(&self, weapons: &[&Weapon], columns: &[Column]) -> Vec<Row> {
        let mut found: Vec<(usize, String, Row)> = Vec::new();
        for weapon in weapons {
            let row = self.row(weapon, columns, weapon.name.clone());
            match found.iter_mut().find(|(_, _, own)| *own == row) {
                Some((count, ..)) => *count += 1,
                None => found.push((1, weapon.name.clone(), row)),
            }
        }
        found
            .into_iter()
            .map(|(count, name, mut row)| {
                if count > 1 {
                    row.cells[0].text = format!("{count}\u{d7} {name}");
                }
                row
            })
            .collect()
    }

    fn total(&self, weapons: &[&Weapon], columns: &[Column], name: &str) -> Row {
        let sum = |value: fn(&Weapon) -> Option<f64>| -> f64 {
            weapons.iter().filter_map(|weapon| value(weapon)).sum()
        };
        let cycles = |value: fn(&Weapon) -> f64| {
            let dealt: Vec<(f64, Option<f64>)> = weapons
                .iter()
                .map(|weapon| (value(weapon), weapon.cycle_time.filter(|_| !weapon.once)))
                .filter(|(damage, _)| *damage != 0.)
                .collect();
            let Some((_, first)) = dealt.first() else {
                return NONE.to_owned();
            };
            let alike = |other: &Option<f64>| match (first, other) {
                (Some(a), Some(b)) => (a - b).abs() < 1e-6,
                _ => false,
            };
            if dealt.iter().all(|(_, every)| alike(every)) {
                Self::cycle_text(dealt.iter().map(|(damage, _)| damage).sum(), *first)
            } else {
                t("units.weapon.different")
            }
        };
        Row {
            cells: columns
                .iter()
                .map(|column| Cell {
                    text: match column {
                        Column::Type => name.to_owned(),
                        Column::Dps => compact(sum(|weapon| weapon.dps)),
                        Column::DpsPerCost => self
                            .efficiency(sum(|weapon| weapon.dps))
                            .unwrap_or_else(|| NONE.into()),
                        Column::ShieldDps => compact(sum(|weapon| weapon.dps_to_shields)),
                        Column::ShieldDpsPerCost => self
                            .efficiency(sum(|weapon| weapon.dps_to_shields))
                            .unwrap_or_else(|| NONE.into()),
                        Column::Cycle => cycles(|weapon| weapon.shot_damage * weapon.shots),
                        Column::ShieldCycle => cycles(|weapon| {
                            if weapon.shield_damage == 0. {
                                0.
                            } else {
                                (weapon.shot_damage + weapon.shield_damage) * weapon.shots
                            }
                        }),
                        _ => distinct(weapons.iter().map(|weapon| self.value(weapon, *column))),
                    },
                    tip: (*column == Column::Type && weapons.iter().any(|weapon| weapon.tractor))
                        .then(|| t("units.weapon.tractor")),
                })
                .collect(),
        }
    }
}

/// What a weapon reaches, stuns and needs.
fn about(weapon: &Weapon, constants: &GameConstants) -> String {
    let mut parts = Vec::new();
    let mut lines = Vec::new();
    if !weapon.only_layers.is_empty() {
        lines.push(t_args(
            "units.weapon.onlyLayers",
            &[("layers", &weapon.only_layers.join(" / "))],
        ));
    }
    lines.extend(weapon.stun.as_ref().map(stun));
    if !lines.is_empty() {
        parts.push(lines.join("\n"));
    }
    parts.extend(weapon.note.clone());
    if let Some(overcharge) = &weapon.overcharge {
        let ratio = constants.overcharge_energy;
        let base = overcharge.min_damage * ratio;
        let needed = weapon.energy_required.unwrap_or(0.);
        let share = plain(round(overcharge.energy_share * 100., 1));
        let mut lines = vec![
            t_args(
                "units.overcharge.commanders",
                &[
                    ("damage", &short(overcharge.commander_damage)),
                    ("energy", &short(base)),
                ],
            ),
            t_args(
                "units.overcharge.structures",
                &[
                    ("damage", &short(overcharge.structure_damage)),
                    ("energy", &short(base)),
                ],
            ),
            t_args(
                "units.overcharge.units",
                &[
                    ("least", &short(overcharge.min_damage)),
                    ("most", &short(overcharge.max_damage)),
                    ("leastEnergy", &short(base)),
                    ("mostEnergy", &short(overcharge.max_damage * ratio)),
                ],
            ),
        ];
        if overcharge.energy_share > 0. {
            lines.push(t_args(
                "units.overcharge.limit",
                &[
                    ("needed", &short(needed)),
                    ("cap", &short((base / overcharge.energy_share).round())),
                    ("share", &share),
                ],
            ));
            if needed < base {
                let shot = needed * overcharge.energy_share;
                lines.push(t_args(
                    "units.overcharge.low",
                    &[
                        ("below", &short(base)),
                        ("damage", &short((shot / ratio).round())),
                        ("energy", &short(shot.round())),
                    ],
                ));
            }
        }
        parts.push(lines.join("\n"));
    } else if let Some(needed) = weapon.energy_required {
        let mut lines = vec![t_args("units.weapon.energy", &[("energy", &short(needed))])];
        lines.extend(
            weapon
                .energy_drain
                .map(|drain| t_args("units.weapon.energyDrain", &[("energy", &short(drain))])),
        );
        parts.push(lines.join("\n"));
    } else if weapon.tractor {
        parts.push(t("units.weapon.tractor"));
    }
    parts.join("\n\n")
}

fn stun(stun: &Stun) -> String {
    let mut lines = Vec::new();
    lines.extend(
        stun.upgrade
            .map(|upgrade| t_args("units.stun.upgrade", &[("upgrade", upgrade)])),
    );
    lines.push(t(match stun.trigger {
        StunTrigger::Fire => "units.stun.fire",
        StunTrigger::Impact => "units.stun.impact",
        StunTrigger::Death => "units.stun.death",
    }));
    for target in &stun.targets {
        let mut line = target.allowed.join(", ");
        if !target.excepted.is_empty() {
            line.push(' ');
            line.push_str(&t_args(
                "units.stun.except",
                &[("categories", &target.excepted.join(", "))],
            ));
        }
        let time = plain(target.seconds);
        line.push_str(": ");
        line.push_str(&if stun.fades_with_range {
            t_args("units.stun.upTo", &[("seconds", &time)])
        } else if let Some(radius) = target.radius {
            t_args(
                "units.stun.inRadius",
                &[("seconds", &time), ("radius", &plain(radius))],
            )
        } else {
            seconds(target.seconds)
        });
        lines.push(line);
    }
    if stun.fades_with_range {
        lines.push(t("units.stun.fades"));
    }
    lines.join("\n")
}

fn over_time(weapon: &Weapon) -> String {
    let Some(dot) = &weapon.dot else {
        return String::new();
    };
    let ticks = t_args(
        "units.dot.ticks",
        &[
            ("ticks", &plain(dot.ticks)),
            ("damage", &plain(dot.per_tick)),
            ("seconds", &plain(round(dot.interval, 1))),
        ],
    );
    let mut lines = Vec::new();
    if weapon.shots > 1. {
        lines.push(t_args("units.dot.each", &[("count", &plain(weapon.shots))]));
    }
    lines.push(ticks);
    lines.push(t_args(
        "units.dot.total",
        &[("damage", &plain(dot.total * weapon.shots.max(1.)))],
    ));
    lines.join("\n")
}

fn cycle(weapon: &Weapon) -> String {
    let mut parts = Vec::new();
    let split_damage = |shots: f64| {
        weapon.dot.as_ref().map(|dot| {
            t_args(
                "units.cycle.withDot",
                &[
                    ("instant", &plain(dot.instant * shots)),
                    ("overTime", &plain(dot.total * shots)),
                ],
            )
        })
    };
    let total = |shots: f64| {
        split_damage(shots).unwrap_or_else(|| {
            t_args(
                "units.cycle.total",
                &[("damage", &plain(weapon.shot_damage * shots))],
            )
        })
    };
    if let Some(nuke) = &weapon.nuke {
        parts.push(
            [
                (nuke.inner_damage, nuke.inner_radius),
                (nuke.outer_damage, nuke.outer_radius),
            ]
            .into_iter()
            .map(|(damage, radius)| {
                t_args(
                    "units.cycle.inRadius",
                    &[("damage", &plain(damage)), ("radius", &plain(radius))],
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
        );
    } else if weapon.once {
        parts.extend(split_damage(weapon.shots.max(1.)));
    }
    let reloads = |time: f64| {
        (round(time, 1) > 0.)
            .then(|| t_args("units.cycle.reload", &[("seconds", &plain(round(time, 1)))]))
    };
    match &weapon.cycle {
        Some(Cycle::Beam {
            ticks,
            damage,
            reload,
            total,
        }) => {
            let mut lines = vec![t_args(
                "units.cycle.beam",
                &[("ticks", &plain(*ticks)), ("damage", &plain(*damage))],
            )];
            lines.extend(reloads(*reload));
            lines.push(t_args("units.cycle.total", &[("damage", &plain(*total))]));
            parts.push(lines.join("\n"));
        }
        Some(Cycle::Salvo {
            shots,
            split,
            each,
            damage,
            firing,
            reload,
            cycle,
        }) => {
            let per_shot = split.map(f64::from).or(*each);
            let damage = per_shot.map_or_else(
                || plain(*damage),
                |count| format!("{} \u{d7} {}", plain(count), plain(*damage)),
            );
            let mut lines = vec![t_args(
                "units.cycle.salvo",
                &[
                    ("shots", &plain(*shots)),
                    ("damage", &damage),
                    ("seconds", &plain(round(*firing, 1))),
                ],
            )];
            if let Some(reload) = reloads(*reload) {
                lines.push(reload);
                lines.push(t_args(
                    "units.cycle.whole",
                    &[("seconds", &plain(round(*cycle, 1)))],
                ));
            }
            lines.push(total(weapon.shots));
            parts.push(lines.join("\n"));
        }
        Some(Cycle::Fragments {
            projectiles,
            fragments,
            damage,
        }) => parts.push(t_args(
            if *projectiles > 1. {
                "units.cycle.fragmentsEach"
            } else {
                "units.cycle.fragments"
            },
            &[
                ("projectiles", &plain(*projectiles)),
                ("fragments", &plain(*fragments)),
                ("damage", &plain(*damage)),
            ],
        )),
        Some(Cycle::Launch { count, what }) => parts.push(t_count(
            match what {
                Launched::Missiles => "units.cycle.launch.missiles",
                Launched::Torpedoes => "units.cycle.launch.torpedoes",
                Launched::DepthCharges => "units.cycle.launch.depthCharges",
                Launched::AntiTorpedoes => "units.cycle.launch.antiTorpedoes",
                Launched::AntiMissiles => "units.cycle.launch.antiMissiles",
            },
            *count as i64,
        )),
        Some(Cycle::Together { count }) => parts.push(format!(
            "{}\n{}",
            t_args("units.cycle.together", &[("count", &plain(*count))]),
            total(*count)
        )),
        None => {}
    }
    for extra in &weapon.extras {
        parts.push(match extra {
            Extra::SplitsWhenDestroyed {
                children,
                damage,
                radius,
            } => t_args(
                "units.cycle.splits",
                &[
                    ("children", &children.to_string()),
                    ("damage", &plain(*damage)),
                    ("radius", &plain(*radius)),
                ],
            ),
            Extra::DeflectsTorpedoes { limit, radius } => t_args(
                "units.cycle.deflectsTorpedoes",
                &[("limit", &plain(*limit)), ("radius", &plain(*radius))],
            ),
            Extra::DeflectsMissiles { limit, radius } => t_args(
                "units.cycle.deflectsMissiles",
                &[("limit", &plain(*limit)), ("radius", &plain(*radius))],
            ),
        });
    }
    parts.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::protocol::unit_database::{read_unit, GameConstants};

    fn unit(weapons: &str) -> Unit {
        let source = format!(
            r#"UnitBlueprint {{
                Categories = {{ "MOBILE", "LAND", "TECH1" }}, Description = "Tank",
                General = {{ FactionName = "UEF" }}, Economy = {{ BuildCostMass = 50 }},
                Weapon = {{ {weapons} }},
            }}"#
        );
        let blueprint = faf_domain::protocol::blueprint::parse_blueprint(&source).unwrap();
        read_unit("UEL0000", &blueprint, None, &Default::default()).unwrap()
    }

    #[test]
    fn a_line_sums_its_weapons_and_counts_equal_ones() {
        let gun = r#"{ Damage = 10, RateOfFire = 1, MaxRadius = 20, DisplayName = "Gun",
            WeaponCategory = "Direct Fire", RackBones = { { MuzzleBones = { "A" } } } }"#;
        let unit = unit(&format!("{gun}, {gun}"));
        let table = table(&unit, &Preferences::default(), &GameConstants::default()).unwrap();
        let columns: Vec<_> = table.heads.iter().map(|head| head.column).collect();
        assert_eq!(
            columns,
            [
                Column::Type,
                Column::Dps,
                Column::DpsPerCost,
                Column::Range,
                Column::Cycle
            ]
        );
        let group = &table.groups[0];
        assert_eq!(group.name, "Direct");
        assert_eq!(group.total.cells[1].text, "20");
        assert_eq!(group.total.cells[2].text, "0.4");
        assert_eq!(group.total.cells[3].text, "20");
        assert_eq!(group.weapons.len(), 1);
        assert_eq!(group.weapons[0].cells[0].text, "2\u{d7} Gun");
    }
}
