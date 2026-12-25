//! Filter › Render › Place Lamps: a lamp lights the side of the layer it stands on, also in a layer
//! larger than the copy its shape is measured on, one lamp reads the same given by itself or in a
//! list, an empty or a transparent place stays so, lamps outside their ranges are refused, and so
//! are a smart object and an app with no depth model set up, in words and changing nothing. The AI
//! finish keeps the light of the model's picture and nothing else, and needs a yes for each run. The
//! lamp itself and mist are seen only when asked for, and never in what the model gets.

use std::sync::{Arc, Mutex};

use photocraft_algo::lamps::Scene;
use photocraft_doc::{DocId, LayerId};
use photocraft_geom::Rect;
use photocraft_raster::Surface;
use serde_json::{Value, json};

use super::{ANOTHER_PICTURE, Lighting, PLACE_LAMPS, SKETCH_SIDE, finish_surface, finisher, height_in, lamps, light_surface, scene_of};
use crate::{Result, Session};

/// A new document of one grey layer, transparent in its top `clear` rows.
fn grey(w: i32, h: i32, clear: i32) -> Session {
    let mut s = crate::session();
    s.execute("file.new", json!({"width": w, "height": h, "depth": 8})).unwrap();
    s.execute("layer.new.layer", json!({"name": "Photo"})).unwrap();
    let id = s.active().unwrap().active_layer.unwrap();
    s.edit("paint", |doc, _| {
        let area = Rect::new(0, clear, w, h);
        doc.layer_mut(id).unwrap().surface_mut().unwrap().write_region(area, &[0.4, 0.4, 0.4, 1.0].repeat((area.width() * area.height()) as usize));
        Ok(())
    })
    .unwrap();
    s
}

fn active_surface(s: &Session) -> Surface {
    let d = s.active().unwrap();
    d.doc.layer(d.active_layer.unwrap()).unwrap().surface().unwrap().clone()
}

fn pixels(surface: &Surface, r: Rect) -> Vec<[f32; 4]> {
    let mut v = vec![[0.0; 4]; (r.width() * r.height()) as usize];
    surface.read_rgba_into(r, &mut v);
    v
}

/// The scene of a flat wall facing the camera, whatever is painted on it.
fn wall(px: &[[f32; 4]], (w, h): (usize, usize), linear: bool) -> Result<Arc<Scene>> {
    let depth: Vec<f32> = (0..w * h).map(|i| if i % w < 2 { 1.0 } else { 0.4 }).collect();
    Ok(Arc::new(Scene::from_depth(px, &depth, w, h, linear).expect("a scene")))
}

/// The active layer of `s` lit by the lamps of `params`, on a wall.
fn lit(s: &Session, params: &Value) -> Surface {
    light_surface(&active_surface(s), s.active().unwrap().doc.bounds(), &Lighting::read(params).unwrap(), wall).unwrap()
}

fn mean(surface: &Surface, r: Rect) -> f32 {
    let px = pixels(surface, r);
    px.iter().map(|p| p[1]).sum::<f32>() / px.len() as f32
}

#[test]
fn a_lamp_lights_the_side_it_stands_on() {
    // Wider than the copy the scene is measured on.
    let s = grey(1200, 300, 0);
    let out = lit(&s, &json!({"x": 0.1, "y": 0.5}));
    let (near, far) = (mean(&out, Rect::new(60, 100, 240, 200)), mean(&out, Rect::new(960, 100, 1140, 200)));
    assert!(near > far + 0.1, "brighter by the lamp ({near} vs {far})");
    let out = lit(&s, &json!({"x": 0.9, "y": 0.5}));
    let (near, far) = (mean(&out, Rect::new(960, 100, 1140, 200)), mean(&out, Rect::new(60, 100, 240, 200)));
    assert!(near > far + 0.1, "and on the other side when it stands there ({near} vs {far})");
}

#[test]
fn one_lamp_reads_the_same_by_itself_and_in_a_list() {
    let s = grey(96, 64, 0);
    let lamp = json!({"x": 0.7, "y": 0.2, "height": 0.6, "color": "#ff8000", "intensity": 60, "diffusion": 0});
    let all = Rect::new(0, 0, 96, 64);
    let alone = pixels(&lit(&s, &lamp), all);
    assert_eq!(pixels(&lit(&s, &json!({"lights": [lamp]})), all), alone);
    let red = |px: &[[f32; 4]]| px.iter().map(|p| p[0] - p[2]).sum::<f32>();
    assert!(red(&alone) > 0.0, "an orange lamp throws orange light");
    assert_ne!(pixels(&lit(&s, &json!({"lights": [lamp, {"x": 0.1}]})), all), alone, "a second lamp adds to it");
}

