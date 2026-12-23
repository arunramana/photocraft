//! Folding a layer with the cloth: on flat cloth it stays exactly as it was; across a fold it narrows,
//! more so when the fold is set deeper, but is never cut; and it stays centred and upright. The depth
//! is measured on a reduced image, as it is for a large photo.

use super::*;

const W: usize = 160;
const H: usize = 100;
const AREA: Rect = Rect::new(0, 0, W as i32, H as i32);

/// A solid bar across the middle (the "text"), transparent elsewhere.
fn bar() -> Vec<[f32; 4]> {
    (0..W * H).map(|i| if (40..60).contains(&(i / W)) && (20..140).contains(&(i % W)) { [0.9, 0.5, 0.2, 1.0] } else { [0.0; 4] }).collect()
}

/// The cloth of a depth map of the image, measured at a quarter of its size.
fn cloth(depth: impl Fn(f32, f32) -> f32, fold_depth: f32) -> Cloth {
    let (w, h) = (W / 4, H / 4);
    let depth: Vec<f32> = (0..w * h).map(|i| depth((i % w) as f32 * 4.0 + 2.0, (i / w) as f32 * 4.0 + 2.0)).collect();
    Cloth::from_depth(&depth, w, h, W, fold_depth).unwrap()
}

/// A rounded ridge running up the middle of the image.
fn ridge(x: f32, _: f32) -> f32 {
    (-((x - 80.0) / 12.0).powi(2)).exp()
}

/// The columns the layer covers in its middle rows, from the first to the last.
fn span(px: &[[f32; 4]]) -> std::ops::Range<usize> {
    let inked: Vec<usize> = (0..W).filter(|x| px[50 * W + x][3] > 0.5).collect();
    inked[0]..inked[inked.len() - 1] + 1
}

/// The opacity-weighted centre of the layer in columns `cols`.
fn centroid(px: &[[f32; 4]], cols: std::ops::Range<usize>) -> (f32, f32) {
    let (mut sx, mut sy, mut sa) = (0.0, 0.0, 0.0);
    for (i, p) in px.iter().enumerate().filter(|(i, _)| cols.contains(&(i % W))) {
        sx += (i % W) as f32 * p[3];
        sy += (i / W) as f32 * p[3];
        sa += p[3];
    }
    (sx / sa, sy / sa)
}

#[test]
fn flat_cloth_leaves_the_layer_as_it_was() {
    let out = cloth(|_, _| 0.7, 0.6).fold(bar(), AREA);
    let off = out.iter().zip(bar()).map(|(p, q)| (p[3] - q[3]).abs()).fold(0.0, f32::max);
    // Averaging the samples in a pixel softens the bar's edge a little; it must not move.
    assert!(off < 0.3, "{off}");
    assert_eq!(span(&out), span(&bar()));
}

#[test]
fn a_fold_narrows_the_layer_without_cutting_it() {
    let (gentle, deep) = (cloth(ridge, 0.5).fold(bar(), AREA), cloth(ridge, 1.0).fold(bar(), AREA));
    let widths = [span(&bar()), span(&gentle), span(&deep)].map(|s| s.len());
    assert!(widths[0] > widths[1] && widths[1] > widths[2], "the deeper the fold, the narrower the print over it ({widths:?})");
    let whole = |px: &[[f32; 4]]| {
        let s = span(px);
        (s.start + 2..s.end - 2).all(|x| (45..55).all(|y| px[y * W + x][3] > 0.95))
    };
    assert!(whole(&deep), "the ink carries on through the fold");
}

#[test]
fn a_folded_layer_stays_centred_and_upright() {
    // Below the fold beside the bar's left end there is more cloth than above it, so on the flat sheet
    // the cloth under the bar lies turned.
    let layer: Vec<[f32; 4]> = bar().into_iter().enumerate().map(|(i, p)| if i % W < 60 { p } else { [0.0; 4] }).collect();
    let out = cloth(|x, y| ridge(x + 5.0, y) * y, 1.0).fold(layer.clone(), AREA);
    let ((x0, y0), (x1, y1)) = (centroid(&layer, 0..W), centroid(&out, 0..W));
    assert!((x1 - x0).abs() < 1.0 && (y1 - y0).abs() < 1.0, "({x0}, {y0}) became ({x1}, {y1})");
    let (left, right) = (centroid(&out, 25..35).1, centroid(&out, 45..55).1);
    assert!((left - right).abs() < 0.5, "the two ends stay level ({left} vs {right})");
}
