//! The Training tab's presentation logic, free of GPUI so it can be tested:
//! how the catalogue's vocabulary is worded, how the library groups and folds
//! its entries, how a guide is prepared for the reader, and the form helpers.
//!
//! Everything that is a domain rule (filtering, the recommendation ranking,
//! what a post says, whether a submission can be accepted) stays in
//! `faf_domain::state::training` and `guides` and is called from there. What
//! is here is the web client's view logic (`trainingPresentation.ts`,
//! `libraryGroups.ts`, `trainingSeries.ts`, `GuideReader.tsx`,
//! `contributionDraft.ts`, `reviewDraft.ts`, `queueNotices.ts`).

use std::collections::{HashMap, HashSet};

use faf_domain::state::guides::{GuidesState, GuidesWrite};
use faf_domain::state::training::{
    hosted_guide, hosted_recording, leaderboard_word, normalise_map, video_still,
    ContributionDraft, LessonLaunch, ReviewRequestDraft, TrainingKind, TrainingLevel,
    TrainingProfile, TrainingResource, TrainingTopic,
};
use gpui_kit::http_client::Url;

/// The modes the mode filter offers before the catalogue has said anything.
pub const COMMON_MODES: [&str; 4] = ["1v1", "2v2", "3v3", "4v4"];

/// The kinds the library shelves, in shelf order. Community entries are
/// creators and channels, drawn apart.
pub const SHELF_KINDS: [TrainingKind; 5] = [
    TrainingKind::BuildOrder,
    TrainingKind::Guide,
    TrainingKind::Video,
    TrainingKind::ReplayAnalysis,
    TrainingKind::Lesson,
];

/// The leaderboards a profile can carry, most general first.
pub const RATING_ORDER: [&str; 5] = ["global", "1v1", "2v2", "3v3", "4v4"];

// ---------------------------------------------------------------------------
// Vocabulary
// ---------------------------------------------------------------------------

fn kind_word(kind: TrainingKind) -> &'static str {
    match kind {
        TrainingKind::Video => "video",
        TrainingKind::Guide => "guide",
        TrainingKind::BuildOrder => "buildOrder",
        TrainingKind::ReplayAnalysis => "replayAnalysis",
        TrainingKind::Lesson => "lesson",
        TrainingKind::Community => "community",
    }
}

pub fn kind_key(kind: TrainingKind) -> String {
    format!("training.kind.{}", kind_word(kind))
}

pub fn kind_plural_key(kind: TrainingKind) -> String {
    format!("training.kindPlural.{}", kind_word(kind))
}

/// The `tokens.css` colour a drawn cover of this kind is tinted with.
pub fn kind_color_token(kind: TrainingKind) -> String {
    format!("training-{}", kind_word(kind))
}

pub fn level_key(level: TrainingLevel) -> &'static str {
    match level {
        TrainingLevel::Beginner => "training.level.beginner",
        TrainingLevel::Intermediate => "training.level.intermediate",
        TrainingLevel::Advanced => "training.level.advanced",
    }
}

fn topic_word(topic: TrainingTopic) -> &'static str {
    match topic {
        TrainingTopic::Economy => "economy",
        TrainingTopic::BuildOrder => "buildOrder",
        TrainingTopic::Micro => "micro",
        TrainingTopic::Strategy => "strategy",
        TrainingTopic::ArmyComposition => "armyComposition",
        TrainingTopic::MapControl => "mapControl",
        TrainingTopic::Scouting => "scouting",
        TrainingTopic::Factions => "factions",
        TrainingTopic::Teamplay => "teamplay",
        TrainingTopic::Interface => "interface",
    }
}

pub fn topic_key(topic: TrainingTopic) -> String {
    format!("training.topic.{}", topic_word(topic))
}

pub fn topic_hint_key(topic: TrainingTopic) -> String {
    format!("training.topicHint.{}", topic_word(topic))
}

/// The picture a basic's tile leads with, shipped with the web client.
pub fn basic_art(topic: TrainingTopic) -> Option<&'static [u8]> {
    match topic {
        TrainingTopic::Economy => Some(include_bytes!(
            "../../../../ui/public/images/training/basics/economy.webp"
        )),
        TrainingTopic::BuildOrder => Some(include_bytes!(
            "../../../../ui/public/images/training/basics/buildOrder.webp"
        )),
        TrainingTopic::Micro => Some(include_bytes!(
            "../../../../ui/public/images/training/basics/micro.webp"
        )),
        TrainingTopic::MapControl => Some(include_bytes!(
            "../../../../ui/public/images/training/basics/mapControl.webp"
        )),
        _ => None,
    }
}

/// What a card's action does, which differs by kind rather than by url.
pub fn action_key(resource: &TrainingResource) -> &'static str {
    match resource.kind {
        TrainingKind::Lesson if resource.tutorial_id.is_some() => "training.action.openLesson",
        TrainingKind::Video => "training.action.watch",
        TrainingKind::Community => "training.action.visit",
        _ => "training.action.read",
    }
}

/// The faction's label key, for a name as the catalogue writes it.
pub fn faction_key(name: &str) -> Option<&'static str> {
    match name.trim().to_lowercase().as_str() {
        "uef" | "united earth federation" => Some("factions.uef"),
        "aeon" | "aeon illuminate" => Some("factions.aeon"),
        "cybran" | "cybran nation" => Some("factions.cybran"),
        "seraphim" | "seraphim army" => Some("factions.seraphim"),
        _ => None,
    }
}

/// A rating band as the screen words it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Band {
    UpTo(i32),
    From(i32),
    Between(i32, i32),
}

pub fn band(min: Option<i32>, max: Option<i32>) -> Option<Band> {
    match (min, max) {
        (None, None) => None,
        (None, Some(max)) => Some(Band::UpTo(max)),
        (Some(min), None) => Some(Band::From(min)),
        (Some(min), Some(max)) => Some(Band::Between(min, max)),
    }
}

// ---------------------------------------------------------------------------
// Addresses and videos
// ---------------------------------------------------------------------------

const STILL_PREFIX: &str = "https://img.youtube.com/vi/";
const STILL_SUFFIX: &str = "/mqdefault.jpg";

/// The YouTube video id in an address, read through the domain's own rule.
pub fn youtube_id(url: &str) -> Option<String> {
    let still = video_still(url.trim());
    still
        .strip_prefix(STILL_PREFIX)?
        .strip_suffix(STILL_SUFFIX)
        .map(str::to_string)
}

/// The still YouTube publishes for a video, when the address is one.
pub fn video_thumbnail(url: &str) -> Option<String> {
    let still = video_still(url.trim());
    (!still.is_empty()).then_some(still)
}

fn is_video_still(url: &str) -> bool {
    url.starts_with("https://img.youtube.com/vi/") || url.starts_with("https://i.ytimg.com/vi/")
}

