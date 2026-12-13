//! The leaderboard catalogue is fetched once, not once per mount.
//!
//! The leaderboard tab and the online replay vault both ask for it on mount,
//! and the replay vault asks again whenever its search effect re-runs. The
//! views used to check `catalogStatus` before sending; the guard now lives in
//! the service, where a new caller cannot forget it, and this pins it there.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use faf_app::infra::fake_ports;
use faf_app::ports::LeaderboardPort;
use faf_app::{App, Ports};
use faf_domain::state::{
    LeaderboardCommand, LeaderboardStatus, League, LeagueSeason, PlayerRatings, RatingLeaderboard,
    RatingPage, RatingQuery, SeasonLeaderboard,
};

use crate::support;

/// Counts network requests for the catalogue or a rating page.
struct CountingLeaderboard {
    fetches: Arc<AtomicUsize>,
    gate: Option<Arc<(tokio::sync::Notify, tokio::sync::Notify)>>,
    fail: bool,
    /// A board list stored on an earlier run, and what the service stored.
    stored: Option<Vec<RatingLeaderboard>>,
    saved: Arc<Mutex<Vec<Vec<RatingLeaderboard>>>>,
}

#[async_trait]
impl LeaderboardPort for CountingLeaderboard {
    async fn list_rating_leaderboards(&self) -> Result<Vec<RatingLeaderboard>, String> {
        self.fetches.fetch_add(1, Ordering::SeqCst);
        if self.fail {
            return Err("offline".into());
        }
        Ok(vec![RatingLeaderboard {
            id: 1,
            technical_name: "global".into(),
            description: String::new(),
        }])
    }
    async fn list_leagues(&self) -> Result<Vec<League>, String> {
        Ok(Vec::new())
    }
    async fn cached_ratings(&self, query: &RatingQuery) -> Option<(u32, RatingPage)> {
        (query.page == 1 && self.fetches.load(Ordering::SeqCst) == 0).then(|| {
            (
                456,
                RatingPage {
                    page: 1,
                    total_pages: 77,
                    ..Default::default()
                },
            )
        })
    }
    async fn list_ratings(&self, query: &RatingQuery) -> Result<RatingPage, String> {
        self.fetches.fetch_add(1, Ordering::SeqCst);
        if self.fail {
            return Err("offline".into());
        }
        Ok(RatingPage {
            page: query.page,
            total_pages: 100,
            ..Default::default()
        })
    }
    async fn list_player_ratings(&self, _ids: &[i32]) -> Result<Vec<PlayerRatings>, String> {
        Ok(Vec::new())
    }
    async fn list_seasons(&self, _league_id: i32) -> Result<Vec<LeagueSeason>, String> {
        Ok(Vec::new())
    }
    async fn list_season_leaderboard(&self, _season_id: i32) -> Result<SeasonLeaderboard, String> {
        Err("not under test".into())
    }
    async fn cached_catalog(&self) -> Option<(u32, (Vec<RatingLeaderboard>, Vec<League>))> {
        if let Some(gate) = &self.gate {
            gate.0.notify_one();
            gate.1.notified().await;
        }
        self.stored
            .clone()
            .map(|boards| (123, (boards, Vec::new())))
    }
    async fn store_catalog(&self, boards: &[RatingLeaderboard], _leagues: &[League]) {
        self.saved.lock().unwrap().push(boards.to_vec());
    }
}

fn app_with(fail: bool) -> (App, Arc<AtomicUsize>) {
    let (app, fetches, _) = app_with_stored(fail, None);
    (app, fetches)
}

type Saved = Arc<Mutex<Vec<Vec<RatingLeaderboard>>>>;

fn app_with_stored(
    fail: bool,
    stored: Option<Vec<RatingLeaderboard>>,
) -> (App, Arc<AtomicUsize>, Saved) {
    let fetches = Arc::new(AtomicUsize::new(0));
    let saved = Saved::default();
    let ports = Ports {
        leaderboard: Arc::new(CountingLeaderboard {
            fetches: fetches.clone(),
            gate: None,
            fail,
            stored,
            saved: saved.clone(),
        }),
        ..fake_ports()
    };
    let app = support::start(ports);
    (app, fetches, saved)
}

#[tokio::test]
async fn a_loaded_catalogue_is_not_fetched_again() {
    let (app, fetches) = app_with(false);

    app.dispatch_and_wait(LeaderboardCommand::LoadCatalog.into())
        .await
        .unwrap();
    assert_eq!(
        app.snapshot().leaderboard.catalog_status,
        LeaderboardStatus::Ready
    );

    // The leaderboard tab, then the replay vault, then the vault's effect
    // re-running on a search.
    for _ in 0..3 {
        app.dispatch_and_wait(LeaderboardCommand::LoadCatalog.into())
            .await
            .unwrap();
    }

    assert_eq!(
        fetches.load(Ordering::SeqCst),
        1,
        "the catalogue must be fetched once, however many views ask for it"
    );
}

