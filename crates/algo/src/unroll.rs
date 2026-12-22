//! Unrolls a folded surface, such as cloth in a photo, onto a flat sheet: where each point of the
//! surface would lie if the cloth were smoothed out on a table. Text placed on that sheet and read
//! back through it bends with the folds the way a print does, since cloth bends but hardly
//! stretches.
//!
//! The surface comes as a height map, in the same unit (pixels) as the image's axes. A regular
//! grid of points, each square cut into two triangles, is lifted to those heights, and the grid is
//! then flattened "as rigidly as possible" (Liu et al. 2008, "A Local/Global Approach to Mesh
//! Parameterization", the triangle energy [`crate::puppet`] also uses): every triangle wants to keep
//! its true size on the slope and may only turn. Rounds of finding each triangle's best turn, then
//! moving all the points at once to suit (one sparse linear system, factored once), settle there. A
//! surface that bends one way only, like a fold, comes out without any stretch; one that bends both
//! ways can't, and shares the stretch out evenly.

use crate::photo_util::{BandChol, Csr};

/// Grid squares along the image's longer side: about 6 pixels each in a 1280-pixel photo. Points
/// every 3 pixels at the folds moved text by less than 2 pixels there, so a finer grid isn't worth it.
const CELLS: f64 = 213.0;
/// Rounds of turning the triangles and moving the points.
const ROUNDS: usize = 15;

/// A surface unrolled by [`unroll`].
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    /// Grid points across and down.
    nx: usize,
    ny: usize,
    /// Pixels between grid points across and down.
    step: [f64; 2],
    /// Where each grid point lies on the flat sheet, in pixels, row by row.
    flat: Vec<[f64; 2]>,
}

/// A triangle of the lifted grid, laid flat on its own at its true size.
struct Tri {
    corners: [usize; 3],
    /// The edge opposite each corner, in the triangle's own plane.
    edges: [[f64; 2]; 3],
    /// How stiff each of those edges is: half the cotangent of the angle it faces.
    stiff: [f64; 3],
}

impl Tri {
    /// The triangle between the points `corners` of `points`. Its projection on the image is never
    /// empty, so neither is the triangle.
    fn new(corners: [usize; 3], points: &[[f64; 3]]) -> Tri {
        let [a, b, c] = corners.map(|i| points[i]);
        let sub = |p: [f64; 3], q: [f64; 3]| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
        let dot = |p: [f64; 3], q: [f64; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
        let (ab, ac) = (sub(b, a), sub(c, a));
        let base = dot(ab, ab).sqrt();
        let along = dot(ab, ac) / base;
        let (cx, cy) = (along, (dot(ac, ac) - along * along).max(1e-12).sqrt());
        // In its own plane: a at the origin, b at (base, 0), c at (cx, cy).
        let twice_area = base * cy;
        Tri {
            corners,
            edges: [[cx - base, cy], [-cx, -cy], [base, 0.0]],
            stiff: [cx * base, base * (base - cx), cx * (cx - base) + cy * cy].map(|d| 0.5 * d / twice_area),
        }
    }

    /// The edges with the corners each runs between and its stiffness.
    fn edges(&self) -> impl Iterator<Item = (usize, usize, [f64; 2], f64)> + '_ {
        (0..3).map(|k| (self.corners[(k + 1) % 3], self.corners[(k + 2) % 3], self.edges[k], self.stiff[k]))
    }

    /// The turn (cosine, sine) that brings the flat triangle closest to where its corners lie in `at`.
    fn turn(&self, at: &[[f64; 2]]) -> (f64, f64) {
        let (mut c, mut s) = (0.0, 0.0);
        for (i, j, e, k) in self.edges() {
            let d = [at[j][0] - at[i][0], at[j][1] - at[i][1]];
            c += k * (e[0] * d[0] + e[1] * d[1]);
            s += k * (e[0] * d[1] - e[1] * d[0]);
        }
        let n = c.hypot(s);
        if n > 1e-12 { (c / n, s / n) } else { (1.0, 0.0) }
    }
}

