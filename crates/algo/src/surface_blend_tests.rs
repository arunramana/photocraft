//! Blend Into Surface: a flat surface only dims the layer evenly, as printed ink, and leaves it
//! alone with shading off; shadows darken it only where they fall, also when it lies wholly in one,
//! yet a crease dims the ink well under the cloth and a highlight barely lifts dark ink, so the ink
//! stays solid; light ink still shows the lit side of a fold; a sharp fold's edge stays sharp in
//! the light, while a contrasty weave is not taken for light; folds bend it in place without
//! shearing it, the weave shows only with texture on, and an empty layer is reported.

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

/// A solid bar of `colour` across the middle (the "text"), transparent elsewhere.
fn bar_of(colour: [f32; 4]) -> Vec<[f32; 4]> {
    (0..W * H).map(|i| if (30..50).contains(&(i / W)) && (10..110).contains(&(i % W)) { colour } else { [0.0; 4] }).collect()
}

/// A mid-orange bar.
fn bar() -> Vec<[f32; 4]> {
    bar_of([0.9, 0.5, 0.2, 1.0])
}

fn blended_layer(mut px: Vec<[f32; 4]>, surf: &[[f32; 4]], settings: Settings) -> Vec<[f32; 4]> {
    assert!(blend(&mut px, &analyse(surf, W, H, W, false), settings, false));
    px
}

