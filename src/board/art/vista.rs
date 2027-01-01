//! The landscape behind the circle board: hills, pine forest, a meadow and a
//! stream below a wide sky.
//! The weather, the season and the light of the shown city change all of it.

use super::brush::Brush;
use super::sprites::Store;
use super::*;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Snow in the landscape. The board decides about it, by the temperature of the
/// air, and not the scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::board) enum Snow {
    None,
    /// Some of it lies on the ground, but rain is falling.
    Thin,
    /// It lies everywhere, and more of it falls.
    Falling,
}

/// What the ground looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Season {
    Snow,
    /// Up to 12 °C: pale grass with frost.
    Cold,
    Fresh,
    /// Above 28 °C: dry, bright grass.
    Hot,
}

/// The colours by day, with a low sun and at night become those of this moment.
struct Mood {
    season: Season,
    /// How much snow lies on the land, up to 1.
    snow: f32,
    dark: f32,
    glow: f32,
    clear: f32,
    dawn: bool,
}

impl Mood {
    fn of(scene: &Scene, snow: Snow) -> Self {
        Self {
            season: match scene.climate {
                _ if snow != Snow::None => Season::Snow,
                Climate::Cold => Season::Cold,
                Climate::Mild => Season::Fresh,
                Climate::Hot => Season::Hot,
            },
            snow: match snow {
                Snow::None => 0.0,
                Snow::Thin => 0.5,
                Snow::Falling => 1.0,
            },
            dark: scene.sun.dark,
            glow: scene.sun.glow * (0.25 + 0.75 * clearness(scene.sky)),
            clear: clearness(scene.sky),
            dawn: scene.sun.phase == Phase::Dawn,
        }
    }

    /// Of what a drawing depends on, besides the scene.
    fn look(&self, look: Look) -> Look {
        let fine = |part: f32| (part * 255.0) as i32;
        Look {
            light: [
                fine(self.glow),
                self.dawn as i32,
                self.season as i32 + fine(self.snow) * 8,
            ],
            ..look
        }
    }

    /// Snow in the light and in the shade.
    fn white(&self) -> [Color32; 2] {
        let light = self.pick([0xffffff, 0xfff0ea, 0xdce6fb]);
        let shade = self.pick([0xc3d5ea, 0xcdb4dc, 0x8198cc]);
        [light.lerp_to_gamma(shade, 0.35 * (1.0 - self.clear)), shade]
    }

    fn pick(&self, [day, low, night]: [u32; 3]) -> Color32 {
        rgb(day)
            .lerp_to_gamma(rgb(night), self.dark)
            .lerp_to_gamma(rgb(low), self.glow)
    }

    /// The same for the land, which loses its colours below clouds.
    fn land(&self, tones: [u32; 3]) -> Color32 {
        let color = self.pick(tones);
        let grey = self.pick([0x74868c, 0x6e6c80, 0x1a2836]);
        color.lerp_to_gamma(grey, 0.42 * (1.0 - self.clear))
    }
}

/// Deep blue above, and rose and gold where the sun is low.
fn vista_sky(scene: &Scene, mood: &Mood) -> SkyColors {
    let day = match scene.sky {
        Sky::Storm => [0x39465a, 0x47566a, 0x5d6c7c, 0x6b7a86],
        Sky::Rain => [0x54677b, 0x66798b, 0x7f919d, 0x8c9ca4],
        Sky::Drizzle => [0x7690a8, 0x8fa8ba, 0xb0c2cb, 0xbccad0],
        Sky::Fog => [0x9aabb6, 0xaebbc2, 0xc6cecf, 0xcdd3d2],
        Sky::Snow => [0x8ba4bd, 0xa7bccf, 0xcddbe5, 0xdbe5ec],
        Sky::Cloudy => [0x5f8fb9, 0x86aecb, 0xb6cfdb, 0xc6d9e0],
        Sky::Clear | Sky::Wind => match mood.season {
            Season::Hot => [0x1f7fd6, 0x55aeea, 0xc4e6ee, 0xf4eec4],
            Season::Cold | Season::Snow => [0x3c86c9, 0x7bb4de, 0xcfe4ee, 0xe4eef2],
            _ => [0x2a7ed2, 0x62ade6, 0xbfe2f2, 0xdcf0ee],
        },
    };
    let night = match scene.sky {
        Sky::Storm => [0x080d18, 0x0f1826, 0x1a2636, 0x1d2a3a],
        Sky::Rain => [0x0b1220, 0x142030, 0x213142, 0x243546],
        Sky::Fog => [0x18222f, 0x24313f, 0x35434f, 0x394752],
        Sky::Snow => [0x111c36, 0x1f2f50, 0x3a4d72, 0x42557a],
        Sky::Cloudy | Sky::Drizzle => [0x0b1428, 0x16233e, 0x2a3c5a, 0x304260],
        Sky::Clear | Sky::Wind => [0x060d2c, 0x0f1f52, 0x2a4584, 0x365394],
    };
    let low = if mood.dawn {
        [0x4c6fc4, 0xa49bd8, 0xf7b6ae, 0xffd49a]
    } else {
        [0x2c2f96, 0x7d56bd, 0xef8f9c, 0xffc070]
    };
    let stops = [0.0, 0.19, 0.36, 0.46];
    // The colours of the evening are at the hills first.
    let shares = [0.8, 0.92, 1.0, 1.0];
    SkyColors(std::array::from_fn(|index| {
        let color = rgb(day[index])
            .lerp_to_gamma(rgb(night[index]), mood.dark)
            .lerp_to_gamma(rgb(low[index]), shares[index] * mood.glow);
        (stops[index], color)
    }))
}

/// Everything that the landscape depends on, except how far its clouds, its
/// water and its flakes have come.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::board) struct Scenery {
    pub(in crate::board) scene: Scene,
    pub(in crate::board) snow: Snow,
    /// Places of the sun and the moon in the window.
    pub(in crate::board) lights: [Option<Pos2>; 2],
}

impl Scenery {
    /// Before any weather is known.
    pub(super) fn unknown() -> Self {
        Self {
            scene: select_scene(&SceneInput::default()),
            snow: Snow::None,
            lights: [None; 2],
        }
    }

    #[cfg(test)]
    pub(in crate::board) fn sky(&self) -> SkyColors {
        vista_sky(&self.scene, &Mood::of(&self.scene, self.snow))
    }

    /// Whether both have the same drawings.
    pub(super) fn looks_like(&self, other: &Self) -> bool {
        let look = |scenery: &Self| {
            let Scene { climate, sky, sun } = in_steps(&scenery.scene);
            let dawn = sun.phase == Phase::Dawn;
            (climate, sky, sun.dark, sun.glow, dawn, scenery.snow)
        };
        look(self) == look(other)
    }
}

/// The drawings are kept until the light has changed visibly.
fn in_steps(scene: &Scene) -> Scene {
    let steps = |value: f32| (value * 72.0).round() / 72.0;
    let mut scene = *scene;
    scene.sun.dark = steps(scene.sun.dark);
    scene.sun.glow = steps(scene.sun.glow);
    scene
}

/// Everything behind the ring, except the flakes.
pub(super) fn paint_vista(
    painter: &egui::Painter,
    stage: &Stage,
    scenery: &Scenery,
    sprites: &Store,
    time: f32,
) {
    let [sun, moon] = scenery.lights;
    let scene = &in_steps(&scenery.scene);
    let mood = Mood::of(scene, scenery.snow);
    let sky = vista_sky(scene, &mood);
    let pen = Pen {
        shelf: Some(sprites),
        ..Pen::board(painter, stage)
    };
    let place = |spot: Option<Pos2>| spot.map(|spot| (spot - stage.window.min) / stage.unit);
    let (sun, moon) = (place(sun), place(moon));

    paint_backdrop(painter, stage, scene, &sky);
    heavens(&pen, stage, &mood, [sun, moon], time);
    let still = mood.look(pen.look(scene));
    clouds(&pen, stage, scene, &mood, still, [sun, moon], time);

    let size = stage.size();
    let room = [size.x, size.y, 0.0, 0.0, 0.0].map(f32::to_bits);
    let broad = Look {
        room: Some(room),
        wash: Wash::Land,
        ..still
    };
    // The wash would leave streaks below every treetop.
    let plain = Look {
        wash: Wash::Paper,
        ..broad
    };
    pen.sprite(("vista-hills", 0), plain, 0.0, |pen| {
        hills(pen, stage, scene, &mood, &sky)
    });
    if let Some(sun) = sun.filter(|_| mood.glow > 0.0) {
        // It shines through the haze over the hills.
        let haze = rgb(0xffb765).gamma_multiply(0.42 * mood.glow * mood.clear);
        pen.glow(sun.x, stage.level(0.4), 230.0, 74.0, haze);
    }
    mist(&pen, stage, scene, &mood, 0.485, time);
    pines(&pen, stage, scene, &mood, still);
    mist(&pen, stage, scene, &mood, 0.655, time);
    pen.sprite(("vista-meadow", 0), broad, 0.0, |pen| {
        meadow(pen, stage, scene, &mood)
    });
    grass(&pen, stage, scene, &mood, still);
    stream(&pen, stage, scene, &mood, &sky, broad, time);
    if matches!(scene.sky, Sky::Rain | Sky::Storm | Sky::Drizzle) {
        pools(&pen, stage, scene, &sky, time);
    }
    frame(&pen, stage, scene, &mood, still, time);

    shade_edges(&pen, stage);
    // Lightning beside the ring, not behind it.
    let width = stage.size().x;
    let bolts = width * 0.07..width * 0.235;
    paint_weather(painter, stage, scene, bolts, time);
}

