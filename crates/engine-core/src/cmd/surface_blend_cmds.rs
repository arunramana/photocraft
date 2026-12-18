//! Filter › Distort › Blend Into Surface: makes the active pixel layer look printed on what is
//! below it, following its folds, light and weave ([`photocraft_algo::surface_blend`]). The
//! surface is the visible image under the layer, so a type layer is rasterized first (the
//! filter's `rasterize` param) and a smart object, whose smart filter could not see the layers
//! under it when it re-renders, is refused. Only the area around the layer is rendered and
//! analysed ([`surface_blend::MARGIN`]), so a small logo on a large photo costs little.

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

/// The part of the document to analyse for layer `id`: its pixels plus the margin the analysis
/// needs, inside the canvas. The whole canvas when the layer has no pixels yet.
fn analysed_area(doc: &Document, id: LayerId) -> Rect {
    let canvas = doc.bounds();
    let content = doc.layer(id).map_or(Rect::EMPTY, photocraft_doc::comps::position_bounds);
    if content.is_empty() {
        return canvas;
    }
    let margin = (surface_blend::MARGIN * canvas.width().max(canvas.height()) as f32).ceil() as i32;
    content.inflate(margin).intersect(&canvas)
}

/// The layer `surf` blended into `below` (both covering `area`, part of an image whose longer
/// side is `scale`), and whether the layer had anything to blend.
fn blend_surface(surf: &Surface, below: &[[f32; 4]], area: Rect, scale: usize, settings: Settings) -> (Surface, bool) {
    let fmt = surf.format();
    let (w, h) = (area.width() as usize, area.height() as usize);
    if !fmt.alpha || below.len() != w * h {
        return (surf.clone(), false);
    }
    let linear = fmt.sample == SampleType::F32;
    let mut px = vec![[0.0f32; 4]; w * h];
    surf.read_rgba_into(area, &mut px);
    let maps = surface_blend::analyse(below, w, h, scale, linear);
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
    // The area around the layer is measured in one buffer: refuse one it can't hold.
    let area = analysed_area(&d.doc, id);
    let canvas = d.doc.bounds();
    let scale = canvas.width().max(canvas.height()) as usize;
    if lens_cmds::raw_pixels(area).is_none() {
        return Err(EngineError::BadParams {
            cmd: BLEND_INTO_SURFACE.into(),
            msg: format!(
                "the image is too large for Blend Into Surface ({}×{} px; max {} megapixels)",
                area.width(),
                area.height(),
                lens_cmds::MAX_RAW_PIXELS / 1_000_000
            ),
        });
    }
    let below = pixels_below(&d.doc, id, area);
    let mut stored = json!({
        "warp": p.get("warp").cloned().unwrap_or(json!(50)),
        "shading": p.get("shading").cloned().unwrap_or(json!(80)),
        "texture": p.get("texture").cloned().unwrap_or(json!(30)),
    });
    if let Some(layer) = p.get("layer") {
        stored["layer"] = layer.clone();
    }
    let settings = settings(&stored);
    let blended = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = std::sync::Arc::clone(&blended);
    lens_cmds::run_filter(
        s,
        BLEND_INTO_SURFACE,
        LABEL,
        p,
        stored,
        false,
        move |surf, _| {
            let (out, any) = blend_surface(surf, &below, area, scale, settings);
            seen.store(any, std::sync::atomic::Ordering::Relaxed);
            out
        },
        // An empty layer has nothing to print: the result says so.
        move |id, ms| json!({ "layer": id.0, "changed": blended.load(std::sync::atomic::Ordering::Relaxed), "ms": ms }),
    )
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
        params: r##"{"warp":0..100=50,"shading":0..100=80,"texture":0..100=30,"layer":id?}"##,
        enabled,
        run: blend_into_surface,
        journal: true,
    }]
}

#[cfg(test)]
#[path = "surface_blend_cmds_tests.rs"]
mod tests;
