//! Mist in the air of the scene, lit by the lamps: brighter towards a lamp, and dark behind what
//! stands in its light, which is what makes the beams.
//!
//! The air is cut into cells, a few pixels wide and deeper the farther they are from the lamp. Each
//! holds the light its mist sends to the camera, so a pixel sees the sum of the cells in front of its
//! surface, and the mist ends at the outlines of things.

use photocraft_geom::Rect;

use super::glow::add_light;
use super::{FAR, FOCAL, Lamp, Scene, brightness, dot, sub};
use crate::matting::box_mean;
use crate::photo_util::{bilinear, par_map, par_rows};

/// How wide a cell is, in pixels of the scene, and how many there are from the camera to the farthest surface.
const CELL: usize = 4;
const DEEP: usize = 28;
/// Where the mist starts, and how finely it is cut around the lamp, in scene units.
const START: f32 = 0.3;
const FINE: f32 = 0.2;
/// Steps along the ray from a cell to the lamp, and the order the 3 × 3 neighbouring cells take them in:
/// a blur that wide takes out the grain of so few.
const STEPS: usize = 24;
const ORDER: [f32; 9] = [0.0, 5.0, 2.0, 7.0, 3.0, 8.0, 4.0, 1.0, 6.0];
/// How bright mist at its thickest is, in linear light, and how far a lamp's light carries in it.
const LEVEL: f32 = 0.09;
const REACH: f32 = 1.5;
/// How close to a lamp the mist stops getting brighter, in scene units.
const NEAR: f32 = 0.07;
/// How much of the light mist sends on towards where it was going, 0 for the same in every direction.
const FORWARD: f32 = 0.55;
/// How much thicker and thinner the mist is from place to place, and the size of its two kinds of
/// wisps, in scene units.
const UNEVEN: f32 = 0.55;
const WISPS: [(f32, f32); 2] = [(0.22, 0.65), (0.08, 0.35)];

/// The mist some lamps light, as light added to a photo's pixels.
#[derive(Clone, Debug)]
pub struct Mist {
    w: usize,
    h: usize,
    lamps: Vec<Beams>,
}

/// The mist one lamp lights.
#[derive(Clone, Debug)]
struct Beams {
    color: [f32; 3],
    /// For each pixel of the scene, `slope` and `base` of the light `slope × brightness + base`.
    fit: Vec<[f32; 2]>,
}

/// How the distance from the camera is cut: finely around the lamp's.
struct Cuts {
    lamp: f32,
    first: f32,
    last: f32,
}

impl Cuts {
    fn around(lamp: f32) -> Cuts {
        let turn = |z: f32| ((z - lamp) / FINE).atan();
        Cuts { lamp, first: turn(START), last: turn(FAR) }
    }

    /// The distance `cut` cells away from the camera, and back.
    fn distance(&self, cut: f32) -> f32 {
        self.lamp + FINE * (self.first + (self.last - self.first) * cut / DEEP as f32).tan()
    }

    fn cut(&self, z: f32) -> f32 {
        ((((z - self.lamp) / FINE).atan() - self.first) / (self.last - self.first) * DEEP as f32).clamp(0.0, DEEP as f32)
    }
}

/// A fixed number between -1 and 1 for each point of a grid.
fn grain(x: i32, y: i32, z: i32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    n = (n ^ (n >> 15)).wrapping_mul(0x2c1b_3c6d);
    n = (n ^ (n >> 12)).wrapping_mul(0x297a_2d39);
    (n ^ (n >> 15)) as f32 / u32::MAX as f32 * 2.0 - 1.0
}

/// [`grain`] smoothly in between the points of its grid.
fn smooth_grain(at: [f32; 3]) -> f32 {
    let low = at.map(f32::floor);
    let [x, y, z] = low.map(|v| v as i32);
    let part: [f32; 3] = std::array::from_fn(|c| {
        let t = at[c] - low[c];
        t * t * (3.0 - 2.0 * t)
    });
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let along = |y: i32, z: i32| mix(grain(x, y, z), grain(x.wrapping_add(1), y, z), part[0]);
    let across = |z: i32| mix(along(y, z), along(y.wrapping_add(1), z), part[1]);
    mix(across(z), across(z.wrapping_add(1)), part[2])
}

/// How thick the mist is at `at`, 1 on average.
fn thickness(at: [f32; 3]) -> f32 {
    let wisps: f32 = WISPS.iter().map(|(size, part)| part * smooth_grain(at.map(|c| c / size))).sum();
    1.0 + UNEVEN * 1.6 * wisps.clamp(-0.6, 0.6)
}

impl Scene {
    /// How mist lit by `lamps` looks in the photo. `amount` is how thick it is, 0 for none to 1.
    #[must_use]
    pub fn mist(&self, lamps: &[Lamp], amount: f32) -> Mist {
        let lamps = lamps.iter().filter(|l| amount * l.power > 0.0 && l.x.is_finite() && l.y.is_finite());
        Mist { w: self.w, h: self.h, lamps: lamps.map(|l| self.beams(l, amount * l.power)).collect() }
    }

