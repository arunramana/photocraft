//! `paint.onSurfaces`: a brush stroke that lies on the things in a photo. Its round tip tilts, bends and
//! shrinks with the surface under it ([`photocraft_algo::drape`]), it passes behind what the selection
//! leaves out, and the shadows on the surface fall on the paint too.
//!
//! The photo is a layer of its own and never changes: the paint goes on the active layer, or on a new
//! one when that is the photo or can't be painted.

use std::sync::Arc;

use photocraft_algo::drape::{Drape, Tip, light_on};
use photocraft_algo::selection::{mask_to_surface, polygon};
use photocraft_color::convert::{linear_to_srgb, srgb_to_linear};
use photocraft_color::{ColorMode, SampleType};
use photocraft_doc::{Document, Layer, LayerContent, LayerId};
use photocraft_geom::Rect;
use photocraft_paint::{BrushSettings, StrokePoint};
use photocraft_raster::Surface;
use rayon::prelude::*;
use serde_json::{Value, json};

use super::brush_cmds::{parse_points, resolve_brush};
use crate::commands::CommandSpec;
use crate::photo_surfaces::{PhotoSurfaces, Shape, last, measured, ready};
use crate::pixel_fill::{Blend, Source, blend_into};
use crate::{EngineError, Result, Session};

pub const ON_SURFACES: &str = "paint.onSurfaces";
/// How deep folds count, and how far the scene reaches back, unless the person says otherwise.
pub(super) const BENDS: f32 = 100.0;
pub const DEPTH: f32 = 50.0;
const LABEL: &str = "Paint on Surfaces";
/// The next tip lies this share of the narrowest half of the last one further.
const PITCH: f64 = 0.25;
/// Points around a tip's outline, and steps from the hard core of a soft tip to its edge.
const SIDES: usize = 64;
const SOFT_STEPS: usize = 8;

fn bad(msg: &str) -> EngineError {
    EngineError::BadParams { cmd: ON_SURFACES.into(), msg: msg.into() }
}

pub(super) fn percent(cmd: &str, p: &Value, key: &str, default: f32, most: f32) -> Result<f32> {
    match p.get(key).filter(|v| !v.is_null()) {
        None => Ok(default),
        Some(v) => v
            .as_f64()
            .map(|v| v as f32)
            .filter(|v| (0.0..=most).contains(v))
            .ok_or_else(|| EngineError::BadParams { cmd: cmd.into(), msg: format!("`{key}` must be 0 to {most}") }),
    }
}

/// The photo: the lowest pixel layer that is seen.
pub(super) fn photo(doc: &Document) -> Option<&Layer> {
    doc.layers.iter().find(|l| l.visible && matches!(l.content, LayerContent::Raster(_)))
}

fn enabled(s: &Session) -> std::result::Result<(), String> {
    let d = s.active().ok_or("no document open")?;
    if !matches!(d.doc.mode, ColorMode::Rgb | ColorMode::Grayscale) {
        return Err(format!("{LABEL} needs an RGB or Grayscale document (this one is {:?})", d.doc.mode));
    }
    photo(&d.doc).map(|_| ()).ok_or_else(|| format!("{LABEL} needs a photo: a visible pixel layer"))
}

fn paint_on_surfaces(s: &mut Session, p: &Value) -> Result<Value> {
    let doc = s.active().ok_or(EngineError::NoDocument)?.doc.id;
    paint_with(s, p, |layer, photo, canvas, shape| measured((doc, layer), photo, canvas, shape))
}

