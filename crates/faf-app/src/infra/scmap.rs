//! The preview image a `.scmap` carries, for a map that is not in the vault yet.
//!
//! The upload dialog shows what is about to be published, and for a map that
//! nobody has uploaded the vault has no thumbnail to offer: the picture has to
//! come out of the file on disk.
//!
//! # The format, as measured
//!
//! The header is the same in every version (`20-Domains/FAF-Engine/formats/scmap`):
//!
//! ```text
//! 16 bytes  magic, beginning `Map\x1a`
//! f32       width, discarded
//! f32       height, discarded
//! 6 bytes   zero padding
//! u32       preview length
//! ..        preview, an embedded DDS
//! u32       version
//! ```
//!
//! The preview is **not** DXT-compressed, which is the thing worth writing
//! down: a survey of the 400 real `.scmap` files on a developer machine found
//! every one of them carrying the same 256 by 256 uncompressed image, 262272
//! bytes, `fourcc` zero, flags `0x41` (RGB with alpha), 32 bits per pixel, and
//! the masks `R=0x00ff0000 G=0x0000ff00 B=0x000000ff A=0xff000000`. On a
//! little-endian machine those masks are the byte order B, G, R, A.
//!
//! The image is read by the same DDS codec as the unit icons
//! (`faf_domain::protocol::dds`), which follows those masks, and wrapped in a
//! PNG ([`super::png`]) so it reaches the webview as an ordinary image.

use std::io::Read;
use std::path::Path;

use faf_domain::protocol::dds::{decode_dds, DecodedImage};

/// `Map\x1a`. The rest of the 16 byte magic varies.
const SCMAP_MAGIC: &[u8; 4] = b"Map\x1a";
/// Magic, two floats, six zero bytes: the preview length sits here.
const PREVIEW_LENGTH_AT: u64 = 16 + 4 + 4 + 6;
/// Refuse a preview that claims to be bigger than any real one. The largest
/// measured is 262272; this leaves room for a 1024 by 1024 without letting a
/// corrupt length allocate freely.
const MAX_PREVIEW_BYTES: u32 = 8 * 1024 * 1024;

fn read_preview_bounded(path: &Path, bounds: Option<[f32; 4]>) -> Result<DecodedImage, String> {
    let mut image = read_preview(path)?;
    if let Some(bounds) = bounds {
        mask_outside_bounds(&mut image, bounds);
    }
    Ok(image)
}

/// The preview of `path` as a `data:image/png;base64,...` URL, optionally
/// filling pixels outside normalized `[x0, z0, x1, z1]` playable bounds with
/// opaque black.
pub fn preview_data_url(path: &Path, bounds: Option<[f32; 4]>) -> Result<String, String> {
    let image = read_preview_bounded(path, bounds)?;
    Ok(super::png::png_data_url(
        image.width,
        image.height,
        &image.rgba,
    ))
}

/// The preview of `path` as PNG bytes, for a picture served by address rather
/// than carried in the state as a `data:` URL, optionally filling pixels
/// outside normalized `[x0, z0, x1, z1]` playable bounds with opaque black.
pub fn preview_png(path: &Path, bounds: Option<[f32; 4]>) -> Result<Vec<u8>, String> {
    let image = read_preview_bounded(path, bounds)?;
    Ok(super::png::encode_png(
        image.width,
        image.height,
        &image.rgba,
    ))
}

/// Fill every pixel outside normalized `[x0, z0, x1, z1]` bounds with opaque
/// black `[0, 0, 0, 255]`, matching the in-game lobby border.
fn mask_outside_bounds(image: &mut DecodedImage, bounds: [f32; 4]) {
    let (width, height) = (image.width as usize, image.height as usize);
    if width == 0 || height == 0 || image.rgba.len() < width * height * 4 {
        return;
    }
    // A cast saturates: a share below 0 lands on the first pixel, and one past
    // 1 on no pixel at all, without a clamp.
    let [x0, z0, x1, z1] = bounds;
    let min_x = (x0 * width as f32).round() as usize;
    let min_y = (z0 * height as f32).round() as usize;
    let max_x = (x1 * width as f32).round() as usize;
    let max_y = (z1 * height as f32).round() as usize;
    if min_x >= max_x || min_y >= max_y {
        return;
    }
    for y in 0..height {
        for x in 0..width {
            if x < min_x || x >= max_x || y < min_y || y >= max_y {
                let offset = (y * width + x) * 4;
                image.rgba[offset..offset + 4].copy_from_slice(&[0, 0, 0, 255]);
            }
        }
    }
}

fn read_preview(path: &Path) -> Result<DecodedImage, String> {
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("could not open the map file: {error}"))?;

    let mut magic = [0_u8; 4];
    read_exact(&mut file, &mut magic, "the map file's header")?;
    if &magic != SCMAP_MAGIC {
        return Err("that file does not look like a Supreme Commander map".to_string());
    }

    seek(&mut file, PREVIEW_LENGTH_AT)?;
    let length = read_u32(&mut file, "the preview's length")?;
    if length == 0 {
        return Err("the map carries no preview image".to_string());
    }
    if length > MAX_PREVIEW_BYTES {
        return Err("the map's preview image is implausibly large".to_string());
    }

    let mut dds = vec![0_u8; length as usize];
    read_exact(&mut file, &mut dds, "the preview image")?;
    decode_dds(&dds)
        .map_err(|reason| format!("the map's preview image could not be read: {reason}"))
}

