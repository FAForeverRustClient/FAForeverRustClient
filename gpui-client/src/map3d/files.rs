//! The files a map is drawn from: DDS pictures (`dds.ts`) and SCM meshes
//! (`scm.ts`), read before they reach the graphics card.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DdsFormat {
    Dxt1,
    Dxt3,
    Dxt5,
    /// Plain pixels, a byte per channel.
    Rgba,
}

pub struct DdsImage {
    pub width: u32,
    pub height: u32,
    pub format: DdsFormat,
    /// One list of levels, largest first, per face: six for a cube, else one.
    pub faces: Vec<Vec<Vec<u8>>>,
}

const HEADER_BYTES: usize = 128;
const HAS_ALPHA: u32 = 0x1;
const HAS_FOUR_CC: u32 = 0x4;
const IS_CUBE: u32 = 0x200;
const MAX_SIDE: u32 = 8192;

pub fn level_side(side: u32, level: u32) -> u32 {
    (side >> level).max(1)
}

fn word(bytes: &[u8], at: usize) -> u32 {
    bytes.get(at..at + 4).map_or(0, |word| {
        u32::from_le_bytes([word[0], word[1], word[2], word[3]])
    })
}

/// `None` for a file that is damaged or in a format the game does not use.
pub fn parse_dds(bytes: &[u8]) -> Option<DdsImage> {
    if bytes.len() < HEADER_BYTES || !bytes.starts_with(b"DDS ") {
        return None;
    }
    let (height, width) = (word(bytes, 12), word(bytes, 16));
    if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
        return None;
    }
    let largest = width.max(height).ilog2() + 1;
    let levels = word(bytes, 28).clamp(1, largest);
    let flags = word(bytes, 80);
    let bits = word(bytes, 88);
    let format = if flags & HAS_FOUR_CC == 0 {
        DdsFormat::Rgba
    } else {
        match &bytes[84..88] {
            b"DXT1" => DdsFormat::Dxt1,
            b"DXT3" => DdsFormat::Dxt3,
            b"DXT5" => DdsFormat::Dxt5,
            _ => return None,
        }
    };
    if format == DdsFormat::Rgba && !matches!(bits, 8 | 16 | 24 | 32) {
        return None;
    }
    let alpha = if flags & HAS_ALPHA == 0 {
        0
    } else {
        word(bytes, 104)
    };
    let masks = [word(bytes, 92), word(bytes, 96), word(bytes, 100), alpha];
    let mut at = HEADER_BYTES;
    let mut faces = Vec::new();
    for _ in 0..if word(bytes, 112) & IS_CUBE == 0 {
        1
    } else {
        6
    } {
        let mut images = Vec::new();
        for level in 0..levels {
            let (w, h) = (level_side(width, level), level_side(height, level));
            let blocks = w.div_ceil(4) as usize * h.div_ceil(4) as usize;
            let size = match format {
                DdsFormat::Rgba => w as usize * h as usize * (bits as usize / 8),
                DdsFormat::Dxt1 => blocks * 8,
                DdsFormat::Dxt3 | DdsFormat::Dxt5 => blocks * 16,
            };
            let Some(data) = bytes.get(at..at + size) else {
                break;
            };
            images.push(if format == DdsFormat::Rgba {
                to_rgba(data, bits as usize / 8, masks)
            } else {
                data.to_vec()
            });
            at += size;
        }
        if images.is_empty() {
            return None;
        }
        faces.push(images);
    }
    // Faces cut short to different depths would not make one cube.
    let depth = faces.iter().map(Vec::len).min()?;
    faces.iter_mut().for_each(|face| face.truncate(depth));
    Some(DdsImage {
        width,
        height,
        format,
        faces,
    })
}

