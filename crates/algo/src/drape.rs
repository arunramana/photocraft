//! Lays a round brush tip on the surfaces in a photo: on a wall it tilts with the wall, farther away
//! it looks smaller, and over the folds of cloth it bends with them.
//!
//! The surfaces come as a depth map: how far each pixel is from the camera. The direction each spot
//! faces is measured from it at two scales, the folds and the shape they lie on, so the folds can
//! count for more or less than the depth map says ([`Drape::new`]). The tip is then drawn the way a
//! compass would on the surface itself: straight lines leave its middle in every direction, each
//! keeps to the surface as it goes, and where they have walked one radius is the edge (a geodesic
//! exponential map; Schmidt et al. 2006, "Interactive Decal Compositing with Discrete Exponential
//! Maps", places pictures on 3D models with one). On a flat surface that is exactly the round disc in
//! perspective.
//!
//! [`crate::unroll`] flattens a whole cloth at once, for text that covers it. This looks only at the
//! surface around the tip, so it also works where a photo shows many things at different distances,
//! and it is quick enough to follow the pointer.
//!
//! Directions are x right, y down and z away from the camera. Lengths are in the depth map's unit.

use crate::photo_util::par_rows;

mod behind;
mod picture;
pub use behind::light_on;
pub use picture::{Laid, picture_at};

/// How far to each side three things are measured, as fractions of the longer side: folds, the way a
/// whole tip faces, and the shape that folds lie on.
const FOLDS: f64 = 9.0 / 1024.0;
const TILT: f64 = 24.0 / 1024.0;
const SHAPE: f64 = 60.0 / 1024.0;
/// Directions the tip's lines leave its middle in, and steps from the middle to the edge.
const SIDES: usize = 64;
const STEPS: usize = 24;
/// A pixel whose distance is off by more than this share of it belongs to something else.
const SAME_THING: f64 = 0.08;
/// How much neighbouring lines hold on to each other in a step, so they don't tangle.
const TOGETHER: f64 = 0.2;
/// Surfaces are never taken to be more edge-on than this: the cosine of 80 degrees.
const STEEPEST: f64 = 0.173_648_177_666_930_34;
/// The nearest to the camera a line may come, as a share of the distance to the tip's middle.
const NEAREST: f64 = 0.05;

/// Up in the photo, leaning a little away from the camera, so that it is also up along a floor.
const UPWARDS: Vec3 = [0.0, -1.0, 0.2];

type Vec3 = [f64; 3];

/// The surfaces in a photo, ready to lay a tip on.
#[derive(Clone, Debug, PartialEq)]
pub struct Drape {
    w: usize,
    h: usize,
    /// The camera's focal length, in pixels.
    focal: f64,
    /// How deep folds count.
    folds: f64,
    /// How far away each pixel is, along the camera's axis.
    distance: Vec<f64>,
    /// The way the surface at each pixel faces, towards the camera, at length 1: on the whole, and with
    /// its folds.
    facing: Vec<[[f32; 3]; 2]>,
}

/// A round tip lying on a surface, as it looks in the photo.
#[derive(Clone, Debug, PartialEq)]
pub struct Tip {
    /// Rings of [`SIDES`] points in pixels, from the middle to the edge.
    rings: Vec<[[f64; 2]; SIDES]>,
}

impl Drape {
    /// The surfaces of a `w` × `h` photo, from how far each pixel is from the camera (in any unit) and
    /// the camera's focal length in pixels. `folds` is how deep folds count: 1 as the depth map has
    /// them, 0 ironed out, 2 twice as deep. A distance that isn't a number above 0 counts as the
    /// farthest one. `None` when `distance` is not `w` × `h`, holds no distance, or `focal` or `folds`
    /// makes no sense.
    #[must_use]
    pub fn new(distance: &[f32], w: usize, h: usize, focal: f32, folds: f32) -> Option<Drape> {
        let real = |v: f32| v.is_finite() && v > 0.0;
        let far = distance.iter().copied().filter(|&v| real(v)).fold(0.0, f32::max);
        if w.checked_mul(h) != Some(distance.len()) || far <= 0.0 || !real(focal) || !folds.is_finite() || folds < 0.0 {
            return None;
        }
        let distance: Vec<f64> = distance.iter().map(|&v| f64::from(if real(v) { v } else { far })).collect();
        Some(Drape::measured(distance, w, h, f64::from(focal), f64::from(folds)))
    }

