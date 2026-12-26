//! Everything that crossed the core lately: commands on their way in and
//! events on their way out (`ui/src/dev/trafficLog.ts`).
//!
//! The web log keeps the state on either side of every update, which costs
//! little there because the states share what did not change. Here a state is
//! a copy, so the log keeps the one its oldest entry started from and works
//! out the others from it when somebody looks.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::Arc;

use faf_domain::frontend::FrontendUpdate;
use faf_domain::{reduce, AppCommand, AppEvent, AppState};

use super::playback;
use super::state_diff::{self, Change};

/// How far back the inspector can look.
pub const LOG_LIMIT: usize = 500;
/// Longer JSON is cut: a whole state is megabytes.
const JSON_LIMIT: usize = 100_000;

#[derive(Clone)]
pub enum Traffic {
    Command(Arc<AppCommand>),
    Event(Arc<AppEvent>),
    /// An update from a recording.
    Update(Arc<FrontendUpdate>),
    Snapshot(Arc<AppState>),
}

/// The start of a value's JSON. Macros, as naming what they take would need
/// `serde` as a dependency of its own.
macro_rules! json {
    ($value:expr) => {
        cut_json(|start| serde_json::to_writer_pretty(start, $value).is_ok())
    };
}

macro_rules! name_of {
    ($value:expr) => {
        name_in(&Start::of(200, |start| serde_json::to_writer(start, $value).is_ok()).0)
    };
}

impl Traffic {
    pub fn is_command(&self) -> bool {
        matches!(self, Self::Command(_))
    }

    /// Bring `state` to what it is after this entry.
    pub fn step(&self, state: &mut Arc<AppState>) {
        match self {
            Self::Command(_) => {}
            Self::Event(event) => reduce(Arc::make_mut(state), event),
            Self::Update(update) => playback::apply(Arc::make_mut(state), update),
            Self::Snapshot(snapshot) => *state = snapshot.clone(),
        }
    }

    /// `Lobby:join`, `Settings:theme`: the slice and what happened to it.
    pub fn name(&self) -> String {
        match self {
            Self::Command(command) => name_of!(&**command),
            Self::Event(event) => name_of!(&**event),
            Self::Update(update) => name_of!(&**update),
            Self::Snapshot(_) => "snapshot".into(),
        }
    }

    /// The entry's own content, cut to [`JSON_LIMIT`].
    pub fn json(&self) -> String {
        match self {
            Self::Command(command) => json!(&**command),
            Self::Event(event) => json!(&**event),
            Self::Update(update) => json!(&**update),
            Self::Snapshot(state) => json!(&**state),
        }
    }

    /// All of it, for the clipboard.
    pub fn whole_json(&self) -> String {
        match self {
            Self::Command(command) => serde_json::to_string_pretty(&**command),
            Self::Event(event) => serde_json::to_string_pretty(&**event),
            Self::Update(update) => serde_json::to_string_pretty(&**update),
            Self::Snapshot(state) => serde_json::to_string_pretty(&**state),
        }
        .unwrap_or_default()
    }
}

/// Takes the first `limit` bytes and then refuses more, which ends the
/// serialisation: nobody waits for a map catalogue to learn an event's name.
struct Start {
    bytes: Vec<u8>,
    limit: usize,
}

impl Start {
    /// The text and whether it is all of it.
    fn of(limit: usize, write: impl FnOnce(&mut Self) -> bool) -> (String, bool) {
        let mut start = Self {
            bytes: Vec::new(),
            limit,
        };
        let whole = write(&mut start);
        // A character cut in half at the end goes.
        let end = match std::str::from_utf8(&start.bytes) {
            Ok(_) => start.bytes.len(),
            Err(error) => error.valid_up_to(),
        };
        start.bytes.truncate(end);
        (String::from_utf8(start.bytes).unwrap_or_default(), whole)
    }
}

