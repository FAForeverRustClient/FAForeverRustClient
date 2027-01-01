//! Which tournaments this account plays in, for the catalogue to say so.
//!
//! The service's list carries nothing about the reader: only an event's own
//! document and the pending summary do. So what those said is kept here, per
//! account, in a file beside the tab's display preferences. It is no filter,
//! and must outlive the restart that clears those. An event entered on the
//! website is known once it has been opened or has something waiting.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use faf_domain::state::tourney::{PendingItem, Tourney};
use faf_domain::state::AppState;
use gpui_kit::App;

use crate::core::Core;

/// The newest entries kept for one account.
const PER_ACCOUNT: usize = 200;

type Entries = BTreeMap<String, Vec<String>>;

#[derive(Default)]
pub(super) struct Membership {
    account: Option<String>,
    entries: Entries,
}

impl Membership {
    pub(super) fn load() -> Self {
        let entries = fs::read(entries_path())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            account: None,
            entries,
        }
    }

    /// Takes in what the state now says, and keeps it when it was news.
    pub(super) fn sync(&mut self, core: &Core, cx: &App) {
        if core.read(|state| self.observe(state)) {
            let entries = self.entries.clone();
            crate::local_save::enqueue(cx, move || write(&entries));
        }
    }

    pub(super) fn contains(&self, id: &str) -> bool {
        self.account
            .as_ref()
            .and_then(|account| self.entries.get(account))
            .is_some_and(|ids| ids.iter().any(|known| known == id))
    }

    fn observe(&mut self, state: &AppState) -> bool {
        self.account = state
            .auth
            .player
            .as_ref()
            .map(|player| player.id.to_string());
        let mut changed = false;
        for item in state
            .tourney
            .site
            .pending
            .items
            .iter()
            .filter(|item| implies_entry(item))
        {
            changed |= self.set(&item.tournament_id, true);
        }
        if let Some(event) = state.tourney.open_event() {
            changed |= self.set(&event.id, takes_part(event));
        }
        changed
    }

    fn set(&mut self, id: &str, member: bool) -> bool {
        let Some(account) = self.account.clone() else {
            return false;
        };
        let known = self.contains(id);
        if known == member {
            return false;
        }
        let ids = self.entries.entry(account).or_default();
        if member {
            ids.push(id.to_owned());
            if ids.len() > PER_ACCOUNT {
                ids.remove(0);
            }
        } else {
            ids.retain(|known| known != id);
        }
        true
    }
}

fn entries_path() -> PathBuf {
    faf_app::infra::settings_file::resolve_path().with_file_name("gpui-tournament-entries.json")
}

fn write(entries: &Entries) {
    let path = entries_path();
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    let saved = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| Ok(serde_json::to_vec(entries)?))
        .and_then(|bytes| fs::write(&temporary, bytes))
        .and_then(|()| fs::rename(&temporary, &path));
    if let Err(error) = saved {
        let _ = fs::remove_file(temporary);
        tracing::warn!(kind = ?error.kind(), "could not save the tournaments this account is in");
    }
}

pub(super) fn takes_part(event: &Tourney) -> bool {
    event.viewer.is_signed_up() || event.viewer.member_team_id.is_some()
}

/// Whether only an entrant is asked this. An invitation is for somebody who is
/// not in yet, and signup requests and proposals are an organiser's.
fn implies_entry(item: &PendingItem) -> bool {
    matches!(
        item.kind.as_str(),
        "confirm" | "join" | "draft" | "veto" | "fveto" | "checkin"
    )
}

#[cfg(test)]
mod tests {
    use faf_domain::state::tourney::{PendingItem, Tourney};
    use faf_domain::state::{AppState, Player};

    use super::{Membership, PER_ACCOUNT};

    fn signed_in(id: i32) -> AppState {
        let mut state = AppState::default();
        state.auth.player = Some(Player::new(id, "Reader"));
        state
    }

    fn open(state: &mut AppState, id: &str, entry: Option<&str>) {
        let mut event = Tourney {
            id: id.into(),
            ..Default::default()
        };
        event.viewer.signed_up_player_id = entry.map(str::to_owned);
        state.tourney.selected_id = Some(id.into());
        state.tourney.detail = Some(event);
    }

    #[test]
    fn an_opened_event_is_remembered_for_this_account_only() {
        let mut mine = Membership::default();
        let mut state = signed_in(7);
        open(&mut state, "cup", Some("p1"));
        assert!(mine.observe(&state));
        assert!(mine.contains("cup"));
        assert!(!mine.observe(&state), "nothing new the second time");

        assert!(!mine.observe(&signed_in(8)));
        assert!(!mine.contains("cup"));

        open(&mut state, "cup", None);
        assert!(mine.observe(&state), "a withdrawal is news");
        assert!(!mine.contains("cup"));
    }

    #[test]
    fn only_an_entrants_pending_items_count_as_taking_part() {
        let mut mine = Membership::default();
        let mut state = signed_in(7);
        let item = |id: &str, kind: &str| PendingItem {
            tournament_id: id.into(),
            kind: kind.into(),
            ..Default::default()
        };
        state.tourney.site.pending.items = vec![
            item("play", "confirm"),
            item("asked", "invite"),
            item("host", "requests"),
        ];
        mine.observe(&state);
        assert!(mine.contains("play"));
        assert!(!mine.contains("asked"));
        assert!(!mine.contains("host"));
    }

    #[test]
    fn the_oldest_entries_go_first() {
        let mut mine = Membership::default();
        let mut state = signed_in(7);
        for index in 0..=PER_ACCOUNT {
            open(&mut state, &format!("e{index}"), Some("p1"));
            mine.observe(&state);
        }
        assert!(!mine.contains("e0"));
        assert!(mine.contains("e1"));
        assert!(mine.contains(&format!("e{PER_ACCOUNT}")));
    }
}
