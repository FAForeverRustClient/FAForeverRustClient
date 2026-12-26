//! Pure helpers for the unit history: the unit grid, naming and formatting a
//! value, and turning series into chart lines. Ported from
//! `ui/src/features/changelog/unitHistory.ts`; kept apart from the view so
//! they can be tested without rendering.

use std::collections::HashMap;

use faf_domain::protocol::unit_history::{
    UnitChange, UnitHistory, UnitKind, UnitStat, UnitSummary, UnitValueKey, WeaponStat,
};

use super::text::format_number;
use super::verdict::{value_verdict, Verdict};
use crate::i18n::{t, t_args};

pub fn unit_stat_key(stat: UnitStat) -> &'static str {
    use UnitStat::*;
    match stat {
        MaxHealth => "changelog.units.stat.maxHealth",
        RegenRate => "changelog.units.stat.regenRate",
        ShieldHealth => "changelog.units.stat.shieldHealth",
        ShieldRegenRate => "changelog.units.stat.shieldRegenRate",
        ShieldRadius => "changelog.units.stat.shieldRadius",
        MassCost => "changelog.units.stat.massCost",
        EnergyCost => "changelog.units.stat.energyCost",
        BuildTime => "changelog.units.stat.buildTime",
        BuildRate => "changelog.units.stat.buildRate",
        MassProduction => "changelog.units.stat.massProduction",
        EnergyProduction => "changelog.units.stat.energyProduction",
        EnergyUpkeep => "changelog.units.stat.energyUpkeep",
        Speed => "changelog.units.stat.speed",
        VisionRadius => "changelog.units.stat.visionRadius",
        WaterVisionRadius => "changelog.units.stat.waterVisionRadius",
        RadarRadius => "changelog.units.stat.radarRadius",
        SonarRadius => "changelog.units.stat.sonarRadius",
        OmniRadius => "changelog.units.stat.omniRadius",
    }
}

pub fn weapon_stat_key(stat: WeaponStat) -> &'static str {
    use WeaponStat::*;
    match stat {
        Dps => "changelog.units.weaponStat.dps",
        Damage => "changelog.units.weaponStat.damage",
        DamageRadius => "changelog.units.weaponStat.damageRadius",
        Range => "changelog.units.weaponStat.range",
        MinRange => "changelog.units.weaponStat.minRange",
        RateOfFire => "changelog.units.weaponStat.rateOfFire",
        SalvoSize => "changelog.units.weaponStat.salvoSize",
        SalvoDelay => "changelog.units.weaponStat.salvoDelay",
        DotPulses => "changelog.units.weaponStat.dotPulses",
        DotTime => "changelog.units.weaponStat.dotTime",
    }
}

/// A value's stat name alone: "Health", "DPS".
pub fn stat_label(key: &UnitValueKey) -> String {
    match key {
        UnitValueKey::Unit { stat } => t(unit_stat_key(*stat)),
        UnitValueKey::Weapon { stat, .. } => t(weapon_stat_key(*stat)),
    }
}

/// A faction's units in this order: land, air, naval, then structures.
pub const UNIT_KINDS: [UnitKind; 4] = [
    UnitKind::Land,
    UnitKind::Air,
    UnitKind::Naval,
    UnitKind::Structure,
];

pub fn kind_key(kind: UnitKind) -> &'static str {
    match kind {
        UnitKind::Land => "changelog.units.kind.land",
        UnitKind::Air => "changelog.units.kind.air",
        UnitKind::Naval => "changelog.units.kind.naval",
        UnitKind::Structure => "changelog.units.kind.structure",
    }
}

/// The factions in the game's own order, as blueprints write them.
pub const UNIT_FACTIONS: [&str; 4] = ["UEF", "Aeon", "Cybran", "Seraphim"];

/// How many lines one chart colours: `--color-chart-1` to `-8`.
pub const CHART_COLORS: usize = 8;

/// A grid row's short label, "T1" or "ACU".
pub fn tier_short(tech: Option<u8>) -> String {
    match tech {
        None => t("changelog.units.tierShort.commander"),
        Some(4) => t("changelog.units.tierShort.experimental"),
        Some(level) => t_args(
            "changelog.units.tierShort.tech",
            &[("level", &level.to_string())],
        ),
    }
}

