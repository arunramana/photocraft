//! Finish with AI… in Place Lamps: the button is in the dialog, the question names the service, the model and the cost,
//! Cancel goes back to the dialog, and Send with a set-up other than the one asked about sends nothing and changes
//! nothing. No test here has a model set up, so none can send.

use egui_kittest::kittest::Queryable;
use serde_json::json;

use super::*;
use crate::dialogs::params::PARAM_FAMILIES;

fn ask(model: &str) -> Ask {
    Ask { service: "Stand-in".into(), address: "example.invalid".into(), model: model.into() }
}

type Shown = egui_kittest::Harness<'static, Box<PhotocraftApp>>;

/// The app with a small document and the Place Lamps dialog open.
fn placing() -> (Shown, DialogId) {
    let mut session = photocraft_engine::Session::new();
    session.execute("file.new", json!({"width": 40, "height": 30})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 800.0)).with_max_steps(64).build_eframe(|cc| {
        PhotocraftApp::setup_context(&cc.egui_ctx, Default::default());
        PhotocraftApp::with_context(cc.egui_ctx.clone(), session, crate::Services::default())
    });
    let id = crate::filter_dialog::open(h.state_mut(), PLACE_LAMPS).unwrap();
    h.run_steps(4);
    (h, id)
}

fn asked(app: &PhotocraftApp) -> bool {
    alerts::prompt_tagged::<PendingFinish>(app).is_some()
}

/// The dialog is open and its OK runs the preview's own light.
fn back_in_the_dialog(app: &PhotocraftApp, id: DialogId) -> bool {
    app.framework.dialogs.get_by_id::<HostedParamDialog>(id).is_some_and(|d| crate::filter_dialog::command_params(PLACE_LAMPS, d.fields())["finish"] != "ai")
}

#[test]
fn the_dialog_offers_it_and_the_button_reaches_this_family() {
    let (h, _) = placing();
    h.get_by_label("Finish with AI…");
    let family = PARAM_FAMILIES.iter().find(|family| (family.owns)(PLACE_LAMPS)).unwrap();
    assert!(family.footer.is_some());
}

#[test]
fn the_question_names_the_service_the_model_and_the_cost() {
    let (mut h, id) = placing();
    question(h.state_mut(), id, ask(PRICED));
    h.run_steps(4);
    assert!(asked(h.state()));
    for words in ["Stand-in (example.invalid)", PRICED, "4 to 5 US cents"] {
        assert!(h.query_by_label_contains(words).is_some(), "the question says {words}");
    }
}

#[test]
fn the_question_says_when_more_than_the_light_is_used() {
    let (mut h, id) = placing();
    h.get_by_label("Remove Old Light Dots (With AI)").click();
    h.run_steps(4);
    question(h.state_mut(), id, ask(PRICED));
    h.run_steps(4);
    assert!(h.query_by_label_contains("took away a small reflection").is_some());
    assert!(h.query_by_label_contains("Only the light").is_none());
}

#[test]
fn a_model_with_no_known_price_is_not_given_one() {
    let (mut h, id) = placing();
    question(h.state_mut(), id, ask("another-model"));
    h.run_steps(4);
    assert!(h.query_by_label_contains("US cents").is_none());
    assert!(h.query_by_label_contains("may charge").is_some());
}

#[test]
fn cancel_goes_back_to_the_dialog() {
    let (mut h, id) = placing();
    question(h.state_mut(), id, ask(PRICED));
    let ctx = h.ctx.clone();
    let prompt = alerts::prompt_tagged::<PendingFinish>(h.state()).unwrap();
    crate::dialogs::cancel(h.state_mut(), &ctx, prompt).unwrap();
    assert!(!asked(h.state()) && back_in_the_dialog(h.state(), id));
}

#[test]
fn send_with_another_set_up_than_asked_about_changes_nothing_and_says_so() {
    let (mut h, id) = placing();
    let past = h.state().session.active().unwrap().history.past_len();
    question(h.state_mut(), id, ask(PRICED));
    h.run_steps(4);
    h.get_by_label("Send").click();
    h.run_steps(4);
    assert!(!asked(h.state()) && back_in_the_dialog(h.state(), id));
    assert_eq!(alerts::alerts(h.state()).len(), 1, "it says why");
    assert_eq!(h.state().session.active().unwrap().history.past_len(), past);
}

/// Without the yes the run is refused; the dialog must not keep `finish` for its preview or the next open.
#[test]
fn a_refused_run_leaves_nothing_behind() {
    let (mut h, id) = placing();
    let ctx = h.ctx.clone();
    finish(h.state_mut(), &ctx, id);
    h.run_steps(2);
    let reopened = crate::filter_dialog::open(h.state_mut(), PLACE_LAMPS).unwrap();
    assert!(back_in_the_dialog(h.state(), reopened));
}
