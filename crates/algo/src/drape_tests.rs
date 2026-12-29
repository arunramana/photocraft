//! A tip on a surface: on a wall it is the round disc in perspective; around a tube and over a curtain
//! its edge lies one radius away along the surface; and it never folds over itself.

use super::*;

const W: usize = 400;
const H: usize = 300;
const FOCAL: f32 = 400.0;

/// A photo of a surface, from how far it is along each line of sight (u, v, 1).
fn seen(folds: f32, distance: impl Fn(f64, f64) -> f64) -> Drape {
    let sight = |i: usize, n: usize| (i as f64 + 0.5 - n as f64 / 2.0) / f64::from(FOCAL);
    let distance: Vec<f32> = (0..W * H).map(|i| distance(sight(i % W, W), sight(i / W, H)) as f32).collect();
    Drape::new(&distance, W, H, FOCAL, folds).unwrap()
}

/// A wall 5 away in the middle, turned to the side.
fn wall(turned: f64) -> Drape {
    seen(1.0, |u, _| 5.0 / (1.0 + turned.tan() * u))
}

/// An upright tube of radius 1 with its middle 5 away, in front of a wall.
fn tube() -> Drape {
    seen(1.0, |u, _| {
        let a = u * u + 1.0;
        let inside = 25.0 - a * 24.0;
        if inside > 0.0 { (5.0 - inside.sqrt()) / a } else { 7.0 }
    })
}

fn size(tip: &Tip, axis: usize) -> f64 {
    let along = || tip.edge().iter().map(|p| p[axis]);
    along().fold(f64::MIN, f64::max) - along().fold(f64::MAX, f64::min)
}

#[test]
fn on_a_wall_the_tip_is_the_round_disc_in_perspective() {
    for turned in [0.0, 0.8] {
        let (drape, radius) = (wall(turned), 0.5);
        let tip = drape.tip(200.0, 150.0, radius, 0.3, None).unwrap();
        for p in tip.edge() {
            // Where the line of sight through the edge meets the wall, measured from the tip's middle.
            let (u, v) = ((p[0] - 200.0) / 400.0, (p[1] - 150.0) / 400.0);
            let z = 5.0 / (1.0 + turned.tan() * u);
            let away = (u * z).hypot(v * z).hypot(z - 5.0);
            assert!((away - radius).abs() < 0.01 * radius, "{away} from the middle");
        }
    }
}

#[test]
fn the_same_tip_looks_smaller_farther_away() {
    let side = wall(0.8);
    let height = |x: f64| size(&side.tip(x, 150.0, 0.3, 0.0, None).unwrap(), 1);
    assert!(height(100.0) < height(200.0) && height(200.0) < height(300.0), "the wall's left side is farther away");
}

#[test]
fn the_tip_wraps_around_a_tube() {
    let (drape, radius) = (tube(), 0.9);
    let bent = drape.tip(200.0, 150.0, radius, 0.0, None).unwrap();
    // Walking 0.9 around a tube of radius 1 ends at an angle of 0.9, seen half this many pixels wide.
    let half = 400.0 * radius.sin() / (5.0 - radius.cos());
    assert!((size(&bent, 0) / 2.0 - half).abs() < 0.03 * half, "{} for {half}", size(&bent, 0) / 2.0);
    assert!((size(&bent, 1) / 2.0 - 400.0 * radius / 4.0).abs() < 0.03 * 90.0, "along the tube it is as long as it was");
}

#[test]
fn deeper_folds_bend_the_tip_more_and_ironed_out_ones_do_not() {
    let across = |folds: f32| {
        let curtain = seen(folds, |u, _| 5.0 + 0.05 * (std::f64::consts::TAU * u * 5.0 / 0.5).sin());
        size(&curtain.tip(200.0, 150.0, 0.6, 0.0, None).unwrap(), 0)
    };
    let (none, some, deep) = (across(0.0), across(1.0), across(2.0));
    assert!(deep < some - 1.0 && some < none - 1.0, "{none}, {some}, {deep}");
}

#[test]
fn the_tip_carries_on_straight_where_something_else_stands_in_the_way() {
    // A post in front of the wall, clear of the tip's middle but not of its edge.
    let post = seen(1.0, |u, _| if (0.075..0.1).contains(&u) { 2.0 } else { 5.0 });
    let tip = post.tip(120.0, 150.0, 0.3, 0.0, None).unwrap();
    let clear = wall(0.0).tip(120.0, 150.0, 0.3, 0.0, None).unwrap();
    let off = |a: &Tip, b: &Tip| a.edge().iter().zip(b.edge()).map(|(p, q)| (p[0] - q[0]).hypot(p[1] - q[1])).fold(0.0, f64::max);
    assert!(off(&tip, &clear) < 0.5);
}

#[test]
fn a_leaning_tip_faces_the_way_it_was_told() {
    let drape = wall(0.0);
    let tip = drape.tip(200.0, 150.0, 0.5, 0.0, Some([1.0, 0.0, -1.0])).unwrap();
    assert!(size(&tip, 0) < 0.8 * size(&tip, 1), "turned to the side, it looks narrow");
}

