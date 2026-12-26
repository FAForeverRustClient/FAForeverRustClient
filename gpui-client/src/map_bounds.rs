//! The part of a map its script lets the game use. A picture of the whole
//! file is black outside it, as in the game's lobby: a port of
//! `playableBoundsFor` in `ui/src/shared/mapPresentation.ts`.
//!
//! Pictures the core makes from the map's own files arrive with the margin
//! already black. Only the vault's need [`clipped`].

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use faf_domain::protocol::map_bounds::PlayableBounds;
use faf_domain::state::maps::{base_folder_name, InstalledMap};
use faf_domain::state::training::OFFICIAL_MAPS;

/// `[x0, z0, x1, z1]` as shares of the square preview.
pub(crate) type Bounds = [f32; 4];

/// A map name as the folder it stands for: a scenario path or an archive
/// name is reduced to it, in lower case.
pub(crate) fn normalized_folder(name: &str) -> String {
    let mut parts = name
        .trim()
        .rsplit(['/', '\\'])
        .filter(|part| !part.is_empty());
    let last = parts.next().unwrap_or_default().to_lowercase();
    if let Some(stem) = last.strip_suffix("_scenario.lua") {
        return parts
            .next()
            .map(str::to_lowercase)
            .unwrap_or_else(|| stem.to_owned());
    }
    last.strip_suffix(".zip")
        .or_else(|| last.strip_suffix(".fafmap"))
        .map(str::to_owned)
        .unwrap_or(last)
}

/// The version a vault folder carries: `scmp_009.v0004` is 4.
pub(crate) fn folder_version(folder: &str) -> Option<u32> {
    let folder = normalized_folder(folder);
    let (_, version) = folder.rsplit_once(".v")?;
    version.parse().ok()
}

/// The base-game map a folder or display name refers to.
pub(crate) fn official_map(name: &str) -> Option<(&'static str, &'static str)> {
    let folder = base_folder_name(&normalized_folder(name));
    OFFICIAL_MAPS
        .into_iter()
        .find(|&(key, label)| key == folder || label.eq_ignore_ascii_case(name.trim()))
}

/// What the client knows of a base-game map without the game's files.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct OfficialMap {
    pub max_players: i32,
    pub width: i32,
    pub height: i32,
    pub bounds: Option<Bounds>,
}

/// Read from the catalogue the web client uses. An entry is on one line or
/// spread over several.
pub(crate) fn official_details(folder: &str) -> Option<OfficialMap> {
    static CATALOGUE: OnceLock<HashMap<&'static str, OfficialMap>> = OnceLock::new();
    CATALOGUE
        .get_or_init(|| {
            let source = include_str!("../../ui/src/shared/mapPresentation.ts");
            let list = source
                .split_once("OFFICIAL_BASE_MAPS: OfficialMapInfo[] = [")
                .and_then(|(_, rest)| rest.split_once("\n];"))
                .map_or("", |(list, _)| list);
            list.split("folderName: \"")
                .skip(1)
                .filter_map(|entry| {
                    let (folder, fields) = entry.split_once('"')?;
                    let field = |key| {
                        fields
                            .split_once(key)?
                            .1
                            .split([',', '}'])
                            .next()?
                            .trim()
                            .parse::<i32>()
                            .ok()
                    };
                    let (width, height) = (field("width:")?, field("height:")?);
                    let bounds = || {
                        PlayableBounds {
                            x0: field("x0:")?,
                            z0: field("z0:")?,
                            x1: field("x1:")?,
                            z1: field("z1:")?,
                        }
                        .normalized(width as f32, height as f32)
                    };
                    let map = OfficialMap {
                        max_players: field("maxPlayers:")?,
                        width,
                        height,
                        bounds: bounds(),
                    };
                    Some((folder, map))
                })
                .collect()
        })
        .get(folder)
        .copied()
}

/// The installed maps by every name one can go by. A map that is installed
/// but not restricted is in it too: its newest version decides for a name
/// without one.
#[derive(Default)]
struct Lookup {
    folders: HashMap<String, Option<Bounds>>,
    bases: HashMap<String, (u32, Option<Bounds>)>,
    names: HashMap<String, (u32, Option<Bounds>)>,
}

impl Lookup {
    fn build(installed: &[InstalledMap]) -> Self {
        let mut lookup = Self::default();
        for map in installed {
            let bounds = map
                .playable_bounds
                .and_then(|area| area.normalized(map.width as f32, map.height as f32));
            let folder = normalized_folder(&map.folder_name);
            let version = folder_version(&folder).unwrap_or(0);
            let newest = |known: &mut HashMap<String, (u32, Option<Bounds>)>, name: String| {
                if known.get(&name).is_none_or(|(held, _)| version > *held) {
                    known.insert(name, (version, bounds));
                }
            };
            newest(&mut lookup.bases, base_folder_name(&folder));
            let name = map.display_name.trim().to_lowercase();
            if !name.is_empty() {
                newest(&mut lookup.names, name);
            }
            lookup.folders.entry(folder).or_insert(bounds);
        }
        lookup
    }

