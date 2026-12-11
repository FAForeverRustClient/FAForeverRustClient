//! Pure build-order milestone timing and per-builder build-flow reconstruction.
//!
//! Ported from `ui/src/features/replays/analysis/buildOrder.ts` and
//! `buildFlow.ts`.

use std::collections::{BTreeMap, HashMap};

use faf_domain::protocol::unit_history::{UnitKind, UnitRole, UnitSummary};
use faf_domain::state::{ReplayOrder, ReplayQueueChange};

use super::model::{AnalysedPlayer, TICKS_PER_SECOND};

/// `EUnitCommandType` values a build order is made of.
pub const BUILD_FACTORY: i32 = 7;
pub const BUILD_MOBILE: i32 = 8;
pub const UPGRADE: i32 = 27;
pub const SCRIPT: i32 = 28;

/// Shared lane id for upgrades of structures that build nothing themselves.
pub const UPGRADES_LANE: i32 = -1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildEntry {
    pub key: String,
    pub tick: u32,
    pub unit: Option<String>,
    pub enhancement: Option<String>,
    pub quantity: i32,
    pub queue_change: bool,
    pub upgrade: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MilestoneId {
    LandFactory,
    AirFactory,
    NavalFactory,
    Hydrocarbon,
    EnergyStorage,
    MassUpgrade,
    AcuUpgrade,
    T2Factory,
    T2Unit,
    T3Factory,
    T3Unit,
    Experimental,
}

pub const MILESTONES: [MilestoneId; 12] = [
    MilestoneId::LandFactory,
    MilestoneId::AirFactory,
    MilestoneId::NavalFactory,
    MilestoneId::Hydrocarbon,
    MilestoneId::EnergyStorage,
    MilestoneId::MassUpgrade,
    MilestoneId::AcuUpgrade,
    MilestoneId::T2Factory,
    MilestoneId::T2Unit,
    MilestoneId::T3Factory,
    MilestoneId::T3Unit,
    MilestoneId::Experimental,
];

impl MilestoneId {
    pub fn label_key(self) -> &'static str {
        match self {
            Self::LandFactory => "replays.buildOrder.milestone.landFactory",
            Self::AirFactory => "replays.buildOrder.milestone.airFactory",
            Self::NavalFactory => "replays.buildOrder.milestone.navalFactory",
            Self::Hydrocarbon => "replays.buildOrder.milestone.hydrocarbon",
            Self::EnergyStorage => "replays.buildOrder.milestone.energyStorage",
            Self::MassUpgrade => "replays.buildOrder.milestone.massUpgrade",
            Self::AcuUpgrade => "replays.buildOrder.milestone.acuUpgrade",
            Self::T2Factory => "replays.buildOrder.milestone.t2Factory",
            Self::T2Unit => "replays.buildOrder.milestone.t2Unit",
            Self::T3Factory => "replays.buildOrder.milestone.t3Factory",
            Self::T3Unit => "replays.buildOrder.milestone.t3Unit",
            Self::Experimental => "replays.buildOrder.milestone.experimental",
        }
    }
}

pub type UnitCatalogue = HashMap<String, UnitSummary>;

/// Installed units keyed by upper-case blueprint id.
pub fn unit_catalogue(units: &[UnitSummary]) -> UnitCatalogue {
    units
        .iter()
        .map(|unit| (unit.id.to_ascii_uppercase(), unit.clone()))
        .collect()
}

fn is_factory_role(unit: Option<&UnitSummary>) -> bool {
    matches!(
        unit.and_then(|u| u.role),
        Some(UnitRole::LandFactory | UnitRole::AirFactory | UnitRole::NavalFactory)
    )
}

fn is_factory(unit: Option<&UnitSummary>, tech: u8) -> bool {
    unit.is_some_and(|u| u.tech == Some(tech)) && is_factory_role(unit)
}

fn is_mobile(unit: Option<&UnitSummary>, tech: u8) -> bool {
    unit.is_some_and(|u| u.kind != UnitKind::Structure && u.tech == Some(tech))
}

/// Whether a commander enhancement id removes an upgrade (`T3EngineeringRemove`).
pub fn is_enhancement_removal(enhancement: &str) -> bool {
    enhancement.len() > "Remove".len() && enhancement.ends_with("Remove")
}

/// What one player ordered built, in tick order (orders before queue changes
/// on the same tick).
pub fn build_entries(
    orders: &[ReplayOrder],
    queue_changes: &[ReplayQueueChange],
    source: i32,
) -> Vec<BuildEntry> {
    let mut entries = Vec::new();
    for order in orders {
        if order.source != source {
            continue;
        }
        if let Some(entry) = entry_of(order) {
            entries.push(entry);
        }
    }
    for change in queue_changes {
        if change.source != source || change.delta == 0 {
            continue;
        }
        entries.push(BuildEntry {
            key: String::new(),
            tick: change.tick,
            unit: (!change.blueprint.is_empty()).then(|| change.blueprint.to_ascii_uppercase()),
            enhancement: None,
            quantity: change.delta,
            queue_change: true,
            upgrade: false,
        });
    }
    entries.sort_by(|left, right| {
        left.tick
            .cmp(&right.tick)
            .then_with(|| left.queue_change.cmp(&right.queue_change))
    });
    for (index, entry) in entries.iter_mut().enumerate() {
        entry.key = format!("{source}:{index}");
    }
    entries
}

