//! What the player set up for the unit database: the look of the overview and
//! the cards, and the statistics they defined. Kept in a file of its own
//! beside the settings, since they are not filters to be forgotten.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

use faf_domain::protocol::unit_database::catalogue::SearchField;
use faf_domain::protocol::unit_database::formula::parse_label;
use gpui_kit::{App, Context};
use serde_json::{json, Map, Value};

use super::card::SectionKind;

/// What a value is set against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cost {
    Mass,
    Energy,
    BuildTime,
}

impl Cost {
    pub const ALL: [Cost; 3] = [Self::Mass, Self::Energy, Self::BuildTime];

    pub fn blueprint_key(self) -> &'static str {
        match self {
            Self::Mass => "BuildCostMass",
            Self::Energy => "BuildCostEnergy",
            Self::BuildTime => "BuildTime",
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Mass => "units.cost.mass",
            Self::Energy => "units.cost.energy",
            Self::BuildTime => "units.cost.time",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Mass => "mass",
            Self::Energy => "energy",
            Self::BuildTime => "time",
        }
    }
}

/// A statistic the player defined.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stat {
    pub id: u64,
    pub label: String,
    pub formula: String,
    pub full_line: bool,
    pub always_shown: bool,
    pub shorten: bool,
    pub hidden: bool,
    /// The variables' default values.
    pub variables: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Preferences {
    /// The list by type instead of the build icons.
    pub by_type: bool,
    pub search_fields: Vec<SearchField>,
    pub hidden_sections: BTreeSet<SectionKind>,
    pub show_id: bool,
    pub hide_titles: bool,
    pub compact: bool,
    pub upgrade_tabs: bool,
    pub highlight_groups: bool,
    pub muzzle_velocity: bool,
    pub firing_tolerance: bool,
    pub turret_yaw: bool,
    pub health_cost: Cost,
    pub health_inverted: bool,
    pub damage_cost: Cost,
    pub damage_per_minute: bool,
    pub damage_inverted: bool,
    pub stats: Vec<Stat>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            by_type: false,
            search_fields: SearchField::DEFAULT.to_vec(),
            hidden_sections: BTreeSet::new(),
            show_id: false,
            hide_titles: false,
            compact: true,
            upgrade_tabs: true,
            highlight_groups: true,
            muzzle_velocity: true,
            firing_tolerance: false,
            turret_yaw: false,
            health_cost: Cost::Mass,
            health_inverted: false,
            damage_cost: Cost::Mass,
            damage_per_minute: false,
            damage_inverted: false,
            stats: Vec::new(),
        }
    }
}

/// The settings that are on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggle {
    ShowId,
    HideTitles,
    Compact,
    UpgradeTabs,
    HighlightGroups,
    MuzzleVelocity,
    FiringTolerance,
    TurretYaw,
    HealthInverted,
    DamageInverted,
}

impl Toggle {
    const ALL: [Toggle; 10] = [
        Self::ShowId,
        Self::HideTitles,
        Self::Compact,
        Self::UpgradeTabs,
        Self::HighlightGroups,
        Self::MuzzleVelocity,
        Self::FiringTolerance,
        Self::TurretYaw,
        Self::HealthInverted,
        Self::DamageInverted,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::ShowId => "showId",
            Self::HideTitles => "hideTitles",
            Self::Compact => "compact",
            Self::UpgradeTabs => "upgradeTabs",
            Self::HighlightGroups => "highlightGroups",
            Self::MuzzleVelocity => "muzzleVelocity",
            Self::FiringTolerance => "firingTolerance",
            Self::TurretYaw => "turretYaw",
            Self::HealthInverted => "healthInverted",
            Self::DamageInverted => "damageInverted",
        }
    }

    pub fn of(self, preferences: &Preferences) -> bool {
        match self {
            Self::ShowId => preferences.show_id,
            Self::HideTitles => preferences.hide_titles,
            Self::Compact => preferences.compact,
            Self::UpgradeTabs => preferences.upgrade_tabs,
            Self::HighlightGroups => preferences.highlight_groups,
            Self::MuzzleVelocity => preferences.muzzle_velocity,
            Self::FiringTolerance => preferences.firing_tolerance,
            Self::TurretYaw => preferences.turret_yaw,
            Self::HealthInverted => preferences.health_inverted,
            Self::DamageInverted => preferences.damage_inverted,
        }
    }

    pub fn slot(self, preferences: &mut Preferences) -> &mut bool {
        match self {
            Self::ShowId => &mut preferences.show_id,
            Self::HideTitles => &mut preferences.hide_titles,
            Self::Compact => &mut preferences.compact,
            Self::UpgradeTabs => &mut preferences.upgrade_tabs,
            Self::HighlightGroups => &mut preferences.highlight_groups,
            Self::MuzzleVelocity => &mut preferences.muzzle_velocity,
            Self::FiringTolerance => &mut preferences.firing_tolerance,
            Self::TurretYaw => &mut preferences.turret_yaw,
            Self::HealthInverted => &mut preferences.health_inverted,
            Self::DamageInverted => &mut preferences.damage_inverted,
        }
    }
}