/// The playlist an address belongs to, if it names one.
pub fn playlist_id(url: &str) -> Option<String> {
    let url = url.trim();
    let start = url.find("?list=").or_else(|| url.find("&list="))? + 6;
    let id: String = url[start..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    (!id.is_empty()).then_some(id)
}

/// Where a video address asks playback to start, in seconds: `t=95`,
/// `t=95s`, `t=1m35s`, `t=1h01m7s`, and the `21m00` a hand-typed link has.
pub fn video_start(href: &str) -> u32 {
    let mut raw = None;
    for (index, _) in href.match_indices(['?', '&', '#']) {
        let rest = &href[index + 1..];
        let value = rest
            .strip_prefix("t=")
            .or_else(|| rest.strip_prefix("T="))
            .or_else(|| rest.strip_prefix("start="));
        if let Some(value) = value {
            let value: String = value
                .chars()
                .take_while(|c| {
                    c.is_ascii_digit() || matches!(c, 'h' | 'm' | 's' | 'H' | 'M' | 'S')
                })
                .collect();
            if !value.is_empty() {
                raw = Some(value.to_ascii_lowercase());
                break;
            }
        }
    }
    let Some(raw) = raw else {
        return 0;
    };
    let digits = raw.trim_end_matches('s');
    if !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit())
        && raw.matches('s').count() <= 1
    {
        return digits.parse().unwrap_or(0);
    }
    let part = |unit: char| -> u32 {
        let Some(end) = raw.find(unit) else {
            return 0;
        };
        let start = raw[..end]
            .rfind(|c: char| !c.is_ascii_digit())
            .map_or(0, |at| at + 1);
        raw[start..end].parse().unwrap_or(0)
    };
    let trailing = raw
        .rfind('m')
        .map(|at| &raw[at + 1..])
        .filter(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
        .and_then(|rest| rest.parse::<u32>().ok());
    part('h') * 3600 + part('m') * 60 + trailing.unwrap_or_else(|| part('s'))
}

/// Seconds as a clock: `1:05` or `1:01:07`.
pub fn clock(seconds: u32) -> String {
    let (h, m, s) = (seconds / 3600, (seconds % 3600) / 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// The YouTube page that plays a video from where its address asks, with its
/// playlist: what the reader is sent to instead of an embedded player.
pub fn youtube_watch_url(url: &str) -> Option<String> {
    let id = youtube_id(url)?;
    let mut watch = format!("https://www.youtube.com/watch?v={id}");
    if let Some(list) = playlist_id(url) {
        watch.push_str("&list=");
        watch.push_str(&list);
    }
    let start = video_start(url);
    if start > 0 {
        watch.push_str(&format!("&t={start}s"));
    }
    Some(watch)
}

/// The address GitHub renders, for a raw one the domain recognises. Anything
/// else is returned as it is.
pub fn rendered_page(url: &str) -> String {
    let url = url.trim();
    hosted_guide(url)
        .or_else(|| hosted_recording(url))
        .map(|guide| guide.rendered_page())
        .unwrap_or_else(|| url.to_string())
}

/// Only ordinary HTTPS addresses are ever handed to the system browser.
pub fn https_url(url: &str) -> Option<String> {
    let parsed = Url::parse(url.trim()).ok()?;
    (parsed.scheme() == "https" && parsed.host_str().is_some()).then(|| parsed.to_string())
}

/// An address as a guide wrote it, made absolute against `base` when it is
/// relative. Only HTTPS comes back.
pub fn resolve_address(address: &str, base: Option<&str>) -> Option<String> {
    if let Some(direct) = https_url(address) {
        return Some(direct);
    }
    let base = Url::parse(base?).ok()?;
    https_url(base.join(address.trim()).ok()?.as_str())
}

/// The catalogue entry a link in a guide points at: its own address, or the
/// page GitHub renders it as.
pub fn entry_for_link<'a>(
    resources: &'a [TrainingResource],
    href: &str,
) -> Option<&'a TrainingResource> {
    let plain = |address: &str| {
        let address = address.trim();
        let address = address.split('#').next().unwrap_or(address);
        address.trim_end_matches('/').to_lowercase()
    };
    let wanted = plain(href);
    if wanted.is_empty() {
        return None;
    }
    resources.iter().find(|resource| {
        !resource.url.is_empty()
            && (plain(&resource.url) == wanted || plain(&rendered_page(&resource.url)) == wanted)
    })
}

/// The vault replay a link names, for playing it in the client.
pub fn replay_uid_from_link(url: &str) -> Option<i32> {
    let url = url.trim();
    let rest = url
        .strip_prefix("https://replay.faforever.com/")
        .or_else(|| url.strip_prefix("http://replay.faforever.com/"))?;
    let digits = rest.strip_suffix('/').unwrap_or(rest);
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse::<i32>().ok().filter(|uid| *uid > 0)
}

/// Every picture a card could lead with, best first. A build order shows its
/// map and never a video frame; everything else its own picture, then the
/// still YouTube publishes for it.
pub fn art_candidates(resource: &TrainingResource) -> Vec<String> {
    let ordered: Vec<String> = if resource.kind == TrainingKind::BuildOrder {
        let stated = &resource.image_url;
        if !stated.is_empty() && !is_video_still(stated) && !resource.maps.is_empty() {
            vec![stated.clone()]
        } else {
            Vec::new()
        }
    } else {
        vec![
            resource.image_url.clone(),
            video_thumbnail(&resource.url).unwrap_or_default(),
        ]
    };
    let mut seen = HashSet::new();
    ordered
        .into_iter()
        .filter_map(|url| https_url(&url))
        .filter(|url| seen.insert(url.clone()))
        .collect()
}

// ---------------------------------------------------------------------------
// Recommendation reason
// ---------------------------------------------------------------------------

/// Why a card is in the recommendation rail, in a form the player can check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// The rating used, and the mode it was read for (`None` for global).
    Rating(i32, Option<String>),
    Map(String),
    Mode(String),
}

fn claims_map(ours: &str, theirs: &str) -> bool {
    let a = normalise_map(ours);
    let b = normalise_map(theirs);
    !a.is_empty() && !b.is_empty() && (a.contains(&b) || b.contains(&a))
}

/// The single strongest overlap behind a recommendation, read off the same
/// terms `faf_domain::state::training::score` adds up: a stated band covering
/// the reader's rating (40), the newest matching map (30, less 4 per place,
/// at most 20 off), the newest matching mode (18, less 4 per place, at most 12
/// off). A tie goes to the earlier of rating, map, mode.
pub fn recommendation_reason(
    resource: &TrainingResource,
    profile: &TrainingProfile,
) -> Option<Reason> {
    let mut best: Option<(i32, Reason)> = None;
    let mut offer = |weight: i32, reason: Reason| {
        if best.as_ref().is_none_or(|(held, _)| weight > *held) {
            best = Some((weight, reason));
        }
    };

    if let Some(rating) = profile.rating_for(resource) {
        let (min, max) = resource.band();
        if (min.is_some() || max.is_some()) && resource.covers_rating(rating) {
            let mode = resource
                .game_modes
                .iter()
                .map(|mode| leaderboard_word(mode))
                .find(|key| profile.ratings.contains_key(*key))
                .filter(|key| *key != "global")
                .map(str::to_string);
            offer(40, Reason::Rating(rating, mode));
        }
    }

    if !resource.maps.is_empty() {
        if let Some((at, played)) = profile
            .maps
            .iter()
            .enumerate()
            .find(|(_, played)| resource.maps.iter().any(|map| claims_map(played, map)))
        {
            let map = resource
                .maps
                .iter()
                .find(|map| claims_map(played, map))
                .unwrap_or(played)
                .clone();
            offer(30 - (at as i32 * 4).min(20), Reason::Map(map));
        }
    }

    if !resource.game_modes.is_empty() {
        if let Some((at, played)) = profile.game_modes.iter().enumerate().find(|(_, played)| {
            resource
                .game_modes
                .iter()
                .any(|mode| mode.eq_ignore_ascii_case(played))
        }) {
            let mode = resource
                .game_modes
                .iter()
                .find(|mode| mode.eq_ignore_ascii_case(played))
                .unwrap_or(played)
                .clone();
            offer(18 - (at as i32 * 4).min(12), Reason::Mode(mode));
        }
    }

    best.map(|(_, reason)| reason)
}