fn entry_of(order: &ReplayOrder) -> Option<BuildEntry> {
    let unit = (!order.blueprint.is_empty()).then(|| order.blueprint.to_ascii_uppercase());
    match order.command {
        BUILD_FACTORY => unit.map(|unit| BuildEntry {
            key: String::new(),
            tick: order.tick,
            unit: Some(unit),
            enhancement: None,
            quantity: order.units.max(1) as i32,
            queue_change: false,
            upgrade: false,
        }),
        BUILD_MOBILE => unit.map(|unit| BuildEntry {
            key: String::new(),
            tick: order.tick,
            unit: Some(unit),
            enhancement: None,
            quantity: 1,
            queue_change: false,
            upgrade: false,
        }),
        UPGRADE => unit.map(|unit| BuildEntry {
            key: String::new(),
            tick: order.tick,
            unit: Some(unit),
            enhancement: None,
            quantity: order.units.max(1) as i32,
            queue_change: false,
            upgrade: true,
        }),
        SCRIPT => (!order.enhancement.is_empty()).then(|| BuildEntry {
            key: String::new(),
            tick: order.tick,
            unit: None,
            enhancement: Some(order.enhancement.clone()),
            quantity: 1,
            queue_change: false,
            upgrade: false,
        }),
        _ => None,
    }
}

/// First tick each milestone was reached, or `None` when never ordered.
pub fn milestone_ticks(
    entries: &[BuildEntry],
    units: &UnitCatalogue,
) -> BTreeMap<MilestoneId, Option<u32>> {
    let mut found: BTreeMap<MilestoneId, Option<u32>> =
        MILESTONES.into_iter().map(|id| (id, None)).collect();
    for entry in entries {
        if entry.queue_change || entry.quantity <= 0 {
            continue;
        }
        let unit = entry.unit.as_deref().and_then(|id| units.get(id));
        for id in MILESTONES {
            if found[&id].is_none() && matches_milestone(id, entry, unit) {
                found.insert(id, Some(entry.tick));
            }
        }
    }
    found
}

fn matches_milestone(id: MilestoneId, entry: &BuildEntry, unit: Option<&UnitSummary>) -> bool {
    match id {
        MilestoneId::LandFactory => {
            unit.is_some_and(|u| u.role == Some(UnitRole::LandFactory) && u.tech == Some(1))
        }
        MilestoneId::AirFactory => {
            unit.is_some_and(|u| u.role == Some(UnitRole::AirFactory) && u.tech == Some(1))
        }
        MilestoneId::NavalFactory => {
            unit.is_some_and(|u| u.role == Some(UnitRole::NavalFactory) && u.tech == Some(1))
        }
        MilestoneId::Hydrocarbon => unit.is_some_and(|u| u.role == Some(UnitRole::Hydrocarbon)),
        MilestoneId::EnergyStorage => unit.is_some_and(|u| u.role == Some(UnitRole::EnergyStorage)),
        MilestoneId::MassUpgrade => {
            unit.is_some_and(|u| u.role == Some(UnitRole::MassExtractor) && u.tech == Some(2))
        }
        MilestoneId::AcuUpgrade => entry
            .enhancement
            .as_deref()
            .is_some_and(|name| !is_enhancement_removal(name)),
        MilestoneId::T2Factory => is_factory(unit, 2),
        MilestoneId::T2Unit => is_mobile(unit, 2),
        MilestoneId::T3Factory => is_factory(unit, 3),
        MilestoneId::T3Unit => is_mobile(unit, 3),
        MilestoneId::Experimental => unit.is_some_and(|u| u.tech == Some(4)),
    }
}

/// Format a commander upgrade blueprint id as spaced words.
pub fn enhancement_words(id: &str) -> String {
    let mut name = id.strip_prefix("FAF_").unwrap_or(id);
    if is_enhancement_removal(name) {
        name = &name[..name.len() - "Remove".len()];
    }
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::with_capacity(name.len() + 6);
    for (i, &ch) in chars.iter().enumerate() {
        if i > 0 {
            let prev = chars[i - 1];
            let next = chars.get(i + 1).copied();
            let lower_or_digit_to_upper =
                (prev.is_ascii_lowercase() || prev.is_ascii_digit()) && ch.is_ascii_uppercase();
            let acronym_to_word = prev.is_ascii_uppercase()
                && ch.is_ascii_uppercase()
                && next.is_some_and(|n| n.is_ascii_lowercase());
            if lower_or_digit_to_upper || acronym_to_word {
                out.push(' ');
            }
        }
        out.push(ch);
    }
    out.trim().to_owned()
}

/// Default two players to compare: first of each of the first two teams, else
/// the first two players.
pub fn default_pair(players: &[AnalysedPlayer]) -> Option<(i32, i32)> {
    let first = players.first()?;
    if players.len() < 2 {
        return None;
    }
    let rival = players
        .iter()
        .find(|player| player.team != first.team)
        .unwrap_or(&players[1]);
    Some((first.source, rival.source))
}

// ---- `buildFlow.ts`

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FlowCategory {
    Acu,
    Factory,
    Engie,
    Mex,
    Power,
    Structure,
    Unit,
    Bomber,
    Interceptor,
}