#[test]
fn the_tip_never_folds_over_itself_on_rough_ground() {
    let rough = seen(3.0, |u, v| 5.0 + 0.12 * (u * 90.0).sin() * (v * 70.0).cos() + 0.05 * (u * 40.0 + v * 130.0).sin());
    for x in (20..W).step_by(40) {
        let tip = rough.tip(x as f64, 150.0, 0.5, 0.0, None).unwrap();
        assert!(!crosses(tip.rings.last().unwrap()));
    }
}

#[test]
fn a_spot_inside_the_tip_lies_between_its_middle_and_its_edge() {
    let tip = tube().tip(200.0, 150.0, 0.6, 0.0, None).unwrap();
    assert_eq!(tip.at(0.0, 1.0), [200.0, 150.0]);
    let quarter = std::f64::consts::FRAC_PI_2;
    let (half, edge) = (tip.at(0.5, quarter), tip.at(1.0, quarter));
    assert!(edge[1] < half[1] && half[1] < 150.0, "a quarter turn from its right is its top");
}

#[test]
fn numbers_that_make_no_sense_give_no_tip_or_count_as_far_away() {
    assert!(Drape::new(&[1.0; 6], 3, 3, 1.0, 1.0).is_none(), "not one distance per pixel");
    assert!(Drape::new(&[0.0, f32::NAN, -1.0, f32::INFINITY], 2, 2, 1.0, 1.0).is_none(), "no distance at all");
    assert!(Drape::new(&[], 0, 0, 1.0, 1.0).is_none() && Drape::new(&[1.0], 1, 1, 0.0, 1.0).is_none());
    let drape = Drape::new(&[1.0, 2.0, f32::NAN, 2.0], 2, 2, 2.0, 1.0).unwrap();
    assert_eq!(drape, Drape::new(&[1.0, 2.0, 2.0, 2.0], 2, 2, 2.0, 1.0).unwrap());
    assert!(drape.tip(f64::NAN, 0.0, 1.0, 0.0, None).is_none() && drape.tip(0.0, 0.0, -1.0, 0.0, None).is_none());
    // Far outside the photo, and far larger than it: a tip with numbers in it all the same.
    for (x, radius) in [(-1e6, 1.0), (1e6, 1.0), (1.0, 1e9)] {
        assert!(drape.tip(x, 1.0, radius, 0.0, None).is_some_and(|tip| tip.edge().iter().flatten().all(|v| v.is_finite())));
    }
}

/// The same view with a post in front of columns `from` to `to`, blurred at its edges as in a depth map, and
/// which pixels still show the surface.
fn with_post(bare: &Drape, from: usize, to: usize) -> (Drape, Vec<bool>) {
    let near = |i: usize| {
        let out = (from as f64 - (i % W) as f64).max((i % W) as f64 - to as f64);
        1.0 / 3.0 + (2.0 / 3.0) * (out / 4.0).clamp(0.0, 1.0)
    };
    let distance: Vec<f32> = bare.distance.iter().enumerate().map(|(i, d)| (d * near(i)) as f32).collect();
    (Drape::new(&distance, W, H, FOCAL, 1.0).unwrap(), (0..W * H).map(|i| i % W < from || i % W > to).collect())
}

#[test]
fn a_tip_passes_behind_a_post_as_if_it_were_not_there() {
    for (bare, off_by) in [(wall(0.8), 0.5), (tube(), 3.0)] {
        let (covered, open) = with_post(&bare, 190, 215);
        let found = covered.uncovered(&open, 150.0, 150.0).unwrap();
        let off = |drape: &Drape, x: f64| {
            let (a, b) = (drape.tip(x, 150.0, 0.3, 0.0, None).unwrap(), bare.tip(x, 150.0, 0.3, 0.0, None).unwrap());
            a.edge().iter().zip(b.edge()).map(|(p, q)| (p[0] - q[0]).hypot(p[1] - q[1])).fold(0.0, f64::max)
        };
        for x in [160.0, 185.0, 200.0, 230.0] {
            assert!(off(&found, x) < off_by, "{} off at {x}", off(&found, x));
        }
        assert!(off(&covered, 200.0) > 10.0, "on the post itself the tip looks much smaller");
    }
}

#[test]
fn a_surface_with_nothing_in_front_or_nothing_in_sight_stays_as_it_is() {
    let bare = tube();
    assert_eq!(bare.uncovered(&vec![true; W * H], 200.0, 150.0).as_ref(), Some(&bare));
    assert_eq!(bare.uncovered(&vec![false; W * H], 200.0, 150.0).as_ref(), Some(&bare));
    assert!(bare.uncovered(&[true], 200.0, 150.0).is_none(), "not one value per pixel");
}

