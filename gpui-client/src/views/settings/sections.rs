//! Settings sections, notification section routing, and live settings search.
//!
//! Ports `ui/src/features/settings/sections.ts`, `settingsNavigation.ts`, and
//! `settingsSearch.ts`.

use std::collections::BTreeMap;

use faf_domain::state::SettingsSection;

use crate::i18n::t;

/// Keep the same groups and order as the classic client.
pub const SECTION_ORDER: [SettingsSection; 11] = [
    SettingsSection::General,
    SettingsSection::Appearance,
    SettingsSection::Account,
    SettingsSection::Updates,
    SettingsSection::Chat,
    SettingsSection::Notifications,
    SettingsSection::Game,
    SettingsSection::Paths,
    SettingsSection::Cache,
    SettingsSection::Connectivity,
    SettingsSection::Diagnostics,
];

pub fn category(section: SettingsSection) -> Option<&'static str> {
    match section {
        SettingsSection::General => Some("settings.updates.client"),
        SettingsSection::Chat => Some("settings.category.social"),
        SettingsSection::Game => Some("settings.page.game.title"),
        SettingsSection::Diagnostics => Some("settings.category.advanced"),
        _ => None,
    }
}

/// Metadata for one Settings sidebar section.
#[derive(Clone, Copy)]
pub struct SectionMeta {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub keywords: &'static str,
    pub icon: &'static str,
}

pub fn section_meta(section: SettingsSection) -> SectionMeta {
    match section {
        SettingsSection::Updates => SectionMeta {
            id: "updates",
            title: "settings.section.updates.title",
            description: "settings.section.updates.description",
            keywords: "settings.section.updates.keywords",
            icon: "download",
        },
        SettingsSection::General => SectionMeta {
            id: "general",
            title: "settings.page.general.title",
            description: "settings.page.general.description",
            keywords: "settings.section.general.keywords",
            icon: "settings",
        },
        SettingsSection::Appearance => SectionMeta {
            id: "appearance",
            title: "settings.page.appearance.title",
            description: "settings.page.appearance.description",
            keywords: "settings.section.appearance.keywords",
            icon: "eye",
        },
        SettingsSection::Chat => SectionMeta {
            id: "chat",
            title: "settings.page.chat.title",
            description: "settings.page.chat.description",
            keywords: "settings.section.chat.keywords",
            icon: "chat",
        },
        SettingsSection::Notifications => SectionMeta {
            id: "notifications",
            title: "settings.page.notifications.title",
            description: "settings.page.notifications.description",
            keywords: "settings.section.notifications.keywords",
            icon: "bell",
        },
        SettingsSection::Account => SectionMeta {
            id: "account",
            title: "settings.page.account.title",
            description: "settings.page.account.description",
            keywords: "settings.section.account.keywords",
            icon: "user",
        },
        SettingsSection::Game => SectionMeta {
            id: "game",
            title: "settings.page.game.title",
            description: "settings.page.game.description",
            keywords: "settings.section.game.keywords",
            icon: "play",
        },
        SettingsSection::Paths => SectionMeta {
            id: "paths",
            title: "settings.page.paths.title",
            description: "settings.page.paths.description",
            keywords: "settings.section.paths.keywords",
            icon: "folder",
        },
        SettingsSection::Cache => SectionMeta {
            id: "cache",
            title: "settings.page.cache.title",
            description: "settings.page.cache.description",
            keywords: "settings.section.gameCache.keywords",
            icon: "drive",
        },
        SettingsSection::Connectivity => SectionMeta {
            id: "connectivity",
            title: "settings.page.connectivity.title",
            description: "settings.page.connectivity.description",
            keywords: "settings.section.connectivity.keywords",
            icon: "globe",
        },
        SettingsSection::Diagnostics => SectionMeta {
            id: "diagnostics",
            title: "settings.page.diagnostics.title",
            description: "settings.page.diagnostics.description",
            keywords: "settings.section.diagnostics.keywords",
            icon: "activity",
        },
    }
}

fn section_index(section: SettingsSection) -> usize {
    match section {
        SettingsSection::General => 0,
        SettingsSection::Appearance => 1,
        SettingsSection::Chat => 2,
        SettingsSection::Notifications => 3,
        SettingsSection::Account => 4,
        SettingsSection::Game => 5,
        SettingsSection::Paths => 6,
        SettingsSection::Cache => 7,
        SettingsSection::Connectivity => 8,
        SettingsSection::Diagnostics => 9,
        SettingsSection::Updates => 10,
    }
}

