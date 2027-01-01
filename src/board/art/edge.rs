//! The round corners of the window. It is transparent outside of them, so what
//! reaches beyond is cut off there. At the straight sides the window itself cuts.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Edge {
    pub(super) window: Rect,
    pub(super) radius: f32,
}

impl Edge {
    pub(super) const NONE: Self = Self {
        window: Rect::EVERYTHING,
        radius: 0.0,
    };
    /// The rim of the board covers the last bit.
    const RIM: f32 = 0.75;
    /// Straight cuts that make one corner.
    const CUTS: usize = 8;

    /// Middle of each round corner, and the direction in which it points.
    fn corners(&self) -> impl Iterator<Item = (Pos2, Vec2)> + '_ {
        let inner = self.window.shrink(self.radius);
        let count = if self.radius > Self::RIM { 4 } else { 0 };
        [
            (inner.left_top(), vec2(-1.0, -1.0)),
            (inner.right_top(), vec2(1.0, -1.0)),
            (inner.left_bottom(), vec2(-1.0, 1.0)),
            (inner.right_bottom(), vec2(1.0, 1.0)),
        ]
        .into_iter()
        .take(count)
    }

    fn square(&self, (middle, out): (Pos2, Vec2)) -> Rect {
        Rect::from_two_pos(middle, middle + out * self.radius)
    }

    /// Whether something in `bounds` could reach over a round corner.
    pub(super) fn touches(&self, bounds: Rect) -> bool {
        self.corners()
            .any(|corner| self.square(corner).intersects(bounds))
    }

    /// Removes everything outside of the round corners.
    pub(super) fn cut(&self, mesh: &mut egui::Mesh) {
        if !self.touches(mesh.calc_bounds()) {
            return;
        }
        let reach = self.radius - Self::RIM;
        let inner = self.window.shrink(self.radius);
        let inside: Vec<bool> = mesh
            .vertices
            .iter()
            .map(|vertex| vertex.pos.distance_sq(inner.clamp(vertex.pos)) <= reach * reach)
            .collect();
        let indices = std::mem::take(&mut mesh.indices);
        let mut kept = Vec::with_capacity(indices.len());
        let (mut shape, mut rest) = (Vec::new(), Vec::new());
        for at in indices.chunks_exact(3) {
            if at.iter().all(|index| inside[*index as usize]) {
                kept.extend(at);
                continue;
            }
            shape.clear();
            shape.extend(at.iter().map(|index| mesh.vertices[*index as usize]));
            let bounds = Rect::from_points(&[shape[0].pos, shape[1].pos, shape[2].pos]);
            if !self.window.intersects(bounds) {
                continue;
            }
            if !self.touches(bounds) {
                kept.extend(at);
                continue;
            }
            for (middle, out) in self.corners() {
                if !self.square((middle, out)).intersects(bounds) {
                    continue;
                }
                for step in 0..Self::CUTS {
                    let angle = (step as f32 + 0.5) / Self::CUTS as f32 * PI / 2.0;
                    let away = out * Vec2::angled(angle);
                    let beyond = |place: Pos2| (place - middle).dot(away) - reach;
                    keep_side(&shape, &mut rest, beyond);
                    std::mem::swap(&mut shape, &mut rest);
                }
            }
            let first = mesh.vertices.len() as u32;
            for last in 2..shape.len() as u32 {
                kept.extend([first, first + last - 1, first + last]);
            }
            if shape.len() > 2 {
                mesh.vertices.extend(&shape);
            }
        }
        mesh.indices = kept;
    }
}

/// The part of a convex shape where `beyond` is not positive.
fn keep_side(
    shape: &[egui::epaint::Vertex],
    kept: &mut Vec<egui::epaint::Vertex>,
    beyond: impl Fn(Pos2) -> f32,
) {
    kept.clear();
    for (index, here) in shape.iter().enumerate() {
        let next = &shape[(index + 1) % shape.len()];
        let (from, to) = (beyond(here.pos), beyond(next.pos));
        if from <= 0.0 {
            kept.push(*here);
        }
        if (from <= 0.0) != (to <= 0.0) {
            let share = from / (from - to);
            kept.push(egui::epaint::Vertex {
                pos: here.pos.lerp(next.pos, share),
                uv: here.uv.lerp(next.uv, share),
                color: here.color.lerp_to_gamma(next.color, share),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(mesh: &egui::Mesh) -> f32 {
        let corner = |index: u32| mesh.vertices[index as usize].pos;
        mesh.indices
            .chunks_exact(3)
            .map(|at| {
                let (one, two) = (corner(at[1]) - corner(at[0]), corner(at[2]) - corner(at[0]));
                (one.x * two.y - one.y * two.x).abs() / 2.0
            })
            .sum()
    }

    #[test]
    fn nothing_is_left_outside_the_round_corners() {
        let window = Rect::from_min_size(pos2(10.0, 20.0), vec2(300.0, 200.0));
        let edge = Edge {
            window,
            radius: 22.0,
        };
        // Larger than the window, as a gliding board can be.
        let mut mesh = egui::Mesh::default();
        mesh.add_colored_rect(window, WHITE);
        edge.cut(&mut mesh);
        let inner = window.shrink(edge.radius);
        for index in &mesh.indices {
            let place = mesh.vertices[*index as usize].pos;
            assert!(
                place.distance(inner.clamp(place)) <= edge.radius + 0.01,
                "{place:?}"
            );
        }
        // Four corners less, and hardly anything else.
        let round = window.area() - (4.0 - PI) * edge.radius * edge.radius;
        assert!(
            (area(&mesh) - round).abs() < 130.0,
            "{} {round}",
            area(&mesh)
        );
    }

    #[test]
    fn what_is_away_from_the_corners_stays_as_it_is() {
        let window = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 200.0));
        let mut mesh = egui::Mesh::default();
        mesh.add_colored_rect(window.shrink2(vec2(-50.0, 30.0)), WHITE);
        let before = mesh.clone();
        for radius in [0.0, 22.0] {
            Edge { window, radius }.cut(&mut mesh);
            assert_eq!(mesh, before);
        }
        // A maximized window has no round corners at all.
        let mut mesh = egui::Mesh::default();
        mesh.add_colored_rect(window, WHITE);
        let before = mesh.clone();
        Edge {
            window,
            radius: 0.0,
        }
        .cut(&mut mesh);
        assert_eq!(mesh, before);
    }
}
