//! Layer › Lay on Surface: the rows of its dialog, what the dialog says about the models it needs, and
//! what the status line says when the picture could not go behind things. A drag on the image moves the picture
//! (`surface_blend_drag`).

use craft::ui::dialog::DialogId;
use craft::ui::patterns::form_dialogs::{HostedParamDialog, Param, ParamKind};
use craft::ui::runtime::env::{Label, UnitKind};
use photocraft_engine::surface_picture_cmds::{LAY_ON_SURFACE, MOVES};
use serde_json::Value;

use crate::PhotocraftApp;

/// The dialog's rows in plain words. Where the picture goes and how it is turned is for this picture alone, so it is
/// not remembered.
pub(crate) fn rows(params: &mut Vec<Param>) {
    params.retain(|p| !matches!(p.key.as_str(), "at" | "layer"));
    for p in params {
        let label = match p.key.as_str() {
            "ink" => tl!("Tattoo (Ink in Skin)"),
            "scale" => tl!("Size"),
            "turn" => tl!("Turn"),
            "depth" => tl!("Depth"),
            "bends" => tl!("Bends"),
            "behind" => tl!("Goes Behind Things"),
            "shadows" => tl!("Shadows Fall on It"),
            _ => "",
        };
        if !label.is_empty() {
            p.label = Label::from(label);
        }
        match p.key.as_str() {
            "scale" | "depth" | "bends" => *p = p.clone().decimals(0).unit(UnitKind::Percent),
            "turn" => *p = p.clone().decimals(0).unit(UnitKind::Degrees).not_remembered(),
            // Ink takes the light of the skin it is in.
            "shadows" => *p = p.clone().visible_when("ink", false),
            key if MOVES.contains(&key) => {
                if let ParamKind::Range { min, max, .. } = p.kind {
                    p.kind = ParamKind::int(Some(min as i64), Some(max as i64), 0);
                }
                *p = p.clone().unit(UnitKind::Pixels).not_remembered();
            }
            _ => {}
        }
    }
}

/// Says in the dialog `id` how to move the picture, and what it can't do without the models for the depth and for
/// `outlines`.
pub(crate) fn note(app: &mut PhotocraftApp, id: DialogId, (depth, outlines): (bool, bool)) {
    let Some(dialog) = app.framework.dialogs.get_mut_by_id::<HostedParamDialog>(id) else { return };
    // Short lines: a dialog is as wide as its widest one, and it covers the image.
    let mut notes = Vec::new();
    if depth {
        notes.extend([tl!("Drag on the image to move the picture."), tl!("The first look at a photo takes a few seconds.")]);
        if !outlines {
            notes.extend([tl!("It won't stop at a sleeve or go behind things."), tl!("Choose a model for Select subject in Set up AI.")]);
        }
    } else {
        notes.extend([tl!("It can't be laid yet: no depth model is ready."), tl!("Choose one for Surface depth in Set up AI.")]);
    }
    dialog.set_notes(notes.into_iter().map(Label::from).collect());
}

/// After `command` ran with this `answer`: the status line says when the picture may cover things in front of it.
pub(crate) fn landed(app: &mut PhotocraftApp, command: &str, answer: &Value) {
    if command != LAY_ON_SURFACE {
        return;
    }
    if let Some(why) = answer.get("notBehind").and_then(Value::as_str) {
        app.ui.status = crate::i18n::fmt(tl!("Laid, but it may cover things in front of it: {reason}"), &[("reason", why)]);
        app.ui.status_error = false;
    }
}