/// Reference-counted search index over translated settings phrases, matching
/// `settingsSearch.ts`.
#[derive(Default, Clone, Debug)]
pub struct SettingsSearchIndex {
    entries: [BTreeMap<String, usize>; 11],
}

impl SettingsSearchIndex {
    /// Build a complete translated index for the active language across all 11
    /// sections (titles, descriptions, keywords, group headings, row labels,
    /// hints, and option labels).
    pub fn build_for_current_language() -> Self {
        let mut index = Self::default();
        for section in SECTION_ORDER {
            let meta = section_meta(section);
            index.add(section, &t(meta.title));
            index.add(section, &t(meta.description));
            index.add(section, &t(meta.keywords));
            for &key in section_search_keys(section) {
                index.add(section, &t(key));
            }
        }
        // Language names are shown verbatim in the General language picker.
        for name in [
            "English",
            "Deutsch",
            "Fran\u{00e7}ais",
            "\u{0420}\u{0443}\u{0441}\u{0441}\u{043a}\u{0438}\u{0439}",
            "Espa\u{00f1}ol",
            "Polski",
        ] {
            index.add(SettingsSection::General, name);
        }
        index
    }

    pub fn add(&mut self, section: SettingsSection, text: &str) {
        let phrase = text.trim().to_lowercase();
        if phrase.is_empty() {
            return;
        }
        *self.entries[section_index(section)]
            .entry(phrase)
            .or_insert(0) += 1;
    }

    #[cfg(test)]
    pub fn remove(&mut self, section: SettingsSection, text: &str) {
        let phrase = text.trim().to_lowercase();
        let bucket = &mut self.entries[section_index(section)];
        if let Some(count) = bucket.get_mut(&phrase) {
            if *count <= 1 {
                bucket.remove(&phrase);
            } else {
                *count -= 1;
            }
        }
    }

    /// Whether `section` matches `query`. Hyphens and underscores are flattened
    /// on both sides so "auto-join" and "auto join" match identically.
    pub fn section_matches(&self, section: SettingsSection, query: &str) -> bool {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return true;
        }
        let bucket = &self.entries[section_index(section)];
        if bucket.is_empty() {
            return false;
        }
        let query = Query::new(query);
        bucket.keys().any(|phrase| query.matches(phrase))
    }

    pub fn matching_sections(&self, query: &str) -> Vec<SettingsSection> {
        SECTION_ORDER
            .into_iter()
            .filter(|&section| self.section_matches(section, query))
            .collect()
    }
}

fn flatten(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '_'))
        .collect()
}

pub fn companion_matches(text: &str) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    let query = Query::new(text);
    section_search_keys(SettingsSection::Game)
        .iter()
        .any(|key| {
            (*key == "settings.game.group.companions"
                || key.starts_with("settings.game.companions."))
                && query.matches(&t(key))
        })
}

pub fn performance_matches(text: &str) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    let query = Query::new(text);
    section_search_keys(SettingsSection::Diagnostics)
        .iter()
        .any(|key| key.starts_with("settings.perf.") && query.matches(&t(key)))
}

/// Whether any of the given translation keys matches the active search query.
/// Used to auto-expand only the collapsed fold that actually contains a match.
pub fn keys_match(text: &str, keys: &[&str]) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    let query = Query::new(text);
    keys.iter().any(|key| query.matches(&t(key)))
}

/// Check if `needle` appears as a whole word in `haystack` (both lowercase).
/// Prevents short acronyms like `ram` from matching inside `frame` or `program`.
fn contains_whole_word(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || n.len() > h.len() {
        return false;
    }
    let mut offset = 0;
    while let Some(pos) = haystack[offset..].find(needle) {
        let start = offset + pos;
        let end = start + n.len();
        let before_ok = start == 0 || !h[start - 1].is_ascii_alphanumeric();
        let after_ok = end == h.len() || !h[end].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        offset = start + 1;
    }
    false
}

pub struct Query {
    text: String,
    raw_lower: String,
    short_acronym: bool,
    alternatives: Vec<String>,
}

