//! `paint.onSurfaces`: the paint gets smaller farther away, stays off what the selection leaves out and
//! takes the photo's shadows, the photo itself never changes, and an app with no depth model says so.

use std::sync::Arc;

use photocraft_algo::in_front::InFront;
use photocraft_geom::Rect;
use photocraft_raster::Surface;
use serde_json::{Value, json};

use super::{ON_SURFACES, SurfaceTip, paint_with};
use crate::photo_surfaces::PhotoSurfaces;
use crate::{Result, Session};

const SIZE: Rect = Rect { x0: 0, y0: 0, x1: 240, y1: 160 };

/// A grey photo, darker in its lower half.
fn photo() -> Session {
    let mut s = crate::session();
    s.execute("file.new", json!({"width": SIZE.width(), "height": SIZE.height(), "depth": 8})).unwrap();
    s.edit("photo", |doc, _| {
        let id = doc.layers[0].id;
        let surface = doc.layer_mut(id).unwrap().surface_mut().unwrap();
        for (rows, grey) in [(0..80, 0.8), (80..160, 0.4)] {
            let area = Rect::new(0, rows.start, SIZE.x1, rows.end);
            surface.write_region(area, &[grey, grey, grey, 1.0].repeat((area.width() * area.height()) as usize));
        }
        Ok(())
    })
    .unwrap();
    s
}

/// Paints on a scene with the depth `near`, which goes from 0 at the left to 1 at the right.
fn paint(s: &mut Session, near: impl Fn(f32) -> f32, p: Value) -> Result<Value> {
    paint_with(s, &p, |_, surface, canvas, shape| {
        PhotoSurfaces::new(surface, canvas, shape, |_, w, h, _| Ok((0..w * h).map(|i| near((i % w) as f32 / w as f32)).collect())).map(Arc::new)
    })
}

/// How much paint the new layer has in `r`, in whole pixels.
fn painted(s: &Session, r: Rect) -> f32 {
    pixels(paint_layer(s), r).iter().map(|p| p[3]).sum()
}

fn paint_layer(s: &Session) -> &Surface {
    let d = s.active().unwrap();
    d.doc.layer(d.active_layer.unwrap()).unwrap().surface().unwrap()
}

fn pixels(surface: &Surface, r: Rect) -> Vec<[f32; 4]> {
    let mut px = vec![[0.0; 4]; (r.width() * r.height()) as usize];
    surface.read_rgba_into(r, &mut px);
    px
}

#[test]
fn the_line_gets_thinner_farther_away() {
    let mut s = photo();
    paint(&mut s, |x| x, json!({"points": [[220, 40], [20, 40]], "size": 30, "hardness": 1})).unwrap();
    let (near, far) = (painted(&s, Rect::new(180, 0, 190, 80)), painted(&s, Rect::new(30, 0, 40, 80)));
    assert!(far > 0.0 && far < near * 0.8, "far away {far}, nearby {near}");
}

#[test]
fn a_deeper_scene_makes_it_thinner_still() {
    let far = |depth: f32| {
        let mut s = photo();
        paint(&mut s, |x| x, json!({"points": [[220, 40], [20, 40]], "size": 30, "hardness": 1, "depth": depth})).unwrap();
        painted(&s, Rect::new(30, 0, 40, 80))
    };
    assert!(far(80.0) < far(20.0));
}

/// Paints from the left to the right of a flat wall with a post in front of its middle, which is known to be there
/// or not.
fn past_a_post(s: &mut Session, known: bool, p: Value) -> Value {
    let post = |i: usize, w: usize| (0.4..0.6).contains(&((i % w) as f32 / w as f32));
    paint_with(s, &p, |_, surface, canvas, shape| {
        let near = |w: usize, h: usize| (0..w * h).map(|i| if post(i, w) { 1.0 } else { 0.2 }).collect::<Vec<f32>>();
        let mut on = PhotoSurfaces::new(surface, canvas, shape, |_, w, h, _| Ok(near(w, h)))?;
        let (w, h) = on.size;
        if known {
            let outline = |_, _| Ok::<_, String>((0..w * h).map(|i| if post(i, w) { 1.0 } else { 0.0 }).collect());
            on.front = InFront::find(&near(w, h), w, h, outline).map(|found| Arc::new(found.unwrap()));
        }
        Ok(Arc::new(on))
    })
    .unwrap()
}

#[test]
fn it_goes_behind_a_thing_in_front() {
    let stroke = json!({"points": [[20, 40], [220, 40]], "size": 20, "hardness": 1});
    let on_post = Rect::new(100, 0, 140, 160);
    let mut s = photo();
    let answer = past_a_post(&mut s, true, stroke.clone());
    assert!(answer.get("notBehind").is_none());
    assert_eq!(painted(&s, on_post), 0.0, "nothing on the post");
    assert!(painted(&s, Rect::new(180, 0, 200, 160)) > 0.0, "and on past it");

    let mut over = photo();
    past_a_post(&mut over, true, json!({"points": [[20, 40], [220, 40]], "size": 20, "hardness": 1, "behind": false}));
    assert!(painted(&over, on_post) > 0.0, "over it when asked to");

    let answer = past_a_post(&mut photo(), false, stroke);
    assert!(answer["notBehind"].is_string(), "not knowing what is in front is said");
}

