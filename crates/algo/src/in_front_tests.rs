//! Things in front: what stands out is found with few questions, what lies flat is not, and paint stays behind
//! it or on it, depending on where it starts.

use std::convert::Infallible;

use super::InFront;

const W: usize = 300;
const H: usize = 200;

/// A box in front of a wall, on a floor that comes nearer towards the bottom.
fn scene() -> (Vec<f32>, impl Fn(usize) -> bool) {
    let in_box = |i: usize| (100..180).contains(&(i % W)) && (40..150).contains(&(i / W));
    let floor = |i: usize| 0.1 + 0.3 * ((i / W) as f32 / H as f32);
    ((0..W * H).map(|i| if in_box(i) { 0.8 } else { floor(i) }).collect(), in_box)
}

fn cover(inside: impl Fn(usize) -> bool) -> Vec<f32> {
    (0..W * H).map(|i| if inside(i) { 1.0 } else { 0.0 }).collect()
}

fn at(open: &[f32], x: usize, y: usize) -> f32 {
    open[y * W + x]
}

#[test]
fn paint_stays_behind_a_thing_or_on_it() {
    let (near, in_box) = scene();
    let mut asked = 0;
    let found = InFront::find(&near, W, H, |x, y| {
        asked += 1;
        let on_box = in_box((y * H as f32) as usize * W + (x * W as f32) as usize);
        Ok::<_, Infallible>(cover(|i| in_box(i) == on_box))
    });
    let found = found.unwrap().unwrap();
    assert_eq!((found.count(), asked), (1, 1), "one question is enough for one thing");
    let behind = found.open(20, 100);
    assert!(at(&behind, 250, 100) > 0.9 && at(&behind, 140, 100) < 0.1, "from the wall, it goes on past the box");
    let on = found.open(140, 100);
    assert!(at(&on, 110, 100) > 0.9 && at(&on, 20, 100) < 0.1, "from the box, it stays there");
}

#[test]
fn a_floor_is_not_in_front() {
    let near: Vec<f32> = (0..W * H).map(|i| (i / W) as f32 / H as f32).collect();
    let found = InFront::find(&near, W, H, |_, _| Ok::<_, Infallible>(cover(|i| i / W > H / 2)));
    assert_eq!(found.unwrap().unwrap().count(), 0);
}

#[test]
fn a_thing_the_model_cannot_outline_comes_from_the_depth_map() {
    let (near, _) = scene();
    let found = InFront::find(&near, W, H, |_, _| Ok::<_, Infallible>(cover(|_| false))).unwrap().unwrap();
    let behind = found.open(20, 100);
    assert!(at(&behind, 104, 100) < 0.1, "the edge of the box is kept free");
    assert!(at(&behind, 60, 100) > 0.9, "the wall is not");
}

#[test]
fn junk_is_refused_or_ignored_and_an_error_is_passed_on() {
    let none = |_: f32, _: f32| Ok::<_, Infallible>(Vec::new());
    assert_eq!(InFront::find(&[0.5; 6], 3, 3, none), Ok(None), "not one depth per pixel");
    assert_eq!(InFront::find(&[], 0, 0, none), Ok(None));
    let odd = [f32::NAN, f32::INFINITY, -1.0, 2.0, 0.5, 0.0];
    assert!(InFront::find(&odd, 3, 2, none).unwrap().is_some_and(|found| found.open(9, 9).iter().all(|v| (0.0..=1.0).contains(v))));
    let (near, _) = scene();
    assert_eq!(InFront::find(&near, W, H, |_, _| Err::<Vec<f32>, _>("no model")), Err("no model"));
}
