//! The ring of the circle board and its five icons. Every icon is drawn by one
//! function, in the ring as well as large beside its panel, in units of a
//! hundredth of its size around (0, 0). The icons are flat drawings: one dark
//! outline, a few plain colours and at most one shade of each.

use super::brush::{contour, curve, flat, Point};
use super::*;

const GOLD: Color32 = rgb(0xc8923f);
const GOLD_DARK: Color32 = rgb(0x6d4219);
const GOLD_LIGHT: Color32 = rgb(0xf9e2a6);
const NAVY: Color32 = rgb(0x0b2142);

/// A pen for things that belong to the controls, not to the landscape: always
/// lit alike.
fn control_pen<'a>(painter: &'a egui::Painter, center: Pos2, scale: f32) -> Pen<'a> {
    Pen::new(painter, center, scale)
}

/// The same for all of them, so that they are drawn once.
fn control_look(pen: &Pen<'_>) -> Look {
    let scene = select_scene(&SceneInput::default());
    Look {
        wash: Wash::Paper,
        ..pen.look(&scene)
    }
}

/// The icon of a tool, `size` points high and wide. Icons that are shown at the
/// same time in different sizes have different names for `place`.
pub(in crate::board) fn paint_emblem(
    painter: &egui::Painter,
    place: &'static str,
    tool: Tool,
    center: Pos2,
    size: f32,
) {
    let pen = control_pen(painter, center, size / 100.0);
    let look = control_look(&pen);
    pen.sprite((place, tool as usize), look, 0.0, |pen| emblem(pen, tool));
}

fn emblem(pen: &Pen<'_>, tool: Tool) {
    match tool {
        Tool::Hourly => clock(pen),
        Tool::TenDays => calendar(pen),
        Tool::Cities => folded_map(pen),
        Tool::WindUv => compass(pen),
        Tool::Settings => {
            backpack(pen);
            wrench(&pen.turned(31.0, 16.0, 17.0).object(31.0, 16.0, 1.0, 1.0));
        }
    }
}

/// A flat ring of metal around (x, y), turned to the light at its upper left.
fn metal(pen: &Pen<'_>, (x, y): Point, (inner, outer): (f32, f32), tones: [Color32; 3]) {
    const STEPS: u32 = 144;
    let soft = 0.6 / pen.scale();
    let mut mesh = egui::Mesh::default();
    for step in 0..=STEPS {
        let angle = step as f32 / STEPS as f32 * TAU;
        let (up, along) = angle.sin_cos();
        // Bright at the upper left, and once more, weaker, across from there.
        let facing = (angle + 2.2).cos();
        let shine = facing.max(0.0).powi(3) + 0.55 * (-facing).max(0.0).powi(6);
        let color = tones[0]
            .lerp_to_gamma(tones[1], (0.62 + 0.5 * facing).clamp(0.0, 1.0))
            .lerp_to_gamma(tones[2], shine.min(1.0));
        for (radius, color) in [
            (inner - soft, Color32::TRANSPARENT),
            (inner + soft * 0.5, color),
            (outer - soft * 0.5, color),
            (outer + soft, Color32::TRANSPARENT),
        ] {
            mesh.colored_vertex(pen.at(x + along * radius, y + up * radius), color);
        }
        if step > 0 {
            for row in 0..3 {
                let (a, b) = (step * 4 - 4 + row, step * 4 + row);
                mesh.add_triangle(a, b, a + 1);
                mesh.add_triangle(b, b + 1, a + 1);
            }
        }
    }
    pen.add(egui::Shape::mesh(mesh));
}

/// A raised hoop of brass between two dark lines.
fn hoop(pen: &Pen<'_>, center: Point, (inner, outer): (f32, f32)) {
    let wide = outer - inner;
    metal(pen, center, (inner, outer), [rgb(0x2c1a0c); 3]);
    metal(
        pen,
        center,
        (inner + wide * 0.1, outer - wide * 0.1),
        [GOLD_DARK, GOLD, GOLD_LIGHT],
    );
    // The far side of the round metal, in the shade.
    metal(
        pen,
        center,
        (inner + wide * 0.1, inner + wide * 0.42),
        [
            rgb(0x4d2d10),
            rgb(0x8d5c24),
            GOLD.lerp_to_gamma(GOLD_LIGHT, 0.3),
        ],
    );
}

// ---------------------------------------------------------------------------
// The ring
// ---------------------------------------------------------------------------

/// Angle at which a sector begins, clockwise from the right. The first one is
/// at the top.
pub(in crate::board) const FIRST_EDGE: f32 = -126.0;

