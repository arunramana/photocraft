//! Filter › Render › Place Lamps: lights the active pixel layer with up to [`MAX_LAMPS`] lamps placed
//! in the photo, which cast shadows ([`photocraft_algo::lamps`]).
//!
//! The shape of the photo comes from a depth map by the model the person chose for the shared Craft
//! AI tool "Surface depth" (desktop only; see `depth_ai`), measured on a reduced copy of the layer.
//! The last photo's shape is kept, so only the first preview waits for the model and a lamp can be
//! dragged live. The light multiplies the layer's own pixels; nothing is drawn, unless `showLamp`
//! asks for the lamps themselves: bulbs with a glow, hidden by what is nearer, which they outline, or
//! `mist` for air that shows their light.
//!
//! `finish` asks the model the person chose for the shared Craft AI tool "AI finish" for the light
//! instead (`ai`, desktop only; see `relight_ai`): it gets the photo and the lamps, and only the
//! light of its answer is used ([`photocraft_algo::relit`]), over as much of the photo's own light as
//! `ambient` keeps, so lamps lit in the photo stay lit. `removeDots` also asks it to leave out the
//! small reflections of the old lamps, and shows its picture at those spots.
//!
//! One lamp is given by the plain params, as the dialog has them, or any number of them by `lights`,
//! a list whose entries take the same names.

use std::hash::Hasher as _;
use std::sync::{Arc, Mutex, PoisonError};

use photocraft_algo::lamps::{Glow, Lamp, Mist, Scene};
#[cfg(not(target_arch = "wasm32"))]
use photocraft_algo::relit::Relit;
use photocraft_algo::resample::{Resample, resize_surface_in_canvas};
use photocraft_color::convert::srgb_to_linear;
use photocraft_color::{ColorMode, SampleType};
use photocraft_doc::{DocId, LayerContent, LayerId};
use photocraft_geom::Rect;
use photocraft_raster::{Surface, from_rgba_into};
use serde_json::{Value, json};

#[cfg(not(target_arch = "wasm32"))]
use super::relight_ai::{self, Picture};
use crate::commands::CommandSpec;
use crate::{EngineError, Result, Session, lens_cmds};

pub const PLACE_LAMPS: &str = "filter.render.placeLamps";

const LABEL: &str = "Place Lamps";

/// The most lamps in one photo.
const MAX_LAMPS: usize = 3;
/// The longer side of the copy the scene is measured on, at most. The model looks at the image
/// smaller still, and the light is lined up with the full photo's edges.
const SCENE_SIDE: u32 = 800;
/// The longer side of the copy the AI finish lights, at most, and of the sketch it goes by.
#[cfg(not(target_arch = "wasm32"))]
const AI_SIDE: u32 = 1280;
#[cfg(not(target_arch = "wasm32"))]
const SKETCH_SIDE: u32 = 384;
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
        height: number(p, "height", 0.5, -0.3..=2.0)?,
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

/// What a run lights a photo with.
struct Lighting {
    lamps: Vec<Lamp>,
    /// How much of the photo's own light stays, 0 to 1.
    keep: f32,
    /// Whether the lamps themselves are seen.
    show: bool,
    /// How thick the mist in the air is, 0 for none to 1.
    mist: f32,
}

/// What is drawn on a photo after its light: the lamps themselves and the mist they light, when asked for.
struct Drawn {
    glow: Option<Glow>,
    mist: Option<Mist>,
}

impl Drawn {
    fn is_empty(&self) -> bool {
        self.glow.is_none() && self.mist.is_none()
    }

    /// Adds it to the pixels `lit` of `area`, which were `was` before they were lit.
    fn apply(&self, lit: &mut [[f32; 4]], was: &[[f32; 4]], area: Rect, photo: (u32, u32), linear: bool) {
        if let Some(glow) = &self.glow {
            glow.apply(lit, was, area, photo, linear);
        }
        if let Some(mist) = &self.mist {
            mist.apply(lit, was, area, photo, linear);
        }
    }
}

impl Lighting {
    fn read(p: &Value) -> Result<Lighting> {
        Ok(Lighting {
            lamps: lamps(p)?,
            keep: number(p, "ambient", 30.0, 0.0..=100.0)? / 100.0,
            show: p["showLamp"] == true,
            mist: number(p, "mist", 0.0, 0.0..=100.0)? / 100.0,
        })
    }

    /// What is drawn on a photo of `scene`.
    fn drawn(&self, scene: &Scene) -> Drawn {
        Drawn { glow: self.show.then(|| scene.glow(&self.lamps)), mist: (self.mist > 0.0).then(|| scene.mist(&self.lamps, self.mist)) }
    }
}

/// The scene last measured, kept while the lamps in it move.
struct Measured {
    /// The photo and the model its depth is of.
    of: u64,
    layer: (DocId, LayerId),
    scene: Arc<Scene>,
}

