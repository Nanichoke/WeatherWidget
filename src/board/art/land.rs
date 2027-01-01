//! Layers of land in front of each other, down to the bottom of the window.

use super::*;

/// One layer of the land from `edge` (board units from the top at a distance
/// from the left) down to the bottom of the window.
pub(super) fn layer(
    pen: &Pen<'_>,
    size: Vec2,
    step: f32,
    edge: impl Fn(f32) -> f32,
    colors: [Color32; 2],
) {
    let (width, height) = size.into();
    let columns: Vec<f32> = (0..=(width / step) as usize)
        .map(|index| index as f32 * step)
        .chain([width])
        .collect();
    let highest = columns.iter().map(|x| edge(*x)).fold(height, f32::min);
    let tone = |y: f32| {
        let share = ((y - highest) / (height - highest).max(1.0)).clamp(0.0, 1.0);
        colors[0].lerp_to_gamma(colors[1], share)
    };
    let soft = 1.0 / pen.painter.pixels_per_point() / pen.scale();
    // Points for the wash. Little can be seen of the lower part of a forest.
    let rows: &[f32] = if step < 4.0 {
        &[0.0, 6.0, 15.0, 32.0, f32::MAX]
    } else {
        &[
            0.0,
            7.0,
            16.0,
            26.0,
            38.0,
            52.0,
            68.0,
            88.0,
            112.0,
            142.0,
            180.0,
            f32::MAX,
        ]
    };
    let mut mesh = egui::Mesh::default();
    for (index, x) in columns.into_iter().enumerate() {
        let top = edge(x).clamp(0.0, height);
        mesh.colored_vertex(pen.at(x, top - soft), Color32::TRANSPARENT);
        for down in rows {
            let y = (top + down).min(height);
            mesh.colored_vertex(pen.at(x, y), tone(y));
        }
        if index > 0 {
            let high = rows.len() as u32 + 1;
            let right = index as u32 * high;
            for row in 0..high - 1 {
                let (a, b) = (right - high + row, right + row);
                mesh.add_triangle(a, b, a + 1);
                mesh.add_triangle(b, b + 1, a + 1);
            }
        }
    }
    pen.add(egui::Shape::mesh(mesh));
}

/// Tops of a distant forest, above a line.
pub(super) fn treetops(x: f32, spacing: f32, height: f32, pointed: bool) -> f32 {
    let place = x / spacing;
    let size = height * (0.45 + 0.55 * noise(place.floor() as usize, 41.0 + spacing));
    let across = 1.0 - (place.fract() - 0.5).abs() * 2.0;
    if pointed {
        size * across
    } else {
        size * (across * PI / 2.0).sin().sqrt()
    }
}