/// A grid row's full name.
pub fn tier_title(tech: Option<u8>) -> String {
    match tech {
        None => t("changelog.units.commanders"),
        Some(4) => t("changelog.units.experimental"),
        Some(level) => t_args(
            "changelog.units.techLevel",
            &[("level", &level.to_string())],
        ),
    }
}

/// A value's key as one string, to tell values apart.
pub fn value_key_id(key: &UnitValueKey) -> String {
    match key {
        UnitValueKey::Unit { stat } => format!("unit:{stat:?}"),
        UnitValueKey::Weapon { weapon, stat } => format!("weapon:{weapon}:{stat:?}"),
    }
}

/// What a value is called: "Health", or "Gauss Cannon: DPS".
pub fn value_label(key: &UnitValueKey, history: &UnitHistory) -> String {
    match key {
        UnitValueKey::Unit { stat } => t(unit_stat_key(*stat)),
        UnitValueKey::Weapon { weapon, stat } => {
            let name = history
                .weapons
                .iter()
                .find(|known| &known.key == weapon)
                .map_or(weapon.as_str(), |known| known.name.as_str());
            t_args(
                "changelog.units.weaponValue",
                &[("weapon", name), ("value", &t(weapon_stat_key(*stat)))],
            )
        }
    }
}

/// The game's `MATH_IRound`: to the nearest whole number, ties to even.
pub fn round_half_even(value: f64) -> f64 {
    let floor = value.floor();
    let fraction = value - floor;
    let up = fraction > 0.5 || (fraction == 0.5 && floor % 2.0 != 0.0);
    if up {
        floor + 1.0
    } else {
        floor
    }
}

/// A value as the reader sees it. DPS is a whole number, the way the game's
/// unit view prints it; everything else keeps the blueprint's precision.
pub fn format_value(key: &UnitValueKey, value: Option<f64>) -> String {
    let Some(value) = value else {
        return t("common.notAvailable");
    };
    if matches!(
        key,
        UnitValueKey::Weapon {
            stat: WeaponStat::Dps,
            ..
        }
    ) {
        return format_number(round_half_even(value));
    }
    format_number(value)
}

/// A change against the first value, signed: "+12%", "-5%", "0%".
pub fn format_percent_change(indexed: Option<f64>) -> String {
    let Some(indexed) = indexed else {
        return t("common.notAvailable");
    };
    let change = (indexed - 100.0).round();
    let sign = if change > 0.0 { "+" } else { "" };
    format!("{sign}{}%", format_number(change))
}

/// A unit's name for a list: "MA12 Striker", or its description, or its id.
pub fn unit_title(unit: &UnitSummary) -> &str {
    unit.name
        .as_deref()
        .or(unit.description.as_deref())
        .unwrap_or(&unit.id)
}

fn faction_rank(unit: &UnitSummary) -> usize {
    UNIT_FACTIONS
        .iter()
        .position(|faction| Some(*faction) == unit.faction.as_deref())
        .unwrap_or(UNIT_FACTIONS.len())
}

fn kind_rank(kind: UnitKind) -> usize {
    UNIT_KINDS
        .iter()
        .position(|known| *known == kind)
        .unwrap_or(0)
}

/// By faction in the game's order, then land, air, naval and structures,
/// then commanders before tech 1 to experimental, and within a tech level the
/// game's own build menu order.
pub fn sort_units(units: &[UnitSummary]) -> Vec<UnitSummary> {
    let mut sorted = units.to_vec();
    sorted.sort_by(|left, right| {
        faction_rank(left)
            .cmp(&faction_rank(right))
            .then(kind_rank(left.kind).cmp(&kind_rank(right.kind)))
            .then(left.tech.unwrap_or(0).cmp(&right.tech.unwrap_or(0)))
            .then(
                left.sort_priority
                    .unwrap_or(u32::MAX)
                    .cmp(&right.sort_priority.unwrap_or(u32::MAX)),
            )
            .then_with(|| unit_title(left).cmp(unit_title(right)))
            .then_with(|| left.id.cmp(&right.id))
    });
    sorted
}