static LAST_SCENE: Mutex<Option<Measured>> = Mutex::new(None);

/// The scene in `px` (`w` × `h`), a copy of `layer`, by `model`'s depth of it. `measure` runs the model, only when
/// `last` is of another photo or model; a caller that finds one being measured waits for it.
fn scene_of(
    last: &Mutex<Option<Measured>>,
    layer: (DocId, LayerId),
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
    if let Some(kept) = last.as_mut().filter(|kept| kept.of == of) {
        kept.layer = layer;
        return Ok(Arc::clone(&kept.scene));
    }
    let scene = Scene::from_depth(px, &measure()?, w, h, linear).map(Arc::new);
    let scene = scene.ok_or_else(|| EngineError::Other("The shape of this photo could not be measured.".into()))?;
    *last = Some(Measured { of, layer, scene: Arc::clone(&scene) });
    Ok(scene)
}

/// The `height` that stands a lamp just in front of what the active layer shows at (`x`, `y`), fractions of the
/// canvas. `None` until a preview has measured that layer; it never waits for one.
pub fn height_at(s: &Session, x: f32, y: f32) -> Option<f64> {
    let d = s.active()?;
    let last = LAST_SCENE.try_lock().ok()?;
    height_in(last.as_ref()?, (d.doc.id, d.active_layer?), x, y)
}

fn height_in(kept: &Measured, layer: (DocId, LayerId), x: f32, y: f32) -> Option<f64> {
    // Whole steps of the dialog's slider.
    (kept.layer == layer).then(|| (f64::from(kept.scene.height_at(x, y)) * 100.0).round() / 100.0)
}

/// A copy of an image, at most as large as asked.
pub(super) struct Reduced {
    /// Straight RGBA.
    pub(super) px: Vec<[f32; 4]>,
    pub(super) size: (usize, usize),
    pub(super) linear: bool,
}

/// `surf`, a layer of an image that fills `canvas`, reduced so the image's longer side is at most `side`.
pub(super) fn reduced(surf: &Surface, canvas: Rect, side: u32) -> Reduced {
    let (w, h) = (canvas.width(), canvas.height());
    let zoom = (f64::from(side) / f64::from(w.max(h).max(1))).min(1.0);
    let small = Rect::new(0, 0, (f64::from(w) * zoom).round().max(1.0) as i32, (f64::from(h) * zoom).round().max(1.0) as i32);
    let size = (small.width() as usize, small.height() as usize);
    let mut px = vec![[0.0f32; 4]; size.0 * size.1];
    if zoom < 1.0 {
        let (sx, sy) = (f64::from(small.width()) / f64::from(w), f64::from(small.height()) / f64::from(h));
        resize_surface_in_canvas(surf, sx, sy, Resample::Bilinear, canvas).read_rgba_into(small, &mut px);
    } else {
        surf.read_rgba_into(small, &mut px);
    }
    Reduced { px, size, linear: surf.format().sample == SampleType::F32 }
}

/// `surf`, a layer of an image that fills `canvas`, with `light` applied to its pixels, band by band,
/// and then with what is `drawn` on it; `light` is given each band's pixels and place.
fn relit_surface(surf: &Surface, canvas: Rect, drawn: Option<&Drawn>, light: impl Fn(&mut [[f32; 4]], Rect)) -> Surface {
    let (fmt, area) = (surf.format(), surf.content_bounds());
    let mut out = surf.clone();
    for y in (area.y0..area.y1).step_by(BAND as usize) {
        let band = Rect::new(area.x0, y, area.x1, (y + BAND).min(area.y1));
        let mut px = vec![[0.0f32; 4]; band.width() as usize * band.height() as usize];
        surf.read_rgba_into(band, &mut px);
        let was = drawn.filter(|drawn| !drawn.is_empty()).map(|drawn| (drawn, px.clone()));
        light(&mut px, band);
        if let Some((drawn, was)) = was {
            drawn.apply(&mut px, &was, band, (canvas.width(), canvas.height()), fmt.sample == SampleType::F32);
        }
        let mut data = vec![0.0f32; px.len() * fmt.channels()];
        for (p, o) in px.iter().zip(data.chunks_exact_mut(fmt.channels())) {
            from_rgba_into(&fmt, *p, o);
        }
        out.write_region_par(band, &data);
    }
    out.prune();
    out
}

/// `surf`, a layer of an image that fills `canvas`, lit as `lighting` says. `scene` finds the scene in
/// a reduced copy of it, given the copy's size and whether it is linear.
fn light_surface(
    surf: &Surface,
    canvas: Rect,
    lighting: &Lighting,
    scene: impl FnOnce(&[[f32; 4]], (usize, usize), bool) -> Result<Arc<Scene>>,
) -> Result<Surface> {
    if surf.content_bounds().is_empty() {
        return Ok(surf.clone());
    }
    let seen = reduced(surf, canvas, SCENE_SIDE);
    let scene = scene(&seen.px, seen.size, seen.linear)?;
    Ok(light_by(&scene, surf, canvas, lighting, Some(&lighting.drawn(&scene))))
}

