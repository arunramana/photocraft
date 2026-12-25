//! Filter › Render › Place Lamps: with its dialog open, a press on the canvas puts the lamp there through the
//! dialog's fields, a drag carries it along, and one off the image stops at the farthest place a lamp may stand.

use craft::ui::dialog::StackDialog as _;
use craft::ui::patterns::form_dialogs::{FieldValue, HostedParamDialog};
use egui_kittest::kittest::Queryable;
use photocraft_engine::lamp_cmds::PLACE_LAMPS;
use serde_json::json;

use crate::PhotocraftApp;
use crate::canvas::testing::{clear_of_dialogs, move_to, press, release, shown};
use crate::dialogs::lamp_drag::{lamp, lamp_is_shown, place, put};

/// Asserts that the open dialog's lamp stands within a pixel of `to`.
#[track_caller]
fn assert_stands_at(app: &PhotocraftApp, to: [f64; 2], when: &str) {
    let (at, _) = lamp(app).expect("the dialog has a lamp");
    assert!((at[0] - to[0]).abs() <= 1.0 && (at[1] - to[1]).abs() <= 1.0, "{when}: the lamp is at {at:?}, not {to:?}");
}

/// Driven through the app's own frame, so the press passes the dialog and the canvas body as a mouse press does.
#[test]
fn a_press_on_the_canvas_places_the_lamp_and_a_drag_carries_it() {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
    crate::filter_dialog::open(&mut app, PLACE_LAMPS).unwrap();
    shown(&mut app);
    assert_stands_at(&app, [120.0, 75.0], "the dialog opens");

    clear_of_dialogs(&mut app, [40.0, 40.0]);
    press(&mut app, [40.0, 40.0], egui::Modifiers::NONE);
    assert_stands_at(&app, [40.0, 40.0], "a press");
    move_to(&mut app, [70.0, 90.0], egui::Modifiers::NONE);
    assert_stands_at(&app, [70.0, 90.0], "a drag");
    release(&mut app, [60.0, 120.0], egui::Modifiers::NONE);
    assert_stands_at(&app, [60.0, 120.0], "the release");

    let open = app.framework.dialogs.get::<HostedParamDialog>().and_then(|d| d.key().map(str::to_owned));
    assert_eq!(open.as_deref(), Some(PLACE_LAMPS), "dragging keeps the dialog open");
}

#[test]
fn a_press_sets_how_far_away_the_lamp_stands_and_a_drag_keeps_it() {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
    crate::filter_dialog::open(&mut app, PLACE_LAMPS).unwrap();
    let height = |app: &PhotocraftApp| app.framework.dialogs.get::<HostedParamDialog>().unwrap().fields().number("height");
    let start = height(&app);
    // As a press does once the preview has measured the photo, which takes a depth model.
    assert!(put(&mut app, [40.0, 40.0], Some(-0.05)));
    assert_eq!(height(&app), Some(-0.05));
    assert!(place(&mut app, [70.0, 90.0]));
    assert_eq!(height(&app), Some(-0.05), "a drag");
    assert_ne!(start, Some(-0.05));
}

#[test]
fn a_lamp_stands_at_most_half_the_canvas_outside_it() {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
    crate::filter_dialog::open(&mut app, PLACE_LAMPS).unwrap();
    assert!(crate::dialogs::lamp_drag::place(&mut app, [-900.0, 900.0]));
    assert_stands_at(&app, [-200.0, 450.0], "far off the image");
}

#[test]
fn the_photo_shows_the_lamp_itself_once_show_lamp_is_ticked() {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
    let id = crate::filter_dialog::open(&mut app, PLACE_LAMPS).unwrap();
    assert!(!lamp_is_shown(&app), "off when the dialog opens");
    app.framework.dialogs.get_mut_by_id::<HostedParamDialog>(id).unwrap().set_field("showLamp", FieldValue::Bool(true));
    assert!(lamp_is_shown(&app));
}

#[test]
fn with_no_depth_model_the_dialog_says_so() {
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 900.0)).with_max_steps(64).build_eframe(|cc| {
        PhotocraftApp::setup_context(&cc.egui_ctx, Default::default());
        PhotocraftApp::with_context(cc.egui_ctx.clone(), photocraft_engine::Session::new(), crate::Services::default())
    });
    h.state_mut().run("file.new", json!({"width": 400, "height": 300})).unwrap();
    let id = crate::filter_dialog::open(h.state_mut(), PLACE_LAMPS).unwrap();
    // Called again, so the test reads the same on a computer that has a model.
    crate::dialogs::lamp_drag::note_no_depth_model(h.state_mut(), id);
    h.run_steps(4);
    assert!(h.query_by_label_contains("no depth model is ready").is_some());
    assert!(h.query_by_label_contains("Set up AI").is_some());
}
