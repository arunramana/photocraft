//! Blend Into Surface: makes a layer (text, a logo) look printed on the surface below it, such
//! as cloth, by following its folds, its light and its weave.
//!
//! The surface is analysed once into three maps ([`analyse`]), all from its brightness in linear
//! light:
//!
//! - **shading**: brightness with the weave blurred away (0.2 % of the image size), then smoothed
//!   by an edge-preserving (guided) filter over about 0.5 %, the light and shadow of the folds. A sharp fold keeps its edge here, so its shadow
//!   reaches the ink as light, a band over the letters, instead of a line through them;
//! - **detail**: brightness divided by shading, the fine weave around 1.0;
//! - **height**: brightness blurred at 1.5 %, a smooth stand-in for the surface's relief.
//!
//! The blurs are sized from the whole image, so a caller may analyse only the area around the
//! layer (with [`MARGIN`] around it) and get the same shading and weave there. The height is then
//! scaled to the relief of that area alone, so a deep fold elsewhere in the photo doesn't flatten
//! the bend under the layer.
//!
//! [`blend`] then warps the layer by the height map, measured from the height under the layer so
//! it bends in place instead of sliding away. The shift is vertical only, as a camera looking
//! down on the surface sees a raised fold: shifting both ways at once shears upright strokes.
//! It multiplies the layer's colour by the shading, relative to the brightest light on the surface
//! around the layer, and by the weave, the way ink printed on cloth is lit: a layer wholly in a
//! fold's shadow comes out darker than one in the light, though it takes only [`SHADOW`] of the
//! shadow's depth, as ink covers the cloth instead of tinting it. Printed ink also reflects less
//! than the colour chosen on screen, so at full shading the colour is taken at [`INK`] of its
//! value, which leaves white ink room to show the weave and the lit side of a fold instead of
//! clipping to flat white. It adds a little of the surface's highlights back on top as a sheen, so
//! folds also show through dark ink, which a multiply alone cannot brighten. The maps are kept
//! apart from the blend so a live preview can reuse them while the layer moves.
//!
//! Brightness follows a fold's slope rather than its height, so on glossy cloth the bend can
//! wobble. A depth map of the surface (how near each pixel is, from a model) fixes that:
//! [`SurfaceMaps::with_depth`] takes the height from the depth instead, with the photo's overall
//! tilt removed, and marks where one fold overlaps another. There the layer is tucked: the ink on
//! the far side of the front fold's edge is hidden, as if the cloth folded over it.

use photocraft_color::ColorMode;
use photocraft_color::convert::{linear_to_srgb, srgb_to_linear};
use photocraft_geom::Rect;

use crate::Ctx;
use crate::distort::remap;
use crate::fxutil::gauss_blur_n;
use crate::image::{Edge, Image};

