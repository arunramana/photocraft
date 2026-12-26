//! What a stroke needs besides its tip: the surface it is on where other things cover it, so that the
//! tip keeps its shape as it passes behind them, and the light that falls on that surface, so that the
//! photo's shadows fall on the paint too.

use super::{Drape, dot};
use crate::photo_util::par_rows;
use crate::surface_blend::quantile;

/// How close to the edge of a thing a depth map mixes the thing with what is behind it, as a fraction of
/// the longer side.
const BLURRED: f64 = 0.012;
/// Rounds of evening out a filled hole, at every scale but the finest.
const ROUNDS: usize = 12;
/// The nearness a surface keeps where it would run off past the horizon, as a share of the photo's middle one.
const HORIZON: f64 = 0.02;
/// A surface goes on while it stays this close to flat, as a share of its distance.
const FLAT: f64 = 0.06;
/// The brightness on a surface taken as fully lit, as a quantile, the darkest it may be, and how much
/// brighter than that a highlight may make the paint.
const FULLY_LIT: f32 = 0.8;
const DARKEST: f32 = 0.01;
const STRONGEST: f32 = 1.6;

impl Drape {
    /// The surface at (`x`, `y`) with nothing in front of it. `open` says for every pixel whether that
    /// surface is seen there; everywhere else it carries on from what is around. A flat surface carries on
    /// exactly, a rounded one nearly so. `None` when `open` is not one value per pixel.
    #[must_use]
    pub fn uncovered(&self, open: &[bool], x: f64, y: f64) -> Option<Drape> {
        let (w, h) = (self.w, self.h);
        if open.len() != w * h {
            return None;
        }
        let known = clear_of_edges(open, w, h, (BLURRED * w.max(h) as f64).round() as usize);
        if known.iter().all(|&k| k) || !known.iter().any(|&k| k) {
            return Some(self.clone());
        }
        let flat = self.flat_nearness(x, y);
        let off: Vec<f64> = self.distance.iter().zip(&flat).map(|(d, flat)| 1.0 / d - flat).collect();
        let filled = filled(&off, &known, w, h);
        let mut nearness: Vec<f32> = self.distance.iter().map(|d| (1.0 / d) as f32).collect();
        let least = HORIZON * f64::from(quantile(&mut nearness, 0.5));
        let distance = (0..w * h).map(|i| if known[i] { self.distance[i] } else { 1.0 / (flat[i] + filled[i]).max(least) }).collect();
        Some(Drape::measured(distance, w, h, self.focal, self.folds))
    }

    /// Which pixels are on the flat piece of surface at (`x`, `y`): where to look for how lit it is.
    #[must_use]
    pub fn flat_piece(&self, x: f64, y: f64) -> Vec<bool> {
        let away = self.away(x, y, self.facing(x, y));
        // A pixel is |away · (flat - 1 / distance)| off the piece, over its own distance.
        self.flat_nearness(x, y).iter().zip(&self.distance).map(|(flat, d)| (away * (flat - 1.0 / d)).abs() < FLAT).collect()
    }

    /// 1 / distance of the flat surface through (`x`, `y`) at every pixel. It changes evenly across a photo.
    fn flat_nearness(&self, x: f64, y: f64) -> Vec<f64> {
        let facing = self.facing(x, y);
        let away = self.away(x, y, facing);
        let mut flat = vec![0.0; self.w * self.h];
        par_rows(&mut flat, self.w, 1, |y, row| {
            for (x, flat) in row.iter_mut().enumerate() {
                *flat = dot(self.sight(x as f64 + 0.5, y as f64 + 0.5), facing) / away;
            }
        });
        flat
    }

    /// The line of sight through a pixel, one unit deep.
    fn sight(&self, x: f64, y: f64) -> [f64; 3] {
        [(x - self.w as f64 / 2.0) / self.focal, (y - self.h as f64 / 2.0) / self.focal, 1.0]
    }

    /// How far the camera is from the flat surface through (`x`, `y`) that faces `facing`: below 0, since it
    /// faces the camera, and never 0, for a surface seen exactly from its edge.
    fn away(&self, x: f64, y: f64, facing: [f64; 3]) -> f64 {
        let i = self.pixel(x, y);
        dot(self.sight((i % self.w) as f64 + 0.5, (i / self.w) as f64 + 0.5), facing).min(-1e-3) * self.distance[i]
    }
}

/// How lit every pixel is, compared with the well-lit part of the `surface` paint goes on: 1 there, less in
/// a shadow. Multiply the paint by it. `brightness` is the photo's, in linear light.
#[must_use]
pub fn light_on(brightness: &[f32], surface: &[bool]) -> Vec<f32> {
    let sane = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
    let mut on: Vec<f32> = brightness.iter().zip(surface).filter(|(_, on)| **on).map(|(&v, _)| sane(v)).collect();
    let lit = if on.is_empty() { 1.0 } else { quantile(&mut on, FULLY_LIT).max(DARKEST) };
    brightness.iter().map(|&v| (sane(v) / lit).min(STRONGEST)).collect()
}

