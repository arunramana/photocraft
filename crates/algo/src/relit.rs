//! Takes the light, and only the light, from a picture-editing model's relit version of a photo.
//!
//! Such models light a scene convincingly, but they redraw it: things move by a few pixels and fine
//! detail (skin, lettering, gravel) is made up. So nothing of the model's picture is shown.
//! [`Relit::from_picture`] lines it up with the photo and works out how much brighter or darker, and
//! of which colour, the model made each place; [`Relit::apply`] multiplies the photo's own pixels by
//! that.
//!
//! Lining up is the whole-picture fit Auto-Align uses ([`crate::direct`]) and then a small local
//! shift. An edge of new light looks like a thing that moved, so a local shift counts only where
//! matching there and back agrees and it makes the outlines match better, and the shifts that
//! count are spread widely.
//!
//! The change of light is averaged over nearby pixels that look alike in both pictures (a joint
//! bilateral filter), so it is free of the model's texture yet stops at the edges of things, of
//! shadows that are gone and of shadows that are new.
//!
//! [`Relit::without_dots`] also takes away small bright reflections of the old lamps that the model
//! left out ([`dots`]). Only there does a little of the model's picture show.
//!
//! [`Relit::keeping`] adds some of the photo's own light, as light adds up in a room, so lamps that were
//! lit in the photo stay lit when the model switched them off.

mod dots;

use photocraft_geom::Rect;

use self::dots::{Dots, blend};
use crate::direct::{Plane, Pose, register};
use crate::lamps::roll_off;
use crate::matting::{box_mean, gaussian_blur};
use crate::panorama::Motion;
use crate::photo_util::{bilinear, linear_to_srgb, par_map, par_rows, srgb_to_linear};

/// Added to linear light before its logarithm, so the change in deep shadow stays finite.
const FLOOR: f32 = 0.004;
/// The same where pixels are compared: noise in the dark isn't a difference.
const LOOKS_FLOOR: f32 = 0.015;
/// The size, in pixels, of the detail outlines are found in ([`outlines`]) and compared over.
const DETAIL: f32 = 8.0;
/// The farthest a local shift reaches, in pixels, and how far apart there and back may end.
const REACH: f32 = 20.0;
const AGREE: f32 = 1.5;
/// How widely, in pixels, the local shifts that count are spread.
const SPREAD: f32 = 24.0;
/// The window local shifts are matched over, in pixels each way, the pyramid's levels and the steps
/// at each. Few steps over a wide window: more of them chase the edges of new light.
const WINDOW: usize = 8;
const LEVELS: usize = 4;
const STEPS: usize = 3;
/// How often the local shifts are looked for: once more after the picture has moved finds the rest.
const ROUNDS: usize = 2;
/// The neighbourhood the light is averaged over: how far it goes, every how many pixels it is read
/// and how fast near pixels outweigh far ones.
const NEAR: i32 = 20;
const EVERY: usize = 2;
const NEAR_SIGMA: f32 = 9.0;
/// How different, in stops of e, two pixels may look and still be averaged.
const ALIKE: f32 = 0.35;
/// How well the outlines of the two pictures must correlate for one to be the other relit.
const SAME: f64 = 0.3;

/// The change of light between a photo and its relit version.
#[derive(Clone, Debug)]
pub struct Relit {
    w: usize,
    h: usize,
    /// The logarithm of the gain of each colour, in a row for each pixel.
    gain: Vec<f32>,
    /// What each pixel of the photo looks like, which the gain is lined up with on a larger one.
    looks: Vec<[f32; 3]>,
    /// The old lamps' reflections to take away.
    dots: Option<Dots>,
    /// How much of the photo's own light is added, 0 to 1.
    keep: f32,
}

/// `v` as linear light, 0 where it isn't a number.
fn to_linear(v: f32, linear: bool) -> f32 {
    match v {
        v if !v.is_finite() => 0.0,
        v if linear => v.max(0.0),
        v => srgb_to_linear(v.max(0.0)),
    }
}

