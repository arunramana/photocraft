//! Filter › Distort › Blend Into Surface, and Layer › Lay on Surface: while such a dialog is the top dialog, a drag on the image moves the layer and
//! the dialog's preview blends or lays it where it lands, bent and shaded by the image under its new place.
//!
//! The drag is one of the picks a dialog arms on the canvas (`canvas_input::DialogPick::SurfaceMove`, run by the dialog
//! tool). It only writes the command's `horizontal` and `vertical` fields (whole document pixels from where the layer
//! was when the dialog opened), so the fields, the preview and OK all read one move, and OK moves and blends in one
//! history step. The fields take typed values too, so the move works from the keyboard.

use craft::ui::dialog::StackDialog as _;
use craft::ui::patterns::form_dialogs::{FieldValue, HostedParamDialog};
use photocraft_engine::surface_blend_cmds::BLEND_INTO_SURFACE;
use photocraft_engine::surface_picture_cmds::LAY_ON_SURFACE;

use crate::PhotocraftApp;

/// The commands whose dialogs move their layer this way.
pub(super) const MOVING: [&str; 2] = [BLEND_INTO_SURFACE, LAY_ON_SURFACE];
/// The commands' move fields, in document pixels.
const HORIZONTAL: &str = "horizontal";
const VERTICAL: &str = "vertical";

/// The dialog that moves its layer, when it is the top dialog.
fn top_dialog(app: &PhotocraftApp) -> Option<&HostedParamDialog> {
    let top = app.framework.dialogs.stack().top()?;
    app.framework.dialogs.get_by_id::<HostedParamDialog>(top).filter(|d| d.key().is_some_and(|key| MOVING.contains(&key)))
}

/// Whether a drag on the image moves the layer: such a dialog is the top dialog.
pub(crate) fn armed(app: &PhotocraftApp) -> bool {
    top_dialog(app).is_some()
}

/// A press on the image: the move the dialog's fields hold, which the drag carries on from. `None` when the dialog
/// isn't the top one.
pub(crate) fn press(app: &PhotocraftApp) -> Option<(i64, i64)> {
    let fields = top_dialog(app)?.fields();
    Some((fields.int(HORIZONTAL).unwrap_or(0), fields.int(VERTICAL).unwrap_or(0)))
}

/// A drag step `total` document pixels from the press, which found the move `from`: the fields move the layer that far
/// more, in whole pixels. `false` when the dialog is no longer the top one.
pub(crate) fn drag(app: &mut PhotocraftApp, from: (i64, i64), total: [f64; 2]) -> bool {
    let Some(top) = app.framework.dialogs.stack().top() else { return false };
    let Some(dialog) = app.framework.dialogs.get_mut_by_id::<HostedParamDialog>(top).filter(|d| d.key().is_some_and(|key| MOVING.contains(&key))) else {
        return false;
    };
    let to = (from.0 + total[0].round() as i64, from.1 + total[1].round() as i64);
    let fields = dialog.fields();
    if (fields.int(HORIZONTAL).unwrap_or(0), fields.int(VERTICAL).unwrap_or(0)) != to {
        dialog.set_field(HORIZONTAL, FieldValue::Int(to.0));
        dialog.set_field(VERTICAL, FieldValue::Int(to.1));
    }
    true
}
