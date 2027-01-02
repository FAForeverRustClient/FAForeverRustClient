//! Pure arithmetic, formatting, classification and row builders for the replay
//! analysis dialog.
//!
//! Ported from `ui/src/features/replays/analysis/`:
//! - `replayAnalysis.ts`
//! - `replayEvents.ts`
//! - `replayInsightRows.ts`
//! - `gameOptionLabels.ts`

use std::collections::{BTreeMap, HashMap};

use faf_domain::state::settings::ReplayChatTransfers;
use faf_domain::state::{
    ReplayActivity, ReplayAnalysis, ReplayArmy, ReplayChatMessage, ReplayCommandStats,
    ReplayGameOption, ReplayOrder, ReplayPoint, ReplayTeam,
};
use gpui_kit::{Hsla, Rgba};

use crate::i18n::{t, t_args};

/// The simulation's clock: ten ticks to the second.
pub const TICKS_PER_SECOND: u32 = 10;

/// The window the activity graph counts over, in ticks (60 seconds).
pub const ACTIVITY_WINDOW_TICKS: u32 = 600;

/// Duration cap on the time axis (24 hours at 10 ticks/s).
pub const MAX_ACTIVITY_TICKS: u32 = 10 * 60 * 60 * 24;
pub const MAX_ACTIVITY_SAMPLES: usize = 1_000;
pub const MAX_ACTIVITY_TOTAL_SAMPLES: usize = 32_000;
const MAX_ACTIVITY_SOURCES: usize = 256;
const MAX_ACTIVITY_COMMANDS: usize = 1_000_000;

/// The game's own player colours from `lua/GameColors.lua`, indexed 1-based by
/// `ReplayArmy::color` so each player keeps the colour they had on the map.
pub const PLAYER_COLORS: [&str; 19] = [
    "#e80a0a", // Cybran red
    "#901427", // dark red
    "#FF873E", // Nomads orange
    "#b76518", // brown
    "#a79602", // Seraphim gold
    "#fafa00", // yellow
    "#9fd802", // Order green
    "#40bf40", // mid green
    "#2e8b57", // green
    "#2F4F4F", // olive
    "#436eee", // blue
    "#2929e1", // UEF blue
    "#5F01A7", // dark purple
    "#9161ff", // purple
    "#66ffcc", // aqua
    "#ffffff", // white
    "#616d7e", // grey
    "#ff88ff", // pink
    "#ff32ff", // fuchsia
];

const PLAYER_COLORS_RGB: [[u8; 3]; 19] = [
    [0xe8, 0x0a, 0x0a],
    [0x90, 0x14, 0x27],
    [0xff, 0x87, 0x3e],
    [0xb7, 0x65, 0x18],
    [0xa7, 0x96, 0x02],
    [0xfa, 0xfa, 0x00],
    [0x9f, 0xd8, 0x02],
    [0x40, 0xbf, 0x40],
    [0x2e, 0x8b, 0x57],
    [0x2f, 0x4f, 0x4f],
    [0x43, 0x6e, 0xee],
    [0x29, 0x29, 0xe1],
    [0x5f, 0x01, 0xa7],
    [0x91, 0x61, 0xff],
    [0x66, 0xff, 0xcc],
    [0xff, 0xff, 0xff],
    [0x61, 0x6d, 0x7e],
    [0xff, 0x88, 0xff],
    [0xff, 0x32, 0xff],
];

pub fn player_color(index: i32) -> &'static str {
    usize::try_from(index)
        .ok()
        .and_then(|value| value.checked_sub(1))
        .and_then(|ix| PLAYER_COLORS.get(ix).copied())
        .unwrap_or(PLAYER_COLORS[15])
}

pub fn player_color_hsla(index: i32) -> Hsla {
    let [r, g, b] = usize::try_from(index)
        .ok()
        .and_then(|value| value.checked_sub(1))
        .and_then(|ix| PLAYER_COLORS_RGB.get(ix).copied())
        .unwrap_or(PLAYER_COLORS_RGB[15]);
    Rgba {
        r: f32::from(r) / 255.0,
        g: f32::from(g) / 255.0,
        b: f32::from(b) / 255.0,
        a: 1.0,
    }
    .into()
}

/// `EUnitCommandType` identifiers indexed by the engine command number.
pub const COMMAND_IDS: [&str; 41] = [
    "none",
    "stop",
    "move",
    "dive",
    "formMove",
    "buildSiloTactical",
    "buildSiloNuke",
    "buildFactory",
    "buildMobile",
    "buildAssist",
    "attack",
    "formAttack",
    "nuke",
    "tactical",
    "teleport",
    "guard",
    "patrol",
    "ferry",
    "formPatrol",
    "reclaim",
    "repair",
    "capture",
    "transportLoadUnits",
    "transportReverseLoadUnits",
    "transportUnloadUnits",
    "transportUnloadSpecificUnits",
    "detachFromTransport",
    "upgrade",
    "script",
    "assistCommander",
    "killSelf",
    "destroySelf",
    "sacrifice",
    "pause",
    "overCharge",
    "aggressiveMove",
    "formAggressiveMove",
    "assistMove",
    "specialAction",
    "dock",
    "retarget",
];

pub fn command_name(command: i32) -> String {
    let id = usize::try_from(command)
        .ok()
        .and_then(|ix| COMMAND_IDS.get(ix).copied());
    match id {
        Some(id) => t(&format!("replays.insights.command.{id}")),
        None => t_args(
            "replays.insights.command.unknown",
            &[("command", &command.to_string())],
        ),
    }
}

/// The picture on the game's own button for a command, as
/// `faf_app::infra::unit_icons` names it, where the game has one.
pub fn command_symbol(command: i32) -> Option<&'static str> {
    Some(match *COMMAND_IDS.get(usize::try_from(command).ok()?)? {
        "stop" => "order-stop",
        "move" | "formMove" | "assistMove" => "order-move",
        "dive" => "order-dive",
        "buildSiloTactical" => "order-silo_build_tactical",
        "buildSiloNuke" => "order-silo_build_nuke",
        "buildAssist" | "guard" | "assistCommander" => "order-guard",
        "attack" | "formAttack" | "retarget" => "order-attack",
        "nuke" => "order-launch_nuke",
        "tactical" => "order-launch_tactical",
        "teleport" => "order-teleport",
        "patrol" | "formPatrol" => "order-patrol",
        "ferry" => "order-ferry",
        "reclaim" => "order-reclaim",
        "repair" => "order-repair",
        // The game draws capturing with this one.
        "capture" => "order-convert",
        "transportLoadUnits" | "transportReverseLoadUnits" => "order-load",
        "transportUnloadUnits" | "transportUnloadSpecificUnits" | "detachFromTransport" => {
            "order-unload"
        }
        "script" => "order-enhancement",
        "sacrifice" => "order-sacrifice",
        "pause" => "order-pause",
        "overCharge" => "order-overcharge",
        "aggressiveMove" | "formAggressiveMove" => "order-attack_move",
        "specialAction" => "order-activate_weapon",
        "dock" => "order-dock",
        _ => return None,
    })
}

/// `12:34`, and `1:02:03` once a game passes the hour.
pub fn format_game_time(ticks: u32) -> String {
    let seconds = ticks / TICKS_PER_SECOND;
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let rest = seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{rest:02}")
    } else {
        format!("{minutes:02}:{rest:02}")
    }
}

/// One player joined with command-stream activity.
#[derive(Debug, Clone, PartialEq)]
pub struct AnalysedPlayer {
    pub source: i32,
    pub name: String,
    pub faction: i32,
    pub color_index: i32,
    pub color: &'static str,
    pub team: i32,
    /// Counted from 1; 0 when the file names none.
    pub start_spot: i32,
    pub country: String,
    pub rating: Option<i32>,
    pub commands: usize,
    pub last_tick: u32,
    pub per_minute: Option<f64>,
}

/// Join the armies to what the command stream says they did.
///
/// The denominator is each player's own last order rather than the whole game.
pub fn analysed_players(analysis: &ReplayAnalysis) -> Vec<AnalysedPlayer> {
    let activity: HashMap<i32, &ReplayActivity> = analysis
        .activity
        .iter()
        .map(|entry| (entry.source, entry))
        .collect();
    let mut players: Vec<AnalysedPlayer> = analysis
        .armies
        .iter()
        .map(|army| {
            let own = activity.get(&army.source);
            let commands = own.map_or(0, |entry| entry.command_ticks.len());
            let last_tick = own.map_or(analysis.ticks, |entry| entry.last_tick);
            let minutes = f64::from(last_tick) / f64::from(TICKS_PER_SECOND) / 60.0;
            AnalysedPlayer {
                source: army.source,
                name: army.name.clone(),
                faction: army.faction,
                color_index: army.color,
                color: player_color(army.color),
                team: army.team,
                start_spot: army.start_spot,
                country: army.country.clone(),
                rating: army.rating,
                commands,
                last_tick,
                per_minute: (minutes > 0.0).then_some(commands as f64 / minutes),
            }
        })
        .collect();
    players.sort_by(|left, right| {
        left.team
            .cmp(&right.team)
            .then_with(|| right.commands.cmp(&left.commands))
    });
    players
}