#[test]
fn what_is_transparent_stays_transparent() {
    let s = grey(96, 64, 20);
    let out = lit(&s, &json!({}));
    assert!(pixels(&out, Rect::new(0, 0, 96, 20)).iter().all(|p| p[3] == 0.0));
    assert!(pixels(&out, Rect::new(0, 20, 96, 64)).iter().all(|p| p[3] == 1.0));
    let empty = grey(96, 64, 64);
    let never = |_: &[[f32; 4]], _: (usize, usize), _: bool| -> Result<Arc<Scene>> { panic!("an empty layer has no shape to measure") };
    let out = light_surface(&active_surface(&empty), empty.active().unwrap().doc.bounds(), &Lighting::read(&json!({})).unwrap(), never).unwrap();
    assert!(out.content_bounds().is_empty());
}

#[test]
fn lamps_outside_their_ranges_are_refused() {
    for bad in [
        json!({"x": 2}),
        json!({"y": -1}),
        json!({"height": -0.5}),
        json!({"intensity": 101}),
        json!({"diffusion": "soft"}),
        json!({"color": "warm"}),
        json!({"color": [1, 2, 3]}),
        json!({"lights": []}),
        json!({"lights": [{}, {}, {}, {}]}),
        json!({"lights": [7]}),
        json!({"lights": [{"kind": "directional"}]}),
        json!({"lights": {"x": 0.5}}),
    ] {
        assert!(lamps(&bad).is_err(), "{bad}");
    }
    assert_eq!(lamps(&json!({"lights": [{"kind": "point"}, {}, {"color": [1, 0.5, 0]}]})).unwrap().len(), 3);
}

#[test]
fn a_smart_object_is_refused() {
    let mut s = grey(96, 64, 0);
    s.execute("layer.smartObjects.convertToSmartObject", json!({})).unwrap();
    let e = s.execute(PLACE_LAMPS, json!({})).unwrap_err();
    assert!(e.to_string().contains("rasterize"), "{e}");
}

/// Points the AI depth at an empty shared AI folder, so no test reads a person's own setup.
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn with_no_depth_model_set_up_it_is_refused_in_words_and_changes_nothing() {
    let dir = super::super::depth_ai::TEST_DIR.get_or_init(|| tempfile::tempdir().unwrap().keep());
    assert!(!dir.join("connections.json").exists());
    let mut s = grey(96, 64, 0);
    let all = Rect::new(0, 0, 96, 64);
    let before = pixels(&active_surface(&s), all);
    let e = s.execute(PLACE_LAMPS, json!({})).unwrap_err();
    assert!(e.to_string().starts_with("Place Lamps needs a depth model") && e.to_string().contains("Set up AI"), "{e}");
    assert!(!super::has_depth_model());
    assert_eq!(pixels(&active_surface(&s), all), before);
}

#[test]
fn the_depth_model_runs_again_only_for_another_photo_or_model() {
    let last = Mutex::new(None);
    let runs = std::cell::Cell::new(0);
    let scene = |v: f32, model: &str| {
        scene_of(&last, (DocId(1), LayerId(2)), &vec![[v, v, v, 1.0]; 40 * 30], (40, 30), false, model, || {
            runs.set(runs.get() + 1);
            Ok((0..40 * 30).map(|i| (i % 40) as f32 / 40.0).collect())
        })
        .unwrap()
    };
    let first = scene(0.5, "a");
    assert!(Arc::ptr_eq(&scene(0.5, "a"), &first), "moving a lamp keeps the scene");
    scene(0.6, "a");
    scene(0.6, "b");
    assert_eq!(runs.get(), 3, "another photo, then another model");
}

#[test]
fn a_clicked_spot_gives_the_height_of_a_lamp_there_only_in_the_layer_measured() {
    let last = Mutex::new(None);
    let photo = (DocId(1), LayerId(2));
    // Nearer and nearer to the right.
    let depth = || Ok((0..40 * 30).map(|i| (i % 40) as f32 / 40.0).collect());
    scene_of(&last, photo, &vec![[0.5, 0.5, 0.5, 1.0]; 40 * 30], (40, 30), false, "a", depth).unwrap();
    let last = last.into_inner().unwrap().unwrap();
    let at = |x: f32| height_in(&last, photo, x, 0.5).unwrap();
    assert!(at(0.1) < at(0.5) && at(0.5) < at(0.9), "farther back on farther things");
    assert!([-0.5, 0.0, 1.0, 1.5].iter().all(|x| (-0.3..=2.0).contains(&at(*x))), "as the command takes it");
    assert_eq!(height_in(&last, (DocId(1), LayerId(3)), 0.5, 0.5), None);
}