/// The empty ring around `center`: five equal sectors in a frame of brass, with
/// a disc for the temperature in the middle. `hub` is its part of the `radius`.
/// `lit` is how strongly every sector shines.
pub(in crate::board) fn paint_wheel(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    hub: f32,
    lit: [f32; 5],
) {
    let pen = control_pen(painter, center, radius / 100.0);
    let hub = hub * 100.0;
    let look = control_look(&pen);
    pen.sprite(("wheel-enamel", 0), look, 0.0, |pen| {
        halo(pen, 97.0, 109.0, Color32::from_black_alpha(105));
        enamel(pen, 97.0, [rgb(0x1a4a73), rgb(0x0d2c52)], 0.93);
    });
    for (index, lit) in lit.into_iter().enumerate() {
        if lit > 0.0 {
            sector_light(&pen, index, (hub, 94.0), lit);
        }
    }
    pen.sprite(("wheel-frame", 0), look, 0.0, |pen| {
        for index in 0..5 {
            let out = Vec2::angled((FIRST_EDGE + 72.0 * index as f32).to_radians());
            let from = (out.x * (hub - 1.0), out.y * (hub - 1.0));
            let to = (out.x * 95.0, out.y * 95.0);
            pen.line(&[from, to], 1.9, rgb(0x2c1a0c));
            pen.line(&[from, to], 1.05, GOLD);
            let shine = (from.0 - 0.18, from.1 - 0.18);
            pen.line(
                &[shine, (to.0 - 0.18, to.1 - 0.18)],
                0.34,
                GOLD_LIGHT.gamma_multiply(0.85),
            );
        }
        hoop(pen, (0.0, 0.0), (94.6, 100.0));
        metal(
            pen,
            (0.0, 0.0),
            (93.1, 93.9),
            [GOLD_DARK, GOLD, GOLD_LIGHT].map(|tone| tone.gamma_multiply(0.8)),
        );
        enamel(pen, hub - 1.0, [rgb(0x17417a), rgb(0x081a38)], 0.98);
        hoop(pen, (0.0, 0.0), (hub - 2.6, hub + 0.6));
    });
}

/// Darkness or light around a disc, from `inner` on.
fn halo(pen: &Pen<'_>, inner: f32, outer: f32, color: Color32) {
    const STEPS: u32 = 96;
    let mut mesh = egui::Mesh::default();
    for step in 0..=STEPS {
        let (up, along) = (step as f32 / STEPS as f32 * TAU).sin_cos();
        for (radius, share) in [
            (inner, 1.0),
            (inner * 0.45 + outer * 0.55, 0.34),
            (outer, 0.0),
        ] {
            // It lies a little lower than what throws it.
            let place = pen.at(along * radius, up * radius + 1.2);
            mesh.colored_vertex(place, color.gamma_multiply(share));
        }
        if step > 0 {
            for row in 0..2 {
                let (a, b) = (step * 3 - 3 + row, step * 3 + row);
                mesh.add_triangle(a, b, a + 1);
                mesh.add_triangle(b, b + 1, a + 1);
            }
        }
    }
    pen.add(egui::Shape::mesh(mesh));
}

/// A slightly hollow disc of dark glass, through which a little of the scene is
/// seen.
fn enamel(pen: &Pen<'_>, radius: f32, [upper, lower]: [Color32; 2], opacity: f32) {
    const STEPS: u32 = 96;
    const RINGS: [f32; 5] = [0.3, 0.6, 0.82, 0.94, 1.0];
    let tone = |along: f32, up: f32| {
        let away = (along * along + up * up).sqrt();
        let share = (0.5 + 0.62 * up).clamp(0.0, 1.0);
        let color = upper.lerp_to_gamma(lower, share);
        // Darker under the frame.
        let color = color.lerp_to_gamma(NAVY, 0.6 * daylight::smooth(away, 0.72, 1.0));
        color.gamma_multiply(opacity)
    };
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(pen.at(0.0, 0.0), tone(0.0, 0.0));
    for (ring, share) in RINGS.into_iter().enumerate() {
        let start = 1 + ring as u32 * STEPS;
        for step in 0..STEPS {
            let (up, along) = (step as f32 / STEPS as f32 * TAU).sin_cos();
            let place = pen.at(along * share * radius, up * share * radius);
            mesh.colored_vertex(place, tone(along * share, up * share));
        }
        for step in 0..STEPS {
            let next = (step + 1) % STEPS;
            if ring == 0 {
                mesh.add_triangle(0, start + step, start + next);
            } else {
                let inside = start - STEPS;
                mesh.add_triangle(inside + step, inside + next, start + step);
                mesh.add_triangle(inside + next, start + step, start + next);
            }
        }
    }
    pen.add(egui::Shape::mesh(mesh));
}