/// Deduplicated players for the activity chart: keeps distinct non-negative
/// sources once while preserving every separate AI army (`source < 0`).
pub fn chart_players(analysis: &ReplayAnalysis) -> Vec<AnalysedPlayer> {
    let mut seen = std::collections::HashSet::new();
    analysed_players(analysis)
        .into_iter()
        .filter(|player| player.source < 0 || seen.insert(player.source))
        .collect()
}

/// The heading of a team, by the game's number: 1 is no team, 2 is Team 1.
pub fn team_title(team: i32) -> String {
    if team > 1 {
        t_args("replays.events.team", &[("team", &(team - 1).to_string())])
    } else {
        t("replays.roster.freeForAll")
    }
}

/// Order players by team, and within one by start position.
pub fn sort_by_position(players: &mut [AnalysedPlayer]) {
    players.sort_by_key(|player| (player.team, player.start_spot));
}

/// The two teams of a game that has exactly two.
pub fn two_teams(teams: impl IntoIterator<Item = i32>) -> Option<[i32; 2]> {
    let teams: std::collections::BTreeSet<i32> = teams.into_iter().collect();
    let mut teams = teams.into_iter();
    match (teams.next(), teams.next(), teams.next()) {
        (Some(one), Some(other), None) if one > 1 => Some([one, other]),
        _ => None,
    }
}

/// Positions of `players` in rows of two. With two teams, each has its own
/// side and the players of mirrored start positions share a row: the game
/// numbers them in pairs, 1 and 2, 3 and 4. Without, they follow each other
/// by team and position.
pub fn mirror_rows(players: &[AnalysedPlayer]) -> Vec<[Option<usize>; 2]> {
    let mut order: Vec<usize> = (0..players.len()).collect();
    order.sort_by_key(|&ix| (players[ix].team, players[ix].start_spot));
    let Some([one, _]) = two_teams(players.iter().map(|player| player.team)) else {
        return order
            .chunks(2)
            .map(|row| [row.first().copied(), row.get(1).copied()])
            .collect();
    };
    let (left, right): (Vec<usize>, Vec<usize>) =
        order.into_iter().partition(|&ix| players[ix].team == one);
    let pair = |ix: usize| (players[ix].start_spot - 1).div_euclid(2);
    let distinct = |side: &[usize]| {
        side.iter().all(|&ix| players[ix].start_spot > 0)
            && side.windows(2).all(|two| pair(two[0]) != pair(two[1]))
    };
    if distinct(&left) && distinct(&right) {
        let mut rows: BTreeMap<i32, [Option<usize>; 2]> = BTreeMap::new();
        for (side, members) in [left, right].into_iter().enumerate() {
            for ix in members {
                rows.entry(pair(ix)).or_default()[side] = Some(ix);
            }
        }
        return rows.into_values().collect();
    }
    // Teams that do not sit on mirrored positions: side by side in order.
    (0..left.len().max(right.len()))
        .map(|row| [left.get(row).copied(), right.get(row).copied()])
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivitySeries {
    /// Sample `i` counts the forward minute beginning at `i * step`.
    pub step: u32,
    pub values: Vec<u32>,
}

/// Count each order into the range of sampled windows that contain it, then
/// take a prefix sum. Linear in orders plus samples.
pub fn rolling_actions(
    command_ticks: &[u32],
    claimed_ticks: u32,
    window: u32,
    sample_limit: usize,
) -> ActivitySeries {
    let ticks = claimed_ticks.min(MAX_ACTIVITY_TICKS);
    let limit = sample_limit.clamp(1, MAX_ACTIVITY_SAMPLES);
    let step = ticks.div_ceil(limit as u32).max(1);
    if command_ticks.is_empty() || ticks == 0 || window == 0 {
        return ActivitySeries {
            step,
            values: Vec::new(),
        };
    }
    let count = ticks.div_ceil(step) as usize;
    let mut changes = vec![0_i64; count + 1];
    let step_i64 = i64::from(step);
    let window_i64 = i64::from(window);
    for &tick in command_ticks.iter().take(MAX_ACTIVITY_COMMANDS) {
        if tick > ticks {
            continue;
        }
        // i*step <= tick < i*step + window (right edge exclusive).
        let first = ((i64::from(tick) - window_i64).div_euclid(step_i64) + 1).max(0) as usize;
        let last = ((tick / step) as usize).min(count - 1);
        if first > last {
            continue;
        }
        changes[first] += 1;
        changes[last + 1] -= 1;
    }
    let mut values = Vec::with_capacity(count);
    let mut running: i64 = 0;
    for change in changes.into_iter().take(count) {
        running += change;
        values.push(running.max(0) as u32);
    }
    ActivitySeries { step, values }
}

/// Bounded activity series across all valid replay sources.
pub fn activity_series(activity: &[ReplayActivity], ticks: u32) -> BTreeMap<i32, ActivitySeries> {
    let mut sources: BTreeMap<i32, &ReplayActivity> = BTreeMap::new();
    let mut commands = 0usize;
    for entry in activity.iter().take(MAX_ACTIVITY_SOURCES) {
        if entry.source < 0
            || entry.source >= MAX_ACTIVITY_SOURCES as i32
            || sources.contains_key(&entry.source)
            || commands.saturating_add(entry.command_ticks.len()) > MAX_ACTIVITY_COMMANDS
        {
            continue;
        }
        sources.insert(entry.source, entry);
        commands += entry.command_ticks.len();
    }
    let sample_limit = MAX_ACTIVITY_SAMPLES.min(MAX_ACTIVITY_TOTAL_SAMPLES / sources.len().max(1));
    sources
        .into_iter()
        .map(|(source, entry)| {
            (
                source,
                rolling_actions(
                    &entry.command_ticks,
                    ticks,
                    ACTIVITY_WINDOW_TICKS,
                    sample_limit,
                ),
            )
        })
        .collect()
}

/// Tallest value across a set of series, for a shared y axis.
pub fn peak_of<'a>(series: impl IntoIterator<Item = &'a ActivitySeries>) -> u32 {
    let mut peak = 0;
    for entry in series {
        for &value in &entry.values {
            if value > peak {
                peak = value;
            }
        }
    }
    peak
}

/// Deduplicate consecutive identical `(source, tick, command)` orders and sort
/// by tick so window queries run via binary search. Gives their positions in
/// `orders`, which can be a long list.
pub fn index_orders(orders: &[ReplayOrder]) -> Vec<u32> {
    let mut previous: HashMap<i32, (u32, i32)> = HashMap::new();
    let mut indexed = Vec::new();
    for (position, order) in orders.iter().enumerate() {
        let last = previous.insert(order.source, (order.tick, order.command));
        if last != Some((order.tick, order.command)) {
            indexed.push(position as u32);
        }
    }
    indexed.sort_by_key(|&position| orders[position as usize].tick);
    indexed
}

/// Orders in `[from, from + window)` by the index [`index_orders`] made of
/// them, grouped by source.
pub fn orders_in_window_indexed<'a>(
    orders: &'a [ReplayOrder],
    indexed: &[u32],
    from: u32,
    window: u32,
) -> BTreeMap<i32, Vec<&'a ReplayOrder>> {
    let tick = |position: &u32| orders[*position as usize].tick;
    let start = indexed.partition_point(|position| tick(position) < from);
    let until = from.saturating_add(window);
    let end = indexed.partition_point(|position| tick(position) < until);
    let mut grouped: BTreeMap<i32, Vec<&ReplayOrder>> = BTreeMap::new();
    for &position in &indexed[start..end] {
        let order = &orders[position as usize];
        grouped.entry(order.source).or_default().push(order);
    }
    grouped
}

/// Convenience helper for callers/tests without a cached index.
#[cfg(test)]
pub fn orders_in_window(
    orders: &[ReplayOrder],
    from: u32,
    window: u32,
) -> BTreeMap<i32, Vec<ReplayOrder>> {
    let indexed = index_orders(orders);
    orders_in_window_indexed(orders, &indexed, from, window)
        .into_iter()
        .map(|(source, list)| (source, list.into_iter().cloned().collect()))
        .collect()
}

/// What the heatmap draws: a count per cell, and the busiest cell in it.
#[derive(Debug, Clone, PartialEq)]
pub struct HeatmapBins {
    pub cells: Vec<f32>,
    pub size: usize,
    pub peak: f32,
}

/// Bin the points of a replay into a square grid over the map.
pub fn heatmap_bins(
    points: &[ReplayPoint],
    map_width: i32,
    map_height: i32,
    size: usize,
    mut include: impl FnMut(&ReplayPoint) -> bool,
) -> HeatmapBins {
    let mut cells = vec![0.0_f32; size * size];
    if size == 0 {
        return HeatmapBins {
            cells,
            size,
            peak: 0.0,
        };
    }
    let width = f64::from(map_width.max(1));
    let height = f64::from(map_height.max(1));
    let span = (size - 1) as f64;
    let mut peak = 0.0_f32;
    for point in points {
        if !include(point) {
            continue;
        }
        let x = ((f64::from(point.x) / width) * span)
            .round()
            .clamp(0.0, span) as usize;
        let y = ((f64::from(point.y) / height) * span)
            .round()
            .clamp(0.0, span) as usize;
        let index = y * size + x;
        cells[index] += 1.0;
        if cells[index] > peak {
            peak = cells[index];
        }
    }
    HeatmapBins { cells, size, peak }
}