// ---------------------------------------------------------------------------
// Library: shelves
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibrarySort {
    #[default]
    ForYou,
    Recent,
    Alpha,
}

impl LibrarySort {
    pub const ALL: [LibrarySort; 3] =
        [LibrarySort::ForYou, LibrarySort::Recent, LibrarySort::Alpha];

    pub fn key(self) -> &'static str {
        match self {
            LibrarySort::ForYou => "training.library.sort.forYou",
            LibrarySort::Recent => "training.library.sort.recent",
            LibrarySort::Alpha => "training.library.sort.alpha",
        }
    }
}

/// One shelf: a mode (empty for the remainder), optionally one kind, and the
/// indices of its entries in the catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    pub key: String,
    pub kind: Option<TrainingKind>,
    pub entries: Vec<usize>,
    pub remainder: bool,
}

impl Collection {
    /// A shelf's identity across visits, under the kind tab it sits under.
    pub fn shelf_key(&self, tab: Option<TrainingKind>) -> String {
        format!(
            "{}|{}|{}",
            tab.map_or("all", kind_word),
            self.key.to_lowercase(),
            self.kind.map_or("", kind_word)
        )
    }
}

fn shelf_mode(resource: &TrainingResource) -> String {
    let modes: Vec<&str> = resource
        .game_modes
        .iter()
        .map(|mode| mode.trim())
        .filter(|mode| !mode.is_empty())
        .collect();
    modes
        .iter()
        .find(|mode| !mode.eq_ignore_ascii_case("custom"))
        .or(modes.first())
        .map(|mode| mode.to_string())
        .unwrap_or_default()
}

fn alphabetical(left: &str, right: &str) -> std::cmp::Ordering {
    left.to_lowercase().cmp(&right.to_lowercase())
}

fn order_entries(
    resources: &[TrainingResource],
    entries: &mut [usize],
    sort: LibrarySort,
    profile: &TrainingProfile,
) {
    match sort {
        LibrarySort::Alpha => {
            entries.sort_by(|&a, &b| alphabetical(&resources[a].title, &resources[b].title))
        }
        LibrarySort::Recent => {
            entries.sort_by(|&a, &b| resources[b].updated_at.cmp(&resources[a].updated_at))
        }
        LibrarySort::ForYou => {
            let maps: Vec<String> = profile
                .maps
                .iter()
                .map(|map| normalise_map(map))
                .filter(|map| !map.is_empty())
                .collect();
            if maps.is_empty() {
                return;
            }
            let on_my_maps = |index: usize| {
                resources[index].maps.iter().any(|map| {
                    let mine = normalise_map(map);
                    !mine.is_empty()
                        && maps
                            .iter()
                            .any(|played| played.contains(&mine) || mine.contains(played))
                })
            };
            entries.sort_by_key(|&index| !on_my_maps(index));
        }
    }
}

/// The library's shelves: one per mode, in an order the sort chooses, and the
/// entries naming no mode last. Split by kind when `by_kind` is set (the
/// "everything" tab).
pub fn collections_of(
    resources: &[TrainingResource],
    shown: &[usize],
    profile: &TrainingProfile,
    sort: LibrarySort,
    by_kind: bool,
) -> Vec<Collection> {
    let mut shelves: Vec<Collection> = Vec::new();
    let mut loose = Vec::new();
    for &index in shown {
        let mode = shelf_mode(&resources[index]);
        if mode.is_empty() {
            loose.push(index);
            continue;
        }
        match shelves
            .iter_mut()
            .find(|shelf| shelf.key.eq_ignore_ascii_case(&mode))
        {
            Some(shelf) => shelf.entries.push(index),
            None => shelves.push(Collection {
                key: mode,
                kind: None,
                entries: vec![index],
                remainder: false,
            }),
        }
    }
    for shelf in &mut shelves {
        order_entries(resources, &mut shelf.entries, sort, profile);
    }
    let newest = |shelf: &Collection| {
        shelf
            .entries
            .iter()
            .map(|&index| resources[index].updated_at.as_str())
            .max()
            .unwrap_or("")
            .to_string()
    };
    let mine: Vec<String> = profile
        .game_modes
        .iter()
        .map(|mode| mode.to_lowercase())
        .collect();
    match sort {
        LibrarySort::Alpha => shelves.sort_by(|a, b| alphabetical(&a.key, &b.key)),
        LibrarySort::Recent => shelves.sort_by(|a, b| {
            newest(b)
                .cmp(&newest(a))
                .then_with(|| alphabetical(&a.key, &b.key))
        }),
        LibrarySort::ForYou => shelves.sort_by(|a, b| {
            let plays = |shelf: &Collection| mine.contains(&shelf.key.to_lowercase());
            plays(b)
                .cmp(&plays(a))
                .then_with(|| b.entries.len().cmp(&a.entries.len()))
                .then_with(|| alphabetical(&a.key, &b.key))
        }),
    }
    if !loose.is_empty() {
        order_entries(resources, &mut loose, sort, profile);
        shelves.push(Collection {
            key: String::new(),
            kind: None,
            entries: loose,
            remainder: true,
        });
    }
    if !by_kind {
        return shelves;
    }
    shelves
        .into_iter()
        .flat_map(|shelf| {
            SHELF_KINDS.iter().filter_map(move |&kind| {
                let entries: Vec<usize> = shelf
                    .entries
                    .iter()
                    .copied()
                    .filter(|&index| resources[index].kind == kind)
                    .collect();
                (!entries.is_empty()).then(|| Collection {
                    key: shelf.key.clone(),
                    kind: Some(kind),
                    entries,
                    remainder: shelf.remainder,
                })
            })
        })
        .collect()
}

/// Every mode the filters and the form offer: the queues, then whatever else
/// the catalogue carries, once each.
pub fn mode_options(resources: &[TrainingResource]) -> Vec<String> {
    let mut seen = HashSet::new();
    COMMON_MODES
        .iter()
        .map(|mode| mode.to_string())
        .chain(
            resources
                .iter()
                .flat_map(|entry| entry.game_modes.iter().cloned()),
        )
        .filter_map(|mode| {
            let trimmed = mode.trim().to_string();
            (!trimmed.is_empty() && seen.insert(trimmed.to_lowercase())).then_some(trimmed)
        })
        .collect()
}

/// Community channels tagged with `mode`, sorted alphabetically by title
/// (`channelsForMode` in `libraryGroups.ts`).
pub fn channels_for_mode(resources: &[TrainingResource], mode: &str) -> Vec<usize> {
    let wanted = mode.trim();
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<usize> = resources
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            entry.kind == TrainingKind::Community
                && !entry.url.is_empty()
                && entry
                    .game_modes
                    .iter()
                    .any(|held| held.trim().eq_ignore_ascii_case(wanted))
        })
        .map(|(index, _)| index)
        .collect();
    found.sort_by(|&a, &b| alphabetical(&resources[a].title, &resources[b].title));
    found
}

