//! Avatars and bundled pixel art drawn at the device resolution.
//!
//! FAF avatars are small pixel art, 40 by 20. GPUI samples a picture smoothly
//! whenever it draws it larger than it is, so on a scaled screen every avatar
//! came out blurred. The web draws them with `image-rendering: pixelated`
//! (`.leaderboard-avatar`, the chat's avatars). Here an avatar is enlarged to
//! the screen pixels it covers by repeating its own pixels, once per picture
//! and size, and GPUI draws that copy one to one.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::*;

/// Enlarged copies kept at once.
const MAX_CACHED: usize = 512;

type PixelKey = (ImageId, u32, u32);

/// Track recency on hits. Only look for a victim on a miss at capacity.
#[derive(Default)]
struct Sharpened {
    images: HashMap<PixelKey, (u64, Arc<RenderImage>)>,
    clock: u64,
}

impl Sharpened {
    fn get(&mut self, key: PixelKey) -> Option<Arc<RenderImage>> {
        let (used, image) = self.images.get_mut(&key)?;
        self.clock += 1;
        *used = self.clock;
        Some(image.clone())
    }

    fn insert(&mut self, key: PixelKey, image: Arc<RenderImage>) -> Option<Arc<RenderImage>> {
        self.clock += 1;
        self.images.insert(key, (self.clock, image));
        if self.images.len() <= MAX_CACHED {
            return None;
        }
        let (&oldest, _) = self.images.iter().min_by_key(|(_, (used, _))| *used)?;
        self.images.remove(&oldest).map(|(_, image)| image)
    }
}

impl Global for Sharpened {}

/// An avatar `width` by `height` logical pixels, fitted inside that box and
/// drawn sharp at the window's scale.
pub fn avatar(url: impl Into<SharedString>, width: f32, height: f32) -> Img {
    let url: SharedString = url.into();
    let source = Resource::Uri(SharedUri::from(url));
    img(ImageSource::from(
        move |window: &mut Window, cx: &mut App| {
            let base = match crate::http::pictures::load(&source, window, cx)? {
                Ok(base) => base,
                Err(error) => return Some(Err(error)),
            };
            Some(Ok(sharpen(base, width, height, window, cx)))
        },
    ))
    .w(px(width))
    .h(px(height))
    .object_fit(ObjectFit::Contain)
}

pub(crate) fn sharpen(
    base: Arc<RenderImage>,
    width: f32,
    height: f32,
    window: &mut Window,
    cx: &mut App,
) -> Arc<RenderImage> {
    // An animated avatar keeps its frames, smooth.
    if base.frame_count() != 1 {
        return base;
    }
    let size = base.size(0);
    let (Ok(source_width), Ok(source_height)) =
        (u32::try_from(size.width.0), u32::try_from(size.height.0))
    else {
        return base;
    };
    let Some((target_width, target_height)) = target_size(
        source_width,
        source_height,
        width,
        height,
        window.scale_factor(),
    ) else {
        return base;
    };
    let key = (base.id, target_width, target_height);
    if let Some(found) = cx.default_global::<Sharpened>().get(key) {
        return found;
    }
    let Some(bytes) = base.as_bytes(0) else {
        return base;
    };
    // The bytes stay in GPUI's BGRA order: they are only moved, not read.
    let pixels = nearest(
        bytes,
        source_width,
        source_height,
        target_width,
        target_height,
    );
    let Some(buffer) = image::RgbaImage::from_raw(target_width, target_height, pixels) else {
        return base;
    };
    let sharp = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
    if let Some(old) = cx.default_global::<Sharpened>().insert(key, sharp.clone()) {
        cx.drop_image(old, Some(window));
    }
    sharp
}

/// The device pixels a `source` picture covers once fitted inside a `width`
/// by `height` box at `scale`, or `None` when that is no larger than the
/// picture itself (smooth sampling is right for a picture drawn smaller).
fn target_size(
    source_width: u32,
    source_height: u32,
    width: f32,
    height: f32,
    scale: f32,
) -> Option<(u32, u32)> {
    if source_width == 0 || source_height == 0 || width <= 0. || height <= 0. {
        return None;
    }
    let fit = (width / source_width as f32).min(height / source_height as f32);
    let target_width = (source_width as f32 * fit * scale).round().max(1.) as u32;
    let target_height = (source_height as f32 * fit * scale).round().max(1.) as u32;
    (target_width > source_width || target_height > source_height)
        .then_some((target_width, target_height))
}

