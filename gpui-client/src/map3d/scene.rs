//! What the core hands over for one map (`scene.ts`), and the order in which
//! its files are read: what the ground needs first, then the details, while
//! the map is already on the screen.

use std::collections::HashSet;
use std::sync::mpsc::SyncSender;

use faf_app::infra::map_scene;
use faf_domain::native::MapScene;

use super::assets::{key_of, Asset};
use super::files::{parse_dds, parse_scm};
use super::gl::Wrap;
use super::{border, decals, ground, props, sky};

const FILES_PER_CALL: usize = 24;
const MISSING: u32 = u32::MAX;
/// The words of a prop: the number of its model, its place, its three axes
/// and its scale.
pub const PROP_WORDS: usize = 16;

pub struct SceneData {
    /// `PROP_WORDS` words for each prop.
    pub props: Vec<u32>,
    /// `(width + 1) * (height + 1)`, row by row.
    pub heights: Vec<u16>,
    /// DDS files.
    pub mask_low: Vec<u8>,
    pub mask_high: Vec<u8>,
    pub foam: Vec<u8>,
    pub flatness: Vec<u8>,
}

/// What the reader sends to the render thread, in this order.
pub enum Loaded {
    Scene(Box<(MapScene, SceneData)>),
    Assets(Vec<(String, Asset)>),
    /// Everything the ground needs is there.
    Ground,
    /// So are the decals and props.
    Everything,
    Failed(String),
}

/// The blocks of an answer that begins with `count` lengths.
fn unpack(answer: &[u8], count: usize) -> Result<Vec<Option<&[u8]>>, String> {
    let short = || "the map's files were cut short".to_owned();
    let mut at = count * 4;
    (0..count)
        .map(|i| {
            let word = answer.get(i * 4..i * 4 + 4).ok_or_else(short)?;
            let length = u32::from_le_bytes([word[0], word[1], word[2], word[3]]);
            if length == MISSING {
                return Ok(None);
            }
            let length = length as usize;
            let block = answer.get(at..at + length).ok_or_else(short)?;
            at += length.next_multiple_of(4);
            Ok(Some(block))
        })
        .collect()
}

fn read_data(folder: &str) -> Result<SceneData, String> {
    let answer = map_scene::map_scene_data(folder)?;
    let blocks = unpack(&answer, 6)?;
    let block = |i: usize| blocks[i].unwrap_or_default();
    Ok(SceneData {
        props: block(0)
            .as_chunks()
            .0
            .iter()
            .map(|word| u32::from_le_bytes(*word))
            .collect(),
        heights: block(1)
            .as_chunks()
            .0
            .iter()
            .map(|word| u16::from_le_bytes(*word))
            .collect(),
        mask_low: block(2).to_vec(),
        mask_high: block(3).to_vec(),
        foam: block(4).to_vec(),
        flatness: block(5).to_vec(),
    })
}

/// Read `folder` for the render thread, until it no longer listens.
pub fn read(folder: &str, game_path: &str, to: &SyncSender<Loaded>) {
    if let Err(Some(reason)) = read_all(folder, game_path, to) {
        let _ = to.send(Loaded::Failed(reason));
    }
}

/// `Err(None)`: nobody waits for the map any more.
fn read_all(folder: &str, game_path: &str, to: &SyncSender<Loaded>) -> Result<(), Option<String>> {
    let send = |loaded| to.send(loaded).map_err(|_| None);
    let scene = map_scene::map_scene(folder, game_path).map_err(Some)?;
    let data = read_data(folder).map_err(Some)?;

    let water = &scene.water;
    let sky = sky::texture_paths(&scene);
    let mut early = vec![
        water.ramp.clone(),
        decals::DECAL_MASK.into(),
        props::BRDF_LOOKUP.into(),
    ];
    early.extend(sky.clamped);
    let mut ground = ground::Ground::texture_paths(&scene);
    ground.extend(sky.repeated);
    ground.push(water.cube.clone());
    ground.extend(water.waves.iter().map(|wave| wave.texture.clone()));
    ground.extend(
        scene
            .environment_cubes
            .iter()
            .map(|cube| cube.texture.clone()),
    );
    let details = [
        (border::texture_paths(&scene), Wrap::Repeat),
        (decals::texture_paths(&scene), Wrap::Clamp),
        (props::texture_paths(&scene), Wrap::Repeat),
    ];

    send(Loaded::Scene(Box::new((scene, data))))?;
    let mut asked = HashSet::new();
    let mut load = |paths: Vec<String>, wrap: Wrap| -> Result<(), Option<String>> {
        let wanted: Vec<String> = paths
            .iter()
            .filter(|path| !path.is_empty())
            .map(|path| key_of(path))
            .filter(|path| asked.insert(path.clone()))
            .collect();
        for batch in wanted.chunks(FILES_PER_CALL) {
            let answer = map_scene::map_scene_assets(batch, game_path).map_err(Some)?;
            let files = unpack(&answer, batch.len()).map_err(Some)?;
            let assets = batch
                .iter()
                .zip(files)
                .filter_map(|(path, file)| {
                    let asset = if path.ends_with(".scm") {
                        Asset::Mesh(parse_scm(file?)?)
                    } else {
                        Asset::Picture(parse_dds(file?)?, wrap)
                    };
                    Some((path.clone(), asset))
                })
                .collect();
            send(Loaded::Assets(assets))?;
        }
        Ok(())
    };
    load(early, Wrap::Clamp)?;
    load(ground, Wrap::Repeat)?;
    send(Loaded::Ground)?;
    for (paths, wrap) in details {
        load(paths, wrap)?;
    }
    send(Loaded::Everything)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_taken_apart_and_a_short_one_refused() {
        let mut answer = Vec::new();
        for length in [3, MISSING, 1] {
            answer.extend(length.to_le_bytes());
        }
        answer.extend([1, 2, 3, 0, 9, 0, 0, 0]);
        let blocks = unpack(&answer, 3).unwrap();
        assert_eq!(blocks, [Some(&[1, 2, 3][..]), None, Some(&[9][..])]);
        assert!(unpack(&answer[..14], 3).is_err());
    }
}
