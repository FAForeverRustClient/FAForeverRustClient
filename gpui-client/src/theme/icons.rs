//! The client's icon set, exported as SVG assets from
//! `ui/src/design-system/Icon.tsx` (Lucide 1.55.0 plus the GitHub, Twitch,
//! Kick and Discord marks; 24-unit grid, 1.7 stroke, round ends; see
//! `THIRD_PARTY_NOTICES.md`).
//!
//! Views call [`icon`] (also re-exported as [`crate::theme::icon`]) with an
//! icon name from `Icon.tsx`, such as `icon("play").size(px(17.0))`.

use gpui_kit::component::Icon;
use gpui_kit::*;

/// An icon from `ui/src/design-system/Icon.tsx`, sized to 18 px by default
/// (matching `Icon.tsx`) and inheriting the surrounding text colour unless
/// `.text_color(...)` overrides it.
///
/// Callers can chain `.size(...)`, `.with_size(...)`, or `.text_color(...)`,
/// or pass the returned [`Icon`] straight to GPUI Component controls such as
/// `Button::icon`. Unknown names log a warning and render empty, like
/// [`crate::theme::Tokens::color`].
pub fn icon(name: &str) -> Icon {
    let Some(bytes) = icon_bytes(name) else {
        tracing::warn!(name, "icon missing");
        return Icon::empty().size(px(18.0));
    };
    Icon::default().data(bytes).size(px(18.0))
}

/// The star, filled in the text colour when `filled`, as `Icon.tsx` draws it
/// with `fill="currentColor"` for a favourite, a rating and the Favorites
/// preset; otherwise the outline [`icon`]`("star")`. The filled variant is
/// kept apart from the table, which mirrors `Icon.tsx` name for name.
pub fn star(filled: bool) -> Icon {
    if filled {
        Icon::default()
            .data(include_bytes!("../../assets/icons/filled/star.svg"))
            .size(px(18.0))
    } else {
        icon("star")
    }
}

/// The checkbox's tick, the mask `ui/src/styles.css` draws it with.
pub fn tick() -> Icon {
    Icon::default().data(include_bytes!("../../assets/icons/filled/tick.svg"))
}

/// A select's chevron, as `html select` in `ui/src/styles.css` paints it: two
/// 1.5 px strokes, 13 px wide.
pub fn chevron() -> Icon {
    Icon::default()
        .data(include_bytes!("../../assets/icons/filled/chevron.svg"))
        .size(px(14.0))
}

macro_rules! icon_table {
    ($($name:literal => $file:literal,)*) => {
        pub(crate) fn icon_bytes(name: &str) -> Option<&'static [u8]> {
            match name {
                $($name => Some(include_bytes!(concat!("../../assets/icons/", $file))),)*
                _ => None,
            }
        }

        #[cfg(test)]
        const ICON_NAMES: &[&str] = &[$($name,)*];
    };
}