impl Preferences {
    fn to_json(&self) -> Value {
        let mut result = Map::new();
        for toggle in Toggle::ALL {
            result.insert(toggle.key().into(), json!(toggle.of(self)));
        }
        result.insert("byType".into(), json!(self.by_type));
        result.insert("damagePerMinute".into(), json!(self.damage_per_minute));
        result.insert("healthCost".into(), json!(self.health_cost.name()));
        result.insert("damageCost".into(), json!(self.damage_cost.name()));
        let fields: Vec<_> = self.search_fields.iter().map(|field| field.key()).collect();
        result.insert("searchFields".into(), json!(fields));
        let hidden: Vec<_> = self.hidden_sections.iter().map(|own| own.key()).collect();
        result.insert("hiddenSections".into(), json!(hidden));
        let stats: Vec<_> = self
            .stats
            .iter()
            .map(|stat| {
                json!({
                    "id": stat.id,
                    "label": stat.label,
                    "formula": stat.formula,
                    "fullLine": stat.full_line,
                    "alwaysShown": stat.always_shown,
                    "shorten": stat.shorten,
                    "hidden": stat.hidden,
                    "variables": stat.variables,
                })
            })
            .collect();
        result.insert("stats".into(), json!(stats));
        Value::Object(result)
    }

    /// Anything missing or unreadable keeps its default.
    fn from_json(value: &Value) -> Self {
        let mut result = Self::default();
        let flag = |name: &str| value.get(name).and_then(Value::as_bool);
        for toggle in Toggle::ALL {
            if let Some(on) = flag(toggle.key()) {
                *toggle.slot(&mut result) = on;
            }
        }
        result.by_type = flag("byType").unwrap_or_default();
        result.damage_per_minute = flag("damagePerMinute").unwrap_or_default();
        let cost = |name: &str| {
            let name = value.get(name)?.as_str()?;
            Cost::ALL.into_iter().find(|cost| cost.name() == name)
        };
        result.health_cost = cost("healthCost").unwrap_or(Cost::Mass);
        result.damage_cost = cost("damageCost").unwrap_or(Cost::Mass);
        let names = |name: &str| -> Option<Vec<&str>> {
            Some(
                value
                    .get(name)?
                    .as_array()?
                    .iter()
                    .filter_map(Value::as_str)
                    .collect(),
            )
        };
        if let Some(names) = names("searchFields") {
            let fields: Vec<_> = SearchField::ALL
                .into_iter()
                .filter(|field| names.contains(&field.key()))
                .collect();
            if !fields.is_empty() {
                result.search_fields = fields;
            }
        }
        if let Some(names) = names("hiddenSections") {
            result.hidden_sections = SectionKind::OPTIONAL
                .into_iter()
                .filter(|section| names.contains(&section.key()))
                .collect();
        }
        for stat in value
            .get("stats")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let text = |name: &str| {
                stat.get(name)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            let on = |name: &str| stat.get(name).and_then(Value::as_bool).unwrap_or_default();
            let id = stat
                .get("id")
                .and_then(Value::as_u64)
                .filter(|id| result.stats.iter().all(|own| own.id != *id))
                .unwrap_or_else(|| result.next_stat_id());
            result.stats.push(Stat {
                id,
                label: text("label"),
                formula: text("formula"),
                full_line: on("fullLine"),
                always_shown: on("alwaysShown"),
                shorten: on("shorten"),
                hidden: on("hidden"),
                variables: stat
                    .get("variables")
                    .and_then(Value::as_object)
                    .into_iter()
                    .flatten()
                    .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
                    .collect(),
            });
        }
        result
    }

    pub fn next_stat_id(&self) -> u64 {
        self.stats.iter().map(|stat| stat.id).max().unwrap_or(0) + 1
    }
}