impl FlowCategory {
    /// Design token name without `--color-`, matching `tokens.css`.
    pub fn color_token(self) -> &'static str {
        match self {
            Self::Acu => "bo-acu",
            Self::Factory => "bo-factory",
            Self::Engie => "bo-engie",
            Self::Mex => "bo-mex",
            Self::Power => "bo-power",
            Self::Structure => "bo-structure",
            Self::Unit => "bo-unit",
            Self::Bomber => "bo-bomber",
            Self::Interceptor => "bo-interceptor",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LaneKind {
    Acu,
    Engineer,
    Factory,
    Upgrades,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowNode {
    pub key: String,
    pub ordered: u32,
    pub start: u32,
    pub end: Option<u32>,
    pub unit: Option<String>,
    pub enhancement: Option<String>,
    pub category: FlowCategory,
    pub cancelled: bool,
    pub builders: u32,
    pub child: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowLane {
    pub id: i32,
    pub unit: i32,
    pub kind: LaneKind,
    pub index: usize,
    pub layer: Option<UnitKind>,
    pub category: FlowCategory,
    pub nodes: Vec<FlowNode>,
}

const FALLBACK_ACU_RATE: f64 = 10.0;
const FALLBACK_ENGINEER_RATE: f64 = 5.0;
const FALLBACK_FACTORY_RATE: f64 = 20.0;
const FALLBACK_UPGRADE_RATE: f64 = 10.0;

fn faction_prefix(faction: i32) -> &'static str {
    match faction {
        2 => "UA",
        3 => "UR",
        4 => "XS",
        _ => "UE",
    }
}

fn faction_name(faction: i32) -> &'static str {
    match faction {
        2 => "Aeon",
        3 => "Cybran",
        4 => "Seraphim",
        _ => "UEF",
    }
}

fn engineer_suffix(tech: u8) -> &'static str {
    match tech {
        2 => "L0208",
        3 => "L0309",
        _ => "L0105",
    }
}

pub fn category_of(unit: Option<&UnitSummary>) -> FlowCategory {
    let Some(unit) = unit else {
        return FlowCategory::Unit;
    };
    if is_factory_role(Some(unit)) {
        return FlowCategory::Factory;
    }
    if unit.role == Some(UnitRole::MassExtractor) {
        return FlowCategory::Mex;
    }
    let icon = unit.strategic_icon.as_deref().unwrap_or("");
    if icon.contains("engineer") {
        return FlowCategory::Engie;
    }
    if unit.role == Some(UnitRole::Hydrocarbon) || icon.ends_with("_energy") {
        return FlowCategory::Power;
    }
    if unit.kind == UnitKind::Structure {
        return FlowCategory::Structure;
    }
    if unit.kind == UnitKind::Air {
        let words = format!(
            "{} {}",
            unit.name.as_deref().unwrap_or(""),
            unit.description.as_deref().unwrap_or("")
        )
        .to_lowercase();
        if words.contains("bomber") || words.contains("gunship") {
            return FlowCategory::Bomber;
        }
        if words.contains("interceptor") || words.contains("fighter") {
            return FlowCategory::Interceptor;
        }
    }
    FlowCategory::Unit
}

fn factory_of<'a>(
    catalogue: &'a UnitCatalogue,
    faction: &str,
    layer: UnitKind,
    tech: u8,
) -> Option<&'a UnitSummary> {
    let role = match layer {
        UnitKind::Air => UnitRole::AirFactory,
        UnitKind::Naval => UnitRole::NavalFactory,
        _ => UnitRole::LandFactory,
    };
    let mut best: Option<&UnitSummary> = None;
    for unit in catalogue.values() {
        if unit.role != Some(role)
            || unit.faction.as_deref() != Some(faction)
            || unit.tech != Some(tech)
        {
            continue;
        }
        let better = match best {
            None => true,
            Some(current) => {
                unit.sort_priority.unwrap_or(u32::MAX) < current.sort_priority.unwrap_or(u32::MAX)
            }
        };
        if better {
            best = Some(unit);
        }
    }
    best
}

fn build_ticks(unit: Option<&UnitSummary>, rate: f64) -> u32 {
    let Some(build_time) = unit.and_then(|u| u.build_time) else {
        return 0;
    };
    if build_time <= 0.0 || rate <= 0.0 {
        return 0;
    }
    ((build_time / rate) * f64::from(TICKS_PER_SECOND)).round() as u32
}

fn lane_category(kind: LaneKind) -> FlowCategory {
    match kind {
        LaneKind::Acu => FlowCategory::Acu,
        LaneKind::Engineer => FlowCategory::Engie,
        LaneKind::Factory => FlowCategory::Factory,
        LaneKind::Upgrades => FlowCategory::Structure,
    }
}

fn layer_of(node: &FlowNode, catalogue: &UnitCatalogue) -> Option<UnitKind> {
    let role = node
        .unit
        .as_deref()
        .and_then(|id| catalogue.get(id))
        .and_then(|u| u.role)?;
    match role {
        UnitRole::LandFactory => Some(UnitKind::Land),
        UnitRole::AirFactory => Some(UnitKind::Air),
        UnitRole::NavalFactory => Some(UnitKind::Naval),
        _ => None,
    }
}