/// Light in the sector under the pointer: a pale blue that is strongest at the
/// frame, and a bright edge there.
fn sector_light(pen: &Pen<'_>, index: usize, (hub, outer): (f32, f32), lit: f32) {
    const STEPS: u32 = 30;
    let glass = rgb(0x8fd0ff).gamma_multiply(0.34 * lit);
    let edge = GOLD_LIGHT.gamma_multiply(0.6 * lit);
    let start = FIRST_EDGE + 72.0 * index as f32;
    let mut mesh = egui::Mesh::default();
    for step in 0..=STEPS {
        let out = Vec2::angled((start + 72.0 * step as f32 / STEPS as f32).to_radians());
        for (radius, color) in [
            (hub, glass.gamma_multiply(0.45)),
            (egui::lerp(hub..=outer, 0.6), glass.gamma_multiply(0.75)),
            (outer - 3.5, glass),
            (outer - 1.0, edge),
        ] {
            mesh.colored_vertex(pen.at(out.x * radius, out.y * radius), color);
        }
        if step > 0 {
            for row in 0..3 {
                let (a, b) = (step * 4 - 4 + row, step * 4 + row);
                mesh.add_triangle(a, b, a + 1);
                mesh.add_triangle(b, b + 1, a + 1);
            }
        }
    }
    pen.add(egui::Shape::mesh(mesh));
}

/// Warm light behind the large icon, and a thin bow of it below the label.
pub(in crate::board) fn paint_aura(painter: &egui::Painter, center: Pos2, size: f32, strong: f32) {
    let pen = control_pen(painter, center, size / 100.0);
    let gold = rgb(0xffc561);
    pen.glow(0.0, 4.0, 108.0, 104.0, gold.gamma_multiply(0.5 * strong));
    pen.soft(0.0, 4.0, 74.0, 76.0, gold.gamma_multiply(0.3 * strong));
}

/// A thin line of light on the ground below a plate.
pub(in crate::board) fn paint_plate_light(painter: &egui::Painter, plate: Rect) {
    let pen = control_pen(painter, plate.center_bottom(), 1.0);
    let half = plate.width() * 0.47;
    pen.dab(0.0, 6.0, half, 2.4, 0.0, rgb(0xffc561));
}

/// A plate of dark enamel with a thin line of brass.
pub(in crate::board) fn paint_plate(painter: &egui::Painter, plate: Rect, radius: f32) {
    let radius = egui::CornerRadius::same(radius.min(plate.height() / 2.0) as u8);
    painter.rect(
        plate,
        radius,
        Color32::from_rgba_unmultiplied(9, 28, 60, 232),
        egui::Stroke::new(1.0_f32, GOLD.lerp_to_gamma(GOLD_LIGHT, 0.25)),
        egui::StrokeKind::Inside,
    );
}

/// The frame of the open panel: two lines of brass that meet in small knots at
/// the corners.
pub(in crate::board) fn paint_panel_frame(painter: &egui::Painter, card: Rect) {
    let line = GOLD.lerp_to_gamma(GOLD_LIGHT, 0.2);
    let radius = egui::CornerRadius::same(12);
    let kind = egui::StrokeKind::Inside;
    painter.rect_stroke(card, radius, egui::Stroke::new(1.5_f32, line), kind);
    painter.rect_stroke(
        card.shrink(3.5),
        egui::CornerRadius::same(9),
        egui::Stroke::new(0.7_f32, line.gamma_multiply(0.6)),
        kind,
    );
    for corner in [
        card.left_top(),
        card.right_top(),
        card.left_bottom(),
        card.right_bottom(),
    ] {
        let inward = (card.center() - corner).to_pos2();
        let place = corner + vec2(inward.x.signum(), inward.y.signum()) * 5.6;
        let points = [(0.0, -3.4), (3.4, 0.0), (0.0, 3.4), (-3.4, 0.0)];
        painter.add(egui::Shape::convex_polygon(
            points.map(|(x, y)| place + vec2(x, y)).to_vec(),
            line,
            egui::Stroke::new(0.8_f32, GOLD_DARK),
        ));
    }
}

// ---------------------------------------------------------------------------
// Icons
// ---------------------------------------------------------------------------

