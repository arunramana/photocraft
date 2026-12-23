//! Filter › Render › Place Lamps: lights the active pixel layer with up to [`MAX_LAMPS`] lamps placed
//! in the photo, which cast shadows ([`photocraft_algo::lamps`]).
//!
//! The shape of the photo comes from a depth map by the model the person chose for the shared Craft
//! AI tool "Surface depth" (desktop only; see `depth_ai`), measured on a reduced copy of the layer.
//! The last photo's shape is kept, so only the first preview waits for the model and a lamp can be
//! dragged live. The light multiplies the layer's own pixels; nothing is drawn.
//!
//! One lamp is given by the plain params, as the dialog has them, or any number of them by `lights`,
//! a list whose entries take the same names.

use std::hash::Hasher as _;
use std::sync::{Arc, Mutex, PoisonError};

use photocraft_algo::lamps::{Lamp, Scene};
use photocraft_algo::resample::{Resample, resize_surface_in_canvas};
use photocraft_color::convert::srgb_to_linear;
use photocraft_color::{ColorMode, SampleType};
use photocraft_doc::LayerContent;
use photocraft_geom::Rect;
use photocraft_raster::{Surface, from_rgba_into};
use serde_json::{Value, json};

use crate::commands::CommandSpec;
use crate::{EngineError, Result, Session, lens_cmds};

pub const PLACE_LAMPS: &str = "filter.render.placeLamps";

const LABEL: &str = "Place Lamps";

/// The most lamps in one photo.
const MAX_LAMPS: usize = 3;
/// The longer side of the copy the scene is measured on, at most. The model looks at the image
/// smaller still, and the light is lined up with the full photo's edges.
const SCENE_SIDE: u32 = 800;
/// Rows of the layer lit at a time.
const BAND: i32 = 256;

fn bad(msg: String) -> EngineError {
    EngineError::BadParams { cmd: PLACE_LAMPS.into(), msg }
}

/// The number `key` of the lamp `p`, `default` when absent, refused outside `range`.
fn number(p: &Value, key: &str, default: f32, range: std::ops::RangeInclusive<f32>) -> Result<f32> {
    let Some(v) = p.get(key) else { return Ok(default) };
    let v = v.as_f64().map(|v| v as f32).filter(|v| range.contains(v));
    v.ok_or_else(|| bad(format!("\"{key}\" must be a number from {} to {}", range.start(), range.end())))
}

/// The lamp's colour as linear RGB: `#rrggbb`, or three linear values from 0 to 1. White when absent.
fn color(p: &Value) -> Result<[f32; 3]> {
    let read = match p.get("color") {
        None => Some([1.0; 3]),
        Some(Value::String(hex)) => crate::commands::parse_hex(hex).map(|c| [c[0], c[1], c[2]].map(srgb_to_linear)),
        Some(Value::Array(v)) => {
            let v: Vec<f32> = v.iter().filter_map(Value::as_f64).map(|v| v as f32).filter(|v| (0.0..=1.0).contains(v)).collect();
            v.try_into().ok()
        }
        Some(_) => None,
    };
    read.ok_or_else(|| bad("\"color\" must be #rrggbb or three numbers from 0 to 1".into()))
}

fn lamp(p: &Value) -> Result<Lamp> {
    if p.get("kind").is_some_and(|kind| kind != "point") {
        return Err(bad("a lamp's \"kind\" must be \"point\"".into()));
    }
    Ok(Lamp {
        x: number(p, "x", 0.3, -0.5..=1.5)?,
        y: number(p, "y", 0.25, -0.5..=1.5)?,
        height: number(p, "height", 0.5, 0.01..=2.0)?,
        color: color(p)?,
        // Half is a normal exposure, so there is as much room above it as below.
        power: number(p, "intensity", 50.0, 0.0..=100.0)? / 50.0,
        size: 0.02 + 0.003 * number(p, "diffusion", 20.0, 0.0..=100.0)?,
    })
}

fn lamps(p: &Value) -> Result<Vec<Lamp>> {
    match p.get("lights") {
        None | Some(Value::Null) => Ok(vec![lamp(p)?]),
        Some(Value::Array(lights)) if (1..=MAX_LAMPS).contains(&lights.len()) && lights.iter().all(Value::is_object) => lights.iter().map(lamp).collect(),
        Some(_) => Err(bad(format!("\"lights\" must be a list of 1 to {MAX_LAMPS} lamps"))),
    }
}

