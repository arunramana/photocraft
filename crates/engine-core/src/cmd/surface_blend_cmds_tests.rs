//! Filter › Distort › Blend Into Surface: a layer takes the shadows of the image under it, only
//! the image around the layer counts, an empty layer is reported and left alone, and a layer with
//! nothing under it or a smart object is refused, and AI folds with no model set up say so. A
//! layer moved while it is blended ends up as if moved first, and a move that would leave
//! something behind is refused.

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

/// The scene with the bar only over the lit left half (x 8..40).
fn lit_bar_scene() -> Session {
    let mut s = scene(false);
    let text = s.active().unwrap().active_layer.unwrap();
    paint(&mut s, text, |x, y| if (24..40).contains(&y) && (8..40).contains(&x) { [0.9, 0.5, 0.2, 1.0] } else { [0.0; 4] });
    s
}

#[test]
fn a_layer_moved_while_blended_ends_up_as_if_moved_first() {
    let mut first = lit_bar_scene();
    first.execute("layer.translate", json!({"dx": 32, "dy": 2})).unwrap();
    first.execute(BLEND_INTO_SURFACE, json!({})).unwrap();
    let mut together = lit_bar_scene();
    let result = together.execute(BLEND_INTO_SURFACE, json!({"horizontal": 32, "vertical": 2})).unwrap();
    assert_eq!(result["changed"], true);
    let px = pixels(&active_surface(&together));
    assert_eq!(px, pixels(&active_surface(&first)), "one step gives what moving and then blending gives");
    assert!(px[(30 * W + 20) as usize][3] == 0.0, "nothing stays where the bar was");
    // Moved from the lit half onto the shadow's edge (x 48), the bar darkens past the edge only.
    assert!(mean_red(&px, 52..70) < mean_red(&px, 40..47) - 0.1, "the bar takes the shadow where it lands");
}

