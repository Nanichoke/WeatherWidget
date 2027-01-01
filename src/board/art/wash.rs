//! What turns flat shapes into a painting in watercolour: pigment that has
//! settled unevenly, contours that are not quite steady, touches of a brush and
//! the grain of the paper. Only triangles and their colours, no pictures.

use super::*;

/// What is painted, which decides how freely the brush moves.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wash {
    /// Trees, stones, icons.
    #[default]
    Things,
    /// Fills the window up to its round corners, so its contour stays.
    Land,
    /// Is one already.
    Paper,
}

/// Smooth noise from -1 to 1 that changes about once per unit.
pub(super) fn grain(x: f32, y: f32) -> f32 {
    let (left, top) = (x.floor(), y.floor());
    let ease = |share: f32| share * share * (3.0 - 2.0 * share);
    let (across, down) = (ease(x - left), ease(y - top));
    let corner = |dx: i32, dy: i32| {
        let seed = (left as i32 + dx)
            .wrapping_mul(0x27d4_eb2d)
            .wrapping_add((top as i32 + dy).wrapping_mul(0x1656_67b1)) as u32;
        let seed = (seed ^ (seed >> 15)).wrapping_mul(0x85eb_ca6b);
        ((seed ^ (seed >> 13)) & 0xffff) as f32 / 32_767.5 - 1.0
    };
    let upper = egui::lerp(corner(0, 0)..=corner(1, 0), across);
    let lower = egui::lerp(corner(0, 1)..=corner(1, 1), across);
    egui::lerp(upper..=lower, down)
}

/// More or less pigment, and a little warmer or cooler.
pub(super) fn pigment(color: Color32, x: f32, y: f32) -> Color32 {
    let [r, g, b, a] = color.to_array();
    if a == 0 {
        return color;
    }
    let amount = 1.0 + 0.085 * grain(x / 15.0, y / 11.0) + 0.05 * grain(x / 4.3, y / 3.7);
    let warm = 0.035 * grain(x / 24.0 + 9.0, y / 19.0);
    let part = |value: u8, share: f32| (value as f32 * share).min(a as f32) as u8;
    Color32::from_rgba_premultiplied(
        part(r, amount + warm),
        part(g, amount),
        part(b, amount - warm),
        a,
    )
}

/// Paints over a drawing whose points are in units. `seed` gives two things of
/// one kind their own hand.
pub(super) fn over(mesh: &mut egui::Mesh, wash: Wash, seed: f32) {
    match wash {
        Wash::Paper => return,
        Wash::Things => split(mesh, 12.0),
        Wash::Land => {}
    }
    for vertex in &mut mesh.vertices {
        let (x, y) = (vertex.pos.x + seed, vertex.pos.y + seed * 0.7);
        vertex.color = pigment(vertex.color, x, y);
        if wash != Wash::Land {
            // The contour wanders, and the line around it is not even.
            let fine = 0.2 * grain(x / 2.6, y / 2.6);
            let wander = |salt: f32| 0.5 * grain(x / 8.0 + salt, y / 8.0);
            vertex.pos += vec2(wander(0.0) + fine, wander(31.0) - fine);
        }
    }
}

/// Halves every edge longer than `limit`, so that a large face has points for
/// its colours. Two triangles split their common edge alike, and all of them
/// stay in their order, from the back to the front.
fn split(mesh: &mut egui::Mesh, limit: f32) {
    let mut open: Vec<[u32; 3]> = mesh
        .indices
        .chunks_exact(3)
        .map(|corners| [corners[0], corners[1], corners[2]])
        .rev()
        .collect();
    let mut done = Vec::with_capacity(mesh.indices.len() * 2);
    while let Some([a, b, c]) = open.pop() {
        let place = |index: u32| mesh.vertices[index as usize].pos;
        let long = |from: u32, to: u32| place(from).distance_sq(place(to));
        // The longest edge first; it becomes the one from a to b.
        let (ab, bc, ca) = (long(a, b), long(b, c), long(c, a));
        let (a, b, c, longest) = if ab >= bc && ab >= ca {
            (a, b, c, ab)
        } else if bc >= ca {
            (b, c, a, bc)
        } else {
            (c, a, b, ca)
        };
        if longest <= limit * limit {
            done.extend([a, b, c]);
            continue;
        }
        let (from, to) = (mesh.vertices[a as usize], mesh.vertices[b as usize]);
        let middle = mesh.vertices.len() as u32;
        let color = from.color.lerp_to_gamma(to.color, 0.5);
        mesh.colored_vertex(from.pos.lerp(to.pos, 0.5), color);
        open.extend([[a, middle, c], [middle, b, c]]);
    }
    mesh.indices = done;
}

