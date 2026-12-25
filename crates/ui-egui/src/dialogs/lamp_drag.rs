//! Filter › Render › Place Lamps: while its dialog is the top dialog, a press or a drag on the image puts the lamp
//! there, also on the pasteboard around it, and the dialog's preview lights the photo from the new place.
//!
//! It is one of the picks a dialog arms on the canvas (`canvas_input::DialogPick::Lamp`, run by the dialog tool, which
//! also marks the lamp). It only writes the command's `x` and `y` fields (fractions of the canvas), so the sliders,
//! the preview and OK all read one place, and the sliders place the lamp from the keyboard.

use craft::ui::dialog::{DialogId, StackDialog as _};
use craft::ui::patterns::form_dialogs::{FieldValue, HostedParamDialog};
use craft::ui::runtime::env::Label;
use photocraft_engine::lamp_cmds::PLACE_LAMPS;

use crate::PhotocraftApp;

/// How far outside the canvas a lamp stands at most, as the command's `x` and `y` take it.
const REACH: std::ops::RangeInclusive<f64> = -0.5..=1.5;

/// The Place Lamps dialog, when it is the top dialog.
fn top_dialog(app: &PhotocraftApp) -> Option<&HostedParamDialog> {
    let top = app.framework.dialogs.stack().top()?;
    app.framework.dialogs.get_by_id::<HostedParamDialog>(top).filter(|d| d.key() == Some(PLACE_LAMPS))
}

/// Says in the dialog `id` that its preview can't light the photo, which would otherwise just stay as it is.
pub(crate) fn note_no_depth_model(app: &mut PhotocraftApp, id: DialogId) {
    let Some(dialog) = app.framework.dialogs.get_mut_by_id::<HostedParamDialog>(id) else { return };
    dialog.set_notes(vec![
        Label::from(tl!("The lamp can't light the photo yet: no depth model is ready.")),
        Label::from(tl!("Choose one for Surface depth in Set up AI, then open Place Lamps again.")),
    ]);
}

/// Whether a press on the image places the lamp: the Place Lamps dialog is the top dialog.
pub(crate) fn armed(app: &PhotocraftApp) -> bool {
    top_dialog(app).is_some()
}

/// The canvas's width and height in document pixels.
fn canvas(app: &PhotocraftApp) -> Option<[f64; 2]> {
    let size = app.session.active()?.doc.size;
    Some([f64::from(size.width.max(1)), f64::from(size.height.max(1))])
}

/// Puts the lamp at `at`, in document pixels. `false` when the dialog is no longer the top one.
pub(crate) fn place(app: &mut PhotocraftApp, at: [f64; 2]) -> bool {
    let (Some(size), Some(top)) = (canvas(app), app.framework.dialogs.stack().top()) else { return false };
    let Some(dialog) = app.framework.dialogs.get_mut_by_id::<HostedParamDialog>(top).filter(|d| d.key() == Some(PLACE_LAMPS)) else {
        return false;
    };
    for (key, at, size) in [("x", at[0], size[0]), ("y", at[1], size[1])] {
        let to = (at / size).clamp(*REACH.start(), *REACH.end());
        if dialog.fields().number(key) != Some(to) {
            dialog.set_field(key, FieldValue::Number(to));
        }
    }
    true
}

/// Where the dialog's lamp stands, in document pixels, and its colour.
pub(crate) fn lamp(app: &PhotocraftApp) -> Option<([f64; 2], [f32; 3])> {
    let (fields, size) = (top_dialog(app)?.fields(), canvas(app)?);
    Some(([fields.number("x")? * size[0], fields.number("y")? * size[1]], fields.color("color").unwrap_or([1.0; 3])))
}

/// Whether the preview shows the lamp itself, so that nothing needs to be drawn over it.
pub(crate) fn lamp_is_shown(app: &PhotocraftApp) -> bool {
    top_dialog(app).is_some_and(|d| d.fields().bool("showLamp") == Some(true))
}
