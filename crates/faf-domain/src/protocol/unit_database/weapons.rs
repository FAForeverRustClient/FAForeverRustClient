//! What a weapon does: its damage per shot, its firing cycle and its DPS.
//!
//! The cycle is the FAF unit database's (`dps/calculations.js`,
//! FAForever/etfreeman-db, MIT), which follows the game's own unit view and
//! its weapon states more closely than the view itself: racks fired in turn,
//! charge and reload times, and the extra wait of a weapon that goes back to
//! idle between shots. The unit history keeps to what the view prints, so
//! the two can differ for such a weapon.

use std::collections::HashMap;

use crate::protocol::blueprint::{LuaTable, LuaValue};
use crate::protocol::unit_history::without_localization;

use super::constants::{after, number_after};
use super::projectiles::{fragment_count, overlay, projectile_key, Projectile, Split};
use super::Ammunition;

#[derive(Debug, Clone, PartialEq)]
pub struct Nuke {
    pub inner_damage: f64,
    pub inner_radius: f64,
    pub outer_damage: f64,
    pub outer_radius: f64,
}

/// Damage dealt over time after the hit.
#[derive(Debug, Clone, PartialEq)]
pub struct DamageOverTime {
    /// Damage at the moment of impact.
    pub instant: f64,
    /// Damage over time, all ticks together.
    pub total: f64,
    pub ticks: f64,
    pub per_tick: f64,
    pub interval: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launched {
    Missiles,
    Torpedoes,
    DepthCharges,
    AntiTorpedoes,
    AntiMissiles,
}

/// How a weapon's shots make up its cycle.
#[derive(Debug, Clone, PartialEq)]
pub enum Cycle {
    Beam {
        ticks: f64,
        damage: f64,
        reload: f64,
        total: f64,
    },
    Salvo {
        shots: f64,
        /// Pieces each shot splits into.
        split: Option<u32>,
        /// Projectiles fired with each shot, where they count one by one.
        each: Option<f64>,
        damage: f64,
        firing: f64,
        reload: f64,
        cycle: f64,
    },
    Fragments {
        projectiles: f64,
        fragments: f64,
        damage: f64,
    },
    Launch {
        count: f64,
        what: Launched,
    },
    /// Several projectiles with damage over time, all at once.
    Together {
        count: f64,
    },
}

/// What a projectile does besides its damage.
#[derive(Debug, Clone, PartialEq)]
pub enum Extra {
    SplitsWhenDestroyed {
        children: u32,
        damage: f64,
        radius: f64,
    },
    DeflectsTorpedoes {
        limit: f64,
        radius: f64,
    },
    DeflectsMissiles {
        limit: f64,
        radius: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StunTrigger {
    Fire,
    Impact,
    Death,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StunTarget {
    pub allowed: Vec<String>,
    pub excepted: Vec<String>,
    pub radius: Option<f64>,
    pub seconds: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stun {
    pub trigger: StunTrigger,
    pub targets: Vec<StunTarget>,
    /// The Aeon commander's, which is shorter the further the target is and
    /// as wide as its gun's blast.
    pub fades_with_range: bool,
    /// The upgrade that brings the stun.
    pub upgrade: Option<&'static str>,
}

/// Damage bought with stored energy.
#[derive(Debug, Clone, PartialEq)]
pub struct Overcharge {
    pub min_damage: f64,
    pub max_damage: f64,
    pub commander_damage: f64,
    pub structure_damage: f64,
    /// The share of the stored energy one shot can take.
    pub energy_share: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Weapon {
    pub name: String,
    pub label: String,
    /// The blueprint's `WeaponCategory`, with torpedoes and depth charges
    /// told apart.
    pub category: String,
    /// The line it is listed in: `Direct`, `Anti-Air`, `Torpedo`, ...
    pub group: String,
    pub damage: f64,
    pub damage_radius: Option<f64>,
    pub nuke: Option<Nuke>,
    pub min_range: Option<f64>,
    pub range: Option<f64>,
    pub dps: Option<f64>,
    pub dps_to_shields: Option<f64>,
    /// Everything one projectile deals.
    pub shot_damage: f64,
    pub shield_damage: f64,
    /// Projectiles per cycle.
    pub shots: f64,
    /// Seconds per cycle; `None` for a weapon without one.
    pub cycle_time: Option<f64>,
    /// Fired once and gone: a death blast, a bomb that carries itself.
    pub once: bool,
    pub dot_time: Option<f64>,
    pub dot: Option<DamageOverTime>,
    pub beam: bool,
    pub muzzle_velocity: Option<f64>,
    pub randomness: Option<f64>,
    pub randomness_moving: Option<f64>,
    pub tolerance: Option<f64>,
    pub yaw: Option<f64>,
    pub unpack: Option<(f64, f64)>,
    /// The unit has to stand still to unpack.
    pub deploys: bool,
    /// Health of the projectile, which point defence has to shoot down.
    pub projectile_health: Option<f64>,
    pub ammunition: Option<Ammunition>,
    pub fires_on_death: bool,
    pub tractor: bool,
    pub cycle: Option<Cycle>,
    pub extras: Vec<Extra>,
    pub stun: Option<Stun>,
    /// Water layers a torpedo is limited to; empty when it reaches all.
    pub only_layers: Vec<&'static str>,
    pub energy_required: Option<f64>,
    pub energy_drain: Option<f64>,
    pub overcharge: Option<Overcharge>,
    /// What the game's developers wrote about it.
    pub note: Option<String>,
}

/// The weapons of a unit that share a line.
#[derive(Debug, Clone, PartialEq)]
pub struct WeaponGroup {
    pub name: String,
    pub weapons: Vec<Weapon>,
}

/// To one decimal, ties to even, as the game's `MATH_IRound` leaves a tick.
fn tenth(value: f64) -> f64 {
    (value * 10.0).round_ties_even() / 10.0
}

/// A delay cut to whole ticks, and at least one if there is any.
fn delay(value: f64) -> f64 {
    if value > 0.0 {
        ((10.0 * value).trunc() / 10.0).max(0.1)
    } else {
        0.0
    }
}

/// The numbers of a weapon blueprint the calculations run on.
struct Raw<'a> {
    table: &'a LuaTable,
    /// Muzzles per rack; a rack without a list has one.
    racks: Vec<Option<usize>>,
    fragments: f64,
}

struct Timing {
    shots: f64,
    seconds: Option<f64>,
}

impl Raw<'_> {
    fn new(table: &LuaTable, fragments: f64) -> Raw<'_> {
        let racks = table
            .table(&["RackBones"])
            .map(|racks| {
                racks
                    .sequence()
                    .filter_map(LuaValue::as_table)
                    .map(|rack| {
                        rack.table(&["MuzzleBones"])
                            .map(|bones| bones.sequence().count())
                    })
                    .collect()
            })
            .unwrap_or_default();
        Raw {
            table,
            racks,
            fragments,
        }
    }

    fn get(&self, name: &str) -> f64 {
        self.table.number(&[name]).unwrap_or(0.0)
    }

    fn cooldown(&self) -> Option<f64> {
        let tractor = self.get("TractorDamageInterval");
        let ticks = if tractor != 0.0 {
            tractor
        } else {
            let rate = self.get("RateOfFire");
            if rate <= 0.0 {
                return None;
            }
            tenth(10.0 / rate)
        };
        Some((ticks / 10.0).max(0.1))
    }

    fn together(&self) -> bool {
        self.table.flag(&["RackFireTogether"])
    }

    fn racks_to_fire(&self) -> usize {
        let racks = self.racks.len();
        if !self.together() && self.get("MuzzleSalvoDelay") > 0.0 {
            self.table
                .number(&["RackSalvoSize"])
                .map_or(racks, |size| racks.min(size.max(0.0) as usize))
        } else {
            racks
        }
    }

    /// Several racks that fire one shot each, one rack after the other.
    fn alternates(&self) -> bool {
        self.racks_to_fire() > 1
            && !self.together()
            && self.racks.iter().all(|rack| rack.is_none_or(|n| n == 1))
            && self.get("MuzzleSalvoDelay") == 0.0
            && self.get("RackSalvoReloadTime") == 0.0
    }

    /// Such a weapon that also charges: past its last rack it returns to
    /// idle, which costs another period (`DefaultProjectileWeapon.lua`).
    fn returns_to_idle(&self, cooldown: f64) -> bool {
        let charge = delay(self.get("RackSalvoChargeTime"));
        self.alternates()
            && charge > 0.0
            && cooldown > charge + delay(self.get("MuzzleChargeDelay"))
    }

    fn timing(&self) -> Timing {
        let cooldown = self.cooldown();
        // Counting the shots needs no rate of fire.
        let wait = cooldown.unwrap_or(0.1);
        let charge = delay(self.get("RackSalvoChargeTime"));
        let reload = delay(self.get("RackSalvoReloadTime"));
        let per_muzzle = delay(self.get("MuzzleSalvoDelay")) + delay(self.get("MuzzleChargeDelay"));
        let salvo = match self.get("MuzzleSalvoSize") {
            0.0 => 1.0,
            size => size,
        };
        let racks = self.racks_to_fire();
        let (mut shots, mut seconds, mut firing) = (0.0, 0.0, 0.0);
        if self.racks.is_empty() {
            shots = salvo;
        }
        for (index, rack) in self.racks.iter().take(racks).enumerate() {
            let muzzles = if self.get("MuzzleSalvoDelay") == 0.0 {
                rack.map_or(1.0, |count| count as f64)
            } else {
                salvo
            };
            shots += muzzles;
            firing += muzzles * per_muzzle;
            if !self.together() && index + 1 != racks {
                seconds += if wait <= firing + charge {
                    firing + charge + (wait - firing - charge).max(0.1)
                } else {
                    wait
                };
                firing = 0.0;
            }
        }
        let idles = self.returns_to_idle(wait);
        if wait <= firing + charge + reload {
            seconds += firing + reload + charge + (wait - firing - charge - reload).max(0.1);
        } else {
            seconds += wait + if idles { wait.max(charge) } else { 0.0 };
        }
        if self.alternates() && !idles && shots > 0.0 {
            seconds /= shots;
            shots = 1.0;
        }
        let fired_by_hand = self.table.get("WeaponUnpackAnimation").is_some()
            && (self.get("NukeInnerRingDamage") != 0.0 || self.table.flag(&["ManualFire"]));
        Timing {
            shots,
            seconds: cooldown.filter(|_| !fired_by_hand).map(|_| seconds),
        }
    }

    fn beam_ticks(&self) -> Option<f64> {
        let lifetime = self.get("BeamLifetime");
        (lifetime > 0.0).then(|| {
            let ticks = tenth(lifetime * 10.0).floor();
            let pause = tenth(self.get("BeamCollisionDelay") * 10.0).floor();
            1.0 + (ticks / (pause + 1.0)).floor()
        })
    }

    fn shot_damage(&self, to_shields: bool) -> f64 {
        let mut damage = match self.get("TractorDamage") {
            0.0 => self.get("Damage"),
            tractor => tractor,
        };
        if self.get("NukeInnerRingDamage") != 0.0 {
            return damage + self.get("NukeInnerRingDamage") + self.get("NukeOuterRingDamage");
        }
        if to_shields {
            damage += self.get("DamageToShields");
        }
        if let Some(ticks) = self.beam_ticks() {
            return damage * ticks;
        }
        let pulses = self.get("DoTPulses");
        damage = damage * if pulses == 0.0 { 1.0 } else { pulses } + self.get("InitialDamage");
        if self.fragments > 0.0 {
            damage *= self.fragments;
        }
        damage
    }

    fn dot(&self) -> Option<DamageOverTime> {
        if self.table.get("BeamLifetime").is_some() {
            return None;
        }
        let on_impact = if self.table.flag(&["DoTDelayFirstPulse"]) {
            0.0
        } else {
            1.0
        };
        let ticks = self.get("DoTPulses").max(1.0) - on_impact;
        (ticks > 0.0).then(|| DamageOverTime {
            instant: on_impact * self.get("Damage") + self.get("InitialDamage"),
            total: self.get("Damage") * ticks,
            ticks,
            per_tick: self.get("Damage"),
            interval: self.get("DoTTime") / ticks,
        })
    }
}

pub(super) fn read_weapons(
    unit: &str,
    blueprint: &LuaTable,
    script: Option<&str>,
    projectiles: &HashMap<String, Projectile>,
) -> Vec<Weapon> {
    let Some(list) = blueprint.table(&["Weapon"]) else {
        return Vec::new();
    };
    let split_damage = blueprint.table(&["SplitDamage"]);
    let mut weapons: Vec<Weapon> = list
        .sequence()
        .filter_map(LuaValue::as_table)
        .map(|table| read_weapon(unit, table, split_damage, projectiles))
        .collect();
    if let Some(stun) = death_stun(blueprint) {
        if let Some(weapon) = weapons.iter_mut().find(|w| w.label == "DeathWeapon") {
            weapon.stun.get_or_insert(stun);
        }
    }
    if let Some(weapon) = weapons.iter_mut().find(|w| w.label == "DeathStun") {
        if let Some(stun) = script.and_then(scripted_stun) {
            weapon.stun.get_or_insert(stun);
        }
    }
    weapons
}

fn read_weapon(
    unit: &str,
    table: &LuaTable,
    split_damage: Option<&LuaTable>,
    projectiles: &HashMap<String, Projectile>,
) -> Weapon {
    let projectile = table
        .string(&["ProjectileId"])
        .and_then(projectile_key)
        .and_then(|key| projectiles.get(&key));
    let noted;
    let table = match projectile.filter(|projectile| !projectile.noted.is_empty()) {
        Some(projectile) => {
            noted = overlay(table, &projectile.noted);
            &noted
        }
        None => table,
    };
    // The Fire Beetle's own contact weapon deals a token point.
    let muted;
    let table = if unit == "XRL0302"
        && table.string(&["WeaponCategory"]) == Some("Kamikaze")
        && table.number(&["Damage"]) == Some(1.0)
    {
        muted = overlay(table, &[("Damage".into(), LuaValue::Number(0.0))]);
        &muted
    } else {
        table
    };
    let raw = Raw::new(
        table,
        projectile.map_or(0.0, |projectile| fragment_count(projectile, projectiles)),
    );
    let some = |name: &str| table.number(&[name]).filter(|value| *value != 0.0);
    let text = |name: &str| table.string(&[name]).unwrap_or_default();

    let name = without_localization(table.string(&["DisplayName"])).unwrap_or_default();
    let mut category = text("WeaponCategory").to_owned();
    if category == "Anti Navy" {
        let fired = projectile
            .and_then(|own| own.child.as_deref())
            .and_then(|key| projectiles.get(key))
            .filter(|child| !child.categories.is_empty())
            .or(projectile);
        let torpedo =
            fired.is_some_and(|fired| fired.categories.iter().any(|name| name == "TORPEDO"));
        category = if torpedo { "Torpedo" } else { "Depth charge" }.to_owned();
    }
    let fires_on_death = table.flag(&["FireOnDeath"]) || category == "Death";
    let group = group_name(unit, table, &name, &category);
    let once = fires_on_death || matches!(group.as_str(), "Kamikaze" | "Death" | "Teleport");

    let timing = raw.timing();
    let shot_damage = raw.shot_damage(false);
    let has_dps = some("RateOfFire").is_some()
        && !table.flag(&["ForceSingleFire"])
        && !fires_on_death
        && !matches!(category.as_str(), "Teleport" | "Kamikaze");
    let dps = |damage: f64| {
        timing
            .seconds
            .filter(|_| has_dps)
            .map(|seconds| damage * timing.shots / seconds)
    };
    let to_shields = some("DamageToShields");
    let layers = target_layers(table, &category);
    let nuke = some("NukeInnerRingDamage").map(|inner_damage| Nuke {
        inner_damage,
        inner_radius: raw.get("NukeInnerRingRadius"),
        outer_damage: raw.get("NukeOuterRingDamage"),
        outer_radius: raw.get("NukeOuterRingRadius"),
    });
    let defends_against = |what: &str| {
        category == "Defense"
            && text("TargetRestrictOnlyAllow")
                .to_ascii_lowercase()
                .contains(what)
    };
    let children = projectile.and_then(|own| own.children.filter(|count| *count > 0));
    let splits = projectile
        .filter(|_| children.is_some())
        .and_then(|own| own.split);
    let split_in_water = children.filter(|_| splits == Some(Split::EnteringWater));

    let mut extras = Vec::new();
    if let (Some(Split::Destroyed), Some(children), Some(damage)) = (splits, children, split_damage)
    {
        extras.push(Extra::SplitsWhenDestroyed {
            children,
            damage: damage.number(&["DamageAmount"]).unwrap_or(0.0),
            radius: damage.number(&["DamageRadius"]).unwrap_or(0.0),
        });
    }
    if let Some(limit) = table
        .number(&["DepthCharge", "ProjectilesToDeflect"])
        .filter(|limit| *limit > 0.0)
    {
        extras.push(Extra::DeflectsTorpedoes {
            limit,
            radius: table.number(&["DepthCharge", "Radius"]).unwrap_or(0.0),
        });
    }
    if projectile.is_some_and(|own| own.deflects_missiles) {
        // Written into the projectile's script rather than its blueprint.
        extras.push(Extra::DeflectsMissiles {
            limit: 3.0,
            radius: 23.0,
        });
    }

    let launched = if category == "Missile" {
        Some(Launched::Missiles)
    } else if category == "Torpedo" {
        Some(Launched::Torpedoes)
    } else if category == "Depth charge" {
        Some(Launched::DepthCharges)
    } else if defends_against("torpedo") {
        Some(Launched::AntiTorpedoes)
    } else if projectile.is_some_and(|own| own.deflects_missiles) {
        Some(Launched::AntiMissiles)
    } else {
        None
    };
    let dot = raw.dot();
    let cycle = if nuke.is_some() || once {
        None
    } else {
        timing.seconds.and_then(|seconds| {
            describe_cycle(
                &raw,
                timing.shots,
                seconds,
                shot_damage,
                split_in_water,
                launched,
                dot.is_some(),
            )
        })
    };

    Weapon {
        label: text("Label").to_owned(),
        damage: raw.get("Damage"),
        damage_radius: some("DamageRadius"),
        min_range: some("MinRadius"),
        range: table.number(&["MaxRadius"]),
        dps: dps(shot_damage),
        dps_to_shields: to_shields.and_then(|_| dps(raw.shot_damage(true))),
        shot_damage,
        shield_damage: to_shields.unwrap_or(0.0),
        shots: timing.shots,
        cycle_time: timing.seconds,
        once,
        dot_time: some("DoTTime"),
        dot,
        beam: table.get("BeamLifetime").is_some(),
        muzzle_velocity: table.number(&["MuzzleVelocity"]),
        randomness: some("FiringRandomness"),
        randomness_moving: some("FiringRandomnessWhileMoving"),
        tolerance: table.number(&["FiringTolerance"]),
        yaw: table.number(&["TurretYawRange"]),
        unpack: some("WeaponUnpackAnimationDuration").map(|unpack| {
            (
                unpack,
                table
                    .number(&["WeaponPackAnimationDuration"])
                    .unwrap_or(unpack),
            )
        }),
        deploys: table.flag(&["WeaponUnpackLocksMotion"]),
        projectile_health: projectile
            .map(|own| own.health)
            .filter(|health| *health > 0.0),
        ammunition: projectile
            .filter(|own| own.has_cost())
            .map(|own| Ammunition {
                name: own
                    .description
                    .clone()
                    .unwrap_or_else(|| name.replace("Launcher", ""))
                    .replace("AEON", "Aeon")
                    .replace("CYBRAN", "Cybran"),
                mass: own.mass,
                energy: own.energy,
                build_time: own.build_time,
            }),
        fires_on_death,
        tractor: some("TractorDamage").is_some(),
        cycle,
        extras,
        stun: impact_stun(unit, table),
        only_layers: layers,
        energy_required: some("EnergyRequired").filter(|energy| *energy > 0.0),
        energy_drain: some("EnergyDrainPerSecond").filter(|energy| *energy > 0.0),
        overcharge: table.table(&["Overcharge"]).map(|overcharge| {
            let value = |name: &str| overcharge.number(&[name]).unwrap_or(0.0);
            Overcharge {
                min_damage: value("minDamage"),
                max_damage: value("maxDamage"),
                commander_damage: value("commandDamage"),
                structure_damage: value("structureDamage"),
                energy_share: value("energyMult"),
            }
        }),
        note: table.string(&["tooltip"]).map(str::to_owned),
        name,
        category,
        group,
        nuke,
    }
}

fn group_name(unit: &str, table: &LuaTable, name: &str, category: &str) -> String {
    if table.string(&["DamageType"]) == Some("Overcharge") {
        let name = if table.string(&["Label"]) == Some("AutoOverCharge") && !name.contains("Auto") {
            name.replacen("Overcharge", "AutoOvercharge", 1)
        } else {
            name.to_owned()
        };
        return name.replacen("Overcharge", "OC", 1);
    }
    let nuclear = table.number(&["NukeInnerRingRadius"]).unwrap_or(0.0) != 0.0;
    if category == "Missile" && nuclear {
        return "Nuke".into();
    }
    if name == "Sih Energy Rifle Sniper Mode" {
        return "Sniper mode".into();
    }
    if unit == "XRL0302" && table.flag(&["IgnoreIfDisabled"]) {
        return "Death".into();
    }
    if category == "Defense" {
        let targets = table
            .string(&["TargetRestrictOnlyAllow"])
            .unwrap_or_default()
            .to_ascii_lowercase();
        if targets.contains("missile") {
            return "Anti-Missile".into();
        }
        if targets.contains("torpedo") {
            return "Anti-Torpedo".into();
        }
    }
    match category {
        "Direct Fire" | "Direct Fire Naval" | "Direct Fire Experimental" => "Direct",
        "Anti Air" => "Anti-Air",
        other => other,
    }
    .to_owned()
}

fn describe_cycle(
    raw: &Raw<'_>,
    shots: f64,
    seconds: f64,
    shot_damage: f64,
    split: Option<u32>,
    launched: Option<Launched>,
    has_dot: bool,
) -> Option<Cycle> {
    if let Some(ticks) = raw.beam_ticks() {
        let damage = raw.get("Damage") * shots;
        return Some(Cycle::Beam {
            ticks,
            damage,
            reload: (seconds - ticks * 0.1).max(0.0),
            total: damage * ticks,
        });
    }
    let pieces = f64::from(split.unwrap_or(1));
    let charge = raw.get("MuzzleChargeDelay");
    let salvo = raw.get("MuzzleSalvoDelay") > 0.0;
    let in_turn = raw.racks.len() > 1 && !raw.together();
    let one_rack = raw.racks.len() == 1 && raw.racks[0].unwrap_or(0) > 1 && charge > 0.0;
    if shots > 1.0 && salvo {
        let pause = delay(raw.get("MuzzleSalvoDelay"));
        let firing = if charge > 0.0 {
            charge + (shots - 1.0) * (pause + charge)
        } else {
            (shots - 1.0) * pause + 0.1
        };
        return Some(Cycle::Salvo {
            shots,
            split,
            each: None,
            damage: shot_damage / pieces,
            firing,
            reload: seconds - firing,
            cycle: seconds,
        });
    }
    if shots > 1.0 && (in_turn || one_rack) {
        let times = if one_rack {
            shots
        } else {
            raw.racks.len() as f64
        };
        let firing = if one_rack {
            shots * charge
        } else {
            seconds - raw.get("RackSalvoReloadTime")
        };
        let per_shot = shots / times;
        let one_by_one = per_shot > 1.0
            && matches!(
                launched,
                Some(Launched::Torpedoes | Launched::DepthCharges | Launched::AntiTorpedoes)
            );
        return Some(Cycle::Salvo {
            shots: times,
            split,
            each: one_by_one.then_some(per_shot),
            damage: if one_by_one { 1.0 } else { per_shot } * shot_damage / pieces,
            firing,
            reload: seconds - firing,
            cycle: seconds,
        });
    }
    if raw.fragments > 0.0 {
        return Some(Cycle::Fragments {
            projectiles: shots,
            fragments: raw.fragments,
            damage: shot_damage / raw.fragments,
        });
    }
    if shots > 1.0 {
        if has_dot {
            return Some(Cycle::Together { count: shots });
        }
        return launched.map(|what| Cycle::Launch { count: shots, what });
    }
    None
}

/// The water layers a torpedo reaches, where it does not reach all three.
fn target_layers(table: &LuaTable, category: &str) -> Vec<&'static str> {
    if !matches!(category, "Torpedo" | "Depth charge") {
        return Vec::new();
    }
    let mut most: Vec<&str> = Vec::new();
    if let Some(caps) = table.table(&["FireTargetLayerCapsTable"]) {
        for (_, value) in caps.entries() {
            let layers: Vec<&str> = value.as_str().unwrap_or_default().split('|').collect();
            if layers.len() > most.len() {
                most = layers;
            }
        }
    }
    let reached: Vec<&'static str> = ["Seabed", "Sub", "Water"]
        .into_iter()
        .filter(|layer| most.contains(layer))
        .collect();
    if reached.len() == 3 {
        Vec::new()
    } else {
        reached
    }
}

fn tags(text: Option<&str>) -> Vec<String> {
    text.unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether a unit can belong to both categories.
fn can_overlap(one: &str, other: &str) -> bool {
    const TECHS: [&str; 6] = [
        "TECH1",
        "TECH2",
        "TECH3",
        "EXPERIMENTAL",
        "COMMAND",
        "SUBCOMMANDER",
    ];
    const LAYERS: [&str; 3] = ["AIR", "LAND", "NAVAL"];
    if one == other || one == "ALLUNITS" || other == "ALLUNITS" {
        return true;
    }
    let pair = |a: &str, b: &str| (one == a && other == b) || (one == b && other == a);
    let both = |set: &[&str]| set.contains(&one) && set.contains(&other);
    let with = |name: &str, set: &[&str]| {
        (one == name && set.contains(&other)) || (other == name && set.contains(&one))
    };
    if both(&TECHS) || both(&LAYERS) || pair("MOBILE", "STRUCTURE") || pair("MOBILE", "WALL") {
        return false;
    }
    with("LAND", &TECHS)
        || with("MOBILE", &TECHS)
        || with("AIR", &TECHS[..4])
        || with("NAVAL", &TECHS[..4])
        || with("STRUCTURE", &TECHS[..4])
        || with("SHIELD", &["TECH2", "TECH3", "COMMAND", "SUBCOMMANDER"])
        || with("MOBILE", &["AIR", "LAND", "NAVAL", "SHIELD"])
        || with("LAND", &["STRUCTURE", "WALL", "SHIELD"])
        || with("WALL", &["TECH1", "STRUCTURE"])
}

/// The exceptions that say something: a stun on land units need not list
/// aircraft, and walls and the unstunnable go without saying.
fn told_exceptions(allowed: &[String], excepted: Vec<String>) -> Vec<String> {
    let everything = allowed.is_empty() || allowed.iter().any(|tag| tag == "ALLUNITS");
    let alternatives = allowed.iter().enumerate().any(|(index, one)| {
        allowed[index + 1..]
            .iter()
            .any(|two| !can_overlap(one, two))
    });
    excepted
        .into_iter()
        .filter(|tag| {
            !matches!(tag.as_str(), "UNSTUNABLE" | "WALL")
                && (everything
                    || if alternatives {
                        allowed.iter().any(|one| can_overlap(one, tag))
                    } else {
                        allowed.iter().all(|one| can_overlap(one, tag))
                    })
        })
        .collect()
}

fn stun_target(buff: &LuaTable) -> StunTarget {
    let allowed = tags(buff.string(&["TargetAllow"]));
    let excepted = told_exceptions(&allowed, tags(buff.string(&["TargetDisallow"])));
    StunTarget {
        allowed,
        excepted,
        radius: buff.number(&["Radius"]).filter(|radius| *radius > 0.0),
        seconds: buff.number(&["Duration"]).unwrap_or(0.0),
    }
}

fn stuns(table: &LuaTable) -> Vec<&LuaTable> {
    table
        .table(&["Buffs"])
        .map(|buffs| {
            buffs
                .entries()
                .filter_map(|(_, buff)| buff.as_table())
                .filter(|buff| buff.string(&["BuffType"]) == Some("STUN"))
                .collect()
        })
        .unwrap_or_default()
}

fn impact_stun(unit: &str, table: &LuaTable) -> Option<Stun> {
    let buffs = stuns(table);
    let first = buffs.first()?;
    Some(Stun {
        trigger: if first.flag(&["Add", "OnFire"]) {
            StunTrigger::Fire
        } else {
            StunTrigger::Impact
        },
        targets: buffs.iter().map(|buff| stun_target(buff)).collect(),
        fades_with_range: unit == "UAL0001",
        upgrade: (unit == "URL0301").then_some("EMP Burst"),
    })
}

fn death_stun(blueprint: &LuaTable) -> Option<Stun> {
    let buff = stuns(blueprint)
        .into_iter()
        .find(|buff| buff.flag(&["Add", "OnDeath"]))?;
    Some(Stun {
        trigger: StunTrigger::Death,
        targets: vec![stun_target(buff)],
        fades_with_range: false,
        upgrade: None,
    })
}

/// The Loyalist's stun, which its script gives out as it dies:
/// `GetTrueEnemyUnitsInSphere(..., categories.A - (categories.B + ...))` and
/// `SetStunned(1.5)`.
fn scripted_stun(script: &str) -> Option<Stun> {
    let body = after(script, "OnKilled = function")?;
    let seconds = number_after(body, "SetStunned(")?;
    let call = after(body, "GetTrueEnemyUnitsInSphere(")?;
    let (mut allowed, mut excepted) = (Vec::new(), Vec::new());
    let mut signs = vec![true];
    let mut adds = true;
    let mut rest = call;
    while let Some(letter) = rest.chars().next() {
        if let Some(tail) = rest.strip_prefix("categories.") {
            let end = tail
                .find(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_')
                .unwrap_or(tail.len());
            let kept = adds == *signs.last()?;
            if kept { &mut allowed } else { &mut excepted }.push(tail[..end].to_owned());
            rest = &tail[end..];
            continue;
        }
        match letter {
            '+' => adds = true,
            '-' => adds = false,
            ',' => adds = true,
            '(' => {
                let sign = adds == *signs.last()?;
                signs.push(sign);
                adds = true;
            }
            ')' => {
                signs.pop();
                if signs.is_empty() {
                    break;
                }
            }
            _ => {}
        }
        rest = &rest[letter.len_utf8()..];
    }
    if allowed.is_empty() {
        return None;
    }
    let excepted = told_exceptions(&allowed, excepted);
    Some(Stun {
        trigger: StunTrigger::Death,
        targets: vec![StunTarget {
            allowed,
            excepted,
            radius: None,
            seconds,
        }],
        fades_with_range: false,
        upgrade: None,
    })
}

/// The weapons worth a line, by what they are for, the strongest first.
pub(super) fn grouped(weapons: Vec<Weapon>) -> Vec<WeaponGroup> {
    let mut groups: Vec<WeaponGroup> = Vec::new();
    for weapon in weapons {
        if weapon.dps.unwrap_or(0.0) == 0.0 && weapon.shot_damage == 0.0 && weapon.stun.is_none() {
            continue;
        }
        match groups.iter_mut().find(|group| group.name == weapon.group) {
            Some(group) => group.weapons.push(weapon),
            None => groups.push(WeaponGroup {
                name: weapon.group.clone(),
                weapons: vec![weapon],
            }),
        }
    }
    let strength = |weapon: &Weapon| weapon.dps.unwrap_or(0.0);
    for group in &mut groups {
        group
            .weapons
            .sort_by(|a, b| strength(b).total_cmp(&strength(a)));
    }
    groups.sort_by(|a, b| {
        let total = |group: &WeaponGroup| group.weapons.iter().map(strength).sum::<f64>();
        total(b).total_cmp(&total(a))
    });
    groups
}