/// Nearest-neighbour enlargement of 4-byte pixels.
fn nearest(
    source: &[u8],
    source_width: u32,
    source_height: u32,
    target_width: u32,
    target_height: u32,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(target_width as usize * target_height as usize * 4);
    for y in 0..target_height {
        let sy = (u64::from(y) * u64::from(source_height) / u64::from(target_height)) as usize;
        for x in 0..target_width {
            let sx = (u64::from(x) * u64::from(source_width) / u64::from(target_width)) as usize;
            let at = (sy * source_width as usize + sx) * 4;
            out.extend_from_slice(&source[at..at + 4]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{nearest, target_size, Sharpened, MAX_CACHED};
    use gpui_kit::{ImageId, RenderImage};
    use std::sync::Arc;

    #[test]
    fn recently_drawn_avatars_survive_cache_pressure() {
        let mut cache = Sharpened::default();
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(
            image::RgbaImage::new(1, 1),
        )]));
        let key = |n| (ImageId(n), 80, 40);
        for n in 0..MAX_CACHED {
            assert!(cache.insert(key(n), image.clone()).is_none());
        }
        assert!(cache.get(key(0)).is_some());
        assert!(cache.insert(key(MAX_CACHED), image).is_some());
        assert!(cache.get(key(0)).is_some());
        assert!(cache.get(key(1)).is_none());
        assert_eq!(cache.images.len(), MAX_CACHED);
    }

    #[test]
    fn avatars_are_enlarged_to_the_screen_pixels_they_cover() {
        assert_eq!(target_size(40, 20, 40., 20., 1.), None);
        assert_eq!(target_size(40, 20, 40., 20., 1.5), Some((60, 30)));
        assert_eq!(target_size(40, 20, 40., 20., 2.), Some((80, 40)));
        // Fitted inside a taller box, as the contacts list draws them.
        assert_eq!(target_size(40, 20, 40., 28., 1.25), Some((50, 25)));
        // A picture larger than its box is left to smooth sampling.
        assert_eq!(target_size(80, 40, 40., 20., 1.5), None);
        assert_eq!(target_size(0, 20, 40., 20., 2.), None);
    }

    #[test]
    fn small_icons_follow_display_scale_and_preserve_transparency() {
        assert_eq!(target_size(16, 16, 16., 16., 1.), None);
        assert_eq!(target_size(16, 15, 16., 16., 2.), Some((32, 30)));
        assert_eq!(target_size(24, 24, 16., 16., 1.5), None);
        assert_eq!(target_size(24, 24, 16., 16., 2.), Some((32, 32)));

        let icons: [&[u8]; 2] = [
            include_bytes!("../../ui/src/features/chat/assets/status/host.png"),
            include_bytes!("../../ui/public/flags/de.png"),
        ];
        for png in icons {
            let original = image::load_from_memory(png).unwrap().into_rgba8();
            assert_eq!(original.dimensions(), (16, 16));
            for (scale, side) in [(1.25, 20), (1.5, 24), (2., 32)] {
                assert_eq!(target_size(16, 16, 16., 16., scale), Some((side, side)));
                let pixels = nearest(&original, 16, 16, side, side);
                let scaled = image::RgbaImage::from_raw(side, side, pixels).unwrap();
                // No blended outline below the flag or stray pixel above the sword.
                for x in 0..side {
                    assert_eq!(scaled.get_pixel(x, side - 1)[3], 0);
                }
                assert_eq!(scaled.get_pixel(side - 1, 0)[3], 0);
                assert!(scaled.pixels().any(|pixel| pixel[3] == 255));
            }
        }
    }

    #[test]
    fn enlarging_repeats_each_pixel() {
        let source = [1, 1, 1, 1, 2, 2, 2, 2];
        let out = nearest(&source, 2, 1, 4, 2);
        assert_eq!(
            out,
            [
                1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, //
                1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2,
            ]
        );
    }
}
