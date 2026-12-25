//! Small bright reflections of the old lamps, for [`super::Relit`]: where the photo has them and what
//! it would show without them.
//!
//! The light of a relit picture can't take them away: a reflection is as fine as the photo's own
//! detail, so it is multiplied and stays. A model that was asked to leave them out draws the surface
//! under them, though. A spot counts only where the photo has something small and bright and that
//! picture has nothing like it; there, and nowhere else, the model's surface is used.

use super::{FLOOR, LOOKS_FLOOR, to_linear};
use crate::matting::gaussian_blur;
use crate::other::running_extreme;
use crate::photo_util::linear_to_srgb;
use crate::remove::dilate;

/// The widest reflection looked for, in pixels each way: anything wider is shine, not a dot.
const WIDEST: usize = 13;
/// How much brighter than its surroundings, in stops of e, a dot is in the photo and not in the
/// picture, and how much of that is left at its foot.
const STANDS_OUT: f32 = 0.2;
const FOOT: f32 = 0.1;
/// How far apart, in pixels, the lined-up pictures may still show one thing.
const SLACK: usize = 2;
/// How bright the darkest colour of a dot is, and of the pixels that belong to it at once: the
/// reflection of a lamp is nearly white.
const PEAK: f32 = 0.69;
const BRIGHT: f32 = 0.5;
/// How far, in pixels, a dot's foot reaches.
const REACH: usize = 4;
/// How widely, in pixels, the light around a dot is averaged.
const AROUND: f32 = 9.0;

/// The dots of a photo: a pixel each, `w` × `h`.
#[derive(Clone, Debug)]
pub(super) struct Dots {
    /// How much of the pixel is reflection, 0 to 1.
    pub(super) share: Vec<f32>,
    /// What the photo would show without it, in linear light under its old lamps.
    pub(super) under: Vec<[f32; 3]>,
}

/// The largest (or smallest) of `v` within `r` pixels each way.
fn extreme(v: &[f32], (w, h): (usize, usize), r: usize, max: bool) -> Vec<f32> {
    let k = 2 * r + 1;
    let (mut line, mut found) = (Vec::new(), Vec::new());
    let mut rows = Vec::with_capacity(w * h);
    for row in v.chunks_exact(w) {
        line.clear();
        line.extend((0..w + 2 * r).map(|x| row[x.saturating_sub(r).min(w - 1)]));
        running_extreme(&line, k, max, &mut found);
        rows.extend_from_slice(&found);
    }
    let mut out = vec![0.0f32; w * h];
    for x in 0..w {
        line.clear();
        line.extend((0..h + 2 * r).map(|y| rows[y.saturating_sub(r).min(h - 1) * w + x]));
        running_extreme(&line, k, max, &mut found);
        for (y, v) in found.iter().enumerate() {
            out[y * w + x] = *v;
        }
    }
    out
}

/// The darkest colour of `p`: high only for what is bright and white.
fn darkest(p: &[f32; 4]) -> f32 {
    let v = p[0].min(p[1]).min(p[2]);
    if v.is_finite() { v } else { 0.0 }
}

/// How far each pixel stands out, in stops of e, from a surface without anything small and bright.
fn small_and_bright(px: &[[f32; 4]], w: usize, h: usize) -> Vec<f32> {
    let level: Vec<f32> = px.iter().map(|p| (to_linear(darkest(p), false) + LOOKS_FLOOR).ln()).collect();
    let level = gaussian_blur(&level, w, h, 1.0);
    let surface = extreme(&extreme(&level, (w, h), WIDEST, false), (w, h), WIDEST, true);
    level.iter().zip(gaussian_blur(&surface, w, h, 1.0)).map(|(l, s)| l - s).collect()
}

/// Which pixels of `photo` are dots that `picture`, lined up with it, doesn't have.
fn find(photo: &[[f32; 4]], picture: &[[f32; 4]], w: usize, h: usize) -> Vec<bool> {
    let (was, now) = (small_and_bright(photo, w, h), small_and_bright(picture, w, h));
    let near = extreme(&now, (w, h), SLACK, true);
    let level: Vec<f32> = photo.iter().map(darkest).collect();
    let peak = extreme(&level, (w, h), 1, true);
    let sure: Vec<bool> = (0..w * h).map(|i| was[i] - near[i] > STANDS_OUT && peak[i] > PEAK && level[i] > BRIGHT).collect();
    let reach = dilate(w, h, &sure, REACH);
    let whole: Vec<bool> = (0..w * h).map(|i| sure[i] || (reach[i] && was[i] - now[i] > FOOT)).collect();
    dilate(w, h, &whole, 1)
}

impl Dots {
    /// The dots of `photo` that `picture` was drawn without. Both are `w` × `h`, lined up and
    /// sRGB-encoded.
    pub(super) fn missing_from(picture: &[[f32; 4]], photo: &[[f32; 4]], w: usize, h: usize) -> Dots {
        let dots = find(photo, picture, w, h);
        let is = |on: bool| dots.iter().map(|d| if *d == on { 1.0 } else { 0.0 }).collect::<Vec<f32>>();
        let (dot, clear) = (is(true), is(false));
        let inside = extreme(&dot, (w, h), 1, false);
        let share = gaussian_blur(&dot, w, h, 1.0).iter().zip(inside).map(|(s, i)| s.max(i)).collect();
        // The surface as the picture has it, less the change of light around the dot.
        let log = |px: &[[f32; 4]], c: usize| px.iter().map(|p| (to_linear(p[c], false) + FLOOR).ln()).collect::<Vec<f32>>();
        let weight = gaussian_blur(&clear, w, h, AROUND);
        let [r, g, b] = [0, 1, 2].map(|c| {
            let (was, now) = (log(photo, c), log(picture, c));
            let change = gaussian_blur(&(0..w * h).map(|i| (now[i] - was[i]) * clear[i]).collect::<Vec<_>>(), w, h, AROUND);
            (0..w * h).map(|i| ((now[i] - change[i] / weight[i].max(1e-4)).exp() - FLOOR).clamp(0.0, 1.0)).collect::<Vec<f32>>()
        });
        Dots { share, under: (0..w * h).map(|i| [r[i], g[i], b[i]]).collect() }
    }

    /// `photo` without its dots.
    pub(super) fn removed(&self, photo: &[[f32; 4]]) -> Vec<[f32; 4]> {
        let without = |p: &[f32; 4], share: f32, under: &[f32; 3]| {
            let mut out = *p;
            for (o, u) in out.iter_mut().zip(under) {
                *o = linear_to_srgb(blend(to_linear(*o, false), *u, share));
            }
            out
        };
        let dots = self.share.iter().zip(&self.under);
        photo.iter().zip(dots).map(|(p, (share, under))| if *share > 0.0 { without(p, *share, under) } else { *p }).collect()
    }
}

/// `share` of `b` over `a`.
pub(super) fn blend(a: f32, b: f32, share: f32) -> f32 {
    a + (b - a) * share
}
