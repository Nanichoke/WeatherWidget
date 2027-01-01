//! The landscape that is shown, and the next one that takes its place.
//!
//! Another city, other weather or a new light change nearly every drawing of the
//! landscape. Together they take longer than some frames, so they are drawn on a
//! thread of their own while the old landscape goes on moving. Then the new one
//! fades in over it.

use super::sprites::Store;
use super::vista::{paint_ring_snow, paint_vista, Scenery, Snow};
use super::*;
use std::sync::{Arc, Mutex, PoisonError};

/// Nobody has seen the board for so long that it may look different at once.
const BREAK: f64 = 1.0;
/// Landscapes kept for the way back to the city before.
const KEPT: usize = 3;
/// Between two frames of a fade.
const FADE_PAUSE: Duration = Duration::from_millis(20);

/// One landscape with its drawings, and the window that they were made for.
#[derive(Clone)]
struct Drawn {
    scenery: Scenery,
    window: Stage,
    sprites: Store,
}

#[derive(Default)]
struct Landscapes {
    shown: Option<Drawn>,
    /// Fades in over the one that is shown, since this time.
    coming: Option<(Drawn, f64)>,
    /// On its way from the other thread. Only one at a time.
    drawing: Option<Receiver<Drawn>>,
    before: Vec<Drawn>,
    seen: f64,
}

impl Landscapes {
    /// All of them for this moment. `next` is what the landscape should be.
    fn step(&mut self, ctx: &egui::Context, stage: &Stage, next: Scenery, animate: bool) {
        let now = ctx.input(|input| input.time);
        let unseen = !(0.0..BREAK).contains(&(now - self.seen));
        self.seen = now;
        if !animate || unseen || self.shown.is_none() {
            self.at_once(stage, next);
            return;
        }
        if let Some((_, since)) = self.coming {
            if now - since >= motion::LANDSCAPE_SECONDS as f64 {
                let (coming, _) = self.coming.take().expect("just seen");
                if let Some(before) = self.shown.replace(coming) {
                    self.keep(before);
                }
            }
        }
        // The sun goes on between two steps of the light.
        let mut there = false;
        let coming = self.coming.as_mut().map(|(coming, _)| coming);
        for drawn in self.shown.iter_mut().chain(coming) {
            // The last one is what will be seen.
            there = drawn.scenery.looks_like(&next);
            if there {
                drawn.scenery = next;
            }
        }
        match self.drawing.as_ref().map(Receiver::try_recv) {
            Some(Ok(drawn)) => {
                self.drawing = None;
                self.keep(drawn);
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.at_once(stage, next);
                return;
            }
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        if there {
            return;
        }
        let ready = self.before.iter().position(|drawn| {
            let same = drawn.window.size() == stage.size() && drawn.window.unit == stage.unit;
            same && drawn.scenery.looks_like(&next)
        });
        match ready {
            // A fade that has begun goes on to its end first.
            Some(index) if self.coming.is_none() => {
                let mut drawn = self.before.remove(index);
                drawn.scenery = next;
                self.coming = Some((drawn, now));
            }
            Some(_) => {}
            None if self.drawing.is_none() => self.drawing = Some(draw(ctx, *stage, next)),
            None => {}
        }
    }

    fn keep(&mut self, drawn: Drawn) {
        self.before.push(drawn);
        let spare = self.before.len().saturating_sub(KEPT);
        self.before.drain(..spare);
    }

    /// Without a fade: before the first frame, and with less motion. What has
    /// changed is drawn while it is painted.
    fn at_once(&mut self, stage: &Stage, next: Scenery) {
        self.drawing = None;
        let last = self.coming.take().map(|(coming, _)| coming);
        let sprites = last.or(self.shown.take()).map(|drawn| drawn.sprites);
        self.shown = Some(Drawn {
            scenery: next,
            window: *stage,
            sprites: sprites.unwrap_or_default(),
        });
    }

    fn share(&self) -> f32 {
        let Some((_, since)) = &self.coming else {
            return 0.0;
        };
        let way = (self.seen - since) as f32 / motion::LANDSCAPE_SECONDS;
        daylight::smooth(way, 0.0, 1.0)
    }
}

/// Makes all drawings of a landscape on another thread.
fn draw(ctx: &egui::Context, stage: Stage, scenery: Scenery) -> Receiver<Drawn> {
    let (done, drawing) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = done.send(drawn(&ctx, stage, scenery));
        ctx.request_repaint();
    });
    drawing
}

