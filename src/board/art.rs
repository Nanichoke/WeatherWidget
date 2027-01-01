//! Drawing of the board with egui shapes only: no image files.
//!
//! Everything is given in board units (see `board_unit`), y pointing down.
//! Trees, stones and icons are drawn around their own point (0, 0).

use super::daylight::Phase;
use super::*;
use std::f32::consts::{PI, TAU};

mod brush;
mod edge;
pub(super) mod emblems;
mod land;
pub(super) mod landscape;
mod sprites;
pub(super) mod vista;
mod wash;

use edge::Edge;
use sprites::Look;
use wash::{grain, Wash};

const WHITE: Color32 = rgb(0xffffff);

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Colours from the top of the window down to its bottom. The hills hide all
/// below the third one, except between them.
pub(super) struct SkyColors([(f32, Color32); 4]);

impl SkyColors {
    /// Colour at a share of the height of the window.
    pub(super) fn at(&self, share: f32) -> Color32 {
        let next = self.0.iter().position(|(stop, _)| share <= *stop);
        let next = next.unwrap_or(self.0.len() - 1).max(1);
        let ((from, above), (to, below)) = (self.0[next - 1], self.0[next]);
        above.lerp_to_gamma(below, ((share - from) / (to - from)).clamp(0.0, 1.0))
    }
}

/// How much of the sun, the moon and their colours the clouds let through.
fn clearness(sky: Sky) -> f32 {
    match sky {
        Sky::Clear | Sky::Wind => 1.0,
        Sky::Cloudy => 0.42,
        Sky::Snow | Sky::Fog => 0.34,
        Sky::Drizzle => 0.26,
        Sky::Rain => 0.12,
        Sky::Storm => 0.08,
    }
}

/// Always the same number between 0 and 1 for the same arguments.
fn noise(index: usize, salt: f32) -> f32 {
    ((index as f32 * 12.9898 + salt * 78.233).sin() * 43_758.547)
        .fract()
        .abs()
}

struct Pen<'a> {
    painter: &'a egui::Painter,
    /// Takes the shapes instead of the painter, see `sprites`.
    tape: Option<&'a std::cell::RefCell<Vec<egui::Shape>>>,
    /// Where its sprites are kept. Nothing for the common place.
    shelf: Option<&'a sprites::Store>,
    origin: Pos2,
    /// One unit to the right and one unit down, in points. Mirrored or turned
    /// for some objects, but never skewed.
    right: Vec2,
    down: Vec2,
    /// Nothing is painted outside of it.
    edge: Edge,
}

impl<'a> Pen<'a> {
    fn new(painter: &'a egui::Painter, origin: Pos2, scale: f32) -> Self {
        Self {
            painter,
            tape: None,
            shelf: None,
            origin,
            right: vec2(scale, 0.0),
            down: vec2(0.0, scale),
            edge: Edge::NONE,
        }
    }

