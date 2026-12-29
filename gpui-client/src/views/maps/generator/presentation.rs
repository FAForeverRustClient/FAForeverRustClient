//! Pure formatting, option-constraint and run-outcome helpers for the map
//! generator dialog.
//!
//! Mirrors `ui/src/shared/generatorPresentation.ts` and
//! `ui/src/features/maps/generatorDraft.ts`, calling the Rust domain rules in
//! `faf_domain` directly instead of duplicating them.

use faf_domain::protocol::map_generator::{GeneratorOptions, ValidationIssue};
use faf_domain::protocol::map_generator_name::{
    DecodedMapName, DecodedStyle, MAP_SIZE_STEP, NUM_BINS,
};
use faf_domain::state::GeneratorStatus;

use crate::i18n::{t, t_args, t_count};
use crate::views::maps::filters::kilometres;

/// Density slider resolution: the generator's `NUM_BINS` (127).
pub(super) const DENSITY_BINS: f32 = NUM_BINS as f32;

/// Every map size offered by the generator dialog (5 to 20 km in 1.25 km steps,
/// plus 25 km and 40 km).
pub(super) const MAP_SIZES: [u32; 15] = [
    256, 320, 384, 448, 512, 576, 640, 704, 768, 832, 896, 960, 1024, 1280, 2048,
];