/// Whether a unit belongs in the grid: everything a build menu offers, and
/// the commanders (the only land units without a tech level).
pub fn in_build_menus(unit: &UnitSummary) -> bool {
    unit.sort_priority.is_some() || (unit.tech.is_none() && unit.kind == UnitKind::Land)
}

/// The units a search and the two filters leave, in grid order. The search
/// matches the name, the description and the blueprint id, ignoring case.
pub fn filter_units(
    units: &[UnitSummary],
    query: &str,
    faction: &str,
    tech: Option<u8>,
) -> Vec<UnitSummary> {
    let needle = query.trim().to_lowercase();
    sort_units(units)
        .into_iter()
        .filter(|unit| {
            if !in_build_menus(unit) {
                return false;
            }
            if !faction.is_empty() && unit.faction.as_deref() != Some(faction) {
                return false;
            }
            if tech.is_some() && unit.tech != tech {
                return false;
            }
            needle.is_empty()
                || [
                    unit.id.as_str(),
                    unit.name.as_deref().unwrap_or(""),
                    unit.description.as_deref().unwrap_or(""),
                ]
                .iter()
                .any(|text| text.to_lowercase().contains(&needle))
        })
        .collect()
}

/// One row of the grid: one tech level of one kind, `None` the commanders.
pub struct UnitTier {
    pub tech: Option<u8>,
    pub units: Vec<UnitSummary>,
}

pub struct UnitKindGroup {
    pub kind: UnitKind,
    pub tiers: Vec<UnitTier>,
}

pub struct UnitGroup {
    pub faction: String,
    pub kinds: Vec<UnitKindGroup>,
}

/// One block per faction, in it one per kind, in that one row per tech level.
pub fn group_units(units: &[UnitSummary]) -> Vec<UnitGroup> {
    let mut groups: Vec<UnitGroup> = Vec::new();
    for unit in sort_units(units) {
        let faction = unit.faction.clone().unwrap_or_default();
        let group = match groups.iter().position(|group| group.faction == faction) {
            Some(index) => &mut groups[index],
            None => {
                groups.push(UnitGroup {
                    faction,
                    kinds: Vec::new(),
                });
                groups.last_mut().unwrap()
            }
        };
        let kind = match group.kinds.iter().position(|kind| kind.kind == unit.kind) {
            Some(index) => &mut group.kinds[index],
            None => {
                group.kinds.push(UnitKindGroup {
                    kind: unit.kind,
                    tiers: Vec::new(),
                });
                group.kinds.last_mut().unwrap()
            }
        };
        match kind.tiers.iter_mut().find(|tier| tier.tech == unit.tech) {
            Some(tier) => tier.units.push(unit),
            None => kind.tiers.push(UnitTier {
                tech: unit.tech,
                units: vec![unit],
            }),
        }
    }
    groups
}

/// The values a history can draw, in its own order.
pub fn drawable_keys(history: &UnitHistory) -> Vec<UnitValueKey> {
    history
        .series
        .iter()
        .filter(|series| series.values.iter().any(Option::is_some))
        .map(|series| series.key.clone())
        .collect()
}

/// The values that took more than one value over the releases.
pub fn changed_keys(history: &UnitHistory) -> Vec<UnitValueKey> {
    history
        .series
        .iter()
        .filter(|series| {
            let mut seen: Vec<f64> = Vec::new();
            for value in series.values.iter().flatten() {
                if !seen.contains(value) {
                    seen.push(*value);
                }
            }
            seen.len() > 1
        })
        .map(|series| series.key.clone())
        .collect()
}

/// The values one unit's chart opens with: the ones that changed, the
/// unit's own before its weapons', as many as `limit`.
pub fn default_stat_keys(history: &UnitHistory, limit: usize) -> Vec<UnitValueKey> {
    let changed = changed_keys(history);
    let own = changed
        .iter()
        .filter(|key| matches!(key, UnitValueKey::Unit { .. }));
    let weapons = changed
        .iter()
        .filter(|key| matches!(key, UnitValueKey::Weapon { .. }));
    own.chain(weapons).take(limit).cloned().collect()
}

