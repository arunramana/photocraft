//! AI finish: takes a picture-editing model's pass over an effect's result and keeps only what it
//! is good at. Models such as FLUX.2 klein give printed ink a believable surface but also drift
//! the colours (a bright blue cloth comes back grey-blue) and can redraw shapes. So the finish
//! keeps the built-in result's colour and light, takes only the model's fine detail, writes it
//! only into the layer (whose alpha never changes), and first checks that the model kept the
//! layer's outline where it was ([`edges_kept`]).
//!
//! All pictures are straight RGBA `0..=1`, the same `w` × `h`, and sRGB-encoded.

use crate::matting::gaussian_blur;

/// How far apart, in pixels, the colour and light the built-in result keeps are from the detail
/// the model gives: detail finer than this comes from the model.
pub const DETAIL_SIGMA: f32 = 3.0;

/// How much of the model's detail the layer takes: at half, the ink gains a printed surface without
/// looking like puff paint.
pub const STRENGTH: f32 = 0.5;

/// The share of the layer's outline the model must keep for its pass to be used.
pub const KEEP: f32 = 0.85;

/// How far, in pixels, the model's edge may sit from the layer's and still count as kept.
const REACH: usize = 2;

/// The layer over `below`, as one opaque picture: what the model is shown.
pub fn composite(layer: &[[f32; 4]], below: &[[f32; 4]]) -> Vec<[f32; 4]> {
    layer
        .iter()
        .zip(below)
        .map(|(l, b)| {
            let a = l[3].clamp(0.0, 1.0);
            [l[0] * a + b[0] * (1.0 - a), l[1] * a + b[1] * (1.0 - a), l[2] * a + b[2] * (1.0 - a), 1.0]
        })
        .collect()
}

fn luma(px: &[[f32; 4]]) -> Vec<f32> {
    px.iter().map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).collect()
}

/// How steeply brightness changes at each pixel (largest step to a right or lower neighbour).
fn gradient(l: &[f32], w: usize, h: usize) -> Vec<f32> {
    (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let right = if x + 1 < w { (l[i + 1] - l[i]).abs() } else { 0.0 };
            let down = if y + 1 < h { (l[i + w] - l[i]).abs() } else { 0.0 };
            right.max(down)
        })
        .collect()
}

/// The share of the layer's outline (where its alpha crosses one half) at which the model's
/// picture `ai` still has an edge at least half as strong as the built-in picture `built`, within
/// [`REACH`] pixels. 1 when the outline stayed put, low when the model moved or redrew the layer;
/// a change of colour alone keeps it high. 1 for a layer with no visible outline.
pub fn edges_kept(layer: &[[f32; 4]], built: &[[f32; 4]], ai: &[[f32; 4]], w: usize, h: usize) -> f32 {
    let (g_built, g_ai) = (gradient(&luma(built), w, h), gradient(&luma(ai), w, h));
    let inside = |i: usize| layer[i][3] >= 0.5;
    let (mut outline, mut kept) = (0usize, 0usize);
    for (i, &edge) in g_built.iter().enumerate() {
        let (x, y) = (i % w, i / w);
        let crosses = (x + 1 < w && inside(i) != inside(i + 1)) || (y + 1 < h && inside(i) != inside(i + w));
        if !crosses || edge < 0.02 {
            continue;
        }
        outline += 1;
        let near = (y.saturating_sub(REACH)..(y + REACH + 1).min(h))
            .flat_map(|yy| (x.saturating_sub(REACH)..(x + REACH + 1).min(w)).map(move |xx| yy * w + xx))
            .map(|j| g_ai[j])
            .fold(0.0f32, f32::max);
        if near >= 0.5 * edge {
            kept += 1;
        }
    }
    if outline == 0 { 1.0 } else { kept as f32 / outline as f32 }
}

/// Swaps the layer's fine detail for the model's: each visible pixel of `layer` gains [`STRENGTH`]
/// of the detail of `ai` finer than [`DETAIL_SIGMA`] and loses as much of that of `built`, so its
/// colour and light stay the built-in result's. The swap fades out towards the layer's outline,
/// where an edge the model drew a pixel off would otherwise leave a dark or light rim. Alpha and
/// transparent pixels are left as they are.
pub fn finish_layer(layer: &mut [[f32; 4]], built: &[[f32; 4]], ai: &[[f32; 4]], w: usize, h: usize) {
    let alpha: Vec<f32> = layer.iter().map(|p| p[3].clamp(0.0, 1.0)).collect();
    // None on the outline (blurred alpha one half), rising smoothly to full well inside.
    let depth: Vec<f32> = gaussian_blur(&alpha, w, h, DETAIL_SIGMA).iter().map(|&s| ((s - 0.5) / 0.4).clamp(0.0, 1.0).powi(2)).collect();
    for c in 0..3 {
        let channel = |px: &[[f32; 4]]| px.iter().map(|p| p[c]).collect::<Vec<f32>>();
        let (b, a) = (channel(built), channel(ai));
        let (b_soft, a_soft) = (gaussian_blur(&b, w, h, DETAIL_SIGMA), gaussian_blur(&a, w, h, DETAIL_SIGMA));
        for (i, p) in layer.iter_mut().enumerate() {
            if p[3] > 0.0 {
                p[c] = (p[c] + STRENGTH * depth[i] * ((a[i] - a_soft[i]) - (b[i] - b_soft[i]))).clamp(0.0, 1.0);
            }
        }
    }
}

#[cfg(test)]
#[path = "ai_finish_tests.rs"]
mod tests;
