//! A model's relit picture lends the photo its light and nothing else: what it moved is lined up,
//! what it redrew is left out, and a picture of something else is refused.

use super::*;

const W: usize = 240;
const H: usize = 160;
const PHOTO: (u32, u32) = (W as u32, H as u32);
const AREA: Rect = Rect::new(0, 0, W as i32, H as i32);

/// A painted wall with something on it everywhere, so there are outlines to line up.
fn paint(x: f32, y: f32) -> f32 {
    let tile = ((x / 23.0).floor() * 7.0 + (y / 19.0).floor() * 13.0).sin();
    0.12 + 0.05 * tile + 0.02 * (x * 0.31 + y * 0.17).sin()
}

/// The wall under `light`, a gain of its linear light, with everything `by` pixels to the right.
fn wall(by: f32, light: impl Fn(f32) -> [f32; 3]) -> Vec<[f32; 4]> {
    (0..W * H)
        .map(|i| {
            let (x, y) = ((i % W) as f32, (i / W) as f32);
            let [r, g, b] = light(x - by).map(|l| linear_to_srgb(l * paint(x - by, y)));
            [r, g, b, 1.0]
        })
        .collect()
}

fn relit(photo: &[[f32; 4]], picture: &[[f32; 4]]) -> Vec<[f32; 4]> {
    let mut px = photo.to_vec();
    Relit::from_picture(photo, picture, W, H).unwrap().apply(&mut px, AREA, PHOTO, false);
    px
}

/// The largest difference between two pictures away from their borders, where a moved picture has
/// nothing to show.
fn apart_at_most(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    let inner = (0..W * H).filter(|i| (12..W - 12).contains(&(i % W)) && (12..H - 12).contains(&(i / W)));
    inner.flat_map(|i| (0..4).map(move |c| (a[i][c] - b[i][c]).abs())).fold(0.0, f32::max)
}

/// Warm light that grows to the right.
fn warm(x: f32) -> [f32; 3] {
    [0.6 + x / 120.0, 0.5 + x / 170.0, 0.4 + x / 300.0]
}

#[test]
fn a_photo_takes_the_light_of_its_relit_version() {
    let photo = wall(0.0, |_| [1.0; 3]);
    let lit = wall(0.0, warm);
    assert!(apart_at_most(&photo, &lit) > 0.15, "the light does change the photo");
    assert!(apart_at_most(&relit(&photo, &lit), &lit) < 0.02);
}

#[test]
fn the_photo_itself_changes_nothing() {
    let photo = wall(0.0, |_| [1.0; 3]);
    assert!(apart_at_most(&relit(&photo, &photo), &photo) < 0.002);
}

#[test]
fn a_picture_that_moved_lights_the_photo_where_its_things_are() {
    let photo = wall(0.0, |_| [1.0; 3]);
    let out = relit(&photo, &wall(4.0, warm));
    assert!(apart_at_most(&out, &wall(0.0, warm)) < 0.04);
}

#[test]
fn what_the_model_drew_is_left_out() {
    let photo = wall(0.0, |_| [1.0; 3]);
    let mut redrawn = wall(0.0, |_| [1.0; 3]);
    for (i, p) in redrawn.iter_mut().enumerate() {
        // Grain of its own, as strong as the photo's detail.
        let grain = 0.03 * ((i % W) as f32 * 12.9 + (i / W) as f32 * 78.2).sin();
        *p = [p[0] + grain, p[1] + grain, p[2] + grain, 1.0];
    }
    assert!(apart_at_most(&relit(&photo, &redrawn), &photo) < 0.01);
}

#[test]
fn light_ends_at_the_edge_of_a_new_shadow() {
    let photo = wall(0.0, |_| [1.0; 3]);
    let shade = |x: f32| if x < 120.0 { [0.25; 3] } else { [1.5; 3] };
    let (out, want) = (relit(&photo, &wall(0.0, shade)), wall(0.0, shade));
    for x in [114, 126] {
        let i = 80 * W + x;
        assert!((out[i][1] - want[i][1]).abs() < 0.03, "at {x}: {} for {}", out[i][1], want[i][1]);
    }
}

#[test]
fn a_larger_photo_takes_the_light_measured_on_a_small_copy() {
    let (photo, lit) = (wall(0.0, |_| [1.0; 3]), wall(0.0, warm));
    let light = Relit::from_picture(&photo, &lit, W, H).unwrap();
    let doubled = |px: &[[f32; 4]]| (0..4 * W * H).map(|i| px[(i / (2 * W) / 2) * W + i % (2 * W) / 2]).collect::<Vec<_>>();
    let (mut large, want) = (doubled(&photo), doubled(&lit));
    // In two halves, as a filter works through a photo.
    for (n, half) in large.as_chunks_mut::<{ 2 * W * H }>().0.iter_mut().enumerate() {
        let y = (n * H) as i32;
        light.apply(half, Rect::new(0, y, 2 * W as i32, y + H as i32), (2 * PHOTO.0, 2 * PHOTO.1), false);
    }
    let worst = large.iter().zip(&want).flat_map(|(a, b)| (0..4).map(move |c| (a[c] - b[c]).abs())).fold(0.0, f32::max);
    assert!(worst < 0.04, "{worst}");
}