/// Of all outlines, and of small dark marks inside.
const OUTLINE: Color32 = rgb(0x3a2012);
/// Width of the outlines.
const EDGE: f32 = 2.6;
const BRASS: Color32 = rgb(0xd9a143);
const BRASS_SHADE: Color32 = rgb(0xa86d24);
const BRASS_LIGHT: Color32 = rgb(0xf3cd7c);
const CREAM: Color32 = rgb(0xfbeecb);
const CREAM_SHADE: Color32 = rgb(0xe5cf9f);
const RED: Color32 = rgb(0xd63a30);
const RED_SHADE: Color32 = rgb(0xa8241f);

/// A flat shape inside its outline.
fn plain(pen: &Pen<'_>, shape: &[Point], color: Color32) {
    flat(pen, shape, color);
    contour(pen, shape, OUTLINE, EDGE);
}

/// A disc without an outline.
fn dot(pen: &Pen<'_>, (x, y): Point, radius: f32, color: Color32) {
    oval(pen, (x, y), (radius, radius), color);
}

/// With more corners than usual: these are seen large and close.
fn oval(pen: &Pen<'_>, (x, y): Point, (rx, ry): (f32, f32), color: Color32) {
    let steps = if rx > 20.0 { 96 } else { 32 };
    let edge: Vec<Point> = (0..steps)
        .map(|step| (step as f32 / steps as f32 * TAU).sin_cos())
        .map(|(up, along)| (x + along * rx, y + up * ry))
        .collect();
    pen.poly(&edge, color);
}

/// A disc whose outline lies on its edge.
fn disc(pen: &Pen<'_>, center: Point, radius: f32, color: Color32) {
    dot(pen, center, radius + EDGE / 2.0, OUTLINE);
    dot(pen, center, radius - EDGE / 2.0, color);
}

/// The shade or the light on a round thing: a sickle along the inside of its
/// edge between two angles in degrees, clockwise from the right.
fn sickle(pen: &Pen<'_>, (x, y): Point, radius: f32, wide: f32, turn: [f32; 2], color: Color32) {
    const STEPS: usize = 48;
    let at = |step: usize, inside: f32| {
        let share = step as f32 / STEPS as f32;
        let radius = radius - 0.5 - inside * wide * (share * PI).sin();
        let (up, along) = egui::lerp(turn[0]..=turn[1], share).to_radians().sin_cos();
        (x + along * radius, y + up * radius)
    };
    let mut shape: Vec<Point> = (0..=STEPS).map(|step| at(step, 0.0)).collect();
    shape.extend((1..STEPS).rev().map(|step| at(step, 1.0)));
    flat(pen, &shape, color);
}

/// A round case of brass with a cream dial.
fn dial_case(pen: &Pen<'_>, center: Point, outer: f32, inner: f32) {
    disc(pen, center, outer, BRASS);
    let edge = outer - EDGE / 2.0;
    let rim = edge - inner;
    sickle(pen, center, edge, rim * 0.62, [-35.0, 145.0], BRASS_SHADE);
    sickle(
        pen,
        center,
        edge - 1.0,
        rim * 0.4,
        [175.0, 285.0],
        BRASS_LIGHT,
    );
    disc(pen, center, inner, CREAM);
    // The case throws a shadow on the dial.
    let dial = inner - EDGE / 2.0;
    sickle(pen, center, dial, 4.2, [150.0, 300.0], CREAM_SHADE);
}

fn clock(pen: &Pen<'_>) {
    const CENTER: Point = (0.0, 2.4);
    // The ornament: two scrolls beside a knob, and a smaller knob below.
    for side in [-1.0, 1.0] {
        disc(pen, (side * 12.4, -39.4), 5.6, BRASS);
        dot(pen, (side * 13.0, -39.8), 1.7, OUTLINE);
    }
    let knob = curve(
        &[
            (-7.4, -35.0),
            (-7.6, -43.0),
            (0.0, -48.4),
            (7.6, -43.0),
            (7.4, -35.0),
        ],
        true,
    );
    plain(pen, &knob, BRASS);
    oval(pen, (-2.0, -43.4), (2.6, 1.7), BRASS_LIGHT);
    disc(pen, (0.0, 44.6), 4.6, BRASS_SHADE);

    dial_case(pen, CENTER, 40.0, 32.0);
    let (x, y) = CENTER;
    for hour in 0..12 {
        let dial = pen.turned(x, y, hour as f32 * 30.0);
        let numeral = match hour {
            0 => "XII",
            3 => "III",
            6 => "VI",
            9 => "IX",
            _ => {
                dot(&dial, (x, y - 26.0), 1.5, OUTLINE);
                continue;
            }
        };
        // The lowest one stands upright.
        let (dial, place) = if hour == 6 {
            (pen.object(0.0, 0.0, 1.0, 1.0), y + 23.6)
        } else {
            (dial, y - 23.6)
        };
        roman(&dial, numeral, (x, place), 10.4);
    }
    // Ten past ten.
    let hour = pen.turned(x, y, -57.0);
    flat(
        &hour,
        &[
            (x - 1.5, y),
            (x - 1.5, y - 11.0),
            (x - 3.5, y - 12.6),
            (x, y - 18.6),
            (x + 3.5, y - 12.6),
            (x + 1.5, y - 11.0),
            (x + 1.5, y),
        ],
        OUTLINE,
    );
    let minute = pen.turned(x, y, 60.0);
    flat(
        &minute,
        &[
            (x - 1.5, y),
            (x - 0.9, y - 22.6),
            (x + 0.9, y - 22.6),
            (x + 1.5, y),
        ],
        OUTLINE,
    );
    dot(pen, CENTER, 3.3, OUTLINE);
    dot(pen, CENTER, 1.3, BRASS);
}

