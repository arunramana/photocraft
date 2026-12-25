//! Mist glows around a lamp, a thing in the lamp's light cuts a dark beam through it, and it lies
//! behind what is near and not in front of it.

use super::*;

const W: usize = 320;
const H: usize = 200;
const AREA: Rect = Rect::new(0, 0, W as i32, H as i32);
const PHOTO: (u32, u32) = (W as u32, H as u32);
/// The middle row, which the lamps stand in.
const ROW: usize = H / 2 * W;

/// A lamp behind the post, which is at height 0.07, and before the wall at -0.21.
fn lamp(x: f32) -> Lamp {
    Lamp { x, y: 0.5, height: -0.05, color: [1.0, 0.5, 0.2], power: 1.0, size: 0.05 }
}

/// Grey everywhere, so only depth tells the post from the wall.
fn photo() -> Vec<[f32; 4]> {
    vec![[0.3, 0.3, 0.3, 0.5]; W * H]
}

/// A wall, with a post at `post` in front of it.
fn scene(post: std::ops::Range<usize>) -> Scene {
    let depth: Vec<f32> = (0..W * H).map(|i| if post.contains(&(i % W)) { 0.5 } else { 0.1 }).collect();
    Scene::from_depth(&photo(), &depth, W, H, false).unwrap()
}

/// What mist lit by `lamp` adds to the red of each pixel.
fn added(scene: &Scene, lamp: Lamp, amount: f32) -> Vec<f32> {
    let was = photo();
    let mut lit = was.clone();
    scene.mist(&[lamp], amount).apply(&mut lit, &was, AREA, PHOTO, false);
    assert!(lit.iter().zip(&was).all(|(a, b)| a[3] == b[3]), "alpha stays");
    lit.iter().zip(&was).map(|(a, b)| a[0] - b[0]).collect()
}

#[test]
fn mist_glows_around_the_lamp_and_more_of_it_glows_more() {
    let scene = scene(0..0);
    let (thin, thick) = (added(&scene, lamp(0.5), 0.3), added(&scene, lamp(0.5), 1.0));
    let (near, far) = (ROW + 175, ROW + 300);
    assert!(thin[near] > thin[far] && thin[far] > 0.0, "{} {}", thin[near], thin[far]);
    assert!(thick[near] > thin[near] + 0.05 && thick[far] > thin[far], "{} {}", thick[near], thick[far]);
}

#[test]
fn a_post_in_the_light_cuts_a_dark_beam_through_the_mist() {
    // The lamp stands beside the post, level with it, so the post shades the air on its other side.
    let level = Lamp { height: 0.05, ..lamp(0.3) };
    let (open, cut) = (added(&scene(0..0), level, 0.4), added(&scene(140..160), level, 0.4));
    let (lit_side, dark_side) = (ROW + 60, ROW + 190);
    assert!(cut[dark_side] < 0.8 * open[dark_side], "{} against {}", cut[dark_side], open[dark_side]);
    assert!(cut[lit_side] > 0.9 * open[lit_side], "{} against {}", cut[lit_side], open[lit_side]);
}

#[test]
fn mist_around_a_lamp_behind_a_post_stays_behind_it() {
    let mist = added(&scene(130..190), lamp(0.5), 1.0);
    assert!(mist[ROW + 200] > 3.0 * mist[ROW + 160], "{} beside, {} on the post", mist[ROW + 200], mist[ROW + 160]);
}

#[test]
fn mist_never_goes_out_while_the_lamp_moves_past_a_post() {
    let scene = scene(130..190);
    let total = |x: f32| added(&scene, lamp(x), 1.0).iter().sum::<f32>();
    let frames: Vec<f32> = (0..=40).map(|i| total(0.2 + 0.015 * i as f32)).collect();
    for pair in frames.windows(2) {
        assert!(pair[1] > 0.7 * pair[0] && pair[0] > 0.7 * pair[1], "{frames:?}");
    }
}

#[test]
fn no_mist_adds_nothing_and_hostile_lamps_stay_finite() {
    let (scene, was) = (scene(130..190), photo());
    for (amount, power) in [(0.0, 1.0), (1.0, 0.0), (f32::NAN, 1.0), (-1.0, 1.0)] {
        let mut lit = was.clone();
        scene.mist(&[Lamp { power, ..lamp(0.4) }], amount).apply(&mut lit, &was, AREA, PHOTO, false);
        assert!(lit == was, "{amount} {power}");
    }
    for (x, height, power) in [(1e9, 1e9, 1e9), (f32::NAN, 0.5, 1.0), (0.5, f32::NAN, 1.0), (0.5, -1e9, 1.0), (0.5, 0.05, f32::INFINITY)] {
        let mut lit = was.clone();
        scene.mist(&[Lamp { height, power, ..lamp(x) }], 1.0).apply(&mut lit, &was, AREA, PHOTO, false);
        assert!(lit.iter().flatten().all(|v| v.is_finite()), "{x} {height} {power}");
    }
}
