//! `layer.layOnSurface`: a layer with a picture, laid on the thing in the photo it is over. It bends with the
//! surface, stops where the surface does, and takes the photo's shadows, or goes into skin as ink does.
//!
//! The photo and the picture never change: the result is a new layer, and the picture is hidden.

use std::sync::Arc;

use photocraft_algo::drape::{Laid, picture_at};
use photocraft_algo::ink::{inked, shine, usual_light};
use photocraft_algo::selection::mask_to_surface;
use photocraft_color::convert::{linear_to_srgb, srgb_to_linear};
use photocraft_color::{BlendMode, ColorMode, SampleType};
use photocraft_doc::{Layer, LayerContent, LayerId};
use photocraft_geom::Rect;
use photocraft_raster::Surface;
use serde_json::{Value, json};

use super::surface_paint_cmds::{BENDS, DEPTH, Ground, lit, percent, photo};
use crate::commands::CommandSpec;
use crate::photo_surfaces::{PhotoSurfaces, Shape, colours, measured};
use crate::pixel_fill::{Blend, Source, blend_into};
use crate::{EngineError, Result, Session};

pub const LAY_ON_SURFACE: &str = "layer.layOnSurface";
const LABEL: &str = "Lay on Surface";
/// The command's move, in the image's pixels.
pub const MOVES: [&str; 2] = ["horizontal", "vertical"];
/// Skin above the ink blurs it by this share of the picture's radius.
const SOFT: f32 = 0.0025;
/// The most a picture can be scaled up, in percent.
const LARGEST: f32 = 1000.0;

fn bad(msg: &str) -> EngineError {
    EngineError::BadParams { cmd: LAY_ON_SURFACE.into(), msg: msg.into() }
}

fn enabled(s: &Session) -> std::result::Result<(), String> {
    let d = s.active().ok_or("no document open")?;
    if d.doc.mode != ColorMode::Rgb {
        return Err(format!("{LABEL} needs an RGB document (this one is {:?})", d.doc.mode));
    }
    let photo = photo(&d.doc).ok_or_else(|| format!("{LABEL} needs a photo: a visible pixel layer"))?;
    let picture = d.active_layer.and_then(|id| d.doc.layer(id)).filter(|l| l.id != photo.id && l.surface().is_some());
    picture.map(|_| ()).ok_or_else(|| format!("{LABEL} needs a layer with a picture above the photo"))
}

fn number(p: &Value, key: &str) -> Result<Option<f64>> {
    let number = |v: &Value| v.as_f64().filter(|v| v.is_finite()).ok_or_else(|| bad(&format!("`{key}` must be a number")));
    p.get(key).filter(|v| !v.is_null()).map(number).transpose()
}

fn lay_on_surface(s: &mut Session, p: &Value) -> Result<Value> {
    let doc = s.active().ok_or(EngineError::NoDocument)?.doc.id;
    lay_with(s, p, |layer, photo, canvas, shape| measured((doc, layer), photo, canvas, shape), PhotoSurfaces::piece)
}