/// The land is a little darker towards the corners, which leads the eye to the
/// ring.
fn shade_edges(pen: &Pen<'_>, stage: &Stage) {
    const COLUMNS: u32 = 24;
    const ROWS: u32 = 10;
    let area = stage.size();
    let mut mesh = egui::Mesh::default();
    for row in 0..=ROWS {
        let down = egui::lerp(0.4..=1.0, row as f32 / ROWS as f32);
        for column in 0..=COLUMNS {
            let across = column as f32 / COLUMNS as f32;
            let (side, low) = (across * 2.0 - 1.0, (down - 0.56) * 1.9);
            let away = daylight::smooth((side * side + low * low).sqrt(), 0.72, 1.4);
            let shade = 0.3 * away * daylight::smooth(down, 0.4, 0.6);
            // The round corners of the window stay clean.
            let (x, y) = (across * area.x, down * area.y);
            let inset = stage.radius / stage.unit * 0.3;
            let x = if row == ROWS {
                x.clamp(inset, area.x - inset)
            } else {
                x
            };
            mesh.colored_vertex(pen.at(x, y), rgb(0x0a1622).gamma_multiply(shade));
            if row > 0 && column > 0 {
                let here = row * (COLUMNS + 1) + column;
                let above = here - COLUMNS - 1;
                mesh.add_triangle(above - 1, above, here - 1);
                mesh.add_triangle(above, here, here - 1);
            }
        }
    }
    pen.add(egui::Shape::mesh(mesh));
}

// ---------------------------------------------------------------------------
// Sky
// ---------------------------------------------------------------------------

/// Stars, the sun and a crescent.
fn heavens(pen: &Pen<'_>, stage: &Stage, mood: &Mood, [sun, moon]: [Option<Vec2>; 2], time: f32) {
    let width = stage.size().x;
    let clear = mood.clear;
    // The first ones are there while the sun goes down.
    let starlight = daylight::smooth(mood.dark, 0.03, 0.7);
    if clear == 1.0 && starlight > 0.0 {
        for index in 0..110 {
            let high = noise(index, 402.0);
            let (x, y) = (noise(index, 401.0) * width, high * high * stage.level(0.36));
            if !inside_corners(stage, x, y) {
                continue;
            }
            let twinkle = 0.6 + 0.4 * (time * 1.1 + index as f32 * 2.1).sin();
            let near_ground = 1.0 - 0.7 * high * high;
            let color = rgb(0xf4f6ff).gamma_multiply(twinkle * starlight * near_ground);
            let size = 0.45 + 0.75 * noise(index, 403.0).powi(3);
            pen.oval(x, y, size, size, color);
            if index % 19 == 0 {
                // A few of them sparkle.
                for (dx, dy) in [(3.4, 0.0), (0.0, 3.4)] {
                    let faint = color.gamma_multiply(0.6);
                    pen.line(&[(x - dx, y - dy), (x + dx, y + dy)], 0.5, faint);
                }
            }
        }
    }
    let shining = clear > 0.2;
    if let Some(Vec2 { x, y }) = sun.filter(|_| shining) {
        let part = |color: Color32, share: f32| color.gamma_multiply(share * clear);
        let hot = mood.season == Season::Hot;
        let halo = rgb(0xfff3c4).lerp_to_gamma(rgb(0xffa04e), mood.glow);
        let wide = if hot { 1.5 } else { 1.0 };
        pen.glow(x, y, 190.0 * wide, 170.0 * wide, part(halo, 0.34));
        pen.glow(x, y, 74.0 * wide, 74.0 * wide, part(halo, 0.62));
        if hot && clear == 1.0 {
            // Long soft rays of a fierce sun.
            for ray in 0..12 {
                let turn = ray as f32 / 12.0 * TAU + time * 0.02;
                let (out, side) = (Vec2::angled(turn), Vec2::angled(turn).rot90());
                let long = if ray % 2 == 0 { 78.0 } else { 54.0 };
                let point = |along: f32, off: f32| {
                    let place = out * along + side * off;
                    (x + place.x, y + place.y)
                };
                let color = part(rgb(0xfff2b0), 0.3 * (1.0 - mood.glow));
                pen.poly(
                    &[point(long, 0.0), point(19.0, 4.0), point(19.0, -4.0)],
                    color,
                );
            }
        }
        let radius = if hot { 17.0 } else { 14.5 };
        let rim = rgb(0xffe27e).lerp_to_gamma(rgb(0xffa14c), mood.glow);
        let heart = rgb(0xfffbe6).lerp_to_gamma(rgb(0xffe3a4), mood.glow);
        pen.oval(x, y, radius, radius, part(rim, 1.0));
        pen.soft(x, y, radius * 0.95, radius * 0.95, part(heart, 1.0));
    }
    // It can already be seen while the sun is going down.
    let moonlight = daylight::smooth(mood.dark, -0.12, 0.2) * clear;
    if let Some(Vec2 { x, y }) = moon.filter(|_| shining && moonlight > 0.0) {
        let part = |color: Color32, share: f32| color.gamma_multiply(share * moonlight);
        pen.glow(x, y, 70.0, 70.0, part(rgb(0xcfdcff), 0.34));
        crescent(pen, (x, y), 15.0, part(rgb(0xfdf6dc), 1.0));
    }
}

