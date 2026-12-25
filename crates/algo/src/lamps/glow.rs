//! The lamps themselves, for lamps that stand in the picture: the bulb and the glow around it, which
//! nearer things hide, and the bright outline a lamp behind a thing gives it.
//!
//! This is light added to the picture, unlike [`super::Light`], which only multiplies what is there.

use photocraft_geom::Rect;

use super::{FOCAL, Lamp, Scene, brightness, dot, radius, roll_off, sub, to_linear, unit};
use crate::matting::box_mean;
use crate::photo_util::{bilinear, linear_to_srgb, par_rows};

/// The bulb's radius in scene units, and how near the camera it stops growing.
const BULB: f32 = 0.011;
const NEAREST: f32 = 0.6;
/// How bright the bulb is, in linear light, and how white its middle is.
const BULB_LEVEL: f32 = 6.0;
const WHITE: f32 = 0.6;
/// The part of the bulb's radius over which its edge fades.
const SOFT: f32 = 0.5;
/// The glow around the bulb: how bright, and how many bulb radii it takes to fade. A tight one and a wide one.
const HALO: [(f32, f32); 2] = [(2.0, 2.0), (0.3, 11.0)];
/// Radii of the bright outline as fractions of the longer side, and how strong each is: a thin line and
/// a soft one inside it.
const OUTLINE: [(f32, f32); 2] = [(0.0025, 1.0), (0.01, 0.3)];
/// How much farther, as a share of its distance, what is behind a thing must be for a full outline.
const STEP: f32 = 0.06;
/// How far a lamp's light on outlines reaches, in scene units, and the most it is.
const REACH: f32 = 0.6;
const OUTLINE_MOST: f32 = 2.5;
/// How bright an outline is, and the part of it that is shine, which doesn't take the surface's colour.
const OUTLINE_LEVEL: f32 = 1.3;
const SHINE: f32 = 0.12;

/// Some lamps as they look in the photo, as light added to its pixels.
#[derive(Clone, Debug)]
pub struct Glow {
    w: usize,
    h: usize,
    lamps: Vec<Seen>,
}

/// One lamp as the camera sees it.
#[derive(Clone, Debug)]
struct Seen {
    /// Its place as fractions of the photo's width and height, and the bulb's radius as a fraction of
    /// the longer side.
    at: [f32; 2],
    bulb: f32,
    color: [f32; 3],
    power: f32,
    /// For each pixel of the scene, the straight-line fit against the photo's brightness of how much
    /// of it is nearer than the lamp, and the light on its outline.
    map: Vec<[f32; 3]>,
}

impl Scene {
    /// How `lamps` themselves look in the photo.
    #[must_use]
    pub fn glow(&self, lamps: &[Lamp]) -> Glow {
        let edges = self.edges();
        let lamps = lamps.iter().filter(|l| l.power > 0.0 && l.x.is_finite() && l.y.is_finite()).map(|l| self.seen_by_camera(l, &edges)).collect();
        Glow { w: self.w, h: self.h, lamps }
    }

    /// For each pixel, how much it is on the outline of a thing with something farther beside it, and
    /// the direction of that, right and down.
    fn edges(&self) -> Vec<[f32; 3]> {
        let (w, h) = (self.w, self.h);
        let z: Vec<f32> = self.place.iter().map(|p| p[2]).collect();
        // Beside something farther, the mean distance around a pixel is more than its own.
        let around = OUTLINE.map(|(part, _)| box_mean(&z, w, h, radius(part, w, h)));
        let wide = &around[1];
        let mut out = vec![[0.0; 3]; w * h];
        par_rows(&mut out, w, 1, |y, row| {
            for (x, o) in row.iter_mut().enumerate() {
                let i = y * w + x;
                let on: f32 = around.iter().zip(OUTLINE).map(|(m, (_, part))| part * ((m[i] - z[i]) / (STEP * z[i])).clamp(0.0, 1.0)).sum();
                let right = wide[y * w + (x + 1).min(w - 1)] - wide[y * w + x.saturating_sub(1)];
                let down = wide[(y + 1).min(h - 1) * w + x] - wide[y.saturating_sub(1) * w + x];
                let out = unit([right, down, 0.0]);
                *o = [on, out[0], out[1]];
            }
        });
        out
    }

