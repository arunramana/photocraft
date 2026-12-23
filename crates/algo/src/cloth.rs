//! Lays a flat layer (text, a logo) on the folded cloth in a photo the way a print on it would look:
//! [`crate::surface_blend`] uses it when it has a depth map of the surface.
//!
//! [`Cloth::from_depth`] turns the depth into the cloth's relief and unrolls that onto a flat sheet
//! ([`crate::unroll`]). It needs only the photo, so a live preview keeps it while the layer moves.
//! [`Cloth::fold`] then puts the layer on the sheet where the person placed it and folds the sheet
//! back: a letter narrows where the cloth turns away and carries on past the fold, instead of being
//! pushed about or cut.
//!
//! A depth map says which parts are nearer, not by how much, so how deep the folds are is a setting:
//! `fold_depth` is the slope (rise over run) that only the steepest [`STEEP`] of the cloth exceeds.

use photocraft_geom::Rect;

use crate::fxutil::gauss_blur_n;
use crate::image::{Edge, Image};
use crate::photo_util::par_rows;
use crate::surface_blend::{SOLID, quantile};
use crate::unroll::{Sheet, unroll};

/// Depth smoothing before anything is measured from it, as a fraction of the image's longer side,
/// so a model's fine noise doesn't bend the layer.
const SMOOTH: f32 = 0.004;
/// The blur whose result is taken away from the depth, as a fraction of the image's longer side:
/// what is left is the folds, without the photo's overall tilt towards the camera.
const TILT: f32 = 0.08;
/// The share of the cloth that may be steeper than the fold depth: the sharpest creases, whose
/// slope varies too much from photo to photo to measure the others by.
const STEEP: f32 = 0.05;
/// Samples across and down each pixel, so a letter squeezed into a fold keeps smooth edges.
const SAMPLES: usize = 3;

/// Cloth in an image, unrolled.
#[derive(Clone, Debug, PartialEq)]
pub struct Cloth {
    sheet: Sheet,
    /// Sheet pixels per image pixel: under 1 when the depth was measured on a reduced image.
    zoom: f32,
}

/// A solid pixel of the layer: where it is in the image, and where the cloth under it is on the sheet.
struct Spot {
    here: [f32; 2],
    under: [f32; 2],
}

/// The cloth's height at each pixel, in pixels, from its smoothed depth less the broad tilt.
fn relief(depth: &[f32], w: usize, h: usize, fold_depth: f32) -> Vec<f32> {
    let side = w.max(h) as f32;
    let mut z: Vec<f32> = depth.iter().map(|d| if d.is_finite() { *d } else { 0.0 }).collect();
    let mut tilt = z.clone();
    gauss_blur_n(&mut z, w, h, 1, side * SMOOTH);
    gauss_blur_n(&mut tilt, w, h, 1, side * TILT);
    for (z, t) in z.iter_mut().zip(&tilt) {
        *z -= t;
    }
    let at = |x: usize, y: usize| z[y * w + x];
    let mut slopes: Vec<f32> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (l, r, u, d) = (x.saturating_sub(1), (x + 1).min(w - 1), y.saturating_sub(1), (y + 1).min(h - 1));
            ((at(r, y) - at(l, y)) / (r - l) as f32).hypot((at(x, d) - at(x, u)) / (d - u) as f32)
        })
        .collect();
    let steep = quantile(&mut slopes, 1.0 - STEEP);
    let scale = if steep > 1e-6 { fold_depth / steep } else { 0.0 };
    z.into_iter().map(|z| z * scale).collect()
}

