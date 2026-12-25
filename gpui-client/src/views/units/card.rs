//! What a unit card says, section by section, worked out once per unit so
//! drawing and lining up the cards needs no blueprint. Follows the FAF unit
//! database's card (`components/unit/sections/`).

use faf_domain::protocol::blueprint::LuaTable;
use faf_domain::protocol::unit_database::formula::{self, parse_label, Formula, Value};
use faf_domain::protocol::unit_database::{Cargo, GameConstants, Unit};

use super::numbers::{grouped, minutes, plain, round, short};
use super::offense::{self, Table};
use super::preferences::{Cost, Preferences, Stat, Store};
use crate::i18n::{t, t_args};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SectionKind {
    Header,
    Defense,
    Custom,
    Economy,
    Offense,
    Physics,
    Abilities,
    Intel,
    Transport,
    Veterancy,
    Wreckage,
    Upgrades,
}

impl SectionKind {
    /// Every section a player can hide, in the order of the card.
    pub const OPTIONAL: [SectionKind; 11] = [
        Self::Defense,
        Self::Custom,
        Self::Economy,
        Self::Offense,
        Self::Physics,
        Self::Abilities,
        Self::Intel,
        Self::Transport,
        Self::Veterancy,
        Self::Wreckage,
        Self::Upgrades,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Header => "header",
            Self::Defense => "defense",
            Self::Custom => "custom",
            Self::Economy => "economy",
            Self::Offense => "offense",
            Self::Physics => "physics",
            Self::Abilities => "abilities",
            Self::Intel => "intel",
            Self::Transport => "transport",
            Self::Veterancy => "veterancy",
            Self::Wreckage => "wreckage",
            Self::Upgrades => "upgrades",
        }
    }

    pub fn title(self) -> String {
        t(&format!("units.section.{}", self.key()))
    }
}

/// A value and what it is.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Item {
    pub label: String,
    pub value: String,
    pub tip: Option<String>,
    /// Takes the whole width.
    pub wide: bool,
    /// The statistic whose variables a click on the label sets.
    pub stat: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Costs {
    pub mass: Option<f64>,
    pub energy: Option<f64>,
    pub time: Option<f64>,
}

impl Costs {
    fn of(values: &LuaTable) -> Self {
        let value = |name: &str| values.number(&[name]).filter(|value| *value > 0.);
        Self {
            mass: value("BuildCostMass"),
            energy: value("BuildCostEnergy"),
            time: value("BuildTime"),
        }
    }
}

/// Health or a shield: how much, how fast it returns, and against the cost.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub text: String,
    pub efficiency: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Upgrade {
    pub name: String,
    pub costs: Costs,
    pub items: Vec<Item>,
    pub leads_on: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    pub key: &'static str,
    pub upgrades: Vec<Upgrade>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    Header {
        costs: Costs,
    },
    Defense {
        health: Bar,
        /// The shield, and both added up.
        shield: Option<(Bar, Bar)>,
        items: Vec<Item>,
    },
    Items(Vec<Item>),
    Economy {
        items: Vec<Item>,
        ammunition: Vec<(String, Costs)>,
    },
    Offense(Table),
    Abilities(Vec<(String, Option<String>)>),
    Veterancy {
        items: Vec<Item>,
        /// Per level, where the levels differ.
        levels: Vec<(String, Vec<String>)>,
    },
    Upgrades(Vec<Slot>),
}

