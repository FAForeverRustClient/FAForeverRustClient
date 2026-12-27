use super::{LocalFilters, LocalReplay, LocalReplayStatus, MapIndex};
use faf_domain::state::replays::{LocalReplayPlayer, LocalReplayTeam};
use faf_domain::state::SocialPreferences;
use std::{hint::black_box, time::Instant};

fn replay(i: u32) -> LocalReplay {
    let players = (0..8)
        .map(|slot| LocalReplayPlayer {
            name: if slot == 7 && i % 10 == 3 {
                "[TEAM]StormLord".into()
            } else {
                format!("User_{i:05}_{slot}")
            },
            faction: None,
            rating: None,
            ai: false,
            country: None,
            start_spot: Some(slot + 1),
        })
        .collect();
    LocalReplay {
        path: format!("archive/{i}.fafreplay"),
        file_name: format!("{i}.fafreplay"),
        uid: Some(i as i32 + 1),
        map: "test".into(),
        title: format!("Match {}", i % 97),
        mod_name: "faf".into(),
        recorder: String::new(),
        start_time: None,
        duration_seconds: None,
        modified_time: 1_760_000_000 - i * 7200,
        file_size_bytes: 0,
        num_players: 8,
        teams: vec![LocalReplayTeam {
            team: "2".into(),
            players,
        }],
        average_rating: None,
        sim_mods: vec![],
        status: LocalReplayStatus::Complete,
        watchable: true,
        game_version: None,
    }
}

#[test]
#[ignore = "timed local replay queries over 10,000 synthetic games"]
fn benchmark_local_replay_search() {
    let rows: Vec<_> = (0..10_000).map(replay).collect();
    let maps = MapIndex::default();
    let social = SocialPreferences::default();
    for (case, name, after, sort) in [
        ("default", "", "", 0),
        ("partial", "sToRm", "", 0),
        ("date", "", "2025-01-01", 0),
        ("combined", "sToRm", "2025-01-01", 0),
        ("title_sort", "", "", 1),
    ] {
        let mut filter = LocalFilters {
            sort,
            ..Default::default()
        };
        filter.query.exact_player = false;
        filter.query.player = name.into();
        filter.query.after = after.into();
        let mut expected: Vec<_> = (0..rows.len())
            .filter(|&i| {
                (name.is_empty() || i % 10 == 3)
                    && (after.is_empty() || rows[i].modified_time >= 1_735_689_600)
            })
            .collect();
        if sort == 1 {
            expected.sort_by(|&a, &b| rows[b].title.cmp(&rows[a].title));
        }
        for round in 0..=30 {
            let start = Instant::now();
            let result = black_box(filter.indices(black_box(&rows), &maps, &social));
            let us = start.elapsed().as_micros();
            assert_eq!(result, expected, "{case}");
            println!("search {case} {round} {us}");
        }
    }
}
