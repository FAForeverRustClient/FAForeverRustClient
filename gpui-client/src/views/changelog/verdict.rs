//! Whether a value change made a unit stronger or weaker, for the buff and
//! nerf colours. Ported from `ui/src/shared/balanceVerdict.ts`, which has no
//! Rust original. A stat's direction describes its effect on the unit, not
//! whether a patch is good for the game; unknown labels stay neutral.
//!
//! The patch notes' side is the plain case only: one quantity on each side,
//! in the same unit. The web client's readings of compound annotations (a
//! charge's average drain, a stun's uptime, a spread's damage density, a DPS
//! pair after the damage, an energy-per-mass ratio, unpacking intervals) are
//! not ported; those lines stay neutral here, which is never wrong, only
//! less informative.

use faf_domain::protocol::changelog::ChangelogChange;
use faf_domain::protocol::unit_history::{UnitStat, UnitValueKey, WeaponStat};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Buff,
    Nerf,
}

/// `1` when more is better for the unit, `-1` when less is, `None` when it
/// depends.
fn unit_direction(stat: UnitStat) -> Option<i8> {
    use UnitStat::*;
    Some(match stat {
        MassCost | EnergyCost | BuildTime | EnergyUpkeep => -1,
        MaxHealth | RegenRate | ShieldHealth | ShieldRegenRate | ShieldRadius | BuildRate
        | MassProduction | EnergyProduction | Speed | VisionRadius | WaterVisionRadius
        | RadarRadius | SonarRadius | OmniRadius => 1,
    })
}

fn weapon_direction(stat: WeaponStat) -> Option<i8> {
    use WeaponStat::*;
    match stat {
        Dps | Damage | DamageRadius | Range | RateOfFire | SalvoSize => Some(1),
        MinRange => Some(-1),
        // Pulse count and timing can redistribute the same total damage.
        SalvoDelay | DotPulses | DotTime => None,
    }
}

fn verdict(direction: Option<i8>, before: Option<f64>, after: Option<f64>) -> Option<Verdict> {
    let (direction, before, after) = (direction?, before?, after?);
    if !before.is_finite() || !after.is_finite() || before == after {
        return None;
    }
    Some(if (after > before) == (direction == 1) {
        Verdict::Buff
    } else {
        Verdict::Nerf
    })
}

/// A typed blueprint value, from the unit history.
pub fn value_verdict(
    key: &UnitValueKey,
    before: Option<f64>,
    after: Option<f64>,
) -> Option<Verdict> {
    let direction = match key {
        UnitValueKey::Unit { stat } => unit_direction(*stat),
        UnitValueKey::Weapon { stat, .. } => weapon_direction(*stat),
    };
    verdict(direction, before, after)
}

