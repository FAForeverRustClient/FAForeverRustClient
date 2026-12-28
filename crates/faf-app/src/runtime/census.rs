//! How big the authoritative state is, slice by slice, written to the client
//! log now and then.
//!
//! Debug builds and release builds launched with `FAF_STATE_CENSUS=1` measure
//! the serialised size of each slice of [`faf_domain::AppState`] after two
//! minutes and every half hour thereafter to track growth over a session.
//!
//! The state is cloned under the read lock and measured outside it, so a
//! writer waits for one copy, not for the serialising.

use std::time::Duration;

use super::EventSink;

/// The first census: late enough for login, the lobby and the vaults to have
/// filled the state in.
const FIRST_CENSUS_AFTER: Duration = Duration::from_secs(120);

/// Every later one.
const CENSUS_INTERVAL: Duration = Duration::from_secs(30 * 60);

fn enabled(debug_build: bool, opt_in: Option<&str>) -> bool {
    debug_build || opt_in == Some("1")
}

pub(super) fn spawn(sink: EventSink) {
    let opt_in = std::env::var("FAF_STATE_CENSUS").ok();
    if !enabled(cfg!(debug_assertions), opt_in.as_deref()) {
        return;
    }

    tokio::spawn(async move {
        tokio::time::sleep(FIRST_CENSUS_AFTER).await;
        let mut ticker = tokio::time::interval(CENSUS_INTERVAL);
        loop {
            ticker.tick().await;
            let reader = sink.clone();
            let census = tokio::task::spawn_blocking(move || {
                let state = reader.with_state(Clone::clone);
                slice_sizes(&state)
            })
            .await;
            if let Ok(Some((total, slices))) = census {
                tracing::info!(total_bytes = total, slices = %slices, "state census");
            }
        }
    });
}

/// The whole state's serialised size, and each top-level slice's, largest
/// first, as "maps=3712345 lobby=81234 ...".
fn slice_sizes(state: &faf_domain::AppState) -> Option<(usize, String)> {
    // Destructure exhaustively so adding a slice requires updating the census.
    // Count directly into a sink instead of cloning JSON values and buffers.
    macro_rules! slices {
        ($($field:ident => $name:literal),+ $(,)?) => {{
            let faf_domain::AppState { $($field),+ } = state;
            vec![$(($name, serialized_size($field)?)),+]
        }};
    }
    let mut sizes = slices!(
        session => "session",
        install => "install",
        auth => "auth",
        nav => "nav",
        notifications => "notifications",
        chat => "chat",
        clan => "clan",
        coop => "coop",
        events => "events",
        lobby => "lobby",
        replays => "replays",
        maps => "maps",
        map_generator => "mapGenerator",
        mods => "mods",
        leaderboard => "leaderboard",
        player_card => "playerCard",
        reporting => "reporting",
        reviews => "reviews",
        social => "social",
        streams => "streams",
        tourney => "tourney",
        training => "training",
        tutorials => "tutorials",
        uploads => "uploads",
        galactic_war => "galacticWar",
        linux_runtime => "linuxRuntime",
        guides => "guides",
        client_update => "clientUpdate",
        settings => "settings",
        changelog => "changelog",
        unit_history => "unitHistory",
        connectivity => "connectivity",
    );
    sizes.sort_by_key(|(_, bytes)| std::cmp::Reverse(*bytes));
    let total = 2
        + sizes
            .iter()
            .map(|(name, bytes)| name.len() + 3 + bytes)
            .sum::<usize>()
        + sizes.len().saturating_sub(1);
    let slices = sizes
        .iter()
        .map(|(name, bytes)| format!("{name}={bytes}"))
        .collect::<Vec<_>>()
        .join(" ");
    Some((total, slices))
}

fn serialized_size(value: &impl serde::Serialize) -> Option<usize> {
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter(0);
    serde_json::to_writer(&mut counter, value).ok()?;
    Some(counter.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_census_requires_explicit_opt_in() {
        assert!(!enabled(false, None));
        assert!(!enabled(false, Some("0")));
        assert!(!enabled(false, Some("")));
        assert!(!enabled(false, Some("invalid")));
        assert!(enabled(false, Some("1")));
        assert!(enabled(true, None));
    }

    #[test]
    fn every_slice_is_listed_largest_first_and_adds_up_to_about_the_total() {
        let state = faf_domain::AppState::default();
        let (total, slices) = slice_sizes(&state).expect("measured");
        assert_eq!(total, serde_json::to_vec(&state).unwrap().len());
        let sizes: Vec<usize> = slices
            .split(' ')
            .map(|entry| {
                entry
                    .split_once('=')
                    .and_then(|(_, bytes)| bytes.parse().ok())
                    .expect("name=bytes")
            })
            .collect();
        assert!(
            sizes.len() > 5,
            "the state has more than a handful of slices"
        );
        assert!(sizes.windows(2).all(|pair| pair[0] >= pair[1]));
        // The total adds braces, keys, quotes and commas around the slices.
        assert!(total > sizes.iter().sum::<usize>());
    }
}
