//! Unrolling a surface: a fold comes out at its true length along the cloth, whichever way it runs;
//! a cone, whose parts must turn to lie flat, keeps the true distances across it; and heights that
//! aren't numbers count as flat.

use super::*;

fn apart(sheet: &Sheet, a: [f32; 2], b: [f32; 2]) -> f32 {
    let (p, q) = (sheet.at(a[0], a[1]), sheet.at(b[0], b[1]));
    (p[0] - q[0]).hypot(p[1] - q[1])
}

fn surface(w: usize, h: usize, z: impl Fn(f32, f32) -> f32) -> Vec<f32> {
    (0..w * h).map(|i| z((i % w) as f32, (i / w) as f32)).collect()
}

#[test]
fn a_fold_unrolls_to_its_length_along_the_cloth_whichever_way_it_runs() {
    // A roll of radius 50 seen from above: 80 pixels across it are an arc of 2·50·asin(0.8).
    let (across, along) = (81, 41);
    let roll = |v: f32| (50.0f32.powi(2) - (v - 40.0).powi(2)).sqrt();
    let arc = 100.0 * 0.8f32.asin();
    let wide = unroll(&surface(across, along, |x, _| roll(x)), across, along).unwrap();
    assert!((apart(&wide, [0.0, 20.0], [80.0, 20.0]) - arc).abs() < 0.01 * arc, "across the fold the cloth is longer than it looks");
    assert!((apart(&wide, [40.0, 0.0], [40.0, 40.0]) - 40.0).abs() < 0.1, "along the fold it is as long as it looks");
    let tall = unroll(&surface(along, across, |_, y| roll(y)), along, across).unwrap();
    assert!((apart(&tall, [20.0, 0.0], [20.0, 80.0]) - arc).abs() < 0.01 * arc, "and the same with the fold on its side");
}

#[test]
fn a_cone_keeps_the_true_distance_across_it() {
    // The cone's tip lies outside the image, so its side unrolls without stretch into a sector,
    // but only if each part turns: by the slope s, an angle t around the tip shrinks to t / √(1 + s²).
    let slope = 1.0f32;
    let tip = [40.0f32, -20.0];
    let sheet = unroll(&surface(81, 61, |x, y| slope * (x - tip[0]).hypot(y - tip[1])), 81, 61).unwrap();
    let (radius, half) = (60.0f32, 0.6f32);
    let at = |t: f32| [tip[0] + radius * t.sin(), tip[1] + radius * t.cos()];
    let stretch = (1.0 + slope * slope).sqrt();
    let want = 2.0 * radius * stretch * (half / stretch).sin();
    let got = apart(&sheet, at(-half), at(half));
    assert!((got - want).abs() < 0.01 * want, "{got} for {want}");
}

#[test]
fn heights_that_are_not_numbers_count_as_flat_and_no_heights_give_no_sheet() {
    assert!(unroll(&[0.0; 6], 3, 3).is_none(), "not one height per pixel");
    assert!(unroll(&[0.0; 9], 1, 9).is_none(), "no squares to unroll");
    let speck = |v: f32| unroll(&surface(20, 20, |x, y| if x == 7.0 && y == 9.0 { v } else { 0.0 }), 20, 20);
    let flat = speck(0.0);
    assert!(flat.is_some() && speck(f32::NAN) == flat && speck(f32::INFINITY) == flat);
    // Far steeper than any surface: either answer is fine, but not a sheet with holes in it.
    assert!(speck(f32::MAX).is_none_or(|s| s.at(7.0, 9.0).iter().all(|v| v.is_finite())));
}
