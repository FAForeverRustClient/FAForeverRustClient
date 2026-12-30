//! Native-only colour overrides for one built-in theme. No CSS engine,
//! assets, external references, file watching or reads during rendering.
use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use faf_domain::state::Theme;
use gpui_kit::{App, Global, Hsla};

use super::{luminance, strip_comments, theme_name, theme_vars, Tokens};

const MAX_BYTES: u64 = 32 * 1024;
type Colors = HashMap<String, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    File,
    Format,
    Contrast,
}

#[derive(Default)]
pub struct CustomTheme {
    saved: Option<(Theme, Tokens)>,
    pub busy: bool,
    pub error: Option<Failure>,
}
impl Global for CustomTheme {}

impl CustomTheme {
    pub fn base(&self) -> Option<Theme> {
        self.saved.as_ref().map(|(base, _)| *base)
    }
}

fn location() -> PathBuf {
    faf_app::infra::settings_file::resolve_path().with_file_name("custom-theme.json")
}

fn read(path: &Path) -> Result<String, Failure> {
    let meta = fs::symlink_metadata(path).map_err(|_| Failure::File)?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(Failure::File);
    }
    let mut text = String::new();
    fs::File::open(path)
        .map_err(|_| Failure::File)?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|_| Failure::File)?;
    if text.len() as u64 > MAX_BYTES {
        return Err(Failure::File);
    }
    Ok(text)
}

fn parse(css: &str) -> Result<Colors, Failure> {
    let clean = strip_comments(css.trim_start_matches('\u{feff}'));
    let body = clean
        .trim()
        .strip_prefix(":root")
        .and_then(|rest| rest.trim().strip_prefix('{'))
        .and_then(|rest| rest.strip_suffix('}'))
        .ok_or(Failure::Format)?;
    let mut colors = Colors::new();
    for declaration in body.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let (key, value) = declaration.split_once(':').ok_or(Failure::Format)?;
        if colors
            .insert(key.trim().to_owned(), value.trim().to_owned())
            .is_some()
        {
            return Err(Failure::Format);
        }
    }
    Ok(colors)
}

fn validate(base: Theme, colors: &Colors) -> Result<Tokens, Failure> {
    let mut vars = theme_vars(theme_name(base));
    if colors.is_empty()
        || colors.iter().any(|(key, value)| {
            !key.starts_with("--color-")
                || !vars.contains_key(key)
                || value.len() != 7
                || !value.starts_with('#')
                || !value.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
        })
    {
        return Err(Failure::Format);
    }
    vars.extend(colors.clone());
    let tokens = Tokens::from_vars(&vars);
    let readable = |a: Hsla, b: Hsla| {
        let a = luminance(a);
        let b = luminance(b);
        (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5
    };
    if ![
        tokens.bg,
        tokens.sidebar,
        tokens.surface,
        tokens.surface_raised,
        tokens.surface_hover,
    ]
    .into_iter()
    .all(|bg| readable(tokens.text, bg))
        || !readable(tokens.accent, tokens.accent_contrast)
        || [tokens.muted, tokens.subtle]
            .into_iter()
            .any(|fg| !readable(fg, tokens.bg) || !readable(fg, tokens.surface))
    {
        return Err(Failure::Contrast);
    }
    Ok(tokens)
}

fn restore(path: &Path) -> Result<Option<(Theme, Tokens)>, Failure> {
    if !path.try_exists().map_err(|_| Failure::File)? {
        return Ok(None);
    }
    let (base, colors) = serde_json::from_str(&read(path)?).map_err(|_| Failure::Format)?;
    Ok(Some((base, validate(base, &colors)?)))
}

// Save only validated colour pairs. Neither the source path nor CSS comments
// leave the importer, and a bad replacement keeps the last working palette.
fn save(
    path: &Path,
    source: Option<&Path>,
    base: Theme,
) -> Result<Option<(Theme, Tokens)>, Failure> {
    let Some(source) = source else {
        return match fs::remove_file(path) {
            Ok(()) => Ok(None),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(Failure::File),
        };
    };
    let colors = parse(&read(source)?)?;
    let tokens = validate(base, &colors)?;
    let bytes = serde_json::to_vec(&(base, &colors)).map_err(|_| Failure::Format)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(Failure::File);
    }
    let dir = path.parent().ok_or(Failure::File)?;
    fs::create_dir_all(dir).map_err(|_| Failure::File)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| Failure::File)?;
    tmp.write_all(&bytes).map_err(|_| Failure::File)?;
    tmp.persist(path).map_err(|_| Failure::File)?;
    Ok(Some((base, tokens)))
}