/// The preferences, and the values of statistics' variables set while
/// comparing, which last until the client closes.
#[derive(Default)]
pub struct Store {
    pub preferences: Preferences,
    for_all: HashMap<(u64, String), String>,
    for_unit: HashMap<(String, u64, String), String>,
}

impl Store {
    pub fn change(&mut self, change: impl FnOnce(&mut Preferences), cx: &mut Context<Self>) {
        let mut next = self.preferences.clone();
        change(&mut next);
        if next != self.preferences {
            self.preferences = next;
            self.save(cx);
            cx.notify();
        }
    }

    pub fn change_stat(&mut self, id: u64, change: impl FnOnce(&mut Stat), cx: &mut Context<Self>) {
        self.change(
            |preferences| {
                if let Some(stat) = preferences.stats.iter_mut().find(|stat| stat.id == id) {
                    change(stat);
                    // A renamed variable leaves its old default behind.
                    if let Ok(label) = parse_label(&stat.label) {
                        stat.variables
                            .retain(|name, _| label.variables.contains(name));
                    }
                }
            },
            cx,
        );
    }

    /// A variable's value for a unit, as typed.
    pub fn variable(&self, stat: &Stat, unit: &str, name: &str) -> String {
        self.for_unit
            .get(&(unit.to_owned(), stat.id, name.to_owned()))
            .or_else(|| self.for_all.get(&(stat.id, name.to_owned())))
            .or_else(|| stat.variables.get(name))
            .filter(|value| !value.is_empty())
            .cloned()
            .unwrap_or_else(|| "0".into())
    }

    /// Set a statistic's variables for one unit, or for all of them. An empty
    /// value goes back to the default.
    pub fn set_variables(
        &mut self,
        stat: u64,
        unit: Option<&str>,
        values: Vec<(String, String)>,
        cx: &mut Context<Self>,
    ) {
        for (name, value) in values {
            let value = Some(value.trim().to_owned()).filter(|value| !value.is_empty());
            if let Some(unit) = unit {
                let key = (unit.to_owned(), stat, name);
                match value {
                    Some(value) => self.for_unit.insert(key, value),
                    None => self.for_unit.remove(&key),
                };
            } else {
                self.for_unit
                    .retain(|(_, own, variable), _| *own != stat || *variable != name);
                let key = (stat, name);
                match value {
                    Some(value) => self.for_all.insert(key, value),
                    None => self.for_all.remove(&key),
                };
            }
        }
        cx.notify();
    }

    fn save(&self, cx: &App) {
        let text = self.preferences.to_json().to_string();
        crate::local_save::enqueue(cx, move || write(text));
    }
}

fn path() -> PathBuf {
    faf_app::infra::settings_file::resolve_path().with_file_name("gpui-units.json")
}

/// Read the stored preferences. Reads a file, so call it off the interface
/// thread.
pub fn read() -> Preferences {
    std::fs::read(path())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .map_or_else(Preferences::default, |value| Preferences::from_json(&value))
}

fn write(text: String) {
    let path = path();
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    let saved = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&temporary, text))
        .and_then(|()| std::fs::rename(&temporary, &path));
    if let Err(error) = saved {
        let _ = std::fs::remove_file(temporary);
        tracing::warn!(kind = ?error.kind(), "could not save the unit database's settings");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_survive_a_restart() {
        let mut preferences = Preferences {
            by_type: true,
            show_id: true,
            compact: false,
            damage_cost: Cost::BuildTime,
            damage_per_minute: true,
            search_fields: vec![SearchField::Id, SearchField::Abilities],
            ..Preferences::default()
        };
        preferences.hidden_sections.insert(SectionKind::Intel);
        preferences.stats.push(Stat {
            id: 3,
            label: "power(X)".into(),
            formula: "X * unit.Defense.Health".into(),
            full_line: true,
            variables: [("X".to_owned(), "2".to_owned())].into(),
            ..Stat::default()
        });
        assert_eq!(Preferences::from_json(&preferences.to_json()), preferences);
        assert_eq!(preferences.next_stat_id(), 4);
    }

    #[test]
    fn a_damaged_file_keeps_the_defaults() {
        let value = json!({ "searchFields": ["nonsense"], "healthCost": 4, "stats": [{}, {}] });
        let preferences = Preferences::from_json(&value);
        assert_eq!(preferences.search_fields, SearchField::DEFAULT.to_vec());
        assert_eq!(preferences.health_cost, Cost::Mass);
        assert_eq!(preferences.stats[0].id, 1);
        assert_eq!(preferences.stats[1].id, 2);
    }
}