/// Separable box blur run three times to approximate a Gaussian blur without
/// mutating `bins`.
pub fn blur_bins(bins: &HeatmapBins, radius: usize) -> HeatmapBins {
    if radius == 0 || bins.size <= 1 {
        return bins.clone();
    }
    let size = bins.size;
    let radius = radius.min(size - 1);
    let mut source = bins.cells.clone();
    let mut target = vec![0.0_f32; size * size];
    for _pass in 0..3 {
        for axis in 0..2 {
            for row in 0..size {
                let at = |column: usize| -> usize {
                    if axis == 0 {
                        row * size + column
                    } else {
                        column * size + row
                    }
                };
                let mut total = 0.0_f64;
                for i in 0..=radius.min(size - 1) {
                    total += f64::from(source[at(i)]);
                }
                for column in 0..size {
                    let lo = column.saturating_sub(radius);
                    let hi = (column + radius).min(size - 1);
                    let count = (hi - lo + 1) as f64;
                    target[at(column)] = (total / count).max(0.0) as f32;
                    if let Some(remove) = column.checked_sub(radius) {
                        total -= f64::from(source[at(remove)]);
                    }
                    let add = column + radius + 1;
                    if add < size {
                        total += f64::from(source[at(add)]);
                    }
                }
            }
            std::mem::swap(&mut source, &mut target);
        }
    }
    let peak = source.iter().copied().fold(0.0_f32, f32::max);
    HeatmapBins {
        cells: source,
        size,
        peak,
    }
}

/// `1.2M`, `340k`, `900`: compact bar labels.
pub fn compact_number(value: f64) -> String {
    let magnitude = value.abs();
    if magnitude >= 1_000_000.0 {
        format!("{:.1}M", value / 1_000_000.0)
    } else if magnitude >= 1_000.0 {
        format!("{}k", (value / 1_000.0).round() as i64)
    } else {
        format!("{}", value.round() as i64)
    }
}

/// Axis and bar value formatting: one decimal place for small ratios, compact
/// numbers otherwise.
pub fn axis_label(value: f64, peak: f64) -> String {
    if peak < 10.0 {
        format!("{value:.1}")
    } else {
        compact_number(value)
    }
}

// ---- `replayInsightRows.ts`

pub fn is_observer_team(team: i32) -> bool {
    team < 0
}

/// Who a chat line was for. Each has its own column in the Chat tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChatLane {
    All,
    /// One team among themselves, by the game's team number.
    Team(i32),
    /// Allied lines of players whose team is not known.
    Allies,
    Whisper,
}

impl ChatLane {
    pub fn of(message: &ReplayChatMessage, teams: &HashMap<String, i32>) -> Self {
        match message.to.as_str() {
            "all" | "" => Self::All,
            "allies" => match teams.get(&message.sender) {
                Some(&team) if team > 1 => Self::Team(team),
                _ => Self::Allies,
            },
            _ => Self::Whisper,
        }
    }

    pub fn title(self) -> String {
        match self {
            Self::Team(team) => t_args(
                "replays.insights.teamChat",
                &[("team", &(team - 1).to_string())],
            ),
            Self::All => t("replays.insights.channelAll"),
            Self::Allies => t("replays.insights.channelAllies"),
            Self::Whisper => t("replays.insights.channelWhisper"),
        }
    }
}

/// Lines sorted into their lanes: the talk to everyone, then each team's.
pub fn chat_lanes(
    messages: &[ReplayChatMessage],
    rows: &[usize],
    teams: &HashMap<String, i32>,
) -> Vec<(ChatLane, Vec<usize>)> {
    let mut lanes: BTreeMap<ChatLane, Vec<usize>> = BTreeMap::new();
    for &ix in rows {
        lanes
            .entry(ChatLane::of(&messages[ix], teams))
            .or_default()
            .push(ix);
    }
    lanes.into_iter().collect()
}

/// The moment a list of lines is scrolled to: `share` of the way through line
/// `ix`, on the way to the next line's time.
pub fn time_at(times: &[u32], ix: usize, share: f32) -> f32 {
    let Some(&from) = times.get(ix) else {
        return times.last().map_or(0., |&time| time as f32);
    };
    let to = times.get(ix + 1).copied().unwrap_or(from);
    from as f32 + share.clamp(0., 1.) * to.saturating_sub(from) as f32
}

/// The other way round: the line a list shows at a moment, and how far
/// through it.
pub fn line_at(times: &[u32], moment: f32) -> (usize, f32) {
    let after = times.partition_point(|&time| time as f32 <= moment);
    let Some(ix) = after.checked_sub(1) else {
        return (0, 0.);
    };
    let from = times[ix] as f32;
    let share = times
        .get(ix + 1)
        .map_or(0., |&to| (moment - from) / (to as f32 - from).max(1.));
    (ix, share.clamp(0., 1.))
}

/// `1:23:45`, the way replay chat stamps a line.
pub fn format_chat_time(seconds: u32) -> String {
    let h = seconds / 3600;
    let m = (seconds % 3600) / 60;
    let s = seconds % 60;
    format!("{h}:{m:02}:{s:02}")
}

/// Whether a chat line is a resource/unit transfer or a request for one.
///
/// Mirrors `TRANSFER_PATTERNS` in `replayInsightRows.ts`:
/// - `/^sent\s+[\d.,]+\s*[km]?\s+(?:energy|mass)\s+to\s/i`
/// - `/^sent\s+[\d.,]+\s+units?\s+to\s/i`
/// - `/^can you give me some (?:energy|mass)\b/i`
pub fn is_transfer_message(message: &str) -> bool {
    let trimmed = message.trim();
    let lower = trimmed.to_ascii_lowercase();

    if let Some(rest) = lower.strip_prefix("can you give me some ") {
        for word in ["energy", "mass"] {
            if let Some(after) = rest.strip_prefix(word) {
                let boundary = after
                    .chars()
                    .next()
                    .is_none_or(|ch| !(ch.is_ascii_alphanumeric() || ch == '_'));
                if boundary {
                    return true;
                }
            }
        }
        return false;
    }

    let Some(after_sent) = lower.strip_prefix("sent") else {
        return false;
    };
    if !after_sent.chars().next().is_some_and(char::is_whitespace) {
        return false;
    }
    let rest = after_sent.trim_start();
    let num_end = rest
        .find(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == ','))
        .unwrap_or(rest.len());
    if num_end == 0 {
        return false;
    }
    let after_num = &rest[num_end..];

    // Pattern 2: `^sent\s+[\d.,]+\s+units?\s+to\s`
    if after_num.chars().next().is_some_and(char::is_whitespace) {
        let word_start = after_num.trim_start();
        for unit_word in ["units", "unit"] {
            if let Some(after_unit) = word_start.strip_prefix(unit_word) {
                if starts_with_ws_to_ws(after_unit) {
                    return true;
                }
            }
        }
    }

    // Pattern 1: `^sent\s+[\d.,]+\s*[km]?\s+(?:energy|mass)\s+to\s`
    let after_opt_ws = after_num.trim_start();
    let after_suffix = match after_opt_ws
        .strip_prefix('k')
        .or_else(|| after_opt_ws.strip_prefix('m'))
    {
        Some(rest_km) if rest_km.chars().next().is_some_and(char::is_whitespace) => rest_km,
        _ => after_num,
    };
    if !after_suffix.chars().next().is_some_and(char::is_whitespace) {
        return false;
    }
    let resource_start = after_suffix.trim_start();
    for resource in ["energy", "mass"] {
        if let Some(after_res) = resource_start.strip_prefix(resource) {
            if starts_with_ws_to_ws(after_res) {
                return true;
            }
        }
    }
    false
}

fn starts_with_ws_to_ws(s: &str) -> bool {
    if !s.chars().next().is_some_and(char::is_whitespace) {
        return false;
    }
    let rest = s.trim_start();
    let Some(after_to) = rest.strip_prefix("to") else {
        return false;
    };
    after_to.chars().next().is_some_and(char::is_whitespace)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatSender {
    pub name: String,
    pub lines: usize,
}

/// Every sender in `messages`, alphabetically (case-insensitive), with counts
/// from `counted`.
pub fn chat_senders<'a>(
    messages: &[ReplayChatMessage],
    counted: impl IntoIterator<Item = &'a ReplayChatMessage>,
) -> Vec<ChatSender> {
    let mut lines: HashMap<&str, usize> = HashMap::new();
    for message in messages {
        lines.entry(message.sender.as_str()).or_insert(0);
    }
    for message in counted {
        *lines.entry(message.sender.as_str()).or_insert(0) += 1;
    }
    let mut senders: Vec<ChatSender> = lines
        .into_iter()
        .map(|(name, count)| ChatSender {
            name: name.to_owned(),
            lines: count,
        })
        .collect();
    senders.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.name.cmp(&right.name))
    });
    senders
}

