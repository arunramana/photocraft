//! Which things in a photo stand in front of what is behind them, so that paint can go behind them.
//!
//! A depth map shows where something nearer ends, but its edges are soft; a model that outlines the thing at
//! a spot draws clean edges, but doesn't know what is in front. So the depth map picks the spots: just on the
//! near side of its steps, until every step has its thing. What the model can't outline is taken from the
//! depth map itself.

use crate::segment::components;
use crate::selection::edt;

/// The longer side of the copy on which spots are picked and outlines are judged.
const SIDE: usize = 256;
/// A step this high, in a depth map from 0 to 1, within this share of the longer side is the edge of a thing.
const STEP: f32 = 0.07;
const NEAR_EDGE: f32 = 0.02;
/// The most spots asked about, and how far from its edge a spot has to be, in pixels of the copy.
const SPOTS: usize = 48;
const ROOM: f32 = 1.5;
/// A thing stands out where it is this much nearer than what it touches, along this share of its whole edge
/// and this share of the edge where one side is clearly nearer.
const NEARER: f32 = 0.05;
const ENOUGH: f32 = 0.15;
const MOSTLY: f32 = 0.4;
/// Pixels this close to an edge, on either side, are a blur of both.
const BLURRED: f32 = 2.0;
/// An outline keeps this share of its size when the model has to be surer, or it saw nothing there.
const STEADY: f32 = 0.8;
/// What no outline covers is a thing of its own where it rises this much within this share of the longer side,
/// in pieces of at least this many pixels of the copy.
const LEFT_OVER: f32 = 0.2;
const REACH: f32 = 0.05;
const PIECE: usize = 40;
/// Paint stops this far before an edge, in the model's own scores: about a pixel.
const MARGIN: f32 = 1.0;

/// The things that stand in front, each as how much of every pixel it covers, 0 to 255.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InFront {
    w: usize,
    h: usize,
    things: Vec<Vec<u8>>,
}

impl InFront {
    /// Finds the things in a photo of `w` × `h` from its depth map `near`, 0 the farthest and 1 the nearest.
    /// `outline` gives how much of every pixel, 0 to 1, the thing at a spot covers; the spot is a share of the
    /// width and of the height. `None` when `near` is not `w` × `h`.
    ///
    /// # Errors
    /// The first error of `outline`.
    pub fn find<E>(near: &[f32], w: usize, h: usize, mut outline: impl FnMut(f32, f32) -> Result<Vec<f32>, E>) -> Result<Option<InFront>, E> {
        if w == 0 || h == 0 || w.checked_mul(h) != Some(near.len()) {
            return Ok(None);
        }
        let copy = Copy::of(near, w, h);
        let mut found = InFront { w, h, things: Vec::new() };
        let mut covered = vec![false; copy.near.len()];
        let mut todo = copy.rises(STEP, NEAR_EDGE);
        for _ in 0..SPOTS {
            let Some((spot, room)) = copy.roomiest(&todo) else { break };
            let (x, y) = (spot % copy.w, spot / copy.w);
            let thing = outline((x as f32 + 0.5) / copy.w as f32, (y as f32 + 0.5) / copy.h as f32)?;
            copy.around(spot, room.ceil() + 1.0, |i| todo[i] = false);
            if thing.len() != w * h {
                continue;
            }
            let small = copy.shrink(&thing, w, h);
            let inside: Vec<bool> = small.iter().map(|&c| c > 0.5).collect();
            if inside[spot] && steady(&small) && copy.stands_out(&inside) {
                for (i, _) in inside.iter().enumerate().filter(|(_, inside)| **inside) {
                    (todo[i], covered[i]) = (false, true);
                }
                found.things.push(thing.iter().map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8).collect());
            }
        }
        for piece in copy.left_over(&covered) {
            if copy.stands_out(&piece) {
                found.things.push(copy.grow(&piece, w, h));
            }
        }
        Ok(Some(found))
    }

    /// How many things there are.
    #[must_use]
    pub fn count(&self) -> usize {
        self.things.len()
    }

    /// How much of every pixel paint may cover that starts at pixel (`x`, `y`), 0 to 1. Paint that starts on a
    /// thing stays on it, and paint that starts behind a thing doesn't cover it.
    #[must_use]
    pub fn open(&self, x: usize, y: usize) -> Vec<f32> {
        let at = y.min(self.h.saturating_sub(1)) * self.w + x.min(self.w.saturating_sub(1));
        let size = |thing: &Vec<u8>| thing.iter().filter(|&&c| c > 127).count();
        let (held, others): (Vec<_>, Vec<_>) = self.things.iter().partition(|thing| thing[at] > 127);
        let mut open = match held.iter().min_by_key(|thing| size(thing)) {
            Some(thing) => thing.iter().map(|&c| surer(c, -MARGIN)).collect(),
            None => vec![1.0; self.w * self.h],
        };
        for thing in others {
            for (open, &c) in open.iter_mut().zip(thing) {
                *open = open.min(1.0 - surer(c, MARGIN));
            }
        }
        // Where two things meet both edges are soft: without this, paint would show through the seam.
        let bare: Vec<bool> = (0..open.len()).map(|i| self.things.iter().all(|thing| thing[i] <= 127)).collect();
        for (i, away) in edt(&bare, self.w, self.h).into_iter().enumerate() {
            if away > BLURRED && held.iter().all(|thing| thing[i] <= 127) {
                open[i] = 0.0;
            }
        }
        open
    }
}

