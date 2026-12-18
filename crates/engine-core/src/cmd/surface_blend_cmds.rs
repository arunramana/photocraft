//! Filter › Distort › Blend Into Surface: makes the active pixel layer look printed on what is
//! below it, following its folds, light and weave ([`photocraft_algo::surface_blend`]). The
//! surface is the visible image under the layer, so a type layer is rasterized first (the
//! filter's `rasterize` param) and a smart object, whose smart filter could not see the layers
//! under it when it re-renders, is refused. Only the area around the layer is rendered and
//! analysed ([`surface_blend::MARGIN`]), so a small logo on a large photo costs little.
//!
//! `folds` says where the shape of the folds comes from: the surface's brightness (`light`, the
//! default, built in), or a depth map from the model the person chose for the shared Craft AI
//! tool "Surface depth" (`ai`, desktop only; see `depth_ai`). With depth the layer also tucks
//! under a fold that overlaps another. The model sees only the area around the layer, with
//! [`surface_blend::DEPTH_MARGIN`] around it so it can tell which fold is in front.

use photocraft_algo::surface_blend::{self, Settings};
use photocraft_color::{ColorMode, SampleType};
use photocraft_doc::{Document, LayerContent, LayerId};
use photocraft_geom::Rect;
use photocraft_raster::{Surface, from_rgba_into};
use serde_json::{Value, json};

use crate::commands::CommandSpec;
use crate::lens_cmds;
use crate::{EngineError, Result, Session};

pub const BLEND_INTO_SURFACE: &str = "filter.blendIntoSurface";

const LABEL: &str = "Blend Into Surface";

/// Where the shape of the folds comes from, as `folds` takes it and the result reports it.
const LIGHT: &str = "light";
const AI: &str = "ai";

fn bad(msg: String) -> EngineError {
    EngineError::BadParams { cmd: BLEND_INTO_SURFACE.into(), msg }
}

/// `folds`, defaulting to the surface's brightness.
fn folds(p: &Value) -> Result<&'static str> {
    match p.get("folds").and_then(Value::as_str) {
        None | Some(LIGHT) => Ok(LIGHT),
        Some(AI) => Ok(AI),
        Some(other) => Err(bad(format!("unknown folds \"{other}\" (light or ai)"))),
    }
}

/// A 0..=100 param as 0..=1, `default` when absent.
fn level(p: &Value, key: &str, default: f64) -> f32 {
    p.get(key).and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(default).clamp(0.0, 100.0) as f32 / 100.0
}

fn settings(p: &Value) -> Settings {
    Settings { warp: level(p, "warp", 50.0), shading: level(p, "shading", 80.0), texture: level(p, "texture", 30.0) }
}

/// The visible image under `id` over `area`, as straight RGBA: the document with `id` and every
/// layer composited after it hidden.
fn pixels_below(doc: &Document, id: LayerId, area: Rect) -> Vec<[f32; 4]> {
    let mut under = doc.clone();
    let walk: Vec<(Vec<usize>, LayerId)> = doc.walk().into_iter().map(|(path, _, l)| (path, l.id)).collect();
    if let Some(pos) = walk.iter().position(|(_, l)| *l == id) {
        for (path, _) in &walk[pos..] {
            if let Some(l) = under.layer_at_mut(path) {
                l.visible = false;
            }
        }
    }
    std::mem::take(&mut photocraft_compose::render(&under, area).px)
}

/// The part of the document to analyse for layer `id`: its pixels plus `margin` (a fraction of
/// the canvas's longer side), inside the canvas. The whole canvas when the layer has no pixels.
fn analysed_area(doc: &Document, id: LayerId, margin: f32) -> Rect {
    let canvas = doc.bounds();
    let content = doc.layer(id).map_or(Rect::EMPTY, photocraft_doc::comps::position_bounds);
    if content.is_empty() {
        return canvas;
    }
    let margin = (margin * canvas.width().max(canvas.height()) as f32).ceil() as i32;
    content.inflate(margin).intersect(&canvas)
}

/// The layer `surf` blended into `below` (both covering `area`, part of an image whose longer
/// side is `scale`), with the folds' shape from `depth` (one value per pixel of `area`, larger
/// nearer) when given, and whether the layer had anything to blend.
fn blend_surface(surf: &Surface, below: &[[f32; 4]], area: Rect, scale: usize, settings: Settings, depth: Option<&[f32]>) -> (Surface, bool) {
    let fmt = surf.format();
    let (w, h) = (area.width() as usize, area.height() as usize);
    if !fmt.alpha || below.len() != w * h {
        return (surf.clone(), false);
    }
    let linear = fmt.sample == SampleType::F32;
    let mut px = vec![[0.0f32; 4]; w * h];
    surf.read_rgba_into(area, &mut px);
    let mut maps = surface_blend::analyse(below, w, h, scale, linear);
    if let Some(depth) = depth {
        maps = maps.with_depth(depth);
    }
    if !surface_blend::blend(&mut px, &maps, settings, linear) {
        return (surf.clone(), false);
    }
    let n = fmt.channels();
    let mut data = vec![0.0f32; w * h * n];
    for (q, o) in px.iter().zip(data.chunks_exact_mut(n)) {
        from_rgba_into(&fmt, *q, o);
    }
    let mut out = surf.clone();
    out.write_region(area, &data);
    out.prune();
    (out, true)
}