    /// For everything that is laid out on the window. One unit is a point on the
    /// board of the usual size.
    fn board(painter: &'a egui::Painter, stage: &Stage) -> Self {
        Self {
            edge: Edge {
                window: stage.window,
                radius: stage.radius,
            },
            ..Self::new(painter, stage.window.min, stage.unit)
        }
    }

    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.origin + self.right * x + self.down * y
    }

    fn add(&self, shape: egui::Shape) {
        match self.tape {
            Some(tape) => tape.borrow_mut().push(shape),
            None if self.edge.touches(shape.visual_bounding_rect()) => {
                let options = self.painter.ctx().tessellation_options(|options| *options);
                let mut mesh = self.triangles([shape], options);
                self.edge.cut(&mut mesh);
                self.painter.add(egui::Shape::mesh(mesh));
            }
            None => {
                self.painter.add(shape);
            }
        }
    }

    fn scale(&self) -> f32 {
        self.down.length()
    }

    /// A pen for an object standing at (x, y). `flip` -1 mirrors left and right.
    fn object(&self, x: f32, y: f32, scale: f32, flip: f32) -> Pen<'a> {
        Pen {
            origin: self.origin + self.right * x + self.down * y,
            right: self.right * scale * flip,
            down: self.down * scale,
            ..*self
        }
    }

    /// The same pen turned around (x, y), so that +x points further down for
    /// positive `degrees`.
    fn turned(&self, x: f32, y: f32, degrees: f32) -> Pen<'a> {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let right = self.right * cos + self.down * sin;
        let down = self.down * cos - self.right * sin;
        Pen {
            origin: self.origin + (self.right - right) * x + (self.down - down) * y,
            right,
            down,
            ..*self
        }
    }

    fn oval(&self, x: f32, y: f32, rx: f32, ry: f32, color: Color32) {
        self.tilted(x, y, rx, ry, 0.0, color);
    }

    /// An oval turned clockwise by `degrees`.
    fn tilted(&self, x: f32, y: f32, rx: f32, ry: f32, degrees: f32, color: Color32) {
        let points = rx.max(ry) * self.scale();
        if rx.min(ry) * self.scale() < 0.05 {
            return;
        }
        let (sin, cos) = degrees.to_radians().sin_cos();
        let place = |(along, up): &(f32, f32)| {
            let (px, py) = (along * rx, up * ry);
            (x + px * cos - py * sin, y + px * sin + py * cos)
        };
        let circle = unit_circle(points);
        // Nothing to correct on an oval, and there are thousands of them.
        let places = circle
            .iter()
            .map(place)
            .map(|(x, y)| self.at(x, y))
            .collect();
        self.add(egui::Shape::convex_polygon(
            places,
            color,
            egui::Stroke::NONE,
        ));
    }

    /// The corners of a closed outline, without those that egui cannot soften:
    /// it needs a direction at each of them, and gives positions that are not
    /// numbers where two are the same or where the outline runs straight back.
    /// Sharp points lose their tip, or softening draws it out to a long hair.
    fn corners(&self, points: &[(f32, f32)]) -> Vec<Pos2> {
        let mut places: Vec<_> = points.iter().map(|(x, y)| self.at(*x, *y)).collect();
        loop {
            let count = places.len();
            let bad = (0..count).find(|index| {
                let here = places[*index];
                let before = here - places[(index + count - 1) % count];
                let after = places[(index + 1) % count] - here;
                before.length() < 0.01 || before.normalized().dot(after.normalized()) < -0.9999
            });
            match bad {
                Some(index) if count >= 3 => {
                    places.remove(index);
                }
                _ => break,
            }
        }
        let count = places.len();
        if count < 3 {
            return places;
        }
        let mut blunt = Vec::with_capacity(count + 4);
        for (index, here) in places.iter().enumerate() {
            let before = *here - places[(index + count - 1) % count];
            let after = places[(index + 1) % count] - *here;
            if before.normalized().dot(after.normalized()) < -0.72 {
                let cut = |side: Vec2| side.normalized() * (side.length() * 0.3).min(0.45);
                blunt.extend([*here - cut(before), *here + cut(after)]);
            } else {
                blunt.push(*here);
            }
        }
        blunt
    }

    /// Filled shape. Every point must be visible from the first one.
    fn poly(&self, points: &[(f32, f32)], color: Color32) {
        let places = self.corners(points);
        if places.len() < 3 {
            return;
        }
        self.add(egui::Shape::convex_polygon(
            places,
            color,
            egui::Stroke::NONE,
        ));
    }

    /// Line with round ends.
    fn line(&self, points: &[(f32, f32)], width: f32, color: Color32) {
        let points: Vec<_> = points.iter().map(|(x, y)| self.at(*x, *y)).collect();
        let width = width * self.scale();
        if width > 2.0 && color.is_opaque() {
            for end in [points.first(), points.last()].into_iter().flatten() {
                self.add(egui::Shape::circle_filled(*end, width / 2.0, color));
            }
        }
        self.add(egui::Shape::line(points, egui::Stroke::new(width, color)));
    }

    fn ring(&self, x: f32, y: f32, rx: f32, ry: f32, width: f32, color: Color32) {
        self.add(egui::Shape::ellipse_stroke(
            self.at(x, y),
            vec2(rx, ry) * self.scale(),
            egui::Stroke::new(width * self.scale(), color),
        ));
    }

    /// Soft round light, brightest in the middle.
    fn glow(&self, x: f32, y: f32, rx: f32, ry: f32, color: Color32) {
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(self.at(x, y), color);
        for step in 0..=32_u32 {
            let (sin, cos) = (step as f32 / 32.0 * TAU).sin_cos();
            mesh.colored_vertex(self.at(x + cos * rx, y + sin * ry), Color32::TRANSPARENT);
            if step > 0 {
                mesh.add_triangle(0, step, step + 1);
            }
        }
        self.add(egui::Shape::mesh(mesh));
    }

    /// A flat oval whose edge dissolves, for shadows and for light.
    fn soft(&self, x: f32, y: f32, rx: f32, ry: f32, color: Color32) {
        const STEPS: u32 = 28;
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(self.at(x, y), color);
        for step in 0..STEPS {
            let (sin, cos) = (step as f32 / STEPS as f32 * TAU).sin_cos();
            for (share, color) in [
                (0.62, color),
                (0.84, color.gamma_multiply(0.45)),
                (1.0, Color32::TRANSPARENT),
            ] {
                let place = self.at(x + cos * rx * share, y + sin * ry * share);
                mesh.colored_vertex(place, color);
            }
            let (here, next) = (1 + step * 3, 1 + (step + 1) % STEPS * 3);
            mesh.add_triangle(0, here, next);
            for ring in 0..2 {
                mesh.add_triangle(here + ring, here + ring + 1, next + ring);
                mesh.add_triangle(here + ring + 1, next + ring + 1, next + ring);
            }
        }
        self.add(egui::Shape::mesh(mesh));
    }
}

