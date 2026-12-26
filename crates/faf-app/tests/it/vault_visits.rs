//! Coming back to the Maps or Mods tab shows the page already held.
//!
//! Only a repeat of the same search is spared, and only for a while: every
//! search the player asks for, and every change made through this client that
//! the vault would show, reaches the server.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use faf_app::infra::fake_ports;
use faf_app::ports::{MapSearchPage, MapsPort, ModPrepFailure, ModSearchPage, ModsPort};
use faf_app::{App, Ports};
use faf_domain::protocol::vault_query::{MapVaultQuery, ModVaultQuery};
use faf_domain::state::{
    AuthCommand, InstalledMap, InstalledMod, MapListStatus, MapsCommand, MatchmakerMapPool,
    ModDownloadSize, ModDownloadTarget, ModListStatus, ModsCommand, ReviewKind, ReviewTarget,
    ReviewsCommand, VaultMap, VaultMod,
};
use faf_domain::AppCommand;

use crate::support;

/// A vault that counts what it is asked and fails searches for "broken".
#[derive(Default)]
struct Vault {
    searches: AtomicUsize,
    scans: AtomicUsize,
}

impl Vault {
    fn search(&self, search: &str) -> Result<(), String> {
        self.searches.fetch_add(1, Ordering::SeqCst);
        if search == "broken" {
            return Err("HTTP 500".into());
        }
        Ok(())
    }
}

#[async_trait]
impl MapsPort for Vault {
    async fn list_vault(&self) -> Result<Vec<VaultMap>, String> {
        Ok(Vec::new())
    }
    async fn search_vault(&self, query: MapVaultQuery) -> Result<MapSearchPage, String> {
        self.search(&query.search).map(|()| MapSearchPage {
            maps: Vec::new(),
            total_pages: Some(1),
            total_records: Some(0),
        })
    }
    async fn list_installed(&self) -> Result<Vec<InstalledMap>, String> {
        self.scans.fetch_add(1, Ordering::SeqCst);
        Ok(Vec::new())
    }
    async fn list_matchmaker_pools(&self, _: String) -> Result<Vec<MatchmakerMapPool>, String> {
        Ok(Vec::new())
    }
    async fn install_map(&self, _: String, _: String) -> Result<Vec<InstalledMap>, String> {
        Ok(Vec::new())
    }
    async fn uninstall_map(&self, _: String) -> Result<Vec<InstalledMap>, String> {
        Ok(Vec::new())
    }
    async fn set_map_version_hidden(&self, _: i32, _: bool) -> Result<(), String> {
        Ok(())
    }
}

#[async_trait]
impl ModsPort for Vault {
    async fn list_vault(&self) -> Result<Vec<VaultMod>, String> {
        Ok(Vec::new())
    }
    async fn search_vault(&self, query: ModVaultQuery) -> Result<ModSearchPage, String> {
        self.search(&query.search).map(|()| ModSearchPage {
            mods: Vec::new(),
            total_pages: Some(1),
            total_records: Some(0),
        })
    }
    async fn list_installed(&self) -> Result<Vec<InstalledMod>, String> {
        self.scans.fetch_add(1, Ordering::SeqCst);
        Ok(Vec::new())
    }
    async fn download_sizes(&self, _: Vec<ModDownloadTarget>) -> Vec<ModDownloadSize> {
        Vec::new()
    }
    async fn install_mod(&self, _: String, _: String) -> Result<Vec<InstalledMod>, String> {
        Ok(Vec::new())
    }
    async fn update_mod(
        &self,
        _: String,
        _: String,
        _: String,
    ) -> Result<Vec<InstalledMod>, String> {
        Ok(Vec::new())
    }
    async fn uninstall_mod(&self, _: String) -> Result<Vec<InstalledMod>, String> {
        Ok(Vec::new())
    }
    async fn toggle_mod(&self, _: String, _: bool) -> Result<Vec<InstalledMod>, String> {
        Ok(Vec::new())
    }
    async fn set_active_mods(&self, _: Vec<String>) -> Result<Vec<InstalledMod>, String> {
        Ok(Vec::new())
    }
    async fn ensure_game_mods(
        &self,
        _: &std::collections::BTreeMap<String, String>,
        _: bool,
    ) -> Result<(), ModPrepFailure> {
        Ok(())
    }
}

struct Harness {
    app: App,
    vault: Arc<Vault>,
}

impl Harness {
    fn start() -> Self {
        let vault = Arc::new(Vault::default());
        let app = support::start(Ports {
            maps: vault.clone(),
            mods: vault.clone(),
            ..fake_ports()
        });
        Self { app, vault }
    }

