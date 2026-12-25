//! Filter › Render › Place Lamps: "Finish with AI…" lights the photo with the model chosen for the shared AI finish tool
//! instead of the preview's own light. Desktop only.
//!
//! A model that isn't on this computer is asked about first, each time: what is sent, to whom and what it may cost. The
//! dialog stays open behind the question, so Cancel sends nothing and loses nothing; Send confirms the dialog as OK does,
//! with `finish` set. The yes covers that one run ([`relight_ai::allow_once`]). `finish` has no row in the dialog, so it
//! is neither previewed nor remembered.

use craft::ui::dialog::{DialogId, PromptAnswer, PromptChoice, StackDialog, StandardPrompt};
use craft::ui::patterns::form_dialogs::{FieldValue, HostedParamDialog};
use photocraft_engine::lamp_cmds::PLACE_LAMPS;
use photocraft_engine::relight_ai::{self, Ask};

use super::alerts;
use crate::PhotocraftApp;

/// The id of the dialog's extra button.
pub(crate) const BUTTON: &str = "finishWithAi";

/// The model whose usual price was measured: 4 to 5 US cents a photo with the options the app sends (December 2026).
const PRICED: &str = "gpt-image-2.6-sunburst";

/// What the question is about: the dialog it stands over, as opened then, and where the photo would go.
struct PendingFinish {
    dialog: DialogId,
    serial: u64,
    ask: Ask,
}

/// The family's `footer` hook: Finish with AI… runs a model on this computer at once and asks before any other.
pub(crate) fn footer(app: &mut PhotocraftApp, ctx: &egui::Context, id: DialogId, action: &str) {
    if action != BUTTON {
        return;
    }
    match relight_ai::ask() {
        Ok(Some(ask)) => question(app, id, ask),
        Ok(None) => finish(app, ctx, id),
        Err(why) => {
            alerts::alert(app, why);
        }
    }
}

/// Asks whether the photo may go to `ask`'s service, over the dialog `id`.
fn question(app: &mut PhotocraftApp, id: DialogId, ask: Ask) {
    let Some(serial) = app.framework.dialogs.open_serial(id) else { return };
    let cost = if ask.model == PRICED {
        tl!("It usually costs 4 to 5 US cents, charged to your account there.")
    } else {
        tl!("The service may charge your account for it.")
    };
    let sent = crate::i18n::fmt(
        tl!("A copy of your photo and the lamp you placed go to {service} ({address}), where {model} lights it."),
        &[("service", &ask.service), ("address", &ask.address), ("model", &ask.model)],
    );
    let dialog = app.framework.dialogs.get_by_id::<HostedParamDialog>(id);
    let used = if dialog.is_some_and(|d| d.fields().bool("removeDots") == Some(true)) {
        tl!("Its light is used, and its picture only where it took away a small reflection of the old lights.")
    } else {
        tl!("Only the light of its picture is used.")
    };
    let prompt = StandardPrompt::custom(format!("{sent} {used}\n\n{cost}"))
        .title(tl!("Send This Photo?").to_owned())
        .button(PromptChoice::Proceed, tl!("Send").to_owned())
        .button(PromptChoice::Cancel, tl!("Cancel").to_owned())
        .tag(PendingFinish { dialog: id, serial, ask });
    // Another open question is answered first; this one can be asked again.
    let _ = alerts::open_prompt_over(app, prompt, id);
}

/// The `PROMPTS` entry: Send lights the photo, anything else goes back to the dialog. `false` for another family's answer.
pub(crate) fn answer(app: &mut PhotocraftApp, ctx: &egui::Context, answer: &mut PromptAnswer) -> bool {
    let Some(PendingFinish { dialog, serial, ask }) = answer.take_tag::<PendingFinish>() else { return false };
    if answer.choice != PromptChoice::Proceed || app.framework.dialogs.open_serial(dialog) != Some(serial) {
        return true;
    }
    match relight_ai::allow_once(&ask) {
        Ok(()) => finish(app, ctx, dialog),
        Err(why) => {
            alerts::alert(app, why);
        }
    }
    true
}

/// Confirms the dialog `id` as OK does, for the AI finish.
fn finish(app: &mut PhotocraftApp, ctx: &egui::Context, id: DialogId) {
    let set = |app: &mut PhotocraftApp, to: &str| {
        if let Some(dialog) = app.framework.dialogs.get_mut_by_id::<HostedParamDialog>(id).filter(|d| StackDialog::key(*d) == Some(PLACE_LAMPS)) {
            dialog.set_field("finish", FieldValue::Text(to.into()));
        }
    };
    set(app, "ai");
    let confirmed = super::confirm(app, ctx, id);
    relight_ai::withdraw();
    if let Err(why) = confirmed {
        // The dialog stays open, for its own preview and OK.
        set(app, "none");
        alerts::alert(app, why);
    }
}

#[cfg(test)]
#[path = "lamp_finish_ui_tests.rs"]
mod tests;
