//! Blend Into Surface: a flat surface leaves the layer alone, shadows darken it only where they
//! fall, folds bend it in place, the weave shows only with texture on, and an empty layer is
//! reported.

use super::*;

const W: usize = 120;
const H: usize = 80;

const ALL: Settings = Settings { warp: 1.0, shading: 1.0, texture: 1.0 };
const NONE: Settings = Settings { warp: 0.0, shading: 0.0, texture: 0.0 };

/// An sRGB surface from a linear grey level per pixel.
fn surface(level: impl Fn(usize, usize) -> f32) -> Vec<[f32; 4]> {
    (0..W * H)
        .map(|i| {
            let v = linear_to_srgb(level(i % W, i / W));
            [v, v, v, 1.0]
        })
        .collect()
}

/// A solid mid-orange bar across the middle (the "text"), transparent elsewhere.
fn bar() -> Vec<[f32; 4]> {
    (0..W * H).map(|i| if (30..50).contains(&(i / W)) && (10..110).contains(&(i % W)) { [0.9, 0.5, 0.2, 1.0] } else { [0.0; 4] }).collect()
}

fn blended(surf: &[[f32; 4]], settings: Settings) -> Vec<[f32; 4]> {
    let mut px = bar();
    assert!(blend(&mut px, &analyse(surf, W, H, false), settings, false));
    px
}

fn mean_luma(px: &[[f32; 4]], cols: std::ops::Range<usize>) -> f32 {
    let v: Vec<f32> =
        (35..45).flat_map(|y| cols.clone().map(move |x| (x, y))).map(|(x, y)| luma([px[y * W + x][0], px[y * W + x][1], px[y * W + x][2]])).collect();
    v.iter().sum::<f32>() / v.len() as f32
}

/// The opacity-weighted centre of the layer.
fn centroid(px: &[[f32; 4]]) -> (f32, f32) {
    let (mut sx, mut sy, mut sa) = (0.0, 0.0, 0.0);
    for (i, p) in px.iter().enumerate() {
        sx += (i % W) as f32 * p[3];
        sy += (i / W) as f32 * p[3];
        sa += p[3];
    }
    (sx / sa, sy / sa)
}

fn max_difference(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    a.iter().zip(b).flat_map(|(p, q)| (0..4).map(move |c| (p[c] - q[c]).abs())).fold(0.0, f32::max)
}

#[test]
fn a_flat_surface_leaves_the_layer_unchanged() {
    let flat = surface(|_, _| 0.3);
    assert!(max_difference(&blended(&flat, ALL), &bar()) < 1e-3);
}

#[test]
fn a_shadow_darkens_the_layer_only_where_it_falls() {
    // A soft shadow over the right half of the bar.
    let shadowed = surface(|x, _| if x >= 60 { 0.08 } else { 0.4 });
    let out = blended(&shadowed, Settings { warp: 0.0, ..ALL });
    let (lit, dark) = (mean_luma(&out, 15..45), mean_luma(&out, 75..105));
    assert!(dark < lit * 0.6, "the shadowed half is darker ({lit} vs {dark})");
    let plain = mean_luma(&bar(), 15..45);
    assert!((lit - plain).abs() < plain * 0.25, "the lit half stays near its colour ({plain} vs {lit})");
}

#[test]
fn folds_bend_the_layer_but_keep_it_in_place() {
    // Diagonal folds: a sine of brightness.
    let folds = surface(|x, y| 0.25 + 0.2 * ((x + y) as f32 * 0.15).sin());
    let out = blended(&folds, Settings { shading: 0.0, texture: 0.0, ..ALL });
    let moved = out.iter().zip(bar()).filter(|(p, q)| (p[3] - q[3]).abs() > 0.5).count();
    assert!(moved > 50, "the edges of the bar move with the folds ({moved} px)");
    let ((x0, y0), (x1, y1)) = (centroid(&bar()), centroid(&out));
    assert!((x1 - x0).abs() < 1.5 && (y1 - y0).abs() < 1.5, "the bar stays centred ({x0},{y0} → {x1},{y1})");
}

#[test]
fn the_weave_shows_through_only_with_texture_on() {
    // A fine checker of threads on an even light.
    let weave = surface(|x, y| if (x / 2 + y / 2) % 2 == 0 { 0.35 } else { 0.2 });
    let spread = |px: &[[f32; 4]]| {
        let v: Vec<f32> = (35..45).flat_map(|y| (20..100).map(move |x| px[y * W + x][0])).collect();
        v.iter().cloned().fold(f32::MIN, f32::max) - v.iter().cloned().fold(f32::MAX, f32::min)
    };
    let (off, on) = (spread(&blended(&weave, NONE)), spread(&blended(&weave, Settings { warp: 0.0, shading: 0.0, texture: 1.0 })));
    assert!(off < 1e-3, "no texture: the ink stays even ({off})");
    assert!(on > 0.05, "texture on: the threads show ({on})");
}

#[test]
fn an_empty_layer_is_reported_and_left_alone() {
    let mut px = vec![[0.0; 4]; W * H];
    assert!(!blend(&mut px, &analyse(&surface(|_, _| 0.3), W, H, false), ALL, false));
    assert!(px.iter().all(|p| *p == [0.0; 4]));
}