/// The scene last measured, kept while the lamps in it move.
struct Measured {
    /// The photo and the model its depth is of.
    of: u64,
    scene: Arc<Scene>,
}

static LAST_SCENE: Mutex<Option<Measured>> = Mutex::new(None);

/// The scene in `px` (`w` × `h`), by `model`'s depth of it. `measure` runs the model, only when
/// `last` is of another photo or model; a caller that finds one being measured waits for it.
fn scene_of(
    last: &Mutex<Option<Measured>>,
    px: &[[f32; 4]],
    (w, h): (usize, usize),
    linear: bool,
    model: &str,
    measure: impl FnOnce() -> Result<Vec<f32>>,
) -> Result<Arc<Scene>> {
    let mut hash = std::hash::DefaultHasher::new();
    hash.write(model.as_bytes());
    hash.write_usize(w);
    for v in px.iter().flatten() {
        hash.write_u32(v.to_bits());
    }
    let of = hash.finish();
    let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(kept) = last.as_ref().filter(|kept| kept.of == of) {
        return Ok(Arc::clone(&kept.scene));
    }
    let scene = Scene::from_depth(px, &measure()?, w, h, linear).map(Arc::new);
    let scene = scene.ok_or_else(|| EngineError::Other("The shape of this photo could not be measured.".into()))?;
    *last = Some(Measured { of, scene: Arc::clone(&scene) });
    Ok(scene)
}

/// `surf`, a layer of an image that fills `canvas`, lit by `lamps` over `keep` of its own light.
/// `scene` finds the scene in a reduced copy of it, given the copy's size and whether it is linear.
fn light_surface(
    surf: &Surface,
    canvas: Rect,
    lamps: &[Lamp],
    keep: f32,
    scene: impl FnOnce(&[[f32; 4]], (usize, usize), bool) -> Result<Arc<Scene>>,
) -> Result<Surface> {
    let area = surf.content_bounds();
    if area.is_empty() {
        return Ok(surf.clone());
    }
    let fmt = surf.format();
    let linear = fmt.sample == SampleType::F32;
    let (w, h) = (canvas.width(), canvas.height());
    let zoom = (f64::from(SCENE_SIDE) / f64::from(w.max(h).max(1))).min(1.0);
    let small = Rect::new(0, 0, (f64::from(w) * zoom).round().max(1.0) as i32, (f64::from(h) * zoom).round().max(1.0) as i32);
    let size = (small.width() as usize, small.height() as usize);
    let mut seen = vec![[0.0f32; 4]; size.0 * size.1];
    if zoom < 1.0 {
        let (sx, sy) = (f64::from(small.width()) / f64::from(w), f64::from(small.height()) / f64::from(h));
        resize_surface_in_canvas(surf, sx, sy, Resample::Bilinear, canvas).read_rgba_into(small, &mut seen);
    } else {
        surf.read_rgba_into(small, &mut seen);
    }
    let light = scene(&seen, size, linear)?.light(lamps, keep);

    let mut out = surf.clone();
    for y in (area.y0..area.y1).step_by(BAND as usize) {
        let band = Rect::new(area.x0, y, area.x1, (y + BAND).min(area.y1));
        let mut px = vec![[0.0f32; 4]; band.width() as usize * band.height() as usize];
        surf.read_rgba_into(band, &mut px);
        light.apply(&mut px, band, (w, h), linear);
        let mut data = vec![0.0f32; px.len() * fmt.channels()];
        for (p, o) in px.iter().zip(data.chunks_exact_mut(fmt.channels())) {
            from_rgba_into(&fmt, *p, o);
        }
        out.write_region_par(band, &data);
    }
    out.prune();
    Ok(out)
}