fn seek(file: &mut std::fs::File, to: u64) -> Result<(), String> {
    use std::io::Seek as _;
    file.seek(std::io::SeekFrom::Start(to))
        .map(|_| ())
        .map_err(|error| format!("could not read the map file: {error}"))
}

fn read_exact(file: &mut impl Read, into: &mut [u8], what: &str) -> Result<(), String> {
    file.read_exact(into)
        .map_err(|error| format!("could not read {what}: {error}"))
}

fn read_u32(file: &mut impl Read, what: &str) -> Result<u32, String> {
    let mut bytes = [0_u8; 4];
    read_exact(file, &mut bytes, what)?;
    Ok(u32::from_le_bytes(bytes))
}

/// The preview every real map carries, shrunk to one pixel: uncompressed,
/// flags `0x41`, 32 bits, and the masks that make the bytes B, G, R, A.
#[cfg(test)]
fn bgra_dds(pixel: [u8; 4]) -> Vec<u8> {
    let mut dds = vec![0_u8; 128];
    dds[0..4].copy_from_slice(b"DDS ");
    dds[12..16].copy_from_slice(&1_u32.to_le_bytes());
    dds[16..20].copy_from_slice(&1_u32.to_le_bytes());
    dds[80..84].copy_from_slice(&0x41_u32.to_le_bytes());
    dds[88..92].copy_from_slice(&32_u32.to_le_bytes());
    for (at, mask) in [0x00ff_0000_u32, 0x0000_ff00, 0x0000_00ff, 0xff00_0000]
        .into_iter()
        .enumerate()
    {
        dds[92 + at * 4..96 + at * 4].copy_from_slice(&mask.to_le_bytes());
    }
    dds.extend_from_slice(&pixel);
    dds
}

/// A map file as far as the preview: the magic, the two floats and the
/// padding, the preview's length and the preview itself.
#[cfg(test)]
fn map_with_preview(dds: &[u8]) -> Vec<u8> {
    let mut file = SCMAP_MAGIC.to_vec();
    file.resize(PREVIEW_LENGTH_AT as usize, 0);
    file.extend_from_slice(&(dds.len() as u32).to_le_bytes());
    file.extend_from_slice(dds);
    file.extend_from_slice(&60_u32.to_le_bytes());
    file
}

/// A map file whose one-pixel preview is `pixel`, stored B, G, R, A.
#[cfg(test)]
pub(super) fn scmap_with_preview(pixel: [u8; 4]) -> Vec<u8> {
    map_with_preview(&bgra_dds(pixel))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(bytes: &[u8]) -> tempfile::TempPath {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut file, bytes).unwrap();
        file.into_temp_path()
    }

    #[test]
    fn the_preview_reads_from_bgra_to_rgba() {
        // Blue 1, green 2, red 3, alpha 4 as stored.
        let path = written(&map_with_preview(&bgra_dds([1, 2, 3, 4])));
        let preview = read_preview(&path).expect("a valid preview");
        assert_eq!(preview.rgba, vec![3, 2, 1, 4]);
        assert_eq!((preview.width, preview.height), (1, 1));
    }

    #[test]
    fn a_file_that_is_no_map_is_refused() {
        let path = written(b"not a map at all");
        assert!(read_preview(&path).is_err());
    }

    #[test]
    fn a_damaged_preview_is_refused() {
        let mut dds = bgra_dds([1, 2, 3, 4]);
        dds.truncate(130);
        let path = written(&map_with_preview(&dds));
        assert!(read_preview(&path).is_err());
    }

    #[test]
    fn pixels_outside_playable_bounds_are_filled_with_black() {
        // 4x4 opaque image: keep middle two rows (y = 1, 2) and middle two columns (x = 1, 2).
        let mut image = DecodedImage {
            width: 4,
            height: 4,
            rgba: [10_u8, 20, 30, 255].repeat(16),
        };
        mask_outside_bounds(&mut image, [0.25, 0.25, 0.75, 0.75]);

        for y in 0..4usize {
            for x in 0..4usize {
                let offset = (y * 4 + x) * 4;
                let pixel = &image.rgba[offset..offset + 4];
                if (1..3).contains(&x) && (1..3).contains(&y) {
                    assert_eq!(pixel, &[10, 20, 30, 255], "inside ({x}, {y})");
                } else {
                    assert_eq!(pixel, &[0, 0, 0, 255], "outside ({x}, {y})");
                }
            }
        }

        // Clamped out-of-range bounds covering the full image keep all remaining pixels intact.
        let before = image.rgba.clone();
        mask_outside_bounds(&mut image, [-0.5, -0.5, 1.5, 1.5]);
        assert_eq!(image.rgba, before);
    }
}