/// Why the layer can't be blended into the image under it, if it can't.
fn refusal(doc: &Document, id: LayerId) -> Option<String> {
    let l = doc.layer(id)?;
    if matches!(l.content, LayerContent::Smart(_)) {
        return Some("Blend Into Surface needs a pixel layer: a smart object's filters can't see the layers under it".into());
    }
    if doc.is_background(id) || doc.walk().first().is_some_and(|(_, _, first)| first.id == id) {
        return Some("Blend Into Surface needs an image below the layer: put the text or artwork on a layer above the photo".into());
    }
    None
}

fn blend_into_surface(s: &mut Session, p: &Value) -> Result<Value> {
    let d = s.active().ok_or(EngineError::NoDocument)?;
    let id = crate::commands::layer_param(s, p)?;
    if let Some(msg) = refusal(&d.doc, id) {
        return Err(EngineError::BadParams { cmd: BLEND_INTO_SURFACE.into(), msg });
    }
    let folds = folds(p)?;
    if folds == AI {
        ai_ready()?;
    }
    // The area around the layer is measured in one buffer: refuse one it can't hold.
    let margin = if folds == AI { surface_blend::DEPTH_MARGIN } else { surface_blend::MARGIN };
    let area = analysed_area(&d.doc, id, margin);
    let canvas = d.doc.bounds();
    let scale = canvas.width().max(canvas.height()) as usize;
    if lens_cmds::raw_pixels(area).is_none() {
        return Err(bad(format!(
            "the image is too large for Blend Into Surface ({}×{} px; max {} megapixels)",
            area.width(),
            area.height(),
            lens_cmds::MAX_RAW_PIXELS / 1_000_000
        )));
    }
    let below = pixels_below(&d.doc, id, area);
    let mut stored = json!({
        "warp": p.get("warp").cloned().unwrap_or(json!(50)),
        "shading": p.get("shading").cloned().unwrap_or(json!(80)),
        "texture": p.get("texture").cloned().unwrap_or(json!(30)),
        "folds": folds,
    });
    if let Some(layer) = p.get("layer") {
        stored["layer"] = layer.clone();
    }
    let settings = settings(&stored);
    let blended = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = std::sync::Arc::clone(&blended);
    lens_cmds::try_run_filter(
        s,
        BLEND_INTO_SURFACE,
        LABEL,
        p,
        stored,
        false,
        move |surf, _| {
            // The depth is measured on the worker: the model takes about a second.
            let depth = if folds == AI { Some(ai_depth(&below, area)?) } else { None };
            let (out, any) = blend_surface(surf, &below, area, scale, settings, depth.as_deref());
            seen.store(any, std::sync::atomic::Ordering::Relaxed);
            Ok(out)
        },
        // An empty layer has nothing to print: the result says so.
        move |id, ms| json!({ "layer": id.0, "changed": blended.load(std::sync::atomic::Ordering::Relaxed), "folds": folds, "ms": ms }),
    )
}

/// `Err` saying why the AI depth can't run, before anything starts.
#[cfg(not(target_arch = "wasm32"))]
fn ai_ready() -> Result<()> {
    crate::cmd::depth_ai::ready().map_err(|reason| {
        bad(format!("AI depth isn't set up ({reason}). Choose a model for Surface depth in Set up AI, or take the folds from the brightness."))
    })
}

/// The AI depth in the browser build, which has no model to run.
#[cfg(target_arch = "wasm32")]
fn ai_ready() -> Result<()> {
    Err(bad("AI depth needs the desktop app; take the folds from the brightness".into()))
}

/// The depth of `below` (covering `area`) from the shared Surface depth tool.
#[cfg(not(target_arch = "wasm32"))]
fn ai_depth(below: &[[f32; 4]], area: Rect) -> Result<Vec<f32>> {
    crate::cmd::depth_ai::depth(below, area.width() as usize, area.height() as usize).map_err(EngineError::Other)
}

#[cfg(target_arch = "wasm32")]
fn ai_depth(_: &[[f32; 4]], _: Rect) -> Result<Vec<f32>> {
    ai_ready().map(|()| Vec::new())
}

/// A pixel layer above something, in an RGB or Grayscale document.
fn enabled(s: &Session) -> std::result::Result<(), String> {
    crate::filters::has_filterable_layer(s)?;
    let d = s.active().ok_or("no document open")?;
    if let Some(why) = d.active_layer.and_then(|id| refusal(&d.doc, id)) {
        return Err(why);
    }
    match d.doc.mode {
        ColorMode::Rgb | ColorMode::Grayscale => Ok(()),
        m => Err(format!("Blend Into Surface needs an RGB or Grayscale document (this one is {m:?})")),
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: BLEND_INTO_SURFACE,
        label: "Blend Into Surface…",
        menu: &["Filter", "Distort"],
        shortcut: None,
        params: r##"{"folds":"light|ai"="light","warp":0..100=50,"shading":0..100=80,"texture":0..100=30,"layer":id?} (folds ai: depth from the model chosen for the shared Surface depth tool, desktop only, which also tucks the layer under overlapping folds; refused in words when none is set up)"##,
        enabled,
        run: blend_into_surface,
        journal: true,
    }]
}

#[cfg(test)]
#[path = "surface_blend_cmds_tests.rs"]
mod tests;
