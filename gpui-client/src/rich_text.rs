//! Markdown other people wrote: guides, submissions, posts, tournament pages.
//!
//! GPUI Kit's own text view hands a pressed link to the system as it stands,
//! which on Windows opens files and programs too, and loads whatever a picture
//! names. Every text view of the client is made here instead, with both shut.

use gpui_kit::component::text::TextView;
use gpui_kit::{ElementId, Image, ImageFormat, ImageSource, SharedString};

use crate::urls::https_link;

/// A Markdown view that opens HTTPS links in the browser, ignores any other,
/// and shows no pictures. A view that may show some sets its own
/// `image_source`, through [`picture`].
pub fn markdown(id: impl Into<ElementId>, text: impl Into<SharedString>) -> TextView {
    TextView::markdown(id, text.into())
        .selectable(true)
        .on_link_click(|href, _, _, cx| {
            if let Some(url) = https_link(href) {
                cx.open_url(&url);
            }
        })
        .image_source(|_| no_picture())
}

/// The picture at `address`, which has to be HTTPS, or none.
pub fn picture(address: Option<String>) -> ImageSource {
    match address.as_deref().and_then(https_link) {
        Some(url) => ImageSource::from(url),
        None => no_picture(),
    }
}

fn no_picture() -> ImageSource {
    ImageSource::from(std::sync::Arc::new(Image::from_bytes(
        ImageFormat::Png,
        Vec::new(),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::Resource;
    use std::path::Path;

    #[test]
    fn only_https_pictures_are_loaded() {
        let loads = |address: &str| {
            matches!(
                picture(Some(address.to_owned())),
                ImageSource::Resource(Resource::Uri(_))
            )
        };
        assert!(loads("https://content.example/a.png"));
        for refused in [
            "http://content.example/a.png",
            "file:///C:/a.png",
            "//host/share/a.png",
            "\\\\host\\share\\a.png",
            "images/a.png",
            "data:image/svg+xml,<svg/>",
        ] {
            assert!(!loads(refused), "{refused}");
        }
        assert!(matches!(picture(None), ImageSource::Image(_)));
    }

    /// GPUI Kit's defaults open any link, so no view may be made without
    /// [`markdown`].
    #[test]
    fn every_text_view_is_made_here() {
        fn walk(folder: &Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, found);
                } else if path.extension().is_some_and(|kind| kind == "rs")
                    && !path.ends_with("rich_text.rs")
                    && std::fs::read_to_string(&path)
                        .unwrap()
                        .contains("TextView::")
                {
                    found.push(path.display().to_string());
                }
            }
        }
        let mut found = Vec::new();
        walk(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut found,
        );
        assert_eq!(found, Vec::<String>::new());
    }
}
