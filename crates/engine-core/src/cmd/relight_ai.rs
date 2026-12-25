//! Place Lamps' AI finish: the photo lit by the picture-editing model the person chose for the
//! shared Craft AI tool `ai-finish`, asked through the shared client. Desktop only. What the app
//! keeps from the answer is only its light ([`photocraft_algo::relit`]).
//!
//! The model gets the photo, a small copy of it under the free preview's lamps as a sketch of the
//! wanted light, and the lamps in words. Alpha never leaves.
//!
//! A model that isn't on this computer gets nothing until the person has agreed to that one send:
//! [`ask`] says what would go where, [`allow_once`] records the yes, and [`relight`] uses it up. A
//! script, an action or Last Filter has no yes to use, so it is refused in words.

use std::sync::{Mutex, PoisonError};

use craft_ai_core::{ConsentLedger, Disclosure, InputRole, Payload, Request};
use photocraft_algo::lamps::Lamp;
use serde_json::{Value, json};

pub(crate) use super::finish_ai::Picture;
use super::finish_ai::{TOOL, decode_any, encode, tools};

/// The yes to one send, waiting for it.
static ALLOWED: Mutex<Option<ConsentLedger>> = Mutex::new(None);

/// What the person is asked before a photo leaves this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// The name the person gave the connection, and where it is.
    pub service: String,
    pub address: String,
    pub model: String,
}

/// What the model is asked to do, with the lamps in place of `{lamps}`.
const INSTRUCTION: &str = "Relight the first image as if it were lit mainly by {lamps}. Change only the light: brightness, colour of light, soft natural \
shadows and highlights. Remove the light and shadows of the original lighting where they disagree with the new lamp. The second image is a rough sketch of \
the wanted light direction, colour and shadow positions; it has smudges and halos, so do not copy its flaws. Keep everything else in the first image exactly \
as it is: same framing, same positions and shapes, same face, expression, hair, clothing, lettering, texture, objects and materials. Do not add, remove, \
move, sharpen, smooth or repaint anything. The lamps themselves are not visible: do not draw them. Photorealistic, like the same camera shot with a different \
lamp.";

/// What is added to [`INSTRUCTION`] when the old lamps' reflections are to go: each after the sentence
/// before it, the second in place of its first words.
const NO_DOTS: [(&str, &str); 2] = [
    (
        "where they disagree with the new lamp. ",
        "where they disagree with the new lamp. Shiny surfaces in the first image show many small bright white dots and streaks: reflections of the old \
         lights. Remove every one of them and show the clean surface underneath, in its own colour. Do not mistake painted patterns, white markings or \
         lettering for reflections: keep those. ",
    ),
    ("Do not add, ", "Apart from those reflections, do not add, "),
];

/// The colour of a lamp in a word; near-white has none of its own.
fn color_word([r, g, b]: [f32; 3]) -> &'static str {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let spread = max - min;
    if spread <= 0.15 * max {
        return "neutral white";
    }
    // Sixths of the colour wheel, from red.
    let hue = match max {
        m if m == r => ((g - b) / spread).rem_euclid(6.0),
        m if m == g => (b - r) / spread + 2.0,
        _ => (r - g) / spread + 4.0,
    };
    match hue {
        // A lamp of a bright room is orange to a camera, and people call it warm.
        h if (0.1..1.2).contains(&h) && min > 0.05 * max => "warm",
        h if (0.35..0.8).contains(&h) => "orange",
        h if (0.8..1.4).contains(&h) => "yellow",
        h if (1.4..2.6).contains(&h) => "green",
        h if (2.6..3.4).contains(&h) => "cyan",
        h if (3.4..4.4).contains(&h) => "blue",
        h if (4.4..5.6).contains(&h) => "purple",
        _ => "red",
    }
}