fn is_build_order(order: &ReplayOrder) -> bool {
    (matches!(order.command, BUILD_FACTORY | BUILD_MOBILE | UPGRADE) && !order.blueprint.is_empty())
        || (order.command == SCRIPT && !order.enhancement.is_empty())
}

/// Reconstruct one player's build-order lanes, ACU first, Upgrades last.
pub fn build_flow(
    orders_all: &[ReplayOrder],
    queue_changes: &[ReplayQueueChange],
    source: i32,
    faction: i32,
    catalogue: &UnitCatalogue,
) -> Vec<FlowLane> {
    let prefix = faction_prefix(faction);
    let faction_label = faction_name(faction);
    let own: Vec<&ReplayOrder> = orders_all
        .iter()
        .filter(|order| order.source == source)
        .collect();

    // Track net count per order index in `own`.
    let mut counts: HashMap<usize, i32> = HashMap::new();
    let mut latest: HashMap<u32, usize> = HashMap::new();
    let mut given = 0usize;
    for change in queue_changes {
        if change.source != source {
            continue;
        }
        while given < own.len() && own[given].tick <= change.tick {
            latest.insert(own[given].id, given);
            given += 1;
        }
        if let Some(&own_idx) = latest.get(&change.order) {
            if is_build_order(own[own_idx]) {
                let entry = counts.entry(own_idx).or_insert(1);
                *entry += change.delta;
            }
        }
    }

    let mut lanes: Vec<FlowLane> = Vec::new();
    let mut current: HashMap<u32, usize> = HashMap::new();
    let mut upgrades_idx: Option<usize> = None;

    let open_lane = |lanes: &mut Vec<FlowLane>,
                     current: &mut HashMap<u32, usize>,
                     unit_number: i32,
                     kind: LaneKind|
     -> usize {
        let idx = lanes.len();
        let id = if kind == LaneKind::Upgrades {
            UPGRADES_LANE
        } else {
            idx as i32
        };
        lanes.push(FlowLane {
            id,
            unit: unit_number,
            kind,
            index: 0,
            layer: None,
            category: lane_category(kind),
            nodes: Vec::new(),
        });
        if kind != LaneKind::Upgrades {
            if let Ok(unit_u32) = u32::try_from(unit_number) {
                current.insert(unit_u32, idx);
            }
        }
        idx
    };

    let mut position = 0usize;
    for (own_idx, order) in own.iter().enumerate() {
        if !is_build_order(order) {
            continue;
        }
        let unit_id = (!order.blueprint.is_empty()).then(|| order.blueprint.to_ascii_uppercase());
        let unit = unit_id.as_deref().and_then(|id| catalogue.get(id));
        let held = current.get(&order.unit).copied();
        let lane_idx = if order.command == BUILD_FACTORY {
            match held {
                Some(idx) if lanes[idx].kind == LaneKind::Factory => idx,
                _ => open_lane(
                    &mut lanes,
                    &mut current,
                    order.unit as i32,
                    LaneKind::Factory,
                ),
            }
        } else if order.command == UPGRADE {
            if !is_factory_role(unit) {
                *upgrades_idx.get_or_insert_with(|| {
                    open_lane(&mut lanes, &mut current, UPGRADES_LANE, LaneKind::Upgrades)
                })
            } else {
                match held {
                    Some(idx) if lanes[idx].kind == LaneKind::Factory => idx,
                    _ => open_lane(
                        &mut lanes,
                        &mut current,
                        order.unit as i32,
                        LaneKind::Factory,
                    ),
                }
            }
        } else if let Some(idx) = held.filter(|&idx| lanes[idx].kind != LaneKind::Factory) {
            idx
        } else {
            let kind = if lanes.iter().any(|other| other.kind == LaneKind::Acu) {
                LaneKind::Engineer
            } else {
                LaneKind::Acu
            };
            open_lane(&mut lanes, &mut current, order.unit as i32, kind)
        };

        if lanes[lane_idx].kind == LaneKind::Factory
            && lanes[lane_idx].layer.is_none()
            && order.command == BUILD_FACTORY
        {
            if let Some(unit) = unit {
                lanes[lane_idx].layer = Some(unit.kind);
            }
        }
        lanes[lane_idx].nodes.push(FlowNode {
            key: format!("{source}:{position}"),
            ordered: order.tick,
            start: order.tick,
            end: None,
            unit: unit_id,
            enhancement: (!order.enhancement.is_empty()).then(|| order.enhancement.clone()),
            category: if order.command == SCRIPT {
                FlowCategory::Acu
            } else {
                category_of(unit)
            },
            cancelled: counts.get(&own_idx).copied().unwrap_or(1) <= 0,
            builders: if order.command == BUILD_MOBILE {
                order.units.max(1)
            } else {
                1
            },
            child: None,
        });
        position += 1;
    }

    // Reckon build start/end sequentially along each lane.
    for lane in &mut lanes {
        let mut free: u32 = 0;
        let mut factory_tech: u8 = 1;
        let engineer_tech: u8 = lane
            .nodes
            .iter()
            .filter_map(|node| {
                node.unit
                    .as_deref()
                    .and_then(|id| catalogue.get(id))
                    .and_then(|u| u.tech)
            })
            .filter(|&tech| tech <= 3)
            .max()
            .unwrap_or(1)
            .clamp(1, 3);
        for node in &mut lane.nodes {
            let unit = node.unit.as_deref().and_then(|id| catalogue.get(id));
            if node.cancelled {
                node.start = node.ordered;
                node.end = Some(node.ordered);
                continue;
            }
            let rate = match lane.kind {
                LaneKind::Acu => catalogue
                    .get(&format!("{prefix}L0001"))
                    .and_then(|u| u.build_rate)
                    .unwrap_or(FALLBACK_ACU_RATE),
                LaneKind::Engineer => catalogue
                    .get(&format!("{prefix}{}", engineer_suffix(engineer_tech)))
                    .and_then(|u| u.build_rate)
                    .unwrap_or(FALLBACK_ENGINEER_RATE),
                LaneKind::Factory => {
                    if let Some(tech) = unit.and_then(|u| u.tech) {
                        if is_factory_role(unit) || tech <= 3 {
                            factory_tech = factory_tech.max(tech);
                        }
                    }
                    factory_of(
                        catalogue,
                        faction_label,
                        lane.layer.unwrap_or(UnitKind::Land),
                        factory_tech,
                    )
                    .and_then(|u| u.build_rate)
                    .unwrap_or(FALLBACK_FACTORY_RATE)
                }
                LaneKind::Upgrades => {
                    let prev_tech = unit.and_then(|u| u.tech).unwrap_or(2).saturating_sub(1);
                    catalogue
                        .values()
                        .find(|candidate| {
                            candidate.role == unit.and_then(|u| u.role)
                                && candidate.faction.as_deref() == Some(faction_label)
                                && candidate.tech == Some(prev_tech)
                        })
                        .and_then(|u| u.build_rate)
                        .unwrap_or(FALLBACK_UPGRADE_RATE)
                }
            };
            node.start = if lane.kind == LaneKind::Upgrades {
                node.ordered
            } else {
                node.ordered.max(free)
            };
            node.end = if node.enhancement.is_some() {
                None
            } else {
                Some(
                    node.start
                        .saturating_add(build_ticks(unit, rate * f64::from(node.builders))),
                )
            };
            if lane.kind != LaneKind::Upgrades {
                free = node.end.unwrap_or(node.start);
            }
        }
    }

    // Order lanes by first order for branch matching and numbering.
    let first_order = |lane: &FlowLane| lane.nodes.first().map_or(u32::MAX, |n| n.ordered);
    let mut order_indices: Vec<usize> = (0..lanes.len()).collect();
    order_indices.sort_by(|&a, &b| {
        first_order(&lanes[a])
            .cmp(&first_order(&lanes[b]))
            .then_with(|| lanes[a].id.cmp(&lanes[b].id))
    });

    // Link builds to the child lanes they produced.
    fn link_targets(
        lanes: &mut [FlowLane],
        predicate: &dyn Fn(&FlowLane, &FlowNode) -> bool,
        target_indices: &[usize],
    ) {
        let mut builds: Vec<(usize, usize, u32)> = Vec::new();
        for (lane_idx, lane) in lanes.iter().enumerate() {
            for (node_idx, node) in lane.nodes.iter().enumerate() {
                if !node.cancelled && predicate(lane, node) {
                    builds.push((lane_idx, node_idx, node.ordered));
                }
            }
        }
        builds.sort_by_key(|&(_, _, ordered)| ordered);
        for &target_idx in target_indices {
            let target_first = lanes[target_idx]
                .nodes
                .first()
                .map_or(u32::MAX, |n| n.ordered);
            let target_id = lanes[target_idx].id;
            if let Some(&(lane_idx, node_idx, _)) = builds.iter().find(|&&(li, ni, ordered)| {
                lanes[li].nodes[ni].child.is_none() && ordered <= target_first
            }) {
                lanes[lane_idx].nodes[node_idx].child = Some(target_id);
            }
        }
    }

    let engineer_targets: Vec<usize> = order_indices
        .iter()
        .copied()
        .filter(|&i| lanes[i].kind == LaneKind::Engineer)
        .collect();
    link_targets(
        &mut lanes,
        &|_lane, node| node.category == FlowCategory::Engie,
        &engineer_targets,
    );

    for layer in [UnitKind::Land, UnitKind::Air, UnitKind::Naval] {
        let factory_targets: Vec<usize> = order_indices
            .iter()
            .copied()
            .filter(|&i| lanes[i].kind == LaneKind::Factory && lanes[i].layer == Some(layer))
            .collect();
        link_targets(
            &mut lanes,
            &|lane, node| {
                node.category == FlowCategory::Factory
                    && layer_of(node, catalogue) == Some(layer)
                    && matches!(lane.kind, LaneKind::Acu | LaneKind::Engineer)
            },
            &factory_targets,
        );
    }

    // Number engineers together and factories per layer.
    let mut eng_idx = 0usize;
    for &i in &order_indices {
        if lanes[i].kind == LaneKind::Engineer {
            eng_idx += 1;
            lanes[i].index = eng_idx;
        }
    }
    for layer in [
        Some(UnitKind::Land),
        Some(UnitKind::Air),
        Some(UnitKind::Naval),
        None,
    ] {
        let mut fac_idx = 0usize;
        for &i in &order_indices {
            if lanes[i].kind == LaneKind::Factory && lanes[i].layer == layer {
                fac_idx += 1;
                lanes[i].index = fac_idx;
            }
        }
    }

    lanes.sort_by(|left, right| {
        (right.kind == LaneKind::Acu)
            .cmp(&(left.kind == LaneKind::Acu))
            .then_with(|| {
                (left.kind == LaneKind::Upgrades).cmp(&(right.kind == LaneKind::Upgrades))
            })
            .then_with(|| first_order(left).cmp(&first_order(right)))
            .then_with(|| left.id.cmp(&right.id))
    });
    lanes
}