/// Whether a mode is a matchmaker queue (`NvN`) rather than a community format.
pub fn is_queue_mode(mode: &str) -> bool {
    let mode = mode.trim().to_ascii_lowercase();
    let Some((left, right)) = mode.split_once('v') else {
        return false;
    };
    !left.is_empty()
        && !right.is_empty()
        && left.chars().all(|c| c.is_ascii_digit())
        && right.chars().all(|c| c.is_ascii_digit())
}

// ---------------------------------------------------------------------------
// Series
// ---------------------------------------------------------------------------

/// Parts of one thing: episodes of a playlist, or the parts a hub entry
/// lists that point back only at it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Series {
    /// Catalogue indices, the head first.
    pub parts: Vec<usize>,
    pub title: String,
    pub episodes: bool,
}

impl Series {
    pub fn head(&self) -> usize {
        self.parts[0]
    }
}

/// Every series in the catalogue, and which one each entry belongs to.
#[derive(Debug, Clone, Default)]
pub struct SeriesIndex {
    pub series: Vec<Series>,
    by_id: HashMap<String, usize>,
}

impl SeriesIndex {
    pub fn of(&self, id: &str) -> Option<&Series> {
        self.by_id.get(id).map(|&at| &self.series[at])
    }

    fn position(&self, id: &str) -> Option<usize> {
        self.by_id.get(id).copied()
    }
}

fn shared_title(titles: &[&str]) -> String {
    let Some(first) = titles.first() else {
        return String::new();
    };
    let mut prefix: Vec<char> = first.chars().collect();
    for title in &titles[1..] {
        let length = prefix
            .iter()
            .zip(title.chars())
            .take_while(|(a, b)| **a == *b)
            .count();
        prefix.truncate(length);
    }
    let cut_word = titles.iter().any(|title| {
        title
            .chars()
            .nth(prefix.len())
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
    });
    let mut text: String = prefix.into_iter().collect();
    if cut_word {
        let trimmed = text.trim_end_matches(|c: char| !c.is_whitespace());
        text = trimmed.trim_end().to_string();
    }
    let name = text
        .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ',' | ':' | ';' | '.' | '-'))
        .trim()
        .to_string();
    if name.chars().count() >= 6 {
        name
    } else {
        String::new()
    }
}

fn watched(kind: TrainingKind) -> bool {
    matches!(kind, TrainingKind::Video | TrainingKind::ReplayAnalysis)
}

pub fn series_index(resources: &[TrainingResource]) -> SeriesIndex {
    let mut index = SeriesIndex::default();
    let add = |index: &mut SeriesIndex, parts: Vec<usize>, episodes: bool| {
        let titles: Vec<&str> = parts
            .iter()
            .map(|&at| resources[at].title.as_str())
            .collect();
        let title = shared_title(&titles);
        let title = if title.is_empty() {
            resources[parts[0]].title.clone()
        } else {
            title
        };
        let at = index.series.len();
        for &part in &parts {
            index.by_id.insert(resources[part].id.clone(), at);
        }
        index.series.push(Series {
            parts,
            title,
            episodes,
        });
    };

    let mut playlists: Vec<(String, Vec<usize>)> = Vec::new();
    for (at, resource) in resources.iter().enumerate() {
        if !watched(resource.kind) {
            continue;
        }
        let Some(list) = playlist_id(&resource.url) else {
            continue;
        };
        match playlists.iter_mut().find(|(id, _)| *id == list) {
            Some((_, parts)) => parts.push(at),
            None => playlists.push((list, vec![at])),
        }
    }
    for (_, parts) in playlists {
        if parts.len() >= 2 {
            add(&mut index, parts, true);
        }
    }

    for (at, hub) in resources.iter().enumerate() {
        if index.by_id.contains_key(&hub.id) {
            continue;
        }
        let parts: Vec<usize> = hub
            .related
            .iter()
            .filter_map(|id| resources.iter().position(|other| &other.id == id))
            .filter(|&part| {
                let part = &resources[part];
                part.kind == hub.kind
                    && !index.by_id.contains_key(&part.id)
                    && part.related.len() == 1
                    && part.related[0] == hub.id
            })
            .collect();
        if parts.len() < 2 {
            continue;
        }
        let mut all = vec![at];
        all.extend(parts);
        add(&mut index, all, watched(hub.kind));
    }
    index
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// A part's own title, without what every part of its series shares.
pub fn part_title(series: &Series, title: &str) -> String {
    if series.title == title || !title.starts_with(&series.title) {
        return title.to_string();
    }
    let rest = title[series.title.len()..].trim_start_matches(|c: char| {
        c.is_whitespace() || matches!(c, ',' | ':' | ';' | '.' | '-')
    });
    if rest.is_empty() {
        title.to_string()
    } else {
        capitalised(rest)
    }
}

/// A part's title as a chapter heading: without a leading "Part 3:".
pub fn chapter_title(series: &Series, title: &str) -> String {
    let title = part_title(series, title);
    let lower = title.to_lowercase();
    let after_word = ["part", "teil", "episode"]
        .iter()
        .find_map(|word| lower.strip_prefix(word).map(|_| word.len()));
    let Some(word) = after_word else {
        return title;
    };
    let rest = title[word..].trim_start();
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return title;
    }
    let rest = rest[digits..].trim_start();
    let rest = rest
        .strip_prefix([':', '.', ',', '-', '\u{2013}'])
        .unwrap_or(rest)
        .trim_start();
    if rest.is_empty() {
        title
    } else {
        capitalised(rest)
    }
}

