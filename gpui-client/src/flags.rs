//! Country flags as the web client draws them (`ui/public/flags`), embedded
//! at build time and decoded once each.

use gpui_kit::ImageSource;

include!(concat!(env!("OUT_DIR"), "/flags.rs"));

/// Normalise a two-letter country code on the stack (`None` means `"earth"`).
fn flag_key(country: &str) -> Option<[u8; 2]> {
    let trimmed = country.trim().as_bytes();
    if trimmed.len() != 2 || !trimmed.iter().all(u8::is_ascii_alphanumeric) {
        return None;
    }
    let code = [
        trimmed[0].to_ascii_lowercase(),
        trimmed[1].to_ascii_lowercase(),
    ];
    if code == *b"a1" || code == *b"a2" {
        None
    } else {
        Some(code)
    }
}

/// The build script sorts the embedded PNGs by lowercase country code.
fn flag_bytes(country: &str) -> Option<&'static [u8]> {
    let lookup = |code: &[u8]| {
        let index = FLAGS
            .binary_search_by(|(name, _)| name.as_bytes().cmp(code))
            .ok()?;
        Some(FLAGS[index].1)
    };
    flag_key(country)
        .and_then(|code| lookup(&code))
        .or_else(|| lookup(b"earth"))
}

/// Unknown and anonymous countries share the globe, including its scaled copies.
pub fn flag(country: &str) -> Option<ImageSource> {
    flag_bytes(country).map(crate::http::pictures::pixel_icon)
}

/// A flag that says which country it is, as the web's
/// `<img alt={countryLabel} title={countryLabel}>`: the name to a screen
/// reader, and on hover when `hover` is set (the web leaves the title off
/// where the name is written beside it). Size it on the returned box.
pub fn labelled(
    id: impl Into<gpui_kit::ElementId>,
    country: &str,
    image: ImageSource,
    hover: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    use gpui_kit::prelude::*;
    use gpui_kit::{div, img, ObjectFit, Role};
    let label = crate::countries::country_label(country);
    div()
        .id(id)
        .flex_none()
        .role(Role::Image)
        .aria_label(label.clone())
        .when(hover, |flag| {
            flag.tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
            })
        })
        .child(img(image).size_full().object_fit(ObjectFit::Contain))
}

#[cfg(test)]
mod tests {
    use super::{flag_bytes, FLAGS};

    #[test]
    fn known_codes_and_the_globe_are_embedded() {
        let embedded = |name| FLAGS.iter().find(|(code, _)| *code == name).unwrap().1;
        assert!(FLAGS.windows(2).all(|pair| pair[0].0 < pair[1].0));
        assert_eq!(flag_bytes(" DE "), Some(embedded("de")));
        for country in ["A1", "a2", "", "??", "00"] {
            assert_eq!(flag_bytes(country), Some(embedded("earth")));
        }
    }
}