const SYNONYMS: &[(&str, &[&str])] = &[
    ("gameversions", &["settings.game.knownVersions"]),
    (
        "nativeclient",
        &[
            "settings.updates.useNativeClient",
            "settings.updates.client",
        ],
    ),
    ("zoom", &["settings.appearance.interfaceScale"]),
    ("uiscale", &["settings.appearance.interfaceScale"]),
    ("4k", &["settings.appearance.interfaceScale"]),
    ("dpi", &["settings.appearance.interfaceScale"]),
    ("autologin", &["settings.general.autoLogin.label"]),
    ("hotkey", &["settings.general.navigation.backKey.label"]),
    ("escape", &["settings.general.navigation.backKey.label"]),
    ("backspace", &["settings.general.navigation.backKey.label"]),
    ("backkey", &["settings.general.navigation.backKey.label"]),
    ("fps", &["settings.perf.title"]),
    (
        "cpu",
        &["settings.game.mapGeneratorInstances", "settings.perf.title"],
    ),
    (
        "ram",
        &["settings.game.mapGeneratorInstances", "settings.perf.title"],
    ),
    ("beta", &["settings.updates.includePreReleases"]),
    ("notificationsound", &["settings.notifications.volume"]),
    ("monitor", &["settings.notifications.desktopMonitor"]),
    (
        "classicclient",
        &[
            "settings.updates.useClassicClient",
            "settings.updates.client",
        ],
    ),
    (
        "logout",
        &["settings.account.session", "settings.account.logOut"],
    ),
    (
        "signout",
        &["settings.account.session", "settings.account.logOut"],
    ),
];

impl Query {
    pub fn new(input: &str) -> Self {
        let raw_lower = input.trim().to_lowercase();
        let text = flatten(input);
        let short_acronym = matches!(text.as_str(), "ram" | "cpu" | "fps" | "dpi");
        let mut alternatives = Vec::new();
        if text.len() >= 2 {
            for &(alias, keys) in SYNONYMS {
                let matched = if alias.len() <= 3 || text.len() < 4 {
                    alias == text
                } else {
                    alias == text || alias.starts_with(&text)
                };
                if matched {
                    for &key in keys {
                        let resolved = flatten(&t(key));
                        if !resolved.is_empty() && !alternatives.contains(&resolved) {
                            alternatives.push(resolved);
                        }
                    }
                }
            }
        }
        Self {
            text,
            raw_lower,
            short_acronym,
            alternatives,
        }
    }

    pub fn matches(&self, value: &str) -> bool {
        if self.text.is_empty() {
            return false;
        }
        let direct = if self.short_acronym {
            contains_whole_word(&value.to_lowercase(), &self.raw_lower)
        } else {
            flatten(value).contains(&self.text)
        };
        if direct {
            return true;
        }
        if self.alternatives.is_empty() {
            return false;
        }
        let phrase = flatten(value);
        self.alternatives.iter().any(|alias| phrase.contains(alias))
    }
}