/// A young moon that opens to the upper right.
fn crescent(pen: &Pen<'_>, (x, y): (f32, f32), radius: f32, color: Color32) {
    const STEPS: u32 = 30;
    let soft = 0.6 / pen.scale();
    let axis = Vec2::angled(2.55);
    let side = axis.rot90();
    let mut mesh = egui::Mesh::default();
    for step in 0..=STEPS {
        let (up, along) = ((step as f32 / STEPS as f32 - 0.5) * PI).sin_cos();
        let thin = 0.56 * radius * along;
        for (reach, color) in [
            (radius * along + soft, Color32::TRANSPARENT),
            (radius * along, color),
            (thin.min(radius * along - 0.01), color),
            (thin - soft, Color32::TRANSPARENT),
        ] {
            let place = axis * reach + side * up * radius;
            mesh.colored_vertex(pen.at(x + place.x, y + place.y), color);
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

/// Heaps that drift slowly, small and flat over the hills, large above.
#[allow(clippy::too_many_arguments)]
fn clouds(
    pen: &Pen<'_>,
    stage: &Stage,
    scene: &Scene,
    mood: &Mood,
    look: Look,
    lights: [Option<Vec2>; 2],
    time: f32,
) {
    let width = stage.size().x;
    let wet = matches!(scene.sky, Sky::Rain | Sky::Storm);
    let (count, large) = match scene.sky {
        Sky::Clear => (11, 1.0),
        Sky::Wind => (14, 1.05),
        Sky::Fog => (8, 1.3),
        _ => (22, 1.65),
    };
    let tones = if wet {
        [
            mood.pick([0x465464, 0x524e66, 0x101825]),
            mood.pick([0x566676, 0x6c6078, 0x182331]),
            mood.pick([0x778694, 0x93808e, 0x283546]),
        ]
    } else if mood.clear < 1.0 {
        [
            mood.pick([0x7d95aa, 0x6a5f94, 0x141f36]),
            mood.pick([0xaabccb, 0xa98299, 0x25344f]),
            mood.pick([0xdde6eb, 0xe5b0a2, 0x3b4c6b]),
        ]
    } else if mood.dawn {
        [
            mood.pick([0x9dbfe0, 0x9a8cc8, 0x16255a]),
            mood.pick([0xdceaf7, 0xf3b0b8, 0x2a4080]),
            mood.pick([0xffffff, 0xffe0bc, 0x4a65a8]),
        ]
    } else {
        [
            mood.pick([0x9dbfe0, 0x7950b4, 0x16255a]),
            mood.pick([0xdceaf7, 0xe57fa8, 0x2a4080]),
            mood.pick([0xffffff, 0xffc690, 0x4a65a8]),
        ]
    };
    if mood.glow > 0.0 && mood.clear > 0.2 {
        // Long thin bands over the hills that the low sun colours.
        for index in 0..34 {
            let down = noise(index, 414.0);
            let color = tones[1 + index % 2].lerp_to_gamma(tones[1], 0.4);
            pen.dab(
                noise(index, 415.0) * width,
                stage.level(egui::lerp(0.2..=0.39, down)),
                30.0 + 80.0 * noise(index, 416.0),
                1.0 + 2.2 * noise(index, 417.0),
                (noise(index, 418.0) - 0.5) * 3.0,
                color.gamma_multiply(0.42 * mood.glow * mood.clear),
            );
        }
    }
    let speed = if scene.sky == Sky::Wind { 12.0 } else { 1.6 };
    let low = stage.level(0.37);
    for index in 0..count {
        let share = (index as f32 + 0.7 * noise(index, 411.0)) / count as f32;
        // The upper ones come first, so that nearer ones lie over them.
        let y = egui::lerp(12.0..=low, share);
        let span = width + 340.0;
        let start = (index as f32 * 0.618_034 + 0.13 * noise(index, 412.0)).fract();
        let x = (start * span + time * speed * (1.2 - 0.6 * share)).rem_euclid(span) - 170.0;
        let size = egui::lerp(1.25..=0.55, share) * large * (0.75 + 0.5 * noise(index, 413.0));
        // They open a little around the sun and the moon.
        let near = lights.into_iter().flatten().fold(1.0_f32, |near, light| {
            let away = vec2((light.x - x) / 3.2, light.y - y).length() / size;
            near.min(daylight::smooth(away, 34.0, 62.0))
        });
        let near = if mood.clear < 1.0 {
            0.4 + 0.6 * near
        } else {
            near
        };
        // Neither comes nor goes at once.
        let shown = near * daylight::smooth(x.min(width - x) + 170.0, 0.0, 60.0);
        if shown <= 0.02 {
            continue;
        }
        let mut painter = pen.painter.clone();
        painter.multiply_opacity(shown);
        let faded = Pen {
            painter: &painter,
            ..pen.object(x, y, size, 1.0)
        };
        faded.sprite(("vista-cloud", index), look, 0.0, |pen| {
            cloud_heap(pen, index, share, tones, mood);
        });
    }
}

/// One cloud around (0, 0): a flat shaded bottom, heaps above it, torn ends.
fn cloud_heap(pen: &Pen<'_>, seed: usize, far: f32, tones: [Color32; 3], mood: &Mood) {
    let salt = seed * 97;
    // A covered sky is one soft mass, not many single heaps.
    let grey = mood.clear < 1.0;
    let long = 78.0 + 60.0 * noise(salt, 421.0);
    let tall = egui::lerp(30.0..=17.0, far) * (0.7 + 0.6 * noise(salt, 422.0));
    let [shade, middle, light] = tones;
    for index in 0..16 {
        let across = noise(salt + index, 423.0) * 2.0 - 1.0;
        let y = 3.0 + (noise(salt + index, 424.0) - 0.6) * tall * 0.7;
        let wide = 14.0 + 26.0 * noise(salt + index, 425.0);
        let color = if index % 3 == 0 { middle } else { shade };
        pen.dab(
            across * long * 1.12,
            y,
            wide,
            1.6 + 2.6 * noise(salt + index, 426.0),
            (noise(salt + index, 427.0) - 0.5) * 9.0,
            color.gamma_multiply(0.55),
        );
    }
    let puffs: Vec<_> = (0..64)
        .map(|index| {
            let across = noise(salt + index, 431.0) * 2.0 - 1.0;
            // Two or three summits, not one smooth hill.
            let hill = (1.0 - across * across).max(0.0).powf(0.7);
            let hill = hill * (0.6 + 0.4 * grain(across * 2.6 + salt as f32, 3.0));
            let up = noise(salt + index, 432.0);
            let radius = tall * (0.1 + 0.2 * noise(salt + index, 433.0)) * (0.4 + 0.8 * hill);
            (across * long, -up * hill * tall, radius)
        })
        .collect();
    for (x, y, radius) in &puffs {
        if grey {
            let (rx, ry) = (radius * 2.3, radius * 1.5);
            pen.dab(*x, *y, rx, ry, 0.0, shade.gamma_multiply(0.5));
        } else {
            pen.oval(*x, *y, radius * 1.6, *radius, shade);
        }
    }
    // A low sun shines on the cloud from below, a high one from above.
    let from = egui::lerp(-1.0..=0.55, mood.glow);
    for (index, (x, y, radius)) in puffs.iter().enumerate() {
        let lift = radius * 0.34 * from;
        if !grey {
            pen.oval(*x, y + lift, radius * 1.5, radius * 0.74, middle);
        } else if index % 2 == 0 {
            let (rx, ry) = (radius * 2.6, radius * 1.3);
            pen.soft(*x, y + lift, rx, ry, middle.gamma_multiply(0.6));
        }
    }
    // Broken touches of light and shade, so that no single puff can be seen.
    for index in 0..150 {
        let (x, y, radius) = puffs[index % puffs.len()];
        let aside = (noise(salt + index, 438.0) - 0.5) * 2.6 * radius;
        let lit = index % 5 != 0;
        let reach = if lit { from } else { -from } * (0.25 + 0.6 * noise(salt + index, 439.0));
        let color = if lit {
            middle.lerp_to_gamma(light, 0.35 + 0.65 * noise(salt + index, 434.0))
        } else {
            middle.lerp_to_gamma(shade, 0.75)
        };
        pen.dab(
            x + aside,
            y + reach * radius,
            radius * (0.4 + 0.5 * noise(salt + index, 440.0)),
            radius * (0.12 + 0.16 * noise(salt + index, 429.0)),
            (noise(salt + index, 428.0) - 0.5) * 34.0,
            color.gamma_multiply(if grey { 0.42 } else { 0.85 }),
        );
    }
    for index in 0..if grey { 0 } else { 18 } {
        // Small torn pieces along its edge.
        let across = noise(salt + index, 435.0) * 2.0 - 1.0;
        let y = (noise(salt + index, 436.0) - 0.75) * tall * 1.1;
        let size = 1.0 + 2.4 * noise(salt + index, 437.0);
        let color = [middle, light, shade][index % 3].gamma_multiply(0.85);
        pen.dab(across * long * 1.08, y, size * 2.4, size * 0.8, -6.0, color);
    }
}

// ---------------------------------------------------------------------------
// Land
// ---------------------------------------------------------------------------

/// A ridge from many waves, in board units above a level.
fn ridge(x: f32, salt: f32, tall: f32) -> f32 {
    let x = x + salt * 137.0;
    tall * (0.5 * grain(x / 170.0, salt)
        + 0.28 * grain(x / 62.0, salt)
        + 0.12 * grain(x / 21.0, salt))
}

/// Mountains and wooded hills up to the meadow.
fn hills(pen: &Pen<'_>, stage: &Stage, scene: &Scene, mood: &Mood, sky: &SkyColors) {
    let area = stage.size();
    let snowy = mood.season == Season::Snow;
    let [white, blue] = mood.white();
    // Little of the snow is seen where trees stand.
    let cold = |plain: [u32; 3], white: Color32, share: f32| {
        mood.land(plain).lerp_to_gamma(white, share * mood.snow)
    };
    let air = sky.at(0.38);
    // Every range is farther away and more of the colour of the air.
    for (index, (level, tall, tones, haze, wood)) in [
        (0.375, 46.0, [0x8fb4d2, 0x9c78bb, 0x2b417a], 0.36, 0.0),
        (0.415, 38.0, [0x6f9fb4, 0x7758a8, 0x213568], 0.2, 3.4),
        (0.455, 30.0, [0x558a94, 0x55499a, 0x192b56], 0.1, 6.0),
        (0.515, 24.0, [0x427a74, 0x3e4488, 0x142648], 0.04, 10.0),
    ]
    .into_iter()
    .enumerate()
    {
        let salt = index as f32 * 3.0 + 1.0;
        let color = cold(tones, blue, [0.86, 0.74, 0.5, 0.34][index]).lerp_to_gamma(air, haze);
        let foot = color.lerp_to_gamma(mist_color(scene, mood), 0.5);
        // Higher at both sides than in the middle.
        let edge = |x: f32| {
            let side = (x / area.x * 2.0 - 1.0).abs();
            stage.level(level) - ridge(x, salt, tall) - side * side * 16.0
        };
        if wood == 0.0 {
            land::layer(pen, area, 4.0, edge, [color, foot]);
        } else {
            let tops = |x: f32| edge(x) - land::treetops(x + salt * 9.0, wood, wood * 1.25, true);
            land::layer(pen, area, (wood * 0.22).max(1.0), tops, [color, foot]);
        }
        // Slopes that catch the light, and gullies between them.
        let lit = color.lerp_to_gamma(mood.pick([0xeaf6da, 0xffb08e, 0x6d8ac8]), 0.36);
        let deep = color.lerp_to_gamma(mood.pick([0x1f4a5e, 0x2b2360, 0x0a1430]), 0.34);
        for touch in 0..70 {
            let salt = index * 100 + touch;
            let x = noise(salt, 441.0) * area.x;
            let down = noise(salt, 442.0);
            let y = edge(x) + 5.0 + down * 30.0;
            let color = if touch % 3 == 0 { lit } else { deep };
            let long = 7.0 + 15.0 * noise(salt, 443.0);
            // Along the slope, so that they do not cross each other.
            let slope = (edge(x + 14.0) - edge(x - 14.0)).atan2(28.0).to_degrees();
            let turn = slope * 1.5 + (noise(salt, 444.0) - 0.5) * 8.0;
            let strong = 0.3 * (1.0 - 0.6 * down);
            if snowy && touch % 3 != 1 {
                // Fields of snow, thinner below the ridge.
                let thick = [7.0, 6.0, 4.0, 2.6][index] * (1.0 - 0.4 * down);
                let strong = [0.5, 0.44, 0.36, 0.28][index] * (1.0 - 0.5 * down) * mood.snow;
                let white = white.lerp_to_gamma(air, haze * 0.6);
                pen.dab(x, y, long * 1.7, thick, slope, white.gamma_multiply(strong));
                continue;
            }
            pen.dab(x, y, long, 2.4, turn, color.gamma_multiply(strong));
        }
    }
    lake(pen, stage, mood, sky);
    // The forest in the valley, darker the closer it is.
    for (index, (level, wood, tones)) in [
        (0.585, 11.0, [0x34695c, 0x2c3f74, 0x11223f]),
        (0.645, 15.0, [0x285a48, 0x21385a, 0x0d1c33]),
    ]
    .into_iter()
    .enumerate()
    {
        let color = cold(tones, blue, 0.4);
        let salt = 20.0 + index as f32 * 5.0;
        let edge = |x: f32| {
            let side = (x / area.x * 2.0 - 1.0).abs();
            // Open where the water is.
            let gap = if index == 1 {
                0.0
            } else {
                16.0 * daylight::smooth((x / area.x - 0.89).abs(), 0.13, 0.03)
            };
            stage.level(level) - ridge(x, salt, 16.0) - side.powi(3) * 30.0 + gap
                - land::treetops(x + salt * 7.0, wood, wood * 1.9, true)
        };
        let foot = color.lerp_to_gamma(mist_color(scene, mood), 0.34);
        land::layer(pen, area, 1.6, edge, [color, foot]);
    }
}

/// A quiet bend of the river far to the right, with the light of the sky on it.
fn lake(pen: &Pen<'_>, stage: &Stage, mood: &Mood, sky: &SkyColors) {
    let (x, y) = (stage.size().x * 0.9, stage.level(0.575));
    let water = sky
        .at(0.3)
        .lerp_to_gamma(mood.pick([0x7fb6d8, 0x8a7ac0, 0x24407c]), 0.35);
    pen.dab(x, y + 3.0, 76.0, 13.0, -3.0, water);
    pen.dab(x - 30.0, y + 12.0, 52.0, 7.0, 6.0, water);
    let shine = sky.at(0.4).lerp_to_gamma(WHITE, 0.25);
    for index in 0..22 {
        let across = noise(index, 451.0) * 2.0 - 1.0;
        let place = (x + across * 58.0, y - 3.0 + noise(index, 452.0) * 14.0);
        let long = 5.0 + 9.0 * noise(index, 453.0);
        pen.dab(place.0, place.1, long, 0.8, 0.0, shine.gamma_multiply(0.7));
    }
}

fn mist_color(scene: &Scene, mood: &Mood) -> Color32 {
    let color = mood.pick([0xcfe2e8, 0xb79ad0, 0x3a5488]);
    let grey = mood.pick([0xc2cccf, 0xaaa3b2, 0x334353]);
    let share = if scene.sky == Sky::Fog { 1.0 } else { 0.9 };
    color.lerp_to_gamma(grey, share * (1.0 - mood.clear))
}

/// It lies in the valleys and moves a little.
fn mist(pen: &Pen<'_>, stage: &Stage, scene: &Scene, mood: &Mood, level: f32, time: f32) {
    let width = stage.size().x;
    let strong = match scene.sky {
        Sky::Fog => 0.85,
        Sky::Rain | Sky::Storm => 0.4,
        Sky::Drizzle | Sky::Snow | Sky::Cloudy => 0.36,
        _ => 0.22 + 0.14 * mood.glow.max(mood.dark),
    };
    let color = mist_color(scene, mood);
    let salt = level * 100.0;
    for band in 0..9 {
        let sway = (time * 0.06 + band as f32 * 1.7).sin() * 14.0;
        let x = (band as f32 + noise(band, salt)) / 9.0 * width + sway;
        let y = stage.level(level) + (noise(band, salt + 1.0) - 0.5) * 34.0;
        let (rx, ry) = (
            90.0 + 80.0 * noise(band, salt + 2.0),
            9.0 + 12.0 * noise(band, salt + 3.0),
        );
        let share = strong * (0.55 + 0.45 * noise(band, salt + 4.0));
        pen.soft(x, y, rx, ry, color.gamma_multiply(share));
    }
}

/// Dark, middle and light green of the pines, and the snow on them.
fn pine_tones(scene: &Scene, mood: &Mood, near: f32) -> [Color32; 3] {
    let tones = match mood.season {
        Season::Hot => [
            [0x1c4a34, 0x1e3440, 0x081721],
            [0x3b7a3e, 0x4b5a3c, 0x143038],
            [0x9fc256, 0xe8b054, 0x35585c],
        ],
        Season::Cold | Season::Snow => [
            [0x1c4247, 0x1d2f4a, 0x081624],
            [0x3b6a68, 0x3f4f6c, 0x152c40],
            [0x93b4a6, 0xd9a59a, 0x3e5a74],
        ],
        Season::Fresh => [
            [0x143f34, 0x162c3f, 0x07141f],
            [0x2c6b45, 0x36503c, 0x122a36],
            [0x83b558, 0xdca24c, 0x33545c],
        ],
    }
    .map(|tones| mood.land(tones));
    let air = mist_color(scene, mood);
    let [dark, leaf, light] = tones;
    // Far away the light on single boughs is lost.
    let light = light.lerp_to_gamma(leaf, 0.75 * (1.0 - near));
    [dark, leaf, light].map(|tone| tone.lerp_to_gamma(air, 0.4 * (1.0 - near)))
}

/// The snow on a tree, in the light and in the shade, and how much of it.
fn pine_snow(scene: &Scene, mood: &Mood, near: f32) -> ([Color32; 2], f32) {
    let air = mist_color(scene, mood);
    let tones = mood
        .white()
        .map(|tone| tone.lerp_to_gamma(air, 0.36 * (1.0 - near)));
    (tones, mood.snow)
}

/// Single trees in front of the forest, more of them at both sides.
fn pines(pen: &Pen<'_>, stage: &Stage, scene: &Scene, mood: &Mood, look: Look) {
    /// How far down, across and how close, and the number of the tree.
    static TREES: OnceLock<Vec<(f32, f32, f32, usize)>> = OnceLock::new();
    let trees = TREES.get_or_init(|| {
        let mut trees: Vec<_> = (0..34)
            .map(|index| {
                let near = noise(index, 461.0);
                let side = if index % 2 == 0 { -1.0 } else { 1.0 };
                let away = 0.1 + 0.42 * noise(index, 462.0).powf(0.7);
                let down = 0.665 + 0.075 * near + 0.02 * (away - 0.3);
                (down, 0.5 + side * away, near, index)
            })
            .collect();
        trees.sort_by(|one, other| one.0.total_cmp(&other.0));
        trees
    });
    let width = stage.size().x;
    for &(down, across, near, index) in trees {
        let (x, y) = (width * across, stage.level(down));
        let size = 0.42 + 0.44 * near + 0.16 * noise(index, 463.0);
        let tones = pine_tones(scene, mood, 0.25 + 0.6 * near);
        let snow = pine_snow(scene, mood, 0.25 + 0.6 * near);
        let tree = pen.object(x, y, size, if index % 3 == 0 { -1.0 } else { 1.0 });
        tree.sprite(("vista-pine", index), look, 0.0, |pen| {
            pine(pen, tones, snow, index, 0.7);
        });
    }
}

/// A pine 100 units high on (0, 0), lit from the left. Boughs hang down in rows
/// from the top to the ground; `full` is how many touches they are made of.
fn pine(
    pen: &Pen<'_>,
    [dark, leaf, light]: [Color32; 3],
    ([white, blue], snow): ([Color32; 2], f32),
    seed: usize,
    full: f32,
) {
    const ROWS: usize = 15;
    let salt = seed * 311;
    let half_at = |up: f32| 27.0 * (1.0 - up).powf(0.82) + 1.2;
    let bark = dark.lerp_to_gamma(rgb(0x4a3020), 0.55);
    pen.poly(
        &[(-1.0, -40.0), (1.0, -40.0), (2.2, 1.0), (-2.2, 1.0)],
        bark,
    );
    // The dark inside, ragged at both sides.
    for row in 0..ROWS {
        let up = row as f32 / ROWS as f32;
        let (y, half) = (-9.0 - 80.0 * up, half_at(up));
        let mut skirt = vec![(0.0, y - 12.0 - 5.0 * (1.0 - up))];
        skirt.extend((0..=10).map(|step| {
            let across = 1.0 - step as f32 / 5.0;
            let ragged = 0.76 + 0.34 * noise(salt + row * 11 + step, 471.0);
            let hang = if step % 2 == 0 { 4.4 } else { 0.0 };
            (
                across * half * ragged,
                y + (hang - 2.0) * (1.0 - 0.6 * up) + across.abs() * 3.6,
            )
        }));
        pen.poly(&skirt, dark);
    }
    for row in 0..ROWS {
        let up = row as f32 / (ROWS - 1) as f32;
        let (y, half) = (-9.0 - 82.0 * up, half_at(up));
        let count = ((13.0 - 9.0 * up) * full) as usize + 2;
        for index in 0..count {
            let salt = salt + row * 20 + index;
            let across = (index as f32 + 0.5) / count as f32 * 2.0 - 1.0;
            let across = across + (noise(salt, 472.0) - 0.5) * 0.3;
            let x = across * half * 0.8;
            let y = y + across.abs() * 3.4 + (noise(salt, 473.0) - 0.5) * 4.6;
            let long = (4.4 + 4.2 * noise(salt, 474.0)) * (1.05 - 0.55 * up);
            let turn = if across < 0.0 {
                148.0 + 26.0 * (1.0 + across)
            } else {
                32.0 - 26.0 * (1.0 - across)
            };
            let sun = 0.52 - across * 0.5 + (noise(salt, 475.0) - 0.5) * 0.8;
            let color = if sun < 0.5 {
                dark.lerp_to_gamma(leaf, sun.max(0.0) * 1.7)
            } else {
                leaf.lerp_to_gamma(light, ((sun - 0.5) * 1.5).min(1.0))
            };
            pen.dab(x, y, long, 1.35, turn, color);
            if noise(salt, 476.0) < 0.86 * snow {
                // A cushion on the bough, with its shade below.
                pen.dab(x, y - 1.3, long * 0.98, 2.0, turn, blue);
                if sun > 0.3 {
                    pen.dab(x, y - 2.2, long * 0.84, 1.5, turn, white);
                }
            }
        }
    }
    let top = if snow > 0.0 { white } else { leaf };
    pen.dab(0.0, -95.0, 5.6, 0.9 + 0.7 * snow, 90.0, top);
}

/// Upper edge of the meadow: lower in the middle.
fn meadow_edge(stage: &Stage, x: f32) -> f32 {
    let side = x / stage.size().x * 2.0 - 1.0;
    stage.level(0.752 - 0.045 * side * side) + ridge(x, 9.0, 7.0)
}

/// Far, middle and close colour of the grass, and that of its bright tips.
fn meadow_tones(scene: &Scene, mood: &Mood) -> [Color32; 4] {
    let wet = matches!(scene.sky, Sky::Rain | Sky::Storm);
    let snow = [
        [0xf6f9fd, 0xf9dfe0, 0xaabce6],
        [0xe2ebf5, 0xdcc3dc, 0x8a9fd2],
        [0xbfd1e7, 0xa79fd0, 0x6379b2],
        [0xffffff, 0xfff2e8, 0xd6e1fa],
    ]
    .map(|tones| mood.land(tones));
    let tones = match mood.season {
        Season::Cold | Season::Snow => [
            [0xb7c7a4, 0xc3a588, 0x3d5c66],
            [0x8aa585, 0x8a8372, 0x2a4854],
            [0x567a68, 0x4c625c, 0x1a3440],
            [0xe6efe0, 0xf3cfb2, 0x7f9fae],
        ],
        Season::Fresh => [
            [0xa2cf52, 0xb9b84a, 0x2c5b50],
            [0x68ab40, 0x6f9238, 0x1e4744],
            [0x357a34, 0x2f6434, 0x113030],
            [0xd9ee7a, 0xffd968, 0x5f9684],
        ],
        Season::Hot => [
            [0xdfdf58, 0xe0b944, 0x4b6048],
            [0xb3c843, 0xa99a36, 0x354e40],
            [0x739f34, 0x5c7230, 0x1e382e],
            [0xfff59a, 0xffe07a, 0x93a878],
        ],
    }
    .map(|tones| mood.land(tones));
    // Wet ground is darker.
    let tones = tones.map(|tone| if wet { darker(tone, 0.16) } else { tone });
    std::array::from_fn(|index| tones[index].lerp_to_gamma(snow[index], mood.snow.powf(0.6)))
}

fn meadow(pen: &Pen<'_>, stage: &Stage, scene: &Scene, mood: &Mood) {
    let area = stage.size();
    let [far, middle, close, tip] = meadow_tones(scene, mood);
    let edge = |x: f32| meadow_edge(stage, x);
    land::layer(pen, area, 8.0, edge, [far, middle]);
    for (level, tones) in [
        (0.82, [far.lerp_to_gamma(middle, 0.6), middle]),
        (0.9, [middle, close]),
    ] {
        let edge = |x: f32| stage.level(level) + ridge(x, level * 40.0, 22.0);
        land::layer(pen, area, 8.0, edge, tones);
    }
    // Broad patches of light and shade.
    for index in 0..120 {
        let x = noise(index, 481.0) * area.x;
        let down = noise(index, 482.0);
        let y = egui::lerp(meadow_edge(stage, x) + 7.0..=area.y, down);
        let long = (16.0 + 40.0 * noise(index, 483.0)) * (0.6 + 0.8 * down);
        let color = [tip, close, far, middle][index % 4].gamma_multiply(0.24);
        pen.dab(
            x,
            y,
            long,
            2.0 + 6.0 * down,
            (noise(index, 484.0) - 0.5) * 8.0,
            color,
        );
    }
    if mood.season != Season::Snow {
        return;
    }
    // Drifts: a bright back, and a blue hollow below it.
    let [white, blue] = mood.white();
    for index in 0..46 {
        let x = noise(index, 485.0) * area.x;
        let down = noise(index, 486.0).powf(0.8);
        let y = egui::lerp(meadow_edge(stage, x) + 9.0..=area.y - 4.0, down);
        let long = (26.0 + 44.0 * noise(index, 487.0)) * (0.5 + 0.8 * down);
        let thick = 2.4 + 5.6 * down;
        let turn = (noise(index, 488.0) - 0.5) * 9.0;
        let strong = mood.snow * 0.62;
        let hollow = blue.gamma_multiply(strong);
        pen.dab(x + 5.0, y + thick * 0.95, long, thick * 0.7, turn, hollow);
        pen.dab(x, y, long, thick, turn, white.gamma_multiply(strong));
    }
}

/// Tufts and flowers in patches, larger towards the viewer.
fn grass(pen: &Pen<'_>, stage: &Stage, scene: &Scene, mood: &Mood, look: Look) {
    const ROWS: usize = 6;
    const WIDE: f32 = 132.0;
    let area = stage.size();
    let tones = meadow_tones(scene, mood);
    let mut number = 0;
    for row in 0..ROWS {
        let share = row as f32 / (ROWS - 1) as f32;
        let size = egui::lerp(0.42..=1.18, share);
        let step = WIDE * size;
        let count = (area.x / step).ceil() as usize + 1;
        for column in 0..count {
            let x = (column as f32 - 0.5 * (row % 2) as f32) * step + step * 0.4;
            let top = meadow_edge(stage, x.clamp(0.0, area.x));
            let y = egui::lerp(top + 7.0..=area.y - 3.0, share.powf(0.9));
            let patch = pen.object(x, y, size, 1.0);
            patch.sprite(("vista-grass", number), look, 0.0, |pen| {
                tufts(pen, mood, tones, (number, share), WIDE);
            });
            number += 1;
        }
    }
}

/// One patch: blades around (0, 0), and here and there a flower.
fn tufts(
    pen: &Pen<'_>,
    mood: &Mood,
    [far, middle, close, tip]: [Color32; 4],
    (seed, near): (usize, f32),
    wide: f32,
) {
    let salt = seed * 173;
    // Far blades would be thinner than a pixel, and flicker.
    let thick = 1.5 - 0.6 * near;
    let snowy = mood.season == Season::Snow;
    // Less grass looks out of more snow.
    let count = 62 - (47.0 * mood.snow) as usize;
    for index in 0..count {
        let salt = salt + index;
        let x = (noise(salt, 491.0) - 0.5) * wide * 1.1;
        // From the back of the patch to its front.
        let y = (index as f32 / count as f32 - 0.5) * 34.0;
        let color = match index % 7 {
            0 => tip.lerp_to_gamma(far, 0.5),
            4 => far.lerp_to_gamma(tip, 0.25),
            1 | 5 => close,
            2 => far,
            3 => close.lerp_to_gamma(rgb(0x0c2030), 0.22),
            _ => middle,
        };
        let color = if snowy {
            // Dry stalks look out of the snow.
            close.lerp_to_gamma(mood.pick([0x7d8a72, 0x7c6a70, 0x3d5673]), 0.62)
        } else {
            color.lerp_to_gamma(middle, 0.5 - 0.3 * near)
        };
        let blades = if mood.snow == 1.0 { 2 } else { 3 };
        for blade in 0..blades {
            let salt = salt * 3 + blade;
            let lean = (noise(salt, 492.0) - 0.45) * 9.0;
            let high = 6.0 + 9.0 * noise(salt, 493.0);
            let foot = x + (blade as f32 - 1.0) * 1.7;
            pen.poly(
                &[
                    (foot - thick, y),
                    (foot + lean, y - high),
                    (foot + thick, y),
                ],
                color,
            );
        }
    }
    if matches!(mood.season, Season::Snow | Season::Cold) {
        return;
    }
    for flower in 0..4 {
        let salt = salt + flower * 7;
        if noise(salt, 494.0) > 0.72 {
            continue;
        }
        let place = (
            (noise(salt, 495.0) - 0.5) * wide,
            (noise(salt, 496.0) - 0.5) * 32.0 - 7.0,
        );
        let petals = [
            [0xfdfaf0, 0xffeede, 0xa9b6d8],
            [0xf5b3cf, 0xf5a4b8, 0x8a86bc],
            [0xc9a6ec, 0xc593d6, 0x7c80c4],
            [0xffd34e, 0xffc24e, 0xa9a27a],
        ][(noise(salt, 497.0) * 3.99) as usize];
        daisy(
            pen,
            place,
            1.5 + 0.9 * noise(salt, 498.0),
            mood.land(petals),
            mood,
        );
    }
}

fn daisy(pen: &Pen<'_>, (x, y): (f32, f32), size: f32, petals: Color32, mood: &Mood) {
    let stem = mood.land([0x3f7d35, 0x3b6632, 0x15383a]);
    pen.line(&[(x, y), (x + 0.6, y + 7.0)], 0.8, stem);
    for petal in 0..6 {
        let out = Vec2::angled(petal as f32 / 6.0 * TAU + 0.3);
        let (px, py) = (x + out.x * size, y + out.y * size * 0.72);
        pen.tilted(
            px,
            py,
            size * 0.82,
            size * 0.52,
            out.angle().to_degrees(),
            petals,
        );
    }
    let heart = mood.land([0xf3b02c, 0xf2a13a, 0x8c8a6a]);
    pen.oval(x, y, size * 0.52, size * 0.42, heart);
}

// ---------------------------------------------------------------------------
// Water
// ---------------------------------------------------------------------------

/// Middle and half width of the stream, from where it appears (0) to the lower
/// edge of the window (1).
fn stream_at(stage: &Stage, share: f32) -> (f32, f32, f32) {
    let area = stage.size();
    let y = egui::lerp(stage.level(0.822)..=area.y + 6.0, share);
    let bend = (share * 5.2 + 0.5).sin() * 15.0 * (0.4 + share);
    let x = 116.0 + 26.0 * share + 74.0 * share * share + bend;
    // On a wide board it lies further from the edge.
    let x = x * (area.x / 840.0).clamp(0.8, 1.5);
    (x, y, 7.0 + 58.0 * share.powf(1.5))
}

fn stream(
    pen: &Pen<'_>,
    stage: &Stage,
    scene: &Scene,
    mood: &Mood,
    sky: &SkyColors,
    look: Look,
    time: f32,
) {
    let snowy = mood.season == Season::Snow;
    let [_, _, close, _] = meadow_tones(scene, mood);
    let [white, _] = mood.white();
    pen.sprite(("vista-stream", 0), look, 0.0, |pen| {
        const STEPS: u32 = 40;
        let deep = mood.pick([0x2a78c0, 0x2b3f9e, 0x0c1f4c]);
        // Snow hangs over the edge, and ice grows from there.
        let bank = if snowy {
            white
        } else {
            close.lerp_to_gamma(rgb(0x1a1c1c), 0.42)
        };
        let ice = mood.pick([0xd9f1fb, 0xe6d3ee, 0x9fc0ea]);
        let grey = 0.35 * (1.0 - mood.clear);
        let mut mesh = egui::Mesh::default();
        for step in 0..=STEPS {
            let share = step as f32 / STEPS as f32;
            let (x, y, half) = stream_at(stage, share);
            let light = sky.at(egui::lerp(0.34..=0.1, share));
            let water = deep
                .lerp_to_gamma(light, egui::lerp(0.75..=0.28, share))
                .lerp_to_gamma(sky.at(0.2), grey);
            let ragged = 2.4 * grain(share * 17.0, 2.0) * (0.4 + share);
            let rim = 2.0 + 3.6 * share;
            let rough = 0.7 + 0.5 * grain(share * 29.0, 5.0);
            let wide = (2.6 + 11.0 * share) * rough * mood.snow;
            let shore = |water: Color32| if snowy { ice } else { water };
            let (left, right) = (darker(water, 0.3), darker(water, 0.24));
            for (off, color) in [
                (-half - rim * 1.7 + ragged, Color32::TRANSPARENT),
                (-half - rim * 0.5 + ragged, bank),
                (-half + ragged, bank),
                (-half + 1.4 + ragged, shore(left)),
                (-half + 1.4 + wide + ragged, shore(left)),
                (-half + 1.4 + wide * 1.12 + ragged, left),
                (-half * 0.6, water),
                (half * 0.1, water.lerp_to_gamma(light, 0.25)),
                (half * 0.7, water),
                (half - 1.4 - wide * 1.12 - ragged, right),
                (half - 1.4 - wide - ragged, shore(right)),
                (half - 1.4 - ragged, shore(right)),
                (half - ragged, bank),
                (half + rim * 0.5 - ragged, bank),
                (half + rim * 1.7 - ragged, Color32::TRANSPARENT),
            ] {
                mesh.colored_vertex(pen.at(x + off, y), color);
            }
            if step > 0 {
                for column in 0..14 {
                    let (a, b) = (step * 15 - 15 + column, step * 15 + column);
                    mesh.add_triangle(a, b, a + 1);
                    mesh.add_triangle(b, b + 1, a + 1);
                }
            }
        }
        pen.add(egui::Shape::mesh(mesh));
        // Ripples that keep their place.
        for index in 0..90 {
            let share = noise(index, 501.0).sqrt();
            let (x, y, half) = stream_at(stage, share);
            let across = (noise(index, 502.0) * 2.0 - 1.0) * 0.72;
            let long = (3.0 + 10.0 * noise(index, 503.0)) * (0.4 + share);
            let color = match index % 3 {
                0 => sky.at(0.36).lerp_to_gamma(WHITE, 0.3),
                1 => deep.lerp_to_gamma(rgb(0x081640), 0.35),
                _ => sky.at(0.16),
            };
            let turn = 10.0 - 24.0 * share;
            pen.dab(
                x + across * half,
                y,
                long,
                0.7 + 0.7 * share,
                turn,
                color.gamma_multiply(0.6),
            );
        }
    });
    // Glints that come and go on the running water.
    let shine = sky.at(0.4).lerp_to_gamma(WHITE, 0.55);
    let bright = 0.35 + 0.65 * mood.clear;
    for index in 0..26 {
        let beat = (time * (0.16 + 0.12 * noise(index, 505.0)) + noise(index, 506.0)).fract();
        let share = (noise(index, 507.0) * 0.86 + 0.12 * beat).min(1.0);
        let (x, y, half) = stream_at(stage, share);
        let place = (x + (noise(index, 508.0) * 1.3 - 0.65) * half, y);
        if y > stage.size().y - 2.0 || !inside_corners(stage, place.0, y) {
            continue;
        }
        let strong = (beat * PI).sin() * 0.7 * bright;
        let long = 3.0 + 6.0 * share;
        pen.dab(place.0, y, long, 0.8, -8.0, shine.gamma_multiply(strong));
    }
    for index in 0..17 {
        let share = (index as f32 + 0.8 * noise(index, 511.0)) / 17.0;
        let (x, y, half) = stream_at(stage, share);
        let side = if index % 2 == 0 { -1.0 } else { 1.0 };
        let size = (0.26 + 0.62 * share) * (0.6 + 0.7 * noise(index, 512.0));
        let off = half + 4.0 * size + 5.0 * noise(index, 513.0) * share;
        let stone = pen.object(x + side * off, y + 2.0, size, side);
        let look = Look {
            room: None,
            wash: Wash::Things,
            ..look
        };
        stone.sprite(("vista-stone", index), look, 0.0, |pen| {
            boulder(pen, scene, mood, index, snowy);
        });
    }
}

/// A stone on the bank with moss or snow on it.
fn boulder(pen: &Pen<'_>, scene: &Scene, mood: &Mood, seed: usize, snowy: bool) {
    let tone = [
        [0x8b8e94, 0x7a6a72, 0x2c3a4c],
        [0x7b7a7c, 0x6b5a60, 0x263242],
        [0x9a958e, 0x8c7468, 0x344050],
    ][seed % 3];
    let stone = mood.land(tone);
    pen.soft(1.0, 2.6, 23.0, 6.0, rgb(0x0a1a24).gamma_multiply(0.5));
    let brush = Brush {
        pen: pen.object(0.0, 0.0, 1.0, 1.0),
        lamp: (-60.0, -60.0),
        warmth: 0.5 * mood.glow * mood.clear,
    };
    let rough = |x: f32, y: f32, salt: usize| {
        let away = |salt: f32| (noise(seed * 13 + salt as usize, 521.0) - 0.5) * 4.0;
        (x + away(salt as f32), y + away(salt as f32 + 6.0))
    };
    let shape = [
        rough(-15.0, 1.0, 0),
        rough(-14.0, -6.0, 1),
        rough(-6.0, -12.0, 2),
        rough(5.0, -11.6, 3),
        rough(13.0, -5.6, 4),
        (15.0, 1.4),
        (0.0, 3.4),
    ];
    brush.form(&shape, stone, 8.0);
    let crack = stone.lerp_to_gamma(rgb(0x14161e), 0.5);
    brush.fold(&[(3.0, -10.0), (1.6, -5.0), (5.4, -1.0)], 1.2, crack);
    let top = if snowy {
        let [white, blue] = mood.white();
        [white, blue.lerp_to_gamma(white, 0.4)]
    } else {
        let [_, middle, close, _] = meadow_tones(scene, mood);
        [middle, close]
    };
    for index in 0..if snowy { 12 } else { 9 } {
        let across = noise(seed * 31 + index, 522.0);
        let x = egui::lerp(-10.0..=8.0, across);
        let y = -7.4 - 3.4 * (across * PI).sin();
        let thick = 1.9 + 1.5 * mood.snow;
        pen.dab(x, y, 4.4, thick, (across - 0.5) * 50.0, top[index % 2]);
    }
}

/// Puddles in the wet grass, with rings where drops fall.
fn pools(pen: &Pen<'_>, stage: &Stage, scene: &Scene, sky: &SkyColors, time: f32) {
    let area = stage.size();
    let strong = if scene.sky == Sky::Drizzle { 0.6 } else { 1.0 };
    let water = sky.at(0.3);
    for (index, (across, level, half)) in [
        (0.44, 0.93, 46.0),
        (0.66, 0.865, 34.0),
        (0.83, 0.95, 42.0),
        (0.56, 0.815, 22.0),
        (0.93, 0.85, 24.0),
    ]
    .into_iter()
    .enumerate()
    {
        let (x, y) = (area.x * across, stage.level(level));
        let (rx, ry) = (half * strong, half * strong * 0.2);
        pen.dab(
            x,
            y,
            rx + 5.0,
            ry + 2.6,
            0.0,
            rgb(0x0f1f22).gamma_multiply(0.6),
        );
        pen.oval(x, y, rx, ry, darker(water, 0.22));
        pen.oval(x - rx * 0.12, y - ry * 0.12, rx * 0.8, ry * 0.66, water);
        pen.dab(
            x - rx * 0.3,
            y - ry * 0.3,
            rx * 0.4,
            ry * 0.2,
            0.0,
            lighter(water, 0.35),
        );
        for ring in 0..2 {
            let wave = (time * 0.8 + index as f32 * 0.37 + ring as f32 * 0.5).fract();
            let shift = (ring as f32 - 0.5) * rx * 0.6;
            let color = WHITE.gamma_multiply((1.0 - wave) * 0.55);
            let reach = 0.4 * wave;
            pen.ring(x + shift, y, rx * reach, ry * reach, 0.8, color);
        }
    }
}

// ---------------------------------------------------------------------------
// Frame
// ---------------------------------------------------------------------------

/// Tall trees at both edges and a bush in the lower right corner.
fn frame(pen: &Pen<'_>, stage: &Stage, scene: &Scene, mood: &Mood, look: Look, time: f32) {
    let area = stage.size();
    let snowy = mood.season == Season::Snow;
    let tones = pine_tones(scene, mood, 1.0);
    let snow = pine_snow(scene, mood, 1.0);
    let sway = match scene.sky {
        Sky::Wind | Sky::Storm => 0.02 * (time * 1.9).sin() + 0.02,
        _ => 0.004 * (time * 0.7).sin(),
    };
    for (index, (x, level, size)) in [
        (area.x * 0.17, 0.725, 1.22),
        (area.x * 0.085, 0.745, 1.62),
        (area.x * 0.955, 0.735, 1.3),
        (-2.0, 0.765, 2.45),
        (area.x + 4.0, 0.76, 2.3),
    ]
    .into_iter()
    .enumerate()
    {
        let tree = pen.object(x, stage.level(level), size, 1.0);
        pen.soft(
            x,
            stage.level(level),
            30.0 * size,
            5.0 * size,
            rgb(0x081820).gamma_multiply(0.36),
        );
        tree.sprite(("vista-tall-pine", index), look, sway, |pen| {
            pine(pen, tones, snow, 60 + index, 1.5);
        });
    }
    let bush = pen.object(area.x - 26.0, area.y + 4.0, 1.0, 1.0);
    bush.sprite(("vista-bush", 0), look, sway, |pen| {
        let [dark, leaf, light] = pine_tones(scene, mood, 1.0);
        for index in 0..150 {
            let share = index as f32 / 150.0;
            let angle = -PI * noise(index, 531.0);
            let away = noise(index, 532.0).sqrt();
            let (x, y) = (angle.cos() * away * 74.0, angle.sin() * away * 50.0 + 4.0);
            let color = if share < 0.45 {
                dark
            } else {
                let sun = (0.5 - x / 160.0 + 0.7 * (noise(index, 533.0) - 0.5)).clamp(0.0, 1.0);
                dark.lerp_to_gamma(leaf, 0.4 + 0.6 * sun)
                    .lerp_to_gamma(light, ((sun - 0.6) * 1.6).max(0.0))
            };
            let size = if share < 0.45 { 11.0 } else { 5.4 };
            let turn = noise(index, 534.0) * 180.0;
            pen.dab(x, y, size, size * 0.5, turn, color);
            if snowy && share > 1.0 - 0.36 * mood.snow {
                let ([white, blue], _) = snow;
                pen.dab(x, y - 1.6, 7.4, 3.4, 0.0, blue);
                pen.dab(x - 0.6, y - 2.6, 6.2, 2.4, 0.0, white);
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Snow
// ---------------------------------------------------------------------------

/// A thin layer of snow on the upper part of the ring. It leaves the enamel with
/// its icons and names free.
pub(super) fn paint_ring_snow(
    painter: &egui::Painter,
    (center, radius): (Pos2, f32),
    scenery: &Scenery,
    sprites: &Store,
) {
    if scenery.snow == Snow::None {
        return;
    }
    let scene = &in_steps(&scenery.scene);
    let mood = Mood::of(scene, scenery.snow);
    let pen = Pen {
        shelf: Some(sprites),
        ..Pen::new(painter, center, radius / 100.0)
    };
    let look = Look {
        wash: Wash::Paper,
        ..mood.look(pen.look(scene))
    };
    pen.sprite(("wheel-snow", 0), look, 0.0, |pen| {
        const STEPS: u32 = 220;
        /// It slides off where the ring gets steeper, in degrees from the top.
        const REACH: f32 = 64.0;
        let [white, blue] = mood.white();
        let soft = 0.6 / pen.scale();
        let mut mesh = egui::Mesh::default();
        for step in 0..=STEPS {
            let share = step as f32 / STEPS as f32 * 2.0 - 1.0;
            let (up, along) = (share * REACH - 90.0).to_radians().sin_cos();
            let flat = (1.0 - share * share).powf(0.6) * (0.55 + 0.45 * mood.snow);
            let bumps = 0.72 + 0.3 * grain(share * 9.0, 7.0) + 0.16 * grain(share * 31.0, 8.0);
            let low = 100.0 - flat * (2.5 + 1.2 * grain(share * 14.0, 9.0));
            let high = 100.0 + flat * 4.4 * bumps.max(0.2);
            for (away, color) in [
                (low - soft, Color32::TRANSPARENT),
                (low, blue),
                (
                    egui::lerp(low..=high, 0.34),
                    blue.lerp_to_gamma(white, 0.65),
                ),
                (egui::lerp(low..=high, 0.5), white),
                (high, white),
                (high + soft, Color32::TRANSPARENT),
            ] {
                mesh.colored_vertex(pen.at(along * away, up * away), color);
            }
            if step > 0 {
                for row in 0..5 {
                    let (a, b) = (step * 6 - 6 + row, step * 6 + row);
                    mesh.add_triangle(a, b, a + 1);
                    mesh.add_triangle(b, b + 1, a + 1);
                }
            }
        }
        pen.add(egui::Shape::mesh(mesh));
    });
}

/// The falling snow at one moment. Nothing in it depends on the city, so the
/// flakes go on where they are when another one is shown.
#[derive(Debug, Clone, Copy)]
pub(in crate::board) struct Flakes {
    /// In seconds, begins again after `HOUR`.
    pub(in crate::board) time: f32,
    /// How far the wind has blown so far: the way to the right for one
    /// downwards, added up over the seconds.
    pub(in crate::board) blown: f64,
    /// From 0, none to be seen, to 1.
    pub(in crate::board) strong: f32,
}

/// One flake in board units.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Flake {
    x: f32,
    y: f32,
    radius: f32,
    opacity: f32,
    /// The closest ones show their six arms, turned by this angle.
    star: Option<f32>,
}

/// What never changes about a flake. Places are parts of the window, and speeds
/// are whole numbers of times in an hour.
struct Nature {
    near: f32,
    star: bool,
    across: f32,
    falls: f32,
    down: f32,
    sways: f32,
    sway: f32,
    turns: f32,
    turn: f32,
}

impl Nature {
    /// Of all flakes there can be. The first ones are the same in every size.
    fn all() -> &'static [Self] {
        static ALL: OnceLock<Vec<Nature>> = OnceLock::new();
        ALL.get_or_init(|| (0..Flakes::MOST).map(Self::of).collect())
    }

    fn of(index: usize) -> Self {
        let part = |salt: f32| noise(index, salt);
        let near = part(541.0).powf(1.5);
        Self {
            near,
            star: index % 11 == 4,
            across: part(546.0),
            falls: (HOUR * (0.045 + 0.05 * near + 0.015 * part(542.0))).round(),
            down: part(543.0),
            sways: (HOUR * (0.07 + 0.07 * part(544.0))).round(),
            sway: part(545.0),
            turns: (HOUR * 0.03 * (part(547.0) - 0.5) * 2.0).round(),
            turn: part(548.0),
        }
    }
}

/// The clock of the board begins again after so many seconds.
pub(in crate::board) const HOUR: f32 = 3600.0;
/// Beyond the window, where flakes appear and disappear: above and below it, and
/// at its sides, where they sway.
const OUTSIDE: Vec2 = Vec2::new(16.0, 8.0);

impl Flakes {
    const MOST: usize = 700;

    /// More of them in a larger window, but never too many.
    fn count(size: Vec2) -> usize {
        ((size.x * size.y / 950.0) as usize).min(Self::MOST)
    }

    /// A place depends only on the number of the flake, the time, the wind so far
    /// and the size of the board.
    fn at(&self, index: usize, size: Vec2) -> Flake {
        /// Height of the usual board as a part of its width.
        const SHAPE: f64 = 496.0 / 872.0;
        let nature = &Nature::all()[index];
        let near = nature.near;
        let hour = self.time / HOUR;
        let fall = (hour * nature.falls + nature.down).fract();
        let sway = ((hour * nature.sways + nature.sway).fract() * TAU).sin();
        // What leaves at one side comes in again at the other one.
        let drift = self.blown * SHAPE * (nature.falls / HOUR) as f64;
        let across = (nature.across as f64 + drift).rem_euclid(1.0) as f32;
        let room = size + 2.0 * OUTSIDE;
        Flake {
            x: across * room.x - OUTSIDE.x + sway * (3.0 + 5.0 * near),
            y: fall * room.y - OUTSIDE.y,
            radius: if nature.star {
                3.6 + 2.0 * near
            } else {
                1.0 + 2.0 * near
            },
            opacity: (0.62 + 0.36 * near) * self.strong,
            star: nature
                .star
                .then(|| (hour * nature.turns + nature.turn).fract() * TAU),
        }
    }

    /// Middle and radius of every flake.
    #[cfg(test)]
    pub(in crate::board) fn places(&self, size: Vec2) -> Vec<(Pos2, f32)> {
        let flakes = (0..Self::count(size)).map(|index| self.at(index, size));
        flakes
            .map(|flake| (pos2(flake.x, flake.y), flake.radius))
            .collect()
    }

    pub(in crate::board) fn paint(&self, painter: &egui::Painter, stage: &Stage) {
        self.paint_some(painter, stage, |_, _| 1.0);
    }

    /// The same flakes in front of a disc: only some of them, and paler.
    /// `inner` and `outer` are the radii between which they are seen.
    pub(in crate::board) fn paint_before(
        &self,
        painter: &egui::Painter,
        stage: &Stage,
        (center, inner, outer): (Pos2, f32, f32),
    ) {
        self.paint_some(painter, stage, |index, place| {
            let away = place.distance(center);
            if index % 3 == 0 && (inner..outer).contains(&away) {
                0.34 * daylight::smooth(outer - away, 0.0, outer * 0.08)
            } else {
                0.0
            }
        });
    }

    /// All in one drawing. Only what is at a round corner has to be cut.
    fn paint_some(
        &self,
        painter: &egui::Painter,
        stage: &Stage,
        shown: impl Fn(usize, Pos2) -> f32,
    ) {
        if self.strong <= 0.0 {
            return;
        }
        let pen = Pen::board(painter, stage);
        let size = stage.size();
        let mut cut = egui::Mesh::default();
        let open = reused_mesh(painter.ctx(), |open| {
            for index in 0..Self::count(size) {
                let flake = self.at(index, size);
                let place = pen.at(flake.x, flake.y);
                let opacity = flake.opacity * shown(index, place);
                if opacity <= 0.0 {
                    continue;
                }
                let radius = flake.radius * pen.scale();
                let bounds = Rect::from_center_size(place, Vec2::splat(2.0 * radius + 2.0));
                let mesh = if pen.edge.touches(bounds) {
                    &mut cut
                } else {
                    &mut *open
                };
                let color = WHITE.gamma_multiply(opacity);
                match flake.star {
                    Some(turn) => star(mesh, place, radius, turn, color),
                    None => spot(mesh, place, radius, color),
                }
            }
        });
        if !open.is_empty() {
            painter.add(egui::Shape::Mesh(open));
        }
        if !cut.is_empty() {
            pen.add(egui::Shape::mesh(cut));
        }
    }
}

/// A mesh in the memory of one that was painted in an earlier frame.
fn reused_mesh(ctx: &egui::Context, fill: impl FnOnce(&mut egui::Mesh)) -> Arc<egui::Mesh> {
    type Used = Arc<Mutex<Vec<Arc<egui::Mesh>>>>;
    /// More than there are in a frame.
    const MOST: usize = 4;
    let used = ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Used>(egui::Id::new("board-flakes"))
            .clone()
    });
    let mut used = used.lock().unwrap_or_else(PoisonError::into_inner);
    let free = used.iter().position(|mesh| Arc::strong_count(mesh) == 1);
    let mut mesh = free.map_or_else(Arc::default, |index| used.swap_remove(index));
    let own = Arc::make_mut(&mut mesh);
    own.clear();
    fill(own);
    if used.len() < MOST {
        used.push(mesh.clone());
    }
    mesh
}

/// A small disc with a soft edge.
fn spot(mesh: &mut egui::Mesh, center: Pos2, radius: f32, color: Color32) {
    // Larger ones on a large screen are round as well.
    let corners = if radius > 2.5 { 16 } else { 8 };
    let first = mesh.vertices.len() as u32;
    mesh.colored_vertex(center, color);
    for corner in 0..corners {
        let out = Vec2::angled(corner as f32 / corners as f32 * TAU);
        mesh.colored_vertex(center + out * (radius - 0.4).max(0.1), color);
        mesh.colored_vertex(center + out * (radius + 0.5), Color32::TRANSPARENT);
        let (here, next) = (
            first + 1 + corner * 2,
            first + 1 + (corner + 1) % corners * 2,
        );
        mesh.add_triangle(first, here, next);
        mesh.add_triangle(here, here + 1, next);
        mesh.add_triangle(here + 1, next + 1, next);
    }
}

/// Six arms around a bright middle.
fn star(mesh: &mut egui::Mesh, center: Pos2, radius: f32, turn: f32, color: Color32) {
    spot(mesh, center, radius * 0.34, color);
    for arm in 0..3 {
        let along = Vec2::angled(turn + arm as f32 / 6.0 * TAU);
        let side = along.rot90();
        let first = mesh.vertices.len() as u32;
        for end in [-1.0, 1.0] {
            let end = center + along * radius * end;
            // Softer than a line of this width would be.
            let wide = 0.5 + radius * 0.13;
            mesh.colored_vertex(end - side * wide, Color32::TRANSPARENT);
            mesh.colored_vertex(end, color);
            mesh.colored_vertex(end + side * wide, Color32::TRANSPARENT);
        }
        for row in [0, 1] {
            let (a, b) = (first + row, first + 3 + row);
            mesh.add_triangle(a, b, a + 1);
            mesh.add_triangle(b, b + 1, a + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOARD: Vec2 = Vec2::new(840.0, 480.0);

    fn flakes(time: f32, blown: f64) -> Flakes {
        Flakes {
            time,
            blown,
            strong: 1.0,
        }
    }

    /// Also when the clock of the board begins again, and in any wind. A flake
    /// only jumps from below the window to above it, or from one side to the
    /// other, where it is not seen.
    #[test]
    fn flakes_never_jump() {
        const STEP: f32 = 0.04;
        for slant in [-0.28, 0.0, 0.1, 0.28] {
            for (time, blown) in [(0.0, 0.0), (77.7, 5.0), (HOUR - STEP, -900.0), (9.0, 1e5)] {
                let after = if time == HOUR - STEP {
                    0.0
                } else {
                    time + STEP
                };
                for index in 0..Flakes::count(BOARD) {
                    let from = flakes(time, blown).at(index, BOARD);
                    let to = flakes(after, blown + slant * STEP as f64).at(index, BOARD);
                    let unseen = |flake: Flake| {
                        let seen = Rect::from_min_size(Pos2::ZERO, BOARD).expand(flake.radius);
                        !seen.contains(pos2(flake.x, flake.y))
                    };
                    let moved = vec2(to.x - from.x, to.y - from.y);
                    assert!(
                        (0.0..3.5).contains(&moved.y) && moved.x.abs() < 1.5
                            || unseen(from) && unseen(to),
                        "{index} at {time}: {from:?} {to:?}"
                    );
                }
            }
        }
    }

    /// Another size of the window moves them in proportion, and adds some.
    #[test]
    fn flakes_keep_their_places_when_the_window_changes() {
        let large = vec2(1100.0, 600.0);
        assert!(Flakes::count(large) > Flakes::count(BOARD));
        for index in 0..Flakes::count(BOARD) {
            let [small, large] = [BOARD, large].map(|size| {
                let flake = flakes(12.3, 7.7).at(index, size);
                vec2(flake.x / size.x, flake.y / size.y)
            });
            assert!((small - large).length() < 0.03, "{index} {small} {large}");
        }
        assert_eq!(Flakes::count(vec2(9000.0, 5000.0)), 700);
        assert_eq!(Flakes::count(Vec2::ZERO), 0);
    }

    /// Everywhere in the window, at any moment and in any wind.
    #[test]
    fn flakes_are_spread_evenly() {
        for (time, blown) in [(1.0, 0.0), (500.0, 140.0), (2222.0, -620.0)] {
            let mut parts = [0; 8];
            let count = Flakes::count(BOARD);
            for index in 0..count {
                let flake = flakes(time, blown).at(index, BOARD);
                assert!((0.9..6.0).contains(&flake.radius));
                assert!((0.6..=1.0).contains(&flake.opacity));
                let (across, down) = (flake.x / BOARD.x * 4.0, flake.y / BOARD.y * 2.0);
                if (0.0..4.0).contains(&across) && (0.0..2.0).contains(&down) {
                    parts[across as usize + 4 * down as usize] += 1;
                }
            }
            let fair = count / 8;
            for part in parts {
                assert!((fair / 2..fair * 2).contains(&part), "{time}: {parts:?}");
            }
        }
    }
}