/// A shelf's entries with every series folded into its first entry on it.
pub fn fold_series(
    resources: &[TrainingResource],
    entries: &[usize],
    index: &SeriesIndex,
) -> Vec<usize> {
    let mut shown = HashSet::new();
    entries
        .iter()
        .copied()
        .filter(|&entry| match index.position(&resources[entry].id) {
            Some(series) => shown.insert(series),
            None => true,
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Guides
// ---------------------------------------------------------------------------

/// A guide's body, with what the page around it already says taken out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuideOutline {
    pub body: String,
    /// The page the guide was copied from, when its byline names one.
    pub source: Option<String>,
}

/// The first `[text](https://...)` link in a line, with its address.
fn first_link(text: &str) -> Option<String> {
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let close = after.find(']')?;
        if after[..close].contains('[') {
            rest = &after[close..];
            continue;
        }
        let tail = &after[close + 1..];
        if let Some(target) = tail.strip_prefix('(') {
            if let Some(end) = target.find(')') {
                let address = &target[..end];
                if address.starts_with("https://") && !address.contains(char::is_whitespace) {
                    return Some(address.to_string());
                }
            }
        }
        rest = tail;
    }
    None
}

/// "By X." or "A ... by X.": a byline with nothing else in it.
fn byline_only(text: &str) -> bool {
    let lower = text.to_lowercase();
    let Some(body) = lower.strip_suffix('.') else {
        return false;
    };
    if body.contains('.') {
        return false;
    }
    let after_by = |name: &str| {
        let count = name.chars().count();
        (1..=60).contains(&count)
    };
    if let Some(name) = body.strip_prefix("by ") {
        return after_by(name);
    }
    let lead = body.strip_prefix("a ").or_else(|| body.strip_prefix("an "));
    let Some(lead) = lead else {
        return false;
    };
    match lead.find(" by ") {
        Some(at) => lead[..at].chars().count() <= 60 && after_by(&lead[at + 4..]),
        None => false,
    }
}

fn is_block_start(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with('#')
        || line.starts_with("- ")
        || line.starts_with("* ")
        || line.starts_with('|')
        || line.starts_with('>')
        || line.starts_with("```")
}

/// Split a guide into its body and the two lines the page header already
/// says: a leading `#` title and a short byline paragraph after it.
pub fn guide_outline(markdown: &str) -> GuideOutline {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut at = 0;
    let skip_blank = |at: &mut usize| {
        while *at < lines.len() && lines[*at].trim().is_empty() {
            *at += 1;
        }
    };
    skip_blank(&mut at);
    if at < lines.len() {
        let line = lines[at].trim_start();
        if line.starts_with("# ") || line == "#" {
            at += 1;
            skip_blank(&mut at);
        }
    }
    let mut source = None;
    let start = at;
    let mut end = at;
    while end < lines.len()
        && !lines[end].trim().is_empty()
        && !(end > at && is_block_start(lines[end]))
    {
        end += 1;
    }
    if end > start && !is_block_start(lines[start]) {
        let text = lines[start..end]
            .iter()
            .map(|line| line.trim())
            .collect::<Vec<_>>()
            .join(" ");
        if text.chars().count() < 240 {
            let lower = text.to_lowercase();
            match first_link(&text) {
                Some(link) if lower.starts_with("by ") || text.starts_with('[') => {
                    source = Some(link);
                    at = end;
                }
                None if byline_only(&text) => at = end,
                _ => {}
            }
        }
    }
    let body = lines[at..]
        .iter()
        .filter_map(|line| tidy_line(line))
        .collect::<Vec<_>>()
        .join("\n");
    GuideOutline {
        body: body.trim().to_string(),
        source,
    }
}

/// A line with the wiki's attribute blocks removed: a `{.tabset}` heading is
/// one the wiki never shows, and `{.align-right}` after a picture is layout
/// plain Markdown would print.
fn tidy_line(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') && trimmed.trim_end().ends_with('}') && trimmed.contains(".tabset")
    {
        return None;
    }
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find("{.") {
        let tail = &rest[open..];
        match tail.find('}') {
            Some(close) if close < 80 && !tail[..close].contains(char::is_whitespace) => {
                out.push_str(&rest[..open]);
                rest = &tail[close + 1..];
            }
            _ => {
                out.push_str(&rest[..open + 2]);
                rest = &tail[2..];
            }
        }
    }
    out.push_str(rest);
    Some(out)
}

/// A guide as the reader lays it out: runs of Markdown, and the videos it
/// cites one per line, which the reader draws as rows that open YouTube at
/// the cited moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuideSegment {
    Markdown(String),
    Video { href: String, label: String },
}

/// A paragraph that is nothing but a link to a YouTube video, or its bare
/// address.
pub fn sole_video(text: &str) -> Option<(String, String)> {
    let text = text.trim();
    if text.contains('\n') {
        return None;
    }
    if let Some(inner) = text.strip_prefix('[') {
        let close = inner.find("](")?;
        let label = &inner[..close];
        let href = inner[close + 2..].strip_suffix(')')?;
        if label.contains(['[', ']']) || href.contains(char::is_whitespace) {
            return None;
        }
        youtube_id(href)?;
        let label = if label == href { "" } else { label };
        return Some((href.to_string(), label.to_string()));
    }
    let bare = text.trim_start_matches('<').trim_end_matches('>');
    if bare.contains(char::is_whitespace) {
        return None;
    }
    https_url(bare)?;
    youtube_id(bare)?;
    Some((bare.to_string(), String::new()))
}

/// Split a guide's body into Markdown runs and video rows. Fenced code is
/// never split.
pub fn guide_segments(body: &str) -> Vec<GuideSegment> {
    let mut segments = Vec::new();
    let mut run: Vec<&str> = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut fenced = false;
    fn flush_paragraph<'a>(
        paragraph: &mut Vec<&'a str>,
        run: &mut Vec<&'a str>,
        segments: &mut Vec<GuideSegment>,
    ) {
        if paragraph.is_empty() {
            return;
        }
        if paragraph.len() == 1 {
            if let Some((href, label)) = sole_video(paragraph[0]) {
                let text = run.join("\n");
                if !text.trim().is_empty() {
                    segments.push(GuideSegment::Markdown(text.trim().to_string()));
                }
                run.clear();
                segments.push(GuideSegment::Video { href, label });
                paragraph.clear();
                return;
            }
        }
        run.append(paragraph);
        run.push("");
    }
    for line in body.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            paragraph.push(line);
            continue;
        }
        if !fenced && line.trim().is_empty() {
            flush_paragraph(&mut paragraph, &mut run, &mut segments);
            continue;
        }
        paragraph.push(line);
    }
    flush_paragraph(&mut paragraph, &mut run, &mut segments);
    let text = run.join("\n");
    if !text.trim().is_empty() {
        segments.push(GuideSegment::Markdown(text.trim().to_string()));
    }
    segments
}

/// One heading listed in the guide reader's contents column (`GuideReader.tsx`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuideSection {
    pub id: usize,
    pub text: String,
    /// `1` for top-level guide sections, `2` for subsections.
    pub depth: u8,
}

/// A rendered chunk of a guide, optionally starting at a contents heading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuideChunk {
    pub section: Option<usize>,
    pub segment: GuideSegment,
}

fn heading_line(line: &str) -> Option<(u8, &str)> {
    let trimmed = line.trim_start();
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &trimmed[hashes..];
    if !rest.starts_with(' ') && !rest.is_empty() {
        return None;
    }
    let title = rest.trim().trim_end_matches('#').trim();
    (!title.is_empty()).then_some(((hashes.min(4)) as u8, title))
}

/// Heading text as the contents list shows it: no HTML tags, no images, no
/// inline link targets or emphasis punctuation (`plainHeading` in `GuideReader.tsx`).
pub fn plain_heading(text: &str) -> String {
    let mut no_tags = String::with_capacity(text.len());
    let mut in_tag = false;
    for ch in text.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => no_tags.push(ch),
            _ => {}
        }
    }
    // Strip `![alt](url)` and turn `[label](url)` into `label`.
    let mut out = String::with_capacity(no_tags.len());
    let mut cursor = 0usize;
    while cursor < no_tags.len() {
        let rest = &no_tags[cursor..];
        if let Some(after_img) = rest.strip_prefix("![") {
            if let Some(close) = after_img.find("](") {
                if let Some(end) = after_img[close + 2..].find(')') {
                    cursor += 2 + close + 2 + end + 1;
                    continue;
                }
            }
        }
        if let Some(after_link) = rest.strip_prefix('[') {
            if let Some(close) = after_link.find("](") {
                if let Some(end) = after_link[close + 2..].find(')') {
                    out.push_str(&after_link[..close]);
                    cursor += 1 + close + 2 + end + 1;
                    continue;
                }
            }
        }
        let ch = rest.chars().next().unwrap();
        if !matches!(ch, '*' | '_' | '`') {
            out.push(ch);
        }
        cursor += ch.len_utf8();
    }
    out.trim().to_owned()
}