/// `surf` in the light that `scene` works out, with what is `drawn` on it.
fn light_by(scene: &Scene, surf: &Surface, canvas: Rect, lighting: &Lighting, drawn: Option<&Drawn>) -> Surface {
    let (light, linear) = (scene.light(&lighting.lamps, lighting.keep), surf.format().sample == SampleType::F32);
    relit_surface(surf, canvas, drawn, |px, band| light.apply(px, band, (canvas.width(), canvas.height()), linear))
}

/// `px` (`w` × `h`) at `to`.
#[cfg(not(target_arch = "wasm32"))]
fn resized(px: &[[f32; 4]], (w, h): (usize, usize), to: (usize, usize)) -> Vec<[f32; 4]> {
    let whole = |(w, h): (usize, usize)| Rect::new(0, 0, w as i32, h as i32);
    let mut surf = Surface::new(photocraft_color::PixelFormat::new(ColorMode::Rgb, SampleType::F32, true));
    surf.write_region_par(whole((w, h)), px.as_flattened());
    let mut out = vec![[0.0f32; 4]; to.0 * to.1];
    let (sx, sy) = (to.0 as f64 / w as f64, to.1 as f64 / h as f64);
    resize_surface_in_canvas(&surf, sx, sy, Resample::Bicubic, whole((w, h))).read_rgba_into(whole(to), &mut out);
    out
}

/// [`light_surface`] with the light of a model's picture. `scene` lights the sketch the model goes by,
/// and `model` answers the photo and the sketch, both sRGB-encoded, with its picture of any size.
/// `without_dots` also takes away the old lamps' reflections that picture doesn't have. The lamps
/// themselves and the mist are left out of the sketch and added to the result.
#[cfg(not(target_arch = "wasm32"))]
fn finish_surface(
    surf: &Surface,
    canvas: Rect,
    lighting: &Lighting,
    without_dots: bool,
    scene: impl FnOnce(&[[f32; 4]], (usize, usize), bool) -> Result<Arc<Scene>>,
    model: impl FnOnce(&Picture, &Picture) -> std::result::Result<Picture, String>,
) -> Result<Surface> {
    if surf.content_bounds().is_empty() {
        return Ok(surf.clone());
    }
    let seen = reduced(surf, canvas, SCENE_SIDE);
    let scene = scene(&seen.px, seen.size, seen.linear)?;
    let lit = light_by(&scene, surf, canvas, lighting, None);
    let picture = |surf: &Surface, side: u32| {
        let seen = reduced(surf, canvas, side);
        (if seen.linear { encoded(&seen.px) } else { seen.px }, seen.size)
    };
    let photo = picture(surf, AI_SIDE);
    let (answer, size) = model(&photo, &picture(&lit, SKETCH_SIDE)).map_err(EngineError::Other)?;
    let answer = resized(&answer, size, photo.1);
    let measure = if without_dots { Relit::without_dots } else { Relit::from_picture };
    let light = measure(&photo.0, &answer, photo.1.0, photo.1.1).ok_or_else(|| EngineError::Other(ANOTHER_PICTURE.into()))?.keeping(lighting.keep);
    let linear = surf.format().sample == SampleType::F32;
    Ok(relit_surface(surf, canvas, Some(&lighting.drawn(&scene)), |px, band| light.apply(px, band, (canvas.width(), canvas.height()), linear)))
}

#[cfg(not(target_arch = "wasm32"))]
const ANOTHER_PICTURE: &str = "The model drew a different picture instead of lighting this one, so your photo was left as it is.";

/// Linear pixels as sRGB-encoded ones, as the models take them.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn encoded(px: &[[f32; 4]]) -> Vec<[f32; 4]> {
    let encode = photocraft_color::convert::linear_to_srgb;
    px.iter().map(|p| [encode(p[0]), encode(p[1]), encode(p[2]), p[3]]).collect()
}

