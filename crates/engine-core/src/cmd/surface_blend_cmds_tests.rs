//! Filter › Distort › Blend Into Surface: a layer takes the shadows of the image under it, an
//! empty layer is reported and left alone, and a layer with nothing under it or a smart object is
//! refused.

use photocraft_doc::LayerId;
use photocraft_geom::Rect;
use photocraft_raster::Surface;
use serde_json::json;

use super::BLEND_INTO_SURFACE;
use crate::Session;

const W: i32 = 96;
const H: i32 = 64;

fn paint(s: &mut Session, id: LayerId, px: impl Fn(i32, i32) -> [f32; 4]) {
    s.edit("paint", |doc, _| {
        let surface = doc.layer_mut(id).unwrap().surface_mut().unwrap();
        let data: Vec<f32> = (0..H).flat_map(|y| (0..W).map(move |x| (x, y))).flat_map(|(x, y)| px(x, y)).collect();
        surface.write_region(Rect::new(0, 0, W, H), &data);
        Ok(())
    })
    .unwrap();
}

/// A light photo layer whose right half is in shadow, and above it a layer holding an orange bar
/// (`bar: false` leaves the upper layer empty). The upper layer is active.
fn scene(bar: bool) -> Session {
    let mut s = crate::session();
    s.execute("file.new", json!({"width": W, "height": H, "depth": 8})).unwrap();
    s.execute("layer.new.layer", json!({"name": "Photo"})).unwrap();
    let photo = s.active().unwrap().active_layer.unwrap();
    paint(&mut s, photo, |x, _| if x >= W / 2 { [0.25, 0.25, 0.25, 1.0] } else { [0.7, 0.7, 0.7, 1.0] });
    s.execute("layer.new.layer", json!({"name": "Text"})).unwrap();
    let text = s.active().unwrap().active_layer.unwrap();
    paint(&mut s, text, |x, y| if bar && (24..40).contains(&y) && (8..88).contains(&x) { [0.9, 0.5, 0.2, 1.0] } else { [0.0; 4] });
    s
}

fn active_surface(s: &Session) -> Surface {
    let d = s.active().unwrap();
    d.doc.layer(d.active_layer.unwrap()).unwrap().surface().unwrap().clone()
}

fn pixels(surface: &Surface) -> Vec<[f32; 4]> {
    let mut v = vec![[0.0; 4]; (W * H) as usize];
    surface.read_rgba_into(Rect::new(0, 0, W, H), &mut v);
    v
}

/// Mean red of the bar's middle rows over columns `xs`.
fn mean_red(px: &[[f32; 4]], xs: std::ops::Range<i32>) -> f32 {
    let v: Vec<f32> = (28..36).flat_map(|y| xs.clone().map(move |x| px[(y * W + x) as usize][0])).collect();
    v.iter().sum::<f32>() / v.len() as f32
}

#[test]
fn the_layer_takes_the_shadow_of_the_image_under_it() {
    let mut s = scene(true);
    let result = s.execute(BLEND_INTO_SURFACE, json!({"warp": 0})).unwrap();
    assert_eq!(result["changed"], true);
    let px = pixels(&active_surface(&s));
    let (lit, shaded) = (mean_red(&px, 12..40), mean_red(&px, 56..84));
    assert!(shaded < lit - 0.1, "the bar is darker over the shadow ({lit} vs {shaded})");
}

#[test]
fn an_empty_layer_is_reported_and_left_unchanged() {
    let mut s = scene(false);
    let before = pixels(&active_surface(&s));
    let result = s.execute(BLEND_INTO_SURFACE, json!({})).unwrap();
    assert_eq!(result["changed"], false);
    assert_eq!(pixels(&active_surface(&s)), before);
}

#[test]
fn a_layer_with_nothing_under_it_and_a_smart_object_are_refused() {
    let mut s = scene(true);
    let bottom = s.active().unwrap().doc.walk()[0].2.id;
    assert!(s.execute(BLEND_INTO_SURFACE, json!({"layer": bottom.0})).is_err(), "the bottom layer has no surface");

    let mut s = scene(true);
    s.execute("layer.smartObjects.convertToSmartObject", json!({})).unwrap();
    assert!(s.execute(BLEND_INTO_SURFACE, json!({})).is_err(), "a smart object can't see the layers under it");
}