/// Labels the patch notes use, after `normalize`, with their direction.
/// The stat names and their aliases, then the extra fields the web client
/// knows. Input-matching keys, never displayed.
const LABELS: &[(i8, &[&str])] = &[
    (
        1,
        &[
            "maxhealth",
            "health",
            "hp",
            "newhealth",
            "hitpoints",
            "missilehitpoints",
            "additionalhealth",
            "addedacuhp",
            "maxhealthmultiplier",
            "airlandfactoryhqhp",
            "navalfactoryhqhp",
            "airlandsupportfactoryhp",
            "navalsupportfactoryhp",
            "powergeneratormassextractorhp",
            "airlandnavalfactoryhp",
            "powergeneratorhp",
            "hydrocarbonpowerplanthp",
            "massextractorhp",
            "wallsegmenthp",
        ],
    ),
    (
        1,
        &[
            "regenrate",
            "regen",
            "regeneration",
            "regenerationrate",
            "healthregeneration",
            "additionalregenrate",
            "minregen",
            "navalfactoryhqregen",
            "airlandsupportfactoryregen",
            "navalfactoryregen",
            "powergeneratormassextractorregen",
            "airlandfactoryhqregen",
            "landfactoryhqregen",
            "airfactoryhqregen",
            "navalsupportfactoryregen",
        ],
    ),
    (
        1,
        &[
            "shieldhealth",
            "shieldmaxhealth",
            "shieldhp",
            "personalshield",
            "personalshieldhealth",
            "personalshieldhp",
            "personalshieldmaxhealth",
            "shieldregenrate",
            "shieldradius",
        ],
    ),
    (
        -1,
        &[
            "masscost",
            "buildcostmass",
            "rebuildmasscost",
            "massbuildcost",
            "repairmasscost",
            "masscosts",
        ],
    ),
    (
        -1,
        &[
            "energycost",
            "buildcostenergy",
            "powercost",
            "rebuildenergycost",
            "teleportflatenergycost",
            "chargecost",
            "powerbuildcost",
            "repairenergycost",
            "energycosts",
            "energycosttofire",
        ],
    ),
    (-1, &["buildtime", "missilebuildtime", "builttime"]),
    (
        1,
        &[
            "buildrate",
            "buildpower",
            "massproduction",
            "massgain",
            "energyproduction",
        ],
    ),
    (
        -1,
        &[
            "energyupkeep",
            "energymaintenance",
            "energyconsumption",
            "energymaintenanceconsumption",
            "energymaintenancecost",
            "powerdrain",
            "powerupkeepcost",
            "chargedrainrate",
            "energydrain",
            "shieldupkeep",
            "maintenancecost",
        ],
    ),
    (
        1,
        &[
            "speed",
            "maxspeed",
            "maxspeedreverse",
            "underwaterspeed",
            "speedwhilesubmerged",
            "snipermodespeed",
            "snipemodespeed",
            "submergedspeed",
            "speedonwater",
            "waterspeed",
            "maxairspeed",
            "movementspeed",
        ],
    ),
    (
        1,
        &[
            "visionradius",
            "watervisionradius",
            "radarradius",
            "radarrange",
            "sonarradius",
            "sonarrange",
            "omniradius",
            "omnirange",
        ],
    ),
    (
        1,
        &[
            "dps",
            "combineddps",
            "overchargedps",
            "harmonicdepthchargedps",
            "dpswith4t3pgens",
        ],
    ),
    (
        1,
        &[
            "damage",
            "additionaldamage",
            "damagepervolley",
            "flakdamage",
            "bolterdamage",
            "mainprojectiledamage",
            "childprojectiledamage",
            "damagepershot",
            "initialdamage",
            "torpedodamage",
            "gatlinggundamage",
            "bombdamage",
            "crashdamage",
            "deathweapondamage",
            "overchargedamage",
            "phasonbeamgeneratordamage",
            "gatlingplasmacannondamage",
            "heavysinnunthecannondamage",
            "oblivioncannondamage",
            "gausscannondamage",
        ],
    ),
    (
        1,
        &[
            "damageradius",
            "aoe",
            "aadamageradius",
            "aaweapondamageradius",
            "aaweaponsdamageradius",
            "areaofeffect",
            "aaaoe",
            "damageradiusaoe",
            "crashaoe",
            "crashdamageradius",
            "crashareaofeffect",
            "deathweaponaoe",
            "deathweapondamageradius",
            "deathweaponareaofeffect",
        ],
    ),
    (
        1,
        &[
            "range",
            "maxradius",
            "aamaxradius",
            "flakrange",
            "bolterrange",
            "boltersrange",
            "maximumfiringrange",
            "harmonicdepthchargemaxradius",
            "maxrange",
            "aarange",
            "eyeweaponrange",
            "leftarmrange",
            "rightarmrange",
        ],
    ),
    (
        -1,
        &[
            "minrange",
            "minimumrange",
            "minimalrange",
            "minimumfiringrange",
            "minradius",
        ],
    ),
    (
        1,
        &[
            "rateoffire",
            "firerate",
            "rof",
            "antitorpedorateoffire",
            "torpedodefenserateoffire",
            "harmonicdepthchargerateoffire",
            "oblivioncannonrateoffire",
        ],
    ),
    (1, &["salvosize", "muzzlesalvosize", "torpedoespervolley"]),
    (
        -1,
        &[
            "reload",
            "reloadtime",
            "basereload",
            "rechargetime",
            "shieldrechargetime",
            "regenstarttime",
            "shieldregenstarttime",
            "teleportdelay",
            "weaponrepacktimeout",
            "muzzlechargedelay",
            "muzzlechargetime",
            "stealthwaittime",
            "targetcheckinterval",
            "overchargereloadtime",
            "antitorpedodefensereloadtime",
            "antitorpedoweaponreloadtime",
            "reloadtimeforalltorpedobombers",
            "buildtimewitht2suite",
            "buildtimewitht3suite",
            "unpackinganimation",
            "unpackinganimationtime",
            "unpackinganimationduration",
            "weaponunpacktimeout",
            "firingrandomness",
            "firingrandomnesswhilemoving",
            "firingrandomnesswhenmoving",
            "gatlinggunfiringrandomness",
            "fixedspreadradius",
            "veteranmassmult",
            "overspillmodifier",
            "overspilldamagemodifier",
            "damageoverspill",
            "breakoffdistance",
            "randombreakoffdistancemult",
            "sizex",
            "sizey",
            "sizez",
            "sizesphere",
            "hitbox",
            "hitboxsize",
            "hitboxradius",
            "hitboxwidth",
            "hitboxheight",
            "hitboxdepth",
            "collisionsizex",
            "collisionsizey",
            "collisionsizez",
            "collisionradius",
        ],
    ),
    (
        1,
        &[
            "maxsteerforce",
            "maxbrake",
            "radarstealth",
            "sonarstealth",
            "radarstealthradius",
            "sonarstealthradius",
            "radarstealthfieldradius",
            "sonarstealthfieldradius",
            "radarandsonarstealthfieldradius",
            "fuelusetime",
            "fuelrechargerate",
            "muzzlevelocity",
            "gatlinggunmuzzlevelocity",
            "bulletspeed",
            "acceleration",
            "maxacceleration",
            "turnrate",
            "turnspeed",
            "combatturnspeed",
            "turretyawspeed",
            "turretpitchspeed",
            "turretturnrate",
            "boltersyawspeed",
            "thaucannonyawspeed",
            "aimspeed",
            "stunduration",
            "stuntime",
            "buildrange",
            "maxbuilddistance",
            "turretyawrange",
            "turretpitchrange",
            "energystorage",
            "massstorage",
        ],
    ),
];

