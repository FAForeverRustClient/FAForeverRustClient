//! Named map generator commands and session-wide run tracking.
//!
//! Mirrors `ui/src/features/maps/generatorCommands.ts` and
//! `ui/src/shared/generatorPresets.ts`.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use faf_domain::state::{GenerationType, GeneratorOptions, GeneratorStatus, MapGeneratorCommand};
use gpui_kit::{App, Entity};

use crate::core::Core;

/// Display metadata for each [`GenerationType`], matching the Java client's
/// `game.generateMap.*` labels.
pub(super) const GENERATION_TYPES: [(GenerationType, &str, &str); 4] = [
    (
        GenerationType::Casual,
        "maps.generate.kind.casual",
        "maps.generate.kind.casualHint",
    ),
    (
        GenerationType::Tournament,
        "maps.generate.kind.tournament",
        "maps.generate.kind.tournamentHint",
    ),
    (
        GenerationType::Blind,
        "maps.generate.kind.blind",
        "maps.generate.kind.blindHint",
    ),
    (
        GenerationType::Unexplored,
        "maps.generate.kind.unexplored",
        "maps.generate.kind.unexploredHint",
    ),
];

pub(super) fn generation_type_label_key(kind: GenerationType) -> &'static str {
    GENERATION_TYPES
        .iter()
        .find(|(entry, _, _)| *entry == kind)
        .map_or("maps.generate.kind.casual", |(_, label, _)| *label)
}

/// Session-wide request id counter for [`MapGeneratorCommand::SavePreset`].
static NEXT_PRESET_SAVE: AtomicU32 = AtomicU32::new(1);

#[derive(Default)]
struct RunTracker {
    runs_begun: u64,
    was_busy: bool,
    next_id: u64,
    last_run: Option<(u64, MapGeneratorCommand, u64)>,
}

fn tracker() -> &'static Mutex<RunTracker> {
    static TRACKER: OnceLock<Mutex<RunTracker>> = OnceLock::new();
    TRACKER.get_or_init(|| Mutex::new(RunTracker::default()))
}

/// Record a generator status observation so [`command_of_current_run`] knows
/// whether another run has started since the last one dispatched from here.
///
/// Idempotent across repeated calls with the same busy state, so both the
/// generator dialog and the Maps tab can call it whenever `Slice::MapGenerator`
/// changes.
pub(in crate::views) fn note_status_change(status: &GeneratorStatus) {
    let busy = status.is_busy();
    let mut guard = tracker()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    if busy && !guard.was_busy {
        guard.runs_begun += 1;
    }
    guard.was_busy = busy;
}

/// Record that a run started through [`start_run_and_wait`] has finished.
/// If its busy transition coalesced away before any UI observer saw it, count
/// the run now so [`command_of_current_run`] still attributes the failure to it.
pub(super) fn note_run_finished(run_id: u64) {
    let mut guard = tracker()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    if let Some((id, _, begun_before)) = &guard.last_run {
        if *id == run_id && guard.runs_begun == *begun_before {
            guard.runs_begun += 1;
        }
    }
}

fn record_started_run(core: &Entity<Core>, command: &MapGeneratorCommand, cx: &App) -> u64 {
    let current_busy = core
        .read(cx)
        .read(|state| state.map_generator.status.is_busy());
    let mut guard = tracker()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    guard.was_busy = current_busy;
    guard.next_id += 1;
    let id = guard.next_id;
    let begun_before = guard.runs_begun;
    guard.last_run = Some((id, command.clone(), begun_before));
    id
}

/// Dispatch a generation run and remember it so a failure can retry it even
/// after the dialog has closed.
pub(in crate::views) fn start_run(core: &Entity<Core>, command: MapGeneratorCommand, cx: &App) {
    let _ = record_started_run(core, &command, cx);
    core.read(cx).dispatch(command);
}

/// Dispatch a generation run and return its run id plus a future that resolves
/// once the backend command finishes (even if `Preparing` and the terminal
/// status coalesced into a single `StateChanged` batch).
pub(super) fn start_run_and_wait(
    core: &Entity<Core>,
    command: MapGeneratorCommand,
    cx: &App,
) -> (
    u64,
    impl std::future::Future<Output = Result<(), String>> + 'static,
) {
    let run_id = record_started_run(core, &command, cx);
    let done = core.read(cx).dispatch_and_wait(command);
    (run_id, done)
}

/// The command that started the run the status describes, when it was sent from
/// here and no other run has begun since.
pub(in crate::views) fn command_of_current_run() -> Option<MapGeneratorCommand> {
    let guard = tracker()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let (_, command, begun_before) = guard.last_run.as_ref()?;
    (guard.runs_begun == begun_before + 1).then(|| command.clone())
}