/// Blur that removes the weave before the shading filter, as a fraction of the image's longer side.
const WEAVE_SIGMA: f32 = 0.002;
/// Shading filter radius, as a fraction of the image's longer side.
const SHADING_RADIUS: f32 = 0.005;
/// Shading filter smoothing, in linear brightness squared: brightness steps much larger than its
/// square root (a fold's edge) are kept, smaller ones (the weave) are smoothed away.
const SHADING_EPS: f32 = 0.002;
/// Height blur, as a fraction of the image's longer side.
const HEIGHT_SIGMA: f32 = 0.015;
/// Largest warp, at `warp` = 1, as a fraction of the image's longer side, for a height range of 1.
const MAX_WARP: f32 = 0.04;
/// The brightest the shading may make the layer, relative to its typical light.
const MAX_LIGHT: f32 = 1.8;
/// Weave contrast limits, so one dark thread or a speck of light doesn't blow out the ink.
const DETAIL_RANGE: (f32, f32) = (0.3, 2.5);
/// Share of the surface's highlights laid over the ink at full shading: a little, so satin keeps its
/// sheen on the ink without the cloth's shine washing through it.
const SHEEN: f32 = 0.1;
/// How much of a fold's shadow the ink takes at full shading. Printed ink covers the cloth, so a
/// deep crease dims it less than the bare cloth beside it; at the cloth's full depth, light ink in
/// a crease reads as a hole showing the cloth.
const SHADOW: f32 = 0.6;
/// A pixel at least this opaque counts as part of the layer when measuring under it.
const SOLID: f32 = 0.5;
/// The quantile of the light on the analysed surface that counts as full light: the brightest
/// cloth around the layer, short of a few specks.
const FULL_LIGHT: f32 = 0.99;
/// How much light printed ink reflects at full shading, as a share of its chosen colour.
const INK: f32 = 0.85;
/// How far around the layer to analyse, as a fraction of the image's longer side: three height
/// blurs plus the largest warp, so the maps and the warp inside match a whole-image analysis.
pub const MARGIN: f32 = 3.0 * HEIGHT_SIGMA + MAX_WARP + 0.01;
/// How far around the layer to measure depth, as a fraction of the image's longer side: a depth
/// model needs this much of the surface around the layer to judge which fold is in front.
pub const DEPTH_MARGIN: f32 = 0.15;
/// Depth smoothing before anything is measured from it, as a fraction of the image's longer side,
/// so a model's fine noise doesn't bend the layer.
const DEPTH_SMOOTH: f32 = 0.004;
/// The blur whose result is taken away from the depth, as a fraction of the image's longer side:
/// what is left is the folds, without the photo's overall tilt towards the camera.
const DEPTH_TILT: f32 = 0.08;
/// How far a front fold can hide the layer behind it, as a fraction of the image's longer side:
/// a thin strip, so a letter reads as tucked under the fold rather than cut away beside it.
const TUCK_REACH: f32 = 0.006;
/// How much nearer (of the depth range around the layer) a surface within [`TUCK_REACH`] must be
/// before it hides the layer, so a ripple hides nothing; with [`TUCK_SOFT`], the width of the fade
/// from shown to hidden.
const TUCK_JUMP: f32 = 0.15;
const TUCK_SOFT: f32 = 0.03;

/// How strongly each cue is applied, each 0..=1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// How far the folds bend the layer.
    pub warp: f32,
    /// How much of the surface's light and shadow the layer takes.
    pub shading: f32,
    /// How much of the surface's weave shows through the layer.
    pub texture: f32,
}

/// What [`blend`] needs from the surface, measured once by [`analyse`].
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceMaps {
    w: usize,
    h: usize,
    /// The longer side of the whole image, which sizes the blurs and the warp.
    scale: f32,
    shading: Vec<f32>,
    detail: Vec<f32>,
    /// Relief scaled to -0.5..=0.5 by the 2nd and 98th percentiles.
    height: Vec<f32>,
    /// How much of the layer shows at each pixel, 0..=1: less where a nearer fold overlaps it.
    /// `None` without a depth map.
    tuck: Option<Vec<f32>>,
}