impl Content {
    /// Whether half the card's width is enough.
    pub fn is_compact(&self) -> bool {
        match self {
            Self::Items(items) => items.len() <= 3 && items.iter().all(|item| !item.wide),
            Self::Economy { items, ammunition } => items.len() <= 3 && ammunition.is_empty(),
            Self::Abilities(abilities) => abilities.len() <= 3,
            Self::Veterancy { levels, .. } => levels.is_empty(),
            Self::Header { .. } | Self::Defense { .. } | Self::Offense(_) | Self::Upgrades(_) => {
                false
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    /// The unit's place in the database.
    pub unit: usize,
    pub sections: Vec<(SectionKind, Content)>,
}

impl Card {
    pub fn section(&self, kind: SectionKind) -> Option<&Content> {
        self.sections
            .iter()
            .find(|(own, _)| *own == kind)
            .map(|(_, content)| content)
    }

    pub fn new(index: usize, unit: &Unit, constants: &GameConstants, store: &Store) -> Self {
        let preferences = &store.preferences;
        let costs = unit
            .values
            .table(&["Economy"])
            .map_or_else(|| Costs::of(&LuaTable::default()), Costs::of);
        let mut sections = vec![(SectionKind::Header, Content::Header { costs })];
        for kind in SectionKind::OPTIONAL {
            if preferences.hidden_sections.contains(&kind) {
                continue;
            }
            let content = match kind {
                SectionKind::Header => None,
                SectionKind::Defense => Some(defense(unit, constants, preferences)),
                SectionKind::Custom => items(custom(unit, constants, store)),
                SectionKind::Economy => economy(unit),
                SectionKind::Offense => {
                    offense::table(unit, preferences, constants).map(Content::Offense)
                }
                SectionKind::Physics => items(physics(unit, constants)),
                SectionKind::Abilities => abilities(unit),
                SectionKind::Intel => items(intel(unit)),
                SectionKind::Transport => transport(unit),
                SectionKind::Veterancy => veterancy(unit, constants),
                SectionKind::Wreckage => wreckage(unit, constants),
                SectionKind::Upgrades => upgrades(unit, constants),
            };
            sections.extend(content.map(|content| (kind, content)));
        }
        Self {
            unit: index,
            sections,
        }
    }
}

fn items(items: Vec<Item>) -> Option<Content> {
    (!items.is_empty()).then_some(Content::Items(items))
}

fn item(key: &str, value: impl Into<String>) -> Item {
    Item {
        label: t(key),
        value: value.into(),
        ..Item::default()
    }
}

fn seconds(value: f64) -> String {
    t_args("units.seconds", &[("value", &plain(value))])
}

fn per_second(value: f64) -> String {
    t_args("units.perSecond", &[("value", &plain(value))])
}

fn defense(unit: &Unit, constants: &GameConstants, preferences: &Preferences) -> Content {
    let cost_name = t(preferences.health_cost.label_key());
    let cost = unit.number(&["Economy", preferences.health_cost.blueprint_key()]);
    let bar = |amount: f64, regeneration: f64| {
        let mut text = t_args("units.health", &[("value", &grouped(amount))]);
        if regeneration != 0. {
            text.push_str(" + ");
            text.push_str(&per_second(regeneration));
        }
        let share = cost.map(|cost| {
            if preferences.health_inverted {
                cost / amount
            } else {
                amount / cost
            }
        });
        Bar {
            text,
            efficiency: share
                .filter(|share| share.is_finite())
                .map_or_else(String::new, |share| {
                    let share = grouped(round(share, if share >= 10. { 2 } else { 3 }));
                    if preferences.health_inverted {
                        format!("{share} {cost_name} / HP")
                    } else {
                        format!("{share} / {cost_name}")
                    }
                }),
        }
    };
    let health = unit.max_health();
    let regeneration = unit.number(&["Defense", "RegenRate"]).unwrap_or(0.);
    let mut items = Vec::new();
    let shield = unit.shield().map(|shield| {
        let value = |name: &str| shield.number(&[name]);
        let strength = value("ShieldMaxHealth").unwrap_or(0.);
        let recovers = value("ShieldRegenRate").unwrap_or(0.);
        if let Some(delay) = value("ShieldRegenStartTime") {
            items.push(item("units.shield.delay", seconds(delay)));
        }
        let (kind, tip) = if shield.flag(&["PersonalShield"]) {
            ("units.shield.personal", None)
        } else if shield.flag(&["PersonalBubble"]) {
            (
                "units.shield.personalBubble",
                Some("units.shield.personalBubbleTip"),
            )
        } else {
            ("units.shield.bubble", None)
        };
        items.push(Item {
            tip: tip.map(t),
            ..item("units.shield.type", t(kind))
        });
        if kind == "units.shield.bubble" {
            if let Some(size) = value("ShieldSize") {
                items.push(item("units.shield.size", plain(size)));
            }
            items.push(item(
                "units.shield.overspill",
                plain(value("ShieldSpillOverDamageMod").unwrap_or(constants.shield_overspill)),
            ));
        }
        let recharge = value("ShieldRechargeTime").unwrap_or(constants.shield_recharge_time);
        if recharge > 0. {
            items.push(Item {
                wide: true,
                ..item(
                    "units.shield.recharge",
                    t_args(
                        "units.shield.rechargeValue",
                        &[
                            ("seconds", &plain(recharge)),
                            ("rate", &plain(round(strength / recharge, 2))),
                        ],
                    ),
                )
            });
        }
        (
            bar(strength, recovers),
            bar(health + strength, regeneration + recovers),
        )
    });
    Content::Defense {
        health: bar(health, regeneration),
        shield,
        items,
    }
}

fn economy(unit: &Unit) -> Option<Content> {
    let items: Vec<Item> = [
        ("BuildRate", "units.economy.buildRate"),
        ("ProductionPerSecondMass", "units.economy.massYield"),
        ("ProductionPerSecondEnergy", "units.economy.energyYield"),
        (
            "MaintenanceConsumptionPerSecondEnergy",
            "units.economy.energyDrain",
        ),
        ("StorageMass", "units.economy.massStorage"),
        ("StorageEnergy", "units.economy.energyStorage"),
    ]
    .into_iter()
    .filter_map(|(name, key)| Some(item(key, plain(unit.positive(&["Economy", name])?))))
    .collect();
    let ammunition: Vec<(String, Costs)> = unit
        .ammunition
        .iter()
        .map(|shot| {
            let some = |value: f64| (value > 0.).then_some(value);
            (
                shot.name.trim().to_owned(),
                Costs {
                    mass: some(shot.mass),
                    energy: some(shot.energy),
                    time: some(shot.build_time),
                },
            )
        })
        .collect();
    (!items.is_empty() || !ammunition.is_empty()).then_some(Content::Economy { items, ammunition })
}

/// What a transport loses in speed per unit on board.
fn cargo(unit: &Unit, constants: &GameConstants) -> Option<String> {
    let slowed = unit.slowed_by(constants);
    (!slowed.is_empty()).then(|| {
        let mut lines = vec![t("units.cargo.title")];
        lines.extend(slowed.into_iter().map(|(cargo, loss)| {
            let land = |tech: &str| t_args("units.cargo.land", &[("tech", tech)]);
            let name = match cargo {
                Cargo::Tech1 => land("1"),
                Cargo::Tech2 => land("2"),
                Cargo::Tech3 => land("3"),
                Cargo::Experimental => land("4"),
                Cargo::SupportCommander => "SACU".to_owned(),
                Cargo::Commander => "ACU".to_owned(),
            };
            format!("{name}: {}", plain(loss))
        }));
        lines.join("\n")
    })
}

fn physics(unit: &Unit, constants: &GameConstants) -> Vec<Item> {
    let physics = |name: &str| unit.number(&["Physics", name]);
    let air = |name: &str| unit.number(&["Air", name]);
    let mut found: Vec<Item> = Vec::new();
    let mut add = |key: &str, value: Option<f64>| {
        if let Some(value) = value.filter(|value| *value != 0. && value.is_finite()) {
            found.push(item(key, plain(value)));
        }
    };
    let speed = physics("MaxSpeed");
    let reverse = physics("MaxSpeedReverse").filter(|speed| *speed > 0.);
    // A slowdown applies to a unit's speed twice, a speed-up once.
    let changed = |speed: Option<f64>, layer: &str| {
        let factor = physics(layer).filter(|factor| *factor != 0.)?;
        let factor = if factor < 1. { factor * factor } else { factor };
        Some(round(speed? * factor, 2))
    };
    let layers = [
        ("LandSpeedMultiplier", "onLand"),
        ("SubSpeedMultiplier", "submerged"),
        ("WaterSpeedMultiplier", "inWater"),
        ("SniperModeSpeedMultiplier", "sniping"),
    ];
    let fastest = air("MaxAirspeed").filter(|speed| *speed != 0.);
    if fastest.is_none() {
        add("units.physics.speed", speed);
    }
    for (layer, name) in layers {
        add(
            &format!("units.physics.speed.{name}"),
            changed(speed, layer),
        );
    }
    add("units.physics.turnRate", physics("TurnRate"));
    add("units.physics.turnSpeed", air("TurnSpeed"));
    add("units.physics.startTurn", air("StartTurnDistance"));
    let backs_up = match physics("BackUpDistance") {
        Some(distance) if distance >= 0. => Some(distance),
        _ => unit.number(&["SizeZ"]).map(|size| 3. * size),
    }
    .map(|distance| round(distance, 2))
    .filter(|distance| *distance > 0. && reverse.is_some());
    add("units.physics.backup", backs_up);
    if backs_up.is_some() && reverse != speed {
        add("units.physics.reverse", reverse);
        for (layer, name) in layers {
            add(
                &format!("units.physics.reverse.{name}"),
                changed(reverse, layer),
            );
        }
    }
    add(
        "units.physics.slowsTransport",
        physics("TransportSpeedReduction"),
    );
    add("units.physics.combatTurn", air("CombatTurnSpeed"));
    if let Some(fastest) = fastest {
        let value = match air("MinAirspeed").filter(|least| *least != 0. && *least != fastest) {
            Some(least) => format!("{}-{}", plain(least), plain(fastest)),
            None => plain(fastest),
        };
        found.insert(
            0,
            Item {
                tip: cargo(unit, constants),
                ..item("units.physics.speed", value)
            },
        );
    }
    if unit.has_category("AIR") {
        if let Some(elevation) = physics("Elevation") {
            found.push(item("units.physics.elevation", plain(elevation)));
        }
    }
    if let Some((depth, shallower)) = unit.hitbox_depth() {
        let depth = plain(depth);
        found.push(Item {
            tip: Some(t_args(
                if shallower {
                    "units.physics.hitboxMostTip"
                } else {
                    "units.physics.hitboxTip"
                },
                &[("depth", &depth)],
            )),
            ..item(
                if shallower {
                    "units.physics.hitboxMost"
                } else {
                    "units.physics.hitbox"
                },
                depth.clone(),
            )
        });
    }
    if let Some(fuel) = physics("FuelUseTime").filter(|fuel| *fuel > 0.) {
        found.push(item("units.physics.fuel", minutes(fuel)));
        if let Some(rate) = physics("FuelRechargeRate") {
            let value = if rate > 0. {
                minutes(10. * fuel / rate)
            } else {
                "-".into()
            };
            found.push(item("units.physics.refuel", value));
        }
    }
    found
}

fn intel(unit: &Unit) -> Vec<Item> {
    let intel = |name: &str| unit.number(&["Intel", name]);
    // What the game gives a unit whose blueprint says nothing.
    const VISION: f64 = 10.;
    let grows = intel("MaxVisionRadius").is_some_and(|radius| radius != 0.);
    let mut tips = Vec::new();
    if unit.values.flag(&["Air", "EnableVisionWhileFalling"]) {
        tips.push(t("units.intel.fallingTip"));
    }
    if let (Some(radius), Some(time)) = (
        intel("VisionRadiusOnDeath").filter(|radius| *radius != 0.),
        intel("IntelDurationOnDeath").filter(|time| *time != 0.),
    ) {
        tips.push(t_args(
            "units.intel.deathTip",
            &[("radius", &plain(radius)), ("seconds", &plain(time))],
        ));
    }
    let swims = matches!(unit.layer.split('/').next(), Some("amph") | Some("sea"));
    [
        ("units.intel.omni", intel("OmniRadius")),
        (
            "units.intel.vision",
            (!grows).then(|| intel("VisionRadius").unwrap_or(VISION)),
        ),
        (
            "units.intel.waterVision",
            swims.then(|| intel("WaterVisionRadius").unwrap_or(VISION)),
        ),
        ("units.intel.radar", intel("RadarRadius")),
        ("units.intel.sonar", intel("SonarRadius")),
        ("units.intel.radarStealth", intel("RadarStealthFieldRadius")),
        ("units.intel.sonarStealth", intel("SonarStealthFieldRadius")),
        ("units.intel.reactivate", intel("ReactivateTime")),
        ("units.intel.mostVision", intel("MaxVisionRadius")),
        ("units.intel.leastVision", intel("MinVisionRadius")),
        ("units.intel.remote", intel("RemoteViewingRadius")),
    ]
    .into_iter()
    .filter_map(|(key, value)| {
        let value = value.filter(|value| *value != 0.)?;
        Some(Item {
            tip: (key == "units.intel.vision" && !tips.is_empty()).then(|| tips.join("\n")),
            ..item(key, plain(value))
        })
    })
    .collect()
}

fn transport(unit: &Unit) -> Option<Content> {
    // Every unit says how it is carried; only a transport carries.
    unit.positive(&["Transport", "AirClass"])
        .or_else(|| unit.values.flag(&["Transport", "AirClass"]).then_some(1.))?;
    items(
        [
            ("SlotsSmall", "units.transport.small"),
            ("Class1Capacity", "units.transport.class1"),
            ("SlotsMedium", "units.transport.medium"),
            ("Class2AttachSize", "units.transport.class2"),
            ("SlotsLarge", "units.transport.large"),
            ("Class3AttachSize", "units.transport.class3"),
        ]
        .into_iter()
        .filter_map(|(name, key)| Some(item(key, plain(unit.positive(&["Transport", name])?))))
        .collect(),
    )
}

fn abilities(unit: &Unit) -> Option<Content> {
    let abilities: Vec<_> = unit
        .abilities
        .iter()
        .map(|ability| {
            let tip = (ability == "Snipemode").then(|| t("units.abilities.snipemode"));
            (ability.clone(), tip)
        })
        .collect();
    (!abilities.is_empty()).then_some(Content::Abilities(abilities))
}

fn veterancy(unit: &Unit, constants: &GameConstants) -> Option<Content> {
    let gained = unit.veterancy(constants)?;
    let mut items = Vec::new();
    if gained.health_varies {
        items.push(item("units.veterancy.maxHealth", "+10%"));
        if gained.healed.is_empty() {
            items.push(item("units.veterancy.heal", grouped(gained.health)));
        }
    } else {
        items.push(item("units.veterancy.health", grouped(gained.health)));
    }
    if gained.regeneration != 0. {
        items.push(item(
            "units.veterancy.regeneration",
            format!("+{}", per_second(gained.regeneration)),
        ));
    }
    if let Some(mass) = gained.mass {
        items.push(item("units.veterancy.mass", plain(mass)));
    }
    let levels = [
        ("units.veterancy.heal", &gained.healed),
        ("units.veterancy.mass", &gained.masses),
    ]
    .into_iter()
    .filter(|(_, values)| !values.is_empty())
    .map(|(key, values)| (t(key), values.iter().map(|value| plain(*value)).collect()))
    .collect();
    Some(Content::Veterancy { items, levels })
}

fn wreckage(unit: &Unit, constants: &GameConstants) -> Option<Content> {
    let wreck = unit.wreckage(constants)?;
    items(
        [
            ("units.wreckage.mass", wreck.mass),
            ("units.wreckage.massInWater", wreck.mass_in_water),
            ("units.wreckage.health", Some(wreck.health)),
        ]
        .into_iter()
        .filter_map(|(key, value)| Some(item(key, grouped(value?))))
        .collect(),
    )
}

fn upgrades(unit: &Unit, constants: &GameConstants) -> Option<Content> {
    let all = unit.enhancements();
    let slots: Vec<Slot> = ["RCH", "Back", "LCH"]
        .into_iter()
        .filter_map(|key| {
            let upgrades: Vec<Upgrade> = all
                .iter()
                .filter(|upgrade| upgrade.slot == key)
                .map(|upgrade| Upgrade {
                    name: upgrade.name.clone(),
                    costs: Costs::of(upgrade.values),
                    items: upgrade_items(upgrade.values, constants),
                    leads_on: upgrade.leads_on,
                })
                .collect();
            (!upgrades.is_empty()).then_some(Slot { key, upgrades })
        })
        .collect();
    (!slots.is_empty()).then_some(Content::Upgrades(slots))
}

fn upgrade_items(values: &LuaTable, constants: &GameConstants) -> Vec<Item> {
    let value = |name: &str| values.number(&[name]).filter(|value| *value != 0.);
    let mut found: Vec<Item> = [
        ("NewMaxRadius", "units.upgrade.range"),
        ("NewRateOfFire", "units.upgrade.rate"),
        (
            "MaintenanceConsumptionPerSecondEnergy",
            "units.upgrade.energyDrain",
        ),
        ("ProductionPerSecondMass", "units.upgrade.massYield"),
        ("ProductionPerSecondEnergy", "units.upgrade.energyYield"),
        ("NewHealth", "units.upgrade.health"),
        ("NewRegenRate", "units.upgrade.regeneration"),
        ("NewOmniRadius", "units.upgrade.omni"),
        ("AdditionalDamage", "units.upgrade.damage"),
        ("NewDamageRadius", "units.upgrade.area"),
        ("NewDamageRadiusMod", "units.upgrade.area"),
        ("NewBuildRate", "units.upgrade.buildRate"),
        ("ShieldMaxHealth", "units.upgrade.shield"),
        ("ShieldRegenRate", "units.upgrade.shieldRegeneration"),
        ("ShieldRegenStartTime", "units.shield.delay"),
        ("ShieldRechargeTime", "units.shield.recharge"),
    ]
    .into_iter()
    .filter_map(|(name, key)| {
        let value = value(name)?;
        Some(item(
            key,
            match name {
                "NewRegenRate" => format!("+{}", per_second(value)),
                "ShieldRegenRate" => per_second(value),
                "ShieldRegenStartTime" | "ShieldRechargeTime" => seconds(value),
                _ => short(value),
            },
        ))
    })
    .collect();
    if let (Some(strength), Some(time)) = (value("ShieldMaxHealth"), value("ShieldRechargeTime")) {
        found.push(item(
            "units.upgrade.rechargeRate",
            per_second(round(strength / time, 2)),
        ));
    }
    if let Some(share) = value("RegenPerSecond") {
        found.push(item(
            "units.upgrade.unitRegeneration",
            format!(
                "+{}",
                per_second(round(share * 100., 2)).replacen('/', "%/", 1)
            ),
        ));
    }
    if let Some(size) = value("ShieldSize").filter(|_| !values.flag(&["PersonalShield"])) {
        found.push(item("units.shield.size", plain(size)));
        found.push(item(
            "units.shield.overspill",
            plain(round(
                values
                    .number(&["ShieldSpillOverDamageMod"])
                    .unwrap_or(constants.shield_overspill),
                2,
            )),
        ));
    }
    found.extend(
        [
            ("Radius", "units.upgrade.radius"),
            ("MaxHealthFactor", "units.upgrade.healthFactor"),
            ("RegenFloor", "units.upgrade.regenFloor"),
            ("RegenCeilingSCU", "units.upgrade.regenCeilingScu"),
            ("RegenCeilingT1", "units.upgrade.regenCeilingT1"),
            ("RegenCeilingT2", "units.upgrade.regenCeilingT2"),
            ("RegenCeilingT3", "units.upgrade.regenCeilingT3"),
            ("RegenCeilingT4", "units.upgrade.regenCeilingT4"),
        ]
        .into_iter()
        .filter_map(|(name, key)| Some(item(key, plain(value(name)?)))),
    );
    found
}

/// A statistic's value for a unit, or why it has none.
pub fn evaluate(
    stat: &Stat,
    store: &Store,
    unit: &Unit,
    values: &LuaTable,
) -> Result<(Vec<String>, Value), String> {
    let names = parse_label(&stat.label)
        .map(|label| label.variables)
        .unwrap_or_default();
    let mut shown = Vec::new();
    let mut variables = Vec::new();
    for name in names {
        let typed = store.variable(stat, &unit.id, &name);
        // A variable can stand for one of the unit's own values.
        let value = if typed.trim_start().starts_with("unit.") {
            Formula::parse(&typed)
                .and_then(|path| path.evaluate(values, &[]))
                .unwrap_or(Value::Undefined)
        } else {
            Value::typed(&typed)
        };
        shown.push(written(&value, stat.shorten).unwrap_or_else(|| "-".into()));
        variables.push((name, value));
    }
    let value = Formula::parse(&stat.formula)
        .and_then(|formula| formula.evaluate(values, &variables))
        .map_err(|error| error.0)?;
    Ok((shown, value))
}

/// A formula's result as text; `None` for one that is no value.
pub fn written(value: &Value, shorten: bool) -> Option<String> {
    match value {
        Value::Number(number) if number.is_finite() => Some(if shorten {
            short(round(*number, 2))
        } else {
            plain(*number)
        }),
        Value::Text(text) => Some(text.clone()),
        Value::Bool(flag) => Some(t(if *flag { "units.yes" } else { "units.no" })),
        Value::Number(_) | Value::Undefined | Value::Table(_) | Value::Math => None,
    }
}

fn custom(unit: &Unit, constants: &GameConstants, store: &Store) -> Vec<Item> {
    let shown: Vec<&Stat> = store
        .preferences
        .stats
        .iter()
        .filter(|stat| !stat.hidden && !stat.label.is_empty() && !stat.formula.is_empty())
        .collect();
    if shown.is_empty() {
        return Vec::new();
    }
    let values = formula::values(unit, constants);
    shown
        .into_iter()
        .filter_map(|stat| {
            let (variables, value) = match evaluate(stat, store, unit, &values) {
                Ok((variables, value)) => (variables, written(&value, stat.shorten)),
                Err(_) => (Vec::new(), None),
            };
            if value.is_none() && !stat.always_shown {
                return None;
            }
            let label = match parse_label(&stat.label) {
                Ok(label) if !variables.is_empty() => {
                    format!("{}{}{}", label.before, variables.join(", "), label.after)
                }
                _ => stat.label.clone(),
            };
            Some(Item {
                label,
                value: value.unwrap_or_else(|| "\u{2014}".into()),
                tip: None,
                wide: stat.full_line,
                stat: (!variables.is_empty()).then_some(stat.id),
            })
        })
        .collect()
}

/// A line across a row of cards: one section, or two that share the width.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The cards the line runs across.
    pub cards: std::ops::Range<usize>,
    pub sections: Vec<SectionKind>,
    pub last: bool,
}

/// Lay the cards out in rows of `per_row`, with the same section of every
/// card in a row on the same line, so their values stand side by side.
pub fn lines(cards: &[Card], per_row: usize, compact: bool) -> Vec<Line> {
    let mut result = Vec::new();
    for start in (0..cards.len()).step_by(per_row.max(1)) {
        let range = start..(start + per_row.max(1)).min(cards.len());
        let row = &cards[range.clone()];
        let mut left: Vec<(SectionKind, bool)> = std::iter::once(SectionKind::Header)
            .chain(SectionKind::OPTIONAL)
            .filter_map(|kind| {
                let mut own = row.iter().filter_map(|card| card.section(kind)).peekable();
                own.peek()?;
                Some((kind, compact && own.all(Content::is_compact)))
            })
            .collect();
        // What only some of the cards have goes last, so nobody's card has a
        // hole in the middle.
        left.sort_by_key(|(kind, _)| row.iter().any(|card| card.section(*kind).is_none()));
        while !left.is_empty() {
            let (kind, narrow) = left.remove(0);
            let mut sections = vec![kind];
            if narrow {
                if let Some(next) = left.iter().position(|(_, narrow)| *narrow) {
                    sections.push(left.remove(next).0);
                }
            }
            result.push(Line {
                cards: range.clone(),
                sections,
                last: left.is_empty(),
            });
        }
    }
    result
}

/// The names of the costs a value can be set against, as choices.
pub fn cost_choices(top: &str, inverted: bool) -> Vec<(Cost, String)> {
    Cost::ALL
        .into_iter()
        .map(|cost| {
            let name = t(cost.label_key());
            let text = if inverted {
                format!("{name} / {top}")
            } else {
                format!("{top} / {name}")
            };
            (cost, text)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::protocol::unit_database::read_unit;

    fn unit(id: &str, body: &str) -> Unit {
        let source = format!(
            r#"UnitBlueprint {{
                Description = "Tank", General = {{ FactionName = "UEF", Icon = "land" }},
                Defense = {{ Health = 300 }}, Economy = {{ BuildCostMass = 100 }}, {body}
            }}"#
        );
        let blueprint = faf_domain::protocol::blueprint::parse_blueprint(&source).unwrap();
        read_unit(id, &blueprint, None, &Default::default()).unwrap()
    }

    #[test]
    fn a_players_statistic_uses_the_units_values() {
        let mut store = Store::default();
        store.preferences.stats = vec![
            Stat {
                id: 1,
                label: "worth(X)".into(),
                formula: "unit.Defense.Health / unit.Economy.BuildCostMass * X".into(),
                variables: [("X".to_owned(), "2".to_owned())].into(),
                ..Stat::default()
            },
            Stat {
                id: 2,
                label: "gone".into(),
                formula: "unit.Air.MaxAirspeed".into(),
                ..Stat::default()
            },
        ];
        let unit = unit("UEL0001", "");
        let items = custom(&unit, &GameConstants::default(), &store);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].label, "worth(2)");
        assert_eq!(items[0].value, "6");
        assert_eq!(items[0].stat, Some(1));
        store.preferences.stats[1].always_shown = true;
        assert_eq!(custom(&unit, &GameConstants::default(), &store).len(), 2);
    }

    #[test]
    fn cards_in_a_row_share_their_lines() {
        let store = Store::default();
        let constants = GameConstants::default();
        let plain = unit("UEL0001", "Intel = { VisionRadius = 20 }");
        let long = unit(
            "UEL0002",
            "Intel = { VisionRadius = 20, RadarRadius = 5, SonarRadius = 5, OmniRadius = 5 },
             Physics = { MaxSpeed = 3 }",
        );
        let cards = vec![
            Card::new(0, &plain, &constants, &store),
            Card::new(1, &long, &constants, &store),
        ];
        let kinds = |lines: Vec<Line>| -> Vec<Vec<SectionKind>> {
            lines.into_iter().map(|line| line.sections).collect()
        };
        // Beside a long Intel section the short one takes the whole width too.
        let together = kinds(lines(&cards, 2, true));
        assert!(together.contains(&vec![SectionKind::Intel]));
        let apart = lines(&cards, 1, true);
        assert_eq!(apart.iter().filter(|line| line.last).count(), 2);
        assert!(kinds(lines(&cards, 2, false))
            .iter()
            .all(|line| line.len() == 1));
    }
}
