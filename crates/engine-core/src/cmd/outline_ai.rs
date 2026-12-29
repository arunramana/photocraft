//! The outline of the thing at a spot of a photo, from the model the person chose for the shared Craft AI tool
//! `select-subject` (SAM 2.1 on the built-in engine), asked through the shared client. Desktop only.
//!
//! The photo goes to the model as [`super::depth_ai`] sends it. The built-in model looks at it once and
//! answers further spots on the same photo quickly.

use craft_ai_client::AppTools;
use craft_ai_core::segment::{Click, with_clicks};
use craft_ai_core::{ConsentLedger, InputRole, Payload};

use super::depth_ai::{chosen, decode, encode, tools};

/// The shared tool's catalogue id.
const TOOL: &str = "select-subject";

/// The model that outlines things, or `Err` with the sentence to show when none can run now. Sends nothing.
pub(super) fn ready() -> Result<String, String> {
    chosen(TOOL)
}

/// A photo ready to be asked about.
pub(super) struct Outliner {
    tools: AppTools,
    photo: Payload,
    size: (usize, usize),
}

impl Outliner {
    /// `px` is straight RGBA `0..=1`, sRGB-encoded, `w` × `h`.
    pub(super) fn new(px: &[[f32; 4]], w: usize, h: usize) -> Result<Outliner, String> {
        let photo = Payload::inline("image/png", encode(px, w, h)?).map_err(|e| e.message)?;
        Ok(Outliner { tools: tools()?, photo, size: (w, h) })
    }

    /// How much of every pixel the thing at (`x`, `y`) covers, `0..=1`; the spot is a share of the width and of
    /// the height.
    ///
    /// # Errors
    /// The sentence to show: the tool can't run, the job failed or was refused, or the model answered with
    /// something other than a mask of the same size.
    pub(super) fn at(&self, x: f32, y: f32) -> Result<Vec<f32>, String> {
        let request = self.tools.request(TOOL).ok_or("This app can't find the Select subject tool.")?;
        let request = with_clicks(request.with_input(InputRole::Source, self.photo.clone()), &[Click { x, y, positive: true }]);
        let plan = self.tools.plan(TOOL, request)?;
        // As for the depth, a model that would send the photo away is refused here.
        let outputs = self.tools.run(&plan, &ConsentLedger::default())?;
        let mask = outputs.iter().find_map(|o| match &o.payload {
            Payload::Inline { data, .. } => decode(data, self.size.0, self.size.1),
            _ => None,
        });
        mask.ok_or_else(|| "The model chosen for Select subject did not answer with a mask of the same size.".to_owned())
    }
}