/// The three colours of `px` as logarithms of linear light raised by `floor`.
fn logs(px: &[[f32; 4]], floor: f32) -> Vec<[f32; 3]> {
    par_map(px.len(), |i| [0, 1, 2].map(|c| (to_linear(px[i][c], false) + floor).ln()))
}

/// [`logs`] with single-pixel noise smoothed away: what pixels are compared by.
fn looks(px: &[[f32; 4]], w: usize, h: usize) -> Vec<[f32; 3]> {
    let log = logs(px, LOOKS_FLOOR);
    let soft: [Vec<f32>; 3] = [0, 1, 2].map(|c| gaussian_blur(&log.iter().map(|p| p[c]).collect::<Vec<_>>(), w, h, 1.0));
    (0..w * h).map(|i| [soft[0][i], soft[1][i], soft[2][i]]).collect()
}

/// The outlines in `px`, whatever the light: brightness less its surroundings', over how much it
/// varies there. Around 0, and mostly within ±1.
fn outlines(px: &[[f32; 4]], w: usize, h: usize) -> Vec<f32> {
    let grey: Vec<f32> = px.iter().map(|p| [0.299, 0.587, 0.114].iter().zip(p).map(|(k, v)| if v.is_finite() { k * v } else { 0.0 }).sum()).collect();
    let mean = gaussian_blur(&grey, w, h, DETAIL);
    let off: Vec<f32> = grey.iter().zip(&mean).map(|(g, m)| g - m).collect();
    let spread = gaussian_blur(&off.iter().map(|d| d * d).collect::<Vec<_>>(), w, h, DETAIL);
    off.iter().zip(&spread).map(|(d, s)| (d / (s.max(0.0).sqrt() + 0.015) / 3.0).clamp(-1.0, 1.0)).collect()
}

/// `src` read at each pixel moved by `shift`.
fn moved(src: &[f32], shift: &[[f32; 2]], w: usize, h: usize) -> Vec<f32> {
    par_map(w * h, |i| bilinear(src, w, h, 1, 0, (i % w) as f32 + shift[i][0], (i / w) as f32 + shift[i][1]))
}

/// `src` (`w` × `h`) at half the size.
fn halved(src: &[f32], w: usize, h: usize) -> Vec<f32> {
    let (hw, hh) = (w.div_ceil(2), h.div_ceil(2));
    let soft = gaussian_blur(src, w, h, 1.0);
    (0..hw * hh).map(|i| soft[(i / hw * 2) * w + i % hw * 2]).collect()
}

/// How far each pixel of `from` must move to land on its like in `to`: B. Lucas and T. Kanade, *An
/// Iterative Image Registration Technique*, IJCAI 1981, around every pixel, coarse to fine.
fn shifts(from: &[f32], to: &[f32], w: usize, h: usize) -> Vec<[f32; 2]> {
    let mut levels = vec![(from.to_vec(), to.to_vec(), w, h)];
    while let Some((a, b, w, h)) = levels.last().filter(|(_, _, w, h)| levels.len() < LEVELS && *w.min(h) >= 32) {
        levels.push((halved(a, *w, *h), halved(b, *w, *h), w.div_ceil(2), h.div_ceil(2)));
    }
    let mut shift: Vec<[f32; 2]> = Vec::new();
    let mut coarse = (0, 0);
    for (a, b, w, h) in levels.iter().rev() {
        let (w, h) = (*w, *h);
        shift = if shift.is_empty() {
            vec![[0.0; 2]; w * h]
        } else {
            let (flat, (cw, ch)) = (shift.as_flattened(), coarse);
            par_map(w * h, |i| [0, 1].map(|c| 2.0 * bilinear(flat, cw, ch, 2, c, (i % w) as f32 / 2.0, (i / w) as f32 / 2.0)))
        };
        coarse = (w, h);
        let slope: Vec<[f32; 2]> = par_map(w * h, |i| {
            let (x, y) = (i % w, i / w);
            let across = a[y * w + (x + 1).min(w - 1)] - a[y * w + x.saturating_sub(1)];
            let down = a[(y + 1).min(h - 1) * w + x] - a[y.saturating_sub(1) * w + x];
            [across / 2.0, down / 2.0]
        });
        let sum = |v: Vec<f32>| box_mean(&v, w, h, WINDOW);
        let xx = sum(slope.iter().map(|g| g[0] * g[0] + 1e-4).collect());
        let yy = sum(slope.iter().map(|g| g[1] * g[1] + 1e-4).collect());
        let xy = sum(slope.iter().map(|g| g[0] * g[1]).collect());
        for _ in 0..STEPS {
            let off: Vec<f32> = a.iter().zip(moved(b, &shift, w, h)).map(|(a, b)| a - b).collect();
            let bx = sum(slope.iter().zip(&off).map(|(g, d)| g[0] * d).collect());
            let by = sum(slope.iter().zip(&off).map(|(g, d)| g[1] * d).collect());
            for (i, s) in shift.iter_mut().enumerate() {
                let det = (xx[i] * yy[i] - xy[i] * xy[i]).max(1e-9);
                // At most a pixel at a time: a longer step is a guess past what the slope can tell.
                s[0] += ((yy[i] * bx[i] - xy[i] * by[i]) / det).clamp(-1.0, 1.0);
                s[1] += ((xx[i] * by[i] - xy[i] * bx[i]) / det).clamp(-1.0, 1.0);
            }
        }
    }
    shift
}

