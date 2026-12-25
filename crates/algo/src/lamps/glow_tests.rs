//! A lamp in the picture is hidden by what is nearer than it, along the photo's edges, and puts a
//! bright outline on it. A lamp in front of things gives them none.

use super::*;

const W: usize = 320;
const H: usize = 200;
const AREA: Rect = Rect::new(0, 0, W as i32, H as i32);
const PHOTO: (u32, u32) = (W as u32, H as u32);

/// A lamp in the middle of the photo; the post is at height 0.07 and the wall at -0.21.
fn lamp(height: f32) -> Lamp {
    Lamp { x: 0.5, y: 0.5, height, color: [1.0, 0.2, 0.2], power: 1.0, size: 0.05 }
}

fn on_post(i: usize) -> bool {
    (130..190).contains(&(i % W))
}

/// A dark post in front of a lighter wall.
fn photo() -> Vec<[f32; 4]> {
    (0..W * H).map(|i| if on_post(i) { 0.2 } else { 0.4 }).map(|v| [v, v, v, 0.5]).collect()
}

/// What `lamp` adds to each pixel of the photo.
fn added(lamp: Lamp) -> Vec<f32> {
    let was = photo();
    let depth: Vec<f32> = (0..W * H).map(|i| if on_post(i) { 0.5 } else { 0.1 }).collect();
    let mut lit = was.clone();
    Scene::from_depth(&was, &depth, W, H, false).unwrap().glow(&[lamp]).apply(&mut lit, &was, AREA, PHOTO, false);
    assert!(lit.iter().zip(&was).all(|(a, b)| a[3] == b[3]), "alpha stays");
    lit.iter().zip(&was).map(|(a, b)| a[0] - b[0]).collect()
}

#[test]
fn a_post_hides_the_lamp_behind_it_but_not_one_in_front() {
    let middle = H / 2 * W + W / 2;
    let (front, behind) = (added(lamp(0.4)), added(lamp(-0.05)));
    assert!(front[middle] > 0.5, "{}", front[middle]);
    assert!(behind[middle] < 0.05, "{}", behind[middle]);
    // Its glow still shows beside the post, and ends at the post's edge.
    let row = H / 2 * W;
    assert!(behind[row + 195] > behind[row + 160] + 0.02, "{} {}", behind[row + 195], behind[row + 160]);
}

#[test]
fn only_a_lamp_behind_a_thing_outlines_it() {
    let row = H / 2 * W;
    // Just inside the post's edge against its middle, which are as near the lamp in front.
    let outline = |added: &[f32]| (185..189).map(|x| added[row + x]).fold(0.0, f32::max) - added[row + 172];
    let (front, behind) = (added(lamp(0.4)), added(lamp(-0.05)));
    assert!(outline(&behind) > 0.1, "{}", outline(&behind));
    assert!(outline(&front) <= 0.0, "{}", outline(&front));
}

#[test]
fn no_lamp_adds_nothing_and_hostile_ones_stay_finite() {
    let was = photo();
    let scene = Scene::from_depth(&was, &vec![0.5; W * H], W, H, false).unwrap();
    let mut lit = was.clone();
    scene.glow(&[Lamp { power: 0.0, ..lamp(0.4) }]).apply(&mut lit, &was, AREA, PHOTO, false);
    assert!(lit == was);
    for (x, height, power) in [(1e9, 1e9, 1e9), (f32::NAN, 0.5, 1.0), (0.5, f32::NAN, f32::NAN), (0.5, -1e9, 1.0)] {
        let mut lit = was.clone();
        scene.glow(&[Lamp { x, power, ..lamp(height) }]).apply(&mut lit, &was, AREA, PHOTO, false);
        assert!(lit.iter().flatten().all(|v| v.is_finite()), "{x} {height} {power}");
    }
}