/// [`lay_on_surface`], where `measure` finds the surfaces of the photo and `piece` the one piece at a spot.
fn lay_with(
    s: &mut Session,
    p: &Value,
    measure: impl FnOnce(LayerId, &Surface, Rect, Shape) -> Result<Arc<PhotoSurfaces>>,
    piece: impl FnOnce(&PhotoSurfaces, usize, usize) -> std::result::Result<Vec<f32>, String>,
) -> Result<Value> {
    let shape = Shape { depth: percent(LAY_ON_SURFACE, p, "depth", DEPTH, 100.0)?, bends: percent(LAY_ON_SURFACE, p, "bends", BENDS, 200.0)? };
    let scale = percent(LAY_ON_SURFACE, p, "scale", 100.0, LARGEST)? / 100.0;
    let turn = number(p, "turn")?.unwrap_or(0.0).to_radians();
    let flag = |key: &str, default: bool| p.get(key).and_then(Value::as_bool).unwrap_or(default);
    let (ink, behind, shadows) = (flag("ink", false), flag("behind", true), flag("shadows", true));

    let doc = &s.active().ok_or(EngineError::NoDocument)?.doc;
    let photo = photo(doc).ok_or_else(|| bad("there is no photo: a visible pixel layer"))?;
    let (photo_id, canvas) = (photo.id, doc.bounds());
    let photo = photo.surface().ok_or(EngineError::NoLayer(photo_id))?;
    let picture_id = crate::commands::layer_param(s, p)?;
    let layer = doc.layer(picture_id).filter(|_| picture_id != photo_id).ok_or_else(|| bad("the picture must be on a layer of its own above the photo"))?;
    let picture = Picture::of(layer.surface().ok_or_else(|| bad("this layer has no picture of its own"))?, f64::from(scale))?;
    let start = match p.get("at").filter(|v| !v.is_null()) {
        None => picture.middle,
        Some(at) => serde_json::from_value::<[f64; 2]>(at.clone()).map_err(|_| bad("`at` must be [x, y]"))?,
    };
    let at = [start[0] + number(p, MOVES[0])?.unwrap_or(0.0), start[1] + number(p, MOVES[1])?.unwrap_or(0.0)];

    let on = measure(photo_id, photo, canvas, shape)?;
    let spot = on.pixel(at[0], at[1]).ok_or_else(|| bad("the middle of the picture is outside the canvas"))?;
    let selected = doc.selection.as_ref().map(|sel| on.selected(sel, canvas));
    if selected.as_ref().is_some_and(|selected| !selected[spot]) {
        return Err(bad("the middle of the picture is outside the selection"));
    }
    let (column, row) = (spot % on.size.0, spot / on.size.0);
    // Ink stays on the one piece it is put on, such as an arm without its sleeve.
    let mut unknown = None;
    let mut only = if ink && behind { piece(&on, column, row).map_err(|why| unknown = Some(why)).ok() } else { None };
    if behind && only.is_none() {
        only = on.front.as_ref().map(|front| front.open(column, row)).map_err(|why| unknown = Some(why.clone())).ok();
    }
    let spot = (at[0] * on.zoom, at[1] * on.zoom);
    let skin: Vec<bool> = only.as_ref().map_or_else(|| on.drape.flat_piece(spot.0, spot.1), |only| only.iter().map(|c| *c >= 0.5).collect());
    let ground = Ground::new(&on, spot, selected, only);
    let across = f64::from(scale) * picture.radius;
    let radius = on.radius(across * on.zoom, spot.0, spot.1);
    let tip = ground.drape().tip(spot.0, spot.1, radius, turn, None).ok_or_else(|| bad("the picture has no size"))?;
    let soft = if ink { SOFT * across as f32 } else { 0.0 };
    let size = (canvas.width() as usize, canvas.height() as usize);
    let laid = tip.lay(|right, down| picture.at(right, down), size, on.zoom, soft).ok_or_else(|| bad("the picture is outside the canvas"))?;

    let area = {
        let [x, y, w, h] = laid.area.map(|v| v as i32);
        Rect::new(x, y, x + w, y + h)
    };
    let linear = doc.depth == SampleType::F32;
    let mut coverage: Vec<f32> = laid.px.iter().map(|p| p[3].clamp(0.0, 1.0)).collect();
    ground.clear(&mut coverage, area, doc.selection.as_ref())?;
    if coverage.iter().all(|c| *c < 0.5 / 255.0) {
        return Err(bad("the picture is empty, or nothing of it is on this surface"));
    }
    let colours = if ink {
        let usual = usual_light(&colours(photo, canvas), &skin);
        ink_filter(photo, area, &laid, &mut coverage, usual, linear)
    } else if shadows {
        lit(&on, &ground.light(), area, linear, |i| plain(laid.px[i]))
    } else {
        laid.px.iter().map(|p| plain(*p)).collect()
    };

    let format = doc.pixel_format();
    let mut surface = Surface::new(format);
    let blend = Blend { mode: BlendMode::Normal, opacity: 1.0, keep_alpha: false, restore: false, threshold: false, mask_target: false, opacity_steps: false };
    blend_into(&mut surface, area, &Source::Pixels(area, colours), Some(&mask_to_surface(&coverage, area)), blend)?;
    let mut result = Layer::new(format!("{} on Surface", layer.name), LayerContent::Raster(surface));
    result.opacity = layer.opacity;
    result.blend = if ink { BlendMode::Multiply } else { layer.blend };
    let id = result.id;
    s.edit(LABEL, |doc, active| {
        // The ink's colours are made for the photo right under them.
        doc.insert_above(Some(if ink { photo_id } else { picture_id }), result);
        doc.layer_mut(picture_id).ok_or(EngineError::NoLayer(picture_id))?.visible = false;
        *active = Some(id);
        Ok(())
    })?;
    let mut answer = json!({ "layer": id.0, "picture": picture_id.0, "damage": [area.x0, area.y0, area.width(), area.height()] });
    if let Some(why) = unknown {
        answer["notBehind"] = json!(why);
    }
    Ok(answer)
}

/// RGBA with its colours no longer times alpha.
fn plain(p: [f32; 4]) -> [f32; 4] {
    let a = p[3].max(1e-6);
    [p[0] / a, p[1] / a, p[2] / a, 1.0]
}