/// What the Chat tab filters on, worked out once per replay. A replay may
/// carry up to 20,000 chat lines, and lowercasing each of them on every
/// keystroke or redraw is the cost this saves.
pub struct ChatIndex {
    /// Lowercased sender and message, by line.
    lowered: Vec<(String, String)>,
    transfer: Vec<bool>,
    pub has_transfers: bool,
}

impl ChatIndex {
    pub fn new(messages: &[ReplayChatMessage]) -> Self {
        let lowered = messages
            .iter()
            .map(|m| (m.sender.to_lowercase(), m.message.to_lowercase()))
            .collect();
        let transfer: Vec<bool> = messages
            .iter()
            .map(|m| is_transfer_message(&m.message))
            .collect();
        Self {
            has_transfers: transfer.iter().any(|&t| t),
            lowered,
            transfer,
        }
    }

    /// Positions of the lines that pass the transfers choice and contain `needle` (already lowercased and
    /// trimmed) in their sender or text. The sender filter is not applied:
    /// the sender list counts lines before it.
    pub fn matching(&self, transfers: ReplayChatTransfers, needle: &str) -> Vec<usize> {
        (0..self.lowered.len())
            .filter(|&ix| {
                if transfers != ReplayChatTransfers::Show
                    && matches!(transfers, ReplayChatTransfers::Hide) == self.transfer[ix]
                {
                    return false;
                }
                let (sender, message) = &self.lowered[ix];
                needle.is_empty() || message.contains(needle) || sender.contains(needle)
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActivityRow {
    pub player: String,
    pub commands: u32,
    pub per_minute: Option<f64>,
    pub faction: Option<i32>,
    pub rating: Option<i32>,
    pub team: Option<i32>,
}

/// Join cheap `ReplayDetails::command_stats` to the team lineup.
pub fn activity_rows(
    stats: &[ReplayCommandStats],
    teams: &[ReplayTeam],
    sim_seconds: u32,
) -> Vec<ActivityRow> {
    let mut by_login: HashMap<String, (Option<i32>, Option<i32>, i32)> = HashMap::new();
    for team in teams {
        for player in &team.players {
            by_login.insert(
                player.name.to_lowercase(),
                (player.faction, player.rating, team.team),
            );
        }
    }
    let minutes = f64::from(sim_seconds) / 60.0;
    let mut rows: Vec<ActivityRow> = stats
        .iter()
        .map(|entry| {
            let found = by_login.get(&entry.player.to_lowercase()).copied();
            ActivityRow {
                player: entry.player.clone(),
                commands: entry.commands,
                per_minute: (minutes > 0.0).then(|| f64::from(entry.commands) / minutes),
                faction: found.and_then(|(faction, _, _)| faction),
                rating: found.and_then(|(_, rating, _)| rating),
                team: found.map(|(_, _, team)| team),
            }
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.commands));
    rows
}

// ---- `gameOptionLabels.ts`

/// Localised name of a recorded game option, or its raw identifier.
pub fn game_option_label(key: &str) -> String {
    let label_key = match key {
        "AIReplacement" => Some("replays.option.AIReplacement"),
        "AllowObservers" => Some("replays.option.AllowObservers"),
        "AutoTeams" => Some("replays.option.AutoTeams"),
        "BuildMult" => Some("replays.option.BuildMult"),
        "CheatMult" => Some("replays.option.CheatMult"),
        "CheatsEnabled" => Some("replays.option.CheatsEnabled"),
        "CivilianAlliance" => Some("replays.option.CivilianAlliance"),
        "CommonArmy" => Some("replays.option.CommonArmy"),
        "DisconnectShare" => Some("replays.option.DisconnectShare"),
        "DisconnectShareCommanders" => Some("replays.option.DisconnectShareCommanders"),
        "DisconnectionDelay02" => Some("replays.option.DisconnectionDelay02"),
        "FogOfWar" => Some("replays.option.FogOfWar"),
        "GameSpeed" => Some("replays.option.GameSpeed"),
        "LandExpansionsAllowed" => Some("replays.option.LandExpansionsAllowed"),
        "ManualUnitShare" => Some("replays.option.ManualUnitShare"),
        "NavalExpansionsAllowed" => Some("replays.option.NavalExpansionsAllowed"),
        "NoRushOption" => Some("replays.option.NoRushOption"),
        "OmniCheat" => Some("replays.option.OmniCheat"),
        "PrebuiltUnits" => Some("replays.option.PrebuiltUnits"),
        "RandomMap" => Some("replays.option.RandomMap"),
        "RestrictedCategories" => Some("replays.option.RestrictedCategories"),
        "RevealCivilians" => Some("replays.option.RevealCivilians"),
        "Score" => Some("replays.option.Score"),
        "Share" => Some("replays.option.Share"),
        "ShareUnitCap" => Some("replays.option.ShareUnitCap"),
        "TMLRandom" => Some("replays.option.TMLRandom"),
        "TeamLock" => Some("replays.option.TeamLock"),
        "TeamShareOverflow" => Some("replays.option.TeamShareOverflow"),
        "TeamSpawn" => Some("replays.option.TeamSpawn"),
        "Timeouts" => Some("replays.option.Timeouts"),
        "UnitCap" => Some("replays.option.UnitCap"),
        "Unranked" => Some("replays.option.Unranked"),
        "Victory" => Some("replays.option.Victory"),
        "FAF Version" => Some("replays.detail.fafVersion"),
        _ => None,
    };
    match label_key {
        Some(catalog_key) => t(catalog_key),
        None => spaced_words(key),
    }
}

/// `RandomMap`, `dynamic_spawn`: an identifier as separate words.
pub fn spaced_words(id: &str) -> String {
    let chars: Vec<char> = id.chars().collect();
    let mut out = String::with_capacity(id.len() + 6);
    for (i, &ch) in chars.iter().enumerate() {
        if ch == '_' {
            out.push(' ');
            continue;
        }
        if i > 0 && ch.is_ascii_uppercase() {
            let prev = chars[i - 1];
            let before_word = chars.get(i + 1).is_some_and(char::is_ascii_lowercase);
            if prev.is_ascii_lowercase()
                || prev.is_ascii_digit()
                || (prev.is_ascii_uppercase() && before_word)
            {
                out.push(' ');
            }
        }
        out.push(ch);
    }
    match out.chars().next() {
        Some(first) if first.is_ascii_lowercase() => {
            format!("{}{}", first.to_ascii_uppercase(), &out[1..])
        }
        _ => out,
    }
}

/// A recorded option's value in words: known names translated, lists and
/// tables without their brackets.
pub fn game_option_value(key: &str, value: &str) -> String {
    use serde_json::Value;
    let known = match value.to_ascii_lowercase().as_str() {
        "true" | "yes" => Some("replays.optionValue.yes"),
        "false" | "no" => Some("replays.optionValue.no"),
        "on" | "enabled" => Some("replays.optionValue.on"),
        "off" | "disabled" => Some("replays.optionValue.off"),
        "none" => Some("replays.optionValue.none"),
        "all" => Some("replays.optionValue.all"),
        "allies" => Some("replays.optionValue.allies"),
        "enemy" => Some("replays.optionValue.enemy"),
        "normal" => Some("replays.optionValue.normal"),
        "adjustable" => Some("replays.optionValue.adjustable"),
        "explored" => Some("replays.optionValue.explored"),
        "locked" => Some("replays.optionValue.locked"),
        "unlocked" => Some("replays.optionValue.unlocked"),
        "manual" => Some("replays.optionValue.manual"),
        "tvsb" => Some("replays.optionValue.topBottom"),
        "lvsr" => Some("replays.optionValue.leftRight"),
        "pvsi" => Some("replays.optionValue.oddEven"),
        "fixed" => Some("replays.optionValue.fixed"),
        "random" => Some("replays.optionValue.random"),
        "balanced" => Some("replays.optionValue.balanced"),
        "balanced_reveal" => Some("replays.optionValue.balancedReveal"),
        "balanced_reveal_mirrored" => Some("replays.optionValue.balancedRevealMirrored"),
        "fullshare" => Some("replays.optionValue.fullShare"),
        "shareuntildeath" => Some("replays.optionValue.shareUntilDeath"),
        "sameasshare" => Some("replays.optionValue.sameAsShare"),
        "explode" => Some("replays.optionValue.explode"),
        "unionwhendisconnected" => Some("replays.optionValue.unionWhenDisconnected"),
        "demoralization" => Some("replays.filters.victory.assassination"),
        "domination" => Some("replays.filters.victory.supremacy"),
        "eradication" => Some("replays.filters.victory.annihilation"),
        "sandbox" => Some("replays.filters.victory.sandbox"),
        _ => None,
    };
    if let Some(known) = known {
        return t(known);
    }
    if key == "Timeouts" && value == "-1" {
        return t("replays.optionValue.unlimited");
    }
    let scalar = |value: &Value| match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    match serde_json::from_str::<Value>(value) {
        Ok(Value::Object(fields)) => {
            let mut fields: Vec<(&String, &Value)> = fields.iter().collect();
            fields.sort_by_key(|(key, _)| (key.parse::<i64>().unwrap_or(i64::MAX), *key));
            // A table of switches reads best as the ones that are on.
            if fields.iter().all(|(_, value)| value.is_boolean()) {
                let on: Vec<&str> = fields
                    .iter()
                    .filter(|(_, value)| value.as_bool() == Some(true))
                    .map(|(key, _)| key.as_str())
                    .collect();
                return if on.is_empty() {
                    t("replays.optionValue.none")
                } else {
                    on.join(", ")
                };
            }
            fields
                .iter()
                .map(|(key, value)| format!("{key}: {}", scalar(value)))
                .collect::<Vec<_>>()
                .join(", ")
        }
        Ok(Value::Array(items)) if items.is_empty() => t("replays.optionValue.none"),
        Ok(Value::Array(items)) => items.iter().map(scalar).collect::<Vec<_>>().join(", "),
        Ok(Value::Number(number)) if number.is_f64() => {
            let rounded = (number.as_f64().unwrap_or_default() * 100.).round() / 100.;
            rounded.to_string()
        }
        _ => value.to_owned(),
    }
}

/// What the lobby recorded about one player beside the options.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LobbyPlayer {
    pub name: String,
    pub rating: Option<i64>,
    pub clan: String,
    pub division: String,
}

/// Options that are tables of players or places, not settings of the game.
pub fn is_table_option(key: &str) -> bool {
    matches!(
        key,
        "Ratings" | "ClanTags" | "Divisions" | "RandomPositionGroups"
    )
}

/// The players of the `Ratings`, `ClanTags` and `Divisions` options in one
/// list, the highest rating first.
pub fn lobby_players(options: &[ReplayGameOption]) -> Vec<LobbyPlayer> {
    let mut players: BTreeMap<String, LobbyPlayer> = BTreeMap::new();
    for option in options {
        if !matches!(option.key.as_str(), "Ratings" | "ClanTags" | "Divisions") {
            continue;
        }
        let Ok(fields) =
            serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&option.value)
        else {
            continue;
        };
        for (name, value) in fields {
            let player = players.entry(name.clone()).or_insert_with(|| LobbyPlayer {
                name,
                ..Default::default()
            });
            let text = value.as_str().unwrap_or_default().trim().to_owned();
            match option.key.as_str() {
                "Ratings" => player.rating = value.as_f64().map(|rating| rating.round() as i64),
                "ClanTags" => player.clan = text,
                _ => player.division = text,
            }
        }
    }
    let mut players: Vec<LobbyPlayer> = players.into_values().collect();
    players.sort_by_key(|player| std::cmp::Reverse(player.rating));
    players
}

/// `RandomPositionGroups`: each team and the start positions it drew from.
pub fn position_groups(options: &[ReplayGameOption]) -> Vec<(i32, Vec<i64>)> {
    let Some(groups) = options
        .iter()
        .find(|option| option.key == "RandomPositionGroups")
        .and_then(|option| {
            serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&option.value).ok()
        })
    else {
        return Vec::new();
    };
    let mut groups: Vec<(i32, Vec<i64>)> = groups
        .iter()
        .filter_map(|(team, spots)| {
            let number = |spot: &serde_json::Value| spot.as_f64().map(|spot| spot as i64);
            let mut spots: Vec<i64> = match spots {
                serde_json::Value::Object(spots) => spots.values().filter_map(number).collect(),
                serde_json::Value::Array(spots) => spots.iter().filter_map(number).collect(),
                _ => return None,
            };
            spots.sort_unstable();
            Some((team.parse().ok()?, spots))
        })
        .collect();
    groups.sort();
    groups
}

// ---- `replayEvents.ts`

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReplayEventKind {
    Upgrade,
    Factory,
    Experimental,
    LastCommand,
    Other,
}

pub const EVENT_KINDS: [ReplayEventKind; 5] = [
    ReplayEventKind::Upgrade,
    ReplayEventKind::Factory,
    ReplayEventKind::Experimental,
    ReplayEventKind::LastCommand,
    ReplayEventKind::Other,
];

impl ReplayEventKind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Upgrade => "upgrade",
            Self::Factory => "factory",
            Self::Experimental => "experimental",
            Self::LastCommand => "lastCommand",
            Self::Other => "other",
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Upgrade => "replays.events.upgrade",
            Self::Factory => "replays.events.factory",
            Self::Experimental => "replays.events.experimental",
            Self::LastCommand => "replays.events.lastCommand",
            Self::Other => "replays.events.other",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassifiedNotice {
    pub kind: ReplayEventKind,
    pub unit: Option<String>,
    pub enhancement: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayTimelineEvent {
    pub tick: u32,
    pub source: i32,
    pub text: String,
    pub kind: ReplayEventKind,
    pub unit: Option<String>,
    pub enhancement: Option<String>,
}

fn acu_blueprint(faction: i32) -> Option<&'static str> {
    match faction {
        1 => Some("UEL0001"),
        2 => Some("UAL0001"),
        3 => Some("URL0001"),
        4 => Some("XSL0001"),
        _ => None,
    }
}

fn building_prefix(faction: i32) -> Option<&'static str> {
    match faction {
        1 => Some("UEB"),
        2 => Some("UAB"),
        3 => Some("URB"),
        4 => Some("XSB"),
        _ => None,
    }
}

