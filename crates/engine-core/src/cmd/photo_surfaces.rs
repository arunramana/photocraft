//! The surfaces in a photo, for paint that lies on them ([`photocraft_algo::drape`]).
//!
//! Their shape comes from a depth map by the model the person chose for the shared Craft AI tool
//! "Surface depth" (desktop only; see `depth_ai`), measured on a reduced copy of the photo. The last
//! photo's depth is kept, so only the first stroke on a photo waits for the model. The things that stand in
//! front are found with the depth and the model chosen for "Select subject"; without one the rest still works.

use std::hash::Hasher as _;
use std::sync::{Arc, Mutex, PoisonError};

use photocraft_algo::drape::Drape;
use photocraft_algo::in_front::InFront;
use photocraft_doc::{DocId, LayerId};
use photocraft_geom::Rect;
use photocraft_raster::Surface;

use super::lamp_cmds::{Reduced, ai_depth, reduced};
use crate::{EngineError, Result};

/// The longer side of the copy the surfaces are measured on.
const SIDE: u32 = 800;
/// The camera's focal length, as a fraction of the photo's longer side: a normal lens.
const FOCAL: f32 = 1.1;
/// How much farther away than the nearest thing the farthest is at a depth of 50, and how many times
/// that extra distance a depth of 100 has. A depth map gives the order of things, not their distance.
const FAR: f32 = 2.9;
const DEEPEST: f32 = 10.0;

/// How the depth map is read, both in percent.
#[derive(Clone, Copy, PartialEq)]
pub struct Shape {
    /// How far the scene reaches back: 0 a close-up, 50 a room, 100 a long street.
    pub depth: f32,
    /// How deep folds and bends count: 100 as the depth map has them, 0 ironed out.
    pub bends: f32,
}

/// The things in front, or the sentence that says why they are not known.
pub type Front = std::result::Result<Arc<InFront>, String>;

/// The surfaces in one photo.
pub struct PhotoSurfaces {
    pub drape: Drape,
    /// What stands in front, in the copy's pixels, or why that is not known.
    pub front: Front,
    /// How far each pixel of the copy is from the camera.
    distance: Vec<f32>,
    /// How bright each pixel of the copy is, in linear light.
    pub brightness: Vec<f32>,
    /// The size of the copy they are measured on, and how many of its pixels fit in one of the photo's.
    pub size: (usize, usize),
    pub zoom: f64,
}

impl PhotoSurfaces {
    /// The surfaces of `photo`, a layer of an image that fills `canvas`. `measure` gives the depth of a
    /// copy of it: 0 the farthest and 1 the nearest, one value per pixel. What stands in front is not looked for.
    ///
    /// # Errors
    /// The words of `measure`, or that its depth has no shape in it.
    pub fn new(photo: &Surface, canvas: Rect, shape: Shape, measure: impl FnOnce(&[[f32; 4]], usize, usize, bool) -> Result<Vec<f32>>) -> Result<Self> {
        let copy = reduced(photo, canvas, SIDE);
        let near = measure(&copy.px, copy.size.0, copy.size.1, copy.linear)?;
        Self::of(&copy, canvas, shape, &near, Err(String::new()))
    }

    fn of(copy: &Reduced, canvas: Rect, shape: Shape, near: &[f32], front: Front) -> Result<Self> {
        let (w, h) = copy.size;
        let far = 1.0 + (FAR - 1.0) * DEEPEST.powf(shape.depth / 50.0 - 1.0);
        // A depth map is even in 1 / distance.
        let distance: Vec<f32> = near.iter().map(|n| 1.0 / (1.0 / far + (1.0 - 1.0 / far) * n.clamp(0.0, 1.0))).collect();
        let drape = Drape::new(&distance, w, h, FOCAL * w.max(h) as f32, shape.bends / 100.0)
            .ok_or_else(|| EngineError::Other("The shape of this photo could not be measured.".into()))?;
        let light = |v: f32| if copy.linear { v } else { photocraft_color::convert::srgb_to_linear(v) };
        let brightness = copy.px.iter().map(|p| 0.2126 * light(p[0]) + 0.7152 * light(p[1]) + 0.0722 * light(p[2])).collect();
        Ok(Self { drape, front, distance, brightness, size: (w, h), zoom: w as f64 / f64::from(canvas.width().max(1)) })
    }

    /// The pixel of the copy that shows (`x`, `y`) of the photo; `None` outside it.
    #[must_use]
    pub fn pixel(&self, x: f64, y: f64) -> Option<usize> {
        let (w, h) = self.size;
        let (x, y) = (x * self.zoom, y * self.zoom);
        (x >= 0.0 && y >= 0.0 && x < w as f64 && y < h as f64).then(|| y as usize * w + x as usize)
    }

    /// Which pixels of the copy are selected by `selection`, of an image that fills `canvas`.
    #[must_use]
    pub fn selected(&self, selection: &Surface, canvas: Rect) -> Vec<bool> {
        reduced(selection, canvas, SIDE).px.iter().map(|p| p[0] >= 0.5).collect()
    }

    /// `values`, one per pixel of the copy, read between them at (`x`, `y`) of the photo.
    #[must_use]
    pub fn between(&self, values: &[f32], x: f64, y: f64) -> f32 {
        let (w, h) = self.size;
        let place = |v: f64, n: usize| {
            let v = (v * self.zoom - 0.5).clamp(0.0, (n - 1) as f64);
            (v as usize, (v as usize + 1).min(n - 1), v.fract() as f32)
        };
        let ((x0, x1, tx), (y0, y1, ty)) = (place(x, w), place(y, h));
        let row = |y: usize| values[y * w + x0] * (1.0 - tx) + values[y * w + x1] * tx;
        row(y0) * (1.0 - ty) + row(y1) * ty
    }