impl Write for Start {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let room = self.limit - self.bytes.len();
        if room == 0 {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        let taken = bytes.len().min(room);
        self.bytes.extend_from_slice(&bytes[..taken]);
        Ok(taken)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// What `write` writes, cut to [`JSON_LIMIT`].
fn cut_json(write: impl FnOnce(&mut Start) -> bool) -> String {
    let (mut text, whole) = Start::of(JSON_LIMIT, write);
    if !whole {
        text.push_str(&format!("\n(cut at {JSON_LIMIT} characters)"));
    }
    text
}

fn name_in(start: &str) -> String {
    // {"kind":"Lobby","command":{"type":"join",...
    let mut words = start.split('"').skip(1).step_by(2);
    let mut next = || words.next().unwrap_or_default();
    if next() != "kind" {
        return "unknown".into();
    }
    let kind = next().to_owned();
    next();
    match next() {
        "type" | "field" => format!("{kind}:{}", next()),
        _ => kind,
    }
}

/// The slices by their names in JSON, each with a way to look at one alone.
macro_rules! slices {
    ($($name:literal => $field:ident),+ $(,)?) => {
        pub const SLICES: &[&str] = &[$($name),+];

        /// A copy of one slice, to be written as JSON on another thread.
        pub fn slice_json(state: &AppState, name: &str) -> Box<dyn FnOnce() -> String + Send> {
            match name {
                $($name => {
                    let slice = state.$field.clone();
                    Box::new(move || json!(&slice))
                })+
                _ => Box::new(String::new),
            }
        }

        fn changes_between(before: &AppState, after: &AppState) -> Vec<Change> {
            let mut found = Vec::new();
            $(if before.$field != after.$field {
                let value = |slice| serde_json::to_value(slice).ok();
                state_diff::compare(
                    serde_json::to_value(&before.$field).ok().as_ref(),
                    value(&after.$field).as_ref(),
                    $name,
                    state_diff::LIMIT,
                    &mut found,
                );
            })+
            found
        }
    };
}

slices! {
    "session" => session,
    "install" => install,
    "auth" => auth,
    "nav" => nav,
    "notifications" => notifications,
    "chat" => chat,
    "clan" => clan,
    "coop" => coop,
    "events" => events,
    "lobby" => lobby,
    "replays" => replays,
    "maps" => maps,
    "mapGenerator" => map_generator,
    "mods" => mods,
    "leaderboard" => leaderboard,
    "playerCard" => player_card,
    "reporting" => reporting,
    "reviews" => reviews,
    "social" => social,
    "streams" => streams,
    "tourney" => tourney,
    "training" => training,
    "tutorials" => tutorials,
    "uploads" => uploads,
    "galacticWar" => galactic_war,
    "linuxRuntime" => linux_runtime,
    "guides" => guides,
    "clientUpdate" => client_update,
    "settings" => settings,
    "changelog" => changelog,
    "unitHistory" => unit_history,
    "connectivity" => connectivity,
}

#[derive(Clone)]
pub struct Entry {
    pub id: u64,
    /// `21:04:07.513`, in UTC as in the web inspector.
    pub time: String,
    pub name: String,
    pub traffic: Traffic,
    /// From a recording, so never carried out.
    pub recorded: bool,
}

pub struct Log {
    entries: VecDeque<Entry>,
    /// The state before the oldest entry.
    base: Arc<AppState>,
    next_id: u64,
}

impl Log {
    pub fn new(base: Arc<AppState>) -> Self {
        Self {
            entries: VecDeque::new(),
            base,
            next_id: 1,
        }
    }

    pub fn add(&mut self, traffic: Traffic, recorded: bool) {
        if self.entries.len() == LOG_LIMIT {
            if let Some(oldest) = self.entries.pop_front() {
                oldest.traffic.step(&mut self.base);
            }
        }
        self.entries.push_back(Entry {
            id: self.next_id,
            time: jiff::Timestamp::now().strftime("%H:%M:%S%.3f").to_string(),
            name: traffic.name(),
            traffic,
            recorded,
        });
        self.next_id += 1;
    }

    pub fn entries(&self) -> &VecDeque<Entry> {
        &self.entries
    }

    pub fn clear(&mut self) {
        self.base = self.state();
        self.entries.clear();
    }

    /// The state after the latest entry.
    pub fn state(&self) -> Arc<AppState> {
        let mut state = self.base.clone();
        for entry in &self.entries {
            entry.traffic.step(&mut state);
        }
        state
    }

    /// Works out, on whatever thread runs it, what an entry changed.
    pub fn changes(&self, id: u64) -> impl FnOnce() -> Vec<Change> + Send + 'static {
        let mut before = self.base.clone();
        let steps: Vec<Traffic> = self
            .entries
            .iter()
            .take_while(|entry| entry.id <= id)
            .map(|entry| entry.traffic.clone())
            .collect();
        move || {
            let Some((last, earlier)) = steps.split_last() else {
                return Vec::new();
            };
            for step in earlier {
                step.step(&mut before);
            }
            let mut after = before.clone();
            last.step(&mut after);
            changes_between(&before, &after)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::state::{NavCommand, SettingsCommand, SettingsEvent, Tab, Theme};

    fn select(tab: Tab) -> Traffic {
        Traffic::Command(Arc::new(NavCommand::Select { tab }.into()))
    }

    fn theme(theme: Theme) -> Traffic {
        Traffic::Event(Arc::new(SettingsEvent::ThemeChanged { theme }.into()))
    }

    #[test]
    fn keeps_the_latest_entries_and_the_state_they_started_from() {
        let mut log = Log::new(Arc::default());
        log.add(theme(Theme::JavaClient), false);
        for _ in 0..LOG_LIMIT + 5 {
            log.add(select(Tab::Chat), false);
        }
        assert_eq!(log.entries().len(), LOG_LIMIT);
        assert_eq!(log.base.settings.theme, Theme::JavaClient);
        log.add(theme(Theme::default()), false);
        let id = log.entries().back().unwrap().id;
        let changes = log.changes(id)();
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert_eq!(changes[0].path, "settings.theme");
        log.clear();
        assert!(log.entries().is_empty());
        assert_eq!(log.state().settings.theme, Theme::default());
    }

    #[test]
    fn entries_are_named_by_slice_and_kind() {
        assert_eq!(select(Tab::Chat).name(), "Nav:select");
        assert_eq!(theme(Theme::default()).name(), "Settings:themeChanged");
        assert_eq!(
            Traffic::Command(Arc::new(SettingsCommand::Load.into())).name(),
            "Settings:load"
        );
        assert_eq!(Traffic::Snapshot(Arc::default()).name(), "snapshot");
    }

    #[test]
    fn every_slice_can_be_looked_at() {
        let state = AppState::default();
        let serde_json::Value::Object(fields) = serde_json::to_value(&state).unwrap() else {
            panic!("the state is an object");
        };
        assert!(fields.keys().map(String::as_str).eq(SLICES.iter().copied()));
        assert_eq!(slice_json(&state, "nav")(), json!(&state.nav));
    }

    #[test]
    fn long_json_is_cut_between_characters() {
        let text = json!(&"\u{fc}".repeat(JSON_LIMIT));
        assert!(text.ends_with("characters)"));
        assert!(text.len() < JSON_LIMIT + 50);
    }
}