/// The tick span a flow needs: up to the last build's end, at least `minimum`.
pub fn flow_span(lanes: &[FlowLane], minimum: u32) -> u32 {
    let mut last = minimum;
    for lane in lanes {
        for node in &lane.nodes {
            last = last.max(node.end.unwrap_or(node.start));
        }
    }
    last
}

#[cfg(test)]
mod tests {
    use std::prelude::rust_2021::test;

    use faf_domain::protocol::unit_history::{UnitKind, UnitRole, UnitSummary};
    use faf_domain::state::{ReplayOrder, ReplayQueueChange};

    use super::*;
    use crate::views::replays::analysis::model::AnalysedPlayer;

    fn unit(id: &str) -> UnitSummary {
        UnitSummary {
            id: id.into(),
            path: format!("units/{id}/{id}_unit.bp"),
            icon_url: String::new(),
            name: None,
            description: None,
            faction: Some("UEF".into()),
            tech: Some(1),
            kind: UnitKind::Land,
            strategic_icon: None,
            sort_priority: Some(10),
            role: None,
            build_time: None,
            build_rate: None,
        }
    }

    fn order_bo(tick: u32, command: i32, blueprint: &str) -> ReplayOrder {
        ReplayOrder {
            source: 0,
            tick,
            command,
            blueprint: blueprint.into(),
            enhancement: String::new(),
            units: 1,
            id: tick,
            unit: 0,
        }
    }