/// How alike the outlines `a` and `b` are around each pixel: 1 the same, 0 unrelated.
fn likeness(a: &[f32], b: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mean = |f: &dyn Fn(usize) -> f32| gaussian_blur(&(0..w * h).map(f).collect::<Vec<_>>(), w, h, DETAIL);
    let (ma, mb) = (mean(&|i| a[i]), mean(&|i| b[i]));
    let (aa, bb, ab) = (mean(&|i| a[i] * a[i]), mean(&|i| b[i] * b[i]), mean(&|i| a[i] * b[i]));
    // Noise in a flat place shouldn't pass for a likeness.
    let spread = |m: f32, sq: f32| (sq - m * m).max(0.0) + 3e-4;
    (0..w * h).map(|i| (ab[i] - ma[i] * mb[i]) / (spread(ma[i], aa[i]) * spread(mb[i], bb[i])).sqrt()).collect()
}

/// The local shifts from `photo` to `near`, both outlines, that can be trusted, spread smoothly over
/// the picture and fading to none away from them.
fn sure_shifts(photo: &[f32], near: &[f32], w: usize, h: usize) -> Vec<[f32; 2]> {
    let (there, back) = (shifts(photo, near, w, h), shifts(near, photo, w, h));
    let back: Vec<[f32; 2]> = {
        let flat = back.as_flattened();
        par_map(w * h, |i| [0, 1].map(|c| bilinear(flat, w, h, 2, c, (i % w) as f32 + there[i][0], (i / w) as f32 + there[i][1])))
    };
    let (before, after) = (likeness(photo, near, w, h), likeness(photo, &moved(near, &there, w, h), w, h));
    let mean = gaussian_blur(photo, w, h, DETAIL);
    let square = gaussian_blur(&photo.iter().map(|v| v * v).collect::<Vec<_>>(), w, h, DETAIL);
    let trust: Vec<f32> = (0..w * h)
        .map(|i| {
            let (a, b) = (there[i], back[i]);
            if (a[0] + b[0]).hypot(a[1] + b[1]) >= AGREE || a[0].hypot(a[1]) >= REACH {
                return 0.0;
            }
            let detail = ((square[i] - mean[i] * mean[i]) / 0.004).clamp(0.0, 1.0);
            detail * ((after[i] - 0.5) / 0.3).clamp(0.0, 1.0) * ((after[i] - before[i] + 0.02) / 0.05).clamp(0.0, 1.0)
        })
        .collect();
    let weight = gaussian_blur(&trust, w, h, SPREAD);
    let [x, y] = [0, 1].map(|c| gaussian_blur(&there.iter().zip(&trust).map(|(s, t)| s[c] * t).collect::<Vec<_>>(), w, h, SPREAD));
    (0..w * h).map(|i| [x[i] / (weight[i] + 0.03), y[i] / (weight[i] + 0.03)]).collect()
}

