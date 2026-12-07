//! Avatars drawn pixel-sharp.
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

/// Enlarged copies kept before the cache starts over.
const MAX_CACHED: usize = 512;

/// Enlarged copies by source picture and size in device pixels.
#[derive(Default)]
struct Sharpened(HashMap<(ImageId, u32, u32), Arc<RenderImage>>);

impl Global for Sharpened {}

/// An avatar `width` by `height` logical pixels, fitted inside that box and
/// drawn sharp at the window's scale.
pub fn avatar(url: impl Into<SharedString>, width: f32, height: f32) -> Img {
    let url: SharedString = url.into();
    let source = Resource::Uri(SharedUri::from(url));
    img(ImageSource::from(
        move |window: &mut Window, cx: &mut App| {
            let base = match window.use_asset::<ImgResourceLoader>(&source, cx)? {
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

fn sharpen(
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
    if let Some(found) = cx
        .try_global::<Sharpened>()
        .and_then(|cache| cache.0.get(&key))
    {
        return found.clone();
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
    let cache = cx.default_global::<Sharpened>();
    if cache.0.len() >= MAX_CACHED {
        let old: Vec<_> = cache.0.drain().map(|(_, image)| image).collect();
        for image in old {
            cx.drop_image(image, Some(window));
        }
    }
    cx.default_global::<Sharpened>()
        .0
        .insert(key, sharp.clone());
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
    use super::{nearest, target_size};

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
