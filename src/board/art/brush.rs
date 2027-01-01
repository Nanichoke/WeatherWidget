//! Smooth outlines of any shape, filled flat for the icons of the circle or
//! shaded like round bodies for the stones there. Only triangles.

use super::*;

pub(super) type Point = (f32, f32);

/// A smooth line through all points. Two equal points after each other make a
/// corner.
pub(super) fn curve(points: &[Point], closed: bool) -> Vec<Point> {
    const STEPS: usize = 5;
    let count = points.len();
    if count < 3 {
        return points.to_vec();
    }
    let at = |index: isize| {
        let index = if closed {
            index.rem_euclid(count as isize)
        } else {
            index.clamp(0, count as isize - 1)
        };
        points[index as usize]
    };
    let parts = if closed { count } else { count - 1 };
    let mut line: Vec<Point> = Vec::with_capacity(parts * STEPS + 1);
    for part in 0..parts as isize {
        let [a, b, c, d] = [part - 1, part, part + 1, part + 2].map(at);
        if b == c {
            continue;
        }
        for step in 0..STEPS {
            let t = step as f32 / STEPS as f32;
            let on = |a: f32, b: f32, c: f32, d: f32| {
                let (ahead, behind) = ((c - a) * 0.5, (d - b) * 0.5);
                let (t2, t3) = (t * t, t * t * t);
                (2.0 * t3 - 3.0 * t2 + 1.0) * b
                    + (t3 - 2.0 * t2 + t) * ahead
                    + (3.0 * t2 - 2.0 * t3) * c
                    + (t3 - t2) * behind
            };
            line.push((on(a.0, b.0, c.0, d.0), on(a.1, b.1, c.1, d.1)));
        }
    }
    if !closed {
        line.push(points[count - 1]);
    }
    line
}

/// Any outline without crossings in one colour.
pub(super) fn flat(pen: &Pen<'_>, outline: &[Point], color: Color32) {
    // Every corner has a row of its own, so that curves stay smooth.
    strips(pen, outline, 0.01, |_, _| color);
    // Softens the edge of the triangles.
    contour(pen, outline, color, 0.7 / pen.scale());
}

pub(super) fn contour(pen: &Pen<'_>, outline: &[Point], color: Color32, width: f32) {
    let places = pen.corners(outline);
    if places.len() < 3 {
        return;
    }
    let stroke = egui::Stroke::new(width * pen.scale(), color);
    pen.add(egui::Shape::closed_line(places, stroke));
}

/// Holds the light on a round body. Lengths are those of the pen.
pub(super) struct Brush<'a> {
    pub(super) pen: Pen<'a>,
    /// Where a warm light comes from.
    pub(super) lamp: Point,
    /// How strong it is, 0 without one.
    pub(super) warmth: f32,
}

const LINE: Color32 = rgb(0x231b1c);
const GOLD: Color32 = rgb(0xffac58);

impl Brush<'_> {
    /// A body of one colour inside a thin contour. `puff` is how far from its
    /// edge it is round; the middle is flat.
    pub(super) fn form(&self, points: &[Point], color: Color32, puff: f32) {
        let outline = curve(points, true);
        self.fill(&outline, color, puff);
        contour(&self.pen, &outline, color.lerp_to_gamma(LINE, 0.74), 1.9);
    }

    /// The same without a contour.
    fn fill(&self, outline: &[Point], color: Color32, puff: f32) {
        let deep = color.lerp_to_gamma(rgb(0x1a2036), 0.46);
        let light = color.lerp_to_gamma(rgb(0xffe7c2), 0.2);
        strips(&self.pen, outline, 1.6, |x, y| {
            let (away, out) = nearest(outline, (x, y));
            // Close to the edge its own direction counts, further inside all of them.
            let inner = daylight::smooth(away, 2.0, 13.0);
            let lean = out * (1.0 - inner) + tilt(outline, (x, y), out) * inner;
            let round = (1.0 - away / (puff * 1.7)).clamp(0.0, 1.0);
            let ray = vec2(self.lamp.0 - x, self.lamp.1 - y).normalized();
            let (sky, warm) = (
                lean.dot(vec2(-0.25, -0.95)) * round,
                lean.dot(ray) * round * self.warmth,
            );
            let share = 0.5 + 0.5 * sky + 0.62 * warm;
            // Two tones with a soft border between them, as in a drawn film.
            let share = daylight::smooth(share, 0.24, 0.74) * 0.8 + share.clamp(0.0, 1.0) * 0.2;
            let tone = if share < 0.7 {
                deep.lerp_to_gamma(color, share / 0.7)
            } else {
                color.lerp_to_gamma(light, (share - 0.7) / 0.3)
            };
            let edge = (1.0 - away / 7.0).clamp(0.0, 1.0);
            let rim = out.dot(ray).max(0.0) * edge * edge * self.warmth;
            tone.lerp_to_gamma(GOLD, (rim * 0.8).min(0.8))
        });
    }

    /// A line with a soft edge whose half width at a share of its length is
    /// `wide`.
    fn ribbon(&self, line: &[Point], color: Color32, wide: impl Fn(f32) -> f32) {
        let count = line.len();
        if count < 2 {
            return;
        }
        let soft = 0.55 / self.pen.scale();
        let mut mesh = egui::Mesh::default();
        for index in 0..count {
            let (from, to) = (
                line[index.saturating_sub(1)],
                line[(index + 1).min(count - 1)],
            );
            let out = vec2(to.0 - from.0, to.1 - from.1).normalized().rot90();
            let half = wide(index as f32 / (count - 1) as f32);
            // Thinner than a pixel is paler instead.
            let color = color.gamma_multiply((half / soft).clamp(0.25, 1.0));
            for (reach, color) in [
                (-half - soft, Color32::TRANSPARENT),
                (-half * 0.6, color),
                (half * 0.6, color),
                (half + soft, Color32::TRANSPARENT),
            ] {
                let (x, y) = (line[index].0 + out.x * reach, line[index].1 + out.y * reach);
                mesh.colored_vertex(self.pen.at(x, y), color);
            }
            if index > 0 {
                for row in 0..3 {
                    let (a, b) = ((index as u32 - 1) * 4 + row, index as u32 * 4 + row);
                    mesh.add_triangle(a, b, a + 1);
                    mesh.add_triangle(b, b + 1, a + 1);
                }
            }
        }
        self.pen.add(egui::Shape::mesh(mesh));
    }

    /// A line that is pointed at both ends.
    pub(super) fn fold(&self, points: &[Point], width: f32, color: Color32) {
        let line = curve(points, false);
        self.ribbon(&line, color, |share| {
            width * 0.5 * (share * PI).sin().max(0.0).powf(0.6)
        });
    }
}