/// A catalogue that failed because the user was offline for the first attempt
/// has to be retryable, or the tab stays empty for the rest of the session.
#[tokio::test]
async fn a_failed_catalogue_is_retried() {
    let (app, fetches) = app_with(true);

    app.dispatch_and_wait(LeaderboardCommand::LoadCatalog.into())
        .await
        .unwrap();
    assert!(matches!(
        app.snapshot().leaderboard.catalog_status,
        LeaderboardStatus::Failed { .. }
    ));

    app.dispatch_and_wait(LeaderboardCommand::LoadCatalog.into())
        .await
        .unwrap();

    assert_eq!(
        fetches.load(Ordering::SeqCst),
        2,
        "a failure must be retryable"
    );
}

fn board(id: i32, name: &str) -> RatingLeaderboard {
    RatingLeaderboard {
        id,
        technical_name: name.into(),
        description: String::new(),
    }
}

/// The list stored on an earlier run is shown at once. A refresh that fails
/// behind it leaves it on screen without an error, and the next mount asks
/// the network again instead of trusting the old copy for the session.
#[tokio::test]
async fn a_stored_catalogue_shows_at_once_and_survives_a_failed_refresh() {
    let (app, fetches, saved) = app_with_stored(true, Some(vec![board(9, "stored")]));

    app.dispatch_and_wait(LeaderboardCommand::LoadCatalog.into())
        .await
        .unwrap();
    let state = app.snapshot().leaderboard;
    assert_eq!(state.catalog_status, LeaderboardStatus::Ready);
    assert_eq!(state.catalog_cached_at, Some(123));
    assert_eq!(state.rating_leaderboards, vec![board(9, "stored")]);
    assert!(saved.lock().unwrap().is_empty(), "a failure stores nothing");

    app.dispatch_and_wait(LeaderboardCommand::LoadCatalog.into())
        .await
        .unwrap();
    assert_eq!(
        fetches.load(Ordering::SeqCst),
        2,
        "a list known only from the stored copy is asked for again"
    );
}

/// The network answer replaces the stored list and is stored for next time;
/// after that the usual once-per-session rule holds.
#[tokio::test]
async fn a_fresh_catalogue_replaces_and_updates_the_stored_one() {
    let (app, fetches, saved) = app_with_stored(false, Some(vec![board(9, "stored")]));

    for _ in 0..3 {
        app.dispatch_and_wait(LeaderboardCommand::LoadCatalog.into())
            .await
            .unwrap();
    }
    assert_eq!(
        app.snapshot().leaderboard.rating_leaderboards,
        vec![board(1, "global")]
    );
    assert_eq!(app.snapshot().leaderboard.catalog_cached_at, None);
    assert_eq!(*saved.lock().unwrap(), vec![vec![board(1, "global")]]);
    assert_eq!(fetches.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn concurrent_mounts_share_the_pending_disk_read() {
    let gate = Arc::new((tokio::sync::Notify::new(), tokio::sync::Notify::new()));
    let fetches = Arc::new(AtomicUsize::new(0));
    let app = support::start(Ports {
        leaderboard: Arc::new(CountingLeaderboard {
            gate: Some(gate.clone()),
            fail: false,
            stored: Some(vec![board(9, "stored")]),
            fetches: fetches.clone(),
            saved: Saved::default(),
        }),
        ..fake_ports()
    });
    let load = || app.dispatch_and_wait(LeaderboardCommand::LoadCatalog.into());
    let overlap = async {
        gate.0.notified().await;
        load().await.unwrap();
        assert_eq!(fetches.load(Ordering::SeqCst), 0);
        gate.1.notify_one();
    };
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(load(), overlap).0.unwrap();
        load().await.unwrap();
    })
    .await
    .unwrap();
    assert_eq!(fetches.load(Ordering::SeqCst), 1);
    let state = app.snapshot().leaderboard;
    assert_eq!(state.catalog_status, LeaderboardStatus::Ready);
    assert_eq!(state.catalog_cached_at, None);
}

#[tokio::test]
async fn cached_page_survives_offline_retry_but_does_not_follow_the_next_query() {
    let (app, fetches) = app_with(true);
    for page in [1, 1, 2] {
        let query = RatingQuery {
            page,
            ..Default::default()
        };
        app.dispatch_and_wait(LeaderboardCommand::LoadRatings { query }.into())
            .await
            .unwrap();
        let state = app.snapshot().leaderboard;
        if page == 1 {
            assert_eq!(state.ratings_cached_at, Some(456));
            assert_eq!(state.ratings_status, LeaderboardStatus::Ready);
            assert_eq!(state.rating_page.total_pages, 77);
        } else {
            assert_eq!(state.ratings_cached_at, None);
            assert!(matches!(
                state.ratings_status,
                LeaderboardStatus::Failed { .. }
            ));
        }
    }
    assert_eq!(fetches.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn fresh_page_clears_the_cached_timestamp() {
    let (app, _) = app_with(false);
    app.dispatch_and_wait(
        LeaderboardCommand::LoadRatings {
            query: RatingQuery::default(),
        }
        .into(),
    )
    .await
    .unwrap();
    let state = app.snapshot().leaderboard;
    assert_eq!(state.ratings_cached_at, None);
    assert_eq!(state.rating_page.total_pages, 100);
}
