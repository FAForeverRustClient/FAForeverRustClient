//! What a map's or mod's folder may be called.

/// Whether `name` is the name of one folder: no separator, no drive, nothing
/// that climbs.
///
/// For a name that came from somewhere else (a lobby, a replay, the API) and
/// is about to be joined to a directory: the result is then always a direct
/// child of that directory. Spaces and punctuation are allowed, because maps
/// uploaded before the vault versioned its folders have them. What is written
/// to the vault is held to the stricter
/// [`is_safe_folder_name`](crate::state::is_safe_folder_name).
pub fn is_plain_folder_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_and_game_folders_are_plain_names() {
        for name in [
            "adaptive_gadostb.v0002",
            "SCCA_Coop_A03.v0023",
            "scmp_009",
            "Phenom Spartiate v2",
            "Seton's Clutch (4v4) [ranked] & more!",
            "neroxis_map_generator_1.7.7_aaa_bbb_ccc",
        ] {
            assert!(is_plain_folder_name(name), "{name:?}");
        }
    }

    #[test]
    fn anything_but_one_folder_is_refused() {
        for name in ["", " ", ".", "..", "../maps", "a/b", r"a\b", "C:", "a\0b"] {
            assert!(!is_plain_folder_name(name), "{name:?}");
        }
    }
}
