//! The Brush's On Surfaces switch: which strokes it sends to `paint.onSurfaces`, and that a press waits until
//! the photo is measured.

use photocraft_geom::Rect;
use serde_json::json;

use super::{must_wait, path};
use crate::PhotocraftApp;
use crate::canvas::strokes::stroke_command;
use crate::state::Tool;
use crate::tools::stroke_trail::Trail;

fn app(on: bool) -> Box<PhotocraftApp> {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 100, "height": 100})).unwrap();
    app.ui.tool = Tool::Brush;
    app.ui.tool_options.brush_on_surfaces = on;
    app
}

#[test]
fn only_the_brush_paints_on_surfaces_and_only_when_asked() {
    let on = photocraft_engine::surface_paint_cmds::ON_SURFACES;
    assert_eq!(stroke_command(&app(true), Tool::Brush), on);
    assert_ne!(stroke_command(&app(false), Tool::Brush), on);
    assert_ne!(stroke_command(&app(true), Tool::Eraser), on);
}

#[test]
fn a_press_waits_for_the_photo_to_be_measured() {
    let mut waiting = app(true);
    assert!(must_wait(&mut waiting, Tool::Brush));
    assert!(!waiting.ui.status.is_empty(), "and the status line says so");
    assert!(!must_wait(&mut app(false), Tool::Brush), "an ordinary stroke never waits");
}

#[test]
fn the_tip_is_drawn_closed() {
    use craft::behavior::kurbo::{Point, Shape as _};
    assert!(path(&[(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)]).contains(Point::new(2.0, 2.0)));
}

#[test]
fn the_trail_keeps_the_tips_it_already_shows() {
    let mut trail = Trail::new(&mut craft::ui::primitives::Serials::default(), [100, 100]);
    let mut tip = |x: i32, fed| trail.feed_covered(Rect::new(x, 20, x + 20, 40), &[1.0; 400], fed);
    tip(10, 1);
    tip(60, 2);
    tip(25, 3);
    for x in [12, 40, 70] {
        assert!(trail.coverage(x, 30) > 0, "the tip over {x}");
    }
    assert_eq!(trail.coverage(52, 30), 0, "between two tips");
}