/// Any outline without crossings, in level strips of triangles, with points
/// close to its edge for the light there. Corners less than `least` below each
/// other share a row.
fn strips(pen: &Pen<'_>, outline: &[Point], least: f32, tone: impl Fn(f32, f32) -> Color32) {
    const ROW: f32 = 5.0;
    const COLUMN: f32 = 9.0;
    let mut levels: Vec<f32> = outline.iter().map(|point| point.1).collect();
    levels.sort_by(f32::total_cmp);
    let Some((&top, &bottom)) = levels.first().zip(levels.last()) else {
        return;
    };
    let mut rows = vec![top];
    for level in levels {
        let last = rows[rows.len() - 1];
        if level - last < least {
            continue;
        }
        let parts = ((level - last) / ROW).ceil();
        rows.extend((1..=parts as usize).map(|part| last + (level - last) * part as f32 / parts));
    }
    if let Some(last) = rows.last_mut() {
        *last = bottom;
    }
    // Every strip goes a little below the next one: without a crack of a
    // pixel between them.
    let lap = (0.3 / pen.scale()).min(1.0);
    let mut mesh = egui::Mesh::default();
    for pair in rows.windows(2) {
        let (upper, lower) = (pair[0], pair[1]);
        let middle = (upper + lower) / 2.0;
        let mut sides: Vec<[f32; 3]> = Vec::new();
        for index in 0..outline.len() {
            let (from, to) = (outline[index], outline[(index + 1) % outline.len()]);
            if (from.1 <= middle) == (to.1 <= middle) {
                continue;
            }
            let at = |y: f32| {
                let share = ((y - from.1) / (to.1 - from.1)).clamp(0.0, 1.0);
                egui::lerp(from.0..=to.0, share)
            };
            sides.push([at(middle), at(upper), at(lower)]);
        }
        sides.sort_by(|one, other| one[0].total_cmp(&other[0]));
        for side in sides.chunks_exact(2) {
            let wide = side[1][0] - side[0][0];
            let mut shares = vec![0.0];
            if wide > 9.0 {
                let count = ((wide - 6.0) / COLUMN).ceil().max(1.0) as usize;
                shares.extend(
                    (0..=count)
                        .map(|column| (3.0 + (wide - 6.0) * column as f32 / count as f32) / wide),
                );
            }
            shares.push(1.0);
            let start = mesh.vertices.len() as u32;
            for share in &shares {
                for (row, y) in [(1, upper), (2, lower)] {
                    let x = egui::lerp(side[0][row]..=side[1][row], *share);
                    let low = if row == 2 && lower < bottom { lap } else { 0.0 };
                    mesh.colored_vertex(pen.at(x, y + low), tone(x, y));
                }
            }
            for column in 0..shares.len() as u32 - 1 {
                let here = start + column * 2;
                mesh.add_triangle(here, here + 1, here + 2);
                mesh.add_triangle(here + 1, here + 3, here + 2);
            }
        }
    }
    pen.add(egui::Shape::mesh(mesh));
}

