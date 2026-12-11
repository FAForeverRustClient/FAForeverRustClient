//! Country flags as the web client draws them (`ui/public/flags`), embedded
//! at build time and decoded once each.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

use gpui_kit::{Image, ImageFormat};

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

type FlagCache = HashMap<Option<[u8; 2]>, Arc<Image>>;

/// The flag for a two-letter country code, or the globe the web client shows
/// for an unknown or anonymous one (`countryFlags.ts`). None only when the
/// table is empty.
pub fn flag(country: &str) -> Option<Arc<Image>> {
    let key = flag_key(country);
    static CACHE: OnceLock<RwLock<FlagCache>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    {
        let guard = cache
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(image) = guard.get(&key) {
            return Some(image.clone());
        }
    }
    let lookup_name = match &key {
        Some(code) => std::str::from_utf8(code).unwrap_or("earth"),
        None => "earth",
    };
    let bytes = FLAGS
        .iter()
        .find(|(name, _)| *name == lookup_name)
        .or_else(|| FLAGS.iter().find(|(name, _)| *name == "earth"))?
        .1;
    let image = Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()));
    let mut guard = cache
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    Some(guard.entry(key).or_insert(image).clone())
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
