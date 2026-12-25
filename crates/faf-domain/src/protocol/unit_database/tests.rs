use std::collections::HashMap;

use super::catalogue::{by_tier, by_type, Search, SearchField, Section};
use super::constants::ConstantSources;
use super::formula::{parse_label, values, Formula, LabelError, Value};
use super::projectiles::Projectile;
use super::weapons::{Cycle, Weapon};
use super::*;
use crate::protocol::blueprint::parse_blueprint;

fn unit(id: &str, faction: &str, categories: &str, description: &str, more: &str) -> Unit {
    let source = format!(
        r#"UnitBlueprint {{
            Categories = {{ {categories} }},
            Description = "<LOC x>{description}",
            General = {{ FactionName = "{faction}" }},
            {more}
        }}"#
    );
    read_unit(
        id,
        &parse_blueprint(&source).unwrap(),
        None,
        &HashMap::new(),
    )
    .unwrap()
}

fn tank(weapon: &str) -> Unit {
    unit(
        "UEL0201",
        "UEF",
        r#""MOBILE", "LAND", "TECH1", "DIRECTFIRE""#,
        "Medium Tank",
        &format!(
            r#"Defense = {{ Health = 300, MaxHealth = 300 }},
            Economy = {{ BuildCostMass = 50, BuildCostEnergy = 250, BuildTime = 250 }},
            Weapon = {{ {weapon} }},"#
        ),
    )
}

fn only_weapon(unit: &Unit) -> &Weapon {
    &unit.weapons[0].weapons[0]
}

const GUN: &str = r#"{ Damage = 24, RateOfFire = 0.5, MaxRadius = 18, DisplayName = "Gauss",
    WeaponCategory = "Direct Fire", RackBones = { { MuzzleBones = { "A" } } } }"#;

#[test]
fn a_unit_is_named_by_faction_tech_and_kind() {
    let tank = tank(GUN);
    assert_eq!(tank.faction, "uef");
    assert_eq!(tank.class, Some(UnitClass::Land));
    assert_eq!((tank.tech, tank.has_tech), (1, true));
    assert_eq!(tank.max_health(), 300.);
}

#[test]
fn units_that_cannot_be_built_are_left_out() {
    let blueprint = parse_blueprint(
        r#"UnitBlueprint { Categories = { "TECH1" }, Description = "x",
            General = { FactionName = "UEF" } }"#,
    )
    .unwrap();
    assert!(read_unit("UEB5204", &blueprint, None, &HashMap::new()).is_none());
}

#[test]
fn damage_per_second_follows_the_rate_of_fire() {
    let tank = tank(GUN);
    let gun = only_weapon(&tank);
    assert_eq!(gun.group, "Direct");
    assert_eq!(gun.dps, Some(12.));
    assert_eq!(gun.cycle_time, Some(2.));
    assert_eq!((gun.shots, gun.shot_damage), (1., 24.));
    assert_eq!(gun.dps_to_shields, None);
}

#[test]
fn a_fragment_projectile_deals_its_damage_once_per_piece() {
    let projectiles = HashMap::from([(
        "shell".to_owned(),
        Projectile {
            fragments: 4.,
            ..Projectile::default()
        },
    )]);
    let source = r#"UnitBlueprint {
        Categories = { "MOBILE", "LAND", "TECH1" }, Description = "Artillery",
        General = { FactionName = "UEF" },
        Weapon = { { Damage = 10, RateOfFire = 1, MaxRadius = 30, DisplayName = "Mortar",
            WeaponCategory = "Artillery", ProjectileId = "/projectiles/shell/shell_proj.bp",
            RackBones = { { MuzzleBones = { "A" } } } } },
    }"#;
    let unit = read_unit(
        "UEL0103",
        &parse_blueprint(source).unwrap(),
        None,
        &projectiles,
    )
    .unwrap();
    assert_eq!(only_weapon(&unit).dps, Some(40.));
    assert!(only_weapon(&unit)
        .cycle
        .as_ref()
        .is_some_and(|cycle| match cycle {
            Cycle::Fragments { fragments, .. } => *fragments == 4.,
            Cycle::Salvo { split, .. } => *split == Some(4),
            _ => false,
        }));
}

#[test]
fn an_upgrade_is_followed_by_the_one_that_needs_it() {
    let unit = unit(
        "UEL0001",
        "UEF",
        r#""MOBILE", "LAND", "COMMAND""#,
        "Armored Command Unit",
        r#"Enhancements = {
            Alone = { Name = "Alone", Slot = "Back", BuildCostMass = 1 },
            Second = { Name = "Second", Slot = "LCH", Prerequisite = "First", BuildCostMass = 1 },
            First = { Name = "First", Slot = "LCH", BuildCostMass = 1 },
            FirstRemove = { Name = "Remove", Slot = "LCH", RemoveEnhancements = { "First" } },
        },"#,
    );
    let upgrades = unit.enhancements();
    let names: Vec<_> = upgrades.iter().map(|own| own.name.as_str()).collect();
    let place = |name: &str| names.iter().position(|own| *own == name).unwrap();
    assert_eq!(names.len(), 3);
    assert_eq!(place("Second"), place("First") + 1);
    assert!(upgrades[place("First")].leads_on);
    assert!(!upgrades[place("Second")].leads_on);
}