pub(super) fn load_options(core: &Entity<Core>, version: Option<String>, cx: &App) {
    core.read(cx)
        .dispatch(MapGeneratorCommand::LoadOptions { version });
}

pub(super) fn set_options(core: &Entity<Core>, options: GeneratorOptions, cx: &App) {
    core.read(cx)
        .dispatch(MapGeneratorCommand::SetOptions { options });
}

pub(super) fn load_presets(core: &Entity<Core>, cx: &App) {
    core.read(cx).dispatch(MapGeneratorCommand::LoadPresets);
}

pub(super) fn save_preset(
    core: &Entity<Core>,
    name: String,
    options: GeneratorOptions,
    cx: &App,
) -> u32 {
    let request_id = NEXT_PRESET_SAVE.fetch_add(1, Ordering::Relaxed);
    core.read(cx).dispatch(MapGeneratorCommand::SavePreset {
        name,
        options,
        request_id,
    });
    request_id
}

pub(super) fn rename_preset(core: &Entity<Core>, name: String, new_name: String, cx: &App) {
    core.read(cx)
        .dispatch(MapGeneratorCommand::RenamePreset { name, new_name });
}

pub(super) fn delete_preset(core: &Entity<Core>, name: String, cx: &App) {
    core.read(cx)
        .dispatch(MapGeneratorCommand::DeletePreset { name });
}

pub(super) fn preflight(core: &Entity<Core>, options: GeneratorOptions, cx: &App) {
    core.read(cx)
        .dispatch(MapGeneratorCommand::Preflight { options });
}

pub(super) fn decode_names(core: &Entity<Core>, map_names: Vec<String>, cx: &App) {
    if !map_names.is_empty() {
        core.read(cx)
            .dispatch(MapGeneratorCommand::DecodeNames { map_names });
    }
}

pub(super) fn load_previews(core: &Entity<Core>, map_names: Vec<String>, cx: &App) {
    if !map_names.is_empty() {
        core.read(cx)
            .dispatch(MapGeneratorCommand::LoadPreviews { map_names });
    }
}

pub(super) fn load_help(core: &Entity<Core>, version: Option<String>, cx: &App) {
    core.read(cx)
        .dispatch(MapGeneratorCommand::LoadHelp { version });
}

pub(super) fn cancel(core: &Entity<Core>, cx: &App) {
    core.read(cx).dispatch(MapGeneratorCommand::Cancel);
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, MutexGuard, OnceLock};

    use faf_domain::state::{GeneratorOptions, GeneratorStatus, MapGeneratorCommand};

    use super::{command_of_current_run, note_status_change, tracker};

    fn lock_tracker_tests() -> MutexGuard<'static, ()> {
        static TEST_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        TEST_LOCK
            .get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    #[test]
    fn current_run_tracks_only_the_run_started_here() {
        let _guard = lock_tracker_tests();
        {
            let mut guard = tracker()
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            guard.runs_begun = 0;
            guard.was_busy = false;
            guard.next_id = 1;
            guard.last_run = Some((
                1,
                MapGeneratorCommand::Generate {
                    options: GeneratorOptions::default(),
                },
                0,
            ));
        }

        // Before the run turns busy, it has not begun yet.
        assert!(command_of_current_run().is_none());

        // Our run starts and fails.
        note_status_change(&GeneratorStatus::Preparing);
        note_status_change(&GeneratorStatus::Downloading {
            version: "1.22.2".into(),
            downloaded_bytes: 0,
            total_bytes: None,
        });
        note_status_change(&GeneratorStatus::Failed {
            reason: "offline".into(),
        });
        super::note_run_finished(1);
        assert!(matches!(
            command_of_current_run(),
            Some(MapGeneratorCommand::Generate { .. })
        ));

        // Another run starts elsewhere (e.g. replay details) and fails.
        note_status_change(&GeneratorStatus::ResolvingVersion);
        note_status_change(&GeneratorStatus::Failed {
            reason: "code 1".into(),
        });
        assert!(command_of_current_run().is_none());
    }

    #[test]
    fn coalesced_fast_run_is_still_retryable() {
        let _guard = lock_tracker_tests();
        {
            let mut guard = tracker()
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            guard.runs_begun = 5;
            guard.was_busy = false;
            guard.next_id = 2;
            guard.last_run = Some((
                2,
                MapGeneratorCommand::GenerateNamed {
                    map_name: "neroxis_map_generator_1.12.0_aaaa".into(),
                },
                5,
            ));
        }

        // Busy state coalesced away; only the failure was observed.
        note_status_change(&GeneratorStatus::Failed {
            reason: "offline".into(),
        });
        super::note_run_finished(2);
        assert!(matches!(
            command_of_current_run(),
            Some(MapGeneratorCommand::GenerateNamed { .. })
        ));
    }
}
