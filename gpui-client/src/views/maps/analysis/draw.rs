//! The layers drawn over a map's preview.
//!
//! Pathing has the colours of the FAF map editor's slope view: green where
//! the units can go, yellow where that is a steep slope, red where they
//! cannot. The red is the darkest of the three, so the picture also reads
//! without telling red from green.

use std::sync::Arc;

use faf_domain::protocol::navigation::Ground;
use gpui_kit::*;

use crate::theme::Tokens;

use super::model::{Layer, Reclaim, LEVELS, SIDE};

/// The colour of a kind of ground, on the map and in the legend. The unit
/// database's faction colours are the tokens' clear green, yellow and red,
/// and like the map under them they are the same in every theme.
pub fn ground_color(ground: Ground, colors: &Tokens) -> Hsla {
    let black = colors.color("map-border");
    match ground {
        Ground::Open => mix(colors.color("unitdb-aeon"), black, 0.2),
        Ground::Steep => colors.color("unitdb-seraphim"),
        Ground::Blocked => mix(colors.color("unitdb-cybran"), black, 0.35),
    }
}

/// The shades of the reclaim view from little mass to much. Each is lighter
/// than the one before, so they keep their order without any colour.
pub fn reclaim_colors(colors: &Tokens) -> [Hsla; LEVELS] {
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

/// A layer, with the area of the cell value `pointed` brought out, or with
/// the blocked ground where that is 0.
pub fn pathing(layer: &Layer, pointed: Option<u8>, colors: &Tokens) -> Option<Arc<RenderImage>> {
    let dimmed = pixel(colors.color("map-border"), 0.65);
    let [open, steep, blocked] = [
        (Ground::Open, 0.5),
        (Ground::Steep, 0.6),
        (Ground::Blocked, 0.62),
    ]
    .map(|(ground, opacity)| pixel(ground_color(ground, colors), opacity));
    picture(layer.cells.iter().zip(&layer.ground).map(|(cell, ground)| {
        let Some(ground) = ground else {
            return [0; 4];
        };
        let shown = match pointed {
            None => true,
            Some(0) => *ground == Ground::Blocked,
            Some(at) => *cell == at,
        };
        match ground {
            _ if !shown => dimmed,
            Ground::Open => open,
            Ground::Steep => steep,
            Ground::Blocked => blocked,
        }
    }))
}

/// The reclaim over the dimmed map: it glows up out of the ground without an
/// edge, through the legend's shades.
pub fn reclaim(reclaim: &Reclaim, colors: &Tokens) -> Option<Arc<RenderImage>> {
    const DIMMED: f32 = 0.5;
    let shades = reclaim_colors(colors);
    let dark = colors.color("map-border");
    let table: Vec<[u8; 4]> = (0..=u8::MAX)
        .map(|heat| {
            let heat = f32::from(heat) / f32::from(u8::MAX);
            let along = heat * (shades.len() - 1) as f32;
            let below = (along as usize).min(shades.len() - 2);
            let shade = mix(shades[below], shades[below + 1], along - below as f32);
            let glow = (heat / 0.3).min(1.);
            let glow = 0.88 * glow * glow * (3. - 2. * glow);
            // The glow over the dimming, as one colour.
            let opacity = glow + DIMMED * (1. - glow);
            pixel(mix(dark, shade, glow / opacity), opacity)
        })
        .collect();
    picture(reclaim.heat.iter().map(|heat| table[usize::from(*heat)]))
}