/// Which pixels are open with everything around them, `reach` to each side.
fn clear_of_edges(open: &[bool], w: usize, h: usize, reach: usize) -> Vec<bool> {
    // How many covered pixels come before each place in a line; a stretch is clear when both its ends agree.
    let clear = |line: &mut dyn Iterator<Item = bool>, n: usize| -> Vec<bool> {
        let mut covered = vec![0usize];
        for open in line {
            covered.push(covered[covered.len() - 1] + usize::from(!open));
        }
        (0..n).map(|i| covered[i.saturating_sub(reach)] == covered[(i + reach + 1).min(n)]).collect()
    };
    let across: Vec<bool> = (0..h).flat_map(|y| clear(&mut open[y * w..(y + 1) * w].iter().copied(), w)).collect();
    let mut both = vec![false; w * h];
    for x in 0..w {
        for (y, v) in clear(&mut (0..h).map(|y| across[y * w + x]), h).into_iter().enumerate() {
            both[y * w + x] = v;
        }
    }
    both
}

/// One size of the photo: at each pixel the values known around it, added up, and how many they are.
struct Level {
    w: usize,
    h: usize,
    sums: Vec<[f64; 2]>,
}

/// `values` (`w` × `h`) with those that aren't `known` filled in smoothly from what is around them, from
/// coarse to fine.
fn filled(values: &[f64], known: &[bool], w: usize, h: usize) -> Vec<f64> {
    let sums = values.iter().zip(known).map(|(&v, &k)| if k { [v, 1.0] } else { [0.0; 2] }).collect();
    let mut levels = vec![Level { w, h, sums }];
    while let Some(last) = levels.last().filter(|l| l.w.min(l.h) > 4) {
        let next = halved(last);
        levels.push(next);
    }
    let total = levels[0].sums.iter().fold([0.0; 2], |a, b| [a[0] + b[0], a[1] + b[1]]);
    let mut smooth = Level { w: 1, h: 1, sums: vec![[total[0] / total[1].max(1.0), 0.0]] };
    for level in levels[1..].iter().rev() {
        // Where half a pixel or more is known, that is what it is.
        let certain = |i: usize| Some(level.sums[i]).filter(|s| s[1] >= 0.5).map(|s| s[0] / s[1]);
        smooth = resized(&smooth, level.w, level.h);
        for round in 0..=ROUNDS {
            let before = std::mem::take(&mut smooth.sums);
            smooth.sums = (0..before.len())
                .map(|i| [certain(i).unwrap_or_else(|| if round == 0 { before[i][0] } else { around(&before, level.w, level.h, i) }), 0.0])
                .collect();
        }
    }
    let smooth = resized(&smooth, w, h);
    (0..w * h).map(|i| if known[i] { values[i] } else { smooth.sums[i][0] }).collect()
}

/// The level at half the size, each pixel the mean of four.
fn halved(from: &Level) -> Level {
    let (w, h) = (from.w.div_ceil(2), from.h.div_ceil(2));
    let sums = (0..w * h).map(|i| {
        let (x, y) = (2 * (i % w), 2 * (i / w));
        let (x1, y1) = ((x + 1).min(from.w - 1), (y + 1).min(from.h - 1));
        let four = [y * from.w + x, y * from.w + x1, y1 * from.w + x, y1 * from.w + x1].map(|i| from.sums[i]);
        [0, 1].map(|k| four.iter().map(|s| s[k]).sum::<f64>() / 4.0)
    });
    Level { w, h, sums: sums.collect() }
}

/// The first of the level's values at another size.
fn resized(from: &Level, w: usize, h: usize) -> Level {
    let place = |i: usize, n: usize, from: usize| {
        let v = ((i as f64 + 0.5) * from as f64 / n as f64 - 0.5).clamp(0.0, (from - 1) as f64);
        (v as usize, (v as usize + 1).min(from - 1), v.fract())
    };
    let mut sums = vec![[0.0; 2]; w * h];
    par_rows(&mut sums, w, 1, |y, row| {
        let (y0, y1, t) = place(y, h, from.h);
        for (x, out) in row.iter_mut().enumerate() {
            let (x0, x1, s) = place(x, w, from.w);
            let along = |y: usize| from.sums[y * from.w + x0][0] * (1.0 - s) + from.sums[y * from.w + x1][0] * s;
            out[0] = along(y0) * (1.0 - t) + along(y1) * t;
        }
    });
    Level { w, h, sums }
}

/// The mean of the 3 × 3 values around pixel `i`.
fn around(values: &[[f64; 2]], w: usize, h: usize, i: usize) -> f64 {
    let near = |v: usize, n: usize| [v.saturating_sub(1), v, (v + 1).min(n - 1)];
    let rows = near(i / w, h);
    near(i % w, w).iter().flat_map(|x| rows.map(|y| values[y * w + x][0])).sum::<f64>() / 9.0
}
