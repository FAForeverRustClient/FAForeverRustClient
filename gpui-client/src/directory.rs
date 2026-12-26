//! Shared GPUI lookups. Keep positions separate from Chat's owned snapshot:
//! opening a table must not copy thousands of profiles and rating lists.
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use faf_domain::state::{Game, PlayerProfile};

#[derive(Default)]
pub struct Directory {
    games: RefCell<Weak<Games>>,
    ids: OnceCell<Ids>,
    names: OnceCell<Rc<Names>>,
    profiles: RefCell<Weak<Profiles>>,
}

#[derive(Default)]
pub struct Ids {
    positions: HashMap<i32, usize>,
    duplicates: bool,
}

type Names = HashMap<String, usize>;

/// Immutable game snapshots shared by Chat and Matchmaking. A chat lookup
/// includes hosts. Matchmaking instead checks exact, seated logins.
#[derive(Default)]
pub struct Games {
    pub open: Vec<Arc<Game>>,
    pub live: Vec<Arc<Game>>,
    by_name: OnceCell<HashMap<String, (bool, usize)>>,
}

impl Games {
    pub fn find(&self, lower: &str) -> Option<(Arc<Game>, bool)> {
        if lower.is_empty() {
            return None;
        }
        let index = self.by_name.get_or_init(|| {
            let mut index = HashMap::new();
            for (live, games) in [(false, &self.open), (true, &self.live)] {
                for (i, game) in games.iter().enumerate() {
                    for login in std::iter::once(&game.host).chain(game.teams.values().flatten()) {
                        index.insert(login.to_ascii_lowercase(), (live, i));
                    }
                }
            }
            index
        });
        let &(live, i) = index.get(lower)?;
        let game = if live { &self.live[i] } else { &self.open[i] };
        Some((game.clone(), live))
    }
}

impl Directory {
    pub fn games(&self, open: &[Game], live: &[Game]) -> Rc<Games> {
        let old = self.games.borrow().upgrade().unwrap_or_default();
        let same = |previous: &[Arc<Game>], current: &[Game]| {
            previous.len() == current.len() && previous.iter().map(Arc::as_ref).eq(current)
        };
        if same(&old.open, open) && same(&old.live, live) {
            self.games.replace(Rc::downgrade(&old));
            return old;
        }
        let by_id: HashMap<_, _> = old
            .open
            .iter()
            .chain(&old.live)
            .map(|g| (g.id, g))
            .collect();
        let copy = |games: &[Game]| {
            games
                .iter()
                .map(|g| {
                    by_id
                        .get(&g.id)
                        .copied()
                        .filter(|previous| previous.as_ref() == g)
                        .cloned()
                        .unwrap_or_else(|| Arc::new(g.clone()))
                })
                .collect()
        };
        let next = Rc::new(Games {
            open: copy(open),
            live: copy(live),
            by_name: OnceCell::new(),
        });
        self.games.replace(Rc::downgrade(&next));
        next
    }

    pub fn invalidate(&mut self) {
        self.ids.take();
        self.names.take();
        self.profiles.take();
    }

    pub fn ids(&self, players: &[PlayerProfile]) -> &Ids {
        self.ids.get_or_init(|| {
            let mut ids = Ids {
                positions: HashMap::with_capacity(players.len()),
                duplicates: false,
            };
            for (index, player) in players.iter().enumerate() {
                ids.duplicates |= ids.positions.insert(player.id, index).is_some();
            }
            ids
        })
    }

    pub fn names(&self, players: &[PlayerProfile]) -> &Rc<Names> {
        self.names.get_or_init(|| {
            Rc::new(
                players
                    .iter()
                    .enumerate()
                    .map(|(i, p)| (p.login.to_ascii_lowercase(), i))
                    .collect(),
            )
        })
    }

    // Play asks for one profile. Don't pay to build an index for a single scan.
    pub fn player<'a>(&self, players: &'a [PlayerProfile], id: i32) -> Option<&'a PlayerProfile> {
        self.ids
            .get()
            .and_then(|ids| {
                if ids.duplicates {
                    return None;
                }
                players.get(*ids.positions.get(&id)?).filter(|p| p.id == id)
            })
            .or_else(|| players.iter().find(|p| p.id == id))
    }
}