/// What a refusal test names, and the step that sets it up on the scene.
type Setup = (&'static str, fn(&mut Session));

#[test]
fn a_move_that_would_leave_something_behind_is_refused_and_changes_nothing() {
    let setups: [Setup; 3] = [
        ("a selection", |s| drop(s.execute("select.rect", json!({"x": 0, "y": 0, "width": 48, "height": 64})).unwrap())),
        ("a locked position", |s| drop(s.execute("layer.lockLayers", json!({"position": true})).unwrap())),
        ("a mask", |s| drop(s.execute("layer.layerMask.revealAll", json!({})).unwrap())),
    ];
    for (what, setup) in setups {
        let mut s = lit_bar_scene();
        setup(&mut s);
        let before = pixels(&active_surface(&s));
        assert!(s.execute(BLEND_INTO_SURFACE, json!({"horizontal": 48})).is_err(), "a move with {what} is refused");
        assert_eq!(pixels(&active_surface(&s)), before, "{what}: nothing changed");
        assert!(s.execute(BLEND_INTO_SURFACE, json!({})).is_ok(), "{what}: blending in place still works");
    }
}

/// A wide canvas whose photo has gentle folds, plus deep high-contrast folds on its far right
/// when `deep_far_away`, and a bar on the left as the active layer. Returns the bar after the
/// filter.
fn wide_blend(deep_far_away: bool) -> Vec<[f32; 4]> {
    const WW: i32 = 320;
    let mut s = crate::session();
    s.execute("file.new", json!({"width": WW, "height": H, "depth": 8})).unwrap();
    let fill = |s: &mut Session, px: &dyn Fn(i32, i32) -> [f32; 4]| {
        let id = s.active().unwrap().active_layer.unwrap();
        s.edit("paint", |doc, _| {
            let data: Vec<f32> = (0..H).flat_map(|y| (0..WW).map(move |x| (x, y))).flat_map(|(x, y)| px(x, y)).collect();
            doc.layer_mut(id).unwrap().surface_mut().unwrap().write_region(Rect::new(0, 0, WW, H), &data);
            Ok(())
        })
        .unwrap();
    };
    s.execute("layer.new.layer", json!({"name": "Photo"})).unwrap();
    fill(&mut s, &|x, _| {
        let v = if deep_far_away && x >= 240 { if (x / 8) % 2 == 0 { 0.02 } else { 0.95 } } else { 0.5 + 0.1 * (x as f32 * 0.15).sin() };
        [v, v, v, 1.0]
    });
    s.execute("layer.new.layer", json!({"name": "Text"})).unwrap();
    fill(&mut s, &|x, y| if (24..40).contains(&y) && (10..100).contains(&x) { [0.9, 0.5, 0.2, 1.0] } else { [0.0; 4] });
    s.execute(BLEND_INTO_SURFACE, json!({})).unwrap();
    let mut v = vec![[0.0; 4]; (WW * H) as usize];
    active_surface(&s).read_rgba_into(Rect::new(0, 0, WW, H), &mut v);
    v
}

#[test]
fn a_deep_fold_far_from_the_layer_does_not_change_it() {
    let (alone, beside_deep_folds) = (wide_blend(false), wide_blend(true));
    assert!(alone.iter().zip(&beside_deep_folds).all(|(a, b)| a == b), "only the image around the layer shapes it");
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

/// Points the AI depth at an empty shared AI folder, so no test reads a person's own setup.
#[cfg(not(target_arch = "wasm32"))]
fn no_ai_set_up() {
    let dir = super::super::depth_ai::TEST_DIR.get_or_init(|| tempfile::tempdir().unwrap().keep());
    assert!(!dir.join("connections.json").exists());
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn ai_folds_with_no_model_set_up_are_refused_in_words_and_change_nothing() {
    no_ai_set_up();
    let mut s = scene(true);
    let before = pixels(&active_surface(&s));
    let e = s.execute(BLEND_INTO_SURFACE, json!({"folds": "ai"})).unwrap_err();
    assert!(e.to_string().contains("Set up AI"), "{e}");
    assert_eq!(pixels(&active_surface(&s)), before);
    // The folds from the brightness still work.
    assert_eq!(s.execute(BLEND_INTO_SURFACE, json!({"folds": "light"})).unwrap()["changed"], true);
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn an_ai_finish_with_no_model_set_up_is_refused_in_words_and_changes_nothing() {
    let dir = super::super::finish_ai::TEST_DIR.get_or_init(|| tempfile::tempdir().unwrap().keep());
    assert!(!dir.join("connections.json").exists());
    let mut s = scene(true);
    let before = pixels(&active_surface(&s));
    let e = s.execute(BLEND_INTO_SURFACE, json!({"finish": "ai"})).unwrap_err();
    assert!(e.to_string().contains("Set up AI"), "{e}");
    assert_eq!(pixels(&active_surface(&s)), before);
    assert!(s.execute(BLEND_INTO_SURFACE, json!({"finish": "polish"})).is_err(), "an unknown finish is refused");
    // Without the finish the blend still works.
    assert_eq!(s.execute(BLEND_INTO_SURFACE, json!({"finish": "none"})).unwrap()["changed"], true);
}

#[test]
fn the_depth_model_runs_again_only_for_another_image_or_model() {
    use super::cloth_of;
    let last = std::sync::Mutex::new(None);
    let runs = std::cell::Cell::new(0);
    let image = |v: f32| vec![[v, v, v, 1.0]; 40 * 30];
    let cloth = |px: &[[f32; 4]], fold_depth: f32, model: &str| {
        cloth_of(&last, px, (40, 30), 40, fold_depth, model, || {
            runs.set(runs.get() + 1);
            Ok((0..40 * 30).map(|i| ((i % 40) as f32 * 0.3).sin()).collect())
        })
        .unwrap()
    };
    let first = cloth(&image(0.5), 0.6, "a");
    assert_eq!(cloth(&image(0.5), 0.6, "a"), first);
    assert_ne!(cloth(&image(0.5), 0.9, "a"), first, "deeper folds are unrolled anew");
    assert_eq!(runs.get(), 1, "from the depth already measured");
    cloth(&image(0.6), 0.9, "a");
    cloth(&image(0.6), 0.9, "b");
    assert_eq!(runs.get(), 3, "another image, then another model");
}