    /// The surfaces at these distances, with the way each spot faces measured from them.
    fn measured(distance: Vec<f64>, w: usize, h: usize, focal: f64, folds: f64) -> Drape {
        // Along a flat surface 1 / distance changes evenly across a photo, so that is what is fitted.
        let nearness: Vec<f64> = distance.iter().map(|d| 1.0 / d).collect();
        let reach = |share: f64| ((share * w.max(h) as f64).round() as usize).max(2);
        let [fine, tilt, broad] = [FOLDS, TILT, SHAPE].map(|share| fits(&nearness, w, h, reach(share)));
        let mut facing = vec![[[0.0; 3]; 2]; w * h];
        par_rows(&mut facing, w, 1, |y, row| {
            for (x, facing) in row.iter_mut().enumerate() {
                let (u, v) = (x as f64 + 0.5 - w as f64 / 2.0, y as f64 + 0.5 - h as f64 / 2.0);
                let i = y * w + x;
                // The plane 1 / distance = a·u + b·v + c faces along (a, b, c).
                let plane = |[middle, across, down]: Vec3| [across * focal, down * focal, middle - across * u - down * v];
                let (fine, tilt, broad) = (plane(fine[i]), plane(tilt[i]), plane(broad[i]));
                let folded = [0, 1, 2].map(|k| broad[k] + folds * (fine[k] - broad[k]));
                *facing = [tilt, folded].map(|way| unit(way).map(|v| -v as f32));
            }
        });
        Drape { w, h, focal, folds, distance, facing }
    }

    /// The way the surface at (`x`, `y`) faces on the whole, towards the camera, at length 1. Outside the photo, as at
    /// the nearest point on its edge.
    #[must_use]
    pub fn facing(&self, x: f64, y: f64) -> [f64; 3] {
        unit(self.facing[self.pixel(x, y)][0].map(f64::from))
    }

    /// A tip of `radius`, in the depth map's unit, on the surface at (`x`, `y`) in pixels, turned
    /// clockwise by `spin` radians. `leaning` tilts the whole tip to face another way than the surface
    /// does, with its bends. `None` when the numbers make no sense.
    #[must_use]
    pub fn tip(&self, x: f64, y: f64, radius: f64, spin: f64, leaning: Option<[f64; 3]>) -> Option<Tip> {
        let leaning = leaning.map(unit);
        if ![x, y, radius, spin].iter().chain(leaning.iter().flatten()).all(|v| v.is_finite()) || radius <= 0.0 {
            return None;
        }
        let away = self.distance[self.pixel(x, y)];
        let middle = [(x - self.w as f64 / 2.0) * away / self.focal, (y - self.h as f64 / 2.0) * away / self.focal, away];
        let auto = self.facing(x, y);
        let whole = leaning.unwrap_or(auto);
        let lean = turn(auto, whole);
        let [right, up] = axes(whole, spin);
        let flat: [Vec3; SIDES] = std::array::from_fn(|i| {
            let (s, c) = (std::f64::consts::TAU * i as f64 / SIDES as f64).sin_cos();
            add(scale(right, c), scale(up, s))
        });
        let mut way = flat;
        // What the folds change, apart from the flat disc, so that an unfolded surface gives exactly that disc.
        let mut bends = [[0.0; 3]; SIDES];
        let mut spots = [middle; SIDES];
        let mut upright = [self.facing_at(middle, whole, &lean); SIDES];
        let stride = radius / STEPS as f64;
        let mut rings = vec![spots.map(|p| self.seen(p))];
        for step in 1..=STEPS {
            for i in 0..SIDES {
                upright[i] = self.facing_at(add(spots[i], scale(way[i], stride / 2.0)), upright[i], &lean);
                way[i] = laid_flat(way[i], upright[i]);
                bends[i] = add(bends[i], scale(sub(way[i], flat[i]), stride));
            }
            bends = held_together(&bends, TOGETHER);
            for i in 0..SIDES {
                spots[i] = add(middle, add(scale(flat[i], step as f64 * stride), bends[i]));
                spots[i][2] = spots[i][2].max(NEAREST * away);
            }
            rings.push(spots.map(|p| self.seen(p)));
        }
        if rings.last().is_some_and(crosses) {
            let plain = (0..=STEPS).map(|step| {
                flat.map(|way| {
                    let mut spot = add(middle, scale(way, step as f64 * stride));
                    spot[2] = spot[2].max(NEAREST * away);
                    self.seen(spot)
                })
            });
            rings = untangled(&rings, &plain.collect::<Vec<_>>());
        }
        Some(Tip { rings })
    }