    fn test_catalogue_bo() -> UnitCatalogue {
        unit_catalogue(&[
            UnitSummary {
                kind: UnitKind::Structure,
                role: Some(UnitRole::LandFactory),
                ..unit("UEB0101")
            },
            UnitSummary {
                kind: UnitKind::Structure,
                role: Some(UnitRole::AirFactory),
                ..unit("UEB0102")
            },
            UnitSummary {
                kind: UnitKind::Structure,
                role: Some(UnitRole::Hydrocarbon),
                ..unit("UEB1102")
            },
            UnitSummary {
                kind: UnitKind::Structure,
                role: Some(UnitRole::MassExtractor),
                ..unit("UEB1103")
            },
            UnitSummary {
                kind: UnitKind::Structure,
                role: Some(UnitRole::MassExtractor),
                tech: Some(2),
                ..unit("UEB1202")
            },
            UnitSummary {
                kind: UnitKind::Structure,
                role: Some(UnitRole::LandFactory),
                tech: Some(2),
                ..unit("UEB0201")
            },
            UnitSummary {
                description: Some("Engineer".into()),
                ..unit("UEL0105")
            },
            UnitSummary {
                name: Some("MA12 Striker".into()),
                description: Some("Medium Tank".into()),
                ..unit("UEL0201")
            },
            UnitSummary {
                name: Some("Pillar".into()),
                tech: Some(2),
                ..unit("UEL0202")
            },
            UnitSummary {
                name: Some("Fatboy".into()),
                tech: Some(4),
                ..unit("UEL0401")
            },
        ])
    }

    fn test_catalogue_flow() -> UnitCatalogue {
        unit_catalogue(&[
            UnitSummary {
                tech: None,
                build_rate: Some(10.0),
                ..unit("UEL0001")
            },
            UnitSummary {
                description: Some("Engineer".into()),
                strategic_icon: Some("icon_land1_engineer".into()),
                build_time: Some(260.0),
                build_rate: Some(5.0),
                ..unit("UEL0105")
            },
            UnitSummary {
                name: Some("MA12 Striker".into()),
                strategic_icon: Some("icon_land1_directfire".into()),
                build_time: Some(120.0),
                ..unit("UEL0201")
            },
            UnitSummary {
                kind: UnitKind::Structure,
                role: Some(UnitRole::LandFactory),
                build_time: Some(300.0),
                build_rate: Some(20.0),
                strategic_icon: Some("icon_factory1_land".into()),
                ..unit("UEB0101")
            },
            UnitSummary {
                kind: UnitKind::Structure,
                role: Some(UnitRole::MassExtractor),
                build_time: Some(60.0),
                strategic_icon: Some("icon_structure1_mass".into()),
                ..unit("UEB1103")
            },
            UnitSummary {
                kind: UnitKind::Structure,
                role: Some(UnitRole::MassExtractor),
                tech: Some(2),
                build_time: Some(900.0),
                strategic_icon: Some("icon_structure2_mass".into()),
                ..unit("UEB1202")
            },
            UnitSummary {
                kind: UnitKind::Structure,
                build_time: Some(40.0),
                strategic_icon: Some("icon_structure1_energy".into()),
                ..unit("UEB1101")
            },
            UnitSummary {
                kind: UnitKind::Air,
                description: Some("Attack Bomber".into()),
                ..unit("UEA0103")
            },
            UnitSummary {
                kind: UnitKind::Air,
                description: Some("Interceptor".into()),
                ..unit("UEA0102")
            },
        ])
    }