/// [`paint_on_surfaces`], where `measure` finds the surfaces of the photo.
fn paint_with(s: &mut Session, p: &Value, measure: impl FnOnce(LayerId, &Surface, Rect, Shape) -> Result<Arc<PhotoSurfaces>>) -> Result<Value> {
    let points = parse_points(p, ON_SURFACES)?;
    let brush = resolve_brush(s, p, ON_SURFACES)?;
    let shape = Shape { depth: percent(ON_SURFACES, p, "depth", DEPTH, 100.0)?, bends: percent(ON_SURFACES, p, "bends", BENDS, 200.0)? };
    let on = |key: &str| p.get(key).and_then(Value::as_bool).unwrap_or(true);
    let (behind, shadows) = (on("behind"), on("shadows"));
    let doc = &s.active().ok_or(EngineError::NoDocument)?.doc;
    let photo = photo(doc).ok_or_else(|| bad("there is no photo: a visible pixel layer"))?;
    let (photo_id, canvas) = (photo.id, doc.bounds());
    let asked = crate::commands::layer_param(s, p).ok();
    if p.get("layer").is_some_and(|v| !v.is_null()) && asked == Some(photo_id) {
        return Err(bad("`layer` is the photo itself; leave it out to paint on a new layer"));
    }
    let paintable = |id: &LayerId| {
        let locks = doc.effective_locks(*id);
        *id != photo_id && !locks.pixels && doc.layer(*id).is_some_and(|l| l.visible && matches!(l.content, LayerContent::Raster(_)))
    };
    let target = asked.filter(paintable);
    let surfaces = measure(photo_id, photo.surface().ok_or(EngineError::NoLayer(photo_id))?, canvas, shape)?;
    let stroke = Stroke::lay(&surfaces, &points, &brush, doc.selection.as_ref(), canvas, behind, shadows)?;
    let linear = doc.depth == SampleType::F32;
    let format = doc.pixel_format();
    let paint = Source::Pixels(stroke.area, stroke.lit(&surfaces, brush.color, linear));
    let coverage = mask_to_surface(&stroke.coverage, stroke.area);
    let layer = s.edit(LABEL, |doc, active| {
        let id = target.unwrap_or_else(|| {
            let id = doc.insert_above(Some(photo_id), Layer::new("Paint", LayerContent::Raster(Surface::new(format))));
            *active = Some(id);
            id
        });
        let keep_alpha = doc.effective_locks(id).transparency;
        let surface = crate::pixels_mut(doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?)?;
        let blend = Blend { mode: brush.mode, opacity: brush.opacity, keep_alpha, restore: false, threshold: false, mask_target: false, opacity_steps: false };
        blend_into(surface, stroke.area, &paint, Some(&coverage), blend)?;
        Ok(id)
    })?;
    let r = stroke.area;
    s.hint_damage(r);
    let mut answer = json!({ "layer": layer.0, "newLayer": target.is_none(), "damage": [r.x0, r.y0, r.width(), r.height()] });
    if let (true, Err(why)) = (behind, &surfaces.front) {
        answer["notBehind"] = json!(why);
    }
    Ok(answer)
}

/// The brush over a photo that is already measured: how its tip lies there, before anything is painted.
pub struct SurfaceTip(Arc<PhotoSurfaces>);

impl SurfaceTip {
    /// `None` until the photo of the active document is measured at this `depth`. It never waits for that.
    #[must_use]
    pub fn ready(s: &Session, depth: f32) -> Option<SurfaceTip> {
        let doc = &s.active()?.doc;
        last((doc.id, photo(doc)?.id), Shape { depth, bends: BENDS }).map(SurfaceTip)
    }

    /// Why paint does not go behind things by itself; `None` when it does.
    #[must_use]
    pub fn not_behind(&self) -> Option<&str> {
        self.0.front.as_ref().err().map(String::as_str)
    }

    /// The outline of a tip of `size` at `at`, for a stroke that began at `start`.
    #[must_use]
    pub fn outline(&self, start: [f64; 2], at: [f64; 2], size: f32) -> Option<Vec<(f32, f32)>> {
        self.tip(self.radius(start, size), at[0], at[1])?.rings.pop()
    }

    /// The pixels of `canvas` that tips of `size` along `points` cover, and how much of each, for a stroke
    /// that began at `start`.
    #[must_use]
    pub fn covered(&self, start: [f64; 2], points: &[[f64; 2]], size: f32, canvas: Rect) -> (Rect, Vec<f32>) {
        let radius = self.radius(start, size);
        let points: Vec<StrokePoint> = points.iter().map(|p| StrokePoint::without_pressure(p[0], p[1])).collect();
        let tips = tips_along(&points, |x, y| self.tip(radius, x, y));
        let area = around(&tips, canvas);
        (area, covered(&tips, area))
    }

