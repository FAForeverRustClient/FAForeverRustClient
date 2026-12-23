//! Presets for the lobby of a custom game: named sets of its map, options, mods
//! and unit restrictions. The lobby makes them and reads them; the client keeps
//! them, passes them on and starts a game with one (`services::lobby_link` in
//! `faf-app`).

use super::*;

/// Caps for saved lobby presets, like those for the other saved sets.
const MAX_LOBBY_PRESETS: usize = 64;
const MAX_LOBBY_PRESET_NAME_CHARS: usize = 64;
const MAX_LOBBY_PRESET_SETUP_BYTES: usize = 16 * 1024;

/// A named setup of a custom game's lobby.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LobbyPreset {
    pub name: String,
    /// A JSON object: `map` (scenario file), `options` (values by key), `mods`
    /// (uids) and `restrictions` (keys). Which options there are is the game's
    /// business, so the text is kept as the lobby wrote it.
    pub setup: String,
}

impl LobbyPreset {
    /// The setup as the lobby gets it, or `None` if it is no JSON object.
    pub fn setup_json(&self) -> Option<serde_json::Value> {
        serde_json::from_str(&self.setup)
            .ok()
            .filter(serde_json::Value::is_object)
    }
}

/// Drop what is unreadable, too long or there twice. The first of a name wins,
/// as for the mod presets.
pub(super) fn normalize_lobby_presets(presets: Vec<LobbyPreset>) -> Vec<LobbyPreset> {
    let mut normalized: Vec<LobbyPreset> = Vec::new();
    for preset in presets {
        let name: String = preset
            .name
            .trim()
            .chars()
            .take(MAX_LOBBY_PRESET_NAME_CHARS)
            .collect();
        if name.is_empty()
            || preset.setup.len() > MAX_LOBBY_PRESET_SETUP_BYTES
            || preset.setup_json().is_none()
            || normalized
                .iter()
                .any(|existing| same_entry(&existing.name, &name))
        {
            continue;
        }
        normalized.push(LobbyPreset {
            name,
            setup: preset.setup,
        });
        if normalized.len() == MAX_LOBBY_PRESETS {
            break;
        }
    }
    normalized
}

/// The event that saves one lobby preset, in place of one of the same name.
pub fn lobby_preset_saved(settings: &SettingsState, preset: LobbyPreset) -> SettingsEvent {
    let mut next = settings.clone();
    let presets = &mut next.browsing.lobby_presets;
    match presets
        .iter_mut()
        .find(|existing| same_entry(&existing.name, &preset.name))
    {
        // An unreadable one must not take the good one's place.
        Some(existing) if preset.setup_json().is_some() => *existing = preset,
        Some(_) => {}
        None => presets.push(preset),
    }
    SettingsEvent::BrowsingChanged {
        preferences: Box::new(next.normalized().browsing),
    }
}

/// The event that deletes the lobby preset called `name`.
pub fn lobby_preset_deleted(settings: &SettingsState, name: &str) -> SettingsEvent {
    let mut next = settings.clone();
    next.browsing
        .lobby_presets
        .retain(|preset| !same_entry(&preset.name, name));
    SettingsEvent::BrowsingChanged {
        preferences: Box::new(next.normalized().browsing),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset(name: &str, setup: &str) -> LobbyPreset {
        LobbyPreset {
            name: name.into(),
            setup: setup.into(),
        }
    }

    fn apply(settings: &mut SettingsState, event: SettingsEvent) {
        let SettingsEvent::BrowsingChanged { preferences } = event else {
            panic!("a preset belongs to the browsing group");
        };
        settings.browsing = *preferences;
    }

    #[test]
    fn a_preset_replaces_the_one_of_its_name_in_place() {
        let mut settings = SettingsState::default();
        for (name, setup) in [("Cup", "{}"), ("Duel", "{}"), (" cup ", r#"{"mods":[]}"#)] {
            let event = lobby_preset_saved(&settings, preset(name, setup));
            apply(&mut settings, event);
        }
        assert_eq!(
            settings.browsing.lobby_presets,
            [preset("cup", r#"{"mods":[]}"#), preset("Duel", "{}")]
        );
        let event = lobby_preset_deleted(&settings, "CUP");
        apply(&mut settings, event);
        assert_eq!(settings.browsing.lobby_presets, [preset("Duel", "{}")]);
    }

    #[test]
    fn what_is_no_setup_is_dropped_and_replaces_nothing() {
        let mut settings = SettingsState::default();
        let long = format!(
            r#"{{"map":"{}"}}"#,
            "x".repeat(MAX_LOBBY_PRESET_SETUP_BYTES)
        );
        for (name, setup) in [
            ("Cup", "{}"),
            ("Cup", "[1]"),
            ("a", "no"),
            ("b", &long),
            (" ", "{}"),
        ] {
            let event = lobby_preset_saved(&settings, preset(name, setup));
            apply(&mut settings, event);
        }
        assert_eq!(settings.browsing.lobby_presets, [preset("Cup", "{}")]);
    }
}