/// One unit's values for a key, aligned with the given release ids.
pub fn aligned_values(
    history: &UnitHistory,
    key: &UnitValueKey,
    releases: &[String],
) -> Vec<Option<f64>> {
    let Some(series) = history.series.iter().find(|series| &series.key == key) else {
        return vec![None; releases.len()];
    };
    let by_release: HashMap<&str, Option<f64>> = history
        .releases
        .iter()
        .enumerate()
        .map(|(index, release)| {
            (
                release.release.as_str(),
                series.values.get(index).copied().flatten(),
            )
        })
        .collect();
    releases
        .iter()
        .map(|release| by_release.get(release.as_str()).copied().flatten())
        .collect()
}

/// The history's release ids, oldest first.
pub fn release_ids(history: &UnitHistory) -> Vec<String> {
    history
        .releases
        .iter()
        .map(|release| release.release.clone())
        .collect()
}

/// Values as a percentage of the first one that is not zero, so values of
/// different sizes share one axis. Values before that first one are `None`.
pub fn indexed_values(values: &[Option<f64>]) -> Vec<Option<f64>> {
    let Some(start) = values
        .iter()
        .position(|value| value.is_some_and(|value| value != 0.0))
    else {
        return vec![None; values.len()];
    };
    let base = values[start].unwrap_or(1.0);
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            if index < start {
                None
            } else {
                value.map(|value| value / base * 100.0)
            }
        })
        .collect()
}

/// The value of another unit to draw beside `key`. A weapon value the other
/// unit has no weapon of that name for is taken from its first weapon that
/// has the stat: comparing two tanks' DPS should not need matching labels.
pub fn comparable_key(other: &UnitHistory, key: &UnitValueKey) -> Option<UnitValueKey> {
    let drawable = drawable_keys(other);
    if let Some(same) = drawable.iter().find(|candidate| *candidate == key) {
        return Some(same.clone());
    }
    let UnitValueKey::Weapon { stat, .. } = key else {
        return None;
    };
    drawable.into_iter().find(
        |candidate| matches!(candidate, UnitValueKey::Weapon { stat: own, .. } if own == stat),
    )
}

/// The default value to compare: DPS of the first weapon that has one, else
/// health, else the first.
pub fn default_key(history: &UnitHistory) -> Option<UnitValueKey> {
    let keys = drawable_keys(history);
    keys.iter()
        .find(|key| {
            matches!(
                key,
                UnitValueKey::Weapon {
                    stat: WeaponStat::Dps,
                    ..
                }
            )
        })
        .or_else(|| {
            keys.iter().find(|key| {
                matches!(
                    key,
                    UnitValueKey::Unit {
                        stat: UnitStat::MaxHealth
                    }
                )
            })
        })
        .or(keys.first())
        .cloned()
}

/// A release id's number, for ordering releases newest first.
pub fn release_order(release: &str) -> i64 {
    let digits: String = release.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().unwrap_or(0)
}

const HEADLINE_STATS: [UnitStat; 10] = [
    UnitStat::MaxHealth,
    UnitStat::ShieldHealth,
    UnitStat::MassCost,
    UnitStat::EnergyCost,
    UnitStat::BuildTime,
    UnitStat::BuildRate,
    UnitStat::MassProduction,
    UnitStat::EnergyProduction,
    UnitStat::Speed,
    UnitStat::VisionRadius,
];

/// One value as a head shows it: the newest release's, and the first one's.
pub struct UnitFact {
    pub key: UnitValueKey,
    pub now: f64,
    pub first: f64,
}

/// The first and the last value of a series that is set.
pub fn value_span(values: &[Option<f64>]) -> Option<(f64, f64)> {
    let mut set = values.iter().flatten();
    let first = *set.next()?;
    let now = set.last().copied().unwrap_or(first);
    Some((first, now))
}