/// A photo with detail everywhere, wider than the copy sent to the model.
fn textured(w: i32, h: i32) -> Session {
    let mut s = grey(w, h, 0);
    let id = s.active().unwrap().active_layer.unwrap();
    s.edit("paint", |doc, _| {
        let tone = |x: i32, y: i32| 0.45 + 0.2 * (x as f32 * 0.021).sin() * (y as f32 * 0.034).cos() + if (x / 90 + y / 70) % 2 == 0 { 0.1 } else { 0.0 };
        let px: Vec<f32> = (0..w * h).flat_map(|i| [tone(i % w, i / w), tone(i % w, i / w), tone(i % w, i / w), 1.0]).collect();
        doc.layer_mut(id).unwrap().surface_mut().unwrap().write_region(Rect::new(0, 0, w, h), &px);
        Ok(())
    })
    .unwrap();
    s
}

#[test]
fn the_ai_finish_keeps_only_the_light_of_the_models_picture() {
    let s = textured(1600, 800);
    let (surf, canvas) = (active_surface(&s), s.active().unwrap().doc.bounds());
    let lamp = Lighting::read(&json!({"x": 0.1, "y": 0.5, "ambient": 0})).unwrap();
    let mut asked = None;
    let out = finish_surface(&surf, canvas, &lamp, false, wall, |photo, sketch| {
        asked = Some((photo.1, sketch.1));
        // The photo, darker towards the right.
        let w = photo.1.0;
        let dim = |i: usize, c: f32| c * (1.0 - 0.6 * (i % w) as f32 / w as f32);
        Ok((photo.0.iter().enumerate().map(|(i, p)| [dim(i, p[0]), dim(i, p[1]), dim(i, p[2]), 1.0]).collect(), photo.1))
    })
    .unwrap();
    assert_eq!(asked, Some(((1280, 640), (SKETCH_SIDE as usize, 192))), "the photo is reduced, the sketch more so");
    let ratio = |x: i32| mean(&out, Rect::new(x, 200, x + 100, 600)) / mean(&surf, Rect::new(x, 200, x + 100, 600));
    assert!((ratio(150) - 0.92).abs() < 0.05 && (ratio(1350) - 0.475).abs() < 0.05, "{} and {}", ratio(150), ratio(1350));
}

#[test]
fn the_ai_finish_keeps_as_much_of_the_photos_own_light_as_asked() {
    let s = textured(640, 320);
    let (surf, canvas) = (active_surface(&s), s.active().unwrap().doc.bounds());
    let at = |ambient: f32| {
        let lamp = Lighting::read(&json!({"ambient": ambient})).unwrap();
        let dark = |photo: &super::Picture| photo.0.iter().map(|p| [0.5 * p[0], 0.5 * p[1], 0.5 * p[2], 1.0]).collect();
        mean(&finish_surface(&surf, canvas, &lamp, false, wall, |photo, _| Ok((dark(photo), photo.1))).unwrap(), canvas)
    };
    let (none, some, all) = (at(0.0), at(30.0), at(100.0));
    assert!(some > none + 0.03 && all > some + 0.03, "{none}, {some} and {all}");
}

#[test]
fn the_lamp_itself_is_seen_only_when_asked_for() {
    let s = grey(400, 300, 0);
    let bulb = Rect::new(199, 149, 201, 151);
    let at = |params: Value| mean(&lit(&s, &params), bulb);
    let hidden = at(json!({"x": 0.5, "y": 0.5, "height": 0.4}));
    let seen = at(json!({"x": 0.5, "y": 0.5, "height": 0.4, "showLamp": true}));
    assert!(seen > hidden + 0.1, "{seen} against {hidden}");
}

#[test]
fn mist_lights_the_air_around_the_lamp_only_when_asked_for() {
    let s = grey(400, 300, 0);
    let beside = Rect::new(290, 145, 300, 155);
    let at = |mist: f32| mean(&lit(&s, &json!({"x": 0.5, "y": 0.5, "height": 0.1, "intensity": 20, "mist": mist})), beside);
    let none = mean(&lit(&s, &json!({"x": 0.5, "y": 0.5, "height": 0.1, "intensity": 20})), beside);
    assert_eq!(at(0.0), none);
    assert!(at(50.0) > none + 0.02 && at(100.0) > at(50.0) + 0.02, "{none}, {} and {}", at(50.0), at(100.0));
    assert!(Lighting::read(&json!({"mist": 101})).is_err());
}