/// The coverage `c` (0 to 255) had the model been surer by `by`, in its own scores.
fn surer(c: u8, by: f32) -> f32 {
    let (c, k) = (f32::from(c) / 255.0, by.exp());
    c * k / (c * k + 1.0 - c)
}

/// Whether an outline stays much the same when the model has to be surer.
fn steady(small: &[f32]) -> bool {
    let share = |by: f32| 1.0 / (1.0 + (-by).exp());
    let count = |least: f32| small.iter().filter(|c| **c > least).count() as f32;
    count(share(MARGIN)) > STEADY * count(share(-MARGIN))
}

/// The depth map at a size where picking spots is quick.
struct Copy {
    w: usize,
    h: usize,
    near: Vec<f32>,
}

impl Copy {
    fn of(near: &[f32], w: usize, h: usize) -> Copy {
        let zoom = (SIDE as f32 / w.max(h) as f32).min(1.0);
        let side = |n: usize| ((n as f32 * zoom).round() as usize).max(1);
        let mut copy = Copy { w: side(w), h: side(h), near: Vec::new() };
        let sane: Vec<f32> = near.iter().map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }).collect();
        copy.near = copy.shrink(&sane, w, h);
        copy
    }

    /// `values`, one per pixel of a `w` × `h` photo, averaged over each pixel of the copy.
    fn shrink(&self, values: &[f32], w: usize, h: usize) -> Vec<f32> {
        let span = |i: usize, n: usize, of: usize| (i * of / n, ((i + 1) * of / n).max(i * of / n + 1));
        (0..self.w * self.h)
            .map(|i| {
                let ((x0, x1), (y0, y1)) = (span(i % self.w, self.w, w), span(i / self.w, self.h, h));
                (y0..y1).flat_map(|y| &values[y * w + x0..y * w + x1]).sum::<f32>() / ((x1 - x0) * (y1 - y0)) as f32
            })
            .collect()
    }

    /// `piece` at the size of a `w` × `h` photo, with soft edges.
    fn grow(&self, piece: &[bool], w: usize, h: usize) -> Vec<u8> {
        let place = |v: usize, of: usize, n: usize| {
            let v = ((v as f32 + 0.5) * n as f32 / of as f32 - 0.5).clamp(0.0, (n - 1) as f32);
            (v as usize, (v as usize + 1).min(n - 1), v.fract())
        };
        let on = |x: usize, y: usize| if piece[y * self.w + x] { 255.0 } else { 0.0 };
        (0..w * h)
            .map(|i| {
                let ((x0, x1, tx), (y0, y1, ty)) = (place(i % w, w, self.w), place(i / w, h, self.h));
                let row = |y: usize| on(x0, y) * (1.0 - tx) + on(x1, y) * tx;
                (row(y0) * (1.0 - ty) + row(y1) * ty).round() as u8
            })
            .collect()
    }

    /// Calls `each` with every pixel within `reach` of the pixel `middle`.
    fn around(&self, middle: usize, reach: f32, mut each: impl FnMut(usize)) {
        let (x, y, r) = (middle % self.w, middle / self.w, reach as usize);
        for v in y.saturating_sub(r)..(y + r + 1).min(self.h) {
            for u in x.saturating_sub(r)..(x + r + 1).min(self.w) {
                if (u.abs_diff(x).pow(2) + v.abs_diff(y).pow(2)) as f32 <= reach * reach {
                    each(v * self.w + u);
                }
            }
        }
    }

    /// Where the depth map is more than `step` above the farthest pixel within `share` of the longer side.
    fn rises(&self, step: f32, share: f32) -> Vec<bool> {
        let reach = (share * self.w.max(self.h) as f32).round().max(BLURRED);
        (0..self.near.len())
            .map(|i| {
                let mut farthest = self.near[i];
                self.around(i, reach, |j| farthest = farthest.min(self.near[j]));
                self.near[i] - farthest > step
            })
            .collect()
    }

    /// The pixel of `places` farthest from its edge, and how far that is; `None` when all are close to it.
    fn roomiest(&self, places: &[bool]) -> Option<(usize, f32)> {
        let outside: Vec<bool> = places.iter().map(|p| !p).collect();
        let to_side = |v: usize, n: usize| v.min(n - 1 - v) as f32 + 1.0;
        let room = |(i, away): (usize, f32)| (i, away.min(to_side(i % self.w, self.w)).min(to_side(i / self.w, self.h)));
        edt(&outside, self.w, self.h).into_iter().enumerate().map(room).max_by(|a, b| a.1.total_cmp(&b.1)).filter(|(_, room)| *room >= ROOM)
    }

    /// Whether what is `inside` stands in front of what it touches. A sleeve is no nearer than the shirt beside
    /// it, so being level says nothing; where one side is clearly nearer, a thing that stands out mostly is.
    fn stands_out(&self, inside: &[bool]) -> bool {
        let outside: Vec<bool> = inside.iter().map(|i| !i).collect();
        let (within, beyond) = (edt(&outside, self.w, self.h), edt(inside, self.w, self.h));
        let (mut edge, mut nearer, mut farther) = (0u32, 0u32, 0u32);
        for i in (0..inside.len()).filter(|&i| inside[i] && within[i] < BLURRED) {
            // The closest pixels on both sides that are clear of the blur.
            let (mut here, mut there) = ((f32::MAX, 0.0), (f32::MAX, 0.0));
            self.around(i, 3.0 * BLURRED, |j| {
                let away = ((i % self.w).abs_diff(j % self.w).pow(2) + (i / self.w).abs_diff(j / self.w).pow(2)) as f32;
                if within[j] > BLURRED && away < here.0 {
                    here = (away, self.near[j]);
                }
                if beyond[j] > BLURRED && away < there.0 {
                    there = (away, self.near[j]);
                }
            });
            if here.0 < f32::MAX && there.0 < f32::MAX {
                edge += 1;
                nearer += u32::from(here.1 - there.1 > NEARER);
                farther += u32::from(there.1 - here.1 > NEARER);
            }
        }
        edge > 0 && nearer as f32 >= ENOUGH * edge as f32 && nearer as f32 >= MOSTLY * (nearer + farther) as f32
    }

    /// The pieces that clearly rise and that nothing `covered` yet, without the slivers along outlines.
    fn left_over(&self, covered: &[bool]) -> Vec<Vec<bool>> {
        let rest: Vec<bool> = self.rises(LEFT_OVER, REACH).iter().zip(covered).map(|(rises, covered)| *rises && !covered).collect();
        let outside: Vec<bool> = rest.iter().map(|r| !r).collect();
        let mut kept = vec![false; rest.len()];
        for (i, _) in edt(&outside, self.w, self.h).into_iter().enumerate().filter(|(_, away)| *away >= BLURRED) {
            self.around(i, ROOM, |j| kept[j] = true);
        }
        let (labels, sizes) = components(&kept, self.w, self.h);
        (1..sizes.len()).filter(|&n| sizes[n] >= PIECE).map(|n| labels.iter().map(|&l| l as usize == n).collect()).collect()
    }
}

#[cfg(test)]
#[path = "in_front_tests.rs"]
mod tests;