/// Letters made of strokes, so that the numerals turn and scale with the dial.
/// `y` is the middle of the line.
fn roman(pen: &Pen<'_>, numeral: &str, (x, y): Point, high: f32) {
    let wide = |letter: char| if letter == 'I' { 0.33 } else { 0.66 } * high;
    let whole: f32 = numeral.chars().map(wide).sum();
    let mut left = x - whole / 2.0;
    let (top, bottom) = (y - high / 2.0, y + high / 2.0);
    for letter in numeral.chars() {
        let next = left + wide(letter);
        let (from, middle, to) = (left + high * 0.1, (left + next) / 2.0, next - high * 0.1);
        // Level at both ends.
        let stroke = |a: f32, b: f32, part: f32| {
            let half = high * part / 2.0;
            let edge = [
                (a - half, top),
                (a + half, top),
                (b + half, bottom),
                (b - half, bottom),
            ];
            pen.poly(&edge, OUTLINE);
        };
        match letter {
            'I' => stroke(middle, middle, 0.18),
            'V' => {
                stroke(from, middle, 0.2);
                stroke(to, middle, 0.12);
            }
            _ => {
                stroke(from, to, 0.2);
                stroke(to, from, 0.12);
            }
        }
        left = next;
    }
}

fn calendar(pen: &Pen<'_>) {
    const SIDE: f32 = 40.0;
    // A wooden foot, the page and its red head.
    let slab = |top: f32, bottom: f32, round: f32| {
        let mut shape = Vec::new();
        for (x, y, from) in [
            (SIDE - round, top + round, -90.0),
            (SIDE - round, bottom - round, 0.0),
            (round - SIDE, bottom - round, 90.0),
            (round - SIDE, top + round, 180.0),
        ] {
            for step in 0..=4 {
                let out = Vec2::angled((from + 22.5 * step as f32).to_radians()) * round;
                shape.push((x + out.x, y + out.y));
            }
        }
        shape
    };
    plain(pen, &slab(-36.0, 43.0, 4.0), rgb(0xb37842));
    flat(
        pen,
        &[(-38.5, -16.0), (38.5, -16.0), (38.5, 35.2), (-38.5, 35.2)],
        CREAM,
    );
    // The corner of the page that bends up is in the shade.
    let mut corner = curve(&[(38.5, 15.0), (31.0, 26.0), (12.0, 35.2)], false);
    corner.push((38.5, 35.2));
    flat(pen, &corner, CREAM_SHADE);
    pen.line(&[(-SIDE, 35.6), (SIDE, 35.6)], EDGE * 0.8, OUTLINE);
    let mut head = slab(-36.0, 0.0, 4.0);
    head.retain(|(_, y)| *y < -20.0);
    head.extend([(-SIDE, -17.0), (SIDE, -17.0)]);
    head.sort_by(|one, other| {
        let turn = |point: &Point| (point.1 + 26.0).atan2(point.0);
        turn(one).total_cmp(&turn(other))
    });
    flat(pen, &head, RED);
    flat(
        pen,
        &[(-38.5, -21.4), (38.5, -21.4), (38.5, -17.0), (-38.5, -17.0)],
        RED_SHADE,
    );
    contour(pen, &head, OUTLINE, EDGE);
    for x in [-23.0, 23.0] {
        dot(pen, (x + 3.0, -28.8), 3.6, OUTLINE);
        // From its hole over the edge of the head to the back.
        let ring: Vec<Point> = (0..=20)
            .map(|step| (62.0 + step as f32 * 13.0).to_radians().sin_cos())
            .map(|(up, along)| (x + along * 6.0, -37.0 + up * 8.6))
            .collect();
        pen.line(&ring, 5.8, OUTLINE);
        pen.line(&ring, 2.5, rgb(0xc4585a));
    }
    // A month: Sundays and today are red.
    for day in 0..31 {
        let (row, column) = (day / 7, day % 7);
        let color = if column == 0 || day == 16 {
            RED
        } else {
            rgb(0x6a6d7c)
        };
        let radius = if day == 16 { 3.7 } else { 2.7 };
        let (x, y) = (-30.6 + column as f32 * 10.2, -9.4 + row as f32 * 9.7);
        dot(pen, (x, y), radius, color);
    }
}

