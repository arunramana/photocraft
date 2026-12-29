//! Lays a flat picture on a surface through the bent tip. The picture is cut into small dots, closer together
//! than the photo's pixels, and each is carried to its place; a pixel shows the mean of the dots that land on it.

use super::{SIDES, STEPS, Tip};
use crate::matting::gaussian_blur;
use crate::photo_util::{catmull_rom, par_map};

/// Dots for each pixel, across and down, and the most dots across.
const FINER: f64 = 2.0;
const MOST: f64 = 8192.0;
/// How many times closer the dots get where the surface spreads the picture out, at most.
const SPREAD: f64 = 2.0;
/// A pixel the picture covers less than this share of is off the picture.
const THIN: f32 = 0.3;
/// Rows of dots that are placed at a time.
const ROWS: usize = 64;

/// A picture as it is seen on a surface.
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    /// The part of the photo it touches: left, top, width and height, in pixels.
    pub area: [usize; 4],
    /// RGBA for each pixel of that part, the colours times alpha.
    pub px: Vec<[f32; 4]>,
}

impl Tip {
    /// The `picture` on this tip, in a photo of `w` × `h`; `zoom` is how many of the tip's pixels fit in one of the
    /// photo's. `picture` gives RGBA, the colours times alpha, at a place on the tip: from -1 to 1, right and down
    /// from its middle, and never outside the circle. `soft` blurs it by that many pixels. `None` when none of it is
    /// in the photo, or `zoom` makes no sense.
    #[must_use]
    pub fn lay(&self, picture: impl Fn(f64, f64) -> [f32; 4] + Sync, (w, h): (usize, usize), zoom: f64, soft: f32) -> Option<Laid> {
        let middle = self.rings.first()?[0].map(|v| v / zoom);
        if !(zoom > 0.0 && middle.iter().all(|v| v.is_finite())) {
            return None;
        }
        let (mut low, mut high, mut reach) = ([f64::MAX; 2], [f64::MIN; 2], 0.0f64);
        for p in self.rings.iter().flatten().map(|p| p.map(|v| v / zoom)) {
            for k in 0..2 {
                (low[k], high[k]) = (low[k].min(p[k]), high[k].max(p[k]));
            }
            reach = reach.max((p[0] - middle[0]).hypot(p[1] - middle[1]));
        }
        let room = 2.0 + 3.0 * f64::from(soft.max(1.0));
        let edge = |v: f64, n: usize| v.clamp(0.0, n as f64) as usize;
        let (left, top) = (edge((low[0] - room).floor(), w), edge((low[1] - room).floor(), h));
        let (wide, tall) = (edge((high[0] + room).ceil(), w) - left, edge((high[1] + room).ceil(), h) - top);
        if wide == 0 || tall == 0 || !reach.is_finite() {
            return None;
        }

        let (sizes, widest) = self.sizes(zoom);
        let across = (2.0 * FINER * widest.clamp(reach, SPREAD * reach)).clamp(32.0, MOST).ceil() as usize;
        // A dot covers a square of this side on the tip.
        let dot_side = 2.0 / across as f64;
        let mut sums: [Vec<f32>; 5] = std::array::from_fn(|_| vec![0.0; wide * tall]);
        for first in (0..across).step_by(ROWS) {
            let rows: Vec<Vec<(usize, f32, [f32; 4])>> = par_map(ROWS.min(across - first), |row| {
                let row = first + row;
                let place = |i: usize| (i as f64 + 0.5) / across as f64 * 2.0 - 1.0;
                let dot = |column: usize| {
                    let (right, down) = (place(column), place(row));
                    if right.hypot(down) > 1.0 {
                        return None;
                    }
                    let [x, y] = self.carried(right, down).map(|v| v / zoom);
                    let (x, y) = (x - left as f64, y - top as f64);
                    (x >= 0.0 && y >= 0.0 && x < wide as f64 && y < tall as f64).then(|| {
                        let covers = sizes[cell(right, down)] * dot_side * dot_side;
                        (y as usize * wide + x as usize, covers as f32, picture(right, down))
                    })
                };
                (0..across).filter_map(dot).collect()
            });
            for (i, covers, colour) in rows.into_iter().flatten() {
                for (sum, v) in sums.iter_mut().zip([colour[0], colour[1], colour[2], colour[3], 1.0]) {
                    sum[i] += v * covers;
                }
            }
        }
        // The least blur, half the distance between dots, also closes the gaps between them.
        let soft = soft.max((0.5 * dot_side * reach) as f32);
        let sums: Vec<Vec<f32>> = par_map(sums.len(), |k| gaussian_blur(&sums[k], wide, tall, soft));
        let pixel = |i: usize| if sums[4][i] > THIN { [0, 1, 2, 3].map(|k| sums[k][i] / sums[4][i]) } else { [0.0; 4] };
        Some(Laid { area: [left, top, wide, tall], px: (0..wide * tall).map(pixel).collect() })
    }