    fn radius(&self, start: [f64; 2], size: f32) -> f64 {
        let zoom = self.0.zoom;
        self.0.radius(f64::from(size) * 0.5 * zoom, start[0] * zoom, start[1] * zoom)
    }

    fn tip(&self, radius: f64, x: f64, y: f64) -> Option<Outline> {
        let zoom = self.0.zoom;
        Some(Outline::of(&self.0.drape.tip(x * zoom, y * zoom, radius, 0.0, None)?, [x, y], 1.0, zoom))
    }
}

/// The work that measures the photo of the active document, to be done on another thread. After it
/// [`SurfaceTip::ready`] has the tip and a stroke starts at once.
///
/// # Errors
/// The sentence to show: there is no photo, or no depth model is ready.
pub fn measuring(s: &Session, depth: f32) -> Result<impl FnOnce() -> Result<()> + Send + use<>> {
    enabled(s).map_err(EngineError::Other)?;
    ready()?;
    let doc = &s.active().ok_or(EngineError::NoDocument)?.doc;
    let photo = photo(doc).ok_or(EngineError::NoDocument)?;
    let (layer, canvas) = ((doc.id, photo.id), doc.bounds());
    let surface = photo.surface().ok_or(EngineError::NoLayer(photo.id))?.clone();
    Ok(move || measured(layer, &surface, canvas, Shape { depth, bends: BENDS }).map(|_| ()))
}

/// The surface something is laid on, with nothing in front of it.
pub(super) struct Ground<'a> {
    on: &'a PhotoSurfaces,
    /// The surface as it carries on behind things, where there are any.
    carried_on: Option<Drape>,
    /// The spot the surface is at, in the copy's pixels.
    at: (f64, f64),
    /// Which pixels of the copy are the surface itself; `None` when all are.
    open: Option<Vec<bool>>,
    /// How much of each pixel of the copy is not covered by things in front.
    clear: Option<Vec<f32>>,
}

impl<'a> Ground<'a> {
    /// The surface at pixel `at` of the copy, where `selected` and `clear` leave it open.
    pub(super) fn new(on: &'a PhotoSurfaces, at: (f64, f64), selected: Option<Vec<bool>>, clear: Option<Vec<f32>>) -> Self {
        let mut open = selected;
        if let Some(clear) = &clear {
            let open = open.get_or_insert_with(|| vec![true; clear.len()]);
            open.iter_mut().zip(clear).for_each(|(open, clear)| *open &= *clear >= 0.5);
        }
        let carried_on = open.as_ref().and_then(|open| on.drape.uncovered(open, at.0, at.1));
        Ground { on, carried_on, at, open, clear }
    }

    pub(super) fn drape(&self) -> &Drape {
        self.carried_on.as_ref().unwrap_or(&self.on.drape)
    }

    /// Takes what is in front, and what `selection` leaves out, off the `coverage` of the pixels in `area`.
    pub(super) fn clear(&self, coverage: &mut [f32], area: Rect, selection: Option<&Surface>) -> Result<()> {
        let selected = selection.map(|sel| crate::allocation::read_region(sel, area, "painting on surfaces")).transpose()?;
        for (c, s) in coverage.iter_mut().zip(selected.iter().flatten()) {
            *c *= s.clamp(0.0, 1.0);
        }
        if let Some(clear) = &self.clear {
            let width = area.width() as usize;
            for (i, c) in coverage.iter_mut().enumerate().filter(|(_, c)| **c > 0.0) {
                *c *= self.on.between(clear, f64::from(area.x0) + (i % width) as f64 + 0.5, f64::from(area.y0) + (i / width) as f64 + 0.5);
            }
        }
        Ok(())
    }

    /// How lit each pixel of the copy is, compared with the well-lit part of the surface.
    pub(super) fn light(&self) -> Vec<f32> {
        let mut piece = self.on.drape.flat_piece(self.at.0, self.at.1);
        for (piece, open) in piece.iter_mut().zip(self.open.iter().flatten()) {
            *piece &= open;
        }
        light_on(&self.on.brightness, &piece)
    }
}

