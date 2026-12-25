//! The unit database, read out of the installed game: `units.nx2` for the
//! units, `projectiles.nx2` for what they fire, and `lua.nx2` for the game's
//! constants. Nothing is downloaded, and nothing is written: reading it all
//! takes a moment, once per session and again after a game update.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use faf_domain::protocol::blueprint::parse_blueprint;
use faf_domain::protocol::unit_database::constants::ConstantSources;
use faf_domain::protocol::unit_database::projectiles::{projectile_key, Projectile};
use faf_domain::protocol::unit_database::{read_unit, GameConstants, UnitDatabase};

/// The largest file read is the game's `Unit.lua`, about 200 KB.
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;

type Stamp = Vec<(PathBuf, u64, Option<SystemTime>)>;

static READ: Mutex<Option<(Stamp, Arc<UnitDatabase>)>> = Mutex::new(None);

/// Every unit of the game `game_path` belongs to. Blocks while it reads the
/// archives, so call it off the interface thread.
pub fn unit_database(game_path: &str) -> Result<Arc<UnitDatabase>, String> {
    let folder = super::unit_icons::install_dir_of(game_path)
        .map(|dir| dir.join("gamedata"))
        .filter(|dir| dir.join("units.nx2").is_file())
        .ok_or("the game files are not installed yet")?;
    // Held while reading, so a second request waits for the first's answer.
    let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
    let stamp = stamp(&folder);
    if let Some((own, database)) = read.as_ref() {
        if *own == stamp {
            return Ok(database.clone());
        }
    }
    let database = Arc::new(read_folder(&folder)?);
    *read = Some((stamp, database.clone()));
    Ok(database)
}

fn stamp(folder: &Path) -> Stamp {
    ["units.nx2", "projectiles.nx2", "lua.nx2"]
        .into_iter()
        .map(|name| {
            let path = folder.join(name);
            let details = std::fs::metadata(&path).ok();
            (
                path,
                details.as_ref().map_or(0, std::fs::Metadata::len),
                details.and_then(|details| details.modified().ok()),
            )
        })
        .collect()
}

/// A game archive and where each of its files is, by lower-case path.
struct Archive {
    zip: zip::ZipArchive<BufReader<File>>,
    files: HashMap<String, usize>,
}

impl Archive {
    fn open(path: &Path) -> Result<Self, String> {
        let file =
            File::open(path).map_err(|e| format!("could not open {}: {e}", path.display()))?;
        let zip = zip::ZipArchive::new(BufReader::new(file))
            .map_err(|e| format!("could not read {}: {e}", path.display()))?;
        let files = (0..zip.len())
            .filter_map(|index| {
                let name = zip.name_for_index(index)?.ok()?;
                Some((plain_path(&name), index))
            })
            .collect();
        Ok(Self { zip, files })
    }

    fn text(&mut self, path: &str) -> Option<String> {
        let entry = self.zip.by_index(*self.files.get(path)?).ok()?;
        if entry.size() > MAX_FILE_BYTES {
            return None;
        }
        let mut bytes = Vec::new();
        entry
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return None;
        }
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// The paths that end in `suffix`, in the order of their names.
    fn ending_in(&self, suffix: &str) -> Vec<String> {
        let mut paths: Vec<String> = self
            .files
            .keys()
            .filter(|path| path.ends_with(suffix))
            .cloned()
            .collect();
        paths.sort_unstable();
        paths
    }
}

fn plain_path(path: &str) -> String {
    path.replace('\\', "/")
        .trim_start_matches('/')
        .to_ascii_lowercase()
}

fn read_folder(folder: &Path) -> Result<UnitDatabase, String> {
    // Without its projectiles or constants the page still has the units, with
    // the game's usual constants.
    let (constants, projectiles) = std::thread::scope(|scope| {
        let constants = scope.spawn(|| read_constants(&folder.join("lua.nx2")));
        let projectiles = read_projectiles(folder);
        (constants.join().unwrap_or_default(), projectiles)
    });
    let mut archive = Archive::open(&folder.join("units.nx2"))?;
    let mut units = Vec::new();
    for path in archive.ending_in("_unit.bp") {
        let Some(source) = archive.text(&path) else {
            continue;
        };
        let Some(id) = path
            .rsplit('/')
            .next()
            .and_then(|file| file.strip_suffix("_unit.bp"))
        else {
            continue;
        };
        let blueprint = match parse_blueprint(&source) {
            Ok(blueprint) => blueprint,
            Err(error) => {
                tracing::warn!(%path, %error, "a unit blueprint could not be read");
                continue;
            }
        };
        let script = source
            .contains("DeathStun")
            .then(|| archive.text(&path.replace("_unit.bp", "_script.lua")))
            .flatten();
        units.extend(read_unit(id, &blueprint, script.as_deref(), &projectiles));
    }
    if units.is_empty() {
        return Err("the game files hold no units".into());
    }
    Ok(UnitDatabase { constants, units })
}