    fn pixel(&self, x: f64, y: f64) -> usize {
        // A cast of a number below 0 gives 0.
        (y as usize).min(self.h - 1) * self.w + (x as usize).min(self.w - 1)
    }

    /// Where a point in front of the camera is seen, in pixels.
    fn seen(&self, p: Vec3) -> [f64; 2] {
        [p[0] * self.focal / p[2] + self.w as f64 / 2.0, p[1] * self.focal / p[2] + self.h as f64 / 2.0]
    }

    /// The way the surface at the 3D point `p` faces, turned by `lean`, or `straight` on where something
    /// else is seen there.
    fn facing_at(&self, p: Vec3, straight: Vec3, lean: &[Vec3; 3]) -> Vec3 {
        let [x, y] = self.seen(p);
        let inside = x >= 0.0 && y >= 0.0 && x < self.w as f64 && y < self.h as f64;
        let i = self.pixel(x, y);
        let same = inside && (self.distance[i] - p[2]).abs() < SAME_THING * p[2];
        let facing = if same { lean.map(|row| dot(row, self.facing[i][1].map(f64::from))) } else { straight };
        let sight = scale(unit(p), -1.0);
        unit(add(facing, scale(sight, (STEEPEST - dot(facing, sight)).max(0.0))))
    }
}

impl Tip {
    /// The tip's edge in pixels, once around.
    #[must_use]
    pub fn edge(&self) -> &[[f64; 2]] {
        self.rings.last().map_or(&[], |ring| ring)
    }

    /// Where the spot `share` of the way from the middle to the edge is seen, in pixels, in the
    /// direction `angle` (radians, counted from the tip's right towards its top).
    #[must_use]
    pub fn at(&self, share: f64, angle: f64) -> [f64; 2] {
        let out = (share.clamp(0.0, 1.0) * STEPS as f64).min(STEPS as f64);
        let around = (angle / std::f64::consts::TAU).rem_euclid(1.0) * SIDES as f64;
        let (ring, side) = ((out as usize).min(STEPS - 1), around as usize);
        let (t, s) = (out - ring as f64, around - side as f64);
        let p = |ring: usize, side: usize| self.rings[ring][side % SIDES];
        [0, 1].map(|k| {
            let along = |ring| p(ring, side)[k] * (1.0 - s) + p(ring, side + 1)[k] * s;
            along(ring) * (1.0 - t) + along(ring + 1) * t
        })
    }
}

/// The flat piece that fits `values` (`w` × `h`) best around each pixel, `reach` pixels to each side:
/// its value in the middle, and how much it changes per pixel across and down.
fn fits(values: &[f64], w: usize, h: usize, reach: usize) -> Vec<Vec3> {
    // Along the rows, then along the columns of that. Each pass also swaps rows and columns.
    let pass = |from: &[[f64; 2]], w: usize, h: usize| -> Vec<[[f64; 2]; 2]> {
        let mut rows = vec![[[0.0; 2]; 2]; w * h];
        par_rows(&mut rows, w, 1, |y, row| fit_line(&from[y * w..(y + 1) * w], reach, row));
        (0..w * h).map(|i| rows[(i % h) * w + i / h]).collect()
    };
    let across: Vec<[f64; 2]> = pass(&values.iter().map(|&v| [v, 0.0]).collect::<Vec<_>>(), w, h).iter().map(|fit| fit[0]).collect();
    pass(&across, h, w).iter().map(|[of_mean, of_slope]| [of_mean[0], of_slope[0], of_mean[1]]).collect()
}

/// The mean and the slope around each item of `line`, for both of its values. Past its ends the line is
/// mirrored.
fn fit_line(line: &[[f64; 2]], reach: usize, out: &mut [[[f64; 2]; 2]]) {
    let n = line.len();
    let mirrored = |i: usize| {
        let turn = 2 * (n - 1).max(1);
        let i = (i + turn * reach.div_ceil(turn) - reach) % turn;
        line[i.min(turn - i).min(n - 1)]
    };
    // Running totals of the values, and of the values times their place.
    let mut totals = vec![[[0.0; 2]; 2]; n + 2 * reach + 1];
    for i in 0..n + 2 * reach {
        let v = mirrored(i);
        totals[i + 1] = [0, 1].map(|k| [totals[i][k][0] + v[k], totals[i][k][1] + v[k] * i as f64]);
    }
    let (count, r) = ((2 * reach + 1) as f64, reach as f64);
    let spread = r * (r + 1.0) * count / 3.0;
    for (i, out) in out.iter_mut().enumerate() {
        let (from, to) = (totals[i], totals[i + 2 * reach + 1]);
        *out = [0, 1].map(|k| {
            let sum = to[k][0] - from[k][0];
            [sum / count, (to[k][1] - from[k][1] - (i + reach) as f64 * sum) / spread]
        });
    }
}