    fn seen_by_camera(&self, lamp: &Lamp, edges: &[[f32; 3]]) -> Seen {
        let at = self.stand(lamp);
        let nearer: Vec<f32> = self.place.iter().map(|p| ((at[2] - p[2]) / (0.05 * p[2])).clamp(0.0, 1.0)).collect();
        let [slope, base] = self.fit(&nearer);
        let mut map = vec![[0.0; 3]; self.w * self.h];
        par_rows(&mut map, self.w, 1, |y, row| {
            for (x, m) in row.iter_mut().enumerate() {
                let i = y * self.w + x;
                let [on, right, down] = edges[i];
                let to = sub(at, self.place[i]);
                let toward = unit(to);
                let faces = ((right * toward[0] + down * toward[1]) * 0.75 + 0.45).clamp(0.0, 1.0).powf(1.5);
                let reach = REACH * REACH;
                let near = (reach / (dot(to, to) + 0.1 * reach)).min(OUTLINE_MOST);
                // Full when the lamp is well behind, and none when it is beside or in front.
                let behind = (to[2] / (0.3 * REACH)).clamp(0.0, 1.0);
                *m = [slope[i], base[i], on * faces * near * behind];
            }
        });
        let bulb = FOCAL * BULB / at[2].max(NEAREST);
        Seen { at: [lamp.x, lamp.y], bulb, color: lamp.color, power: lamp.power, map }
    }
}

impl Glow {
    /// Adds the lamps to the straight RGBA pixels `lit`, which cover `area` of a photo of `photo`
    /// pixels (width, height), sRGB-encoded unless `linear`. `was` is the same part of the photo
    /// before it was lit: the lamps go behind things along its edges. Alpha stays as it is.
    pub fn apply(&self, lit: &mut [[f32; 4]], was: &[[f32; 4]], area: Rect, photo: (u32, u32), linear: bool) {
        if !self.lamps.is_empty() {
            add_light(lit, was, area, photo, linear, |at, size, surface| self.light_at(at, size, surface));
        }
    }

    /// The light the lamps add at (`u`, `v`), fractions of the photo's `size`, where its colour is `surface`.
    fn light_at(&self, [u, v]: [f32; 2], size: (f32, f32), surface: [f32; 3]) -> [f32; 3] {
        let (x, y) = (u * self.w as f32 - 0.5, v * self.h as f32 - 0.5);
        let (bright, long) = (brightness(surface), size.0.max(size.1));
        let mut sum = [0.0; 3];
        for lamp in &self.lamps {
            let map = |c: usize| bilinear(lamp.map.as_flattened(), self.w, self.h, 3, c, x, y);
            // The fit is soft where the photo has little contrast.
            let nearer = ((map(0) * bright + map(1)) * 1.6 - 0.3).clamp(0.0, 1.0);
            let far = ((u - lamp.at[0]) * size.0).hypot((v - lamp.at[1]) * size.1) / long / lamp.bulb;
            let bulb = ((1.0 - far) / SOFT).clamp(0.0, 1.0) * BULB_LEVEL;
            let halo: f32 = HALO.iter().map(|(level, fade)| level * (-far / fade).exp()).sum();
            let outline = map(2) * nearer * OUTLINE_LEVEL;
            for (c, sum) in sum.iter_mut().enumerate() {
                let own = bulb * (WHITE + (1.0 - WHITE) * lamp.color[c]) + halo * lamp.color[c];
                *sum += lamp.power * (own * (1.0 - nearer) + outline * lamp.color[c] * (surface[c] + SHINE));
            }
        }
        sum
    }
}

/// Adds light to the straight RGBA pixels `lit`, as [`Glow::apply`] takes them with `was`. `light` gives
/// it for a place, as fractions of the photo's size, that size in pixels, and the photo's colour there.
pub(super) fn add_light(
    lit: &mut [[f32; 4]],
    was: &[[f32; 4]],
    area: Rect,
    photo: (u32, u32),
    linear: bool,
    light: impl Fn([f32; 2], (f32, f32), [f32; 3]) -> [f32; 3] + Sync,
) {
    let size = (photo.0.max(1) as f32, photo.1.max(1) as f32);
    let width = area.width() as usize;
    if lit.len() != was.len() {
        return;
    }
    par_rows(lit, width, 1, |row, line| {
        let v = ((area.y0 + row as i32) as f32 + 0.5) / size.1;
        for (col, (p, was)) in line.iter_mut().zip(&was[row * width..]).enumerate() {
            if !p.iter().chain(was).all(|v| v.is_finite()) {
                continue;
            }
            let u = ((area.x0 + col as i32) as f32 + 0.5) / size.0;
            let add = light([u, v], size, [was[0], was[1], was[2]].map(|v| to_linear(v, linear)));
            for (c, add) in add.into_iter().enumerate().filter(|(_, add)| *add > 0.0) {
                let now = to_linear(p[c], linear);
                let v = roll_off(now + add, now);
                p[c] = if linear { v } else { linear_to_srgb(v) };
            }
        }
    });
}

#[cfg(test)]
#[path = "glow_tests.rs"]
mod tests;