/// One lamp in words: how bright, its colour and where it stands.
fn lamp_in_words(lamp: &Lamp) -> String {
    let level = match lamp.power {
        p if p < 0.6 => "dim ",
        p if p > 1.5 => "bright ",
        _ => "",
    };
    let height = match lamp.y {
        y if y < 0.33 => "near the top",
        y if y < 0.67 => "about halfway up",
        _ => "near the bottom",
    };
    let across = match lamp.x {
        x if x < 0.33 => "on the left",
        x if x < 0.67 => "in the middle",
        _ => "on the right",
    };
    let place = match (lamp.x, lamp.y) {
        (x, _) if x < 0.0 => format!("just outside the frame on the left, {height}"),
        (x, _) if x > 1.0 => format!("just outside the frame on the right, {height}"),
        (_, y) if y < 0.0 => format!("just above the frame, {across}"),
        (_, y) if y > 1.0 => format!("just below the frame, {across}"),
        _ => format!("inside the picture {across}, {height}"),
    };
    let depth = match lamp.height {
        h if h < 0.2 => ", among the things farther back",
        h if h > 0.8 => ", close to the camera",
        _ => "",
    };
    format!("a {level}{} lamp {place}{depth}", color_word(lamp.color))
}

/// What the model is asked for: the light of `lamps`, and the photo `without_dots`.
fn instruction(lamps: &[Lamp], without_dots: bool) -> String {
    let words: Vec<String> = lamps.iter().filter(|l| l.power > 0.0).map(lamp_in_words).collect();
    let words = if words.is_empty() { "no lamp at all, a dark room".to_owned() } else { words.join(", and ") };
    let asked = INSTRUCTION.replace("{lamps}", &words);
    if without_dots { NO_DOTS.iter().fold(asked, |asked, (from, to)| asked.replace(from, to)) } else { asked }
}

/// The size to ask an OpenAI image model for: the shape of a `w` × `h` photo in whole blocks of 16
/// pixels, about 0.85 megapixels. More would cost more, and only its light is kept.
fn answer_size(w: usize, h: usize) -> String {
    let shape = (w as f64 / h.max(1) as f64).clamp(1.0 / 2.9, 2.9);
    let blocks = 850_000.0 / 256.0;
    let across = (blocks * shape).sqrt().round();
    format!("{}x{}", across * 16.0, (blocks / across).round() * 16.0)
}

/// The options `model` takes. Others run as they are set up.
fn options(model: &str, w: usize, h: usize) -> Vec<(&'static str, Value)> {
    let model = model.to_ascii_lowercase();
    if !model.contains("gpt-image") {
        return Vec::new();
    }
    if !(model.contains("gpt-image-2.5") || model.contains("gpt-image-2.6")) {
        return vec![("quality", json!("medium"))];
    }
    // Planning more than this changes more than the light.
    vec![("quality", json!("medium")), ("size", json!(answer_size(w, h))), ("complexity", json!("low"))]
}

/// `request` for the AI finish of a `w` × `h` photo, for the model the person chose.
fn request(source: Payload, sketch: Payload, instruction: &str, (w, h): (usize, usize)) -> Result<Request, String> {
    let tools = tools()?;
    let model = match tools.status(TOOL) {
        craft_ai_client::RoleStatus::Ready(role) => role.model.to_string(),
        craft_ai_client::RoleStatus::Unavailable { reason } => return Err(reason),
    };
    let mut request = tools
        .request(TOOL)
        .ok_or("This app can't find the AI finish tool.")?
        .with_input(InputRole::Prompt, Payload::text(instruction))
        .with_input(InputRole::Source, source)
        .with_input(InputRole::Reference, sketch);
    for (key, value) in options(&model, w, h) {
        request = request.with_param(key, value);
    }
    Ok(request)
}

