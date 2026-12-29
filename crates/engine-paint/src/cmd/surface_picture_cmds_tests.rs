//! `layer.layOnSurface`: on a flat wall the picture stays as it is, on a tilted one it gets smaller farther away,
//! ink stays on the piece it is put on and lets the skin through, and photo and picture never change.

use std::sync::Arc;

use photocraft_color::BlendMode;
use photocraft_doc::{Layer, LayerContent};
use photocraft_geom::Rect;
use photocraft_raster::Surface;
use serde_json::{Value, json};

use super::{LAY_ON_SURFACE, lay_with};
use crate::photo_surfaces::PhotoSurfaces;
use crate::{Result, Session};

const SIZE: Rect = Rect { x0: 0, y0: 0, x1: 240, y1: 160 };
const PICTURE: Rect = Rect { x0: 90, y0: 50, x1: 150, y1: 110 };
const SKIN: [f32; 4] = [0.8, 0.6, 0.5, 1.0];

/// A photo in one colour with a dark square on a layer above it.
fn photo_and_picture() -> Session {
    let mut s = crate::session();
    s.execute("file.new", json!({"width": SIZE.width(), "height": SIZE.height(), "depth": 8})).unwrap();
    s.edit("photo", |doc, active| {
        let fill = |surface: &mut Surface, area: Rect, colour: [f32; 4]| surface.write_region(area, &colour.repeat((area.width() * area.height()) as usize));
        let id = doc.layers[0].id;
        fill(doc.layer_mut(id).unwrap().surface_mut().unwrap(), SIZE, SKIN);
        let mut picture = Surface::new(doc.pixel_format());
        fill(&mut picture, PICTURE, [0.1, 0.1, 0.1, 1.0]);
        *active = Some(doc.insert_above(Some(id), Layer::new("Swallow", LayerContent::Raster(picture))));
        Ok(())
    })
    .unwrap();
    s
}

/// Lays the picture on a scene with the depth `near`, which goes from 0 at the left to 1 at the right. The one piece
/// at the picture's middle is what is left of `sleeve`.
fn lay(s: &mut Session, near: impl Fn(f32) -> f32, sleeve: Option<f32>, p: Value) -> Result<Value> {
    let place = |i: usize, w: usize| (i % w) as f32 / w as f32;
    lay_with(
        s,
        &p,
        |_, surface, canvas, shape| PhotoSurfaces::new(surface, canvas, shape, |_, w, h, _| Ok((0..w * h).map(|i| near(place(i, w))).collect())).map(Arc::new),
        |on, _, _| {
            let (w, h) = on.size;
            sleeve.map(|sleeve| (0..w * h).map(|i| if place(i, w) < sleeve { 1.0 } else { 0.0 }).collect()).ok_or_else(|| "no model".into())
        },
    )
}

fn pixels(surface: &Surface, r: Rect) -> Vec<[f32; 4]> {
    let mut px = vec![[0.0; 4]; (r.width() * r.height()) as usize];
    surface.read_rgba_into(r, &mut px);
    px
}

fn result(s: &Session) -> &Layer {
    let d = s.active().unwrap();
    d.doc.layer(d.active_layer.unwrap()).unwrap()
}

/// How much of `r` the result covers, in whole pixels.
fn covered(s: &Session, r: Rect) -> f32 {
    pixels(result(s).surface().unwrap(), r).iter().map(|p| p[3]).sum()
}

