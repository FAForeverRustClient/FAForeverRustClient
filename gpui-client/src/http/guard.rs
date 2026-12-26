//! What a downloaded picture has to be before GPUI decodes it.
//!
//! GPUI takes whatever bytes come back: anything it does not recognize goes to
//! its SVG renderer, which can open other files a drawing names, and an
//! animation is unpacked frame by frame with nothing to stop it. Pictures come
//! from addresses people write into guides, tournaments and profiles, so only
//! four formats pass, told apart by their content, and only when what they
//! unpack to stays bounded. The client's own bundled SVGs never come this way.

use anyhow::{bail, ensure, Context as _};
use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder as _, ImageFormat};
use std::io::Cursor;

/// The most memory one picture may unpack to, over all its frames.
const MAX_DECODED_BYTES: u64 = 256 * 1024 * 1024;
const BYTES_PER_PIXEL: u64 = 4;

/// `body` once its headers and decoded size have passed validation.
///
/// PNG, JPEG and WebP checks inspect only the container headers (microseconds),
/// so they run inline on the dedicated image runtime without a blocking-pool
/// hop. GIF validation decodes every frame and stays on `spawn_blocking`.
pub(super) async fn checked(body: Vec<u8>) -> anyhow::Result<Vec<u8>> {
    let format = check_headers(&body)?;
    if format == ImageFormat::Gif {
        return tokio::task::spawn_blocking(move || check_gif_frames(&body).map(|()| body)).await?;
    }
    Ok(body)
}

#[cfg(test)]
fn check(body: &[u8]) -> anyhow::Result<()> {
    let format = check_headers(body)?;
    if format == ImageFormat::Gif {
        check_gif_frames(body)?;
    }
    Ok(())
}

/// Refuse a picture that is not a PNG, JPEG, GIF or WebP of a bounded size.
/// Only container headers are read here.
fn check_headers(body: &[u8]) -> anyhow::Result<ImageFormat> {
    let format = image::guess_format(body).context("not a known picture format")?;
    let decoded = match format {
        ImageFormat::Gif => gif_size(body).context("a malformed GIF")?,
        ImageFormat::WebP => webp_size(body).context("a malformed WebP")?,
        ImageFormat::Png | ImageFormat::Jpeg => {
            let (width, height) =
                image::ImageReader::with_format(Cursor::new(body), format).into_dimensions()?;
            unpacked(width, height)
        }
        other => bail!("{other:?} pictures are not shown"),
    };
    ensure!(
        decoded <= MAX_DECODED_BYTES,
        "the picture would take {decoded} bytes unpacked"
    );
    Ok(format)
}

/// Play through a GIF once so a damaged stream is rejected before GPUI hands
/// it to its frame decoder. One frame is held at a time.
fn check_gif_frames(body: &[u8]) -> anyhow::Result<()> {
    // GPUI drops a frame that fails and asks for the next one, and after
    // damaged data this decoder fails the same way for ever.
    for frame in GifDecoder::new(Cursor::new(body))?.into_frames() {
        frame.context("a damaged GIF")?;
    }
    Ok(())
}

fn unpacked(width: u32, height: u32) -> u64 {
    (u64::from(width) * u64::from(height)).saturating_mul(BYTES_PER_PIXEL)
}

/// Bytes read front to back; `None` past the end.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|taken| taken[0])
    }

    /// A little-endian number of up to four bytes.
    fn number(&mut self, bytes: usize) -> Option<u32> {
        let taken = self.take(bytes)?;
        Some(
            taken
                .iter()
                .rev()
                .fold(0, |number, byte| number << 8 | u32::from(*byte)),
        )
    }
}

/// What every frame of a GIF unpacks to: each is drawn onto a copy of the
/// whole canvas. `None` for a file that breaks off or holds something unknown.
fn gif_size(body: &[u8]) -> Option<u64> {
    fn skip_palette(bytes: &mut Bytes, flags: u8) -> Option<()> {
        if flags & 0x80 != 0 {
            bytes.take(3 << ((flags & 7) + 1))?;
        }
        Some(())
    }
    fn skip_sub_blocks(bytes: &mut Bytes) -> Option<()> {
        loop {
            match bytes.byte()? {
                0 => return Some(()),
                length => bytes.take(length.into())?,
            };
        }
    }

    let mut bytes = Bytes(body);
    bytes.take(6)?;
    let canvas = unpacked(bytes.number(2)?, bytes.number(2)?);
    let flags = bytes.byte()?;
    bytes.take(2)?;
    skip_palette(&mut bytes, flags)?;
    let mut total = 0u64;
    loop {
        match bytes.byte()? {
            // An extension: text, a frame's timing, a comment, an application's.
            0x21 => {
                if !matches!(bytes.byte()?, 0x01 | 0xf9 | 0xfe | 0xff) {
                    return None;
                }
                skip_sub_blocks(&mut bytes)?;
            }
            0x2c => {
                bytes.take(4)?;
                let frame = unpacked(bytes.number(2)?, bytes.number(2)?);
                total = total.saturating_add(canvas.max(frame));
                let flags = bytes.byte()?;
                skip_palette(&mut bytes, flags)?;
                // The width of its codes.
                bytes.byte()?;
                skip_sub_blocks(&mut bytes)?;
            }
            // The end of the file.
            0x3b => return Some(total),
            _ => return None,
        }
    }
}