impl Pen<'_> {
    /// One touch of a wet brush: an oval that dissolves at its edge.
    pub(super) fn dab(&self, x: f32, y: f32, rx: f32, ry: f32, degrees: f32, color: Color32) {
        const POINTS: u32 = 6;
        let (sin, cos) = degrees.to_radians().sin_cos();
        let mut mesh = egui::Mesh::default();
        for (share, color) in [(0.62, color), (1.12, Color32::TRANSPARENT)] {
            for point in 0..POINTS {
                let (up, along) = (point as f32 / POINTS as f32 * TAU).sin_cos();
                let (px, py) = (along * rx * share, up * ry * share);
                let place = self.at(x + px * cos - py * sin, y + px * sin + py * cos);
                mesh.colored_vertex(place, color);
            }
        }
        for point in 0..POINTS {
            let next = (point + 1) % POINTS;
            if point > 0 && next > 0 {
                mesh.add_triangle(0, point, next);
            }
            mesh.add_triangle(point, next, point + POINTS);
            mesh.add_triangle(next, next + POINTS, point + POINTS);
        }
        self.add(egui::Shape::mesh(mesh));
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
    fn splitting_keeps_the_area_and_leaves_no_long_edge() {
        let mut mesh = egui::Mesh::default();
        mesh.add_colored_rect(
            Rect::from_min_size(Pos2::ZERO, vec2(100.0, 40.0)),
            rgb(0x4b8449),
        );
        split(&mut mesh, 9.0);
        assert!((area(&mesh) - 4000.0).abs() < 1.0);
        for at in mesh.indices.chunks_exact(3) {
            for (from, to) in [(at[0], at[1]), (at[1], at[2]), (at[2], at[0])] {
                let place = |index: u32| mesh.vertices[index as usize].pos;
                assert!(place(from).distance(place(to)) <= 9.01);
            }
        }
    }

    #[test]
    fn splitting_keeps_what_lies_on_top_there() {
        const DARK: Color32 = rgb(0x3a2924);
        const BROWN: Color32 = rgb(0x8a5a3a);
        let mut mesh = egui::Mesh::default();
        for (size, color) in [(60.0, DARK), (30.0, WHITE), (4.0, BROWN)] {
            mesh.add_colored_rect(Rect::from_min_size(Pos2::ZERO, vec2(size, size)), color);
        }
        split(&mut mesh, 9.0);
        let order: Vec<_> = mesh
            .indices
            .iter()
            .map(|index| mesh.vertices[*index as usize].color)
            .collect();
        let first = |color: Color32| order.iter().position(|other| *other == color).unwrap();
        let last = |color: Color32| order.iter().rposition(|other| *other == color).unwrap();
        assert!(last(DARK) < first(WHITE) && last(WHITE) < first(BROWN));
    }

    #[test]
    fn a_wash_changes_colours_and_contours_only_a_little() {
        let color = rgb(0xe8803a);
        let mut before = egui::Mesh::default();
        before.add_colored_rect(Rect::from_min_size(Pos2::ZERO, vec2(8.0, 6.0)), color);
        before.colored_vertex(pos2(1.0, 1.0), Color32::TRANSPARENT);
        for step in 0..200 {
            let mut after = before.clone();
            over(&mut after, Wash::Things, step as f32 * 3.7);
            for (old, new) in before.vertices.iter().zip(&after.vertices) {
                assert!(old.pos.distance(new.pos) < 1.1);
                assert_eq!(old.color.a(), new.color.a());
                for (old, new) in old.color.to_array().into_iter().zip(new.color.to_array()) {
                    assert!((old as f32 - new as f32).abs() <= old as f32 * 0.18 + 1.0);
                }
            }
            let mut land = before.clone();
            over(&mut land, Wash::Land, step as f32);
            // The round corners of the window stay where they are.
            let places = |mesh: &egui::Mesh| -> Vec<Pos2> {
                mesh.vertices.iter().map(|vertex| vertex.pos).collect()
            };
            assert_eq!(places(&land), places(&before));
        }
    }
}
