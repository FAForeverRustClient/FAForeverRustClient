//! The settings tab's cache controls go through `GameCachePort`, never the
//! real cache directory, so a test can watch them and cannot delete anything.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use faf_app::infra::fake_ports;
use faf_app::ports::GameCachePort;
use faf_app::{App, Ports};
use faf_domain::state::{GameCacheInfo, SettingsCommand, SettingsEvent};
use faf_domain::AppEvent;

use crate::support;

#[derive(Default)]
struct RecordingCache {
    calls: Mutex<Vec<&'static str>>,
}

#[async_trait]
impl GameCachePort for RecordingCache {
    async fn expire(&self, _lifetime_days: u32) {
        self.calls.lock().unwrap().push("expire");
    }

    async fn clear(&self) {
        self.calls.lock().unwrap().push("clear");
    }

    async fn inspect(&self, _install_dirs: &[PathBuf]) -> Option<GameCacheInfo> {
        self.calls.lock().unwrap().push("inspect");
        Some(GameCacheInfo {
            total_size_bytes: 4_096.0,
            ..GameCacheInfo::default()
        })
    }
}

fn start(cache: Arc<RecordingCache>) -> App {
    support::start(Ports {
        game_cache: cache,
        ..fake_ports()
    })
}

#[tokio::test]
async fn startup_reads_preferences_before_the_first_frame_and_scans_after_it() {
    let cache = Arc::new(RecordingCache::default());
    let (app, mut app_loop) = App::new(
        "test",
        Ports {
            game_cache: cache.clone(),
            ..fake_ports()
        },
    );
    let (frame, drawn) = tokio::sync::watch::channel(());
    app_loop.defer_startup_maintenance(drawn);
    let mut events = app.subscribe_shared();
    let task = tokio::spawn(app_loop.run());
    let load = app.dispatch_and_wait(SettingsCommand::Load.into());
    tokio::pin!(load);
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            tokio::select! {
                _ = &mut load => panic!("load completed before the first frame"),
                event = events.recv() => {
                    if matches!(&*event.unwrap(), AppEvent::Settings(SettingsEvent::Loaded { .. })) {
                        break;
                    }
                }
            }
        }
        assert!(cache.calls.lock().unwrap().is_empty());
        frame.send(()).unwrap();
        load.await.unwrap();
        assert_eq!(cache.calls.lock().unwrap().last(), Some(&"inspect"));
    })
    .await
    .expect("settings load stalled");
    task.abort();
}

#[tokio::test]
async fn clearing_goes_through_the_port_and_measures_again() {
    let cache = Arc::new(RecordingCache::default());
    let app = start(cache.clone());

    app.dispatch_and_wait(SettingsCommand::ClearGameCache.into())
        .await
        .unwrap();

    assert_eq!(*cache.calls.lock().unwrap(), ["clear", "inspect"]);
    assert_eq!(app.snapshot().settings.cache_info.total_size_bytes, 4_096.0);
}

#[tokio::test]
async fn refreshing_only_measures() {
    let cache = Arc::new(RecordingCache::default());
    let app = start(cache.clone());

    app.dispatch_and_wait(SettingsCommand::RefreshGameCache.into())
        .await
        .unwrap();

    assert_eq!(*cache.calls.lock().unwrap(), ["inspect"]);
}