fn luma(p: [f32; 3]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

fn decoder(linear: bool) -> impl Fn(f32) -> f32 {
    move |v: f32| {
        let v = if v.is_finite() { v.max(0.0) } else { 0.0 };
        if linear { v } else { srgb_to_linear(v.min(1.0)) }
    }
}

/// The value at fraction `q` (0..=1) of `v`, which is reordered.
fn quantile(v: &mut [f32], q: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let k = ((v.len() - 1) as f32 * q.clamp(0.0, 1.0)).round() as usize;
    *v.select_nth_unstable_by(k, f32::total_cmp).1
}

/// Measures the surface in straight RGBA `px` (`w` × `h`), part of an image whose longer side is
/// `scale` pixels: pass the whole image's size when `px` is a crop of it. `linear`: the values
/// are linear light (32-bit documents); otherwise sRGB-encoded. Transparent pixels count as black.
pub fn analyse(px: &[[f32; 4]], w: usize, h: usize, scale: usize, linear: bool) -> SurfaceMaps {
    let n = (w * h).min(px.len());
    let decode = decoder(linear);
    let lum: Vec<f32> = px[..n].iter().map(|p| luma([decode(p[0]), decode(p[1]), decode(p[2])]) * p[3].clamp(0.0, 1.0)).collect();
    let scale = scale.max(w).max(h) as f32;
    let radius = (scale * SHADING_RADIUS).round().max(1.0) as usize;
    // The weave is blurred away first, so a coarse, contrasty weave (denim's white threads) can't
    // pass the filter as edges; the folds are broader and keep theirs.
    let mut base = lum.clone();
    gauss_blur_n(&mut base, w, h, 1, scale * WEAVE_SIGMA);
    let shading = crate::matting::guided_filter_gray(&base, &base, w, h, radius, SHADING_EPS);
    let detail = lum.iter().zip(&shading).map(|(l, s)| (l + 1e-4) / (s + 1e-4)).collect();
    let mut height = lum;
    gauss_blur_n(&mut height, w, h, 1, scale * HEIGHT_SIGMA);
    stretch(&mut height);
    for v in &mut height {
        *v -= 0.5;
    }
    SurfaceMaps { w, h, scale, shading, detail, height, tuck: None }
}

/// Scales `v` to 0..=1 by its 2nd and 98th percentiles.
fn stretch(v: &mut [f32]) {
    let mut sorted = v.to_vec();
    let (lo, hi) = (quantile(&mut sorted, 0.02), quantile(&mut sorted, 0.98));
    let range = (hi - lo).max(1e-6);
    for x in v {
        *x = ((*x - lo) / range).clamp(0.0, 1.0);
    }
}

/// The largest value within `r` pixels of each pixel of `v` (`w` × `h`), along rows then columns:
/// a square of side `2r + 1`.
fn max_near(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut rows = vec![0.0f32; v.len()];
    for y in 0..h {
        let line = &v[y * w..(y + 1) * w];
        for x in 0..w {
            rows[y * w + x] = line[x.saturating_sub(r)..(x + r + 1).min(w)].iter().copied().fold(f32::MIN, f32::max);
        }
    }
    let mut out = vec![0.0f32; v.len()];
    for x in 0..w {
        for y in 0..h {
            out[y * w + x] = (y.saturating_sub(r)..(y + r + 1).min(h)).map(|k| rows[k * w + x]).fold(f32::MIN, f32::max);
        }
    }
    out
}

impl SurfaceMaps {
    /// These maps with the surface's relief taken from `depth` (one value per pixel, larger where
    /// the surface is nearer, in any units) instead of its brightness, and with the layer tucked
    /// under any fold that overlaps another. Unchanged when `depth` is not one value per pixel or
    /// is flat.
    #[must_use]
    pub fn with_depth(mut self, depth: &[f32]) -> Self {
        let (w, h) = (self.w, self.h);
        if depth.len() != w * h || w == 0 || h == 0 {
            return self;
        }
        let mut near: Vec<f32> = depth.iter().map(|d| if d.is_finite() { *d } else { 0.0 }).collect();
        gauss_blur_n(&mut near, w, h, 1, self.scale * DEPTH_SMOOTH);
        let (lo, hi) = near.iter().fold((f32::MAX, f32::MIN), |(lo, hi), d| (lo.min(*d), hi.max(*d)));
        if hi - lo <= 1e-6 {
            return self;
        }
        // The folds: the depth less its broad tilt, as the height the warp follows.
        let mut tilt = near.clone();
        gauss_blur_n(&mut tilt, w, h, 1, self.scale * DEPTH_TILT);
        let mut height: Vec<f32> = near.iter().zip(&tilt).map(|(d, t)| d - t).collect();
        stretch(&mut height);
        self.height = height.into_iter().map(|v| v - 0.5).collect();
        // The tuck: hidden where a surface close by is clearly nearer, so only the far side of a
        // front fold's edge loses ink and the edge stays sharp along the front fold.
        stretch(&mut near);
        let r = ((self.scale * TUCK_REACH).round() as usize).max(1);
        let front = max_near(&near, w, h, r);
        self.tuck = Some(near.iter().zip(&front).map(|(d, f)| ((TUCK_JUMP + TUCK_SOFT - (f - d)) / TUCK_SOFT).clamp(0.0, 1.0)).collect());
        self
    }
}

/// The value at fraction `q` of `map` under the solid pixels of `px`, or `None` when nothing is
/// solid.
fn quantile_under(map: &[f32], px: &[[f32; 4]], q: f32) -> Option<f32> {
    let mut under: Vec<f32> = map.iter().zip(px).filter(|(_, p)| p[3] >= SOLID).map(|(v, _)| *v).collect();
    (!under.is_empty()).then(|| quantile(&mut under, q))
}

/// Bends `px` along the surface's relief: each pixel reads the layer from a vertical offset set
/// by the height map, measured from `centre` so the layer stays where it was put.
fn warp(px: &mut [[f32; 4]], maps: &SurfaceMaps, amount: f32, centre: f32) {
    let (w, h) = (maps.w, maps.h);
    let rect = Rect::new(0, 0, w as i32, h as i32);
    let reach = amount * MAX_WARP * maps.scale;
    let src = Image { rect, ch: 4, data: px.iter().flatten().copied().collect() };
    let ctx = Ctx { bounds: rect, mode: ColorMode::Rgb, alpha: true };
    let out = remap(&src, rect, &ctx, Edge::Transparent, |x, y| {
        let i = (y as usize).min(h - 1) * w + (x as usize).min(w - 1);
        let d = (maps.height[i] - centre) * reach;
        (x, y + d)
    });
    for (p, q) in px.iter_mut().zip(out.as_chunks::<4>().0) {
        *p = *q;
    }
}

/// Blends the straight RGBA layer `px` into the surface measured in `maps` (same size), in place.
/// `linear` as for [`analyse`]. The layer's opacity is warped with its colour; nothing is drawn
/// where it was transparent. Returns whether the layer has anything to blend: a fully
/// transparent layer, or one of another size, is left unchanged.
pub fn blend(px: &mut [[f32; 4]], maps: &SurfaceMaps, settings: Settings, linear: bool) -> bool {
    let n = maps.w * maps.h;
    if n == 0 || px.len() != n {
        return false;
    }
    let Some(centre) = quantile_under(&maps.height, px, 0.5) else { return false };
    let clamp = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
    let (warp_amount, shading, texture) = (clamp(settings.warp), clamp(settings.shading), clamp(settings.texture));
    if warp_amount > 0.0 {
        warp(px, maps, warp_amount, centre);
    }
    if let Some(tuck) = &maps.tuck {
        for (p, t) in px.iter_mut().zip(tuck) {
            p[3] *= t;
        }
    }
    // Full light is the brightest cloth around the layer, so a layer in shadow takes the shadow.
    // The sheen is measured from the typical light under the layer, so only real highlights add it.
    let lit = quantile(&mut maps.shading.clone(), FULL_LIGHT);
    if lit <= 1e-6 {
        return true;
    }
    let typical = quantile_under(&maps.shading, px, 0.5).unwrap_or(lit).max(1e-6);
    let ink = 1.0 - shading * (1.0 - INK);
    let decode = decoder(linear);
    let encode = |v: f32| if linear { v.max(0.0) } else { linear_to_srgb(v.clamp(0.0, 1.0)) };
    for (i, p) in px.iter_mut().enumerate() {
        if p[3] <= 0.0 {
            continue;
        }
        let light = (maps.shading[i] / lit).clamp(0.0, MAX_LIGHT);
        let light = if light < 1.0 { 1.0 - SHADOW * (1.0 - light) } else { light };
        let gain = ink * (1.0 + shading * (light - 1.0)) * maps.detail[i].clamp(DETAIL_RANGE.0, DETAIL_RANGE.1).powf(texture);
        let sheen = SHEEN * shading * typical * (maps.shading[i] / typical - 1.0).clamp(0.0, MAX_LIGHT);
        for v in &mut p[..3] {
            *v = encode(decode(*v) * gain + sheen);
        }
    }
    true
}

#[cfg(test)]
#[path = "surface_blend_tests.rs"]
mod tests;