/// `picture` moved onto `photo`, both `w` × `h`. `None` when it doesn't show the same thing.
fn line_up(photo: &[[f32; 4]], picture: &[[f32; 4]], w: usize, h: usize) -> Option<Vec<[f32; 4]>> {
    let (a, b) = (outlines(photo, w, h), outlines(picture, w, h));
    let plane = |luma| Plane { w, h, luma, valid: None };
    let fit = register(&plane(&a), &plane(&b), Motion::Homography, Pose::IDENTITY, 0);
    if fit.correlation.is_nan() || fit.correlation < SAME {
        return None;
    }
    let to = fit.h.inverse()?;
    let mut shift: Vec<[f32; 2]> = par_map(w * h, |i| {
        let (x, y) = ((i % w) as f64, (i / w) as f64);
        let (tx, ty) = to.apply(x, y);
        [(tx - x) as f32, (ty - y) as f32]
    });
    for _ in 0..ROUNDS {
        let rest = sure_shifts(&a, &moved(&b, &shift, w, h), w, h);
        for (s, more) in shift.iter_mut().zip(rest) {
            *s = [s[0] + more[0], s[1] + more[1]];
        }
    }
    let flat = picture.as_flattened();
    Some(par_map(w * h, |i| {
        let (x, y) = ((i % w) as f32 + shift[i][0], (i / w) as f32 + shift[i][1]);
        [0, 1, 2, 3].map(|c| bilinear(flat, w, h, 4, c, x, y))
    }))
}

/// How different `a` and `b` look, squared, over what still counts as alike.
fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d: f32 = a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum();
    d / (6.0 * ALIKE * ALIKE)
}

impl Relit {
    /// The change of light from `photo` to `picture`, a model's relit version of it scaled to the
    /// same size. Both are straight RGBA, `w` × `h` and sRGB-encoded. `None` when the sizes don't
    /// fit or `picture` shows something else.
    #[must_use]
    pub fn from_picture(photo: &[[f32; 4]], picture: &[[f32; 4]], w: usize, h: usize) -> Option<Relit> {
        Relit::measure(photo, picture, w, h, false)
    }

    /// [`Relit::from_picture`] that also takes away the small bright reflections of the old lamps
    /// which `picture` doesn't have, so ask the model to leave them out. Fine bright patterns the
    /// model redrew can pass for them.
    #[must_use]
    pub fn without_dots(photo: &[[f32; 4]], picture: &[[f32; 4]], w: usize, h: usize) -> Option<Relit> {
        Relit::measure(photo, picture, w, h, true)
    }