/// The tip's own right and up on a surface that faces `facing`, turned clockwise by `spin`.
fn axes(facing: Vec3, spin: f64) -> [Vec3; 2] {
    let up = laid_flat(UPWARDS, facing);
    let right = cross(up, facing);
    let (s, c) = spin.sin_cos();
    [sub(scale(right, c), scale(up, s)), add(scale(right, s), scale(up, c))]
}

/// Each bend drawn towards those of its neighbours, by `share`.
fn held_together<const N: usize>(bends: &[[f64; N]; SIDES], share: f64) -> [[f64; N]; SIDES] {
    std::array::from_fn(|i| {
        let (before, after) = (bends[(i + SIDES - 1) % SIDES], bends[(i + 1) % SIDES]);
        std::array::from_fn(|k| bends[i][k] + share * (before[k] + after[k] - 2.0 * bends[i][k]))
    })
}

/// Whether any two sides of an outline cross.
fn crosses(outline: &[[f64; 2]; SIDES]) -> bool {
    let point = |i: usize| outline[i % SIDES];
    let side = |i: usize, p: [f64; 2]| {
        let (a, b) = (point(i), point(i + 1));
        (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
    };
    // The line through side i passes between the ends of side j.
    let apart = |i: usize, j: usize| side(i, point(j)) * side(i, point(j + 1)) < 0.0;
    (0..SIDES).any(|i| (i + 2..SIDES).any(|j| (j + 1) % SIDES != i && apart(i, j) && apart(j, i)))
}

/// The bent rings with their bends smoothed around the tip, only as much as it takes for the edge not to
/// cross itself.
fn untangled(bent: &[[[f64; 2]; SIDES]], flat: &[[[f64; 2]; SIDES]]) -> Vec<[[f64; 2]; SIDES]> {
    let mut bends: Vec<[[f64; 2]; SIDES]> =
        bent.iter().zip(flat).map(|(bent, flat)| std::array::from_fn(|i| [bent[i][0] - flat[i][0], bent[i][1] - flat[i][1]])).collect();
    let mut done = 0;
    for times in (1..=10).map(|k| 1 << k) {
        for ring in &mut bends {
            for _ in done..times {
                *ring = held_together(ring, 0.25);
            }
        }
        done = times;
        let smoother: Vec<[[f64; 2]; SIDES]> =
            bends.iter().zip(flat).map(|(bend, flat)| std::array::from_fn(|i| [flat[i][0] + bend[i][0], flat[i][1] + bend[i][1]])).collect();
        if !smoother.last().is_some_and(crosses) {
            return smoother;
        }
    }
    flat.to_vec()
}

/// The direction `way` turned to lie on a surface that faces `upright`.
fn laid_flat(way: Vec3, upright: Vec3) -> Vec3 {
    unit(sub(way, scale(upright, dot(way, upright))))
}

/// The smallest turn, as the rows of a matrix, that brings direction `a` to `b`.
fn turn(a: Vec3, b: Vec3) -> [Vec3; 3] {
    let [x, y, z] = cross(a, b);
    // Opposite directions have no smallest turn; both of these face the camera, so they are never that.
    let k = 1.0 / (1.0 + dot(a, b)).max(1e-9);
    [
        [1.0 - k * (y * y + z * z), k * x * y - z, k * x * z + y],
        [k * x * y + z, 1.0 - k * (x * x + z * z), k * y * z - x],
        [k * x * z - y, k * y * z + x, 1.0 - k * (x * x + y * y)],
    ]
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: Vec3, by: f64) -> Vec3 {
    a.map(|v| v * by)
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: Vec3) -> Vec3 {
    scale(a, 1.0 / dot(a, a).sqrt().max(1e-12))
}

#[cfg(test)]
#[path = "drape_tests.rs"]
mod tests;