    fn beams(&self, lamp: &Lamp, power: f32) -> Beams {
        let at = self.stand(lamp);
        let cuts = Cuts::around(at[2]);
        let (w, h) = (self.w.div_ceil(CELL), self.h.div_ceil(CELL));
        let mut cells = vec![0.0f32; w * h * DEEP];
        par_rows(&mut cells, w, DEEP, |y, row| {
            for (x, ray) in row.as_chunks_mut::<DEEP>().0.iter_mut().enumerate() {
                self.light_ray(at, &cuts, (x, y), ray);
            }
        });
        // The light in front of each cut.
        let planes = par_map(DEEP, |k| box_mean(&cells.iter().skip(k).step_by(DEEP).copied().collect::<Vec<_>>(), w, h, 1));
        let mut sums = vec![0.0f32; w * h * (DEEP + 1)];
        par_rows(&mut sums, w, DEEP + 1, |y, row| {
            for (x, sum) in row.as_chunks_mut::<{ DEEP + 1 }>().0.iter_mut().enumerate() {
                for k in 0..DEEP {
                    sum[k + 1] = sum[k] + planes[k][y * w + x];
                }
            }
        });
        let mut air = vec![0.0f32; self.w * self.h];
        par_rows(&mut air, self.w, 1, |y, row| {
            for (x, v) in row.iter_mut().enumerate() {
                let cut = cuts.cut(self.place[y * self.w + x][2]);
                let k = (cut as usize).min(DEEP - 1);
                let at = |k: usize| bilinear(&sums, w, h, DEEP + 1, k, (x as f32 + 0.5) / CELL as f32 - 0.5, (y as f32 + 0.5) / CELL as f32 - 0.5);
                let (front, back) = (at(k), at(k + 1));
                *v = power * LEVEL * (front + (back - front) * (cut - k as f32));
            }
        });
        let [slope, base] = self.fit(&air);
        Beams { color: lamp.color, fit: slope.into_iter().zip(base).map(|(s, b)| [s, b]).collect() }
    }

    /// The light that the mist in each cell behind the pixels at `cell` sends to the camera, from a lamp at `at`.
    fn light_ray(&self, at: [f32; 3], cuts: &Cuts, cell: (usize, usize), ray: &mut [f32]) {
        let focal = FOCAL * self.w.max(self.h) as f32;
        let middle = |cell: usize, size: usize| ((cell * CELL) as f32 + CELL as f32 / 2.0 - size as f32 / 2.0) / focal;
        let toward = [middle(cell.0, self.w), middle(cell.1, self.h), 1.0];
        // How long a step of 1 away from the camera is, where the ray passes the lamp, and how close.
        let long = dot(toward, toward).sqrt();
        let beside = dot(at, toward) / (long * long);
        let miss = sub(at, toward.map(|c| c * beside));
        let close = (dot(miss, miss) + NEAR * NEAR).sqrt();
        let order = (ORDER[cell.1 % 3 * 3 + cell.0 % 3] + 0.5) / 9.0;
        let steps: [f32; STEPS] = std::array::from_fn(|k| ((k as f32 + order) / STEPS as f32).powf(1.3));
        // Light weakens with the square of the distance to the lamp, added up exactly along the ray.
        let turn = |z: f32| (long * (z - beside) / close).atan();
        for (k, v) in ray.iter_mut().enumerate() {
            let light = (turn(cuts.distance(k as f32 + 1.0)) - turn(cuts.distance(k as f32))) / close;
            let p = toward.map(|c| c * cuts.distance(k as f32 + (order + 0.618 * k as f32).fract()));
            let to = sub(at, p);
            let far = dot(to, to).sqrt();
            if self.blocked(at, p, to, &steps) {
                continue;
            }
            let on = dot(to, toward) / (far * long + 1e-6);
            let forward = (1.0 - FORWARD * FORWARD) / (1.0 + FORWARD * FORWARD - 2.0 * FORWARD * on).powf(1.5);
            *v = light * (0.5 + 0.5 * forward) * (-far / REACH).exp() * thickness(p);
        }
    }
}

impl Mist {
    /// Adds the mist to the straight RGBA pixels `lit`, which cover `area` of a photo of `photo`
    /// pixels (width, height), sRGB-encoded unless `linear`. `was` is the same part of the photo
    /// before it was lit: the mist ends along its edges. Alpha stays as it is.
    pub fn apply(&self, lit: &mut [[f32; 4]], was: &[[f32; 4]], area: Rect, photo: (u32, u32), linear: bool) {
        if !self.lamps.is_empty() {
            add_light(lit, was, area, photo, linear, |at, _, surface| self.light_at(at, surface));
        }
    }

    /// The light the mist adds at (`u`, `v`), fractions of the photo's size, where its colour is `surface`.
    fn light_at(&self, [u, v]: [f32; 2], surface: [f32; 3]) -> [f32; 3] {
        let (x, y) = (u * self.w as f32 - 0.5, v * self.h as f32 - 0.5);
        let bright = brightness(surface);
        let mut sum = [0.0; 3];
        for lamp in &self.lamps {
            let fit = |c: usize| bilinear(lamp.fit.as_flattened(), self.w, self.h, 2, c, x, y);
            let light = (fit(0) * bright + fit(1)).max(0.0);
            for (sum, color) in sum.iter_mut().zip(lamp.color) {
                *sum += light * color;
            }
        }
        sum
    }
}

#[cfg(test)]
#[path = "mist_tests.rs"]
mod tests;