#[test]
fn a_transport_lists_only_what_its_slots_hold() {
    let constants = GameConstants::default();
    let transport = |slots: &str, category: &str| {
        unit(
            "UEA0107",
            "UEF",
            &format!(r#""MOBILE", "AIR", "TECH1", "TRANSPORTATION"{category}"#),
            "Light Air Transport",
            &format!("Transport = {{ {slots} }},"),
        )
    };
    assert_eq!(
        transport("SlotsSmall = 6, SlotsMedium = 2, SlotsLarge = 0", "").slowed_by(&constants),
        [(Cargo::Tech1, 0.15), (Cargo::Tech2, 0.3)]
    );
    let all: Vec<_> = transport("AirClass = true", r#", "CANTRANSPORTCOMMANDER""#)
        .slowed_by(&constants)
        .into_iter()
        .map(|(cargo, _)| cargo)
        .collect();
    assert_eq!(all.len(), 6);
    assert!(tank(GUN).slowed_by(&constants).is_empty());
}

#[test]
fn constants_come_from_the_game_and_fall_back_to_the_usual_ones() {
    let read = GameConstants::read(&ConstantSources {
        version: "local Version = '3900' --[[ x ]]".into(),
        shield: "self.Mod = spec.ShieldSpillOverDamageMod or 0.2".into(),
        blueprints: "if unit.Physics and not unit.Physics.TransportSpeedReduction then
            if isLand and isTech1 then
                unit.Physics.TransportSpeedReduction = 0.25
            elseif isLand and isTech2 then
                unit.Physics.TransportSpeedReduction = 0.5"
            .into(),
        ..ConstantSources::default()
    });
    let usual = GameConstants::default();
    assert_eq!(read.version, "3900");
    assert_eq!(read.shield_overspill, 0.2);
    assert_eq!(read.shield_recharge_time, usual.shield_recharge_time);
    assert_eq!(read.cargo[0], (Cargo::Tech1, 0.25));
    assert_eq!(read.cargo[1], (Cargo::Tech2, 0.5));
    assert_eq!(read.cargo[2..], usual.cargo[2..]);
}

#[test]
fn both_overviews_hold_every_unit_once() {
    let units = [
        tank(GUN),
        unit(
            "URL0107",
            "Cybran",
            r#""MOBILE", "LAND", "TECH1", "DIRECTFIRE""#,
            "Assault Bot",
            "",
        ),
        unit(
            "UEB1103",
            "UEF",
            r#""STRUCTURE", "TECH1", "ECONOMIC", "MASSEXTRACTION""#,
            "Mass Extractor",
            "",
        ),
    ];
    let all: Vec<&Unit> = units.iter().collect();
    for shelves in [by_tier(&all), by_type(&all, &units)] {
        let mut ids: Vec<&str> = shelves
            .iter()
            .flat_map(|shelf| &shelf.blocks)
            .flat_map(|block| &block.rows)
            .flat_map(|row| &row.units)
            .map(|unit| unit.id.as_str())
            .collect();
        ids.sort_unstable();
        assert_eq!(ids, ["UEB1103", "UEL0201", "URL0107"]);
    }
    assert!(by_tier(&all)
        .iter()
        .any(|shelf| shelf.section == Section::Land));
}

#[test]
fn a_search_combines_and_excludes() {
    let tank = tank(GUN);
    let finds = |text: &str| {
        Search::parse(text)
            .unwrap()
            .finds(&tank, &SearchField::DEFAULT)
    };
    assert!(finds(""));
    assert!(finds("tank"));
    assert!(finds("TANK && uef"));
    assert!(finds("bot || tank"));
    assert!(finds("tank && !(cybran || aeon)"));
    assert!(!finds("tank && !uef"));
    // A part still being typed narrows nothing.
    assert!(finds("tank &&"));
    assert!(Search::parse("(tank").is_err());
    assert!(Search::parse("tank)").is_err());
    // Categories are searched only when asked for.
    assert!(!finds("directfire"));
    assert!(Search::parse("directfire")
        .unwrap()
        .finds(&tank, &[SearchField::Categories]));
}

#[test]
fn formulas_calculate_with_a_units_values() {
    let values = values(&tank(GUN), &GameConstants::default());
    let run = |text: &str, variables: &[(String, Value)]| {
        Formula::parse(text).unwrap().evaluate(&values, variables)
    };
    let number = |text: &str| match run(text, &[]) {
        Ok(Value::Number(number)) => number,
        other => panic!("{text}: {other:?}"),
    };
    assert_eq!(
        number("unit.Defense.Health / unit.Economy.BuildCostMass"),
        6.
    );
    assert_eq!(number("2 + 3 * (4 - 1)"), 11.);
    assert_eq!(number("unit.Defense.Health > 100 ? 1 : 2"), 1.);
    assert_eq!(number("Math.max(1, 5, 3)"), 5.);
    assert_eq!(number("unit.Nothing?.Here ?? 7"), 7.);
    assert!(matches!(
        run("X * 2", &[("X".into(), Value::typed("21"))]),
        Ok(Value::Number(number)) if number == 42.
    ));
    assert!(Formula::parse("1 +").is_err());
    assert!(Formula::parse("(1").is_err());
    let deep_power = std::iter::repeat_n("2", 80)
        .collect::<Vec<_>>()
        .join(" ** ");
    assert!(Formula::parse(&deep_power).is_err());
}

#[test]
fn a_label_names_its_variables() {
    let label = parse_label("power(X, Y) per mass").unwrap();
    assert_eq!(label.variables, ["X", "Y"]);
    assert_eq!(label.before, "power(");
    assert_eq!(label.after, ") per mass");
    assert!(parse_label("HP/Mass").unwrap().variables.is_empty());
    assert_eq!(parse_label("power(X"), Err(LabelError::Brackets));
    assert_eq!(
        parse_label("power(X, X)"),
        Err(LabelError::Twice("X".into()))
    );
    assert!(matches!(parse_label("power(1x)"), Err(LabelError::Name(_))));
}