/// Fields that depend on context, known but neutral.
const NEUTRAL_LABELS: &[&str] = &["salvodelay", "dotpulses", "dottime"];

/// Times whose bare numbers are seconds.
const IMPLICIT_SECONDS: &[&str] = &[
    "reload",
    "reloadtime",
    "basereload",
    "rechargetime",
    "shieldrechargetime",
    "regenstarttime",
    "shieldregenstarttime",
    "teleportdelay",
    "weaponrepacktimeout",
    "muzzlechargedelay",
    "muzzlechargetime",
    "stealthwaittime",
    "targetcheckinterval",
    "overchargereloadtime",
    "antitorpedodefensereloadtime",
    "antitorpedoweaponreloadtime",
    "reloadtimeforalltorpedobombers",
    "buildtimewitht2suite",
    "buildtimewitht3suite",
    "unpackinganimation",
    "unpackinganimationtime",
    "unpackinganimationduration",
    "weaponunpacktimeout",
    "stunduration",
];

const FRACTION_LABELS: &[&str] = &[
    "rateoffire",
    "firerate",
    "rof",
    "antitorpedorateoffire",
    "torpedodefenserateoffire",
    "harmonicdepthchargerateoffire",
    "oblivioncannonrateoffire",
];

const SALVO_COUNT_LABELS: &[&str] = &["salvosize", "muzzlesalvosize", "torpedoespervolley"];