/// The colours that turn the photo's skin into skin with the picture as ink in it, when they are multiplied. The
/// `coverage` becomes whole wherever there is ink, since how strong it is there is in the colour.
fn ink_filter(photo: &Surface, area: Rect, laid: &Laid, coverage: &mut [f32], usual: [f32; 3], linear: bool) -> Vec<[f32; 4]> {
    let mut skin = vec![[0.0f32; 4]; laid.px.len()];
    photo.read_rgba_into(area, &mut skin);
    let light = |v: f32| if linear { v } else { srgb_to_linear(v) };
    let stored = |v: f32| if linear { v } else { linear_to_srgb(v) };
    let own: Vec<[f32; 3]> = skin.iter().map(|p| [light(p[0]), light(p[1]), light(p[2])]).collect();
    let shine = shine(&own, laid.area[2], laid.area[3], usual);
    (0..own.len())
        .map(|i| {
            let (ink, covered) = (plain(laid.px[i]), std::mem::replace(&mut coverage[i], 0.0));
            if covered <= 0.0 {
                return [1.0; 4];
            }
            coverage[i] = 1.0;
            let after = inked(own[i], shine[i], [0, 1, 2].map(|k| (1.0 - light(ink[k])) * covered));
            let share = |k: usize| if skin[i][k] > 0.0 { (stored(after[k]) / skin[i][k]).clamp(0.0, 1.0) } else { 1.0 };
            [share(0), share(1), share(2), 1.0]
        })
        .collect()
}

/// A layer's own picture, around the middle of what is on it.
struct Picture {
    size: (usize, usize),
    /// The colours times alpha.
    px: Vec<[f32; 4]>,
    middle: [f64; 2],
    /// Half its width and height, and from the middle to a corner, in the image's pixels.
    half: [f64; 2],
    radius: f64,
    /// How many of the image's pixels, across and down, are one of `px`.
    coarse: f64,
}

impl Picture {
    /// The picture on `surface`, no finer than it takes to be seen at this `scale`.
    fn of(surface: &Surface, scale: f64) -> Result<Picture> {
        let area = surface.content_bounds();
        if area.is_empty() {
            return Err(bad("this layer is empty"));
        }
        let (wide, tall) = (area.width() as usize, area.height() as usize);
        let coarse = ((1.0 / scale.max(1e-3)) as usize).clamp(1, wide.max(tall));
        let size = (wide.div_ceil(coarse), tall.div_ceil(coarse));
        let mut px = crate::allocation::filled(size.0 * size.1, [0.0f32; 4], "laying a picture on a surface")?;
        let mut line = vec![[0.0f32; 4]; wide];
        let share = 1.0 / (coarse * coarse) as f32;
        for y in 0..tall {
            surface.read_rgba_into(Rect::new(area.x0, area.y0 + y as i32, area.x1, area.y0 + y as i32 + 1), &mut line);
            for (x, p) in line.iter().enumerate() {
                let sum = &mut px[y / coarse * size.0 + x / coarse];
                *sum = [sum[0] + p[0] * p[3] * share, sum[1] + p[1] * p[3] * share, sum[2] + p[2] * p[3] * share, sum[3] + p[3] * share];
            }
        }
        let half = [wide as f64 / 2.0, tall as f64 / 2.0];
        let middle = [f64::from(area.x0) + half[0], f64::from(area.y0) + half[1]];
        Ok(Picture { size, px, middle, half, radius: half[0].hypot(half[1]), coarse: coarse as f64 })
    }

    /// The colour at a place on the tip, from -1 to 1 right and down from its middle.
    fn at(&self, right: f64, down: f64) -> [f32; 4] {
        let place = |v: f64, half: f64| (v * self.radius + half) / self.coarse;
        picture_at(&self.px, self.size, place(right, self.half[0]), place(down, self.half[1]))
    }
}

/// Whether the models for laying pictures are ready: the depth model, without which nothing is laid, and the one that
/// tells an arm from its sleeve and finds what is in front.
#[must_use]
pub fn models_ready() -> (bool, bool) {
    (crate::photo_surfaces::ready().is_ok(), crate::photo_surfaces::outliner().is_ok())
}

pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: LAY_ON_SURFACE,
        label: "Lay on Surface…",
        menu: &["Layer"],
        shortcut: None,
        params: r##"{"ink":bool=false,"scale":1..1000=100,"turn":-180..180=0,"horizontal":-30000..30000=0,"vertical":-30000..30000=0,"depth":0..100=50,"bends":0..200=100,"behind":bool=true,"shadows":bool=true,"at":[x,y]?,"layer":id?} (lays a layer's picture on the thing in the photo, the lowest visible pixel layer, that is under its middle; the result is a new layer and the picture is hidden. layer: the active one, any with pixels of its own above the photo. ink: as ink in skin, a tattoo, which filters the skin's own light with its shine on top, and stays on the one piece under its middle, such as an arm without its sleeve; the new layer multiplies the photo under it. scale: percent. turn: degrees clockwise. at: where the middle goes, else where it is. horizontal, vertical: pixels to move it from there. depth: how far the scene reaches back, 0 a close-up, 100 a long street. bends: how much it bends with folds; 0 only tilts it. behind: it goes behind the things that stand in front, which needs the model chosen for the shared Select subject tool; without one the answer has `notBehind` with the reason. shadows: the photo's shadows fall on it; ink always takes them. The selection limits it; layer styles and masks of the picture are not used; needs the model chosen for the shared Surface depth tool, desktop only, and is refused in words when none is set up)"##,
        enabled,
        run: lay_on_surface,
        journal: true,
    }]
}

#[cfg(test)]
#[path = "surface_picture_cmds_tests.rs"]
mod tests;