/// What a WebP unpacks to: one canvas, or one for every frame of an animation.
/// `None` for a file that breaks off, or that hides a picture larger than the
/// canvas it announces.
fn webp_size(body: &[u8]) -> Option<u64> {
    fn chunk<'a>(bytes: &mut Bytes<'a>) -> Option<(&'a [u8], &'a [u8])> {
        let name = bytes.take(4)?;
        let length = usize::try_from(bytes.number(4)?).ok()?;
        let content = bytes.take(length)?;
        if length % 2 == 1 {
            // The padding, which a file may leave out at its very end.
            bytes.take(1);
        }
        Some((name, content))
    }
    /// The size a lossy picture states in its own first bytes.
    fn lossy(content: &[u8]) -> Option<(u32, u32)> {
        let mut bytes = Bytes(content);
        bytes.take(6)?;
        Some((bytes.number(2)? & 0x3fff, bytes.number(2)? & 0x3fff))
    }
    /// The size a lossless picture states in its own first bytes.
    fn lossless(content: &[u8]) -> Option<(u32, u32)> {
        if content.first() != Some(&0x2f) {
            return None;
        }
        let size = Bytes(content.get(1..)?).number(4)?;
        Some(((size & 0x3fff) + 1, (size >> 14 & 0x3fff) + 1))
    }

    let mut bytes = Bytes(body);
    bytes.take(12)?;
    let (name, content) = chunk(&mut bytes)?;
    let (width, height) = match name {
        b"VP8 " => {
            let (width, height) = lossy(content)?;
            return Some(unpacked(width, height));
        }
        b"VP8L" => {
            let (width, height) = lossless(content)?;
            return Some(unpacked(width, height));
        }
        b"VP8X" => {
            let mut header = Bytes(content.get(4..)?);
            (header.number(3)? + 1, header.number(3)? + 1)
        }
        _ => return None,
    };
    let fits_lossy =
        |content: &[u8]| lossy(content).is_some_and(|(w, h)| w <= width && h <= height);
    let fits_lossless =
        |content: &[u8]| lossless(content).is_some_and(|(w, h)| w <= width && h <= height);

    let mut frames = 0u64;
    while !bytes.0.is_empty() {
        let (name, content) = chunk(&mut bytes)?;
        match name {
            b"ANMF" => {
                frames += 1;
                // The frame's place, size and timing, then its own chunks.
                let mut parts = Bytes(content.get(16..)?);
                while !parts.0.is_empty() {
                    let (name, content) = chunk(&mut parts)?;
                    if (name == b"VP8 " && !fits_lossy(content))
                        || (name == b"VP8L" && !fits_lossless(content))
                    {
                        return None;
                    }
                }
            }
            b"VP8 " if !fits_lossy(content) => return None,
            b"VP8L" if !fits_lossless(content) => return None,
            _ => {}
        }
    }
    Some(unpacked(width, height).saturating_mul(frames.max(1)))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    const PNG: &[u8] = include_bytes!("../../../ui/public/flags/de.png");
    const SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"/>"#;

    /// A GIF of `frames` one-pixel frames on a canvas of `side` pixels.
    pub(in crate::http) fn gif(side: u16, frames: usize) -> Vec<u8> {
        let mut bytes = b"GIF89a".to_vec();
        bytes.extend_from_slice(&side.to_le_bytes());
        bytes.extend_from_slice(&side.to_le_bytes());
        // A palette of two colours.
        bytes.extend_from_slice(&[0x80, 0, 0, 0, 0, 0, 255, 255, 255]);
        for _ in 0..frames {
            bytes.extend_from_slice(&[0x21, 0xf9, 4, 0, 0, 0, 0, 0]);
            bytes.extend_from_slice(&[0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
            bytes.extend_from_slice(&[2, 2, 0x44, 1, 0]);
        }
        bytes.push(0x3b);
        bytes
    }

    fn chunk(name: &[u8; 4], content: &[u8]) -> Vec<u8> {
        let mut bytes = name.to_vec();
        bytes.extend_from_slice(&(content.len() as u32).to_le_bytes());
        bytes.extend_from_slice(content);
        if content.len() % 2 == 1 {
            bytes.push(0);
        }
        bytes
    }

    fn lossy(side: u16) -> Vec<u8> {
        let mut content = vec![0, 0, 0, 0x9d, 0x01, 0x2a];
        content.extend_from_slice(&side.to_le_bytes());
        content.extend_from_slice(&side.to_le_bytes());
        chunk(b"VP8 ", &content)
    }

    fn webp(chunks: &[Vec<u8>]) -> Vec<u8> {
        let mut content = b"WEBP".to_vec();
        content.extend(chunks.iter().flatten());
        chunk(b"RIFF", &content)
    }

    fn canvas(side: u32) -> Vec<u8> {
        let side = (side - 1).to_le_bytes();
        let mut content = vec![2, 0, 0, 0];
        content.extend_from_slice(&side[..3]);
        content.extend_from_slice(&side[..3]);
        chunk(b"VP8X", &content)
    }

    fn frame(side: u16) -> Vec<u8> {
        let mut content = vec![0; 16];
        content.extend(lossy(side));
        chunk(b"ANMF", &content)
    }

    #[test]
    fn only_the_four_formats_pass_by_their_content() {
        check(PNG).unwrap();
        check(&gif(4, 3)).unwrap();
        check(&webp(&[lossy(8)])).unwrap();
        for refused in [
            SVG,
            b"  <?xml version=\"1.0\"?><svg/>".as_slice(),
            // A compressed SVG, which GPUI's renderer unpacks too.
            &[0x1f, 0x8b, 8, 0, 0, 0, 0, 0],
            b"BM\0\0\0\0\0\0\0\0",
            b"<html></html>",
            b"",
        ] {
            assert!(check(refused).is_err(), "{:?}", refused.get(..8));
        }
    }

    #[test]
    fn a_small_gif_with_many_large_frames_is_refused() {
        let one = 4096 * 4096 * 4;
        assert_eq!(gif_size(&gif(4096, 3)), Some(3 * one));
        check(&gif(4096, 4)).unwrap();
        assert!(check(&gif(4096, 5)).is_err());
        // A frame larger than its canvas counts at its own size.
        let mut wide = gif(1, 1);
        let at = wide.iter().position(|byte| *byte == 0x2c).unwrap();
        wide[at + 5..at + 9].copy_from_slice(&[255, 255, 255, 255]);
        assert!(check(&wide).is_err());
    }

    #[test]
    fn a_gif_that_breaks_off_is_refused() {
        let whole = gif(2, 2);
        for end in 6..whole.len() {
            assert!(check(&whole[..end]).is_err(), "cut at {end}");
        }
        let mut unknown = gif(2, 1);
        let at = unknown.iter().position(|byte| *byte == 0x21).unwrap();
        unknown[at + 1] = 0x42;
        assert!(check(&unknown).is_err());
    }

    #[test]
    fn a_small_webp_with_many_large_frames_is_refused() {
        let animated = |frames: usize| {
            let mut chunks = vec![canvas(4096), chunk(b"ANIM", &[0; 6])];
            chunks.extend((0..frames).map(|_| frame(8)));
            webp(&chunks)
        };
        check(&animated(4)).unwrap();
        assert!(check(&animated(5)).is_err());
        assert!(check(&webp(&[canvas(1 << 24), lossy(8)])).is_err());
        // A picture larger than the canvas around it (lossy or lossless).
        let lossless = |side: u32| {
            let bits = (side - 1) | ((side - 1) << 14);
            let mut content = vec![0x2f];
            content.extend_from_slice(&bits.to_le_bytes());
            chunk(b"VP8L", &content)
        };
        let lossless_frame = |side: u32| {
            let mut content = vec![0; 16];
            content.extend(lossless(side));
            chunk(b"ANMF", &content)
        };
        assert!(check(&webp(&[canvas(8), lossy(9)])).is_err());
        assert!(check(&webp(&[canvas(8), frame(9)])).is_err());
        assert!(check(&webp(&[canvas(8), lossless(9)])).is_err());
        assert!(check(&webp(&[canvas(8), lossless_frame(9)])).is_err());
        check(&webp(&[canvas(8), lossless(8)])).unwrap();
        check(&webp(&[canvas(8), lossless_frame(8)])).unwrap();
        // A chunk that claims more than the file holds.
        let whole = animated(1);
        assert!(check(&whole[..whole.len() - 4]).is_err());
    }

    /// GPUI drops a frame that fails and asks for the next, so a decoder that
    /// fails without moving on never ends. Whatever passes here must end.
    #[test]
    fn a_gif_that_passes_comes_to_an_end() {
        let ends = |bytes: &[u8]| {
            let decoder = GifDecoder::new(Cursor::new(bytes.to_vec())).unwrap();
            decoder.into_frames().take(100).count() < 100
        };
        assert!(ends(&gif(2, 2)));
        let broken = gif(2, 2);
        assert!(!ends(&broken[..broken.len() - 1]), "cut");
        let mut endless = Vec::<(usize, u8)>::new();
        for (at, _) in broken.iter().enumerate().skip(6) {
            for value in [0, 1, 0x7f, 0xff] {
                let mut bytes = broken.clone();
                bytes[at] = value;
                if check(&bytes).is_ok() && !ends(&bytes) {
                    endless.push((at, value));
                }
            }
        }
        assert_eq!(endless, []);
    }
}