#[test]
fn it_goes_behind_what_the_selection_leaves_out() {
    // A post in front of a flat wall.
    let post = |x: f32| if (0.4..0.6).contains(&x) { 1.0 } else { 0.2 };
    let stroke = json!({"points": [[20, 40], [220, 40]], "size": 20, "hardness": 1});
    let mut s = photo();
    s.edit("select", |doc, _| {
        let mask: Vec<f32> = (0..240 * 160).map(|i| if (90..150).contains(&(i % 240)) { 0.0 } else { 1.0 }).collect();
        doc.selection = Some(photocraft_algo::selection::mask_to_surface(&mask, SIZE));
        Ok(())
    })
    .unwrap();
    paint(&mut s, post, stroke).unwrap();
    assert_eq!(painted(&s, Rect::new(90, 0, 150, 160)), 0.0, "nothing on the post");
    let columns: Vec<f32> = [40, 86, 150, 190].map(|x| painted(&s, Rect::new(x, 0, x + 4, 160))).to_vec();
    assert!(columns.iter().all(|c| (c / columns[0] - 1.0).abs() < 0.1), "as wide right beside it as away from it: {columns:?}");
}

#[test]
fn shadows_stay_on_the_paint_when_asked() {
    let of = |shadows: bool| {
        let mut s = photo();
        paint(&mut s, |_| 0.5, json!({"points": [[120, 20], [120, 140]], "size": 20, "hardness": 1, "color": "#c04040", "shadows": shadows})).unwrap();
        let at = |y| pixels(paint_layer(&s), Rect::new(118, y, 119, y + 1))[0][0];
        (at(40), at(120))
    };
    let (lit, dark) = of(true);
    assert!(dark < lit * 0.8, "darker in the shadow: {dark} and {lit}");
    let (lit, dark) = of(false);
    assert_eq!(dark, lit);
}

#[test]
fn the_photo_stays_and_strokes_share_one_new_layer() {
    let mut s = photo();
    let before = pixels(s.active().unwrap().doc.layers[0].surface().unwrap(), SIZE);
    let first = paint(&mut s, |_| 0.5, json!({"points": [[40, 40]], "size": 20})).unwrap();
    let second = paint(&mut s, |_| 0.5, json!({"points": [[180, 40]], "size": 20})).unwrap();
    assert_eq!((&first["newLayer"], &second["newLayer"]), (&json!(true), &json!(false)));
    assert_eq!(first["layer"], second["layer"]);
    let doc = &s.active().unwrap().doc;
    assert_eq!(pixels(doc.layers[0].surface().unwrap(), SIZE), before);
    let photo = doc.layers[0].id.0;
    let err = paint(&mut s, |_| 0.5, json!({"points": [[40, 40]], "layer": photo})).unwrap_err().to_string();
    assert!(err.contains("photo"), "{err}");
}

#[test]
fn a_stroke_with_nowhere_to_go_is_refused() {
    let mut s = photo();
    for p in [json!({"points": [[-900, -900]], "size": 10}), json!({"points": [[40, 40]], "depth": 101})] {
        paint(&mut s, |_| 0.5, p).unwrap_err();
    }
    assert_eq!(s.active().unwrap().doc.layers.len(), 1, "and leaves no empty layer");
}

#[test]
fn the_tip_shown_is_the_one_that_paints() {
    let mut s = photo();
    let near = |x: f32| x;
    paint(&mut s, near, json!({"points": [[60, 40]], "size": 40, "hardness": 1})).unwrap();
    let canvas = s.active().unwrap().doc.bounds();
    let surfaces = PhotoSurfaces::new(
        s.active().unwrap().doc.layers[0].surface().unwrap(),
        canvas,
        crate::photo_surfaces::Shape { depth: 50.0, bends: 100.0 },
        |_, w, h, _| Ok((0..w * h).map(|i| near((i % w) as f32 / w as f32)).collect()),
    );
    let tip = SurfaceTip(Arc::new(surfaces.unwrap()));
    let outline = tip.outline([60.0, 40.0], [60.0, 40.0], 40.0).unwrap();
    let shown: f32 = photocraft_algo::selection::polygon(&outline, SIZE, true).iter().sum();
    let trail: f32 = tip.covered([60.0, 40.0], &[[60.0, 40.0]], 40.0, canvas).1.iter().sum();
    let laid = painted(&s, SIZE);
    assert!((shown / laid - 1.0).abs() < 0.02, "shown {shown}, painted {laid}");
    assert!((trail / laid - 1.0).abs() < 0.02, "trail {trail}, painted {laid}");
}

#[test]
fn it_is_registered_for_automation() {
    assert!(photo().is_enabled(ON_SURFACES));
}