    #[test]
    fn build_entries_and_milestones_match_web_tests() {
        let catalogue = test_catalogue_bo();
        let entries = build_entries(
            &[
                order_bo(10, 8, "ueb0101"),
                order_bo(12, 2, ""),
                ReplayOrder {
                    units: 3,
                    ..order_bo(20, 7, "uel0105")
                },
                ReplayOrder {
                    enhancement: "AdvancedEngineering".into(),
                    ..order_bo(30, 28, "")
                },
                order_bo(31, 28, ""),
                ReplayOrder {
                    source: 1,
                    ..order_bo(40, 8, "ueb1103")
                },
            ],
            &[ReplayQueueChange {
                source: 0,
                tick: 25,
                blueprint: "uel0105".into(),
                delta: 2,
                order: 0,
            }],
            0,
        );
        let summary: Vec<_> = entries
            .iter()
            .map(|e| {
                (
                    e.tick,
                    e.unit.as_deref(),
                    e.enhancement.as_deref(),
                    e.quantity,
                    e.queue_change,
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (10, Some("UEB0101"), None, 1, false),
                (20, Some("UEL0105"), None, 3, false),
                (25, Some("UEL0105"), None, 2, true),
                (30, None, Some("AdvancedEngineering"), 1, false),
            ]
        );

        let timed_entries = build_entries(
            &[
                order_bo(50, 8, "ueb0101"),
                order_bo(60, 8, "ueb0101"),
                order_bo(900, 27, "ueb1202"),
                ReplayOrder {
                    enhancement: "T3EngineeringRemove".into(),
                    ..order_bo(1200, 28, "")
                },
                ReplayOrder {
                    enhancement: "AdvancedEngineering".into(),
                    ..order_bo(1300, 28, "")
                },
                order_bo(1500, 7, "uel0202"),
                order_bo(3000, 8, "uel0401"),
            ],
            &[],
            0,
        );
        let ticks = milestone_ticks(&timed_entries, &catalogue);
        assert_eq!(ticks[&MilestoneId::LandFactory], Some(50));
        assert_eq!(ticks[&MilestoneId::AirFactory], None);
        assert_eq!(ticks[&MilestoneId::MassUpgrade], Some(900));
        assert_eq!(ticks[&MilestoneId::AcuUpgrade], Some(1300));
        assert_eq!(ticks[&MilestoneId::T2Unit], Some(1500));
        assert_eq!(ticks[&MilestoneId::T2Factory], None);
        assert_eq!(ticks[&MilestoneId::Experimental], Some(3000));

        assert_eq!(
            enhancement_words("AdvancedEngineering"),
            "Advanced Engineering"
        );
        assert_eq!(enhancement_words("T3EngineeringRemove"), "T3 Engineering");
        assert_eq!(
            enhancement_words("FAF_SelfRepairSystem"),
            "Self Repair System"
        );

        let mk_player = |source: i32, team: i32| AnalysedPlayer {
            source,
            name: format!("P{source}"),
            faction: 1,
            color_index: 1,
            color: "#ffffff",
            team,
            country: String::new(),
            rating: None,
            commands: 0,
            last_tick: 0,
            per_minute: None,
        };
        assert_eq!(
            default_pair(&[mk_player(0, 2), mk_player(1, 2), mk_player(2, 3)]),
            Some((0, 2))
        );
        assert_eq!(
            default_pair(&[mk_player(0, 1), mk_player(1, 1)]),
            Some((0, 1))
        );
        assert_eq!(default_pair(&[mk_player(0, 1)]), None);
    }

    #[test]
    fn build_flow_lanes_timings_branches_and_reuse_match_web_tests() {
        let catalogue = test_catalogue_flow();
        let mut next_id = 100_u32;
        let mut mk = |source: i32, tick: u32, command: i32, bp: &str, unit_num: u32| {
            next_id += 1;
            ReplayOrder {
                source,
                tick,
                command,
                blueprint: bp.into(),
                enhancement: String::new(),
                units: 1,
                id: next_id,
                unit: unit_num,
            }
        };
        let cancel = |o: &ReplayOrder| ReplayQueueChange {
            source: o.source,
            tick: o.tick + 1,
            blueprint: o.blueprint.clone(),
            delta: -1,
            order: o.id,
        };

        let factory = mk(0, 100, 8, "ueb0101", 0);
        let mex = mk(0, 110, 8, "ueb1103", 0);
        let eng_a = mk(0, 500, 7, "uel0105", 1);
        let eng_b = mk(0, 510, 7, "uel0105", 1);
        let tank = mk(0, 520, 7, "uel0201", 1);
        let cancelled_tank = mk(0, 530, 7, "uel0201", 1);
        let power = mk(0, 1200, 8, "ueb1101", 2);
        let second = mk(0, 1300, 8, "ueb1103", 5);
        let upgrade = mk(0, 2000, 27, "ueb1202", 3);
        let mut enhancement = mk(0, 2100, 28, "", 0);
        enhancement.enhancement = "AdvancedEngineering".into();
        let other = mk(1, 100, 8, "ueb0101", 0);
        let cancel_change = cancel(&cancelled_tank);

        let lanes = build_flow(
            &[
                factory,
                mex,
                eng_a,
                eng_b,
                tank,
                cancelled_tank,
                power,
                second,
                upgrade,
                enhancement,
                other,
            ],
            &[cancel_change],
            0,
            1,
            &catalogue,
        );

        let lane_summary: Vec<_> = lanes
            .iter()
            .map(|l| (l.kind, l.id, l.unit, l.index))
            .collect();
        assert_eq!(
            lane_summary,
            vec![
                (LaneKind::Acu, 0, 0, 0),
                (LaneKind::Factory, 1, 1, 1),
                (LaneKind::Engineer, 2, 2, 1),
                (LaneKind::Engineer, 3, 5, 2),
                (LaneKind::Upgrades, UPGRADES_LANE, UPGRADES_LANE, 0),
            ]
        );
        assert_eq!(lanes[1].layer, Some(UnitKind::Land));

        assert_eq!(
            (lanes[0].nodes[0].start, lanes[0].nodes[0].end),
            (100, Some(400))
        );
        assert_eq!(
            (lanes[0].nodes[1].start, lanes[0].nodes[1].end),
            (400, Some(460))
        );
        let fac_times: Vec<_> = lanes[1].nodes.iter().map(|n| (n.start, n.end)).collect();
        assert_eq!(
            fac_times,
            vec![
                (500, Some(630)),
                (630, Some(760)),
                (760, Some(820)),
                (530, Some(530)),
            ]
        );
        assert!(lanes[1].nodes[3].cancelled);
        assert!(!lanes[1].nodes[2].cancelled);

        assert_eq!(lanes[0].nodes[0].child, Some(1));
        assert_eq!(lanes[1].nodes[0].child, Some(2));
        assert_eq!(lanes[1].nodes[1].child, Some(3));
        assert_eq!(lanes[1].nodes[2].child, None);

        let enh = lanes[0]
            .nodes
            .iter()
            .find(|n| n.enhancement.is_some())
            .unwrap();
        assert_eq!(enh.enhancement.as_deref(), Some("AdvancedEngineering"));
        assert_eq!(enh.end, None);
        assert_eq!(enh.category, FlowCategory::Acu);

        assert_eq!(
            lanes[4]
                .nodes
                .iter()
                .map(|n| n.unit.as_deref())
                .collect::<Vec<_>>(),
            vec![Some("UEB1202")]
        );
        assert!(flow_span(&lanes, 0) > 2000);

        // Reused unit numbers start new lanes.
        let reused = build_flow(
            &[
                mk(0, 40, 8, "ueb0101", 0),
                mk(0, 300, 8, "ueb1103", 2),
                mk(0, 755, 27, "ueb1202", 3),
                mk(0, 3119, 7, "uel0201", 3),
                mk(0, 3200, 7, "uel0201", 2),
                mk(0, 3300, 8, "ueb1101", 3),
            ],
            &[],
            0,
            1,
            &catalogue,
        );
        let reused_summary: Vec<_> = reused
            .iter()
            .map(|l| {
                (
                    l.kind,
                    l.unit,
                    l.nodes
                        .iter()
                        .filter_map(|n| n.unit.as_deref())
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(
            reused_summary,
            vec![
                (LaneKind::Acu, 0, vec!["UEB0101"]),
                (LaneKind::Engineer, 2, vec!["UEB1103"]),
                (LaneKind::Factory, 3, vec!["UEL0201"]),
                (LaneKind::Factory, 2, vec!["UEL0201"]),
                (LaneKind::Engineer, 3, vec!["UEB1101"]),
                (LaneKind::Upgrades, UPGRADES_LANE, vec!["UEB1202"]),
            ]
        );

        // Reused order id applies queue change to latest order.
        let mut first_order = mk(0, 500, 7, "uel0201", 1);
        first_order.id = 7;
        let mut again = mk(0, 900, 7, "uel0201", 1);
        again.id = 7;
        let cancel_again = cancel(&again);
        let reused_id = build_flow(
            &[mk(0, 40, 8, "ueb0101", 0), first_order, again],
            &[cancel_again],
            0,
            1,
            &catalogue,
        );
        assert_eq!(
            reused_id[1]
                .nodes
                .iter()
                .map(|n| n.cancelled)
                .collect::<Vec<_>>(),
            vec![false, true]
        );

        assert_eq!(category_of(catalogue.get("UEB0101")), FlowCategory::Factory);
        assert_eq!(category_of(catalogue.get("UEB1103")), FlowCategory::Mex);
        assert_eq!(category_of(catalogue.get("UEB1101")), FlowCategory::Power);
        assert_eq!(category_of(catalogue.get("UEL0105")), FlowCategory::Engie);
        assert_eq!(category_of(catalogue.get("UEA0103")), FlowCategory::Bomber);
        assert_eq!(
            category_of(catalogue.get("UEA0102")),
            FlowCategory::Interceptor
        );
        assert_eq!(category_of(catalogue.get("UEL0201")), FlowCategory::Unit);
        assert_eq!(category_of(None), FlowCategory::Unit);
    }
}