/// The values that say what a unit is: health, costs and speed, then the
/// DPS of each weapon and the range of the first, as many as `limit`.
pub fn headline_keys(history: &UnitHistory, limit: usize) -> Vec<UnitValueKey> {
    let drawable = drawable_keys(history);
    let own: Vec<UnitValueKey> = HEADLINE_STATS
        .iter()
        .flat_map(|stat| {
            drawable
                .iter()
                .filter(move |key| matches!(key, UnitValueKey::Unit { stat: own } if own == stat))
        })
        .cloned()
        .collect();
    let range = drawable.iter().find(|key| {
        matches!(
            key,
            UnitValueKey::Weapon {
                stat: WeaponStat::Range,
                ..
            }
        )
    });
    // At most three weapon values, so an experimental's guns leave room.
    let weapons: Vec<UnitValueKey> = drawable
        .iter()
        .filter(|key| {
            matches!(
                key,
                UnitValueKey::Weapon {
                    stat: WeaponStat::Dps,
                    ..
                }
            )
        })
        .chain(range)
        .take(3)
        .cloned()
        .collect();
    let room = limit.saturating_sub(weapons.len());
    own.into_iter().take(room).chain(weapons).collect()
}

/// A unit's headline values, newest and first.
pub fn headline_facts(history: &UnitHistory, limit: usize) -> Vec<UnitFact> {
    let releases = release_ids(history);
    headline_keys(history, limit)
        .into_iter()
        .filter_map(|key| {
            let (first, now) = value_span(&aligned_values(history, &key, &releases))?;
            Some(UnitFact { key, now, first })
        })
        .collect()
}

/// How many of `count` facts a strip shows, and in how many columns, so no
/// row has a hole.
pub fn facts_layout(count: usize) -> (usize, usize) {
    if count <= 2 {
        return (count, 2);
    }
    if count <= 4 {
        return (count, count);
    }
    if count.is_multiple_of(4) {
        return (count, 4);
    }
    if count.is_multiple_of(3) {
        return (count, 3);
    }
    let by_four = count - count % 4;
    let by_three = count - count % 3;
    if by_three > by_four {
        (by_three, 3)
    } else {
        (by_four, 4)
    }
}

/// A change from `before` to `after` as a signed percentage.
pub fn change_percent(before: Option<f64>, after: Option<f64>) -> Option<String> {
    let (before, after) = (before?, after?);
    if before == 0.0 || before == after {
        return None;
    }
    Some(format_percent_change(Some(after / before * 100.0)))
}

/// What one release did to a unit: all buffs, all nerfs, both, or nothing
/// with a known direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseVerdict {
    Buff,
    Nerf,
    Mixed,
}

pub fn release_verdict<'a>(
    changes: impl IntoIterator<Item = &'a UnitChange>,
) -> Option<ReleaseVerdict> {
    let mut buff = false;
    let mut nerf = false;
    for change in changes {
        if let UnitChange::Value { key, before, after } = change {
            match value_verdict(key, *before, *after) {
                Some(Verdict::Buff) => buff = true,
                Some(Verdict::Nerf) => nerf = true,
                None => {}
            }
        }
    }
    match (buff, nerf) {
        (true, true) => Some(ReleaseVerdict::Mixed),
        (true, false) => Some(ReleaseVerdict::Buff),
        (false, true) => Some(ReleaseVerdict::Nerf),
        (false, false) => None,
    }
}

pub fn release_verdict_key(verdict: ReleaseVerdict) -> &'static str {
    match verdict {
        ReleaseVerdict::Buff => "changelog.units.verdict.buff",
        ReleaseVerdict::Nerf => "changelog.units.verdict.nerf",
        ReleaseVerdict::Mixed => "changelog.units.verdict.mixed",
    }
}