#[test]
fn on_a_flat_wall_the_picture_stays_as_it_is() {
    let mut s = photo_and_picture();
    let before: Vec<_> = s.active().unwrap().doc.layers.iter().map(|l| pixels(l.surface().unwrap(), SIZE)).collect();
    lay(&mut s, |_| 0.5, None, json!({"shadows": false})).unwrap();
    let whole = (PICTURE.width() * PICTURE.height()) as f32;
    assert!((covered(&s, SIZE) / whole - 1.0).abs() < 0.03, "{} of {whole}", covered(&s, SIZE));
    let inside = Rect::new(PICTURE.x0 + 2, PICTURE.y0 + 2, PICTURE.x1 - 2, PICTURE.y1 - 2);
    assert!(pixels(result(&s).surface().unwrap(), inside).iter().all(|p| (p[0] - 0.1).abs() < 0.01 && p[3] > 0.99));

    let layers = &s.active().unwrap().doc.layers;
    assert_eq!(layers.iter().map(|l| l.visible).collect::<Vec<_>>(), [true, false, true], "the picture is hidden");
    assert!(layers.iter().zip(&before).all(|(l, before)| pixels(l.surface().unwrap(), SIZE) == *before));
}

#[test]
fn it_is_smaller_where_the_wall_is_farther_away() {
    let mut s = photo_and_picture();
    lay(&mut s, |x| x, None, json!({})).unwrap();
    let column = |x| covered(&s, Rect::new(x, 0, x + 4, SIZE.y1));
    assert!(column(105) < 0.95 * column(135), "{} on the far side, {} on the near one", column(105), column(135));
}

#[test]
fn it_can_be_moved_scaled_and_turned() {
    let mut s = photo_and_picture();
    lay(&mut s, |_| 0.5, None, json!({"at": [40, 80], "horizontal": 20, "scale": 50, "turn": 45})).unwrap();
    let area = result(&s).surface().unwrap().content_bounds();
    let (wide, middle) = (area.width() as f32, (area.x0 + area.x1) / 2);
    assert!((middle - 60).abs() <= 2 && (wide / (30.0 * std::f32::consts::SQRT_2) - 1.0).abs() < 0.15, "{area:?}");
}

#[test]
fn ink_stays_on_its_piece_and_lets_the_skin_through() {
    let mut s = photo_and_picture();
    let answer = lay(&mut s, |_| 0.5, Some(0.55), json!({"ink": true})).unwrap();
    assert!(answer.get("notBehind").is_none());
    assert_eq!(result(&s).blend, BlendMode::Multiply);
    assert_eq!(covered(&s, Rect::new(136, 0, SIZE.x1, SIZE.y1)), 0.0, "nothing on the sleeve");
    let ink = pixels(result(&s).surface().unwrap(), Rect::new(110, 80, 111, 81))[0];
    let seen = [0, 1, 2].map(|k| ink[k] * SKIN[k]);
    assert!(seen[0] < 0.5 * SKIN[0] && seen[0] > 0.1, "dark, with some skin in it: {seen:?}");
    assert!(seen[0] > seen[2], "and still the colour of skin: {seen:?}");
}

#[test]
fn not_knowing_what_is_in_front_is_said() {
    let answer = lay(&mut photo_and_picture(), |_| 0.5, None, json!({"ink": true})).unwrap();
    assert!(answer["notBehind"].is_string());
}

#[test]
fn what_cannot_be_laid_is_refused_and_leaves_no_layer() {
    let mut s = photo_and_picture();
    let photo = s.active().unwrap().doc.layers[0].id.0;
    for p in
        [json!({"layer": photo}), json!({"at": [-50, 20]}), json!({"horizontal": 900}), json!({"at": "here"}), json!({"scale": 0}), json!({"turn": "left"})]
    {
        assert!(lay(&mut s, |_| 0.5, None, p.clone()).is_err(), "{p}");
    }
    assert_eq!(s.active().unwrap().doc.layers.len(), 2);
}

#[test]
fn it_needs_a_picture_above_the_photo() {
    let mut s = photo_and_picture();
    assert!(s.is_enabled(LAY_ON_SURFACE));
    s.edit("photo", |doc, active| {
        *active = Some(doc.layers[0].id);
        Ok(())
    })
    .unwrap();
    assert!(!s.is_enabled(LAY_ON_SURFACE));
}
