//! Drawings that stay the same from frame to frame, kept as triangles. Trees,
//! icons and the ground are made of thousands of points; moving, scaling and
//! swaying them is much cheaper than drawing them again.

use super::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Everything that the shape and the colours of a drawing depend on, besides
/// its place and its size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Look {
    pub(super) climate: Climate,
    pub(super) sky: Sky,
    pub(super) dark: i32,
    pub(super) light: [i32; 3],
    pub(super) pixels: i32,
    /// For one of two states of the same thing.
    pub(super) variant: usize,
    /// For what is laid out on the window instead of being one thing.
    pub(super) room: Option<[u32; 5]>,
    pub(super) wash: Wash,
}

#[derive(Default)]
struct Sprite {
    drawn: Option<(Look, f32)>,
    /// What was asked for in the frame before.
    asked: Option<(Look, f32)>,
    /// In the units of its pen.
    mesh: egui::Mesh,
    /// The same on the screen, and where that is.
    shown: Option<([f32; 12], Arc<egui::Mesh>)>,
}

pub(super) type Name = (&'static str, usize);

#[derive(Default)]
pub(super) struct Shelf {
    sprites: HashMap<Name, Sprite>,
    /// Keep everything from its first frame on.
    pub(super) eager: bool,
    /// The frame, and the time that it has spent on drawings in a new size.
    spent: (u64, Duration),
}

pub(super) type Store = Arc<Mutex<Shelf>>;

/// After the board has got another size, its drawings are renewed one after the
/// other, so that no frame takes long. Until then they are stretched a little.
const PATIENCE: Duration = Duration::from_millis(2);

impl Pen<'_> {
    pub(super) fn look(&self, scene: &Scene) -> Look {
        let fine = |part: f32| (part * 255.0).round() as i32;
        Look {
            climate: scene.climate,
            sky: scene.sky,
            dark: fine(scene.sun.dark),
            light: [0; 3],
            pixels: (self.painter.pixels_per_point() * 1000.0) as i32,
            variant: 0,
            room: None,
            wash: Wash::Things,
        }
    }

    /// Shows what `paint` draws, and calls it only when the look has changed.
    /// `lean` is how far something one unit above the ground sways to the right.
    pub(super) fn sprite(&self, name: Name, look: Look, lean: f32, paint: impl Fn(&Pen<'_>)) {
        if self.tape.is_some() {
            // Part of a larger drawing.
            paint(self);
            return;
        }
        let seed = name.1 as f32 * 37.0 + name.0.len() as f32 * 13.0;
        let store = self.shelf.cloned().unwrap_or_else(|| {
            self.painter.ctx().data_mut(|data| {
                data.get_temp_mut_or_default::<Store>(egui::Id::new("board-sprites"))
                    .clone()
            })
        });
        let mut store = store.lock().unwrap_or_else(PoisonError::into_inner);
        let Shelf {
            sprites,
            eager,
            spent,
        } = &mut *store;
        let frame = self.painter.ctx().cumulative_pass_nr();
        if spent.0 != frame {
            *spent = (frame, Duration::ZERO);
        }
        let sprite = sprites.entry(name).or_default();
        let scale = self.scale();
        let standing = sprite.asked.replace((look, scale)) == Some((look, scale));
        // While the board grows or shrinks, the triangles of a similar size do.
        // Those of quite another size do as well when this frame has no time left.
        let fits = sprite.drawn.is_some_and(|(drawn, at)| {
            let stretch = scale / at;
            drawn == look
                && ((0.87..1.15).contains(&stretch)
                    || !standing && (0.6..1.7).contains(&stretch)
                    || spent.1 > PATIENCE && (0.2..5.0).contains(&stretch))
        });
        if !fits {
            if look.room.is_some() && !standing && !*eager {
                // Another layout in every frame is not worth keeping.
                drop(store);
                self.painted(seed, look.wash, paint);
                return;
            }
            let begin = Instant::now();
            sprite.mesh = self.recorded(paint);
            wash::over(&mut sprite.mesh, look.wash, seed);
            sprite.drawn = Some((look, scale));
            sprite.shown = None;
            spent.1 += begin.elapsed();
        }
        // Finer steps could not be seen.
        let lean = (lean * 900.0).round() / 900.0;
        let (origin, right, down) = (self.origin, self.right, self.down);
        let Edge { window, radius } = self.edge;
        let place = [
            origin.x,
            origin.y,
            right.x,
            right.y,
            down.x,
            down.y,
            lean,
            radius,
            window.left(),
            window.top(),
            window.right(),
            window.bottom(),
        ];
        let mesh = match &sprite.shown {
            Some((at, mesh)) if *at == place => mesh.clone(),
            _ => {
                let mesh = Arc::new(self.placed(sprite.mesh.clone(), lean));
                sprite.shown = Some((place, mesh.clone()));
                mesh
            }
        };
        self.painter.add(egui::Shape::Mesh(mesh));
    }

    /// A drawing that is another one in every frame, painted like the sprites.
    pub(super) fn painted(&self, seed: f32, wash: Wash, paint: impl Fn(&Pen<'_>)) {
        if self.tape.is_some() {
            paint(self);
            return;
        }
        let mut mesh = self.recorded(paint);
        wash::over(&mut mesh, wash, seed);
        self.painter.add(egui::Shape::mesh(self.placed(mesh, 0.0)));
    }

    fn placed(&self, mut mesh: egui::Mesh, lean: f32) -> egui::Mesh {
        for vertex in &mut mesh.vertices {
            let Pos2 { x, y } = vertex.pos;
            vertex.pos = self.at(x - lean * y, y);
        }
        self.edge.cut(&mut mesh);
        mesh
    }

    /// The triangles of a drawing, upright around (0, 0).
    fn recorded(&self, paint: impl Fn(&Pen<'_>)) -> egui::Mesh {
        let tape = RefCell::default();
        let scale = self.scale();
        paint(&Pen {
            tape: Some(&tape),
            origin: Pos2::ZERO,
            right: vec2(scale, 0.0),
            down: vec2(0.0, scale),
            ..*self
        });
        let options = egui::epaint::TessellationOptions {
            // Wet edges.
            feathering_size_in_pixels: 1.7,
            round_rects_to_pixels: false,
            round_line_segments_to_pixels: false,
            ..self.painter.ctx().tessellation_options(|options| *options)
        };
        let mut mesh = self.triangles(tape.into_inner(), options);
        for vertex in &mut mesh.vertices {
            vertex.pos = (vertex.pos.to_vec2() / scale).to_pos2();
        }
        mesh
    }

    pub(super) fn triangles(
        &self,
        shapes: impl IntoIterator<Item = egui::Shape>,
        options: egui::epaint::TessellationOptions,
    ) -> egui::Mesh {
        let options = egui::epaint::TessellationOptions {
            // Those lie in the texture of the letters, which may change.
            prerasterized_discs: false,
            ..options
        };
        let pixels = self.painter.pixels_per_point();
        let mut triangles = egui::epaint::Tessellator::new(pixels, options, [1, 1], Vec::new());
        let mut mesh = egui::Mesh::default();
        for shape in shapes {
            triangles.tessellate_shape(shape, &mut mesh);
        }
        mesh
    }
}