#[test]
fn a_shadow_darkens_paint_as_much_as_the_wall_and_other_things_do_not_count() {
    let (scene, _) = with_post(&wall(0.0), 300, 399);
    let surface = scene.flat_piece(100.0, 150.0);
    // The wall is grey with a shadow on its left fifth, and the post is bright white.
    let brightness: Vec<f32> = (0..W * H)
        .map(|i| {
            if i % W < 60 {
                0.1
            } else if i % W < 296 {
                0.4
            } else {
                1.0
            }
        })
        .collect();
    let light = light_on(&brightness, &surface);
    assert!((light[200] - 1.0).abs() < 1e-3, "the lit wall is fully lit, however bright the post is");
    assert!((light[20] - 0.25).abs() < 1e-3, "the shadow keeps its strength");
    let junk = light_on(&[f32::NAN, -1.0, f32::INFINITY, 0.0], &[true; 4]);
    assert!(junk.iter().all(|v| v.is_finite()));
}

/// A picture with the place on the tip as its colour, red from left to right and green from top to bottom.
fn placed(right: f64, down: f64) -> [f32; 4] {
    [(right as f32 + 1.0) / 2.0, (down as f32 + 1.0) / 2.0, 0.0, 1.0]
}

#[test]
fn a_picture_on_a_wall_that_faces_the_camera_stays_as_it_is() {
    // 0.5 at a distance of 5 is 40 pixels.
    let tip = wall(0.0).tip(200.0, 150.0, 0.5, 0.0, None).unwrap();
    let laid = tip.lay(placed, (W, H), 1.0, 0.0).unwrap();
    let [left, top, wide, _] = laid.area;
    for (i, p) in laid.px.iter().enumerate() {
        let (right, down) = (((left + i % wide) as f64 + 0.5 - 200.0) / 40.0, ((top + i / wide) as f64 + 0.5 - 150.0) / 40.0);
        if right.hypot(down) < 0.95 {
            let flat = placed(right, down);
            assert!((0..4).all(|k| (p[k] - flat[k]).abs() < 0.01), "{p:?} for {flat:?} at {right}, {down}");
        } else if right.hypot(down) > 1.1 {
            assert_eq!(p[3], 0.0);
        }
    }
}

#[test]
fn a_picture_on_a_tube_is_squeezed_towards_its_side() {
    let tip = tube().tip(200.0, 150.0, 0.9, 0.0, None).unwrap();
    let laid = tip.lay(placed, (W, H), 1.0, 0.0).unwrap();
    let row = (150 - laid.area[1]) * laid.area[2];
    let red = |x: usize| laid.px[row + x - laid.area[0]][0];
    let edge = tip.edge().iter().map(|p| p[0]).fold(f64::MIN, f64::max) as usize - 3;
    let (middle, side) = (red(205) - red(200), red(edge) - red(edge - 5));
    assert!(side > 1.3 * middle, "{side} in 5 pixels at the side, {middle} in the middle");
}

#[test]
fn a_picture_on_a_ball_has_no_holes_where_it_is_spread_out() {
    // A ball of radius 1 with its middle 3 away: its front is much nearer than its rim, where the picture ends.
    let ball = seen(1.0, |u, v| {
        let a = u * u + v * v + 1.0;
        let inside = 9.0 - a * 8.0;
        if inside > 0.0 { (3.0 - inside.sqrt()) / a } else { 5.0 }
    });
    let tip = ball.tip(200.0, 150.0, 1.4, 0.0, None).unwrap();
    let laid = tip.lay(|_, _| [1.0; 4], (W, H), 1.0, 0.0).unwrap();
    let nearest = tip.edge().iter().map(|p| (p[0] - 200.0).hypot(p[1] - 150.0)).fold(f64::MAX, f64::min);
    let [left, top, wide, _] = laid.area;
    let inside = |i: usize| ((left + i % wide) as f64 + 0.5 - 200.0).hypot((top + i / wide) as f64 + 0.5 - 150.0) < nearest - 3.0;
    let holes = laid.px.iter().enumerate().filter(|(i, p)| inside(*i) && p[3] < 0.99).count();
    assert!(nearest > 50.0 && holes == 0, "{holes} holes within {nearest} pixels");
}

#[test]
fn thin_lines_keep_their_strength() {
    // Lines one pixel wide, eight apart, on a wall that faces the camera, half a pixel off the photo's own pixels.
    let n = 80;
    let lines: Vec<[f32; 4]> = (0..n * n).map(|i| if i % n % 8 == 4 { [1.0; 4] } else { [0.0; 4] }).collect();
    let tip = wall(0.0).tip(200.0, 150.0, 0.5, 0.0, None).unwrap();
    let laid = tip.lay(|right, down| picture_at(&lines, (n, n), right * 40.0 + 40.0, down * 40.0 + 40.0), (W, H), 1.0, 0.0).unwrap();
    let row = &laid.px[(150 - laid.area[1]) * laid.area[2]..][..laid.area[2]];
    let strongest = row.iter().map(|p| p[3]).fold(0.0, f32::max);
    assert!(strongest > 0.8, "{strongest}");
}