// Generated from the labels and options in the panels, including folded groups.
include!(concat!(env!("OUT_DIR"), "/settings_keys.rs"));

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n;

    #[test]
    fn notification_sections_map_backend_names() {
        assert_eq!(
            crate::notifications::settings_section_for_notification("paths"),
            Some(SettingsSection::Paths)
        );
        assert_eq!(
            crate::notifications::settings_section_for_notification("folders"),
            Some(SettingsSection::Paths)
        );
        assert_eq!(
            crate::notifications::settings_section_for_notification("gameCache"),
            Some(SettingsSection::Cache)
        );
        assert_eq!(
            crate::notifications::settings_section_for_notification("updates"),
            Some(SettingsSection::Updates)
        );
        assert_eq!(
            crate::notifications::settings_section_for_notification("discord"),
            Some(SettingsSection::Account)
        );
        assert_eq!(
            crate::notifications::settings_section_for_notification("debugWindows"),
            Some(SettingsSection::Diagnostics)
        );
        assert_eq!(
            crate::notifications::settings_section_for_notification("somethingElse"),
            None
        );
    }

    #[test]
    fn search_index_matches_case_insensitively_and_flattens_punctuation() {
        let mut index = SettingsSearchIndex::default();
        index.add(SettingsSection::Appearance, "Sidebar width");
        index.add(SettingsSection::Chat, "Auto-join #newbie channel");

        assert!(index.section_matches(SettingsSection::Appearance, "sidebar"));
        assert!(index.section_matches(SettingsSection::Appearance, "WIDTH"));
        assert!(!index.section_matches(SettingsSection::Appearance, "wine prefix"));

        assert!(index.section_matches(SettingsSection::Chat, "auto-join"));
        assert!(index.section_matches(SettingsSection::Chat, "auto join"));
        assert!(index.section_matches(SettingsSection::Cache, ""));
        assert!(index.section_matches(SettingsSection::Cache, "   "));
    }

    #[test]
    fn search_index_reference_counts_shared_phrases_and_ignores_blank() {
        let mut index = SettingsSearchIndex::default();
        index.add(SettingsSection::Chat, "Visible history");
        index.add(SettingsSection::Chat, "Visible history");
        index.remove(SettingsSection::Chat, "Visible history");
        assert!(index.section_matches(SettingsSection::Chat, "visible history"));
        index.remove(SettingsSection::Chat, "Visible history");
        assert!(!index.section_matches(SettingsSection::Chat, "visible history"));

        index.add(SettingsSection::Game, "   ");
        assert!(!index.section_matches(SettingsSection::Game, "anything"));
    }

    #[test]
    fn built_index_finds_expected_sections_in_english() {
        let _guard = i18n::lock_language();
        i18n::set_language("en");
        let index = SettingsSearchIndex::build_for_current_language();
        assert!(index.section_matches(SettingsSection::General, "back key"));
        assert!(index.section_matches(SettingsSection::General, "backspace"));
        assert!(index.section_matches(SettingsSection::General, "escape"));
        assert!(index.section_matches(SettingsSection::General, "24-hour"));
        assert!(!index.section_matches(SettingsSection::Chat, "24-hour"));
        assert!(index.section_matches(SettingsSection::Updates, "classic client"));
        assert!(index.section_matches(SettingsSection::Updates, "beta"));
        assert!(index.section_matches(SettingsSection::Appearance, "zoom"));
        assert!(index.section_matches(SettingsSection::Appearance, "UI scale"));
        assert!(index.section_matches(SettingsSection::Appearance, "sidebar width"));
        assert!(index.section_matches(SettingsSection::Notifications, "bottom right"));
        assert!(index.section_matches(SettingsSection::Notifications, "notification sound"));
        assert!(index.section_matches(SettingsSection::Account, "log out"));
        assert!(index.section_matches(SettingsSection::Account, "steam status"));
        assert!(companion_matches("Start in"));
        assert!(!companion_matches("Force CPU affinity"));
        assert!(index.section_matches(SettingsSection::Game, "CPU"));
        assert!(index.section_matches(SettingsSection::Game, "RAM"));
        assert!(index.section_matches(SettingsSection::Diagnostics, "CPU"));
        assert!(index.section_matches(SettingsSection::Diagnostics, "RAM"));
        assert!(!Query::new("RAM").matches("Borderless window frame"));
        assert!(!Query::new("RAM").matches("Companion programs"));
        assert!(Query::new("dra").matches("Your turn to draft"));
        assert!(Query::new("UI").matches("UI scale"));
        assert!(index.section_matches(SettingsSection::Cache, "game versions"));
        assert!(index.section_matches(SettingsSection::Connectivity, "pioneer"));
        assert!(index.section_matches(SettingsSection::Chat, "auto join"));
        assert!(index.section_matches(SettingsSection::Cache, "beta"));
        assert!(index.section_matches(SettingsSection::Cache, "generated maps"));
        assert!(index.section_matches(SettingsSection::Cache, "image cache"));
        assert!(index.section_matches(SettingsSection::General, "Deutsch"));
    }

    #[test]
    fn all_section_meta_and_search_keys_resolve_in_english() {
        let _guard = i18n::lock_language();
        i18n::set_language("en");
        for section in SECTION_ORDER {
            let meta = section_meta(section);
            for key in [meta.title, meta.description, meta.keywords] {
                let text = t(key);
                assert!(!text.is_empty() && text != key, "missing key {key}");
            }
            for &key in section_search_keys(section) {
                let text = t(key);
                assert!(!text.is_empty() && text != key, "missing key {key}");
            }
        }
    }
}