/// Team counts accepted by the generator. `0` is asymmetric (no teams).
pub(super) const TEAM_COUNTS: [u32; 16] = [0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

/// Maximum number of maps produced in a single generation run.
pub(super) const MAX_MAPS_PER_RUN: u32 = 50;

/// How many fitting symmetries an incompatible-symmetry message lists.
const MAX_FITTING_SHOWN: usize = 5;

/// "10 km (512×512)", "17.5 km (896×896)".
pub(super) fn format_map_size(units: u32) -> String {
    let km = t_args("common.kilometres", &[("size", &kilometres(units as i32))]);
    format!("{km} ({units}×{units})")
}

/// Spawn counts (2..=16) that divide evenly among `num_teams`.
pub(super) fn spawn_counts_for(num_teams: u32) -> Vec<u32> {
    (2..=16)
        .filter(|&spawns| num_teams == 0 || spawns % num_teams == 0)
        .collect()
}

/// Move `spawns` onto the nearest count legal for `num_teams`.
pub(super) fn nearest_legal_spawn_count(spawns: u32, num_teams: u32) -> u32 {
    let legal = spawn_counts_for(num_teams);
    if legal.is_empty() || legal.contains(&spawns) {
        return spawns;
    }
    legal
        .into_iter()
        .min_by_key(|&candidate| candidate.abs_diff(spawns))
        .unwrap_or(spawns)
}

/// Update `num_teams` and snap `spawn_count` atomically so switching teams
/// never leaves an illegal spawn count behind.
pub(super) fn apply_team_change(options: &mut GeneratorOptions, num_teams: u32) {
    let current_spawns = options.spawn_count.unwrap_or(6);
    options.num_teams = Some(num_teams);
    options.spawn_count = Some(nearest_legal_spawn_count(current_spawns, num_teams));
}

/// Whether the current form can be submitted for generation.
/// Raw command-line arguments are always allowed through.
pub(super) fn can_generate(options: &GeneratorOptions, issues: &[ValidationIssue]) -> bool {
    if !options.command_line_args.trim().is_empty() {
        return true;
    }
    !issues.iter().any(ValidationIssue::is_fatal)
}

/// Human-readable description of a [`ValidationIssue`] in the active language.
pub(super) fn describe_issue(issue: &ValidationIssue) -> String {
    match issue {
        ValidationIssue::SpawnsNotDivisibleByTeams {
            spawn_count,
            num_teams,
        } => t_args(
            "maps.generate.issue.spawnsNotDivisible",
            &[
                ("spawns", &spawn_count.to_string()),
                ("teams", &num_teams.to_string()),
            ],
        ),
        ValidationIssue::MapSizeNotAMultiple { map_size } => t_args(
            "maps.generate.issue.mapSizeNotMultiple",
            &[
                ("size", &map_size.to_string()),
                ("step", &MAP_SIZE_STEP.to_string()),
            ],
        ),
        ValidationIssue::SymmetryIncompatible {
            symmetries,
            num_teams,
            fitting,
        } => {
            let symmetries_list = symmetries.join(", ");
            let teams = num_teams.to_string();
            if fitting.is_empty() {
                return t_args(
                    "maps.generate.issue.symmetryIncompatible",
                    &[("symmetries", &symmetries_list), ("teams", &teams)],
                );
            }
            let shown = fitting
                .iter()
                .take(MAX_FITTING_SHOWN)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            let rest = fitting.len().saturating_sub(MAX_FITTING_SHOWN);
            let fitting_text = if rest > 0 {
                t_args(
                    "maps.generate.issue.fittingAndMore",
                    &[("list", &shown), ("count", &rest.to_string())],
                )
            } else {
                shown
            };
            t_args(
                "maps.generate.issue.symmetryIncompatibleFitting",
                &[
                    ("symmetries", &symmetries_list),
                    ("teams", &teams),
                    ("fitting", &fitting_text),
                ],
            )
        }
        ValidationIssue::OutOfRange {
            field,
            value,
            min,
            max,
        } => {
            let field_label = range_field_label(field);
            t_args(
                "maps.generate.issue.outOfRange",
                &[
                    ("field", &field_label),
                    ("value", &value.to_string()),
                    ("min", &min.to_string()),
                    ("max", &max.to_string()),
                ],
            )
        }
        ValidationIssue::StyleOutsideItsRange { style, constraints } => t_args(
            "maps.generate.issue.styleOutsideRange",
            &[
                ("style", style),
                ("from", &format_map_size(constraints.min_map_size)),
                ("to", &format_map_size(constraints.max_map_size)),
            ],
        ),
        ValidationIssue::SeedNotAnInteger { seed } => {
            t_args("maps.generate.issue.seedNotInteger", &[("seed", seed)])
        }
        ValidationIssue::NotInThisVersion {
            option,
            value,
            version,
        } => {
            let option_label = option_flag_label(option);
            t_args(
                "maps.generate.issue.notInThisVersion",
                &[
                    ("version", version),
                    ("option", &option_label),
                    ("value", value),
                ],
            )
        }
    }
}

fn range_field_label(field: &str) -> String {
    match field {
        "spawn count" => t("maps.generate.field.spawnCount"),
        "team count" => t("maps.generate.field.teamCount"),
        "map size" => t("maps.generate.field.mapSize"),
        other => capitalize_first(other),
    }
}

fn option_flag_label(option: &str) -> String {
    match option {
        "terrain-symmetry" => t("maps.generate.option.terrain-symmetry"),
        "style" => t("maps.generate.option.style"),
        "terrain-style" => t("maps.generate.option.terrain-style"),
        "texture-style" => t("maps.generate.option.texture-style"),
        "resource-style" => t("maps.generate.option.resource-style"),
        "prop-style" => t("maps.generate.option.prop-style"),
        other => other.replace('-', " "),
    }
}

fn capitalize_first(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `MOUNTAIN_RANGE` -> `Mountain range`.
pub(super) fn title_case(value: &str) -> String {
    let spaced = value.replace('_', " ").to_lowercase();
    capitalize_first(&spaced)
}

/// Keep axis symmetries (`X`, `Z`, `XZ`, `ZX`) uppercase; title-case words.
pub(super) fn format_symmetry(value: &str) -> String {
    let is_axis = (1..=2).contains(&value.len()) && value.bytes().all(|b| matches!(b, b'X'..=b'Z'));
    if is_axis {
        value.to_string()
    } else {
        title_case(value)
    }
}

/// Convert a 0..=1 density fraction to a whole percentage.
pub(super) fn density_percent(fraction: f32) -> i32 {
    (fraction * 100.0).round() as i32
}

/// Readout text for a closed-scale density range slider (`0..=127` bins).
pub(super) fn density_range_readout(low: Option<f32>, high: Option<f32>) -> String {
    if low.is_none() && high.is_none() {
        return t("common.any");
    }
    let low_bin = low.unwrap_or(0.0);
    let high_bin = high.unwrap_or(DENSITY_BINS);
    let format_bin = |bin: f32| format!("{}%", density_percent(bin / DENSITY_BINS));
    if (low_bin - high_bin).abs() < 0.5 {
        return format_bin(low_bin);
    }
    t_args(
        "common.rangeBetween",
        &[
            ("low", &format_bin(low_bin)),
            ("high", &format_bin(high_bin)),
        ],
    )
}

/// Short list of facts for a decoded map name (used in the reproducing banner).
pub(super) fn summarise_decoded_name(decoded: &DecodedMapName) -> Vec<String> {
    let mut parts = vec![
        format_map_size(decoded.map_size),
        t_count(
            "maps.generate.summary.spawns",
            i64::from(decoded.spawn_count),
        ),
        if decoded.num_teams == 0 {
            t("maps.generate.summary.asymmetric")
        } else {
            t_count("maps.generate.teamCount", i64::from(decoded.num_teams))
        },
    ];
    if let Some(symmetry) = &decoded.symmetry {
        parts.push(symmetry.clone());
    }
    if let Some(visibility) = &decoded.visibility {
        parts.push(title_case(visibility));
    } else if let Some(style) = &decoded.style {
        match style {
            DecodedStyle::Predefined { style: Some(name) } => parts.push(title_case(name)),
            DecodedStyle::Predefined { style: None } => {}
            DecodedStyle::Custom {
                terrain_style,
                texture_style,
                ..
            } => {
                for value in [terrain_style.as_deref(), texture_style.as_deref()]
                    .into_iter()
                    .flatten()
                {
                    parts.push(title_case(value));
                }
            }
        }
    }
    parts
}

/// Labelled parameter rows for a decoded generated map (used in the results
/// pane and in the footer of the enlarged previews, here and in Play).
pub(in crate::views) fn generator_parameters(decoded: &DecodedMapName) -> Vec<(String, String)> {
    let mut rows = vec![
        (
            t("maps.generate.mapSize"),
            format_map_size(decoded.map_size),
        ),
        (t("maps.generate.spawns"), decoded.spawn_count.to_string()),
        (
            t("maps.generate.teams"),
            if decoded.num_teams == 0 {
                t("maps.generate.asymmetric")
            } else {
                decoded.num_teams.to_string()
            },
        ),
    ];
    if let Some(symmetry) = &decoded.symmetry {
        rows.push((t("maps.generate.symmetry"), format_symmetry(symmetry)));
    }
    if let Some(visibility) = &decoded.visibility {
        rows.push((t("lobby.browser.visibility"), title_case(visibility)));
    } else if let Some(style) = &decoded.style {
        match style {
            DecodedStyle::Predefined { style: Some(name) } => {
                rows.push((t("maps.generate.styleOfGame"), title_case(name)));
            }
            DecodedStyle::Predefined { style: None } => {}
            DecodedStyle::Custom {
                terrain_style,
                texture_style,
                resource_style,
                prop_style,
                reclaim_density,
                resource_density,
            } => {
                for (label_key, value) in [
                    ("maps.generate.terrain", terrain_style.as_deref()),
                    ("maps.generate.texture", texture_style.as_deref()),
                    ("maps.generate.resources", resource_style.as_deref()),
                    ("maps.generate.props", prop_style.as_deref()),
                ] {
                    if let Some(value) = value {
                        rows.push((t(label_key), title_case(value)));
                    }
                }
                for (label_key, density) in [
                    ("maps.generate.reclaimDensity", *reclaim_density),
                    ("maps.generate.resourceDensity", *resource_density),
                ] {
                    if density.is_finite() {
                        rows.push((t(label_key), format!("{}%", density_percent(density))));
                    }
                }
            }
        }
    }
    rows.push((t("maps.generate.seed"), decoded.seed.clone()));
    rows.push((t("maps.generate.generatorVersion"), decoded.version.clone()));
    rows
}

/// Filter a seed input string to digits and minus signs only, matching the web
/// dialog's `replace(/[^\d-]/g, "")`.
pub(super) fn sanitize_seed(raw: &str) -> String {
    raw.chars()
        .filter(|ch| ch.is_ascii_digit() || *ch == '-')
        .collect()
}

/// Tracks whether an in-flight generation run belongs to this dialog instance,
/// separating sticky previous results and runs started elsewhere from our own.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) enum RunWatch {
    #[default]
    Idle,
    /// Dispatched from this dialog; waiting for `status` to leave `previous`.
    AwaitingStart { previous: GeneratorStatus },
    /// Observed a busy status for our run; waiting for completion or failure.
    Running,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum RunOutcome {
    Waiting,
    Generated(Vec<String>),
    Failed(String),
    Cancelled,
}

impl RunWatch {
    pub fn begin(&mut self, current_status: &GeneratorStatus) {
        *self = Self::AwaitingStart {
            previous: current_status.clone(),
        };
    }

    pub fn observe(&mut self, current: &GeneratorStatus) -> RunOutcome {
        match self {
            Self::Idle => RunOutcome::Waiting,
            Self::AwaitingStart { previous } => {
                if current == previous {
                    return RunOutcome::Waiting;
                }
                if current.is_busy() {
                    *self = Self::Running;
                    return RunOutcome::Waiting;
                }
                self.finish(current)
            }
            Self::Running => {
                if current.is_busy() {
                    return RunOutcome::Waiting;
                }
                self.finish(current)
            }
        }
    }

    fn finish(&mut self, current: &GeneratorStatus) -> RunOutcome {
        *self = Self::Idle;
        match current {
            GeneratorStatus::Generated { maps } => RunOutcome::Generated(maps.clone()),
            GeneratorStatus::Failed { reason } => RunOutcome::Failed(reason.clone()),
            GeneratorStatus::Cancelled => RunOutcome::Cancelled,
            _ => RunOutcome::Waiting,
        }
    }
}

#[cfg(test)]
mod tests {
    use faf_domain::protocol::map_generator::{
        GeneratorOptions, StyleConstraints, ValidationIssue,
    };
    use faf_domain::state::GeneratorStatus;

    use super::{
        apply_team_change, can_generate, density_range_readout, describe_issue, format_map_size,
        format_symmetry, nearest_legal_spawn_count, sanitize_seed, spawn_counts_for, RunOutcome,
        RunWatch,
    };
    use crate::i18n::{lock_language, set_language};

    #[test]
    fn team_change_snaps_spawn_count_to_nearest_legal_multiple() {
        assert_eq!(spawn_counts_for(0).len(), 15);
        assert_eq!(spawn_counts_for(4), vec![4, 8, 12, 16]);
        assert_eq!(nearest_legal_spawn_count(6, 4), 4);
        assert_eq!(nearest_legal_spawn_count(7, 4), 8);

        let mut options = GeneratorOptions::default();
        assert_eq!(options.spawn_count, Some(6));
        apply_team_change(&mut options, 4);
        assert_eq!(options.num_teams, Some(4));
        assert_eq!(options.spawn_count, Some(4));
    }

    #[test]
    fn run_watch_separates_own_runs_from_sticky_and_external_statuses() {
        let mut watch = RunWatch::default();
        let prev = GeneratorStatus::Generated {
            maps: vec!["neroxis_map_generator_1.12.0_old".into()],
        };
        // External failure while idle is ignored.
        assert_eq!(
            watch.observe(&GeneratorStatus::Failed {
                reason: "external".into(),
            }),
            RunOutcome::Waiting
        );

        // Starting a new run ignores the sticky previous status until it moves.
        watch.begin(&prev);
        assert_eq!(watch.observe(&prev), RunOutcome::Waiting);
        assert_eq!(
            watch.observe(&GeneratorStatus::Preparing),
            RunOutcome::Waiting
        );
        // Even if the new run produces the exact same map name, it is delivered.
        assert_eq!(
            watch.observe(&prev),
            RunOutcome::Generated(vec!["neroxis_map_generator_1.12.0_old".into()])
        );
        assert_eq!(watch, RunWatch::Idle);

        // Retrying a failed run reports the same error again once it runs.
        let fail = GeneratorStatus::Failed {
            reason: "offline".into(),
        };
        watch.begin(&fail);
        assert_eq!(watch.observe(&fail), RunOutcome::Waiting);
        assert_eq!(
            watch.observe(&GeneratorStatus::Preparing),
            RunOutcome::Waiting
        );
        assert_eq!(watch.observe(&fail), RunOutcome::Failed("offline".into()));
    }

    #[test]
    fn formatting_and_validation_match_web_rules() {
        let _lock = lock_language();
        set_language("en");

        assert_eq!(format_map_size(512), "10 km (512×512)");
        assert_eq!(format_map_size(896), "17.5 km (896×896)");
        assert_eq!(format_symmetry("ZX"), "ZX");
        assert_eq!(format_symmetry("POINT2"), "Point2");
        assert_eq!(sanitize_seed("abc-123x45"), "-12345");
        assert_eq!(density_range_readout(None, None), "Any");
        assert_eq!(density_range_readout(Some(64.0), Some(64.0)), "50%");
        assert_eq!(density_range_readout(Some(0.0), Some(64.0)), "0% to 50%");

        let advisory = ValidationIssue::StyleOutsideItsRange {
            style: "BIG_ISLANDS".into(),
            constraints: StyleConstraints {
                min_map_size: 768,
                max_map_size: 1024,
                ..Default::default()
            },
        };
        assert!(can_generate(
            &GeneratorOptions::default(),
            std::slice::from_ref(&advisory)
        ));
        assert!(describe_issue(&advisory).contains("15 km (768×768)"));

        let fatal = ValidationIssue::SeedNotAnInteger {
            seed: "oops".into(),
        };
        assert!(!can_generate(
            &GeneratorOptions::default(),
            std::slice::from_ref(&fatal)
        ));
        let raw = GeneratorOptions {
            command_line_args: "--seed 1".into(),
            ..Default::default()
        };
        assert!(can_generate(&raw, &[fatal]));
    }
}