/// The ticked values' list, grouped: the unit's own, then one per weapon.
pub fn value_groups(
    keys: &[UnitValueKey],
    history: &UnitHistory,
) -> Vec<(String, Vec<UnitValueKey>)> {
    let mut groups: Vec<(String, Vec<UnitValueKey>, bool)> = Vec::new();
    let own: Vec<UnitValueKey> = keys
        .iter()
        .filter(|key| matches!(key, UnitValueKey::Unit { .. }))
        .cloned()
        .collect();
    if !own.is_empty() {
        groups.push((unit_title(&history.unit).to_string(), own, false));
    }
    for key in keys {
        let UnitValueKey::Weapon { weapon, .. } = key else {
            continue;
        };
        let title = history
            .weapons
            .iter()
            .find(|known| &known.key == weapon)
            .map_or(weapon.clone(), |known| known.name.clone());
        match groups
            .iter_mut()
            .find(|(existing, _, is_weapon)| *is_weapon && *existing == title)
        {
            Some((_, group, _)) => group.push(key.clone()),
            None => groups.push((title, vec![key.clone()], true)),
        }
    }
    groups
        .into_iter()
        .map(|(title, keys, _)| (title, keys))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::protocol::unit_history::{UnitRelease, UnitSeries, UnitSource, UnitWeapon};

    fn summary(
        id: &str,
        faction: &str,
        kind: UnitKind,
        tech: Option<u8>,
        priority: Option<u32>,
    ) -> UnitSummary {
        UnitSummary {
            id: id.into(),
            path: String::new(),
            icon_url: String::new(),
            name: Some(format!("{id} name")),
            description: None,
            faction: Some(faction.into()),
            tech,
            kind,
            strategic_icon: None,
            sort_priority: priority,
            role: None,
            build_time: None,
            build_rate: None,
        }
    }

    fn release(id: &str) -> UnitRelease {
        UnitRelease {
            release: id.into(),
            date: String::new(),
            source: UnitSource::Repository,
        }
    }

    fn history() -> UnitHistory {
        let health = UnitValueKey::Unit {
            stat: UnitStat::MaxHealth,
        };
        let speed = UnitValueKey::Unit {
            stat: UnitStat::Speed,
        };
        let dps = UnitValueKey::Weapon {
            weapon: "MainGun".into(),
            stat: WeaponStat::Dps,
        };
        UnitHistory {
            unit: summary("UEL0201", "UEF", UnitKind::Land, Some(1), Some(10)),
            releases: vec![release("3800"), release("3810"), release("3820")],
            weapons: vec![UnitWeapon {
                key: "MainGun".into(),
                name: "Gauss Cannon".into(),
                category: None,
            }],
            series: vec![
                UnitSeries {
                    key: health,
                    values: vec![Some(300.0), Some(300.0), Some(320.0)],
                },
                UnitSeries {
                    key: speed,
                    values: vec![Some(3.4), Some(3.4), Some(3.4)],
                },
                UnitSeries {
                    key: dps,
                    values: vec![None, Some(20.0), Some(22.0)],
                },
            ],
            changes: Vec::new(),
        }
    }

    #[test]
    fn units_sort_and_group_like_a_unit_database() {
        let units = vec![
            summary("URL0107", "Cybran", UnitKind::Land, Some(1), Some(20)),
            summary("UEB0101", "UEF", UnitKind::Structure, Some(1), Some(1)),
            summary("UEL0201", "UEF", UnitKind::Land, Some(1), Some(10)),
            summary("UEL0001", "UEF", UnitKind::Land, None, None),
            summary("UEX0001", "UEF", UnitKind::Air, Some(4), None),
        ];
        let sorted: Vec<String> = sort_units(&units).into_iter().map(|unit| unit.id).collect();
        assert_eq!(
            sorted,
            ["UEL0001", "UEL0201", "UEX0001", "UEB0101", "URL0107"]
        );
        let filtered = filter_units(&units, "", "UEF", None);
        assert!(
            filtered.iter().all(|unit| unit.id != "UEX0001"),
            "no build menu offers it"
        );
        assert_eq!(filtered.len(), 3);
        assert_eq!(filter_units(&units, "uel02", "", None).len(), 1);
        let groups = group_units(&filtered);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].kinds.len(), 2);
        assert_eq!(groups[0].kinds[0].tiers.len(), 2, "commanders and tech 1");
    }

    #[test]
    fn values_are_compared_by_where_they_started() {
        assert_eq!(
            indexed_values(&[None, Some(0.0), Some(50.0), Some(75.0), None]),
            [None, None, Some(100.0), Some(150.0), None]
        );
        assert_eq!(indexed_values(&[Some(0.0)]), [None]);
        assert_eq!(format_percent_change(Some(112.4)), "+12%");
        assert_eq!(format_percent_change(Some(95.0)), "-5%");
        assert_eq!(
            change_percent(Some(300.0), Some(320.0)).as_deref(),
            Some("+7%")
        );
        assert_eq!(change_percent(Some(300.0), Some(300.0)), None);
    }

    #[test]
    fn a_history_names_its_changed_and_headline_values() {
        let history = history();
        assert_eq!(changed_keys(&history).len(), 2);
        assert_eq!(
            default_stat_keys(&history, 6)[0],
            UnitValueKey::Unit {
                stat: UnitStat::MaxHealth
            }
        );
        assert!(matches!(
            default_key(&history),
            Some(UnitValueKey::Weapon {
                stat: WeaponStat::Dps,
                ..
            })
        ));
        let facts = headline_facts(&history, 8);
        assert_eq!(facts.len(), 3);
        assert_eq!((facts[0].first, facts[0].now), (300.0, 320.0));
        assert_eq!(value_label(&facts[2].key, &history), "Gauss Cannon: DPS");
    }

    #[test]
    fn another_units_weapon_value_is_found_by_stat() {
        let mut other = history();
        other.series[2].key = UnitValueKey::Weapon {
            weapon: "LaserArms".into(),
            stat: WeaponStat::Dps,
        };
        let key = UnitValueKey::Weapon {
            weapon: "MainGun".into(),
            stat: WeaponStat::Dps,
        };
        assert!(
            matches!(comparable_key(&other, &key), Some(UnitValueKey::Weapon { weapon, .. }) if weapon == "LaserArms")
        );
        let range = UnitValueKey::Weapon {
            weapon: "MainGun".into(),
            stat: WeaponStat::Range,
        };
        assert_eq!(comparable_key(&other, &range), None);
    }

    #[test]
    fn values_align_by_release_id() {
        let history = history();
        let key = UnitValueKey::Unit {
            stat: UnitStat::MaxHealth,
        };
        let releases = vec!["3820".to_string(), "3700".to_string()];
        assert_eq!(
            aligned_values(&history, &key, &releases),
            [Some(320.0), None]
        );
    }

    #[test]
    fn dps_rounds_ties_to_even() {
        assert_eq!(round_half_even(2.5), 2.0);
        assert_eq!(round_half_even(3.5), 4.0);
        assert_eq!(round_half_even(3.4), 3.0);
        let dps = UnitValueKey::Weapon {
            weapon: "Gun".into(),
            stat: WeaponStat::Dps,
        };
        assert_eq!(format_value(&dps, Some(22.5)), "22");
    }

    #[test]
    fn facts_fill_whole_rows() {
        assert_eq!(facts_layout(2), (2, 2));
        assert_eq!(facts_layout(4), (4, 4));
        assert_eq!(facts_layout(6), (6, 3));
        assert_eq!(facts_layout(7), (6, 3));
        assert_eq!(facts_layout(10), (9, 3));
    }

    #[test]
    fn a_release_verdict_combines_its_changes() {
        let health = UnitValueKey::Unit {
            stat: UnitStat::MaxHealth,
        };
        let cost = UnitValueKey::Unit {
            stat: UnitStat::MassCost,
        };
        let up = UnitChange::Value {
            key: health.clone(),
            before: Some(1.0),
            after: Some(2.0),
        };
        let pricier = UnitChange::Value {
            key: cost,
            before: Some(1.0),
            after: Some(2.0),
        };
        assert_eq!(release_verdict([&up]), Some(ReleaseVerdict::Buff));
        assert_eq!(
            release_verdict([&up, &pricier]),
            Some(ReleaseVerdict::Mixed)
        );
        assert_eq!(release_verdict([&UnitChange::Added]), None);
    }
}