#[test]
fn the_model_gets_no_lamp_to_copy_and_the_result_shows_it() {
    let s = textured(640, 320);
    let (surf, canvas) = (active_surface(&s), s.active().unwrap().doc.bounds());
    let finished = |show: bool| {
        let lamp = Lighting::read(&json!({"x": 0.5, "y": 0.5, "height": 0.4, "showLamp": show, "mist": if show { 50 } else { 0 }})).unwrap();
        let mut sketch = Vec::new();
        let out = finish_surface(&surf, canvas, &lamp, false, wall, |photo, drawn| {
            sketch.clone_from(&drawn.0);
            Ok((photo.0.clone(), photo.1))
        });
        (sketch, mean(&out.unwrap(), Rect::new(319, 159, 321, 161)))
    };
    let ((plain, hidden), (sent, seen)) = (finished(false), finished(true));
    assert!(sent == plain, "the same sketch either way");
    assert!(seen > hidden + 0.1, "{seen} against {hidden}");
}

#[test]
fn reflections_the_model_left_out_go_only_when_asked_for() {
    let mut s = textured(640, 320);
    let clean = active_surface(&s);
    let id = s.active().unwrap().active_layer.unwrap();
    let dot = Rect::new(300, 150, 304, 154);
    s.edit("glint", |doc, _| {
        doc.layer_mut(id).unwrap().surface_mut().unwrap().write_region(dot, &[0.85, 0.85, 0.85, 1.0].repeat(16));
        Ok(())
    })
    .unwrap();
    let (surf, canvas) = (active_surface(&s), s.active().unwrap().doc.bounds());
    let lamp = Lighting::read(&json!({"ambient": 0})).unwrap();
    let lit = |without_dots| {
        let picture = pixels(&clean, canvas);
        let out = finish_surface(&surf, canvas, &lamp, without_dots, wall, |_, _| Ok((picture, (640, 320)))).unwrap();
        mean(&out, dot)
    };
    assert!(lit(false) > mean(&clean, dot) + 0.15, "the dot stays: {}", lit(false));
    assert!((lit(true) - mean(&clean, dot)).abs() < 0.03, "{} for {}", lit(true), mean(&clean, dot));
}

#[test]
fn a_different_picture_or_a_failed_model_changes_nothing() {
    let s = textured(640, 320);
    let (surf, canvas) = (active_surface(&s), s.active().unwrap().doc.bounds());
    let lamp = Lighting::read(&json!({})).unwrap();
    let run = |model: &dyn Fn(&super::Picture) -> std::result::Result<super::Picture, String>| {
        finish_surface(&surf, canvas, &lamp, false, wall, |photo, _| model(photo)).unwrap_err().to_string()
    };
    let stripes =
        |(px, size): &super::Picture| ((0..px.len()).map(|i| if (i / size.0 + i % size.0) / 25 % 2 == 0 { [0.9; 4] } else { [0.1; 4] }).collect(), *size);
    assert!(run(&|photo| Ok(stripes(photo))).contains(ANOTHER_PICTURE));
    assert!(run(&|_| Err("the service is down".into())).contains("the service is down"));
}

#[test]
fn a_script_cannot_send_the_photo_and_a_yes_is_used_up_whatever_happens() {
    let _turn = super::relight_ai::tests::turn();
    let got = super::relight_ai::tests::stand_in("gpt-image-2.6-sunburst");
    let mut s = grey(96, 64, 0);
    let why = s.execute(PLACE_LAMPS, json!({"finish": "ai"})).unwrap_err().to_string();
    assert!(why.contains("your yes"), "{why}");
    super::relight_ai::allow_once(&super::relight_ai::ask().unwrap().unwrap()).unwrap();
    s.execute(PLACE_LAMPS, json!({"finish": "ai", "lights": [{}, {}, {}, {}]})).unwrap_err();
    assert!(finisher(false).is_err(), "gone with the run it was given for");
    let why = s.execute(PLACE_LAMPS, json!({"finish": "best"})).unwrap_err().to_string();
    assert!(why.contains("none|ai"), "{why}");
    assert!(got.lock().unwrap().is_empty(), "nothing went out");
}