/// Split a guide's body into chunks anchored on contents headings, preserving
/// cited video rows and fenced code blocks.
pub fn guide_chunks(body: &str) -> (Vec<GuideChunk>, Vec<GuideSection>) {
    let mut top: Option<u8> = None;
    let mut fenced = false;
    for line in body.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if !fenced {
            if let Some((level, _)) = heading_line(line) {
                top = Some(top.map_or(level, |cur| cur.min(level)));
            }
        }
    }
    let top_level = top.unwrap_or(1);

    let mut chunks = Vec::new();
    let mut sections = Vec::new();
    let mut current_lines: Vec<&str> = Vec::new();
    let mut current_section: Option<usize> = None;
    let mut fenced = false;

    let flush =
        |lines: &mut Vec<&str>, section: &mut Option<usize>, chunks: &mut Vec<GuideChunk>| {
            let text = lines.join("\n");
            lines.clear();
            let trimmed = text.trim();
            let mut pending = section.take();
            if trimmed.is_empty() {
                return;
            }
            for segment in guide_segments(trimmed) {
                chunks.push(GuideChunk {
                    section: pending.take(),
                    segment,
                });
            }
        };

    for line in body.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            current_lines.push(line);
            continue;
        }
        if !fenced {
            if let Some((level, raw_title)) = heading_line(line) {
                if level <= top_level + 1 {
                    let label = plain_heading(raw_title);
                    if !label.is_empty() {
                        flush(&mut current_lines, &mut current_section, &mut chunks);
                        let id = sections.len();
                        sections.push(GuideSection {
                            id,
                            text: label,
                            depth: if level == top_level { 1 } else { 2 },
                        });
                        current_section = Some(id);
                    }
                }
            }
        }
        current_lines.push(line);
    }
    flush(&mut current_lines, &mut current_section, &mut chunks);
    (chunks, sections)
}

// ---------------------------------------------------------------------------
// Forms
// ---------------------------------------------------------------------------

/// A rating field as typed: empty, a whole number, or something else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RatingInput {
    Empty,
    Value(i64),
    Invalid,
}

/// A rating as people write it: `1200`, `1,200`, `1 200` or `1200+`.
pub fn parse_rating(text: &str) -> RatingInput {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return RatingInput::Empty;
    }
    let digits: String = trimmed
        .strip_suffix('+')
        .unwrap_or(trimmed)
        .chars()
        .filter(|c| !matches!(c, ',' | '.' | '\'') && !c.is_whitespace())
        .collect();
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return RatingInput::Invalid;
    }
    match digits.parse::<i64>() {
        Ok(value) if value <= 9_007_199_254_740_991 => RatingInput::Value(value),
        _ => RatingInput::Invalid,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RatingProblem {
    MinInvalid,
    MaxInvalid,
    Order,
}

impl RatingProblem {
    pub fn key(self) -> &'static str {
        match self {
            RatingProblem::MinInvalid => "training.contribute.ratingProblem.minInvalid",
            RatingProblem::MaxInvalid => "training.contribute.ratingProblem.maxInvalid",
            RatingProblem::Order => "training.contribute.ratingProblem.order",
        }
    }
}

pub fn rating_problem(min: &str, max: &str) -> Option<RatingProblem> {
    let (min, max) = (parse_rating(min), parse_rating(max));
    match (min, max) {
        (RatingInput::Invalid, _) => Some(RatingProblem::MinInvalid),
        (_, RatingInput::Invalid) => Some(RatingProblem::MaxInvalid),
        (RatingInput::Value(min), RatingInput::Value(max)) if min > max => {
            Some(RatingProblem::Order)
        }
        _ => None,
    }
}

/// The rating fields written the way the service reads them.
pub fn normalise_ratings(mut draft: ContributionDraft) -> ContributionDraft {
    let write = |text: &str| match parse_rating(text) {
        RatingInput::Value(value) => value.to_string(),
        RatingInput::Empty => String::new(),
        RatingInput::Invalid => text.to_string(),
    };
    draft.rating_min = write(&draft.rating_min);
    draft.rating_max = write(&draft.rating_max);
    draft
}

pub fn split_maps(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|map| !map.is_empty())
        .map(str::to_string)
        .collect()
}

/// The replay a review names, however it was given.
pub fn replay_reference(draft: &ReviewRequestDraft) -> String {
    if !draft.replay_link.trim().is_empty() {
        return draft.replay_link.clone();
    }
    if let Some(id) = draft.replay_id {
        return format!("#{id}");
    }
    draft.replay_file.clone()
}

/// The draft with the replay retyped by hand: whatever the field holds is the
/// link, and what the client had filled in is dropped.
pub fn with_replay(mut draft: ReviewRequestDraft, value: &str) -> ReviewRequestDraft {
    draft.replay_link = value.to_string();
    draft.replay_file.clear();
    draft.replay_id = None;
    draft
}

// ---------------------------------------------------------------------------
// Lessons and the queue
// ---------------------------------------------------------------------------

/// A run's length the way a game clock reads.
pub fn lesson_time(seconds: i32) -> String {
    let whole = seconds.max(0);
    format!("{}:{:02}", whole / 60, whole % 60)
}

/// The launch state, when it belongs to this lesson.
pub fn launch_for<'a>(launch: &'a LessonLaunch, resource_id: &str) -> Option<&'a LessonLaunch> {
    let owner = match launch {
        LessonLaunch::Idle => return None,
        LessonLaunch::Preparing { resource_id, .. }
        | LessonLaunch::Playing { resource_id }
        | LessonLaunch::Failed { resource_id, .. }
        | LessonLaunch::Finished { resource_id, .. } => resource_id,
    };
    (owner == resource_id).then_some(launch)
}

/// Whether any lesson is being prepared or played, which holds every start.
pub fn lesson_busy(launch: &LessonLaunch) -> bool {
    matches!(
        launch,
        LessonLaunch::Preparing { .. } | LessonLaunch::Playing { .. }
    )
}

/// A failed write, while the submission it concerns is still listed.
pub fn write_failure(state: &GuidesState) -> Option<(i32, String)> {
    match &state.write {
        GuidesWrite::Failed { number, reason }
            if state.submissions.iter().any(|row| row.number == *number) =>
        {
            Some((*number, reason.clone()))
        }
        _ => None,
    }
}