fn experimental_blueprint(key: &str) -> Option<&'static str> {
    match key {
        "ahwassa" => Some("XSA0402"),
        "atlantis" => Some("UES0401"),
        "czar" => Some("UAA0310"),
        "fatboy" => Some("UEL0401"),
        "galacticcolossus" => Some("UAL0401"),
        "mavor" => Some("UEB2401"),
        "megalith" => Some("XRL0403"),
        "monkeylord" => Some("URL0402"),
        "novaxsatellitestation" => Some("XEB2402"),
        "paragon" => Some("XAB1401"),
        "salvation" => Some("XAB2307"),
        "scathis" => Some("URL0401"),
        "soulripper" => Some("URA0401"),
        "tempest" => Some("UAS0401"),
        "yolonaoss" => Some("XSB2401"),
        "ythotha" => Some("XSL0401"),
        _ => None,
    }
}

fn enhancement_icon(key: &str, faction: i32) -> Option<String> {
    let common = match key {
        "t2" | "tech2" => Some("aes"),
        "t3" | "tech3" => Some("ees"),
        "ras" | "resourceallocation" => Some("ras"),
        "teleporter" => Some("pqt"),
        _ => None,
    };
    if let Some(stem) = common {
        return Some(format!("{stem}_btn_up"));
    }
    let faction_stem = match faction {
        1 => match key {
            "billy" | "tacticalnuke" => Some("srtn"),
            "gundamagerange" | "gun" => Some("hamc"),
            "leftdrone" => Some("led"),
            "rightdrone" => Some("red"),
            "nanorepair" => Some("dsu"),
            "shield" => Some("psg"),
            "shieldfield" => Some("sgf"),
            "tacticalmissile" => Some("tm"),
            _ => None,
        },
        2 => match key {
            "aras" | "advancedresourceallocation" => Some("eras"),
            "chronodampener" => Some("cd"),
            "gunadvancedrange" | "advancedgunrange" => Some("ecba"),
            "gunrange" => Some("cba"),
            "gunspeed" => Some("hsa"),
            "heavyshield" | "shieldheavy" => Some("phtsg"),
            "shield" => Some("ptsg"),
            "sensorsuite" | "sensors" => Some("ess"),
            _ => None,
        },
        3 => match key {
            "cloaking" => Some("cfs"),
            "gunspeedrange" | "gun" => Some("acu"),
            "laser" | "microwavelaser" => Some("mlg"),
            "nanorepair" => Some("srs"),
            "stealth" => Some("sfs"),
            "torpedo" => Some("ntt"),
            _ => None,
        },
        4 => match key {
            "aras" | "advancedresourceallocation" => Some("eras"),
            "advancednanorepair" => Some("adss"),
            "advancedregenaura" | "rapidrestorationfield" => Some("anrf"),
            "biggun" | "gunsplash" => Some("cba"),
            "gunspeedrange" | "gun" => Some("hsa"),
            "nanorepair" => Some("dss"),
            "regenaura" | "restorationfield" => Some("nrf"),
            "tacticalmissile" => Some("tml"),
            _ => None,
        },
        _ => None,
    };
    faction_stem.map(|stem| format!("{stem}_btn_up"))
}

fn strip_done_suffix(text: &str) -> String {
    let lower = text.to_lowercase();
    let mut cut: Option<usize> = None;
    for marker in ["done!", "готов!"] {
        for (pos, _) in lower.match_indices(marker) {
            let prefix = &lower[..pos];
            let trimmed_len = prefix.trim_end().len();
            if trimmed_len < pos {
                cut = Some(cut.map_or(trimmed_len, |best| best.min(trimmed_len)));
            }
        }
    }
    match cut {
        Some(end) => lower[..end].to_owned(),
        None => lower,
    }
}

