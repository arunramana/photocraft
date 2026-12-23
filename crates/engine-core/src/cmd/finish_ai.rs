//! AI finish: an effect's result given a last pass by the picture-editing model the person chose
//! for the shared Craft AI tool `ai-finish` (an edit workflow in their own ComfyUI, such as
//! FLUX.2 klein 4B, or a hosted editor), asked through the shared client. Desktop only. What the
//! app keeps from the answer is decided by [`photocraft_algo::ai_finish`].
//!
//! The picture goes to the model as an 8-bit RGB PNG whose sides are padded to whole multiples of
//! 16 (edit models work in 16-pixel blocks) by repeating its edge, and the answer is cropped back.
//! Alpha never leaves.

use craft_ai_client::{AppTools, RoleStatus};
use craft_ai_core::{ConsentLedger, InputRole, Payload};

/// The app id the launcher and the shared store know PhotoCraft by.
const APP: &str = "photocraft";
/// The shared tool's catalogue id.
pub(crate) const TOOL: &str = "ai-finish";
/// The block size the picture is padded to.
const BLOCK: usize = 16;

/// The shared AI folder the tests use instead of the person's own.
#[cfg(test)]
pub(crate) static TEST_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

#[cfg(test)]
thread_local! {
    /// The same for the tests of one thread, before [`TEST_DIR`].
    pub(crate) static TEST_THREAD_DIR: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn tools() -> Result<AppTools, String> {
    #[cfg(test)]
    if let Some(dir) = TEST_THREAD_DIR.with_borrow(Clone::clone).as_ref().or(TEST_DIR.get()) {
        use craft_ai_native::{secrets::EnvStore, shared::SharedStore};
        let app = craft_ai_core::AppId::new(APP).map_err(|e| e.to_string())?;
        let shared = SharedStore::new(dir.join("connections.json"));
        let client = craft_ai_client::AiClient::new(app, shared, std::sync::Arc::new(EnvStore::with_lookup(|_| Some("test-key".into()))));
        return Ok(AppTools::with_client(client));
    }
    AppTools::standard(APP)
}

/// `Err` with the sentence to show when the AI finish can't run now (nothing chosen for AI finish,
/// the chosen model missing, no store). Sends nothing.
pub(crate) fn ready() -> Result<(), String> {
    match tools()?.status(TOOL) {
        RoleStatus::Ready(_) => Ok(()),
        RoleStatus::Unavailable { reason } => Err(reason),
    }
}

/// The model's pass over `px` (opaque straight RGBA `0..=1`, sRGB-encoded, `w` × `h`) following
/// `instruction`, at the same size.
///
/// # Errors
/// The sentence to show: the tool can't run, the job failed or was refused (a hosted model is
/// refused here, since the app has not asked for consent to send the picture), or the model
/// answered with something other than a picture of the size sent.
pub(crate) fn finish(px: &[[f32; 4]], w: usize, h: usize, instruction: &str) -> Result<Vec<[f32; 4]>, String> {
    let tools = tools()?;
    let (pw, ph) = (w.div_ceil(BLOCK) * BLOCK, h.div_ceil(BLOCK) * BLOCK);
    let source = Payload::inline("image/png", encode(&pad(px, w, h, pw, ph), pw, ph)?).map_err(|e| e.message)?;
    let request = tools
        .request(TOOL)
        .ok_or("This app can't find the AI finish tool.")?
        .with_input(InputRole::Prompt, Payload::text(instruction))
        .with_input(InputRole::Source, source);
    let plan = tools.plan(TOOL, request)?;
    let outputs = tools.run(&plan, &ConsentLedger::default())?;
    let answer = outputs.iter().find_map(|o| match &o.payload {
        Payload::Inline { data, .. } => Some(data.as_slice()),
        _ => None,
    });
    let padded = decode(answer.ok_or(NOT_A_PICTURE)?, pw, ph)?;
    Ok((0..h).flat_map(|y| padded[y * pw..y * pw + w].to_vec()).collect())
}

const NOT_A_PICTURE: &str = "The model chosen for AI finish did not answer with a picture of the size it was sent.";

/// `px` grown to `pw` × `ph` by repeating its right column and bottom row.
fn pad(px: &[[f32; 4]], w: usize, h: usize, pw: usize, ph: usize) -> Vec<[f32; 4]> {
    (0..pw * ph).map(|i| px[(i / pw).min(h - 1) * w + (i % pw).min(w - 1)]).collect()
}

pub(super) fn encode(px: &[[f32; 4]], w: usize, h: usize) -> Result<Vec<u8>, String> {
    let fail = || "The picture could not be prepared for the AI finish model.".to_owned();
    let rgb: Vec<u8> = px.iter().flat_map(|p| [p[0], p[1], p[2]]).map(to_byte).collect();
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, u32::try_from(w).map_err(|_| fail())?, u32::try_from(h).map_err(|_| fail())?);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|_| fail())?;
    writer.write_image_data(&rgb).map_err(|_| fail())?;
    writer.finish().map_err(|_| fail())?;
    Ok(out)
}

fn to_byte(v: f32) -> u8 {
    (if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 } * 255.0).round() as u8
}

/// An 8-bit RGB or RGBA PNG of exactly `w` × `h`, as opaque RGBA `0..=1`.
fn decode(data: &[u8], w: usize, h: usize) -> Result<Vec<[f32; 4]>, String> {
    decode_any(data).filter(|(_, size)| *size == (w, h)).map(|(px, _)| px).ok_or_else(|| NOT_A_PICTURE.to_owned())
}

/// A picture as straight RGBA `0..=1`, sRGB-encoded, and its width and height.
pub(crate) type Picture = (Vec<[f32; 4]>, (usize, usize));

/// The largest answer read, in pixels a side: well above what a model draws.
const MAX_SIDE: u32 = 8192;

/// An RGB or RGBA PNG as an opaque picture.
pub(super) fn decode_any(data: &[u8]) -> Option<Picture> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    if info.width.max(info.height) > MAX_SIDE {
        return None;
    }
    let size = (info.width as usize, info.height as usize);
    let mut buf = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buf).ok()?;
    let channels = match frame.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        _ => return None,
    };
    let px: Vec<[f32; 4]> =
        buf[..frame.buffer_size()].chunks_exact(channels).map(|p| [f32::from(p[0]) / 255.0, f32::from(p[1]) / 255.0, f32::from(p[2]) / 255.0, 1.0]).collect();
    (px.len() == size.0 * size.1).then_some((px, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_round_trips_through_the_padding_and_one_of_another_size_is_refused() {
        let px: Vec<[f32; 4]> = (0..20 * 9).map(|i| [(i % 20) as f32 / 19.0, (i / 20) as f32 / 8.0, 0.5, 1.0]).collect();
        let padded = pad(&px, 20, 9, 32, 16);
        let back = decode(&encode(&padded, 32, 16).unwrap(), 32, 16).unwrap();
        let cropped: Vec<[f32; 4]> = (0..9).flat_map(|y| back[y * 32..y * 32 + 20].to_vec()).collect();
        assert!(cropped.iter().zip(&px).all(|(a, b)| (0..3).all(|c| (a[c] - b[c]).abs() < 0.01)), "the picture survives");
        assert!(decode(&encode(&padded, 32, 16).unwrap(), 20, 9).is_err(), "an answer of another size is refused");
    }
}