fn place_lamps(s: &mut Session, p: &Value) -> Result<Value> {
    let d = s.active().ok_or(EngineError::NoDocument)?;
    let id = crate::commands::layer_param(s, p)?;
    if d.doc.layer(id).is_some_and(|l| matches!(l.content, LayerContent::Smart(_))) {
        return Err(bad(NEEDS_PIXELS.into()));
    }
    let lamps = lamps(p)?;
    let keep = number(p, "ambient", 30.0, 0.0..=100.0)? / 100.0;
    let model = ai_ready()?;
    let count = lamps.len();
    lens_cmds::try_run_filter(
        s,
        PLACE_LAMPS,
        LABEL,
        p,
        p.clone(),
        false,
        // On the worker: the first time, the model takes a second or two.
        move |surf, canvas| {
            light_surface(surf, canvas, &lamps, keep, |px, (w, h), linear| scene_of(&LAST_SCENE, px, (w, h), linear, &model, || ai_depth(px, w, h, linear)))
        },
        move |id, ms| json!({ "layer": id.0, "lamps": count, "ms": ms }),
    )
}

/// The model that measures the depth, or `Err` saying why it can't, before anything starts.
#[cfg(not(target_arch = "wasm32"))]
fn ai_ready() -> Result<String> {
    crate::cmd::depth_ai::ready().map_err(|reason| {
        EngineError::Other(format!(
            "Place Lamps needs a depth model, and none is ready. Choose one for Surface depth in Set up AI, or use Relight, which needs none. ({reason})"
        ))
    })
}

/// The browser build has no model to run.
#[cfg(target_arch = "wasm32")]
fn ai_ready() -> Result<String> {
    Err(EngineError::Other("Place Lamps needs the desktop app; Relight works here".into()))
}

/// Whether a depth model is ready, so the dialog can say at once when none is.
pub fn has_depth_model() -> bool {
    ai_ready().is_ok()
}

/// The depth of the image `px` (`w` × `h`), which the model takes sRGB-encoded.
#[cfg(not(target_arch = "wasm32"))]
fn ai_depth(px: &[[f32; 4]], w: usize, h: usize, linear: bool) -> Result<Vec<f32>> {
    let encoded =
        linear.then(|| px.iter().map(|p| [0, 1, 2, 3].map(|c| if c < 3 { photocraft_color::convert::linear_to_srgb(p[c]) } else { p[c] })).collect::<Vec<_>>());
    crate::cmd::depth_ai::depth(encoded.as_deref().unwrap_or(px), w, h).map_err(EngineError::Other)
}

#[cfg(target_arch = "wasm32")]
fn ai_depth(_: &[[f32; 4]], _: usize, _: usize, _: bool) -> Result<Vec<f32>> {
    ai_ready().map(|_| Vec::new())
}

const NEEDS_PIXELS: &str = "Place Lamps needs a pixel layer: rasterize the smart object first";

/// A pixel layer in an RGB or Grayscale document.
fn enabled(s: &Session) -> std::result::Result<(), String> {
    crate::filters::has_filterable_layer(s)?;
    let d = s.active().ok_or("no document open")?;
    if d.active_layer.and_then(|id| d.doc.layer(id)).is_some_and(|l| matches!(l.content, LayerContent::Smart(_))) {
        return Err(NEEDS_PIXELS.into());
    }
    match d.doc.mode {
        ColorMode::Rgb | ColorMode::Grayscale => Ok(()),
        m => Err(format!("Place Lamps needs an RGB or Grayscale document (this one is {m:?})")),
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: PLACE_LAMPS,
        label: "Place Lamps…",
        menu: &["Filter", "Render"],
        shortcut: None,
        params: r##"{"x":-0.5..1.5=0.3,"y":-0.5..1.5=0.25,"height":0.01..2=0.5,"color":color=#ffffff,"intensity":0..100=50,"diffusion":0..100=20,"ambient":0..100=30,"layer":id?,"lights":json} (x, y: where the lamp stands, as fractions of the canvas, also outside it; height: 0.3 is level with the nearest thing, less is farther back, more is nearer the camera; diffusion: how soft its shadows are; ambient: how much of the photo's own light stays; lights: 1 to 3 lamps with the same names in place of the single one; needs the model chosen for the shared Surface depth tool, desktop only, and is refused in words when none is set up)"##,
        enabled,
        run: place_lamps,
        journal: true,
    }]
}

#[cfg(test)]
#[path = "lamp_cmds_tests.rs"]
mod tests;