/// Four panels with a river and roads that go on over the folds.
fn folded_map(pen: &Pen<'_>) {
    const TOP: [Point; 5] = [
        (-44.0, -27.0),
        (-24.0, -34.0),
        (0.0, -27.0),
        (24.0, -34.0),
        (44.0, -27.0),
    ];
    const BOTTOM: [Point; 5] = [
        (-49.0, 38.0),
        (-25.5, 30.0),
        (0.0, 39.0),
        (25.5, 30.0),
        (49.0, 38.0),
    ];
    // `u` counts the panels from the left, `v` goes from the top to the bottom.
    let at = |(u, v): Point| {
        let panel = (u as usize).min(3);
        let share = u - panel as f32;
        let on = |edge: &[Point; 5]| {
            let (from, to) = (edge[panel], edge[panel + 1]);
            (
                egui::lerp(from.0..=to.0, share),
                egui::lerp(from.1..=to.1, share),
            )
        };
        let (top, bottom) = (on(&TOP), on(&BOTTOM));
        (
            egui::lerp(top.0..=bottom.0, v),
            egui::lerp(top.1..=bottom.1, v),
        )
    };
    let place = |points: &[Point]| -> Vec<Point> { points.iter().copied().map(at).collect() };
    let mut sheet = TOP.to_vec();
    sheet.extend(BOTTOM.iter().rev());
    flat(pen, &sheet, CREAM);

    let (water, grass) = (rgb(0xaedbe2), rgb(0x9cc67c));
    let fields: [(&[Point], Color32); 7] = [
        (&[(0.1, 0.07), (1.0, 0.07), (1.0, 0.5), (0.1, 0.36)], water),
        (&[(0.1, 0.62), (0.7, 0.72), (0.5, 0.93), (0.1, 0.93)], grass),
        (&[(1.0, 0.07), (1.7, 0.07), (1.3, 0.44), (1.0, 0.36)], grass),
        (&[(1.0, 0.72), (2.0, 0.8), (2.0, 0.93), (1.0, 0.93)], water),
        (&[(2.0, 0.07), (3.0, 0.07), (3.0, 0.42), (2.0, 0.5)], grass),
        (&[(2.4, 0.93), (2.7, 0.7), (3.0, 0.66), (3.0, 0.93)], grass),
        (&[(3.0, 0.07), (3.9, 0.07), (3.9, 0.52), (3.0, 0.3)], water),
    ];
    for (field, color) in fields {
        flat(pen, &place(field), color);
    }
    flat(
        pen,
        &place(&[(3.0, 0.62), (3.9, 0.7), (3.9, 0.93), (3.0, 0.93)]),
        grass,
    );
    // Many points, so that the lines bend at the folds.
    let along = |points: &[Point]| -> Vec<Point> { place(&curve(points, false)) };
    let river = along(&[
        (0.08, 0.5),
        (0.6, 0.46),
        (1.0, 0.6),
        (1.5, 0.66),
        (2.0, 0.66),
        (2.5, 0.84),
        (3.0, 0.78),
        (3.92, 0.6),
    ]);
    pen.line(&river, 5.0, rgb(0x5aa4d8));
    for road in [
        along(&[(0.55, 0.06), (0.8, 0.4), (1.0, 0.7), (1.25, 0.94)]),
        along(&[
            (3.35, 0.06),
            (3.1, 0.36),
            (3.0, 0.5),
            (2.6, 0.55),
            (2.3, 0.94),
        ]),
        along(&[(0.08, 0.2), (1.0, 0.24), (1.6, 0.14), (2.0, 0.06)]),
    ] {
        pen.line(&road, 2.7, rgb(0xeda258));
    }
    // Every other panel turns away from the light.
    for panel in [1.0, 3.0] {
        let shade = place(&[
            (panel, 0.0),
            (panel + 0.9999, 0.0),
            (panel + 0.9999, 1.0),
            (panel, 1.0),
        ]);
        pen.poly(&shade, rgb(0x27406a).gamma_multiply(0.2));
    }
    for fold in 1..4 {
        pen.line(
            &[TOP[fold], BOTTOM[fold]],
            1.3,
            OUTLINE.gamma_multiply(0.75),
        );
    }
    contour(pen, &sheet, OUTLINE, EDGE);

    oval(pen, (2.0, 12.6), (9.0, 3.2), OUTLINE.gamma_multiply(0.45));
    pin(pen, (0.0, -20.0));
}