/// Where a photo would go, or `None` when the chosen model runs on this computer. Sends nothing.
fn destination() -> Result<Option<(Ask, Disclosure)>, String> {
    // Consent covers kinds of data, not one picture, so a dot stands for the photo.
    let dot = || Payload::inline("image/png", encode(&[[0.0; 4]], 1, 1)?).map_err(|e| e.message);
    let plan = tools().and_then(|tools| tools.plan(TOOL, request(dot()?, dot()?, "light", (1, 1))?));
    let plan = plan.map_err(|reason| format!("The AI finish isn't ready ({reason}). Choose a model for AI finish in Set up AI."))?;
    if !plan.needs_consent(&ConsentLedger::default()) {
        return Ok(None);
    }
    let disclosure = plan.disclosure().clone();
    let ask = Ask { service: plan.connection_label().to_owned(), address: disclosure.destination.clone(), model: plan.model().to_string() };
    Ok(Some((ask, disclosure)))
}

/// What the person must agree to before the chosen model lights a photo, or `None` when it runs on
/// this computer. Sends nothing.
///
/// # Errors
/// The sentence to show when the model can't run: none is chosen, or it takes no sketch.
pub fn ask() -> Result<Option<Ask>, String> {
    Ok(destination()?.map(|(ask, _)| ask))
}

/// Records the person's yes to `asked`, for the next AI finish alone.
///
/// # Errors
/// The sentence to show when the photo would no longer go where the person was asked about.
pub fn allow_once(asked: &Ask) -> Result<(), String> {
    match destination()? {
        Some((ask, disclosure)) if ask == *asked => {
            let mut ledger = ConsentLedger::default();
            ledger.grant(&disclosure);
            *ALLOWED.lock().unwrap_or_else(PoisonError::into_inner) = Some(ledger);
            Ok(())
        }
        _ => Err("The model for AI finish was changed since you were asked, so nothing was sent. Please try again.".into()),
    }
}

/// Forgets a yes that no run took, when the run it was given for was refused before it began.
pub fn withdraw() {
    take_allowed();
}

/// The person's yes, if they gave one that nothing has used yet. It is gone afterwards.
pub(crate) fn take_allowed() -> ConsentLedger {
    ALLOWED.lock().unwrap_or_else(PoisonError::into_inner).take().unwrap_or_default()
}

/// `Err` with the sentence to show when the chosen model can't run now, or would send the photo away
/// without the yes in `allowed`. Sends nothing.
pub(crate) fn ready(allowed: &ConsentLedger) -> Result<(), String> {
    match destination()? {
        Some((ask, disclosure)) if allowed.needs_consent(&disclosure, now()) => Err(needs_yes(&ask.service)),
        _ => Ok(()),
    }
}

/// Unix seconds.
fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn needs_yes(service: &str) -> String {
    format!("This would send the photo to {service}, which needs your yes each time: use Finish with AI… in the Place Lamps dialog.")
}

/// `photo` lit by `lamps` as the chosen model sees it, at the size the model chose. `sketch` is a
/// small copy under the free preview's light. `without_dots` also asks it to leave out the small
/// reflections of the old lamps. `allowed` is the person's yes, from [`take_allowed`].
///
/// # Errors
/// The sentence to show: the tool can't run, the person hasn't agreed, the job failed, or the model
/// answered with something other than a picture.
pub(crate) fn relight(photo: &Picture, sketch: &Picture, lamps: &[Lamp], without_dots: bool, allowed: &ConsentLedger) -> Result<Picture, String> {
    let png = |(px, (w, h)): &Picture| Payload::inline("image/png", encode(px, *w, *h)?).map_err(|e| e.message);
    let tools = tools()?;
    let plan = tools.plan(TOOL, request(png(photo)?, png(sketch)?, &instruction(lamps, without_dots), photo.1)?)?;
    if plan.needs_consent(allowed) {
        return Err(needs_yes(plan.connection_label()));
    }
    let outputs = tools.run(&plan, allowed)?;
    let answer = outputs.iter().find_map(|o| match &o.payload {
        Payload::Inline { data, .. } => Some(data.as_slice()),
        _ => None,
    });
    decode_any(answer.ok_or(NOT_A_PICTURE)?).ok_or_else(|| NOT_A_PICTURE.to_owned())
}

const NOT_A_PICTURE: &str = "The model chosen for AI finish did not answer with a picture.";

#[cfg(test)]
#[path = "relight_ai_tests.rs"]
pub(crate) mod tests;