/// The verdict just given, which outlives the row it removed: `true` for
/// accepted.
pub fn settled_notice(state: &GuidesState) -> Option<(bool, i32)> {
    match state.write {
        GuidesWrite::Accepted { number } => Some((true, number)),
        GuidesWrite::Rejected { number } => Some((false, number)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::state::guides::GuideSubmission;

    fn resource(id: &str, title: &str) -> TrainingResource {
        TrainingResource {
            id: id.into(),
            title: title.into(),
            ..Default::default()
        }
    }

    #[test]
    fn video_start_reads_every_shape_people_type() {
        assert_eq!(video_start("https://youtu.be/abc?t=95"), 95);
        assert_eq!(video_start("https://youtu.be/abc?t=95s"), 95);
        assert_eq!(video_start("https://youtu.be/abc?t=1m35s"), 95);
        assert_eq!(video_start("https://youtu.be/abc?t=1h01m7s"), 3667);
        assert_eq!(video_start("https://youtu.be/abc?t=21m00"), 1260);
        assert_eq!(
            video_start("https://www.youtube.com/watch?v=x&start=30"),
            30
        );
        assert_eq!(video_start("https://youtu.be/abc"), 0);
        assert_eq!(clock(65), "1:05");
        assert_eq!(clock(3667), "1:01:07");
    }

    #[test]
    fn videos_open_on_youtube_at_their_start() {
        let url = "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL_ab-1&t=1m5s";
        assert_eq!(youtube_id(url).as_deref(), Some("dQw4w9WgXcQ"));
        assert_eq!(playlist_id(url).as_deref(), Some("PL_ab-1"));
        assert_eq!(
            youtube_watch_url(url).as_deref(),
            Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL_ab-1&t=65s")
        );
        assert_eq!(
            youtube_watch_url("https://youtu.be/dQw4w9WgXcQ").as_deref(),
            Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
        );
        assert_eq!(youtube_watch_url("https://example.com/video"), None);
    }

    #[test]
    fn raw_guides_open_as_the_rendered_page() {
        assert_eq!(
            rendered_page("https://raw.githubusercontent.com/o/r/main/guides/a.md"),
            "https://github.com/o/r/blob/main/guides/a.md"
        );
        assert_eq!(
            rendered_page("https://example.com/x"),
            "https://example.com/x"
        );
        let mut entry = resource("a", "A");
        entry.url = "https://raw.githubusercontent.com/o/r/main/guides/a.md".into();
        let resources = vec![entry];
        assert_eq!(
            entry_for_link(
                &resources,
                "https://github.com/o/r/blob/main/guides/a.md#top"
            )
            .map(|r| r.id.as_str()),
            Some("a")
        );
        assert!(entry_for_link(&resources, "https://example.com").is_none());
        assert_eq!(
            resolve_address("/Play/Guide", Some("https://wiki.faforever.com/en/Home")).as_deref(),
            Some("https://wiki.faforever.com/Play/Guide")
        );
        assert_eq!(resolve_address("javascript:alert(1)", None), None);
        assert_eq!(
            replay_uid_from_link("https://replay.faforever.com/27457062/"),
            Some(27457062)
        );
        assert_eq!(
            replay_uid_from_link("https://replay.faforever.com/abc"),
            None
        );
    }

    #[test]
    fn a_build_order_leads_with_its_map_never_a_video_still() {
        let mut entry = resource("bo", "Arcane");
        entry.kind = TrainingKind::BuildOrder;
        entry.url = "https://youtu.be/dQw4w9WgXcQ".into();
        entry.image_url = "https://img.youtube.com/vi/dQw4w9WgXcQ/mqdefault.jpg".into();
        entry.maps = vec!["Setons Clutch".into()];
        assert!(art_candidates(&entry).is_empty());
        entry.image_url = "https://content.faforever.com/maps/previews/small/setons.png".into();
        assert_eq!(art_candidates(&entry).len(), 1);
        entry.kind = TrainingKind::Video;
        entry.image_url.clear();
        assert_eq!(
            art_candidates(&entry),
            vec!["https://img.youtube.com/vi/dQw4w9WgXcQ/mqdefault.jpg".to_string()]
        );
    }

    #[test]
    fn the_strongest_overlap_explains_a_recommendation() {
        let mut entry = resource("a", "A");
        entry.rating_min = Some(800);
        entry.rating_max = Some(1400);
        entry.game_modes = vec!["1v1".into()];
        entry.maps = vec!["Setons Clutch".into()];
        let mut profile = TrainingProfile {
            rating: Some(1800),
            ..Default::default()
        };
        profile.ratings.insert("1v1".into(), 1200);
        assert_eq!(
            recommendation_reason(&entry, &profile),
            Some(Reason::Rating(1200, Some("1v1".into())))
        );
        profile.ratings.clear();
        profile.maps = vec!["scmp_009".into()];
        assert_eq!(
            recommendation_reason(&entry, &profile),
            Some(Reason::Map("Setons Clutch".into()))
        );
        profile.maps.clear();
        profile.game_modes = vec!["2v2".into(), "1V1".into()];
        assert_eq!(
            recommendation_reason(&entry, &profile),
            Some(Reason::Mode("1v1".into()))
        );
        profile.game_modes.clear();
        assert_eq!(recommendation_reason(&entry, &profile), None);
    }

    #[test]
    fn shelves_group_by_mode_and_keep_the_remainder_last() {
        let mut a = resource("a", "Beta");
        a.game_modes = vec!["custom".into(), "Setons".into()];
        let mut b = resource("b", "Alpha");
        b.game_modes = vec!["1v1".into()];
        b.kind = TrainingKind::Video;
        let mut c = resource("c", "Gamma");
        c.game_modes = vec!["1V1".into()];
        let d = resource("d", "Loose");
        let resources = vec![a, b, c, d];
        let profile = TrainingProfile {
            game_modes: vec!["Setons".into()],
            ..Default::default()
        };
        let shelves = collections_of(
            &resources,
            &[0, 1, 2, 3],
            &profile,
            LibrarySort::ForYou,
            false,
        );
        let keys: Vec<&str> = shelves.iter().map(|shelf| shelf.key.as_str()).collect();
        assert_eq!(keys, ["Setons", "1v1", ""]);
        assert!(shelves[2].remainder);
        let alpha = collections_of(
            &resources,
            &[0, 1, 2, 3],
            &profile,
            LibrarySort::Alpha,
            true,
        );
        let split: Vec<(&str, Option<TrainingKind>, Vec<usize>)> = alpha
            .iter()
            .map(|shelf| (shelf.key.as_str(), shelf.kind, shelf.entries.clone()))
            .collect();
        assert_eq!(
            split,
            [
                ("1v1", Some(TrainingKind::Guide), vec![2]),
                ("1v1", Some(TrainingKind::Video), vec![1]),
                ("Setons", Some(TrainingKind::Guide), vec![0]),
                ("", Some(TrainingKind::Guide), vec![3]),
            ]
        );
        assert_eq!(
            mode_options(&resources),
            ["1v1", "2v2", "3v3", "4v4", "custom", "Setons"]
        );
        assert!(is_queue_mode("4v4") && !is_queue_mode("Setons") && !is_queue_mode("v1"));
    }

    #[test]
    fn a_playlist_and_a_hub_become_series() {
        let video = |id: &str, title: &str| {
            let mut entry = resource(id, title);
            entry.kind = TrainingKind::Video;
            entry.url = format!("https://www.youtube.com/watch?v=dQw4w9WgXc{id}&list=PLx");
            entry
        };
        let mut hub = resource("hub", "Ladder guide");
        hub.related = vec!["p1".into(), "p2".into()];
        let mut p1 = resource("p1", "Ladder guide, part 1: Openers");
        p1.related = vec!["hub".into()];
        let mut p2 = resource("p2", "Ladder guide, part 2: Economy");
        p2.related = vec!["hub".into()];
        let resources = vec![
            video("1", "Casting basics 1"),
            video("2", "Casting basics 2"),
            hub,
            p1,
            p2,
        ];
        let index = series_index(&resources);
        let episodes = index.of("1").unwrap();
        assert!(episodes.episodes);
        assert_eq!(episodes.title, "Casting basics");
        let parts = index.of("p2").unwrap();
        assert_eq!(parts.head(), 2);
        assert_eq!(parts.title, "Ladder guide");
        assert_eq!(part_title(parts, &resources[4].title), "Part 2: Economy");
        assert_eq!(chapter_title(parts, &resources[4].title), "Economy");
        assert_eq!(fold_series(&resources, &[0, 1, 3, 2], &index), [0, 3]);
    }

    #[test]
    fn the_title_and_byline_come_out_of_a_guide() {
        let outline = guide_outline(
            "# Beginner's guide\n\nBy the FAF wiki. [The original](https://wiki.faforever.com/Play/Guide).\n\n## Introduction\n\nWelcome.",
        );
        assert_eq!(
            outline.source.as_deref(),
            Some("https://wiki.faforever.com/Play/Guide")
        );
        assert_eq!(outline.body, "## Introduction\n\nWelcome.");
        let outline = guide_outline("# Arcane\n\nA 1v1 build order by Sladow-Noob.\n\n## Build");
        assert_eq!(outline.source, None);
        assert_eq!(outline.body, "## Build");
        let kept = guide_outline("# Title\n\nAlways scout [first](https://example.com).");
        assert_eq!(kept.body, "Always scout [first](https://example.com).");
        let tabs = guide_outline("## Early game{.tabset}\n### UEF\n![](map.png){.align-right}");
        assert_eq!(tabs.body, "### UEF\n![](map.png)");
    }

    #[test]
    fn cited_videos_become_rows_between_the_text() {
        let body = "Intro.\n\n[Openers](https://youtu.be/dQw4w9WgXcQ?t=95)\n\nAfter.\n\n```\nhttps://youtu.be/dQw4w9WgXcQ\n\n```\n\nhttps://youtu.be/dQw4w9WgXcQ";
        let segments = guide_segments(body);
        assert_eq!(segments.len(), 4);
        assert_eq!(segments[0], GuideSegment::Markdown("Intro.".into()));
        assert_eq!(
            segments[1],
            GuideSegment::Video {
                href: "https://youtu.be/dQw4w9WgXcQ?t=95".into(),
                label: "Openers".into()
            }
        );
        assert!(matches!(&segments[2], GuideSegment::Markdown(text) if text.contains("```")));
        assert!(matches!(&segments[3], GuideSegment::Video { label, .. } if label.is_empty()));
    }

    #[test]
    fn ratings_are_read_the_way_people_write_them() {
        assert_eq!(parse_rating(""), RatingInput::Empty);
        assert_eq!(parse_rating("1,200"), RatingInput::Value(1200));
        assert_eq!(parse_rating("1200+"), RatingInput::Value(1200));
        assert_eq!(parse_rating("12a"), RatingInput::Invalid);
        assert_eq!(rating_problem("1200", "800"), Some(RatingProblem::Order));
        assert_eq!(rating_problem("x", ""), Some(RatingProblem::MinInvalid));
        assert_eq!(rating_problem("", "800"), None);
        let draft = normalise_ratings(ContributionDraft {
            rating_min: " 1 200 ".into(),
            rating_max: "oops".into(),
            ..Default::default()
        });
        assert_eq!(
            (draft.rating_min.as_str(), draft.rating_max.as_str()),
            ("1200", "oops")
        );
        assert_eq!(split_maps(" Seton's, , Gap "), ["Seton's", "Gap"]);
    }

    #[test]
    fn a_retyped_replay_replaces_what_was_filled_in() {
        let draft = ReviewRequestDraft {
            replay_id: Some(42),
            replay_file: "game.fafreplay".into(),
            ..Default::default()
        };
        assert_eq!(replay_reference(&draft), "#42");
        let typed = with_replay(draft, "https://replay.faforever.com/7");
        assert_eq!(typed.replay_id, None);
        assert!(typed.replay_file.is_empty());
        assert_eq!(replay_reference(&typed), "https://replay.faforever.com/7");
    }

    #[test]
    fn lesson_state_belongs_to_its_own_lesson() {
        let launch = LessonLaunch::Preparing {
            resource_id: "a".into(),
            detail: String::new(),
        };
        assert!(launch_for(&launch, "a").is_some());
        assert!(launch_for(&launch, "b").is_none());
        assert!(lesson_busy(&launch));
        assert!(!lesson_busy(&LessonLaunch::Idle));
        assert_eq!(lesson_time(125), "2:05");
        assert_eq!(lesson_time(-3), "0:00");
    }

    #[test]
    fn queue_notices_only_name_what_is_still_listed() {
        let mut state = GuidesState {
            write: GuidesWrite::Failed {
                number: 3,
                reason: "nope".into(),
            },
            ..Default::default()
        };
        assert_eq!(write_failure(&state), None);
        state.submissions.push(GuideSubmission {
            number: 3,
            ..Default::default()
        });
        assert_eq!(write_failure(&state), Some((3, "nope".into())));
        state.write = GuidesWrite::Rejected { number: 3 };
        assert_eq!(settled_notice(&state), Some((false, 3)));
    }

    #[test]
    fn vocabulary_keys_match_the_catalogue() {
        assert_eq!(
            kind_key(TrainingKind::BuildOrder),
            "training.kind.buildOrder"
        );
        assert_eq!(
            kind_plural_key(TrainingKind::Video),
            "training.kindPlural.video"
        );
        assert_eq!(
            topic_hint_key(TrainingTopic::MapControl),
            "training.topicHint.mapControl"
        );
        assert_eq!(kind_color_token(TrainingKind::Lesson), "training-lesson");
        assert_eq!(band(None, Some(1000)), Some(Band::UpTo(1000)));
        assert_eq!(faction_key("Cybran Nation"), Some("factions.cybran"));
        assert!(TrainingTopic::BASICS
            .iter()
            .all(|topic| basic_art(*topic).is_some()));
    }

    #[test]
    fn channels_for_mode_finds_matching_community_entries_sorted() {
        let mut a = resource("a", "Zeta on YouTube");
        a.kind = TrainingKind::Community;
        a.url = "https://youtube.com/@zeta".into();
        a.game_modes = vec!["1V1".into()];
        let mut b = resource("b", "Alpha on YouTube");
        b.kind = TrainingKind::Community;
        b.url = "https://youtube.com/@alpha".into();
        b.game_modes = vec!["1v1".into(), "4v4".into()];
        let mut c = resource("c", "No URL");
        c.kind = TrainingKind::Community;
        c.game_modes = vec!["1v1".into()];
        let mut d = resource("d", "A Guide");
        d.kind = TrainingKind::Guide;
        d.url = "https://example.com".into();
        d.game_modes = vec!["1v1".into()];

        let resources = vec![a, b, c, d];
        assert_eq!(channels_for_mode(&resources, "1v1"), [1, 0]);
        assert_eq!(channels_for_mode(&resources, "4v4"), [1]);
        assert!(channels_for_mode(&resources, "").is_empty());
    }

    #[test]
    fn guide_chunks_extracts_sections_and_plain_headings() {
        let body = "## **Opening**\n\nBuild four mexes.\n\n### [Scouting](https://example.com)\n\nSend a scout.\n\n## Mid game\n\nExpand.\n\n## Late game\n\nFinish.";
        let (chunks, sections) = guide_chunks(body);
        assert_eq!(
            sections,
            [
                GuideSection {
                    id: 0,
                    text: "Opening".into(),
                    depth: 1
                },
                GuideSection {
                    id: 1,
                    text: "Scouting".into(),
                    depth: 2
                },
                GuideSection {
                    id: 2,
                    text: "Mid game".into(),
                    depth: 1
                },
                GuideSection {
                    id: 3,
                    text: "Late game".into(),
                    depth: 1
                },
            ]
        );
        let anchored: Vec<usize> = chunks.iter().filter_map(|c| c.section).collect();
        assert_eq!(anchored, [0, 1, 2, 3]);
    }
}
