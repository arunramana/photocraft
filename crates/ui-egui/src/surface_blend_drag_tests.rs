//! Filter › Distort › Blend Into Surface, and Layer › Lay on Surface: with the dialog open, a drag on the canvas moves the layer
//! by the drag, in document pixels, through the dialog's Horizontal and Vertical fields; a second drag carries on from
//! the first.

use craft::ui::dialog::StackDialog as _;
use craft::ui::patterns::form_dialogs::HostedParamDialog;
use egui_kittest::kittest::Queryable;
use photocraft_engine::surface_blend_cmds::BLEND_INTO_SURFACE;
use photocraft_engine::surface_picture_cmds::LAY_ON_SURFACE;
use serde_json::json;

use crate::PhotocraftApp;
use crate::canvas::testing::{clear_of_dialogs, move_to, press, release, shown};

/// The move the open dialog holds.
fn moved(app: &PhotocraftApp) -> (i64, i64) {
    let fields = app.framework.dialogs.get::<HostedParamDialog>().expect("the dialog is open").fields();
    (fields.int("horizontal").unwrap_or(0), fields.int("vertical").unwrap_or(0))
}

fn drag(app: &mut PhotocraftApp, from: [f64; 2], to: [f64; 2]) {
    clear_of_dialogs(app, from);
    press(app, from, egui::Modifiers::NONE);
    move_to(app, [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0], egui::Modifiers::NONE);
    move_to(app, to, egui::Modifiers::NONE);
    release(app, to, egui::Modifiers::NONE);
}

/// Driven through the app's own frame, so the press passes the dialog and the canvas body as a mouse press does.
#[track_caller]
fn assert_a_drag_moves_the_layer(command: &str) {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
    app.run("layer.new.layer", json!({"name": "Text"})).unwrap();
    crate::filter_dialog::open(&mut app, command).unwrap();
    shown(&mut app);
    assert_eq!(moved(&app), (0, 0), "{command}: the dialog opens with the layer where it is");

    drag(&mut app, [40.0, 40.0], [100.0, 70.0]);
    let (x, y) = moved(&app);
    assert!((x - 60).abs() <= 1 && (y - 30).abs() <= 1, "{command}: the layer moves by the drag, not ({x}, {y})");

    drag(&mut app, [100.0, 70.0], [90.0, 70.0]);
    let (x2, y2) = moved(&app);
    assert!(x2 < x && (y2 - y).abs() <= 1, "{command}: a second drag carries on from the first: ({x}, {y}) then ({x2}, {y2})");
    let open = app.framework.dialogs.get::<HostedParamDialog>().and_then(|d| d.key().map(str::to_owned));
    assert_eq!(open.as_deref(), Some(command), "dragging keeps the dialog open");
}

#[test]
fn a_drag_on_the_canvas_moves_the_layer_by_the_drag() {
    assert_a_drag_moves_the_layer(BLEND_INTO_SURFACE);
}

#[test]
fn a_drag_on_the_canvas_moves_the_picture_to_lay() {
    assert_a_drag_moves_the_layer(LAY_ON_SURFACE);
}

#[test]
fn lay_on_surface_says_which_model_is_missing() {
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 900.0)).with_max_steps(64).build_eframe(|cc| {
        PhotocraftApp::setup_context(&cc.egui_ctx, Default::default());
        PhotocraftApp::with_context(cc.egui_ctx.clone(), photocraft_engine::Session::new(), crate::Services::default())
    });
    h.state_mut().run("file.new", json!({"width": 400, "height": 300})).unwrap();
    h.state_mut().run("layer.new.layer", json!({"name": "Swallow"})).unwrap();
    let id = crate::filter_dialog::open(h.state_mut(), LAY_ON_SURFACE).unwrap();
    for (ready, missing) in [((false, false), Some("Surface depth")), ((true, false), Some("Select subject")), ((true, true), None)] {
        crate::dialogs::surface_picture_ui::note(h.state_mut(), id, ready);
        h.run_steps(4);
        assert_eq!(h.query_by_label_contains("Set up AI").is_some(), missing.is_some(), "{ready:?}");
        assert!(missing.is_none_or(|name| h.query_by_label_contains(name).is_some()), "{ready:?}");
    }
}