/// Lower case, letters and digits only.
fn normalize(label: &str) -> String {
    label
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

fn direction_of(label: &str) -> Option<Option<i8>> {
    if NEUTRAL_LABELS.contains(&label) {
        return Some(None);
    }
    LABELS
        .iter()
        .find(|(_, labels)| labels.contains(&label))
        .map(|(direction, _)| Some(*direction))
}

/// The label with the qualifiers that do not change its meaning taken off,
/// and the per-faction and per-tier spellings folded onto their stat.
fn canonical_label(raw: &str) -> String {
    let mut text = raw.trim_end().to_string();
    // A trailing "(DPS)" or "(x2)" qualifier.
    if let Some(open) = text.rfind('(') {
        if text.ends_with(')') {
            let inner = text[open + 1..text.len() - 1].trim().to_ascii_lowercase();
            let multiplier = inner.strip_prefix('x').is_some_and(|digits| {
                !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
            });
            if inner == "dps" || multiplier {
                text.truncate(open);
            }
        }
    }
    let label = normalize(&text);
    if label.starts_with("stundurationagainst") && label.len() > "stundurationagainst".len() {
        return "stunduration".into();
    }
    for faction in ["uef", "cybran", "aeon", "seraphim", "sera"] {
        if let Some(stat) = label.strip_prefix(faction) {
            match stat {
                "hp" => return "maxhealth".into(),
                "regen" | "hpregeneration" => return "regenrate".into(),
                _ => {}
            }
        }
    }
    if let Some(level) = label
        .strip_prefix("veteranlevel")
        .and_then(|rest| rest.strip_suffix("regen"))
    {
        if matches!(level, "1" | "2" | "3" | "4" | "5") {
            return "regenrate".into();
        }
    }
    if let Some(tier) = label
        .strip_prefix('t')
        .and_then(|rest| rest.strip_suffix("buildtime"))
    {
        if matches!(tier, "1" | "2" | "3" | "4") {
            return "buildtime".into();
        }
    }
    label
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Quantity {
    value: f64,
    unit: &'static str,
}

/// A unit's spelling, by the canonical unit and a factor.
fn unit_of(text: &str) -> Option<(&'static str, f64)> {
    Some(match text {
        "" => ("", 1.0),
        "k" => ("", 1000.0),
        "%" => ("%", 1.0),
        "s" | "sec" | "secs" | "second" | "seconds" => ("s", 1.0),
        "ms" => ("s", 0.001),
        "min" | "mins" | "minute" | "minutes" => ("s", 60.0),
        "m" | "mass" => ("mass", 1.0),
        "e" | "energy" => ("energy", 1.0),
        "hp" => ("hp", 1.0),
        "e/s" | "energy/s" => ("energy/s", 1.0),
        "hp/s" => ("hp/s", 1.0),
        "deg/s" | "degrees/s" | "°/s" => ("deg/s", 1.0),
        _ => return None,
    })
}

/// The ways a number can be written, longest reading first: dotted
/// thousands (`1.000.000`), comma or space thousands, plain digits, each with
/// an optional fraction, or a bare fraction (`.5`). Returns each candidate's
/// value and the rest of the text, so the caller can take the first whose
/// rest is valid, as the web client's regular expression backtracks.
fn number_readings(text: &str) -> Vec<(f64, &str)> {
    let (sign, body) = match text.as_bytes().first() {
        Some(b'-') => (-1.0, &text[1..]),
        Some(b'+') => (1.0, &text[1..]),
        _ => (1.0, text),
    };
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let mut readings = Vec::new();
    let lead = digits(body);

    // 1.000.000: one to three digits and at least two groups of three.
    if (1..=3).contains(&lead) {
        let mut end = lead;
        let mut groups = 0;
        while body[end..].starts_with('.')
            && digits(&body[end + 1..]) >= 3
            && !body[end + 4..].starts_with(|ch: char| ch.is_ascii_digit())
        {
            end += 4;
            groups += 1;
        }
        if groups >= 2 {
            let value: f64 = body[..end].replace('.', "").parse().unwrap_or(f64::NAN);
            readings.push((sign * value, &body[end..]));
        }
    }

    let with_fraction = |end: usize| -> (usize, Option<usize>) {
        if body[end..].starts_with('.') {
            let fraction = digits(&body[end + 1..]);
            if fraction > 0 {
                return (end + 1 + fraction, Some(end));
            }
        }
        (end, None)
    };
    let mut push = |end: usize, separator: Option<char>| {
        let (end, _) = with_fraction(end);
        let cleaned: String = body[..end]
            .chars()
            .filter(|ch| Some(*ch) != separator)
            .collect();
        if let Ok(value) = cleaned.parse::<f64>() {
            readings.push((sign * value, &body[end..]));
        }
    };
    if (1..=3).contains(&lead) {
        for separator in [',', ' '] {
            let mut end = lead;
            let mut groups = 0;
            while body[end..].starts_with(separator)
                && digits(&body[end + 1..]) >= 3
                && !body[end + 4..].starts_with(|ch: char| ch.is_ascii_digit())
            {
                end += 4;
                groups += 1;
            }
            if groups > 0 {
                push(end, Some(separator));
            }
        }
    }
    if lead > 0 {
        push(lead, None);
    } else if body.starts_with('.') && digits(&body[1..]) > 0 {
        let end = 1 + digits(&body[1..]);
        if let Ok(value) = format!("0{}", &body[..end]).parse::<f64>() {
            readings.push((sign * value, &body[end..]));
        }
    }
    readings
}

/// A unit tail: letters, `%` or `°`, optionally `/letters`, and nothing more.
fn unit_tail(rest: &str) -> Option<(&'static str, f64)> {
    let tail = rest.trim_start().to_lowercase();
    let valid = {
        let (head, per) = match tail.split_once('/') {
            Some((head, per)) => (head, Some(per)),
            None => (tail.as_str(), None),
        };
        head.chars()
            .all(|ch| ch.is_ascii_alphabetic() || ch == '%' || ch == '°')
            && per
                .is_none_or(|per| !per.is_empty() && per.chars().all(|ch| ch.is_ascii_alphabetic()))
    };
    if !valid {
        return None;
    }
    unit_of(&tail)
}

/// One plain quantity: a number, a fraction for fire rates (`10/45`), and a
/// unit. A trailing percentage annotation `(+12%)` belongs to the value.
fn quantity(text: &str, allow_fraction: bool) -> Option<Quantity> {
    let mut plain = text
        .trim()
        .replace(['\u{a0}', '\u{202f}'], " ")
        .replace('\u{2212}', "-");
    if let Some(rest) = plain.strip_prefix(['~', '≈']) {
        plain = rest.trim_start().to_string();
    }
    if plain.ends_with("%)") {
        if let Some(open) = plain.rfind('(') {
            let inner = &plain[open + 1..plain.len() - 2];
            let inner = inner.strip_prefix(['+', '-']).unwrap_or(inner);
            if !inner.is_empty()
                && inner.parse::<f64>().is_ok()
                && !inner.starts_with('.')
                && !inner.ends_with('.')
            {
                plain = plain[..open].trim_end().to_string();
            }
        }
    }
    for (value, rest) in number_readings(&plain) {
        let mut denominator = 1.0;
        let mut tail = rest;
        let slash = rest.trim_start();
        if let Some(after) = slash.strip_prefix('/') {
            let after = after.trim_start();
            if let Some((below, rest)) = number_readings(after)
                .into_iter()
                .find(|(_, rest)| unit_tail(rest).is_some())
            {
                if !allow_fraction {
                    return None;
                }
                denominator = below;
                tail = rest;
            }
        }
        let Some((unit, factor)) = unit_tail(tail) else {
            continue;
        };
        if denominator <= 0.0 {
            return None;
        }
        let value = value / denominator * factor;
        return (value.is_finite() && value >= 0.0).then_some(Quantity { value, unit });
    }
    None
}

fn stat_quantity(text: &str, label: &str) -> Option<Quantity> {
    let scalar = quantity(text, FRACTION_LABELS.contains(&label));
    if scalar.is_some() || !SALVO_COUNT_LABELS.contains(&label) {
        return scalar;
    }
    // A volley can list projectiles per launcher, e.g. 5x2 -> 6x2.
    let lower = text.trim().to_lowercase();
    let (first, second) = lower
        .split_once(['x', '×', '*'])
        .map(|(first, second)| (first.trim(), second.trim()))?;
    let number = |s: &str| -> Option<u64> {
        (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse().ok())
            .flatten()
    };
    let total = number(first)?.checked_mul(number(second)?)?;
    Some(Quantity {
        value: total as f64,
        unit: "",
    })
}

fn comparable(before: Quantity, after: Quantity, label: &str) -> bool {
    if before.unit == after.unit {
        return true;
    }
    let seconds = |unit: &str| unit.is_empty() || unit == "s";
    let implicit = IMPLICIT_SECONDS.contains(&label) && seconds(before.unit) && seconds(after.unit);
    let drain = |unit: &str| matches!(unit, "" | "energy" | "energy/s");
    let free_charge = label == "chargedrainrate"
        && (before.value == 0.0 || after.value == 0.0)
        && drain(before.unit)
        && drain(after.unit);
    implicit || free_charge
}

fn boolean(text: &str) -> Option<bool> {
    let text = text.trim();
    let text = text
        .strip_prefix('`')
        .and_then(|inner| inner.strip_suffix('`'))
        .unwrap_or(text);
    match text.to_ascii_lowercase().as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// A `Label: old -> new` line of the patch notes. `stat_context` is the
/// caption of the list item it sits under ("Water speed:"), which names the
/// stat when the line itself names a unit.
pub fn changelog_verdict(change: &ChangelogChange, stat_context: Option<&str>) -> Option<Verdict> {
    let mut label = canonical_label(&change.label);
    // An independent turret tracks targets without the unit turning.
    if label == "turretslavedtobody" || label == "slavedtobody" {
        let (before, after) = (boolean(&change.old)?, boolean(&change.new)?);
        if before == after {
            return None;
        }
        return Some(if after { Verdict::Nerf } else { Verdict::Buff });
    }
    if direction_of(&label).is_none() {
        if let Some(context) = stat_context {
            label = normalize(context);
        }
    }
    let direction = direction_of(&label)??;
    let before = stat_quantity(&change.old, &label)?;
    let after = stat_quantity(&change.new, &label)?;
    if !comparable(before, after, &label) {
        return None;
    }
    verdict(Some(direction), Some(before.value), Some(after.value))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(label: &str, old: &str, new: &str) -> ChangelogChange {
        ChangelogChange {
            label: label.into(),
            old: old.into(),
            new: new.into(),
        }
    }

    #[test]
    fn blueprint_values_follow_their_direction() {
        let health = UnitValueKey::Unit {
            stat: UnitStat::MaxHealth,
        };
        let cost = UnitValueKey::Unit {
            stat: UnitStat::MassCost,
        };
        let delay = UnitValueKey::Weapon {
            weapon: "Gun".into(),
            stat: WeaponStat::SalvoDelay,
        };
        assert_eq!(
            value_verdict(&health, Some(100.0), Some(120.0)),
            Some(Verdict::Buff)
        );
        assert_eq!(
            value_verdict(&cost, Some(100.0), Some(120.0)),
            Some(Verdict::Nerf)
        );
        assert_eq!(value_verdict(&delay, Some(1.0), Some(2.0)), None);
        assert_eq!(value_verdict(&health, None, Some(2.0)), None);
        assert_eq!(value_verdict(&health, Some(2.0), Some(2.0)), None);
    }

    #[test]
    fn plain_note_lines_get_a_verdict() {
        assert_eq!(
            changelog_verdict(&change("Health", "3000", "3,200"), None),
            Some(Verdict::Buff)
        );
        assert_eq!(
            changelog_verdict(&change("Mass cost", "150", "160"), None),
            Some(Verdict::Nerf)
        );
        assert_eq!(
            changelog_verdict(&change("BuildCostMass", "1.000.000", "900 000"), None),
            Some(Verdict::Buff)
        );
        assert_eq!(
            changelog_verdict(&change("Reload time", "2", "1.5s"), None),
            Some(Verdict::Buff)
        );
        assert_eq!(
            changelog_verdict(&change("RateOfFire", "10/45", "10/50"), None),
            Some(Verdict::Nerf)
        );
        assert_eq!(
            changelog_verdict(&change("MuzzleSalvoSize", "5x2", "6x2"), None),
            Some(Verdict::Buff)
        );
        assert_eq!(
            changelog_verdict(&change("UEF HP", "100", "90"), None),
            Some(Verdict::Nerf)
        );
        assert_eq!(
            changelog_verdict(&change("T2 build time", "100", "90"), None),
            Some(Verdict::Buff)
        );
        assert_eq!(
            changelog_verdict(&change("Damage (DPS)", "10 (+5%)", "12"), None),
            Some(Verdict::Buff)
        );
    }

    #[test]
    fn unknown_or_compound_lines_stay_neutral() {
        assert_eq!(
            changelog_verdict(&change("Self damage", "10", "20"), None),
            None
        );
        assert_eq!(
            changelog_verdict(&change("Damage", "64", "57 (DPS 256 -> 228)"), None),
            None
        );
        assert_eq!(
            changelog_verdict(&change("Health", "100 mass", "120"), None),
            None
        );
        assert_eq!(
            changelog_verdict(&change("SalvoDelay", "1", "2"), None),
            None
        );
        assert_eq!(
            changelog_verdict(&change("Health", "1000 over 9.5 seconds", "2"), None),
            None
        );
    }

    #[test]
    fn a_caption_names_the_stat_for_its_unit_lines() {
        let line = change("Ascendant", "3", "3.5");
        assert_eq!(
            changelog_verdict(&line, Some("Water speed:")),
            Some(Verdict::Buff)
        );
        assert_eq!(changelog_verdict(&line, None), None);
    }

    #[test]
    fn slaved_turrets_are_read_as_flags() {
        assert_eq!(
            changelog_verdict(&change("TurretSlavedToBody", "true", "false"), None),
            Some(Verdict::Buff)
        );
        assert_eq!(
            changelog_verdict(&change("TurretSlavedToBody", "`false`", "`true`"), None),
            Some(Verdict::Nerf)
        );
    }
}
