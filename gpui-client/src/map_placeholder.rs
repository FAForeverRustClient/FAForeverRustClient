//! The picture every generated map shows before its own is drawn. It is close
//! to a megabyte, so the client holds it once.
use std::sync::{Arc, OnceLock};

use gpui_kit::{Image, ImageFormat};

pub(crate) fn generated_placeholder() -> Arc<Image> {
    static ART: OnceLock<Arc<Image>> = OnceLock::new();
    ART.get_or_init(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!("../../ui/public/assets/mapgen-placeholder.png").to_vec(),
        ))
    })
    .clone()
}