/// A context of its own takes the paint, of which only the drawings are kept.
fn drawn(ctx: &egui::Context, stage: Stage, scenery: Scenery) -> Drawn {
    let sprites = Store::default();
    let lock = || sprites.lock().unwrap_or_else(PoisonError::into_inner);
    lock().eager = true;
    let easel = egui::Context::default();
    let options = ctx.tessellation_options(|options| *options);
    easel.tessellation_options_mut(|own| *own = options);
    let mut input = egui::RawInput {
        screen_rect: Some(stage.window),
        ..Default::default()
    };
    if let Some(viewport) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
        viewport.native_pixels_per_point = Some(ctx.pixels_per_point());
    }
    let _ = easel.run(input, |easel| {
        let painter = easel.layer_painter(egui::LayerId::background());
        paint_vista(&painter, &stage, &scenery, &sprites, 1.0);
        let center = stage.window.center();
        paint_ring_snow(&painter, (center, 100.0), &scenery, &sprites);
    });
    lock().eager = false;
    Drawn {
        scenery,
        window: stage,
        sprites,
    }
}

/// What is painted in this frame: one landscape, or two while they change.
pub(in crate::board) struct Layers {
    below: Drawn,
    above: Option<(Drawn, f32)>,
}

/// `next` is nothing while the weather of a city is still unknown: the landscape
/// stays as it is until then.
pub(in crate::board) fn landscape(
    ctx: &egui::Context,
    id: egui::Id,
    stage: &Stage,
    next: Option<Scenery>,
    animate: bool,
) -> Layers {
    let all = ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Arc<Mutex<Landscapes>>>(id)
            .clone()
    });
    let mut all = all.lock().unwrap_or_else(PoisonError::into_inner);
    let next = next.unwrap_or_else(|| {
        let coming = all.coming.as_ref().map(|(coming, _)| coming);
        let last = coming.or(all.shown.as_ref());
        last.map_or_else(Scenery::unknown, |drawn| drawn.scenery)
    });
    all.step(ctx, stage, next, animate);
    if all.coming.is_some() {
        ctx.request_repaint_after(FADE_PAUSE);
    }
    let share = all.share();
    Layers {
        below: all.shown.clone().expect("every step leaves one"),
        above: all.coming.as_ref().map(|(drawn, _)| (drawn.clone(), share)),
    }
}

impl Layers {
    pub(in crate::board) fn paint(&self, painter: &egui::Painter, stage: &Stage, time: f32) {
        let Drawn {
            scenery, sprites, ..
        } = &self.below;
        paint_vista(painter, stage, scenery, sprites, time);
        if let Some((above, share)) = &self.above {
            let mut painter = painter.clone();
            painter.multiply_opacity(*share);
            paint_vista(&painter, stage, &above.scenery, &above.sprites, time);
        }
    }

    /// On the ring, whose middle and radius are given.
    pub(in crate::board) fn paint_ring_snow(&self, painter: &egui::Painter, ring: (Pos2, f32)) {
        let snowy = |drawn: &Drawn| drawn.scenery.snow != Snow::None;
        let layer = |drawn: &Drawn, opacity: f32| {
            let mut painter = painter.clone();
            painter.multiply_opacity(opacity);
            paint_ring_snow(&painter, ring, &drawn.scenery, &drawn.sprites);
        };
        match &self.above {
            // It melts only when none comes over it.
            Some((above, share)) if !snowy(above) => layer(&self.below, 1.0 - share),
            _ => layer(&self.below, 1.0),
        }
        if let Some((above, share)) = &self.above {
            layer(above, *share);
        }
    }

    /// How much snow is falling, from 0 to 1.
    pub(in crate::board) fn snowfall(&self) -> f32 {
        let falls = |drawn: &Drawn| (drawn.scenery.snow == Snow::Falling) as u8 as f32;
        let below = falls(&self.below);
        match &self.above {
            Some((above, share)) => egui::lerp(below..=falls(above), *share),
            None => below,
        }
    }

    /// Nothing is fading.
    #[cfg(test)]
    pub(in crate::board) fn settled(&self) -> Option<Scenery> {
        self.above.is_none().then_some(self.below.scenery)
    }
}