impl Cloth {
    /// The cloth in an image whose longer side is `image_side` pixels, from `depth`: one value per
    /// pixel of the whole image, larger where the cloth is nearer, in any units. The depth may be
    /// measured on a reduced copy (`w` × `h`). `None` when `depth` is not `w` × `h` or can't be
    /// unrolled.
    #[must_use]
    pub fn from_depth(depth: &[f32], w: usize, h: usize, image_side: usize, fold_depth: f32) -> Option<Cloth> {
        if w < 2 || h < 2 || w.checked_mul(h) != Some(depth.len()) {
            return None;
        }
        let fold_depth = if fold_depth.is_finite() { fold_depth.max(0.0) } else { 0.0 };
        let sheet = unroll(&relief(depth, w, h, fold_depth), w, h)?;
        Some(Cloth { sheet, zoom: w.max(h) as f32 / image_side.max(1) as f32 })
    }

    /// Where the cloth seen at (`x`, `y`) in the image lies on the flat sheet, in image pixels.
    fn at(&self, x: f32, y: f32) -> [f32; 2] {
        self.sheet.at(x * self.zoom - 0.5, y * self.zoom - 0.5).map(|v| (v + 0.5) / self.zoom)
    }

    /// The straight RGBA layer `px`, which covers `area` of the image, folded with the cloth: it stays
    /// where it is and upright on average. Unchanged when nothing in it is solid.
    #[must_use]
    pub fn fold(&self, px: Vec<[f32; 4]>, area: Rect) -> Vec<[f32; 4]> {
        let w = area.width() as usize;
        let centre = |i: usize| [area.x0 as f32 + (i % w) as f32 + 0.5, area.y0 as f32 + (i / w) as f32 + 0.5];
        let solid: Vec<Spot> =
            px.iter().enumerate().filter(|(_, p)| p[3] >= SOLID).map(|(i, _)| centre(i)).map(|here| Spot { here, under: self.at(here[0], here[1]) }).collect();
        if solid.is_empty() {
            return px;
        }
        let mean = |v: &dyn Fn(&Spot) -> f32| solid.iter().map(|s| f64::from(v(s))).sum::<f64>() / solid.len() as f64;
        let here = [mean(&|s| s.here[0]) as f32, mean(&|s| s.here[1]) as f32];
        let under = [mean(&|s| s.under[0]) as f32, mean(&|s| s.under[1]) as f32];
        // The turn that lines the sheet up with the image best under the layer (least squares).
        let cos = mean(&|s| (s.under[0] - under[0]) * (s.here[0] - here[0]) + (s.under[1] - under[1]) * (s.here[1] - here[1]));
        let sin = mean(&|s| (s.under[0] - under[0]) * (s.here[1] - here[1]) - (s.under[1] - under[1]) * (s.here[0] - here[0]));
        let size = cos.hypot(sin);
        let (cos, sin) = if size > 1e-9 { ((cos / size) as f32, (sin / size) as f32) } else { (1.0, 0.0) };
        let src = Image { rect: area, ch: 4, data: px.iter().flatten().copied().collect() };
        let mut out = vec![[0.0f32; 4]; px.len()];
        par_rows(&mut out, w, 1, |y, row| {
            let mut sample = [0.0f32; 4];
            for (x, o) in row.iter_mut().enumerate() {
                let mut sum = [0.0f32; 4];
                for k in 0..SAMPLES * SAMPLES {
                    let offset = |k: usize| (k as f32 + 0.5) / SAMPLES as f32;
                    let [u, v] = self.at((area.x0 + x as i32) as f32 + offset(k % SAMPLES), (area.y0 + y as i32) as f32 + offset(k / SAMPLES));
                    let (u, v) = (u - under[0], v - under[1]);
                    src.sample(here[0] + cos * u - sin * v, here[1] + sin * u + cos * v, Edge::Transparent, area, true, &mut sample);
                    for c in 0..3 {
                        sum[c] += sample[c] * sample[3];
                    }
                    sum[3] += sample[3];
                }
                if sum[3] > 0.0 {
                    *o = [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3], sum[3] / (SAMPLES * SAMPLES) as f32];
                }
            }
        });
        out
    }
}

#[cfg(test)]
#[path = "cloth_tests.rs"]
mod tests;