    /// How many of the photo's pixels each cell of the rings covers for a unit of the flat tip's area, and the most a
    /// unit of its length is spread to.
    fn sizes(&self, zoom: f64) -> (Vec<f64>, f64) {
        let step = std::f64::consts::TAU / SIDES as f64;
        let mut widest = 0.0f64;
        let mut sizes = Vec::with_capacity(STEPS * SIDES);
        for ring in 0..STEPS {
            let (near, far) = (ring as f64 / STEPS as f64, (ring + 1) as f64 / STEPS as f64);
            for side in 0..SIDES {
                let at = |ring: usize, side: usize| self.rings[ring][side % SIDES].map(|v| v / zoom);
                let [a, b, c, d] = [at(ring, side), at(ring + 1, side), at(ring + 1, side + 1), at(ring, side + 1)];
                let area = ((c[0] - a[0]) * (d[1] - b[1]) - (c[1] - a[1]) * (d[0] - b[0])).abs() / 2.0;
                sizes.push(area / (0.5 * (far * far - near * near) * step.sin()));
                let (out, round) = ((b[0] - a[0]).hypot(b[1] - a[1]) / (far - near), (c[0] - b[0]).hypot(c[1] - b[1]) / (far * step));
                widest = widest.max(out).max(round);
            }
        }
        (sizes, widest)
    }

    /// Where the place (`right`, `down`) of the flat tip is seen, in pixels. Unlike [`Tip::at`] it takes the curve of
    /// the rings into account, so a flat picture stays exactly as it is.
    fn carried(&self, right: f64, down: f64) -> [f64; 2] {
        let out = right.hypot(down).min(1.0) * STEPS as f64;
        let around = ((-down).atan2(right) / std::f64::consts::TAU).rem_euclid(1.0) * SIDES as f64;
        let (ring, side) = ((out as usize).min(STEPS - 1), around as usize);
        let (t, s) = (out - ring as f64, around - side as f64);
        let step = std::f64::consts::TAU / SIDES as f64;
        let (before, after) = ((step * (1.0 - s)).sin() / step.sin(), (step * s).sin() / step.sin());
        let middle = self.rings[0][0];
        [0, 1].map(|k| {
            let along = |ring: usize| (self.rings[ring][side % SIDES][k] - middle[k]) * before + (self.rings[ring][(side + 1) % SIDES][k] - middle[k]) * after;
            middle[k] + along(ring) * (1.0 - t) + along(ring + 1) * t
        })
    }
}

/// Which cell of [`Tip::sizes`] the place (`right`, `down`) of the flat tip is in.
fn cell(right: f64, down: f64) -> usize {
    let ring = ((right.hypot(down) * STEPS as f64) as usize).min(STEPS - 1);
    let side = ((-down).atan2(right) / std::f64::consts::TAU).rem_euclid(1.0) * SIDES as f64;
    ring * SIDES + (side as usize).min(SIDES - 1)
}

/// The colour of a picture of `w` × `h` at (`x`, `y`), where whole numbers are the edges of its pixels: RGBA with the
/// colours times alpha. It is read sharply, so that thin lines keep their strength, and is empty outside.
#[must_use]
pub fn picture_at(px: &[[f32; 4]], (w, h): (usize, usize), x: f64, y: f64) -> [f32; 4] {
    let (x, y) = (x - 0.5, y - 0.5);
    if !(x > -1.0 && y > -1.0 && x < w as f64 && y < h as f64) || px.len() != w * h {
        return [0.0; 4];
    }
    let (left, top) = (x.floor(), y.floor());
    let (across, down) = (catmull_rom((x - left) as f32), catmull_rom((y - top) as f32));
    let (mut sum, mut most) = ([0.0f32; 4], [0.0f32; 4]);
    for (j, down) in down.iter().enumerate() {
        for (i, across) in across.iter().enumerate() {
            let (column, row) = (left as i64 + i as i64 - 1, top as i64 + j as i64 - 1);
            if column >= 0 && row >= 0 && column < w as i64 && row < h as i64 {
                let p = px[row as usize * w + column as usize];
                for k in 0..4 {
                    sum[k] += p[k] * across * down;
                    if matches!((i, j), (1 | 2, 1 | 2)) {
                        most[k] = most[k].max(p[k]);
                    }
                }
            }
        }
    }
    // A sharp reading swings past the colours beside an edge.
    [0, 1, 2, 3].map(|k| sum[k].max(0.0).min(most[k]))
}