/// `color` for each pixel of `area`, as it looks in the `light` on the photo.
pub(super) fn lit(on: &PhotoSurfaces, light: &[f32], area: Rect, linear: bool, color: impl Fn(usize) -> [f32; 4] + Sync) -> Vec<[f32; 4]> {
    let dark = |v: f32, light: f32| if linear { v * light } else { linear_to_srgb(srgb_to_linear(v) * light).min(1.0) };
    let width = area.width() as usize;
    (0..width * area.height() as usize)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (f64::from(area.x0) + (i % width) as f64 + 0.5, f64::from(area.y0) + (i / width) as f64 + 0.5);
            let (light, color) = (on.between(light, x, y), color(i));
            [dark(color[0], light), dark(color[1], light), dark(color[2], light), color[3]]
        })
        .collect()
}

/// Where a stroke covers the photo.
struct Stroke {
    area: Rect,
    /// How much of each pixel of `area` is painted.
    coverage: Vec<f32>,
    /// How lit each pixel of the measured copy is; `None` leaves the paint flat.
    light: Option<Vec<f32>>,
}

impl Stroke {
    fn lay(
        on: &PhotoSurfaces,
        points: &[StrokePoint],
        brush: &BrushSettings,
        selection: Option<&Surface>,
        canvas: Rect,
        behind: bool,
        shadows: bool,
    ) -> Result<Stroke> {
        let open = selection.map(|sel| on.selected(sel, canvas));
        // The surface is the one the stroke first touches in the open.
        let start = points.iter().find(|p| on.pixel(p.x, p.y).is_some_and(|i| open.as_ref().is_none_or(|open| open[i])));
        let start = start.ok_or_else(|| bad("the stroke has no point on the canvas and in the selection"))?;
        let (x, y) = (start.x * on.zoom, start.y * on.zoom);
        let clear = if behind { on.front.as_ref().ok().map(|front| front.open(x as usize, y as usize)) } else { None };
        let ground = Ground::new(on, (x, y), open, clear);
        let radius = on.radius(f64::from(brush.size) * 0.5 * on.zoom, x, y);
        let outlines = tips_along(points, |x, y| {
            let tip = ground.drape().tip(x * on.zoom, y * on.zoom, radius, 0.0, None)?;
            Some(Outline::of(&tip, [x, y], f64::from(brush.hardness), on.zoom))
        });

        let area = around(&outlines, canvas);
        if area.is_empty() {
            return Err(bad("the stroke is outside the canvas"));
        }
        let mut coverage = covered(&outlines, area);
        ground.clear(&mut coverage, area, selection)?;
        let light = shadows.then(|| ground.light());
        Ok(Stroke { area, coverage, light })
    }

    /// The paint for each pixel of the stroke's area: `color` in the photo's own light.
    fn lit(&self, on: &PhotoSurfaces, color: [f32; 4], linear: bool) -> Vec<[f32; 4]> {
        match &self.light {
            Some(light) => lit(on, light, self.area, linear, |_| color),
            None => vec![color; self.coverage.len()],
        }
    }
}

/// A tip as it is drawn: rings from its hard core out to its edge, in the photo's pixels.
struct Outline {
    rings: Vec<Vec<(f32, f32)>>,
    /// How far from the middle the edge comes nearest.
    narrowest: f64,
}

impl Outline {
    fn of(tip: &Tip, middle: [f64; 2], hardness: f64, zoom: f64) -> Outline {
        let core = hardness.clamp(0.0, 1.0);
        let steps = if core >= 1.0 { 1 } else { SOFT_STEPS };
        let ring = |k: usize| -> Vec<[f64; 2]> {
            // Each ring stands for the middle of its step; a hard tip is its edge alone.
            let share = if steps == 1 { 1.0 } else { core + (1.0 - core) * (k as f64 + 0.5) / steps as f64 };
            (0..SIDES).map(|i| tip.at(share, std::f64::consts::TAU * i as f64 / SIDES as f64).map(|v| v / zoom)).collect()
        };
        let away = |p: &[f64; 2]| (p[0] - middle[0]).hypot(p[1] - middle[1]);
        let rings: Vec<_> = (0..steps).map(ring).collect();
        let narrowest = rings.last().into_iter().flatten().map(away).fold(f64::INFINITY, f64::min);
        Outline { rings: rings.into_iter().map(|r| r.into_iter().map(|p| (p[0] as f32, p[1] as f32)).collect()).collect(), narrowest }
    }

