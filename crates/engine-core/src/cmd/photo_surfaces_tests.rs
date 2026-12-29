//! The surfaces of a photo: the model runs once per photo, also when the depth is read another way.

use std::cell::Cell;
use std::sync::{Arc, Mutex};

use photocraft_doc::{DocId, LayerId};
use photocraft_geom::Rect;

use super::{Reduced, Seen, Shape, kept};

#[test]
fn the_model_runs_once_per_photo() {
    let last = Mutex::new(None);
    let runs = Cell::new(0);
    let of = |grey: f32, depth: f32| {
        let copy = Reduced { px: vec![[grey, grey, grey, 1.0]; 40 * 30], size: (40, 30), linear: false };
        kept(&last, (DocId(1), LayerId(1)), &copy, Rect::new(0, 0, 80, 60), Shape { depth, bends: 100.0 }, "model", |copy| {
            runs.set(runs.get() + 1);
            let (w, h) = copy.size;
            Ok(Seen { near: (0..w * h).map(|i| (i % w) as f32 / w as f32).collect(), front: Err("no model".into()), outliner: None })
        })
        .unwrap()
    };
    let first = of(0.5, 50.0);
    assert!(Arc::ptr_eq(&first, &of(0.5, 50.0)), "the same photo again");
    let deeper = of(0.5, 100.0);
    assert_eq!(runs.get(), 1, "another depth needs no new run");
    assert!(deeper.radius(1.0, 0.0, 15.0) > first.radius(1.0, 0.0, 15.0), "but the far side is farther away");
    of(0.6, 50.0);
    assert_eq!(runs.get(), 2, "another photo does");
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn no_model_set_up_is_said_in_words() {
    let dir = super::super::depth_ai::TEST_DIR.get_or_init(|| tempfile::tempdir().unwrap().keep());
    assert!(!dir.join("connections.json").exists());
    let photo = photocraft_raster::Surface::new(photocraft_color::PixelFormat::RGBA8);
    let e = super::measured((DocId(1), LayerId(1)), &photo, Rect::new(0, 0, 8, 8), Shape { depth: 50.0, bends: 100.0 }).err().expect("no model to run");
    assert!(e.to_string().contains("Set up AI"), "{e}");
}