fn place_lamps(s: &mut Session, p: &Value) -> Result<Value> {
    // The schema refuses any other word than none and ai.
    let finish = p.get("finish").and_then(Value::as_str) == Some("ai");
    // First, so that a yes given for this run is gone even when something else stops it.
    let finisher = finish.then(|| finisher(p["removeDots"] == true)).transpose()?;
    let d = s.active().ok_or(EngineError::NoDocument)?;
    let id = crate::commands::layer_param(s, p)?;
    if d.doc.layer(id).is_some_and(|l| matches!(l.content, LayerContent::Smart(_))) {
        return Err(bad(NEEDS_PIXELS.into()));
    }
    let lighting = Lighting::read(p)?;
    let model = ai_ready()?;
    let count = lighting.lamps.len();
    let layer = (d.doc.id, id);
    lens_cmds::try_run_filter(
        s,
        PLACE_LAMPS,
        LABEL,
        p,
        p.clone(),
        false,
        false,
        // On the worker: the first time, the model takes a second or two.
        move |surf, canvas| {
            let scene = |px: &[[f32; 4]], (w, h), linear| scene_of(&LAST_SCENE, layer, px, (w, h), linear, &model, || ai_depth(px, w, h, linear));
            match finisher {
                None => light_surface(surf, canvas, &lighting, scene),
                Some(finisher) => finisher.light(surf, canvas, &lighting, scene),
            }
        },
        move |id, ms| json!({ "layer": id.0, "lamps": count, "finish": if finish { "ai" } else { "none" }, "ms": ms }),
    )
}

/// The AI finish, ready to run.
#[cfg(not(target_arch = "wasm32"))]
struct Finisher {
    /// The person's yes to this one send.
    allowed: craft_ai_core::ConsentLedger,
    without_dots: bool,
}

/// `Err` saying why the AI finish can't run, before anything starts.
#[cfg(not(target_arch = "wasm32"))]
fn finisher(without_dots: bool) -> Result<Finisher> {
    let allowed = relight_ai::take_allowed();
    relight_ai::ready(&allowed).map_err(bad)?;
    Ok(Finisher { allowed, without_dots })
}

#[cfg(not(target_arch = "wasm32"))]
impl Finisher {
    fn light(
        self,
        surf: &Surface,
        canvas: Rect,
        lighting: &Lighting,
        scene: impl FnOnce(&[[f32; 4]], (usize, usize), bool) -> Result<Arc<Scene>>,
    ) -> Result<Surface> {
        let dots = self.without_dots;
        finish_surface(surf, canvas, lighting, dots, scene, |photo, sketch| relight_ai::relight(photo, sketch, &lighting.lamps, dots, &self.allowed))
    }
}

/// The browser build has no model to ask.
#[cfg(target_arch = "wasm32")]
enum Finisher {}

#[cfg(target_arch = "wasm32")]
fn finisher(_: bool) -> Result<Finisher> {
    Err(bad("the AI finish needs the desktop app".into()))
}

#[cfg(target_arch = "wasm32")]
impl Finisher {
    fn light(self, _: &Surface, _: Rect, _: &Lighting, _: impl FnOnce(&[[f32; 4]], (usize, usize), bool) -> Result<Arc<Scene>>) -> Result<Surface> {
        match self {}
    }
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
pub(super) fn ai_depth(px: &[[f32; 4]], w: usize, h: usize, linear: bool) -> Result<Vec<f32>> {
    let encoded = linear.then(|| encoded(px));
    crate::cmd::depth_ai::depth(encoded.as_deref().unwrap_or(px), w, h).map_err(EngineError::Other)
}

#[cfg(target_arch = "wasm32")]
pub(super) fn ai_depth(_: &[[f32; 4]], _: usize, _: usize, _: bool) -> Result<Vec<f32>> {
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
        params: r##"{"x":-0.5..1.5=0.3,"y":-0.5..1.5=0.25,"height":-0.3..2=0.5,"color":color=#ffffff,"intensity":0..100=50,"diffusion":0..100=20,"ambient":0..100=30,"showLamp":bool=false,"mist":0..100=0,"layer":id?,"lights":json,"finish":"none|ai"="none","removeDots":bool=false} (x, y: where the lamp stands, as fractions of the canvas, also outside it; height: 0.3 is level with the nearest thing, less is farther back, -0.3 just before the farthest, more is nearer the camera; diffusion: how soft its shadows are; ambient: how much of the photo's own light stays, also with finish ai, where 0 leaves only the light of the model's picture; showLamp: the lamps themselves are seen, behind what is nearer than them, with a bright outline on it; mist: how thick the mist is that shows the lamps' light in the air, with dark beams behind what stands in it; lights: 1 to 3 lamps with the same names in place of the single one; needs the model chosen for the shared Surface depth tool, desktop only, and is refused in words when none is set up; finish ai: the light of a picture by the model chosen for the shared AI finish tool, desktop only, which goes by the lamps; a model that isn't on this computer runs only after the person agrees in the Place Lamps dialog, so a script or an action is refused; removeDots: with finish ai, also takes away small bright reflections of the old lamps, for shiny things: fine bright patterns can be redrawn)"##,
        enabled,
        run: place_lamps,
        journal: true,
    }]
}

#[cfg(test)]
#[path = "lamp_cmds_tests.rs"]
mod tests;