/// Unrolls the surface whose height above the image plane, in pixels, is `height` (`w` × `h`, one
/// value per pixel; anything that isn't a finite number counts as 0). The sheet keeps the image's
/// orientation and its middle stays put. `None` when `height` is not `w` × `h`, the image is under
/// 2 pixels either way, or the surface is too steep to solve.
#[must_use]
pub fn unroll(height: &[f32], w: usize, h: usize) -> Option<Sheet> {
    if w < 2 || h < 2 || w.checked_mul(h) != Some(height.len()) {
        return None;
    }
    let (right, bottom) = ((w - 1) as f64, (h - 1) as f64);
    let cell = (right.max(bottom) / CELLS).max(1.0);
    let squares = |side: f64| (side / cell).round().max(1.0) as usize;
    let (nx, ny) = (squares(right) + 1, squares(bottom) + 1);
    let step = [right / (nx - 1) as f64, bottom / (ny - 1) as f64];
    // The points are numbered along the shorter side, which keeps the system's band narrow.
    let id = |x: usize, y: usize| if nx <= ny { y * nx + x } else { x * ny + y };
    let mut points = vec![[0.0; 3]; nx * ny];
    for y in 0..ny {
        for x in 0..nx {
            let (px, py) = (x as f64 * step[0], y as f64 * step[1]);
            points[id(x, y)] = [px, py, height_at(height, w, h, px, py)];
        }
    }
    let mut tris = Vec::with_capacity(2 * (nx - 1) * (ny - 1));
    for y in 0..ny - 1 {
        for x in 0..nx - 1 {
            let (a, b, c, d) = (id(x, y), id(x + 1, y), id(x, y + 1), id(x + 1, y + 1));
            tris.push(Tri::new([a, b, c], &points));
            tris.push(Tri::new([b, d, c], &points));
        }
    }
    let mut at: Vec<[f64; 2]> = points.iter().map(|p| [p[0], p[1]]).collect();
    // The energy only sees differences between points, so the middle one is held where it is.
    let held = id(nx / 2, ny / 2);
    let hold = at[held];
    let mut entries = vec![(held, held, 1.0)];
    for (i, j, _, k) in tris.iter().flat_map(Tri::edges) {
        entries.extend([(i, i, k), (j, j, k), (i, j, -k), (j, i, -k)]);
    }
    let system = BandChol::new(&Csr::from_triplets(at.len(), entries))?;
    let mut solved = vec![0.0; at.len()];
    for _ in 0..ROUNDS {
        let mut pull = [vec![0.0; at.len()], vec![0.0; at.len()]];
        for axis in 0..2 {
            pull[axis][held] = hold[axis];
        }
        for t in &tris {
            let (c, s) = t.turn(&at);
            for (i, j, e, k) in t.edges() {
                let turned = [c * e[0] - s * e[1], s * e[0] + c * e[1]];
                for axis in 0..2 {
                    pull[axis][i] -= k * turned[axis];
                    pull[axis][j] += k * turned[axis];
                }
            }
        }
        for axis in 0..2 {
            system.solve(&pull[axis], &mut solved);
            for (p, v) in at.iter_mut().zip(&solved) {
                p[axis] = *v;
            }
        }
    }
    if at.iter().flatten().any(|v| !v.is_finite()) {
        return None;
    }
    let flat = (0..nx * ny).map(|i| at[id(i % nx, i / nx)]).collect();
    Some(Sheet { nx, ny, step, flat })
}

/// `height` (`w` × `h`) at (`x`, `y`), inside the image, between its four nearest pixels.
fn height_at(height: &[f32], w: usize, h: usize, x: f64, y: f64) -> f64 {
    let (x0, y0) = ((x as usize).min(w - 1), (y as usize).min(h - 1));
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let z = |x: usize, y: usize| Some(f64::from(height[y * w + x])).filter(|v| v.is_finite()).unwrap_or(0.0);
    mix(mix(z(x0, y0), z(x1, y0), x - x0 as f64), mix(z(x0, y1), z(x1, y1), x - x0 as f64), y - y0 as f64)
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

impl Sheet {
    /// Where the cloth seen at (`x`, `y`) in the image lies on the flat sheet, both in pixels.
    /// Outside the image, the nearest point on its edge.
    #[must_use]
    pub fn at(&self, x: f32, y: f32) -> [f32; 2] {
        // The square the point falls in, counted from its first corner, and how far into it.
        let square = |v: f32, step: f64, n: usize| {
            let v = (f64::from(v) / step).clamp(0.0, (n - 1) as f64);
            let i = (v as usize).min(n - 2);
            (i, v - i as f64)
        };
        let ((x, tx), (y, ty)) = (square(x, self.step[0], self.nx), square(y, self.step[1], self.ny));
        let p = |x: usize, y: usize| self.flat[y * self.nx + x];
        let (a, b, c, d) = (p(x, y), p(x + 1, y), p(x, y + 1), p(x + 1, y + 1));
        [0, 1].map(|k| mix(mix(a[k], b[k], tx), mix(c[k], d[k], tx), ty) as f32)
    }
}

#[cfg(test)]
#[path = "unroll_tests.rs"]
mod tests;
