//! `.env.local` at the repository's root: a developer's paths and toggles,
//! set once instead of in every new terminal. `pnpm run tauri dev` reads the
//! same file. A variable already set in the terminal wins over it.

use std::path::Path;

/// Set what the file names and the terminal does not. Call before any other
/// thread starts.
pub fn load() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.env.local");
    let Ok(text) = std::fs::read_to_string(file) else {
        return;
    };
    let mut set = Vec::new();
    for (name, value) in variables(&text) {
        if std::env::var_os(name).is_none() {
            std::env::set_var(name, value);
            set.push(name);
        }
    }
    // The names only: a value can be a secret.
    println!(
        "[env] .env.local set {}",
        if set.is_empty() {
            "nothing new".to_owned()
        } else {
            set.join(", ")
        }
    );
}

/// The `NAME=value` lines, as Node reads them for the web client: `#` starts
/// a comment, quotes keep what is between them, and `\n` is a line break in
/// double quotes only.
fn variables(text: &str) -> Vec<(&str, String)> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let line = line.strip_prefix("export ").unwrap_or(line);
            let (name, value) = line.split_once('=')?;
            let name = name.trim();
            if name.is_empty() || name.starts_with('#') || name.contains(char::is_whitespace) {
                return None;
            }
            let value = value.trim();
            let quoted = |quote: char| value.strip_prefix(quote)?.split_once(quote);
            let value = if let Some((inner, _)) = quoted('"') {
                inner.replace("\\n", "\n")
            } else if let Some((inner, _)) = quoted('\'').or_else(|| quoted('`')) {
                inner.to_owned()
            } else {
                value
                    .split('#')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_owned()
            };
            Some((name, value))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_names_comments_and_quotes() {
        let text = "# FAF_LOG=off\r\nFAF_FAKE_AUTH=1 # offline\n\
                    export FAF_LANG = de\nFAF_GAME_PATH=C:\\new\\game.exe\n\
                    A=\"one\\ntwo\"\nB='C:\\new # not a comment'\nEMPTY=\nno line\n";
        let expected = [
            ("FAF_FAKE_AUTH", "1"),
            ("FAF_LANG", "de"),
            ("FAF_GAME_PATH", "C:\\new\\game.exe"),
            ("A", "one\ntwo"),
            ("B", "C:\\new # not a comment"),
            ("EMPTY", ""),
        ];
        assert_eq!(
            variables(text),
            expected.map(|(name, value)| (name, value.to_owned()))
        );
    }
}