    /// The radius, in the depth map's unit, of a tip that looks `pixels` wide to each side when it faces
    /// the camera at (`x`, `y`), all in the copy's pixels.
    #[must_use]
    pub fn radius(&self, pixels: f64, x: f64, y: f64) -> f64 {
        let (w, h) = self.size;
        let i = (y.max(0.0) as usize).min(h - 1) * w + (x.max(0.0) as usize).min(w - 1);
        pixels * f64::from(self.distance[i]) / f64::from(FOCAL * w.max(h) as f32)
    }
}

/// What was measured last.
struct Measured {
    /// Where the photo was seen last.
    layer: (DocId, LayerId),
    /// The photo and the models that measured it.
    of: u64,
    near: Vec<f32>,
    front: Front,
    shape: Shape,
    surfaces: Arc<PhotoSurfaces>,
}

static LAST: Mutex<Option<Measured>> = Mutex::new(None);

/// The surfaces of `photo`, which is `layer` and fills `canvas`, by the chosen depth model.
///
/// # Errors
/// The sentence to show: no depth model is ready, or it failed.
pub fn measured(layer: (DocId, LayerId), photo: &Surface, canvas: Rect, shape: Shape) -> Result<Arc<PhotoSurfaces>> {
    let models = format!("{} {:?}", ready()?, outliner());
    kept(&LAST, layer, &reduced(photo, canvas, SIDE), canvas, shape, &models, |copy| {
        let near = ai_depth(&copy.px, copy.size.0, copy.size.1, copy.linear)?;
        let front = in_front(copy, &near);
        Ok((near, front))
    })
}

/// As [`measured`], where `measure` runs the models for the depth and what is in front, only when `last` is of
/// another photo or other `models`.
fn kept(
    last: &Mutex<Option<Measured>>,
    layer: (DocId, LayerId),
    copy: &Reduced,
    canvas: Rect,
    shape: Shape,
    models: &str,
    measure: impl FnOnce(&Reduced) -> Result<(Vec<f32>, Front)>,
) -> Result<Arc<PhotoSurfaces>> {
    let mut hash = std::hash::DefaultHasher::new();
    hash.write(models.as_bytes());
    hash.write_usize(copy.size.0);
    for v in copy.px.iter().flatten() {
        hash.write_u32(v.to_bits());
    }
    let of = hash.finish();
    let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
    let (near, front) = match last.take_if(|kept| kept.of == of) {
        Some(kept) if kept.shape == shape => {
            let surfaces = Arc::clone(&kept.surfaces);
            *last = Some(Measured { layer, ..kept });
            return Ok(surfaces);
        }
        Some(kept) => (kept.near, kept.front),
        None => measure(copy)?,
    };
    let surfaces = Arc::new(PhotoSurfaces::of(copy, canvas, shape, &near, front.clone())?);
    *last = Some(Measured { layer, of, near, front, shape, surfaces: Arc::clone(&surfaces) });
    Ok(surfaces)
}

/// The surfaces of `layer` as they were measured last, if that was with this `shape`. It never waits for a
/// measurement, and never starts one.
pub fn last(layer: (DocId, LayerId), shape: Shape) -> Option<Arc<PhotoSurfaces>> {
    let last = LAST.try_lock().ok()?;
    last.as_ref().filter(|kept| kept.layer == layer && kept.shape == shape).map(|kept| Arc::clone(&kept.surfaces))
}

/// The model that outlines things, or `Err` with the sentence that says why there is none.
#[cfg(not(target_arch = "wasm32"))]
fn outliner() -> std::result::Result<String, String> {
    super::outline_ai::ready().map_err(|reason| format!("choose a model for Select subject in Set up AI. ({reason})"))
}

#[cfg(target_arch = "wasm32")]
fn outliner() -> std::result::Result<String, String> {
    Err("Finding what is in front needs the desktop app".into())
}

/// What stands in front in a photo with the depth `near`.
#[cfg(not(target_arch = "wasm32"))]
fn in_front(copy: &Reduced, near: &[f32]) -> Front {
    outliner()?;
    let (w, h) = copy.size;
    let encoded = copy.linear.then(|| super::lamp_cmds::encoded(&copy.px));
    let photo = super::outline_ai::Outliner::new(encoded.as_deref().unwrap_or(&copy.px), w, h)?;
    let found = InFront::find(near, w, h, |x, y| photo.at(x, y))?;
    found.map(Arc::new).ok_or_else(|| "The depth map does not fit the photo.".to_owned())
}

#[cfg(target_arch = "wasm32")]
fn in_front(_: &Reduced, _: &[f32]) -> Front {
    outliner().map(|_| Arc::new(InFront::default()))
}

/// The model that measures the depth, or `Err` saying why it can't, before anything starts.
///
/// # Errors
/// The sentence to show.
#[cfg(not(target_arch = "wasm32"))]
pub fn ready() -> Result<String> {
    super::depth_ai::ready().map_err(|reason| {
        EngineError::Other(format!("Painting on surfaces needs a depth model, and none is ready. Choose one for Surface depth in Set up AI. ({reason})"))
    })
}

/// The browser build has no model to run.
///
/// # Errors
/// Always.
#[cfg(target_arch = "wasm32")]
pub fn ready() -> Result<String> {
    Err(EngineError::Other("Painting on surfaces needs the desktop app".into()))
}

#[cfg(test)]
#[path = "photo_surfaces_tests.rs"]
mod tests;
