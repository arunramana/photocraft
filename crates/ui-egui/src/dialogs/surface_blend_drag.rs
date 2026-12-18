//! Filter › Distort › Blend Into Surface: while its dialog is the top dialog, a drag on the image moves the layer and
//! the dialog's preview blends it where it lands, re-bending and re-shading it over the image under its new place.
//!
//! The drag is one of the picks a dialog arms on the canvas (`canvas_input::DialogPick::SurfaceMove`, run by the dialog
//! tool). It only writes the command's `horizontal` and `vertical` fields (whole document pixels from where the layer
//! was when the dialog opened), so the fields, the preview and OK all read one move, and OK moves and blends in one
//! history step. The fields take typed values too, so the move works from the keyboard.

use craft::ui::dialog::StackDialog as _;
use craft::ui::patterns::form_dialogs::{FieldValue, HostedParamDialog};
use photocraft_engine::surface_blend_cmds::BLEND_INTO_SURFACE;

use crate::PhotocraftApp;

/// The command's move fields, in document pixels.
const HORIZONTAL: &str = "horizontal";
const VERTICAL: &str = "vertical";

/// The Blend Into Surface dialog, when it is the top dialog.
fn top_dialog(app: &PhotocraftApp) -> Option<&HostedParamDialog> {
    let top = app.framework.dialogs.stack().top()?;
    app.framework.dialogs.get_by_id::<HostedParamDialog>(top).filter(|d| d.key() == Some(BLEND_INTO_SURFACE))
}

/// Whether a drag on the image moves the layer: the Blend Into Surface dialog is the top dialog.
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
    let Some(dialog) = app.framework.dialogs.get_mut_by_id::<HostedParamDialog>(top).filter(|d| d.key() == Some(BLEND_INTO_SURFACE)) else {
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