fn pin(pen: &Pen<'_>, (x, y): Point) {
    const RADIUS: f32 = 13.6;
    // From one side over the top to the other, and down to the point.
    let half = |from: f32, to: f32| -> Vec<Point> {
        (0..=14)
            .map(|step| {
                let turn = egui::lerp(from..=to, step as f32 / 14.0).to_radians();
                (x + turn.cos() * RADIUS, y + turn.sin() * RADIUS)
            })
            .collect()
    };
    let tip = (x, y + 32.0);
    let mut shape = half(155.0, 385.0);
    shape.push(tip);
    flat(pen, &shape, RED);
    let mut shade = half(-52.0, 25.0);
    shade.extend([tip, (x + 4.6, y + 12.0), (x + 8.6, y)]);
    flat(pen, &shade, RED_SHADE);
    contour(pen, &shape, OUTLINE, EDGE);
    dot(pen, (x, y), 5.4, WHITE);
}

fn compass(pen: &Pen<'_>) {
    const CENTER: Point = (0.0, 5.4);
    plain(
        pen,
        &[(-6.0, -42.0), (6.0, -42.0), (6.0, -32.0), (-6.0, -32.0)],
        BRASS_SHADE,
    );
    let crown = [
        (-9.6, -48.4),
        (9.6, -48.4),
        (11.0, -46.6),
        (11.0, -42.8),
        (9.6, -41.0),
        (-9.6, -41.0),
        (-11.0, -42.8),
        (-11.0, -46.6),
    ];
    plain(pen, &crown, BRASS);
    pen.line(&[(-7.6, -46.2), (2.0, -46.2)], 1.5, BRASS_LIGHT);

    dial_case(pen, CENTER, 42.6, 34.0);
    let (x, y) = CENTER;
    for tick in 0..8 {
        let dial = pen.turned(x, y, tick as f32 * 45.0);
        let (from, width) = if tick % 2 == 0 {
            (18.0, 2.6)
        } else {
            (27.0, 2.0)
        };
        dial.line(&[(x, y - from), (x, y - 29.6)], width, rgb(0x9a6b38));
    }
    let needle = pen.turned(x, y, 40.0);
    let (long, wide) = (26.5, 6.6);
    let whole = [(x, y - long), (x + wide, y), (x, y + long), (x - wide, y)];
    for (tip, tones) in [
        (y - long, [RED, RED_SHADE]),
        (y + long, [WHITE, rgb(0xb9bec8)]),
    ] {
        for (side, tone) in [(-wide, tones[0]), (wide, tones[1])] {
            flat(&needle, &[(x, tip), (x + side, y), (x, y)], tone);
        }
    }
    contour(&needle, &whole, OUTLINE, EDGE * 0.8);
    disc(pen, CENTER, 3.0, BRASS);
}