    /// Run the command and return how many searches it sent.
    async fn searches(&self, command: impl Into<AppCommand>) -> usize {
        let before = self.vault.searches.load(Ordering::SeqCst);
        self.app.dispatch_and_wait(command.into()).await.unwrap();
        self.vault.searches.load(Ordering::SeqCst) - before
    }
}

fn maps(search: &str, page: u32) -> MapVaultQuery {
    MapVaultQuery {
        search: search.into(),
        page,
        ..Default::default()
    }
}

fn visit(search: &str) -> MapsCommand {
    MapsCommand::VisitVault {
        query: maps(search, 1),
    }
}

fn visit_mods(search: &str) -> ModsCommand {
    ModsCommand::VisitVault {
        query: ModVaultQuery {
            search: search.into(),
            ..Default::default()
        },
    }
}

#[tokio::test(start_paused = true)]
async fn a_second_visit_shows_the_held_page_until_it_is_old() {
    let h = Harness::start();
    assert_eq!(h.searches(visit("a")).await, 1);
    assert_eq!(h.searches(visit("a")).await, 0);
    assert_eq!(h.app.snapshot().maps.browse_status, MapListStatus::Ready);
    assert_eq!(h.searches(visit_mods("a")).await, 1);
    assert_eq!(h.searches(visit_mods("a")).await, 0);
    assert_eq!(h.app.snapshot().mods.browse_status, ModListStatus::Ready);

    tokio::time::advance(Duration::from_secs(5 * 60)).await;
    assert_eq!(h.searches(visit("a")).await, 1);
    assert_eq!(h.searches(visit_mods("a")).await, 1);
}

#[tokio::test]
async fn other_filters_other_pages_and_refresh_always_ask() {
    let h = Harness::start();
    assert_eq!(h.searches(visit("a")).await, 1);
    let again = MapsCommand::SearchVault {
        query: maps("a", 1),
    };
    assert_eq!(h.searches(again).await, 1, "Refresh and Search");
    assert_eq!(h.searches(visit("b")).await, 1);
    let next_page = MapsCommand::VisitVault {
        query: maps("b", 2),
    };
    assert_eq!(h.searches(next_page).await, 1);

    assert_eq!(h.searches(visit_mods("a")).await, 1);
    let again = ModsCommand::SearchVault {
        query: ModVaultQuery {
            search: "a".into(),
            ..Default::default()
        },
    };
    assert_eq!(h.searches(again).await, 1);
    assert_eq!(h.searches(visit_mods("b")).await, 1);
}

#[tokio::test]
async fn a_failed_search_is_not_a_page_to_keep() {
    let h = Harness::start();
    assert_eq!(h.searches(visit("a")).await, 1);
    assert_eq!(h.searches(visit("broken")).await, 1);
    assert_eq!(h.searches(visit("broken")).await, 1);
    // State still names "a" as the last answered query, under the failure.
    assert_eq!(h.searches(visit("a")).await, 1);
}

#[tokio::test]
async fn hiding_a_map_or_rating_one_makes_the_next_visit_ask() {
    let h = Harness::start();
    h.app
        .dispatch_and_wait(AuthCommand::Login { remember: false }.into())
        .await
        .unwrap();
    h.searches(visit("a")).await;
    let hide = MapsCommand::SetMapVersionHidden {
        version_id: 1,
        hidden: true,
    };
    assert_eq!(h.searches(hide).await, 0);
    assert_eq!(h.searches(visit("a")).await, 1);

    h.searches(visit_mods("a")).await;
    let target = ReviewTarget {
        kind: ReviewKind::Mod,
        id: 1,
        name: "Mod".into(),
    };
    h.searches(ReviewsCommand::Open { target }).await;
    h.searches(ReviewsCommand::Submit {
        score: 5,
        text: "good".into(),
    })
    .await;
    assert_eq!(h.searches(visit_mods("a")).await, 1);
    assert_eq!(
        h.searches(visit("a")).await,
        0,
        "a mod's rating, not a map's"
    );
}

#[tokio::test]
async fn another_account_does_not_see_the_page_of_the_one_before() {
    let h = Harness::start();
    assert_eq!(h.searches(visit("a")).await, 1);
    h.app
        .dispatch_and_wait(AuthCommand::Login { remember: false }.into())
        .await
        .unwrap();
    assert!(h.app.snapshot().auth.player.is_some(), "signed in");
    assert_eq!(h.searches(visit("a")).await, 1);
}

#[tokio::test]
async fn the_installed_lists_are_read_on_every_visit() {
    let h = Harness::start();
    for _ in 0..2 {
        h.searches(visit("a")).await;
        h.searches(MapsCommand::LoadInstalled).await;
        h.searches(ModsCommand::LoadInstalled).await;
    }
    assert_eq!(h.vault.scans.load(Ordering::SeqCst), 4);
}