    fn measure(photo: &[[f32; 4]], picture: &[[f32; 4]], w: usize, h: usize, drop_dots: bool) -> Option<Relit> {
        if w < 16 || h < 16 || w.checked_mul(h) != Some(photo.len()) || photo.len() != picture.len() {
            return None;
        }
        let picture = line_up(photo, picture, w, h)?;
        let dots = drop_dots.then(|| Dots::missing_from(&picture, photo, w, h));
        let clean = dots.as_ref().map(|dots| dots.removed(photo));
        let photo = clean.as_deref().unwrap_or(photo);
        let (was, now) = (logs(photo, FLOOR), logs(&picture, FLOOR));
        let change: Vec<[f32; 3]> = was.iter().zip(&now).map(|(a, b)| [b[0] - a[0], b[1] - a[1], b[2] - a[2]]).collect();
        let (looks, lit) = (looks(photo, w, h), looks(&picture, w, h));
        let spots: Vec<(i32, i32, f32)> = (-NEAR..=NEAR)
            .step_by(EVERY)
            .flat_map(|dy| (-NEAR..=NEAR).step_by(EVERY).map(move |dx| (dx, dy, (dx * dx + dy * dy) as f32 / (2.0 * NEAR_SIGMA * NEAR_SIGMA))))
            .collect();
        let mut gain = vec![0.0f32; w * h * 3];
        par_rows(&mut gain, w, 3, |y, row| {
            for (x, out) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let i = y * w + x;
                let (mut total, mut sum) = (0.0f32, [0.0f32; 3]);
                for &(dx, dy, far) in &spots {
                    let (u, v) = (x as i32 + dx, y as i32 + dy);
                    if u < 0 || v < 0 || u >= w as i32 || v >= h as i32 {
                        continue;
                    }
                    let j = v as usize * w + u as usize;
                    let weight = (-far - apart(looks[i], looks[j]) - apart(lit[i], lit[j])).exp();
                    total += weight;
                    for (s, l) in sum.iter_mut().zip(change[j]) {
                        *s += weight * l;
                    }
                }
                // The pixel itself is always among them, with weight 1.
                for (o, s) in out.iter_mut().zip(sum) {
                    *o = s / total;
                }
            }
        });
        Some(Relit { w, h, gain, looks, dots, keep: 0.0 })
    }

    /// The same light over `keep` (0 to 1) of the photo's own light.
    #[must_use]
    pub fn keeping(self, keep: f32) -> Relit {
        Relit { keep, ..self }
    }

    /// Relights the straight RGBA pixels `px`, which cover `area` of the photo of `photo` pixels
    /// (width, height), sRGB-encoded unless `linear`. Alpha stays as it is.
    ///
    /// On a photo larger than the one measured, each pixel takes the gain of those around it that
    /// it looks like, so the light still ends at the edges of things (J. Kopf et al., *Joint
    /// Bilateral Upsampling*, SIGGRAPH 2007).
    pub fn apply(&self, px: &mut [[f32; 4]], area: Rect, photo: (u32, u32), linear: bool) {
        let (w, h) = (self.w, self.h);
        let scale = (w as f32 / photo.0.max(1) as f32, h as f32 / photo.1.max(1) as f32);
        par_rows(px, area.width() as usize, 1, |row, line| {
            let y = (((area.y0 + row as i32) as f32 + 0.5) * scale.1 - 0.5).clamp(0.0, (h - 1) as f32);
            for (col, p) in line.iter_mut().enumerate() {
                if !p.iter().all(|v| v.is_finite()) {
                    continue;
                }
                let x = (((area.x0 + col as i32) as f32 + 0.5) * scale.0 - 0.5).clamp(0.0, (w - 1) as f32);
                let mut was = [p[0], p[1], p[2]].map(|v| to_linear(v, linear));
                if let Some(dots) = &self.dots {
                    let share = bilinear(&dots.share, w, h, 1, 0, x, y);
                    if share > 0.0 {
                        let under = dots.under.as_flattened();
                        for (c, v) in was.iter_mut().enumerate() {
                            *v = blend(*v, bilinear(under, w, h, 3, c, x, y), share);
                        }
                    }
                }
                let look = was.map(|v| (v + LOOKS_FLOOR).ln());
                let (x0, y0) = (x as usize, y as usize);
                let (mut total, mut gain) = (0.0f32, [0.0f32; 3]);
                for (u, v) in [(x0, y0), (x0 + 1, y0), (x0, y0 + 1), (x0 + 1, y0 + 1)] {
                    let near = (1.0 - (x - u as f32).abs()) * (1.0 - (y - v as f32).abs());
                    if near <= 0.0 {
                        continue;
                    }
                    let j = v.min(h - 1) * w + u.min(w - 1);
                    let weight = near * ((-apart(look, self.looks[j])).exp() + 1e-6);
                    total += weight;
                    for (g, l) in gain.iter_mut().zip(&self.gain[3 * j..]) {
                        *g += weight * l;
                    }
                }
                for (c, was) in was.into_iter().enumerate() {
                    let lit = ((was + FLOOR) * (gain[c] / total).exp() - FLOOR).clamp(0.0, was.max(1.0));
                    let lit = roll_off(lit + self.keep * was, lit);
                    p[c] = if linear { lit } else { linear_to_srgb(lit) };
                }
            }
        });
    }
}

#[cfg(test)]
#[path = "relit_tests.rs"]
mod tests;
