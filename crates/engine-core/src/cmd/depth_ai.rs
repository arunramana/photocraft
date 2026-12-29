//! Blend Into Surface's AI depth: how near each part of the surface is, from the model the person
//! chose for the shared Craft AI tool `surface-depth` (Depth Anything V2 Small on the built-in
//! engine), asked through the shared client. Desktop only.
//!
//! The surface goes to the model as an 8-bit RGB PNG and its depth comes back as a 16-bit
//! grayscale PNG of the same size, white the nearest. Alpha never leaves.

use craft_ai_client::{AppTools, RoleStatus};
use craft_ai_core::{ConsentLedger, InputRole, Payload};

/// The app id the launcher and the shared store know PhotoCraft by.
const APP: &str = "photocraft";
/// The shared tool's catalogue id.
pub(crate) const TOOL: &str = "surface-depth";

/// The shared AI folder the tests use instead of the person's own (set once per test run, so no
/// test reads or changes real settings).
#[cfg(test)]
pub(crate) static TEST_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// The shared client for PhotoCraft over the person's shared AI folder.
pub(super) fn tools() -> Result<AppTools, String> {
    #[cfg(test)]
    if let Some(dir) = TEST_DIR.get() {
        use craft_ai_native::{secrets::EnvStore, shared::SharedStore};
        let app = craft_ai_core::AppId::new(APP).map_err(|e| e.to_string())?;
        let shared = SharedStore::new(dir.join("connections.json"));
        let client = craft_ai_client::AiClient::new(app, shared, std::sync::Arc::new(EnvStore::with_lookup(|_| None)));
        return Ok(AppTools::with_client(client));
    }
    AppTools::standard(APP)
}

/// The model the AI depth runs, named so that another choice reads differently, or `Err` with the
/// sentence to show when it can't run now (nothing chosen for Surface depth, the chosen model
/// missing, no store). Sends nothing.
pub(crate) fn ready() -> Result<String, String> {
    chosen(TOOL)
}

/// The model chosen for the shared `tool`, as [`ready`] names it.
pub(super) fn chosen(tool: &str) -> Result<String, String> {
    match tools()?.status(tool) {
        RoleStatus::Ready(role) => Ok(format!("{:?} {:?}", role.connection, role.model)),
        RoleStatus::Unavailable { reason } => Err(reason),
    }
}

/// The depth of the surface `px` (straight RGBA `0..=1`, sRGB-encoded, `w` × `h`): one value
/// per pixel, 0 the farthest and 1 the nearest the model found.
///
/// # Errors
/// The sentence to show: the tool can't run, the job failed or was refused, or the model answered
/// with something other than a depth map of the same size.
pub(crate) fn depth(px: &[[f32; 4]], w: usize, h: usize) -> Result<Vec<f32>, String> {
    let tools = tools()?;
    let source = Payload::inline("image/png", encode(px, w, h)?).map_err(|e| e.message)?;
    let request = tools.request(TOOL).ok_or("This app can't find the Surface depth tool.")?.with_input(InputRole::Source, source);
    let plan = tools.plan(TOOL, request)?;
    // A model on this computer needs no consent; one that would send the picture away is
    // refused here with the client's own words.
    let outputs = tools.run(&plan, &ConsentLedger::default())?;
    let answer = outputs.iter().find_map(|o| match &o.payload {
        Payload::Inline { data, .. } => Some(data.as_slice()),
        _ => None,
    });
    answer.and_then(|data| decode(data, w, h)).ok_or_else(|| NOT_A_DEPTH_MAP.to_owned())
}

const NOT_A_DEPTH_MAP: &str = "The model chosen for Surface depth did not answer with a depth map of the same size.";

/// RGB of `px` as an 8-bit PNG, over black where it is transparent.
pub(super) fn encode(px: &[[f32; 4]], w: usize, h: usize) -> Result<Vec<u8>, String> {
    let fail = || "The surface could not be prepared for the depth model.".to_owned();
    let rgb: Vec<u8> = px.iter().flat_map(|p| [p[0] * p[3], p[1] * p[3], p[2] * p[3]]).map(to_byte).collect();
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

/// A grayscale PNG of exactly `w` × `h`, 8 or 16 bits, as `0..=1` per pixel; `None` for anything else.
pub(super) fn decode(data: &[u8], w: usize, h: usize) -> Option<Vec<f32>> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(data)).read_info().ok()?;
    let info = reader.info();
    let (fits, wide) =
        ((info.width as usize, info.height as usize) == (w, h) && info.color_type == png::ColorType::Grayscale, info.bit_depth == png::BitDepth::Sixteen);
    if !fits || !(wide || info.bit_depth == png::BitDepth::Eight) {
        return None;
    }
    let mut buf = vec![0; reader.output_buffer_size()?];
    reader.next_frame(&mut buf).ok()?;
    let values: Vec<f32> = if wide {
        buf.as_chunks::<2>().0.iter().take(w * h).map(|b| f32::from(u16::from_be_bytes(*b)) / 65535.0).collect()
    } else {
        buf.iter().take(w * h).map(|v| f32::from(*v) / 255.0).collect()
    };
    (values.len() == w * h).then_some(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `w` × `h` grayscale PNG of `samples` at 16 bits.
    fn grey16(w: u32, h: u32, samples: &[u16]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::Sixteen);
        let mut writer = enc.write_header().unwrap();
        writer.write_image_data(&samples.iter().flat_map(|s| s.to_be_bytes()).collect::<Vec<_>>()).unwrap();
        writer.finish().unwrap();
        out
    }

    #[test]
    fn a_depth_map_reads_back_in_order_and_one_of_another_size_is_refused() {
        let map = grey16(3, 1, &[0, 30_000, 65_535]);
        let d = decode(&map, 3, 1).unwrap();
        assert!(d[0] < d[1] && d[1] < d[2], "{d:?}");
        assert!(decode(&map, 1, 3).is_none());
        assert!(decode(&encode(&[[0.5; 4]; 3], 3, 1).unwrap(), 3, 1).is_none(), "a colour picture is not a depth map");
    }
}
