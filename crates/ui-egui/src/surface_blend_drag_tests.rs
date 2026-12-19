//! Filter › Distort › Blend Into Surface: with its dialog open, a drag on the canvas moves the layer by the drag, in
//! document pixels, through the dialog's Horizontal and Vertical fields; a second drag carries on from the first.

use craft::ui::dialog::StackDialog as _;
use craft::ui::patterns::form_dialogs::HostedParamDialog;
use photocraft_engine::surface_blend_cmds::BLEND_INTO_SURFACE;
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
#[test]
fn a_drag_on_the_canvas_moves_the_layer_by_the_drag() {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
    app.run("layer.new.layer", json!({"name": "Text"})).unwrap();
    crate::filter_dialog::open(&mut app, BLEND_INTO_SURFACE).unwrap();
    shown(&mut app);
    assert_eq!(moved(&app), (0, 0), "the dialog opens with the layer where it is");

    drag(&mut app, [40.0, 40.0], [100.0, 70.0]);
    let (x, y) = moved(&app);
    assert!((x - 60).abs() <= 1 && (y - 30).abs() <= 1, "the layer moves by the drag, not ({x}, {y})");

    drag(&mut app, [100.0, 70.0], [90.0, 70.0]);
    let (x2, y2) = moved(&app);
    assert!(x2 < x && (y2 - y).abs() <= 1, "a second drag carries on from the first: ({x}, {y}) then ({x2}, {y2})");
    let open = app.framework.dialogs.get::<HostedParamDialog>().and_then(|d| d.key().map(str::to_owned));
    assert_eq!(open.as_deref(), Some(BLEND_INTO_SURFACE), "dragging keeps the dialog open");
}
