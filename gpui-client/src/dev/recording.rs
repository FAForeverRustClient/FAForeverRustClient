//! A stretch of one session, in a file: the state it began with, then every
//! command and update with its time. The format is the web client's
//! (`ui/src/dev/recording.ts`), so a recording plays in either.

use std::sync::Arc;
use std::time::Instant;

use faf_domain::frontend::FrontendUpdate;
use faf_domain::{AppCommand, AppState};
use serde_json::{json, Value};

use super::redact::redacted;
use super::traffic::Traffic;

const FORMAT: &str = "faf-client-recording";
const VERSION: u64 = 1;

/// Past this many entries a recording stops by itself, so a forgotten one ends.
pub const RECORDING_LIMIT: usize = 20_000;

pub struct Recorder {
    started: Instant,
    initial: Arc<AppState>,
    entries: Vec<(u64, Traffic)>,
}

impl Recorder {
    pub fn start(initial: Arc<AppState>) -> Self {
        Self {
            started: Instant::now(),
            initial,
            entries: Vec::new(),
        }
    }

    pub fn add(&mut self, traffic: &Traffic) {
        if self.entries.len() < RECORDING_LIMIT {
            let at = self.started.elapsed().as_millis() as u64;
            self.entries.push((at, traffic.clone()));
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// The file's text, with the people taken out. Slow for a long recording:
    /// not for the UI thread.
    pub fn finish(self) -> Result<String, String> {
        let mut state = self.initial.clone();
        let mut entries = Vec::with_capacity(self.entries.len());
        for (at, traffic) in &self.entries {
            traffic.step(&mut state);
            let (kind, field, value) = match traffic {
                Traffic::Command(command) => {
                    ("command", "command", serde_json::to_value(&**command))
                }
                Traffic::Snapshot(state) => ("snapshot", "state", serde_json::to_value(&**state)),
                Traffic::Update(update) => ("update", "update", serde_json::to_value(&**update)),
                Traffic::Event(event) => {
                    // What the shell sends the web client for this event.
                    let update = FrontendUpdate::capture(&state, event)
                        .or_else(|| FrontendUpdate::from_delta((**event).clone()));
                    ("update", "update", serde_json::to_value(update))
                }
            };
            let value = value.map_err(|error| error.to_string())?;
            entries.push(json!({ "at": at, "kind": kind, field: value }));
        }
        let initial = serde_json::to_value(&*self.initial).map_err(|error| error.to_string())?;
        let recording = redacted(&json!({
            "format": FORMAT,
            "version": VERSION,
            "clientVersion": self.initial.session.backend_version,
            "initial": initial,
            "entries": entries,
        }));
        Ok(recording.to_string())
    }
}

/// A recording read from a file, ready to play.
pub struct Recording {
    pub initial: Arc<AppState>,
    /// Milliseconds since the recording began, and what happened.
    pub entries: Vec<(u64, Traffic)>,
}

/// Read a recording file, or say why it is none.
pub fn parse(text: &str) -> Result<Recording, String> {
    let mut file: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if file["format"] != FORMAT {
        return Err("not a client recording".into());
    }
    if file["version"] != VERSION {
        return Err(format!(
            "recording format {}, expected {VERSION}",
            file["version"]
        ));
    }
    let Value::Array(entries) = file["entries"].take() else {
        return Err("the recording is incomplete".into());
    };
    let state = |value: Value| -> Result<Arc<AppState>, String> {
        serde_json::from_value(value)
            .map(Arc::new)
            .map_err(|error| format!("from another client version: {error}"))
    };
    let initial = state(file["initial"].take())?;
    let entries = entries
        .into_iter()
        .map(|mut entry| {
            let at = entry["at"].as_f64().unwrap_or_default().max(0.) as u64;
            let traffic = match entry["kind"].as_str() {
                Some("command") => serde_json::from_value::<AppCommand>(entry["command"].take())
                    .map(|command| Traffic::Command(Arc::new(command))),
                Some("update") => serde_json::from_value::<FrontendUpdate>(entry["update"].take())
                    .map(|update| Traffic::Update(Arc::new(update))),
                Some("snapshot") => {
                    return state(entry["state"].take()).map(|state| (at, Traffic::Snapshot(state)))
                }
                _ => return Err("the recording is incomplete".into()),
            };
            traffic
                .map(|traffic| (at, traffic))
                .map_err(|error| format!("from another client version: {error}"))
        })
        .collect::<Result<_, String>>()?;
    Ok(Recording { initial, entries })
}

/// Where a recording has got to.
pub struct Player {
    recording: Recording,
    pub position: usize,
    /// When it went on from where it stood, and how fast.
    since: Option<(Instant, u64, u32)>,
}

impl Player {
    pub fn new(recording: Recording) -> Self {
        Self {
            recording,
            position: 0,
            since: None,
        }
    }

    pub fn len(&self) -> usize {
        self.recording.entries.len()
    }

    pub fn initial(&self) -> Arc<AppState> {
        self.recording.initial.clone()
    }

    pub fn playing(&self) -> bool {
        self.since.is_some()
    }

    /// Play on from here, `speed` times as fast as it happened.
    pub fn play(&mut self, speed: u32, now: Instant) {
        if self.position < self.len() {
            let at = match self.position {
                0 => 0,
                position => self.recording.entries[position - 1].0,
            };
            self.since = Some((now, at, speed));
        }
    }

    pub fn pause(&mut self) {
        self.since = None;
    }

    pub fn restart(&mut self) {
        self.since = None;
        self.position = 0;
    }

    /// One entry, at once.
    pub fn step(&mut self) -> Option<Traffic> {
        self.pause();
        self.next()
    }

    /// The next entry whose time has come. Playing ends with the last one.
    pub fn due(&mut self, now: Instant) -> Option<Traffic> {
        let (since, from, speed) = self.since?;
        let at = self.recording.entries.get(self.position)?.0;
        let reached = from as f64 + (now - since).as_secs_f64() * 1000. * f64::from(speed);
        (at as f64 <= reached).then(|| self.next()).flatten()
    }

    fn next(&mut self) -> Option<Traffic> {
        let (_, traffic) = self.recording.entries.get(self.position)?.clone();
        self.position += 1;
        if self.position == self.len() {
            self.since = None;
        }
        Some(traffic)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::state::{NavCommand, SettingsEvent, Tab, Theme};
    use std::time::Duration;

    fn file(entries: Value) -> String {
        json!({
            "format": FORMAT,
            "version": VERSION,
            "clientVersion": "1.0.0",
            "initial": AppState::default(),
            "entries": entries,
        })
        .to_string()
    }

    #[test]
    fn plays_back_to_the_state_that_was_recorded() {
        let mut recorder = Recorder::start(Arc::default());
        let theme = Theme::JavaClient;
        recorder.add(&Traffic::Command(Arc::new(
            NavCommand::Select { tab: Tab::Maps }.into(),
        )));
        recorder.add(&Traffic::Event(Arc::new(
            SettingsEvent::ThemeChanged { theme }.into(),
        )));
        assert_eq!(recorder.len(), 2);
        let recording = parse(&recorder.finish().unwrap()).unwrap();
        let mut state = recording.initial.clone();
        assert!(recording.entries[0].1.is_command());
        for (_, traffic) in &recording.entries {
            traffic.step(&mut state);
        }
        assert_eq!(state.settings.theme, theme);
        // Number keys survive the way there and back.
        let mut initial = AppState::default();
        initial.replays.resolved_maps.insert(7, "scmp_009".into());
        let text = Recorder::start(Arc::new(initial)).finish().unwrap();
        let maps = &parse(&text).unwrap().initial.replays.resolved_maps;
        assert_eq!(maps.values().collect::<Vec<_>>(), ["scmp_009"]);
    }

    #[test]
    fn plays_at_the_recorded_pace_and_faster() {
        let select =
            |tab| serde_json::to_value(AppCommand::from(NavCommand::Select { tab })).unwrap();
        let text = file(json!([
            { "at": 100, "kind": "command", "command": select(Tab::Maps) },
            { "at": 300, "kind": "command", "command": select(Tab::Mods) },
        ]));
        let mut player = Player::new(parse(&text).unwrap());
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        player.play(2, start);
        assert!(player.due(after(49)).is_none());
        assert!(player.due(after(50)).is_some());
        assert!(player.due(after(149)).is_none());
        assert!(player.due(after(150)).is_some());
        assert!(!player.playing());
        player.restart();
        assert!(player.step().is_some());
        assert_eq!((player.position, player.len()), (1, 2));
        // From here on, not from the beginning.
        player.play(1, start);
        assert!(player.due(after(199)).is_none());
        assert!(player.due(after(200)).is_some());
    }

    #[test]
    fn refuses_a_file_that_is_not_a_recording() {
        let reason = |text: &str| parse(text).err().unwrap();
        assert_eq!(reason("{}"), "not a client recording");
        let old = file(json!([])).replace("\"version\":1", "\"version\":9");
        assert_eq!(reason(&old), "recording format 9, expected 1");
        assert_eq!(reason(&file(json!(null))), "the recording is incomplete");
    }
}