/// The way a cushion with this outline faces at a point: outwards near its
/// edge, and less and less towards its middle, without a kink between them.
fn tilt(outline: &[Point], (x, y): Point, out: Vec2) -> Vec2 {
    let (mut sum, mut whole) = (Vec2::ZERO, 0.0);
    for index in 0..outline.len() {
        let (from, to) = (outline[index], outline[(index + 1) % outline.len()]);
        let there = vec2((from.0 + to.0) / 2.0 - x, (from.1 + to.1) / 2.0 - y);
        let away = there.length();
        if away < 1.5 {
            return out;
        }
        let long = vec2(to.0 - from.0, to.1 - from.1).length();
        let weight = long / (away * away * away);
        sum += there / away * weight;
        whole += weight;
    }
    sum / whole.max(1e-9)
}

/// How far the edge is from a point, and the direction there.
fn nearest(outline: &[Point], (x, y): Point) -> (f32, Vec2) {
    let mut best = (f32::INFINITY, Vec2::ZERO, Vec2::ZERO);
    for index in 0..outline.len() {
        let (from, to) = (outline[index], outline[(index + 1) % outline.len()]);
        let side = vec2(to.0 - from.0, to.1 - from.1);
        let here = vec2(x - from.0, y - from.1);
        let share = (here.dot(side) / side.length_sq().max(1e-6)).clamp(0.0, 1.0);
        let there = side * share - here;
        let away = there.length_sq();
        if away < best.0 {
            best = (away, there, side);
        }
    }
    let away = best.0.sqrt();
    if away > 0.05 {
        return (away, best.1 / away);
    }
    // On the edge itself: across it, to the outside.
    let out = best.2.normalized().rot90();
    let probe = (x + out.x * 0.5, y + out.y * 0.5);
    (away, if inside(outline, probe) { -out } else { out })
}

fn inside(outline: &[Point], (x, y): Point) -> bool {
    let mut inside = false;
    for index in 0..outline.len() {
        let (from, to) = (outline[index], outline[(index + 1) % outline.len()]);
        if (from.1 <= y) != (to.1 <= y)
            && x < from.0 + (y - from.1) / (to.1 - from.1) * (to.0 - from.0)
        {
            inside = !inside;
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The letter U: a fan of triangles would fill its opening.
    const OPEN: [Point; 8] = [
        (0.0, 0.0),
        (20.0, 0.0),
        (20.0, 40.0),
        (60.0, 40.0),
        (60.0, 0.0),
        (80.0, 0.0),
        (80.0, 60.0),
        (0.0, 60.0),
    ];

    fn meshes(paint: impl Fn(&Brush<'_>)) -> Vec<egui::Mesh> {
        let ctx = egui::Context::default();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            paint(&Brush {
                pen: Pen::new(&painter, Pos2::ZERO, 1.0),
                lamp: (200.0, 0.0),
                warmth: 1.0,
            });
        });
        let shapes = output.shapes.into_iter();
        shapes
            .filter_map(|shape| match shape.shape {
                egui::Shape::Mesh(mesh) => Some((*mesh).clone()),
                _ => None,
            })
            .collect()
    }

    fn covers(mesh: &egui::Mesh, point: Pos2) -> bool {
        mesh.indices.chunks_exact(3).any(|corners| {
            let [a, b, c] = [0, 1, 2].map(|at| mesh.vertices[corners[at] as usize].pos);
            let side = |a: Pos2, b: Pos2| (b - a).rot90().dot(point - a);
            let sides = [side(a, b), side(b, c), side(c, a)];
            sides.iter().all(|side| *side >= 0.0) || sides.iter().all(|side| *side <= 0.0)
        })
    }

    #[test]
    fn a_form_fills_its_outline_and_nothing_else() {
        let mut meshes = meshes(|brush| {
            brush.fill(&OPEN, rgb(0x446688), 12.0);
            strips(&brush.pen, &OPEN, 0.01, |_, _| WHITE);
        });
        assert_eq!(meshes.len(), 2);
        let shaded = meshes.remove(0);
        for x in 0..16 {
            for y in 0..12 {
                let point = (x as f32 * 5.0 + 2.3, y as f32 * 5.0 + 2.1);
                for mesh in [&shaded, &meshes[0]] {
                    let filled = covers(mesh, pos2(point.0, point.1));
                    assert_eq!(filled, inside(&OPEN, point), "{point:?}");
                }
            }
        }
    }

    #[test]
    fn warm_light_falls_on_the_side_of_the_lamp() {
        let round: Vec<Point> = (0..24)
            .map(|step| (step as f32 / 24.0 * TAU).sin_cos())
            .map(|(sin, cos)| (100.0 + cos * 30.0, sin * 30.0))
            .collect();
        let mesh = meshes(|brush| brush.fill(&round, rgb(0x446688), 25.0)).remove(0);
        let red = |right: bool| {
            let part = mesh.vertices.iter().filter(|vertex| {
                (vertex.pos.y).abs() < 6.0
                    && if right {
                        vertex.pos.x > 127.0
                    } else {
                        vertex.pos.x < 73.0
                    }
            });
            part.map(|vertex| vertex.color.r()).max().unwrap()
        };
        assert!(red(true) > red(false) + 60);
    }
}
