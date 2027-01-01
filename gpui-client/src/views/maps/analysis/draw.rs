//! The layers drawn over a map's preview.
//!
//! The map stays readable: ground the units reach keeps its own colours under
//! a light tint, and what they cannot reach is dimmed. A line along its
//! border tells an area from the next; the colour only helps the eye along,
//! since every area also carries its letter.

use std::sync::Arc;

use gpui_kit::*;

use crate::theme::Tokens;

use super::model::{Layer, Reclaim, LEVELS, REST, SIDE};

/// Areas past the eighth have no colour of their own: the chart colours are
/// eight that stay apart for every kind of colour vision.
const AREA_COLORS: [&str; 8] = [
    "chart-1", "chart-2", "chart-3", "chart-4", "chart-5", "chart-6", "chart-7", "chart-8",
];
/// A border's width and the reach of the tint beside it, in thirds of a pixel
/// of the picture.
const LINE: u8 = 9;
const FADE: u8 = 54;

/// The colour of the area at `index`, as its letter and its border have it.
pub fn area_color(index: usize, colors: &Tokens) -> Hsla {
    AREA_COLORS
        .get(index)
        .map_or_else(|| colors.color("on-picture"), |name| colors.color(name))
}

/// The shades of the reclaim view from little mass to much. Each is lighter
/// than the one before, so they keep their order without any colour.
pub fn reclaim_colors(colors: &Tokens) -> [Hsla; LEVELS as usize] {
    let (dark, amber, light) = (
        colors.color("map-border"),
        colors.color("chart-4"),
        colors.color("on-picture"),
    );
    [
        mix(amber, dark, 0.55),
        mix(amber, dark, 0.25),
        amber,
        mix(amber, light, 0.45),
        mix(amber, light, 0.85),
    ]
}

/// `share` of the way from `from` to `to`.
fn mix(from: Hsla, to: Hsla, share: f32) -> Hsla {
    let (from, to) = (Rgba::from(from), Rgba::from(to));
    let between = |from: f32, to: f32| from + (to - from) * share;
    Rgba {
        r: between(from.r, to.r),
        g: between(from.g, to.g),
        b: between(from.b, to.b),
        a: 1.,
    }
    .into()
}

/// A pixel in GPUI's order, blue first.
fn pixel(color: Hsla, opacity: f32) -> [u8; 4] {
    let color = Rgba::from(color);
    [color.b, color.g, color.r, opacity].map(|part| (part * 255.).round() as u8)
}

fn picture(pixels: impl Iterator<Item = [u8; 4]>) -> Option<Arc<RenderImage>> {
    let mut bytes = Vec::with_capacity(SIDE * SIDE * 4);
    pixels.for_each(|pixel| bytes.extend_from_slice(&pixel));
    let image = image::RgbaImage::from_raw(SIDE as u32, SIDE as u32, bytes)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(image)])))
}

/// A layer, with the area of the cell value `pointed` brought out.
pub fn pathing(layer: &Layer, pointed: Option<u8>, colors: &Tokens) -> Option<Arc<RenderImage>> {
    let shadow = colors.color("map-border");
    // Every pixel is one of few: per cell value, by the distance to the border.
    let table: Vec<[[u8; 4]; FADE as usize + 1]> = (0..=u8::MAX)
        .map(|cell| {
            let color = match cell {
                0 => shadow,
                REST => colors.color("on-picture"),
                cell => area_color(usize::from(cell) - 1, colors),
            };
            std::array::from_fn(|distance| {
                let distance = distance as u8;
                let beside = f32::from(FADE - distance) / f32::from(FADE);
                match pointed {
                    _ if cell == 0 => pixel(shadow, if pointed == Some(0) { 0.78 } else { 0.62 }),
                    Some(at) if at != cell => pixel(shadow, 0.4),
                    // The small areas are many and matter least.
                    None if cell == REST => pixel(color, if distance <= LINE { 0.55 } else { 0. }),
                    _ if distance <= LINE => pixel(color, 1.),
                    Some(_) => pixel(color, 0.3 + 0.3 * beside),
                    None => pixel(color, 0.12 + 0.4 * beside * beside),
                }
            })
        })
        .collect();
    picture(
        layer
            .cells
            .iter()
            .zip(&layer.edges)
            .map(|(cell, edge)| table[usize::from(*cell)][usize::from((*edge).min(FADE))]),
    )
}

/// The reclaim over the dimmed map.
pub fn reclaim(reclaim: &Reclaim, colors: &Tokens) -> Option<Arc<RenderImage>> {
    let shades = reclaim_colors(colors);
    let table: [[u8; 4]; LEVELS as usize + 1] = std::array::from_fn(|level| match level {
        0 => pixel(colors.color("map-border"), 0.5),
        level => pixel(shades[level - 1], 0.6 + 0.08 * level as f32),
    });
    picture(reclaim.cells.iter().map(|level| table[usize::from(*level)]))
}