    fn find(&self, map: &str) -> Option<Bounds> {
        let folder = normalized_folder(map);
        if folder.is_empty() {
            return None;
        }
        let versioned = folder_version(&folder).is_some_and(|version| version > 0);
        if !versioned {
            if let Some((official, _)) = official_map(map) {
                return official_details(official)?.bounds;
            }
        }
        if let Some(bounds) = self.folders.get(&folder) {
            return *bounds;
        }
        if versioned {
            return None;
        }
        self.bases
            .get(&base_folder_name(&folder))
            .or_else(|| self.names.get(&map.trim().to_lowercase()))
            .and_then(|(_, bounds)| *bounds)
    }
}

// Views ask for every card of every frame, all on one thread.
thread_local! {
    static LOOKUP: RefCell<Option<Lookup>> = const { RefCell::new(None) };
}

/// The installed maps may have changed: read them again when next asked.
pub(crate) fn invalidate() {
    LOOKUP.with(|lookup| lookup.take());
}

/// The playable part of `map` (a folder, a scenario path or a display name),
/// or `None` when all of it is, or nobody can say.
pub(crate) fn playable(map: &str, installed: &[InstalledMap]) -> Option<Bounds> {
    LOOKUP.with(|lookup| {
        lookup
            .borrow_mut()
            .get_or_insert_with(|| Lookup::build(installed))
            .find(map)
    })
}

/// A picture of `map` by address, black outside the playable part.
pub(crate) fn clipped(url: String, map: &str, installed: &[InstalledMap]) -> String {
    match playable(map, installed) {
        Some(bounds) => crate::http::pictures::masked(&url, bounds),
        None => url,
    }
}

const PREVIEWS: &str = "https://content.faforever.com/maps/previews/";

/// The folder an address of the preview service is for, or `None` for any
/// other picture.
pub(crate) fn map_of_preview(url: &str) -> Option<String> {
    let start = url.get(..PREVIEWS.len())?;
    if !start.eq_ignore_ascii_case(PREVIEWS) {
        return None;
    }
    let url = reqwest::Url::parse(url).ok()?;
    let file = url.path_segments()?.nth(3)?;
    let (folder, kind) = file.rsplit_once('.')?;
    matches!(
        kind.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp"
    )
    .then(|| decoded(folder))
}

/// `%20` and its like, as the address of a folder with a space carries them.
fn decoded(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        let escaped = (byte == b'%')
            .then(|| after.get(..2))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        bytes.push(escaped.unwrap_or(byte));
        rest = if escaped.is_some() {
            &after[2..]
        } else {
            after
        };
    }
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(folder: &str, name: &str, area: Option<[i32; 4]>) -> InstalledMap {
        InstalledMap {
            folder_name: folder.into(),
            display_name: name.into(),
            max_players: 2,
            width: 512,
            height: 512,
            version: None,
            description: None,
            installed_at: None,
            map_type: None,
            playable_bounds: area.map(|[x0, z0, x1, z1]| PlayableBounds { x0, z0, x1, z1 }),
        }
    }

    #[test]
    fn base_game_maps_need_no_files() {
        let none = Lookup::build(&[]);
        let isis = Some([4. / 512., 120. / 512., 508. / 512., 396. / 512.]);
        assert_eq!(none.find("SCMP_015"), isis);
        assert_eq!(none.find("Fields Of Isis"), isis);
        assert_eq!(
            none.find("/maps/scmp_015/scmp_015_scenario.lua"),
            isis,
            "the path a game names"
        );
        assert_eq!(none.find("scmp_009"), None);
        // A vault upload of that folder is another map.
        assert_eq!(none.find("scmp_015.v0002"), None);
        assert_eq!(none.find("  "), None);
    }

    #[test]
    fn installed_maps_go_by_folder_then_newest_version_then_name() {
        let half = Some([128, 128, 384, 384]);
        let lookup = Lookup::build(&[
            map("desolation.v0002", "Desolation", half),
            map("desolation.v0010", "Desolation", None),
            map("strife.v0001", "Strife of Titan", None),
            map("strife.v0003", "Strife of Titan", half),
        ]);
        let shares = Some([0.25, 0.25, 0.75, 0.75]);
        assert_eq!(lookup.find("Desolation.v0002"), shares);
        assert_eq!(lookup.find("desolation"), None, "version 10 is newer");
        assert_eq!(lookup.find("strife"), shares);
        assert_eq!(lookup.find("Strife of Titan"), shares);
        assert_eq!(lookup.find("strife.v0002"), None, "not installed");
    }

    #[test]
    fn preview_addresses_name_their_map() {
        let of = |url: &str| map_of_preview(url);
        assert_eq!(
            of("https://content.faforever.com/maps/previews/small/dual%20gap.v0001.png").as_deref(),
            Some("dual gap.v0001")
        );
        assert_eq!(
            of("https://content.faforever.com/maps/previews/large/scmp_015.png?x=1").as_deref(),
            Some("scmp_015")
        );
        assert_eq!(of("https://example.org/maps/previews/small/a.png"), None);
        assert_eq!(of("https://content.faforever.com/maps/a.zip"), None);
    }
}
