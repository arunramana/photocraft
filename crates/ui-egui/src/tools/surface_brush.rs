//! The Brush's On Surfaces switch: strokes go through `paint.onSurfaces`, so they lie on the things in the photo,
//! and the cursor is the tip as it lies there.
//!
//! The photo is measured on a thread of its own when the switch goes on, and again when the photo or the Depth
//! changes. Until that is done the cursor is the ordinary ring and a press says to wait.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use craft::behavior::kurbo::BezPath;
use craft::ui::canvas_controls::{HoverOutline, HoverShape};
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Props as _, Show as _, bind_tracked};
use photocraft_engine::surface_paint_cmds::{SurfaceTip, measuring};
use photocraft_geom::Rect;
use serde_json::{Value, json};

use super::option_cells::number;
use crate::PhotocraftApp;
use crate::state::Tool;

/// What the switch keeps between passes.
#[derive(Default)]
pub(crate) struct SurfaceBrush {
    /// The answer of the measurement that runs.
    running: Option<Receiver<Result<(), String>>>,
    /// The tip under the pointer in this pass, in document pixels.
    tip: Option<BezPath>,
}

/// Whether strokes of `tool` go on surfaces.
pub(crate) fn on(app: &PhotocraftApp, tool: Tool) -> bool {
    tool == Tool::Brush && app.ui.tool_options.brush_on_surfaces
}

fn ready(app: &PhotocraftApp) -> Option<SurfaceTip> {
    SurfaceTip::ready(&app.session, app.ui.tool_options.brush_surface_depth)
}

/// Shows `why` on the status line.
fn say(app: &mut PhotocraftApp, why: String, error: bool) {
    app.ui.status = why;
    app.ui.status_error = error;
}

/// Measures the photo when the switch is on and that is still to do. When it can't be done, the switch goes off
/// and the status line says why.
pub(crate) fn each_pass(app: &mut PhotocraftApp) {
    let answer = match app.surface_brush.running.as_ref().map(Receiver::try_recv) {
        Some(Err(TryRecvError::Empty)) => return,
        Some(Ok(answer)) => Some(answer),
        Some(Err(TryRecvError::Disconnected)) => Some(Err(tl!("The shape of this photo could not be measured.").to_owned())),
        None => None,
    };
    app.surface_brush.running = None;
    if let Some(Err(why)) = answer {
        app.ui.tool_options.brush_on_surfaces = false;
        say(app, why, true);
        return;
    }
    let tool = app.ui.tool;
    if !on(app, tool) || app.session.active().is_none() || ready(app).is_some() {
        if answer.is_some() {
            let not_behind = ready(app).and_then(|tip| tip.not_behind().map(str::to_owned));
            match not_behind {
                None => say(app, tl!("Ready to paint on surfaces").to_owned(), false),
                Some(why) => {
                    let ready = tl!("Ready, but paint won't go behind things by itself: {reason}");
                    say(app, crate::i18n::fmt(ready, &[("reason", &why)]), false);
                }
            }
        }
        return;
    }
    let (send, running) = channel();
    let ctx = app.ctx().clone();
    let started = measuring(&app.session, app.ui.tool_options.brush_surface_depth).map_err(|e| e.to_string()).and_then(|work| {
        let work = move || {
            // The answer is dropped when the app is gone.
            let _ = send.send(work().map_err(|e| e.to_string()));
            ctx.request_repaint();
        };
        std::thread::Builder::new().name("measure-surfaces".into()).spawn(work).map_err(|e| e.to_string())
    });
    match started {
        Ok(_) => {
            app.surface_brush.running = Some(running);
            say(app, tl!("Measuring the photo…").to_owned(), false);
        }
        Err(why) => {
            app.ui.tool_options.brush_on_surfaces = false;
            say(app, why, true);
        }
    }
}

/// Whether a press has to wait for the measurement, which the status line then says.
pub(crate) fn must_wait(app: &mut PhotocraftApp, tool: Tool) -> bool {
    let wait = on(app, tool) && ready(app).is_none();
    if wait {
        say(app, tl!("Still measuring the photo; try again in a moment").to_owned(), false);
    }
    wait
}

/// The params of a stroke's `paint.onSurfaces`; the size, hardness, opacity and colour are the brush's.
pub(crate) fn params(app: &PhotocraftApp, points: &[Vec<f64>]) -> Value {
    json!({"points": points, "depth": app.ui.tool_options.brush_surface_depth})
}

/// The document pixels that the stroke covers from the point before `from` to the last of `points`, and how much
/// of each.
pub(crate) fn covered(app: &PhotocraftApp, points: &[[f64; 3]], from: usize) -> Option<(Rect, Vec<f32>)> {
    let (tip, start, doc) = (ready(app)?, points.first()?, &app.session.active()?.doc);
    let new: Vec<[f64; 2]> = points.iter().skip(from.saturating_sub(1)).map(|p| [p[0], p[1]]).collect();
    Some(tip.covered([start[0], start[1]], &new, app.session.tools.brush.size, doc.bounds()))
}

/// Keeps the tip that lies at `at` for [`show_tip`]; false when there is none, so the ordinary ring shows. `start` is
/// where the stroke that is painted began.
pub(crate) fn hold_tip(app: &mut PhotocraftApp, at: [f64; 2], start: Option<[f64; 2]>) -> bool {
    app.surface_brush.tip = None;
    if !on(app, app.ui.tool) {
        return false;
    }
    let Some(ring) = ready(app).and_then(|tip| tip.outline(start.unwrap_or(at), at, app.session.tools.brush.size)) else { return false };
    app.surface_brush.tip = Some(path(&ring));
    true
}

/// A closed path through `ring`.
fn path(ring: &[(f32, f32)]) -> BezPath {
    let mut path = BezPath::new();
    for (i, &(x, y)) in ring.iter().enumerate() {
        let at = (f64::from(x), f64::from(y));
        if i == 0 { path.move_to(at) } else { path.line_to(at) }
    }
    path.close_path();
    path
}

/// Shows the tip [`hold_tip`] kept, in the place of the pointer, over the canvas body `rect`.
pub(crate) fn show_tip(ui: &mut egui::Ui, app: &mut PhotocraftApp, rect: egui::Rect) {
    if let Some(tip) = app.surface_brush.tip.take() {
        HoverOutline::new(tl!("Brush tip on the surface"), Some(HoverShape::Path(tip))).show_at(ui, rect);
    }
}

/// The Brush's own members of the options bar: the switch and, when it is on, the Depth.
pub(crate) fn members(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    if app.ui.tool != Tool::Brush {
        return;
    }
    Checkbox::new(bind_tracked!(app.ui.tool_options => brush_on_surfaces))
        .label(tl!("On Surfaces").to_owned())
        .tooltip(tl!("Paint lies on the things in the photo and goes behind the things in front").to_owned())
        .show(ui);
    if app.ui.tool_options.brush_on_surfaces {
        number(tl!("Depth"), bind_tracked!(app.ui.tool_options => brush_surface_depth), 0.0..=100.0)
            .whole()
            .popup_slider()
            .tooltip(tl!("How far the photo reaches back: low for a close-up, high for a long street"))
            .show(ui);
    }
}

#[cfg(test)]
#[path = "surface_brush_tests.rs"]
mod tests;