fn darker(color: Color32, share: f32) -> Color32 {
    color.lerp_to_gamma(Color32::BLACK, share)
}

fn lighter(color: Color32, share: f32) -> Color32 {
    color.lerp_to_gamma(WHITE, share)
}

/// Points around a circle, enough for one of this radius on the screen. Small
/// ones look round with fewer corners.
fn unit_circle(radius: f32) -> &'static [(f32, f32)] {
    const STEPS: [usize; 6] = [8, 12, 16, 24, 48, 80];
    static CIRCLES: std::sync::OnceLock<[Vec<(f32, f32)>; 6]> = std::sync::OnceLock::new();
    let size = match radius {
        ..=2.0 => 0,
        ..=5.0 => 1,
        ..=10.0 => 2,
        ..=30.0 => 3,
        ..=90.0 => 4,
        _ => 5,
    };
    &CIRCLES.get_or_init(|| {
        STEPS.map(|steps| {
            (0..steps)
                .map(|step| {
                    let (up, along) = (step as f32 / steps as f32 * TAU).sin_cos();
                    (along, up)
                })
                .collect()
        })
    })[size]
}

/// Sky in the shape of the window, edge to edge: a vertical gradient in which
/// the water has left lighter and darker places.
fn paint_backdrop(painter: &egui::Painter, stage: &Stage, scene: &Scene, sky: &SkyColors) {
    const STEPS: usize = 16;
    const COLUMNS: u32 = 30;
    let area = stage.window;
    let radius = stage
        .radius
        .min(area.width() / 2.0)
        .min(area.height() / 2.0);
    let corner: Vec<_> = (0..=STEPS)
        .map(|step| {
            let (sin, cos) = (step as f32 / STEPS as f32 * PI / 2.0).sin_cos();
            (radius * (1.0 - cos), radius * (1.0 - sin))
        })
        .collect();
    let mut rows: Vec<_> = corner
        .iter()
        .map(|(drop, inset)| (area.top() + drop, *inset))
        .collect();
    let straight = area.y_range().shrink(radius);
    // The land hides the lower part.
    rows.extend(
        (1..20)
            .map(|step| area.top() + step as f32 / 32.0 * area.height())
            .chain([area.top() + 0.75 * area.height()])
            .filter(|y| straight.contains(*y))
            .map(|y| (y, 0.0)),
    );
    rows.extend(
        corner
            .iter()
            .rev()
            .map(|(drop, inset)| (area.bottom() - drop, *inset)),
    );
    let strong = egui::lerp(0.2..=0.07, scene.sun.dark) * (0.4 + 0.6 * clearness(scene.sky));
    let wash = |x: f32, y: f32, color: Color32| {
        let (x, y) = (
            (x - area.left()) / stage.unit,
            (y - area.top()) / stage.unit,
        );
        let water = 0.6 * grain(x / 95.0, y / 34.0) + 0.4 * grain(x / 37.0 + 5.0, y / 19.0);
        if water > 0.0 {
            lighter(color, water * strong)
        } else {
            // Hardly darker, so that dark text stays easy to read.
            darker(color, -water * strong * 0.22)
        }
    };
    // One soft pixel on the round corners; the straight sides are the window's.
    let soft = 1.0 / painter.pixels_per_point();
    let mut mesh = egui::Mesh::default();
    for (index, (y, inset)) in rows.into_iter().enumerate() {
        let color = sky.at((y - area.top()) / area.height().max(1.0));
        let fade = soft.min(inset);
        let (left, right) = (area.left() + inset, area.right() - inset);
        mesh.colored_vertex(pos2(left - fade, y), Color32::TRANSPARENT);
        for column in 0..=COLUMNS {
            let x = egui::lerp(left..=right, column as f32 / COLUMNS as f32);
            mesh.colored_vertex(pos2(x, y), wash(x, y, color));
        }
        mesh.colored_vertex(pos2(right + fade, y), Color32::TRANSPARENT);
        if index > 0 {
            let wide = COLUMNS + 3;
            let below = index as u32 * wide;
            for column in 0..wide - 1 {
                let (left, up) = (below + column, below - wide + column);
                mesh.add_triangle(up, up + 1, left);
                mesh.add_triangle(up + 1, left + 1, left);
            }
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Whether something at (x, y) from the top left stays off the round corners.
/// The window is transparent there, so nothing may be painted on it.
fn inside_corners(stage: &Stage, x: f32, y: f32) -> bool {
    let radius = stage.radius / stage.unit;
    let inner = Rect::from_min_size(Pos2::ZERO, stage.size()).shrink(radius);
    let point = pos2(x, y);
    point.distance(inner.clamp(point)) <= radius - 3.0
        || inner.x_range().contains(x)
        || inner.y_range().contains(y)
}

// ---------------------------------------------------------------------------
// The five tools, standing on (0, 0), about 30 units high
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Rain, fog and wind in front of everything. In board units
// ---------------------------------------------------------------------------

/// `bolts` are the places of the lightning, from the left in board units.
fn paint_weather(
    painter: &egui::Painter,
    stage: &Stage,
    scene: &Scene,
    bolts: std::ops::Range<f32>,
    time: f32,
) {
    let pen = Pen::board(painter, stage);
    let (width, height) = stage.size().into();
    // The same density on the wide and on the narrow scene.
    let amount = |full: f32| (full * width / 808.0) as usize;
    match scene.sky {
        Sky::Storm | Sky::Rain | Sky::Drizzle => {
            let light = scene.sky == Sky::Drizzle;
            let slant = if scene.sky == Sky::Storm { 0.34 } else { 0.16 };
            let (count, length, alpha) = if light {
                (amount(60.0), 7.0, 0.55)
            } else {
                (amount(150.0), 17.0, 0.6)
            };
            let color = if light { rgb(0x5f87a8) } else { rgb(0xd5e6f5) }.gamma_multiply(alpha);
            // Drops that burst on the ground.
            let low = stage.level(0.62);
            for index in 0..count / 3 {
                let beat = time * (1.5 + noise(index, 33.0)) + noise(index, 34.0);
                let turn = beat.floor();
                let share = beat.fract();
                let x = noise(index, 35.0 + turn % 13.0) * width;
                let y = egui::lerp(low..=height - 14.0, noise(index, 36.0 + turn % 11.0));
                if share > 0.55 || !inside_corners(stage, x, y) {
                    continue;
                }
                let share = share / 0.55;
                let splash = WHITE.gamma_multiply((1.0 - share) * alpha);
                pen.ring(x, y, 1.5 + 5.5 * share, 0.6 + 2.0 * share, 0.8, splash);
                for side in [-1.0, 1.0] {
                    let out = side * (1.6 + 4.0 * share);
                    let up = y - 1.0 - (share * PI).sin() * 5.0;
                    pen.oval(x + out, up, 0.9, 1.0, splash);
                }
            }
            for index in 0..count {
                let speed = 1.1 + noise(index, 21.0) * 0.6;
                let speed = if light { speed * 0.6 } else { speed };
                let fall = (time * speed + noise(index, 22.0)).fract();
                let y = fall * (height + 40.0) - 20.0;
                let x = noise(index, 23.0) * (width + 120.0) - slant * y;
                let end = (x - slant * length, y + length);
                if inside_corners(stage, x, y) && inside_corners(stage, end.0, end.1) {
                    // Near drops are thicker than those behind them.
                    let near = noise(index, 37.0);
                    let color = color.gamma_multiply(0.55 + 0.45 * near);
                    pen.line(&[(x, y), end], 0.9 + 0.9 * near, color);
                }
            }
            if scene.sky == Sky::Storm {
                // A slow, soft bolt instead of a flashing scene.
                let turn = time / 5.0;
                let glow = ((turn.fract() - 0.08) * 9.0).clamp(0.0, 1.0)
                    * (1.0 - (turn.fract() - 0.3) * 5.0).clamp(0.0, 1.0);
                let room = (bolts.end - bolts.start).max(0.0);
                let x = bolts.start + room * noise(turn as usize, 31.0);
                let color = rgb(0xffe27a).gamma_multiply(glow);
                pen.line(
                    &[
                        (x, 112.0),
                        (x - 9.0, 136.0),
                        (x + 3.0, 136.0),
                        (x - 8.0, 166.0),
                    ],
                    3.2,
                    color,
                );
            }
        }
        Sky::Fog => {
            for band in 0..6 {
                let y = height * (0.32 + band as f32 * 0.11);
                let shift = (time * 0.12 + band as f32 * 1.9).sin() * 40.0;
                let color = WHITE.lerp_to_gamma(rgb(0x8a96a8), scene.sun.dark);
                pen.glow(
                    width * (0.3 + 0.4 * noise(band, 28.0)) + shift,
                    y,
                    width * 0.55,
                    34.0,
                    color.gamma_multiply(0.6),
                );
            }
        }
        Sky::Wind => {
            for index in 0..amount(16.0).max(6) {
                let pass = (time * (0.35 + noise(index, 29.0) * 0.2) + noise(index, 30.0)).fract();
                let (x, y) = (
                    pass * (width + 140.0) - 100.0,
                    140.0 + noise(index, 32.0) * (height - 190.0),
                );
                if index % 3 == 0 {
                    // A leaf.
                    let turn = (time * 5.0 + index as f32).sin() * 50.0;
                    pen.tilted(x, y + turn * 0.15, 4.6, 2.2, turn, rgb(0xd98a34));
                } else {
                    let points: Vec<_> = (0..=8)
                        .map(|step| {
                            let along = step as f32 / 8.0;
                            (x + along * 58.0, y + (along * PI * 1.5).sin() * 4.0)
                        })
                        .collect();
                    pen.line(&points, 1.6, WHITE.gamma_multiply(0.65));
                }
            }
        }
        // Snow has flakes of its own, see `vista`.
        Sky::Snow | Sky::Cloudy | Sky::Clear => {}
    }
}