fn to_rgba(data: &[u8], step: usize, masks: [u32; 4]) -> Vec<u8> {
    let grey = masks[1] == 0 && masks[2] == 0;
    let channels: [u32; 4] =
        std::array::from_fn(|c| if grey && c < 3 { masks[0] } else { masks[c] });
    data.chunks_exact(step)
        .flat_map(|pixel| {
            let value = pixel
                .iter()
                .rev()
                .fold(0_u32, |value, byte| value << 8 | u32::from(*byte));
            let mut out = [0_u8; 4];
            for (c, mask) in channels.into_iter().enumerate() {
                out[c] = if mask == 0 {
                    if c == 3 {
                        255
                    } else {
                        0
                    }
                } else {
                    let shift = mask.trailing_zeros();
                    let share = f64::from((value & mask) >> shift) / f64::from(mask >> shift);
                    (share * 255.).round() as u8
                };
            }
            out
        })
        .collect()
}

/// The pixels of one level, for a size the graphics card does not take in
/// blocks.
pub fn decode_dxt(data: &[u8], width: u32, height: u32, format: DdsFormat) -> Vec<u8> {
    let (width, height) = (width as usize, height as usize);
    let mut out = vec![0_u8; width * height * 4];
    let block_bytes = if format == DdsFormat::Dxt1 { 8 } else { 16 };
    let across = width.div_ceil(4);
    for (index, block) in data.chunks_exact(block_bytes).enumerate() {
        let (bx, by) = (index % across * 4, index / across * 4);
        let colour = &block[block_bytes - 8..];
        let palette = palette(colour, format == DdsFormat::Dxt1);
        let alphas = alphas(block);
        for i in 0..16 {
            let (x, y) = (bx + (i & 3), by + (i >> 2));
            if x >= width || y >= height {
                continue;
            }
            let mut pixel = palette[usize::from(colour[4 + (i >> 2)] >> ((i & 3) * 2) & 3)];
            match format {
                DdsFormat::Dxt3 => pixel[3] = (block[i >> 1] >> ((i & 1) * 4) & 15) * 17,
                DdsFormat::Dxt5 => {
                    let bits = u64::from_le_bytes(std::array::from_fn(|b| block[b])) >> 16;
                    pixel[3] = alphas[(bits >> (i * 3) & 7) as usize];
                }
                DdsFormat::Dxt1 | DdsFormat::Rgba => {}
            }
            let to = (y * width + x) * 4;
            out[to..to + 4].copy_from_slice(&pixel);
        }
    }
    out
}

fn alphas(block: &[u8]) -> [u8; 8] {
    let (a, b) = (u32::from(block[0]), u32::from(block[1]));
    let steps: u32 = if a > b { 7 } else { 5 };
    let mut out = [0_u8; 8];
    out[7] = 255;
    out[0] = block[0];
    out[1] = block[1];
    for i in 1..steps {
        out[i as usize + 1] = (((steps - i) * a + i * b) as f32 / steps as f32).round() as u8;
    }
    out
}

fn palette(colour: &[u8], may_be_clear: bool) -> [[u8; 4]; 4] {
    let packed = [0, 2].map(|at| u16::from_le_bytes([colour[at], colour[at + 1]]));
    let ends = packed.map(|value| {
        let part = |bits: u16, top: u16| (f32::from(bits) * 255. / f32::from(top)).round() as u16;
        [
            part(value >> 11, 31),
            part(value >> 5 & 63, 63),
            part(value & 31, 31),
        ]
    });
    let three = may_be_clear && packed[0] <= packed[1];
    let mut out = [[0, 0, 0, 255]; 4];
    for c in 0..3 {
        let (a, b) = (ends[0][c], ends[1][c]);
        let third = |sum: u16| (f32::from(sum) / 3.).round() as u8;
        out[0][c] = a as u8;
        out[1][c] = b as u8;
        out[2][c] = if three {
            ((a + b) / 2) as u8
        } else {
            third(2 * a + b)
        };
        out[3][c] = if three { 0 } else { third(a + 2 * b) };
    }
    if three {
        out[3][3] = 0;
    }
    out
}

pub const SCM_VERTEX_BYTES: usize = 68;

/// A mesh of the game. A vertex of an SCM file already has the layout a
/// graphics card reads, so its bytes go there as they are.
pub struct ScmMesh {
    pub vertices: Vec<u8>,
    pub indices: Vec<u8>,
    pub index_count: i32,
    /// From the mesh's origin to its farthest corner.
    pub radius: f32,
}