impl Ids {
    pub fn avatar<'a>(&self, players: &'a [PlayerProfile], id: i32) -> Option<&'a PlayerProfile> {
        let worn = |p: &&PlayerProfile| p.id == id && !p.avatar_url.trim().is_empty();
        if self.duplicates {
            return players.iter().rev().find(worn);
        }
        players.get(*self.positions.get(&id)?).filter(worn)
    }

    pub fn select(
        &self,
        players: &[PlayerProfile],
        ids: impl Iterator<Item = i32>,
    ) -> Vec<PlayerProfile> {
        let ids: Vec<_> = ids.collect();
        let fallback = || {
            players
                .iter()
                .filter(|p| ids.contains(&p.id))
                .cloned()
                .collect()
        };
        if self.duplicates || self.positions.len() != players.len() {
            return fallback();
        }
        let mut positions = Vec::with_capacity(ids.len());
        // A state read can race ahead of the GPUI event batch. On a
        // missing or moved party member use the authoritative slice.
        for id in &ids {
            let Some(&i) = self.positions.get(id) else {
                return fallback();
            };
            if players[i].id != *id {
                return fallback();
            }
            positions.push(i);
        }
        positions.sort_unstable();
        positions.dedup();
        positions.into_iter().map(|i| players[i].clone()).collect()
    }
}

#[derive(Default)]
pub struct Profiles {
    names: Rc<Names>,
    rows: Vec<Rc<PlayerProfile>>,
}

impl Profiles {
    pub fn snapshot(directory: &Directory, players: &[PlayerProfile], old: &Rc<Self>) -> Rc<Self> {
        if let Some(snapshot) = directory.profiles.borrow().upgrade() {
            return snapshot;
        }
        // Ratings and avatars may change while all logins keep their slots.
        // In that case the folded keys and their positions are still correct.
        if directory.names.get().is_none()
            && old.rows.len() == players.len()
            && old
                .rows
                .iter()
                .zip(players)
                .all(|(a, b)| a.login == b.login)
        {
            directory.names.get_or_init(|| old.names.clone());
        }
        let names = directory.names(players);
        let rows = players
            .iter()
            .enumerate()
            .map(|(i, player)| {
                old.rows
                    .get(i)
                    .filter(|p| p.login == player.login)
                    .or_else(|| {
                        old.rows
                            .get(*old.names.get(&player.login.to_ascii_lowercase())?)
                    })
                    .filter(|p| p.as_ref() == player)
                    .cloned()
                    .unwrap_or_else(|| Rc::new(player.clone()))
            })
            .collect();
        let snapshot = Rc::new(Self {
            names: names.clone(),
            rows,
        });
        directory.profiles.replace(Rc::downgrade(&snapshot));
        snapshot
    }

    pub fn get(&self, lower: &str) -> Option<&PlayerProfile> {
        self.rows.get(*self.names.get(lower)?).map(Rc::as_ref)
    }
}

/// The newest live game wins over the newest open game. Both Contacts and
/// Chat include the host even when they have not joined a team yet.
pub fn game_for<'a>(open: &'a [Game], live: &'a [Game], name: &str) -> Option<(&'a Game, bool)> {
    for (is_live, list) in [(true, live), (false, open)] {
        if let Some(game) = list.iter().rev().find(|game| {
            game.host.eq_ignore_ascii_case(name)
                || game
                    .teams
                    .values()
                    .flatten()
                    .any(|player| player.eq_ignore_ascii_case(name))
        }) {
            return Some((game, is_live));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn directory_shares_unchanged_profiles_across_insertions_and_isolates_edits() {
        let mut index = Directory::default();
        let mut players: Vec<_> = ["Bob", "Chris"]
            .into_iter()
            .enumerate()
            .map(|(i, login)| PlayerProfile {
                id: i as i32,
                login: login.into(),
                ..Default::default()
            })
            .collect();
        let first = Profiles::snapshot(&index, &players, &Rc::default());
        assert!(Rc::ptr_eq(
            &first,
            &Profiles::snapshot(&index, &players, &first)
        ));
        index.ids(&players);
        players.insert(
            0,
            PlayerProfile {
                id: 4,
                login: "Alice".into(),
                ..Default::default()
            },
        );
        players[2].avatar_url = "new".into();
        assert_eq!(index.player(&players, 0).unwrap().login, "Bob");
        index.invalidate();
        let next = Profiles::snapshot(&index, &players, &first);
        assert!(Rc::ptr_eq(&first.rows[0], &next.rows[1]));
        assert!(first.get("chris").unwrap().avatar_url.is_empty());
        assert_eq!(next.get("chris").unwrap().avatar_url, "new");
        assert!(first.get("alice").is_none());
        assert_eq!(index.ids(&players).avatar(&players, 1), Some(&players[2]));
        index.invalidate();
        players[1].global_rating = 1500;
        let rated = Profiles::snapshot(&index, &players, &next);
        assert!(Rc::ptr_eq(&rated.names, &next.names));
        assert_eq!(rated.get("bob").unwrap().global_rating, 1500);
        assert_ne!(rated.get("bob"), next.get("bob"));
        assert_eq!(
            Profiles::snapshot(&index, &players, &next).get("bob"),
            Some(&players[1])
        );
    }
}
