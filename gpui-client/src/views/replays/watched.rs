use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use super::{rows::ReplayItem, *};

#[derive(Default)]
pub(super) struct Watched {
    online: Arc<HashSet<i32>>,
    local: Arc<HashSet<String>>,
}

impl Watched {
    pub fn load() -> Self {
        Self::path()
            .and_then(|path| fs::read(path).ok())
            .and_then(|data| serde_json::from_slice::<serde_json::Value>(&data).ok())
            .map(|mut value| Self {
                online: Arc::new(
                    serde_json::from_value(value["online"].take()).unwrap_or_default(),
                ),
                local: Arc::new(serde_json::from_value(value["local"].take()).unwrap_or_default()),
            })
            .unwrap_or_default()
    }

    fn path() -> Option<PathBuf> {
        crate::diagnostics::client_dir().map(|dir| dir.join("gpui-watched-replays.json"))
    }

    pub fn contains(&self, item: &ReplayItem) -> bool {
        match item {
            ReplayItem::Online(replay) => self.online.contains(&replay.uid),
            ReplayItem::Local(replay) => self.contains_local(replay),
            ReplayItem::Live(_) => false,
        }
    }

    pub fn contains_local(&self, replay: &LocalReplay) -> bool {
        !self.local.is_empty() && self.local.contains(&local_key(replay))
    }

    pub fn set(&mut self, item: &ReplayItem, marked: bool, cx: &mut Context<Self>) {
        let changed = match item {
            ReplayItem::Online(replay) => {
                set_mark(Arc::make_mut(&mut self.online), replay.uid, marked)
            }
            ReplayItem::Local(replay) => {
                set_mark(Arc::make_mut(&mut self.local), local_key(replay), marked)
            }
            ReplayItem::Live(_) => false,
        };
        if !changed {
            return;
        }
        let online = self.online.clone();
        let local = self.local.clone();
        crate::local_save::enqueue(cx, move || {
            let Some(path) = Self::path() else { return };
            let result = (|| -> std::io::Result<()> {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let data = serde_json::to_vec(&serde_json::json!({
                    "online": &*online, "local": &*local,
                }))?;
                let temp = path.with_extension("tmp");
                fs::write(&temp, data)?;
                fs::rename(temp, path)
            })();
            if result.is_err() {
                tracing::warn!("Could not save replay watched marks");
            }
        });
        cx.notify();
    }
}

fn set_mark<T: std::hash::Hash + Eq>(set: &mut HashSet<T>, key: T, marked: bool) -> bool {
    if marked {
        set.insert(key)
    } else {
        set.remove(&key)
    }
}

fn local_key(replay: &LocalReplay) -> String {
    if let Some(uid) = replay.uid.filter(|uid| *uid > 0) {
        format!("#{uid}")
    } else {
        normalize_replay_path(&replay.path)
    }
}

pub(super) fn label(marked: bool) -> &'static str {
    if marked {
        "replays.watched.unmark"
    } else {
        "replays.watched.mark"
    }
}

pub(super) fn aria(marked: bool, name: &str) -> String {
    t_args(
        if marked {
            "replays.watched.unmarkAria"
        } else {
            "replays.watched.markAria"
        },
        &[("name", name)],
    )
}