/// `None` for a file that is damaged.
pub fn parse_scm(bytes: &[u8]) -> Option<ScmMesh> {
    if bytes.len() < 48 || !bytes.starts_with(b"MODL") {
        return None;
    }
    let [vertex_at, vertex_count, index_at, index_count] =
        [16, 24, 28, 32].map(|at| word(bytes, at) as usize);
    let block = |at: usize, count: usize, size: usize| {
        let end = at.checked_add(count.checked_mul(size)?)?;
        bytes.get(at..end).filter(|_| count > 0)
    };
    let vertices = block(vertex_at, vertex_count, SCM_VERTEX_BYTES)?;
    let indices = block(index_at, index_count, 2)?;
    if indices
        .as_chunks()
        .0
        .iter()
        .any(|index| usize::from(u16::from_le_bytes(*index)) >= vertex_count)
    {
        return None;
    }
    let radius = vertices
        .as_chunks::<SCM_VERTEX_BYTES>()
        .0
        .iter()
        .map(|vertex| {
            [0, 4, 8]
                .map(|at| f32::from_bits(word(vertex, at)).powi(2))
                .iter()
                .sum::<f32>()
                .sqrt()
        })
        .fold(0., f32::max);
    Some(ScmMesh {
        vertices: vertices.to_vec(),
        indices: indices.to_vec(),
        index_count: i32::try_from(index_count).ok()?,
        radius,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dds(width: u32, height: u32, four_cc: &[u8; 4], bits: u32, masks: [u32; 4]) -> Vec<u8> {
        let mut file = vec![0; HEADER_BYTES];
        file[..4].copy_from_slice(b"DDS ");
        let mut put =
            |at: usize, value: u32| file[at..at + 4].copy_from_slice(&value.to_le_bytes());
        put(12, height);
        put(16, width);
        put(28, 1);
        put(80, if bits == 0 { HAS_FOUR_CC } else { HAS_ALPHA });
        put(88, bits);
        for (i, mask) in masks.into_iter().enumerate() {
            put(92 + i * 4, mask);
        }
        file[84..88].copy_from_slice(four_cc);
        file
    }

    #[test]
    fn plain_pixels_follow_their_masks() {
        let masks = [0x00ff_0000, 0x0000_ff00, 0x0000_00ff, 0xff00_0000];
        let mut file = dds(1, 1, &[0; 4], 32, masks);
        file.extend([1, 2, 3, 4]);
        let image = parse_dds(&file).unwrap();
        assert_eq!(image.faces[0][0], [3, 2, 1, 4]);
        assert!(parse_dds(&file[..HEADER_BYTES + 3]).is_none());
        assert!(parse_dds(&dds(4, 4, b"DX10", 0, [0; 4])).is_none());
    }

    #[test]
    fn blocks_become_pixels() {
        // White and black ends; the first row takes each entry of the palette.
        let colour = [0xff, 0xff, 0, 0, 0b1110_0100, 0, 0, 0];
        let pixels = decode_dxt(&colour, 4, 4, DdsFormat::Dxt1);
        assert_eq!(pixels[..4], [255; 4]);
        assert_eq!(pixels[4..8], [0, 0, 0, 255]);
        assert_eq!(pixels[8..12], [170, 170, 170, 255]);
        assert_eq!(pixels[12..16], [85, 85, 85, 255]);
        let mut block = vec![200, 100, 0b0000_1000, 0, 0, 0, 0, 0];
        block.extend(colour);
        let pixels = decode_dxt(&block, 2, 1, DdsFormat::Dxt5);
        assert_eq!((pixels[3], pixels[7]), (200, 100));
    }

    #[test]
    fn a_mesh_with_an_index_out_of_range_is_refused() {
        let mut file = vec![0_u8; 48 + SCM_VERTEX_BYTES + 2];
        file[..4].copy_from_slice(b"MODL");
        for (at, value) in [(16, 48_u32), (24, 1), (28, 48 + 68), (32, 1)] {
            file[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        file[48..52].copy_from_slice(&3_f32.to_le_bytes());
        assert_eq!(parse_scm(&file).unwrap().radius, 3.);
        let last = file.len() - 2;
        file[last] = 1;
        assert!(parse_scm(&file).is_none());
    }
}