pub fn classify_replay_notice(text: &str, army: Option<&ReplayArmy>) -> ClassifiedNotice {
    let key: String = strip_done_suffix(text)
        .replace("upgrade", "")
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .collect();
    if let Some(experimental) = experimental_blueprint(&key) {
        return ClassifiedNotice {
            kind: ReplayEventKind::Experimental,
            unit: Some(experimental.to_owned()),
            enhancement: None,
        };
    }
    let faction = army.map_or(0, |a| a.faction);
    if let Some(prefix) = building_prefix(faction) {
        if let Some(rest) = key.strip_prefix("tech").or_else(|| key.strip_prefix('t')) {
            let mut chars = rest.chars();
            if let Some(tier @ ('2' | '3')) = chars.next() {
                let tail = chars.as_str();
                if let Some(layer) = tail.strip_suffix("hq") {
                    let layer = layer.strip_suffix("factory").unwrap_or(layer);
                    let suffix = match layer {
                        "land" => Some('1'),
                        "air" => Some('2'),
                        "naval" => Some('3'),
                        _ => None,
                    };
                    if let Some(suffix) = suffix {
                        return ClassifiedNotice {
                            kind: ReplayEventKind::Factory,
                            unit: Some(format!("{prefix}0{tier}0{suffix}")),
                            enhancement: None,
                        };
                    }
                }
            }
        }
        if matches!(
            key.as_str(),
            "tech3artilleryconstruction" | "tech3staticartillery"
        ) {
            return ClassifiedNotice {
                kind: ReplayEventKind::Experimental,
                unit: Some(format!("{prefix}2302")),
                enhancement: None,
            };
        }
        if matches!(key.as_str(), "nukesiloconstruction" | "nukelauncher") {
            return ClassifiedNotice {
                kind: ReplayEventKind::Experimental,
                unit: Some(format!("{prefix}2305")),
                enhancement: None,
            };
        }
        if let Some(icon) = enhancement_icon(&key, faction) {
            return ClassifiedNotice {
                kind: ReplayEventKind::Upgrade,
                unit: acu_blueprint(faction).map(str::to_owned),
                enhancement: Some(icon),
            };
        }
    }
    ClassifiedNotice {
        kind: ReplayEventKind::Other,
        unit: None,
        enhancement: None,
    }
}

pub fn replay_timeline(analysis: &ReplayAnalysis) -> Vec<ReplayTimelineEvent> {
    let armies: HashMap<i32, &ReplayArmy> = analysis
        .armies
        .iter()
        .filter(|army| army.source >= 0)
        .map(|army| (army.source, army))
        .collect();
    let mut events: Vec<ReplayTimelineEvent> = analysis
        .notices
        .iter()
        .map(|notice| {
            let classified =
                classify_replay_notice(&notice.text, armies.get(&notice.source).copied());
            ReplayTimelineEvent {
                tick: notice.tick,
                source: notice.source,
                text: notice.text.clone(),
                kind: classified.kind,
                unit: classified.unit,
                enhancement: classified.enhancement,
            }
        })
        .collect();
    for activity in &analysis.activity {
        if let Some(army) = armies.get(&activity.source) {
            if army.human && activity.last_tick > 0 {
                events.push(ReplayTimelineEvent {
                    tick: activity.last_tick,
                    source: activity.source,
                    text: String::new(),
                    kind: ReplayEventKind::LastCommand,
                    unit: acu_blueprint(army.faction).map(str::to_owned),
                    enhancement: None,
                });
            }
        }
    }
    events.sort_by(|left, right| {
        left.tick
            .cmp(&right.tick)
            .then_with(|| left.source.cmp(&right.source))
    });
    events
}

#[cfg(test)]
mod tests {
    use std::prelude::rust_2021::test;

    use faf_domain::state::{
        ReplayActivity, ReplayAnalysis, ReplayArmy, ReplayChatMessage, ReplayCommandStats,
        ReplayNotice, ReplayOrder, ReplayPlayer, ReplayPoint, ReplayScenario, ReplayTeam,
    };

    use super::*;

    fn point(tick: u32, x: i32, y: i32, source: i32, command: i32) -> ReplayPoint {
        ReplayPoint {
            tick,
            x,
            y,
            source,
            command,
        }
    }

    fn order(source: i32, tick: u32, command: i32, blueprint: &str) -> ReplayOrder {
        ReplayOrder {
            source,
            tick,
            command,
            blueprint: blueprint.into(),
            enhancement: String::new(),
            units: 1,
            id: 0,
            unit: 0,
        }
    }

    fn army(source: i32, faction: i32) -> ReplayArmy {
        ReplayArmy {
            source,
            faction,
            name: format!("Player {source}"),
            army_name: format!("ARMY_{}", source + 1),
            color: 1,
            team: source + 1,
            start_spot: source + 1,
            human: true,
            country: String::new(),
            clan: String::new(),
            rating: None,
        }
    }

    #[test]
    fn rolling_actions_counts_forward_minute_and_drops_right_edge() {
        let series = rolling_actions(&[0, 5, 9], 600, ACTIVITY_WINDOW_TICKS, MAX_ACTIVITY_SAMPLES);
        assert_eq!(series.values[0], 3);
        assert_eq!(series.values[1], 2);
        assert_eq!(series.values[10], 0);

        let drop = rolling_actions(
            &[0, 600],
            1_000,
            ACTIVITY_WINDOW_TICKS,
            MAX_ACTIVITY_SAMPLES,
        );
        assert_eq!(drop.values[0], 1);
        assert_eq!(drop.values[1], 1);
        assert_eq!(drop.values[599], 1);
    }

    #[test]
    fn rolling_actions_caps_allocations_and_handles_edge_cases() {
        let capped = rolling_actions(&[0], u32::MAX, ACTIVITY_WINDOW_TICKS, MAX_ACTIVITY_SAMPLES);
        assert!(capped.values.len() <= MAX_ACTIVITY_SAMPLES);
        assert_eq!(
            capped.step,
            MAX_ACTIVITY_TICKS.div_ceil(MAX_ACTIVITY_SAMPLES as u32)
        );
        assert_eq!(
            peak_of([&rolling_actions(
                &[],
                1_000,
                ACTIVITY_WINDOW_TICKS,
                MAX_ACTIVITY_SAMPLES
            )]),
            0
        );

        let bounded = rolling_actions(
            &[90, 100, 105],
            100,
            ACTIVITY_WINDOW_TICKS,
            MAX_ACTIVITY_SAMPLES,
        );
        assert_eq!(bounded.values.len(), 100);
        assert_eq!(bounded.values[0], 2);
        assert_eq!(bounded.values[99], 1);

        let commands = [0, 5, 9, 599, 600, 600, 601, 1_100, 5_000, 8_631, 8_999];
        let exact = rolling_actions(
            &commands,
            9_000,
            ACTIVITY_WINDOW_TICKS,
            MAX_ACTIVITY_SAMPLES,
        );
        for (i, &val) in exact.values.iter().enumerate() {
            let from = i as u32 * exact.step;
            let expected = commands
                .iter()
                .filter(|&&tick| tick >= from && tick < from + 600)
                .count() as u32;
            assert_eq!(val, expected);
        }

        let high = rolling_actions(
            &vec![0; 70_000],
            100,
            ACTIVITY_WINDOW_TICKS,
            MAX_ACTIVITY_SAMPLES,
        );
        assert_eq!(high.values[0], 70_000);
    }