pub fn palette(theme: Theme, cx: &App) -> Tokens {
    if let Some((base, tokens)) = cx
        .try_global::<CustomTheme>()
        .and_then(|s| s.saved.as_ref())
    {
        if *base == theme {
            return tokens.clone();
        }
    }
    Tokens::for_theme(theme)
}

pub fn install_startup(cx: &mut App) {
    let mut state = CustomTheme::default();
    match restore(&location()) {
        Ok(saved) => state.saved = saved,
        Err(error) => state.error = Some(error),
    }
    cx.set_global(state);
    palette(Theme::ForgeDark, cx).install(cx);
}

pub fn change(
    source: Option<PathBuf>,
    base: Theme,
    core: gpui_kit::Entity<crate::core::Core>,
    cx: &mut App,
) {
    let state = cx.global_mut::<CustomTheme>();
    if state.busy {
        return;
    }
    state.busy = true;
    state.error = None;
    cx.refresh_windows();
    let job = cx
        .background_executor()
        .spawn(async move { save(&location(), source.as_deref(), base) });
    cx.spawn(async move |cx| {
        let result = job.await;
        cx.update(|cx| {
            let state = cx.global_mut::<CustomTheme>();
            state.busy = false;
            match result {
                Ok(saved) => state.saved = saved,
                Err(error) => {
                    state.error = Some(error);
                    cx.refresh_windows();
                    return;
                }
            }
            let (theme, density, motion) = core.read(cx).read(|s| {
                (
                    s.settings.theme,
                    s.settings.appearance.density,
                    s.settings.appearance.reduce_motion,
                )
            });
            palette(theme, cx)
                .with_density(density)
                .with_reduce_motion(motion)
                .install(cx);
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_colors_persist_without_the_source_and_reject_bad_replacements() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("palette.css");
        let saved = dir.path().join("custom-theme.json");
        let base = Theme::ForgeDark;
        fs::write(&file, include_str!("../../examples/slate.css")).unwrap();
        let (_, first) = save(&saved, Some(&file), base).unwrap().unwrap();
        fs::remove_file(&file).unwrap();
        let (stored_base, restored) = restore(&saved).unwrap().unwrap();
        assert_eq!(stored_base, base);
        assert_eq!(restored.bg, first.bg);
        assert_eq!(restored.bg, super::super::hex_color("#121721").unwrap());
        assert_ne!(restored.accent, Tokens::for_theme(base).accent);
        for css in [
            ":root { --color-bg: url(test); }",
            ":root { --space-1: 32px }",
            ":root { --color-fake: #223344; }",
            ":root { --color-bg: #112233; } body {}",
            ":root { --color-text: #ffffff; --color-text: #000000; }",
            ":root { --color-bg: #あabc; }",
        ] {
            fs::write(&file, css).unwrap();
            assert_eq!(
                save(&saved, Some(&file), base).unwrap_err(),
                Failure::Format
            );
        }
        fs::write(&file, ":root { --color-bg: #ffffff; }").unwrap();
        assert_eq!(
            save(&saved, Some(&file), base).unwrap_err(),
            Failure::Contrast
        );
        fs::write(&file, ":root { --color-muted: #151515; }").unwrap();
        assert_eq!(
            save(&saved, Some(&file), base).unwrap_err(),
            Failure::Contrast
        );
        fs::write(&file, vec![b' '; MAX_BYTES as usize + 1]).unwrap();
        assert_eq!(save(&saved, Some(&file), base).unwrap_err(), Failure::File);
        assert_eq!(restore(&saved).unwrap().unwrap().1.bg, first.bg);
        save(&saved, None, base).unwrap();
        assert!(restore(&saved).unwrap().is_none());
    }
}