fn read_constants(archive: &Path) -> GameConstants {
    let mut archive = match Archive::open(archive) {
        Ok(archive) => archive,
        Err(error) => {
            tracing::warn!(%error, "the game's constants could not be read");
            return GameConstants::default();
        }
    };
    let mut text = |path: &str| archive.text(path).unwrap_or_default();
    GameConstants::read(&ConstantSources {
        version: text("lua/version.lua"),
        shield: text("lua/shield.lua"),
        overcharge: text("lua/shared/overcharge.lua"),
        blueprints: text("lua/system/blueprints-units.lua"),
        components: text("lua/defaultcomponents.lua"),
        unit: text("lua/sim/unit.lua"),
    })
}

fn read_projectiles(folder: &Path) -> HashMap<String, Projectile> {
    let mut archive = match Archive::open(&folder.join("projectiles.nx2")) {
        Ok(archive) => archive,
        Err(error) => {
            tracing::warn!(%error, "the projectiles could not be read");
            return HashMap::new();
        }
    };
    let mut projectiles = HashMap::new();
    for path in archive.ending_in("_proj.bp") {
        let (Some(key), Some(source)) = (projectile_key(&path), archive.text(&path)) else {
            continue;
        };
        let Ok(blueprint) = parse_blueprint(&source) else {
            continue;
        };
        let mut projectile = Projectile::read(&blueprint);
        if let Some(script) = archive.text(&path.replace("_proj.bp", "_script.lua")) {
            // Two scripts of the game point into `effects.nx2`; it is opened
            // only for those.
            projectile.read_script(&script, &|wanted| {
                let wanted = plain_path(wanted);
                let name = wanted.split('/').next()?;
                Archive::open(&folder.join(format!("{name}.nx2")))
                    .ok()?
                    .text(&wanted)
            });
        }
        projectiles.insert(key, projectile);
    }
    projectiles
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn archive(folder: &Path, name: &str, files: &[(&str, &str)]) {
        let mut zip = zip::ZipWriter::new(File::create(folder.join(name)).unwrap());
        for (path, text) in files {
            zip.start_file(*path, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn reads_units_with_their_projectiles_and_constants() {
        let install = tempfile::tempdir().unwrap();
        let folder = install.path().join("gamedata");
        std::fs::create_dir(&folder).unwrap();
        archive(
            &folder,
            "units.nx2",
            &[(
                "units/UEL0103/UEL0103_unit.bp",
                r#"UnitBlueprint {
                    Categories = { "MOBILE", "LAND", "TECH1" },
                    Description = "<LOC x>Mobile Light Artillery",
                    General = { FactionName = "UEF", UnitName = "<LOC y>Lobo" },
                    Defense = { Health = 205 },
                    Weapon = { {
                        Damage = 10, RateOfFire = 1, WeaponCategory = "Artillery",
                        ProjectileId = "/projectiles/Shell01/Shell01_proj.bp",
                        RackBones = { { MuzzleBones = { "Muzzle" } } },
                    } },
                }"#,
            )],
        );
        archive(
            &folder,
            "projectiles.nx2",
            &[(
                "projectiles/Shell01/Shell01_proj.bp",
                "ProjectileBlueprint { Physics = { Fragments = 4 } }",
            )],
        );
        archive(
            &folder,
            "lua.nx2",
            &[("lua/version.lua", "local Version = '3841' ---@type string")],
        );
        let game = install.path().join("bin").join("ForgedAlliance.exe");
        let database = unit_database(&game.to_string_lossy()).unwrap();
        assert_eq!(database.constants.version, "3841");
        let unit = database.unit("UEL0103").unwrap();
        assert_eq!(unit.full_name(), "Lobo: T1 Mobile Light Artillery");
        assert_eq!(unit.weapons[0].weapons[0].dps, Some(40.0));
    }

    #[test]
    fn says_so_without_an_installed_game() {
        assert!(unit_database("").is_err());
    }
}
