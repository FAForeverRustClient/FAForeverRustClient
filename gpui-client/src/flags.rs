//! Country flags as the web client draws them (`ui/public/flags`), embedded
//! at build time and decoded once each.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use gpui_kit::{Image, ImageFormat};

include!(concat!(env!("OUT_DIR"), "/flags.rs"));

/// The flag for a two-letter country code, or the globe the web client shows
/// for an unknown or anonymous one (`countryFlags.ts`). None only when the
/// table is empty.
pub fn flag(country: &str) -> Option<Arc<Image>> {
    let code = country.trim().to_ascii_lowercase();
    let known = code.len() == 2
        && code.bytes().all(|b| b.is_ascii_alphanumeric())
        && code != "a1"
        && code != "a2";
    let code = if known { code } else { "earth".to_owned() };
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<Image>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(image) = cache.get(&code) {
        return Some(image.clone());
    }
    let bytes = FLAGS
        .iter()
        .find(|(name, _)| *name == code)
        .or_else(|| FLAGS.iter().find(|(name, _)| *name == "earth"))?
        .1;
    let image = Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()));
    cache.insert(code, image.clone());
    Some(image)
}

#[cfg(test)]
mod tests {
    use super::{flag, FLAGS};

    #[test]
    fn known_codes_and_the_globe_are_embedded() {
        assert!(FLAGS.iter().any(|(code, _)| *code == "de"));
        assert!(FLAGS.iter().any(|(code, _)| *code == "earth"));
        assert!(flag(" DE ").is_some());
        assert!(flag("A1").is_some());
    }
}