/// The wall in a bright room.
fn bright(_: f32) -> [f32; 3] {
    [2.5; 3]
}

/// `px` with small white reflections 40 pixels apart.
fn with_dots(mut px: Vec<[f32; 4]>) -> (Vec<[f32; 4]>, Vec<usize>) {
    let dots: Vec<usize> = (0..W * H).filter(|i| (20..23).contains(&(i % W % 40)) && (20..23).contains(&(i / W % 40))).collect();
    for i in &dots {
        px[*i] = [0.8, 0.8, 0.8, 1.0];
    }
    (px, dots)
}

fn relit_without_dots(photo: &[[f32; 4]], picture: &[[f32; 4]]) -> Vec<[f32; 4]> {
    let mut px = photo.to_vec();
    Relit::without_dots(photo, picture, W, H).unwrap().apply(&mut px, AREA, PHOTO, false);
    px
}

#[test]
fn reflections_the_picture_left_out_go_when_asked_for() {
    let (photo, dots) = with_dots(wall(0.0, bright));
    let lit = wall(0.0, warm);
    let worst = apart_at_most(&relit_without_dots(&photo, &lit), &lit);
    assert!(worst < 0.04, "{worst}");
    let kept = relit(&photo, &lit);
    assert!(dots.iter().all(|i| kept[*i][0] > lit[*i][0] + 0.05), "and stay when not");
}

#[test]
fn bright_spots_the_picture_kept_stay() {
    let (photo, dots) = with_dots(wall(0.0, bright));
    let out = relit_without_dots(&photo, &photo);
    assert!(dots.iter().all(|i| out[*i][0] > 0.78));
    assert!(apart_at_most(&out, &photo) < 0.01);
}

#[test]
fn a_photo_with_no_reflections_is_lit_the_same_either_way() {
    let (photo, lit) = (wall(0.0, |_| [1.0; 3]), wall(0.0, warm));
    assert_eq!(relit_without_dots(&photo, &lit), relit(&photo, &lit));
}

/// `photo` in the light of `picture`, over `keep` of its own light.
fn relit_keeping(photo: &[[f32; 4]], picture: &[[f32; 4]], keep: f32) -> Vec<[f32; 4]> {
    let mut px = photo.to_vec();
    Relit::from_picture(photo, picture, W, H).unwrap().keeping(keep).apply(&mut px, AREA, PHOTO, false);
    px
}

#[test]
fn a_lamp_the_picture_switched_off_comes_back_with_the_photos_own_light() {
    // A lit lamp shade in the photo, as dim as the wall in the picture.
    let shade = |x: f32| if (100.0..130.0).contains(&x) { [5.0; 3] } else { [1.0; 3] };
    let (photo, picture) = (wall(0.0, shade), wall(0.0, |_| [0.5; 3]));
    // How much brighter the shade is than the wall beside it.
    let stands_out = |keep: f32| {
        let out = relit_keeping(&photo, &picture, keep);
        let mean = |x0: usize| (40..120).flat_map(|y| (x0..x0 + 20).map(move |x| y * W + x)).map(|i| out[i][1]).sum::<f32>() / 1600.0;
        mean(105) - mean(160)
    };
    let (none, some, more) = (stands_out(0.0), stands_out(0.3), stands_out(0.6));
    assert!(some > none + 0.1 && more > some + 0.05, "{none}, {some} and {more}");
}

#[test]
fn the_photos_own_light_only_adds_and_never_clips() {
    let photo = wall(0.0, |x| [1.0 + x / 60.0; 3]);
    let picture = wall(0.0, |x| [5.0 - x / 80.0, 4.0, 3.0]);
    let (none, all) = (relit(&photo, &picture), relit_keeping(&photo, &picture, 1.0));
    assert!(relit_keeping(&photo, &picture, 0.0) == none, "none of it changes nothing");
    for (n, a) in none.iter().zip(&all) {
        assert!((0..3).all(|c| a[c] >= n[c] && a[c] <= n[c].max(1.0)), "{n:?} became {a:?}");
    }
}

#[test]
fn transparency_and_what_is_not_a_number_stay() {
    let (photo, lit) = (wall(0.0, |_| [1.0; 3]), wall(0.0, warm));
    let mut px = photo.clone();
    px[500] = [0.3, 0.3, 0.3, 0.25];
    px[501] = [f32::NAN, 0.3, 0.3, 1.0];
    Relit::from_picture(&photo, &lit, W, H).unwrap().apply(&mut px, AREA, PHOTO, false);
    assert_eq!(px[500][3], 0.25);
    assert!(px[501][0].is_nan() && px[501][1] == 0.3);
}

#[test]
fn a_picture_of_something_else_or_of_another_size_is_refused() {
    let photo = wall(0.0, |_| [1.0; 3]);
    let other: Vec<[f32; 4]> = (0..W * H)
        .map(|i| {
            let v = 0.4 + 0.2 * ((i % W) as f32 * 0.09).sin() * ((i / W) as f32 * 0.21).cos();
            [v, v, v, 1.0]
        })
        .collect();
    assert!(Relit::from_picture(&photo, &other, W, H).is_none());
    assert!(Relit::from_picture(&photo, &photo[W..], W, H).is_none());
    assert!(Relit::from_picture(&photo, &photo, 0, 0).is_none());
}