    /// The whole pixels it touches on the canvas.
    fn area(&self, canvas: Rect) -> Rect {
        let (mut low, mut high) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
        for &(x, y) in self.rings.iter().flatten() {
            low = [low[0].min(x), low[1].min(y)];
            high = [high[0].max(x), high[1].max(y)];
        }
        Rect::new(low[0].floor() as i32, low[1].floor() as i32, high[0].ceil() as i32, high[1].ceil() as i32).intersect(&canvas)
    }
}

/// The tips of a stroke through `points`, close enough together to look like one line.
fn tips_along(points: &[StrokePoint], tip: impl Fn(f64, f64) -> Option<Outline>) -> Vec<Outline> {
    let mut tips: Vec<Outline> = points.first().and_then(|p| tip(p.x, p.y)).into_iter().collect();
    // How far it still is to the next tip.
    let pitch = |tips: &[Outline]| tips.last().map_or(1.0, |t| (t.narrowest * PITCH).max(1.0));
    let mut left = pitch(&tips);
    for pair in points.windows(2) {
        let (from, to) = (&pair[0], &pair[1]);
        let length = (to.x - from.x).hypot(to.y - from.y);
        let mut at = left;
        while at <= length {
            let t = at / length;
            tips.extend(tip(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t));
            at += pitch(&tips);
        }
        left = at - length;
    }
    tips
}

/// The whole pixels of `canvas` the tips touch.
fn around(tips: &[Outline], canvas: Rect) -> Rect {
    tips.iter().fold(Rect::new(0, 0, 0, 0), |area, tip| area.union(&tip.area(canvas)))
}

/// How much of each pixel of `area` the tips cover, the most of any one of them.
fn covered(tips: &[Outline], area: Rect) -> Vec<f32> {
    let width = area.width() as usize;
    let mut all = vec![0.0f32; width * area.height() as usize];
    // A few at a time, so that their drawings don't pile up in memory.
    for some in tips.chunks(64) {
        let drawn: Vec<(Rect, Vec<f32>)> = some
            .par_iter()
            .map(|tip| {
                let part = tip.area(area);
                let mut sum = vec![0.0f32; part.width() as usize * part.height() as usize];
                for ring in &tip.rings {
                    sum.iter_mut().zip(polygon(ring, part, true)).for_each(|(s, c)| *s += c / tip.rings.len() as f32);
                }
                (part, sum)
            })
            .collect();
        for (part, drawn) in drawn.iter().filter(|(part, _)| !part.is_empty()) {
            for (y, row) in (part.y0..part.y1).zip(drawn.chunks(part.width() as usize)) {
                let start = (y - area.y0) as usize * width + (part.x0 - area.x0) as usize;
                all[start..start + row.len()].iter_mut().zip(row).for_each(|(a, v)| *a = a.max(*v));
            }
        }
    }
    all
}

pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: ON_SURFACES,
        label: LABEL,
        menu: &[],
        shortcut: None,
        params: r##"{"points":[[x,y],…],"brush":{…}?,"preset":name?,"size":0.5..5000 px? (where the stroke starts; it shrinks farther away),"hardness":0..1?,"opacity":0..1?,"color":"#rrggbb"?=foreground,"depth":0..100=50 (how far the scene reaches back: 0 a close-up, 100 a long street),"bends":0..200=100 (how much the tip bends with folds; 0 only tilts it),"behind":bool=true (goes behind the things that stand in front of where it starts; needs the model chosen for the shared Select subject tool, and without one it paints over them and the answer has `notBehind` with the reason),"shadows":bool=true (the photo's shadows fall on the paint),"layer":id?=active} (a round tip that lies on the things in the photo, the lowest visible pixel layer; it goes behind whatever the selection leaves out; paints on the active layer, or on a new one when that is the photo or can't be painted; pressure, flow, sampled tips and brush dynamics are not used; needs the model chosen for the shared Surface depth tool, desktop only, and is refused in words when none is set up)"##,
        enabled,
        run: paint_on_surfaces,
        journal: true,
    }]
}

#[cfg(test)]
#[path = "surface_paint_cmds_tests.rs"]
mod tests;