icon_table! {
    "home" => "home.svg",
    "news" => "news.svg",
    "chat" => "chat.svg",
    "play" => "play.svg",
    "replays" => "replays.svg",
    "maps" => "maps.svg",
    "mods" => "mods.svg",
    "leaderboard" => "leaderboard.svg",
    "trophy" => "trophy.svg",
    "crown" => "crown.svg",
    "book" => "book.svg",
    "units" => "units.svg",
    "changelog" => "changelog.svg",
    "github" => "github.svg",
    "twitch" => "twitch.svg",
    "youtube" => "youtube.svg",
    "kick" => "kick.svg",
    "discord" => "discord.svg",
    "settings" => "settings.svg",
    "logout" => "logout.svg",
    "arrowRight" => "arrowRight.svg",
    "reply" => "reply.svg",
    "flag" => "flag.svg",
    "arrowLeft" => "arrowLeft.svg",
    "chevronRight" => "chevronRight.svg",
    "chevronDown" => "chevronDown.svg",
    "chevronUp" => "chevronUp.svg",
    "panelRight" => "panelRight.svg",
    "activity" => "activity.svg",
    "search" => "search.svg",
    "filter" => "filter.svg",
    "users" => "users.svg",
    "userX" => "userX.svg",
    "lock" => "lock.svg",
    "plus" => "plus.svg",
    "minus" => "minus.svg",
    "refresh" => "refresh.svg",
    "list" => "list.svg",
    "grid" => "grid.svg",
    "close" => "close.svg",
    "external" => "external.svg",
    "bell" => "bell.svg",
    "volume" => "volume.svg",
    "eye" => "eye.svg",
    "star" => "star.svg",
    "smile" => "smile.svg",
    "calendar" => "calendar.svg",
    "clock" => "clock.svg",
    "hourglass" => "hourglass.svg",
    "upload" => "upload.svg",
    "download" => "download.svg",
    "copy" => "copy.svg",
    "edit" => "edit.svg",
    "note" => "note.svg",
    "info" => "info.svg",
    "check" => "check.svg",
    "box" => "box.svg",
    "folder" => "folder.svg",
    "trash" => "trash.svg",
    "user" => "user.svg",
    "drive" => "drive.svg",
    "globe" => "globe.svg",
    "shield" => "shield.svg",
    "alert" => "alert.svg",
    "keyboard" => "keyboard.svg",
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{icon, icon_bytes, ICON_NAMES};

    const WEB_ICON_TSX: &str = include_str!("../../../ui/src/design-system/Icon.tsx");

    /// Extract the `IconName` union variants declared in `Icon.tsx` so any
    /// icon added to or removed from the web client shows up as a test failure.
    fn web_icon_names() -> BTreeSet<String> {
        let start = WEB_ICON_TSX
            .find("export type IconName =")
            .expect("IconName type declaration present in Icon.tsx");
        let rest = &WEB_ICON_TSX[start..];
        let end = rest.find(';').expect("IconName type terminated by ';'");
        let mut names = BTreeSet::new();
        for line in rest[..end].lines() {
            let line = line.trim();
            if let Some(after_pipe) = line.strip_prefix('|') {
                let quoted = after_pipe.trim();
                if let Some(inner) = quoted.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                    names.insert(inner.to_string());
                }
            }
        }
        names
    }

    #[test]
    fn icon_assets_match_web_icon_tsx_exactly() {
        let web = web_icon_names();
        let native: BTreeSet<String> = ICON_NAMES.iter().map(|s| (*s).to_string()).collect();
        assert_eq!(native, web, "native SVG icon table drifted from Icon.tsx");
    }

    #[test]
    fn every_exported_svg_is_valid_with_web_stroke_and_grid() {
        for &name in ICON_NAMES {
            let bytes = icon_bytes(name).unwrap_or_else(|| panic!("missing icon bytes for {name}"));
            let svg = std::str::from_utf8(bytes)
                .unwrap_or_else(|e| panic!("{name}.svg is not UTF-8: {e}"));
            let trimmed = svg.trim();
            assert!(trimmed.starts_with("<svg "), "{name}.svg missing <svg>");
            assert!(trimmed.ends_with("</svg>"), "{name}.svg missing </svg>");
            assert!(
                trimmed.contains(r#"viewBox="0 0 24 24""#),
                "{name}.svg missing 24x24 viewBox"
            );
            assert!(
                trimmed.contains(r#"stroke="currentColor""#),
                "{name}.svg missing currentColor stroke"
            );
            assert!(
                trimmed.contains(r#"stroke-width="1.7""#),
                "{name}.svg missing 1.7 stroke width"
            );
            assert!(
                trimmed.contains("<path ")
                    || trimmed.contains("<circle ")
                    || trimmed.contains("<rect ")
                    || trimmed.contains("<line "),
                "{name}.svg has no drawing elements"
            );
        }
    }

    #[test]
    fn icon_helper_handles_known_and_unknown_names() {
        let _known = icon("play");
        let _unknown = icon("doesNotExist");
        assert!(icon_bytes("play").is_some());
        assert!(icon_bytes("doesNotExist").is_none());
    }
}
