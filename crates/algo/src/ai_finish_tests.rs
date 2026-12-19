//! AI finish: a model that only drifts the colours changes nothing, a texture the built-in result
//! already has is not doubled, the model's fine texture reaches the layer and nothing outside it,
//! an edge it draws a pixel off leaves no rim, and the outline check passes a colour drift but
//! fails a layer the model moved.

use super::*;

const W: usize = 96;
const H: usize = 64;

/// A white bar (the "text") across the middle, transparent elsewhere.
fn layer() -> Vec<[f32; 4]> {
    (0..W * H).map(|i| if (24..40).contains(&(i / W)) && (12..84).contains(&(i % W)) { [0.9, 0.9, 0.9, 1.0] } else { [0.0; 4] }).collect()
}

/// A blue cloth with a soft shadow down its left side.
fn cloth() -> Vec<[f32; 4]> {
    (0..W * H)
        .map(|i| {
            let shade = 0.6 + 0.4 * (i % W) as f32 / W as f32;
            [0.1 * shade, 0.55 * shade, 0.85 * shade, 1.0]
        })
        .collect()
}

/// `px` greyed and darkened, as a model drifts the colours.
fn drifted(px: &[[f32; 4]]) -> Vec<[f32; 4]> {
    px.iter()
        .map(|p| {
            let g = (p[0] + p[1] + p[2]) / 3.0;
            [0.8 * (0.5 * p[0] + 0.5 * g), 0.8 * (0.5 * p[1] + 0.5 * g), 0.8 * (0.5 * p[2] + 0.5 * g), 1.0]
        })
        .collect()
}

/// `px` with a fine one-pixel checker of `amount` added, as printed-ink texture.
fn textured(px: &[[f32; 4]], amount: f32) -> Vec<[f32; 4]> {
    px.iter()
        .enumerate()
        .map(|(i, p)| {
            let s = if (i % W + i / W).is_multiple_of(2) { amount } else { -amount };
            [p[0] + s, p[1] + s, p[2] + s, 1.0]
        })
        .collect()
}

/// How much neighbouring pixels of the layer's visible part differ, on average.
fn roughness(px: &[[f32; 4]]) -> f32 {
    let ink: Vec<usize> = (0..W * H - 1).filter(|&i| px[i][3] > 0.0 && px[i + 1][3] > 0.0 && i % W + 1 < W).collect();
    ink.iter().map(|&i| (px[i][1] - px[i + 1][1]).abs()).sum::<f32>() / ink.len() as f32
}

#[test]
fn a_model_that_only_drifts_the_colours_leaves_the_layer_as_it_was() {
    let (layer, below) = (layer(), cloth());
    let built = composite(&layer, &below);
    let mut finished = layer.clone();
    finish_layer(&mut finished, &built, &drifted(&built), W, H);
    // Away from the bar's edge, where blurring mixes in the cloth, the colour is the built-in one.
    let centre = 32 * W + 48;
    let moved = (0..3).map(|c| (finished[centre][c] - layer[centre][c]).abs()).fold(0.0f32, f32::max);
    let drift = (0..3).map(|c| (drifted(&built)[centre][c] - built[centre][c]).abs()).fold(0.0f32, f32::max);
    assert!(moved < 0.1 * drift, "the layer moved {moved}, the model drifted {drift}");
}

#[test]
fn an_answer_that_repeats_the_built_in_texture_does_not_double_it() {
    // The built-in result already has a fine texture in the ink, and the model hands it back.
    let layer: Vec<[f32; 4]> = textured(&layer(), 0.04).into_iter().zip(layer()).map(|(t, l)| if l[3] > 0.0 { t } else { l }).collect();
    let built = composite(&layer, &cloth());
    let mut finished = layer.clone();
    finish_layer(&mut finished, &built, &built, W, H);
    assert!(roughness(&finished) < 1.1 * roughness(&layer), "the texture stays as rough as it was");
}

#[test]
fn the_models_texture_reaches_the_layer_and_nothing_outside_it() {
    let (layer, below) = (layer(), cloth());
    let built = composite(&layer, &below);
    let mut finished = layer.clone();
    finish_layer(&mut finished, &built, &textured(&built, 0.05), W, H);
    assert!(roughness(&finished) > 4.0 * roughness(&layer).max(0.005), "the ink gained the model's texture");
    for (after, before) in finished.iter().zip(&layer) {
        assert_eq!(after[3], before[3], "alpha never changes");
        if before[3] == 0.0 {
            assert_eq!(after, before, "a transparent pixel stays as it was");
        }
    }
}

#[test]
fn an_edge_the_model_draws_a_pixel_off_leaves_no_rim_on_the_layer() {
    let (layer, below) = (layer(), cloth());
    let built = composite(&layer, &below);
    let nudged: Vec<[f32; 4]> = (0..W * H).map(|i| if i % W >= 1 { layer[i - 1] } else { [0.0; 4] }).collect();
    let ai = composite(&nudged, &below);
    let mut finished = layer.clone();
    finish_layer(&mut finished, &built, &ai, W, H);
    // The bar's left edge, where the model's edge sits a pixel to the right of the layer's.
    let edge = (24..40).flat_map(|y| (12..15).map(move |x| y * W + x));
    let darkest = edge.map(|i| layer[i][1] - finished[i][1]).fold(0.0f32, f32::max);
    assert!(darkest < 0.05, "the layer's edge darkened by {darkest}");
}

#[test]
fn the_outline_check_passes_a_colour_drift_and_fails_a_moved_layer() {
    let (layer, below) = (layer(), cloth());
    let built = composite(&layer, &below);
    assert!(edges_kept(&layer, &built, &built, W, H) >= KEEP, "the same picture keeps its outline");
    assert!(edges_kept(&layer, &built, &drifted(&built), W, H) >= KEEP, "a colour drift keeps the outline");
    let shifted: Vec<[f32; 4]> = (0..W * H).map(|i| if i % W >= 6 { layer[i - 6] } else { [0.0; 4] }).collect();
    let moved = composite(&shifted, &below);
    assert!(edges_kept(&layer, &built, &moved, W, H) < KEEP, "a layer the model moved by 6 px is caught");
}