fn blended(surf: &[[f32; 4]], settings: Settings) -> Vec<[f32; 4]> {
    blended_layer(bar(), surf, settings)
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
fn a_flat_surface_only_dims_the_layer_evenly_and_shading_off_leaves_it_alone() {
    let flat = surface(|_, _| 0.3);
    assert!(max_difference(&blended(&flat, Settings { shading: 0.0, ..ALL }), &bar()) < 1e-3, "shading off: the colour is exact");
    let out = blended(&flat, ALL);
    let solid: Vec<[f32; 4]> = out.iter().filter(|p| p[3] > 0.0).copied().collect();
    let first = solid[0];
    assert!(solid.iter().all(|p| max_difference(&[*p], &[first]) < 1e-3), "every pixel of the layer is lit alike");
    let (was, now) = (bar()[35 * W + 50], first);
    assert!((0..3).all(|c| now[c] < was[c]), "printed ink is darker than its screen colour ({was:?} → {now:?})");
    let ratio = |p: [f32; 4]| srgb_to_linear(p[0]) / srgb_to_linear(p[1]);
    assert!((ratio(now) - ratio(was)).abs() < 0.01 * ratio(was), "and keeps its hue");
}

#[test]
fn a_layer_wholly_in_a_shadow_comes_out_darker_than_in_the_light() {
    // The whole bar (rows 30..50) inside a band of shadow, with lit cloth above and below it.
    let in_shadow = surface(|_, y| if (25..55).contains(&y) { 0.1 } else { 0.4 });
    let in_light = surface(|_, _| 0.4);
    let settings = Settings { warp: 0.0, texture: 0.0, ..ALL };
    let (dark, lit) = (mean_luma(&blended(&in_shadow, settings), 20..100), mean_luma(&blended(&in_light, settings), 20..100));
    assert!(dark < lit * 0.85, "the shadow darkens a layer that lies wholly in it ({lit} vs {dark})");
}

#[test]
fn the_ink_beside_a_sharp_fold_takes_the_light_of_its_own_side() {
    // A sharp edge between lit and shadowed cloth at x = 60, on a surface that is part of a large
    // photo, so the shading filter spans several pixels. With the weave off, the ink a few pixels
    // on the lit side of the edge must not dim towards the shadow: the edge stays sharp in the light.
    let step = surface(|x, _| if x >= 60 { 0.08 } else { 0.4 });
    let mut px = bar();
    assert!(blend(&mut px, &analyse(&step, W, H, 1200, false), Settings { warp: 0.0, texture: 0.0, ..ALL }, false));
    let (far, near) = (mean_luma(&px, 15..45), mean_luma(&px, 54..58));
    assert!(near > far * 0.95, "the ink next to the edge keeps its side's light ({far} vs {near})");
    assert!(mean_luma(&px, 62..66) < far * 0.85, "and just past it takes the shadow");
}

#[test]
fn a_shadow_darkens_the_layer_only_where_it_falls() {
    // A soft shadow over the right half of the bar.
    let shadowed = surface(|x, _| if x >= 60 { 0.08 } else { 0.4 });
    let out = blended(&shadowed, Settings { warp: 0.0, ..ALL });
    let (lit, dark) = (mean_luma(&out, 15..45), mean_luma(&out, 75..105));
    assert!(dark < lit * 0.85, "the shadowed half is darker ({lit} vs {dark})");
    let plain = mean_luma(&bar(), 15..45);
    assert!((lit - plain).abs() < plain * 0.25, "the lit half stays near its colour ({plain} vs {lit})");
}

#[test]
fn light_ink_shows_the_lit_side_of_a_fold() {
    // Three bands of light under a white bar: shadow, typical, lit.
    let bands = surface(|x, _| match x {
        0..45 => 0.15,
        45..75 => 0.3,
        _ => 0.45,
    });
    let out = blended_layer(bar_of([1.0; 4]), &bands, Settings { warp: 0.0, texture: 0.0, ..ALL });
    let (typical, lit) = (mean_luma(&out, 50..70), mean_luma(&out, 85..105));
    assert!(lit > typical + 0.05, "white ink is brighter where the fold catches the light ({typical} vs {lit})");
}

#[test]
fn ink_in_a_crease_dims_less_than_the_cloth_so_it_stays_solid() {
    // Deep shadow on the right half. Light ink that darkened as much as the cloth would read as a
    // hole showing the cloth, so the ink's step between the halves must be well under the cloth's.
    let crease = surface(|x, _| if x >= 60 { 0.08 } else { 0.4 });
    let out = blended_layer(bar_of([1.0; 4]), &crease, Settings { warp: 0.0, texture: 0.0, ..ALL });
    let step = |px: &[[f32; 4]]| mean_luma(px, 15..45) / mean_luma(px, 75..105) - 1.0;
    let (ink, cloth) = (step(&out), step(&crease));
    assert!(ink > 0.0, "the crease still darkens the ink ({ink})");
    assert!(ink < cloth * 0.5, "but by well under the cloth's own step ({ink} vs {cloth})");
}

#[test]
fn the_cloth_s_shine_does_not_wash_through_dark_ink() {
    // A bright highlight on the right half under dark ink: the ink may catch a little sheen, but
    // brightening as much as the cloth would make it look see-through.
    let shine = surface(|x, _| if x >= 60 { 0.6 } else { 0.3 });
    let out = blended_layer(bar_of([0.15, 0.15, 0.15, 1.0]), &shine, Settings { warp: 0.0, texture: 0.0, ..ALL });
    let rise = |px: &[[f32; 4]]| mean_luma(px, 75..105) - mean_luma(px, 15..45);
    let (ink, cloth) = (rise(&out), rise(&shine));
    assert!(ink < cloth * 0.2, "the highlight lifts the ink far less than the cloth ({ink} vs {cloth})");
}

#[test]
fn folds_bend_the_layer_without_shearing_it() {
    // Diagonal folds, which a push in both directions would turn into a sideways shear.
    let folds = surface(|x, y| 0.25 + 0.2 * ((x + y) as f32 * 0.15).sin());
    let out = blended(&folds, Settings { shading: 0.0, texture: 0.0, ..ALL });
    let inked = |x: usize| (0..H).any(|y| out[y * W + x][3] > 0.5);
    assert!((0..W).all(|x| inked(x) == (10..110).contains(&x)), "the bar keeps its columns: nothing moves sideways");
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
fn a_contrasty_weave_is_not_taken_for_light() {
    // Denim-like threads, dark and bright, on an even light, on a surface that is part of a large
    // photo. The bright threads are weave, not the brightest light, so the ink keeps the level it
    // gets on cloth of the same average brightness without threads.
    let threads = surface(|x, y| if (x / 2 + y / 2) % 2 == 0 { 0.6 } else { 0.05 });
    let even = surface(|_, _| 0.325);
    let settings = Settings { warp: 0.0, texture: 0.0, ..ALL };
    let at = |surf: &[[f32; 4]]| {
        let mut px = bar_of([1.0; 4]);
        assert!(blend(&mut px, &analyse(surf, W, H, 1200, false), settings, false));
        mean_luma(&px, 20..100)
    };
    let (woven, plain) = (at(&threads), at(&even));
    assert!(woven > plain * 0.85, "the threads don't dim the ink ({plain} vs {woven})");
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
    assert!(!blend(&mut px, &analyse(&surface(|_, _| 0.3), W, H, W, false), ALL, false));
    assert!(px.iter().all(|p| *p == [0.0; 4]));
}

/// The long side these depth tests treat the surface as part of, so the fold reach spans pixels.
const DEPTH_SCALE: usize = 600;

/// A grey surface of even brightness, measured with `depth` (one value per pixel, larger nearer).
fn even_with_depth(depth: impl Fn(usize, usize) -> f32) -> SurfaceMaps {
    let depth: Vec<f32> = (0..W * H).map(|i| depth(i % W, i / W)).collect();
    analyse(&surface(|_, _| 0.3), W, H, DEPTH_SCALE, false).with_depth(&depth)
}

/// The opacity of the bar across columns `cols`, averaged over its rows.
fn mean_alpha(px: &[[f32; 4]], cols: std::ops::Range<usize>) -> f32 {
    let v: Vec<f32> = (35..45).flat_map(|y| cols.clone().map(move |x| px[y * W + x][3])).collect();
    v.iter().sum::<f32>() / v.len() as f32
}

/// The opacity-weighted mean row of the layer in columns `cols`.
fn mean_row(px: &[[f32; 4]], cols: std::ops::Range<usize>) -> f32 {
    let (mut sy, mut sa) = (0.0, 0.0);
    for y in 0..H {
        for x in cols.clone() {
            sy += y as f32 * px[y * W + x][3];
            sa += px[y * W + x][3];
        }
    }
    sy / sa
}

#[test]
fn a_fold_over_the_layer_hides_the_ink_just_behind_its_edge() {
    // The left half is a fold lying over the right half, which is further away.
    let maps = even_with_depth(|x, _| if x < 60 { 1.0 } else { 0.0 });
    let mut px = bar();
    assert!(blend(&mut px, &maps, NONE, false));
    assert!(mean_alpha(&px, 61..63) < 0.2, "the ink tucked under the fold's edge is hidden");
    assert!(mean_alpha(&px, 50..56) > 0.95, "the ink on the front fold stays");
    assert!(mean_alpha(&px, 67..71) > 0.95, "only a thin strip behind the edge is hidden, so the letter reads as tucked, not cut");
    assert!(mean_alpha(&px, 95..105) > 0.95, "the ink far from the edge stays");
}

#[test]
fn a_slight_step_in_depth_hides_nothing() {
    // Nearest cloth at the top, furthest at the bottom, and across the bar only a slight step down
    // at x = 60 (a fifth of the depth range): a ripple, not a fold lying over the cloth behind it.
    let maps = even_with_depth(|x, y| match y {
        0..12 => 1.0,
        68.. => 0.0,
        _ if x < 60 => 0.6,
        _ => 0.4,
    });
    let mut px = bar();
    assert!(blend(&mut px, &maps, NONE, false));
    assert!(mean_alpha(&px, 60..66) > 0.95, "the ink past the slight step stays");
}

#[test]
fn depth_bends_the_layer_where_the_brightness_shows_no_fold() {
    // An even grey cloth with one broad ridge nearest in the middle: brightness alone sees no fold.
    let ridge = |x: usize, _| (x as f32 / (2 * W) as f32 * std::f32::consts::TAU).sin();
    let flat = blended(&surface(|_, _| 0.3), ALL);
    assert!((mean_row(&flat, 10..30) - mean_row(&flat, 50..70)).abs() < 0.1, "no fold without depth");
    let mut bent = bar();
    assert!(blend(&mut bent, &even_with_depth(ridge), ALL, false));
    assert!((mean_row(&bent, 10..30) - mean_row(&bent, 50..70)).abs() > 1.0, "the depth bends the layer at the ridge");
    assert!(mean_alpha(&bent, 10..110) > 0.5, "a gentle slope hides nothing");
}

#[test]
fn a_flat_or_mismatched_depth_changes_nothing() {
    let plain = analyse(&surface(|_, _| 0.3), W, H, DEPTH_SCALE, false);
    assert_eq!(plain.clone().with_depth(&vec![0.7; W * H]), plain);
    assert_eq!(plain.clone().with_depth(&[0.1, 0.9]), plain);
}