    #[test]
    fn activity_series_bounds_total_samples_and_filters_invalid_sources() {
        let empty: Vec<ReplayActivity> = (0..255)
            .map(|source| ReplayActivity {
                source,
                command_ticks: Vec::new(),
                last_tick: MAX_ACTIVITY_TICKS,
            })
            .collect();
        let idle = activity_series(&empty, MAX_ACTIVITY_TICKS);
        assert_eq!(idle.values().map(|s| s.values.len()).sum::<usize>(), 0);
        assert_eq!(peak_of(idle.values()), 0);

        let active_input: Vec<ReplayActivity> = empty
            .into_iter()
            .map(|mut entry| {
                entry.command_ticks = vec![0];
                entry
            })
            .collect();
        let active = activity_series(&active_input, MAX_ACTIVITY_TICKS);
        assert_eq!(active.len(), 255);
        assert!(
            active.values().map(|s| s.values.len()).sum::<usize>() <= MAX_ACTIVITY_TOTAL_SAMPLES
        );
        assert_eq!(peak_of(active.values()), 1);

        let entry = ReplayActivity {
            source: 0,
            command_ticks: vec![0],
            last_tick: 100,
        };
        let filtered = activity_series(
            &[
                entry.clone(),
                entry.clone(),
                ReplayActivity {
                    source: -1,
                    ..entry.clone()
                },
                ReplayActivity {
                    source: 256,
                    ..entry
                },
            ],
            100,
        );
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered.get(&0).unwrap().values[0], 1);
    }

    #[test]
    fn chart_players_deduplicates_sources_and_keeps_distinct_ais() {
        let mut analysis = ReplayAnalysis {
            ticks: MAX_ACTIVITY_TICKS,
            armies: (0..4)
                .map(|i| ReplayArmy {
                    source: 0,
                    ..army(i, 1)
                })
                .collect(),
            ..Default::default()
        };
        assert_eq!(chart_players(&analysis).len(), 1);

        analysis.armies[0].source = -1;
        analysis.armies[1].source = -1;
        analysis.armies[2].source = 2;
        analysis.armies[3].source = 3;
        let players = chart_players(&analysis);
        assert_eq!(players.len(), 4);
    }

    #[test]
    fn analysed_players_divides_by_own_last_tick_and_maps_colors() {
        let analysis = ReplayAnalysis {
            uid: 1,
            key: "uid:1".into(),
            ticks: 12_000,
            armies: vec![
                ReplayArmy {
                    source: 0,
                    name: "Vindex".into(),
                    army_name: "ARMY_1".into(),
                    faction: 1,
                    color: 12,
                    team: 2,
                    start_spot: 1,
                    human: true,
                    country: "de".into(),
                    clan: String::new(),
                    rating: Some(1_842),
                },
                ReplayArmy {
                    source: 1,
                    name: "Nuggets".into(),
                    army_name: "ARMY_2".into(),
                    faction: 3,
                    color: 1,
                    team: 3,
                    start_spot: 2,
                    human: true,
                    country: String::new(),
                    clan: String::new(),
                    rating: None,
                },
            ],
            scenario: ReplayScenario {
                width: 512,
                height: 512,
                ..Default::default()
            },
            activity: vec![
                ReplayActivity {
                    source: 0,
                    command_ticks: vec![0, 300, 600],
                    last_tick: 600,
                },
                ReplayActivity {
                    source: 1,
                    command_ticks: vec![10],
                    last_tick: 12_000,
                },
            ],
            ..Default::default()
        };
        let players = analysed_players(&analysis);
        assert!((players[0].per_minute.unwrap() - 3.0).abs() < 1e-5);
        assert!((players[1].per_minute.unwrap() - 0.05).abs() < 1e-5);
        assert_eq!(players[0].color, player_color(12));
    }

    #[test]
    fn heatmap_bins_and_blur_preserve_raw_bins() {
        let corner = heatmap_bins(&[point(0, 0, 0, 0, 8)], 512, 512, 8, |_| true);
        assert_eq!(corner.cells[0], 1.0);
        assert_eq!(corner.peak, 1.0);

        let clamped = heatmap_bins(&[point(0, -80, 9_000, 0, 8)], 512, 512, 8, |_| true);
        assert_eq!(clamped.peak, 1.0);
        assert_eq!(clamped.cells.iter().sum::<f32>(), 1.0);

        let filtered = heatmap_bins(
            &[point(0, 10, 10, 0, 8), point(50, 10, 10, 1, 8)],
            512,
            512,
            8,
            |p| p.source == 0,
        );
        assert_eq!(filtered.peak, 1.0);

        let sharp = heatmap_bins(&[point(0, 256, 256, 0, 8)], 512, 512, 16, |_| true);
        let soft = blur_bins(&sharp, 2);
        assert!(soft.cells.iter().filter(|&&v| v > 0.0).count() > 1);
        assert!(soft.peak < sharp.peak);

        let raw = HeatmapBins {
            cells: vec![0.0, 0.0, 0.0, 0.0, 9.0, 0.0, 0.0, 0.0, 0.0],
            size: 3,
            peak: 9.0,
        };
        let first = blur_bins(&raw, 1);
        let _second = blur_bins(&raw, 2);
        assert_eq!(raw.cells, vec![0.0, 0.0, 0.0, 0.0, 9.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(blur_bins(&raw, 1).cells, first.cells);
    }

    #[test]
    fn orders_in_window_deduplicates_clicks_across_stream() {
        let orders = vec![
            order(0, 10, 8, "uel0105"),
            order(0, 700, 2, ""),
            order(1, 20, 2, ""),
        ];
        let grouped = orders_in_window(&orders, 0, ACTIVITY_WINDOW_TICKS);
        assert_eq!(grouped.get(&0).unwrap().len(), 1);
        assert_eq!(grouped.get(&1).unwrap().len(), 1);
        assert!(orders_in_window(&orders, 5_000, ACTIVITY_WINDOW_TICKS).is_empty());

        let clicked = vec![
            order(0, 10, 2, ""),
            order(0, 10, 2, ""),
            order(0, 10, 2, ""),
        ];
        assert_eq!(
            orders_in_window(&clicked, 0, ACTIVITY_WINDOW_TICKS)[&0].len(),
            1
        );

        let together = vec![order(0, 10, 2, ""), order(1, 10, 2, "")];
        let both = orders_in_window(&together, 0, ACTIVITY_WINDOW_TICKS);
        assert_eq!(both[&0].len(), 1);
        assert_eq!(both[&1].len(), 1);

        let repeated = vec![order(0, 600, 2, ""), order(0, 600, 2, "")];
        assert_eq!(
            orders_in_window(&repeated, 600, ACTIVITY_WINDOW_TICKS)[&0].len(),
            1
        );
    }

    #[test]
    fn names_commands_and_stamps_game_and_chat_time() {
        let _guard = crate::i18n::lock_language();
        crate::i18n::set_language("en");
        assert_eq!(command_name(8), "Build mobile");
        assert_eq!(command_name(2), "Move");
        assert_eq!(command_name(99), "Command 99");
        assert_eq!(format_game_time(0), "00:00");
        assert_eq!(format_game_time(6_000), "10:00");
        assert_eq!(format_game_time(36_000 + 6_000 + 50), "1:10:05");
        assert_eq!(format_chat_time(0), "0:00:00");
        assert_eq!(format_chat_time(65), "0:01:05");
        assert_eq!(format_chat_time(3725), "1:02:05");
    }

    #[test]
    fn activity_rows_and_chat_helpers_match_web_tests() {
        let player = |name: &str, rating: Option<i32>| ReplayPlayer {
            name: name.into(),
            avatar_url: None,
            avatar_tooltip: None,
            faction: Some(1),
            rating,
            rating_change: None,
            outcome: String::new(),
            score: None,
            country: None,
            start_spot: None,
        };
        let teams = vec![
            ReplayTeam {
                team: 2,
                players: vec![player("Vindex", Some(1500))],
            },
            ReplayTeam {
                team: 3,
                players: vec![player("Nuggets", Some(2100))],
            },
        ];

        let rows = activity_rows(
            &[ReplayCommandStats {
                player: "Vindex".into(),
                commands: 600,
            }],
            &teams,
            600,
        );
        assert!((rows[0].per_minute.unwrap() - 60.0).abs() < 1e-5);

        let zero = activity_rows(
            &[ReplayCommandStats {
                player: "Vindex".into(),
                commands: 12,
            }],
            &teams,
            0,
        );
        assert!(zero[0].per_minute.is_none());

        let case = activity_rows(
            &[ReplayCommandStats {
                player: "nuggets".into(),
                commands: 10,
            }],
            &teams,
            60,
        );
        assert_eq!(case[0].rating, Some(2100));
        assert_eq!(case[0].team, Some(3));

        let observer = activity_rows(
            &[ReplayCommandStats {
                player: "Watcher".into(),
                commands: 3,
            }],
            &teams,
            60,
        );
        assert_eq!(observer.len(), 1);
        assert_eq!(observer[0].rating, None);
        assert_eq!(observer[0].team, None);

        let sorted = activity_rows(
            &[
                ReplayCommandStats {
                    player: "Vindex".into(),
                    commands: 100,
                },
                ReplayCommandStats {
                    player: "Nuggets".into(),
                    commands: 400,
                },
            ],
            &teams,
            60,
        );
        assert_eq!(
            sorted.iter().map(|r| r.player.as_str()).collect::<Vec<_>>(),
            vec!["Nuggets", "Vindex"]
        );

        let line = |sender: &str| ReplayChatMessage {
            sender: sender.into(),
            message: "gg".into(),
            time_seconds: 0,
            to: "all".into(),
        };
        let all = vec![line("Sainse"), line("rewer"), line("Sainse"), line("Hawk")];
        assert_eq!(
            chat_senders(&all, &all),
            vec![
                ChatSender {
                    name: "Hawk".into(),
                    lines: 1
                },
                ChatSender {
                    name: "rewer".into(),
                    lines: 1
                },
                ChatSender {
                    name: "Sainse".into(),
                    lines: 2
                },
            ]
        );
        let pair = vec![line("Sainse"), line("Sainse"), line("Hawk")];
        assert_eq!(
            chat_senders(&pair, &pair[..1]),
            vec![
                ChatSender {
                    name: "Hawk".into(),
                    lines: 0
                },
                ChatSender {
                    name: "Sainse".into(),
                    lines: 1
                },
            ]
        );

        for transfer in [
            "Sent 1.5k energy to Rewer",
            "Sent 4.5k Energy to Rewer",
            "Sent 252 energy to GMULO",
            "Sent 300 mass to Hawk",
            "sent 1 unit to Seraphim-Noob",
            "Sent 12 units to Hawk",
            "Can you give me some energy, WhocaresbruhXD?",
            "Can you give me some mass, Sainse?",
        ] {
            assert!(is_transfer_message(transfer), "{transfer}");
        }
        for talk in [
            "gg",
            "sent it to mid",
            "need energy",
            "can you give me some time",
            "Paused the game",
        ] {
            assert!(!is_transfer_message(talk), "{talk}");
        }
    }

    fn seat(team: i32, start_spot: i32) -> AnalysedPlayer {
        AnalysedPlayer {
            source: start_spot,
            name: format!("P{start_spot}"),
            faction: 1,
            color_index: 1,
            color: "#ffffff",
            team,
            start_spot,
            country: String::new(),
            rating: None,
            commands: 0,
            last_tick: 0,
            per_minute: None,
        }
    }

    #[test]
    fn mirrored_positions_share_a_row() {
        let spots = |players: &[AnalysedPlayer]| -> Vec<[i32; 2]> {
            mirror_rows(players)
                .into_iter()
                .map(|row| row.map(|ix| ix.map_or(0, |ix| players[ix].start_spot)))
                .collect()
        };
        let players = [seat(3, 6), seat(2, 5), seat(3, 2), seat(2, 1), seat(3, 4)];
        assert_eq!(spots(&players), vec![[1, 2], [0, 4], [5, 6]]);
        // One side holding both positions of a pair: only the order is left.
        let players = [seat(2, 1), seat(2, 2), seat(3, 3), seat(3, 4)];
        assert_eq!(spots(&players), vec![[1, 3], [2, 4]]);
        // No teams.
        let players = [seat(1, 3), seat(1, 1), seat(1, 2)];
        assert_eq!(spots(&players), vec![[1, 2], [3, 0]]);
    }

    #[test]
    fn lobby_tables_are_read_from_their_options() {
        let option = |key: &str, value: &str| ReplayGameOption {
            key: key.into(),
            value: value.into(),
        };
        let options = [
            option("Ratings", r#"{"Ann":900,"Bob":1500.4}"#),
            option("ClanTags", r#"{"Ann":"abc","Bob":""}"#),
            option("Divisions", r#"{"Bob":"diamond V"}"#),
            option(
                "RandomPositionGroups",
                r#"{"3":{"1":2,"2":4},"2":{"1":3,"2":1}}"#,
            ),
        ];
        let players = lobby_players(&options);
        assert_eq!(players[0].name, "Bob");
        assert_eq!(players[0].rating, Some(1500));
        assert_eq!(players[0].division, "diamond V");
        assert_eq!(players[1].clan, "abc");
        assert_eq!(
            position_groups(&options),
            vec![(2, vec![1, 3]), (3, vec![2, 4])]
        );
        assert_eq!(
            game_option_value("SpawnMex", r#"{"13":true,"7":true,"8":false}"#),
            "7, 13"
        );
        assert_eq!(game_option_value("Quality", "93.80999755859375"), "93.81");
        assert_eq!(
            spaced_words("RandomPositionGroups"),
            "Random Position Groups"
        );
        assert_eq!(spaced_words("dynamic_spawn"), "Dynamic spawn");
    }

    #[test]
    fn chat_columns_meet_at_the_same_moment() {
        let (one, other) = ([10, 20, 40], [0, 30, 50]);
        assert_eq!(time_at(&one, 1, 0.5), 30.);
        assert_eq!(line_at(&other, 30.), (1, 0.));
        assert_eq!(line_at(&other, 40.), (1, 0.5));
        // Before the first line and after the last.
        assert_eq!(line_at(&one, 5.), (0, 0.));
        assert_eq!(line_at(&one, 90.), (2, 0.));
        assert_eq!(time_at(&one, 9, 0.), 40.);
    }

    #[test]
    fn chat_lanes_keep_teams_apart() {
        let line = |sender: &str, to: &str| ReplayChatMessage {
            sender: sender.into(),
            message: String::new(),
            time_seconds: 0,
            to: to.into(),
        };
        let messages = [
            line("Ann", "allies"),
            line("Bob", "allies"),
            line("Ann", "all"),
            line("Viewer", "allies"),
            line("Bob", "Ann"),
        ];
        let teams = HashMap::from([("Ann".to_owned(), 2), ("Bob".to_owned(), 3)]);
        assert_eq!(
            chat_lanes(&messages, &[0, 1, 2, 3, 4], &teams),
            vec![
                (ChatLane::All, vec![2]),
                (ChatLane::Team(2), vec![0]),
                (ChatLane::Team(3), vec![1]),
                (ChatLane::Allies, vec![3]),
                (ChatLane::Whisper, vec![4]),
            ]
        );
    }

    #[test]
    fn chat_index_filters_by_transfers_and_search() {
        let line = |sender: &str, to: &str, message: &str| ReplayChatMessage {
            sender: sender.into(),
            message: message.into(),
            time_seconds: 0,
            to: to.into(),
        };
        let messages = vec![
            line("Hawk", "all", "GG well played"),
            line("Sainse", "allies", "Sent 300 mass to Hawk"),
            line("rewer", "", "go mid"),
            line("Hawk", "allies", "need energy"),
        ];
        let index = ChatIndex::new(&messages);
        assert!(index.has_transfers);

        let show = ReplayChatTransfers::Show;
        assert_eq!(index.matching(show, ""), vec![0, 1, 2, 3]);
        assert_eq!(index.matching(ReplayChatTransfers::Hide, ""), vec![0, 2, 3]);
        assert_eq!(index.matching(ReplayChatTransfers::Only, ""), vec![1]);
        // Sender or text, either case.
        assert_eq!(index.matching(show, "hawk"), vec![0, 1, 3]);
        assert_eq!(index.matching(show, "well"), vec![0]);
    }

    #[test]
    fn replay_event_classification_and_timeline_match_web_tests() {
        assert_eq!(
            classify_replay_notice("Gun (Damage&Range) upgrade done!", Some(&army(0, 1))),
            ClassifiedNotice {
                kind: ReplayEventKind::Upgrade,
                unit: Some("UEL0001".into()),
                enhancement: Some("hamc_btn_up".into()),
            }
        );
        assert_eq!(
            classify_replay_notice("Tech 3 Land HQ done!", Some(&army(0, 3))),
            ClassifiedNotice {
                kind: ReplayEventKind::Factory,
                unit: Some("URB0301".into()),
                enhancement: None,
            }
        );
        assert_eq!(
            classify_replay_notice("Teleporter готов!", Some(&army(0, 2))),
            ClassifiedNotice {
                kind: ReplayEventKind::Upgrade,
                unit: Some("UAL0001".into()),
                enhancement: Some("pqt_btn_up".into()),
            }
        );
        assert_eq!(
            classify_replay_notice("Ythotha done!", None),
            ClassifiedNotice {
                kind: ReplayEventKind::Experimental,
                unit: Some("XSL0401".into()),
                enhancement: None,
            }
        );
        assert_eq!(
            classify_replay_notice("Tech 3 Static Artillery done!", Some(&army(0, 2))),
            ClassifiedNotice {
                kind: ReplayEventKind::Experimental,
                unit: Some("UAB2302".into()),
                enhancement: None,
            }
        );
        assert_eq!(
            classify_replay_notice("Nuke Launcher done!", Some(&army(0, 4))),
            ClassifiedNotice {
                kind: ReplayEventKind::Experimental,
                unit: Some("XSB2305".into()),
                enhancement: None,
            }
        );
        assert_eq!(
            classify_replay_notice("https://invalid.example/icon.png", Some(&army(0, 1))),
            ClassifiedNotice {
                kind: ReplayEventKind::Other,
                unit: None,
                enhancement: None,
            }
        );

        let analysis = ReplayAnalysis {
            armies: vec![
                army(0, 1),
                ReplayArmy {
                    human: false,
                    ..army(1, 1)
                },
            ],
            notices: vec![ReplayNotice {
                tick: 400,
                source: 0,
                text: "Unknown event".into(),
            }],
            activity: vec![
                ReplayActivity {
                    source: 0,
                    command_ticks: vec![100],
                    last_tick: 100,
                },
                ReplayActivity {
                    source: 1,
                    command_ticks: vec![200],
                    last_tick: 200,
                },
            ],
            ..Default::default()
        };
        assert_eq!(
            replay_timeline(&analysis),
            vec![
                ReplayTimelineEvent {
                    tick: 100,
                    source: 0,
                    text: String::new(),
                    kind: ReplayEventKind::LastCommand,
                    unit: Some("UEL0001".into()),
                    enhancement: None,
                },
                ReplayTimelineEvent {
                    tick: 400,
                    source: 0,
                    text: "Unknown event".into(),
                    kind: ReplayEventKind::Other,
                    unit: None,
                    enhancement: None,
                },
            ]
        );
    }
}