fn backpack(pen: &Pen<'_>) {
    let (olive, shade, light) = (rgb(0x8d8440), rgb(0x5f5a2b), rgb(0xaaa055));
    let (leather, leather_shade) = (rgb(0x8a5b34), rgb(0x643e22));
    // Handle and shoulder strap, behind the bag.
    let handle = curve(
        &[
            (-21.0, -36.0),
            (-20.0, -45.0),
            (-12.0, -47.6),
            (-4.0, -45.0),
            (-3.0, -36.0),
        ],
        false,
    );
    let strap = curve(
        &[
            (2.0, -32.0),
            (14.0, -31.0),
            (20.0, -20.0),
            (19.0, 2.0),
            (22.0, 17.0),
            (18.0, 31.0),
        ],
        false,
    );
    for (line, tone) in [(&handle, olive), (&strap, shade)] {
        pen.line(line, 9.0, OUTLINE);
        pen.line(line, 4.4, tone);
    }

    // The bag, darker at the side that is turned away.
    let bag = curve(
        &[
            (-38.0, -30.0),
            (-22.0, -39.0),
            (-2.0, -38.0),
            (9.0, -29.0),
            (12.0, -4.0),
            (15.0, 24.0),
            (14.0, 42.0),
            (4.0, 47.6),
            (-22.0, 48.0),
            (-43.0, 45.0),
            (-47.6, 34.0),
            (-45.0, 8.0),
        ],
        true,
    );
    flat(pen, &bag, shade);
    // Its left part, up to the edge between the front and the side.
    let front_edge = [(0.0, -20.0), (2.0, 6.0), (3.6, 28.0), (1.6, 44.0)];
    let turn = bag.iter().position(|point| point.0 > 0.0).unwrap_or(0);
    let mut front = bag[..turn].to_vec();
    front.extend(front_edge);
    let rest = bag[turn..].iter().filter(|point| point.0 < 0.0);
    front.extend(rest);
    flat(pen, &front, olive);
    // The bottom of leather, on the side and on the front.
    let seam = curve(
        &[(-46.4, 27.0), (-22.0, 30.0), (3.6, 28.0), (14.4, 23.0)],
        false,
    );
    for (tone, edge) in [(leather_shade, None), (leather, Some(front_edge))] {
        let right = edge.map_or(f32::INFINITY, |edge| edge[2].0);
        let mut part: Vec<Point> = seam.iter().copied().filter(|at| at.0 <= right).collect();
        part.extend(edge.map(|edge| edge[3]));
        let low = bag.iter().filter(|at| at.1 > 23.0);
        part.extend(low.filter(|at| at.0 < right.min(20.0) && (at.0 > 0.0 || at.1 > 27.0)));
        flat(pen, &part, tone);
    }
    pen.line(&seam, 1.7, OUTLINE);
    contour(pen, &bag, OUTLINE, EDGE);

    let lid = curve(
        &[
            (-41.0, -23.0),
            (-34.0, -36.0),
            (-14.0, -39.6),
            (1.0, -35.0),
            (4.6, -20.0),
            (3.4, 2.0),
            (-1.0, 9.6),
            (-20.0, 11.6),
            (-40.0, 8.4),
            (-43.6, 0.0),
        ],
        true,
    );
    flat(pen, &lid, olive);
    let shine = curve(
        &[
            (-37.6, -22.0),
            (-31.0, -33.0),
            (-14.0, -36.4),
            (-4.0, -33.0),
            (-14.0, -27.0),
            (-28.0, -19.0),
            (-36.0, -6.0),
        ],
        true,
    );
    flat(pen, &shine, light);
    contour(pen, &lid, OUTLINE, EDGE);
    // A strap with a buckle holds the lid.
    plain(
        pen,
        &[(-24.0, 0.0), (-15.0, 0.0), (-15.0, 19.0), (-24.0, 19.0)],
        leather,
    );
    dot(pen, (-19.5, 11.0), 2.4, BRASS_LIGHT);
}

/// An open spanner around (0, 0), upright.
fn wrench(pen: &Pen<'_>) {
    // The right half, from the notch of the upper end to that of the lower one.
    let right = [
        (0.0, -21.4),
        (3.4, -23.4),
        (4.0, -31.0),
        (6.4, -33.0),
        (10.0, -29.6),
        (11.2, -24.0),
        (9.4, -17.8),
        (4.8, -12.6),
        (3.9, -6.0),
        (3.9, 13.0),
        (4.8, 17.6),
        (8.6, 21.4),
        (9.6, 26.2),
        (8.4, 31.0),
        (5.6, 33.0),
        (3.6, 31.0),
        (3.2, 25.4),
        (0.0, 23.6),
    ];
    let left = right[1..right.len() - 1].iter().rev();
    let mut shape = right.to_vec();
    shape.extend(left.map(|(x, y)| (-x, *y)));
    let (shape, right) = (curve(&shape, true), curve(&right, false));
    flat(pen, &shape, rgb(0xc9d0d8));
    flat(pen, &right, rgb(0x8f9aa8));
    contour(pen, &shape, OUTLINE, EDGE);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every icon fills its square and does not leave it, at any size.
    #[test]
    fn icons_stay_in_their_square() {
        for tool in Tool::ALL {
            let ctx = egui::Context::default();
            let mut bounds = Rect::NOTHING;
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                let painter = ctx.debug_painter();
                emblem(&control_pen(&painter, Pos2::ZERO, 2.0), tool);
            });
            for clipped in output.shapes {
                bounds = bounds.union(clipped.shape.visual_bounding_rect());
            }
            let square = Rect::from_center_size(Pos2::ZERO, Vec2::splat(200.0));
            assert!(
                square.expand(6.0).contains_rect(bounds),
                "{tool:?} {bounds:?}"
            );
            assert!(
                bounds.width() > 130.0 && bounds.height() > 130.0,
                "{tool:?}"
            );
        }
    }
}
