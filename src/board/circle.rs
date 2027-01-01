//! The circle board: one ring of five equal sectors in the middle of a
//! landscape, with the temperature in its centre. An opened sector takes the
//! place of the ring: its icon stands large on the left, its panel on the right.

use super::art::landscape::landscape;
use super::art::vista::{Flakes, Scenery, Snow, HOUR};
use super::*;

/// Degrees of one sector.
const SECTOR: f32 = 360.0 / Tool::ALL.len() as f32;
/// Radius of the disc in the middle, as a part of the ring.
const HUB: f32 = 0.385;
/// Height of an icon in the ring, as a part of its radius.
const ICON: f32 = 0.385;
/// Where the icon of every sector is, in radii from the middle, and how far its
/// label lies below it. In the order of `Tool::ALL`, clockwise from the top.
const SEATS: [(f32, f32, f32); 5] = [
    (0.0, -0.705, 0.243),
    (0.635, -0.235, 0.238),
    (0.395, 0.5, 0.205),
    (-0.38, 0.47, 0.242),
    (-0.635, -0.235, 0.238),
];
/// Height of the heading in the open panel, lower where there is little room.
fn heading_height(card: Rect) -> f32 {
    if card.height() < 340.0 {
        42.0
    } else {
        54.0
    }
}

/// The ring in the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Wheel {
    pub(super) center: Pos2,
    pub(super) radius: f32,
}

impl Wheel {
    pub(super) fn new(window: Rect) -> Self {
        let area = middle(window);
        let radius = (186.0 * board_unit(window).powf(0.85))
            .min(area.height() / 2.0 - 5.0)
            .min(window.width() * 0.2262);
        Self {
            center: area.center(),
            radius,
        }
    }

    /// The sector at a point: everything between the disc in the middle and the
    /// outer edge of the ring belongs to one of them.
    pub(super) fn sector_at(&self, point: Pos2) -> Option<Tool> {
        let away = point - self.center;
        let distance = away.length();
        if !(self.radius * HUB..=self.radius).contains(&distance) {
            return None;
        }
        let turn = (away.angle().to_degrees() - art::emblems::FIRST_EDGE).rem_euclid(360.0);
        Tool::ALL.get((turn / SECTOR) as usize).copied()
    }

    fn icon(&self, tool: Tool) -> (Pos2, f32) {
        let (x, y, _) = SEATS[tool as usize];
        (self.center + vec2(x, y) * self.radius, ICON * self.radius)
    }

    fn label(&self, tool: Tool) -> Pos2 {
        let (x, y, down) = SEATS[tool as usize];
        self.center + vec2(x, y + down) * self.radius
    }

    /// Of texts in the ring.
    fn text_scale(&self) -> f32 {
        (self.radius / 180.0).clamp(0.9, 1.9)
    }

    fn bounds(&self) -> Rect {
        Rect::from_center_size(self.center, Vec2::splat(self.radius * 2.0))
    }
}

/// Between the header and the footer.
fn middle(window: Rect) -> Rect {
    let layout = panel_layout(window);
    window
        .with_min_y(layout.current.top())
        .with_max_y(layout.current.bottom())
}

/// Humidity and UV on the left, wind and rain on the right, the same on both
/// sides.
pub(super) fn pill_places(window: Rect, wheel: &Wheel) -> [Rect; 4] {
    let scale = board_unit(window).clamp(1.0, 1.7);
    let room = wheel.center.x - wheel.radius - window.left();
    let size = vec2((room - 24.0).min(146.0 * scale), 31.0 * scale);
    let gap = 18.0 * scale;
    let place = |side: f32, row: f32| {
        // A little closer to the ring than to the edge of the window.
        let away = wheel.radius + room * 0.47;
        let down = row * (size.y + gap) / 2.0;
        Rect::from_center_size(wheel.center + vec2(side * away, down), size)
    };
    [
        place(-1.0, -1.0),
        place(-1.0, 1.0),
        place(1.0, -1.0),
        place(1.0, 1.0),
    ]
}

/// Middle and size of the large icon.
pub(super) fn large_icon(window: Rect) -> (Pos2, f32) {
    let area = middle(window);
    let room = side_room(window).left() - 14.0 - window.left();
    let size = (room * 0.58).min(area.height() * 0.52).min(460.0);
    let center = pos2(window.left() + room * 0.52, area.center().y - size * 0.1);
    (center, size)
}

/// The plate with the name below the large icon.
fn large_label(window: Rect) -> Rect {
    let (center, size) = large_icon(window);
    let plate = vec2((size * 0.92).max(128.0), (size * 0.19).clamp(32.0, 60.0));
    let top = center.y + size * 0.54;
    Rect::from_center_size(pos2(center.x, top + plate.y / 2.0), plate)
}

/// The right half of the window, where the panels are.
fn side_room(window: Rect) -> Rect {
    let layout = panel_layout(window);
    layout
        .current
        .with_max_x(layout.header.right())
        .with_min_x(window.left() + window.width() * 0.474)
}

/// The panel of a tool, in the middle of the right half.
pub(super) fn panel_place(window: Rect, tool: Tool) -> Rect {
    let room = side_room(window);
    let scale = board_unit(window).clamp(1.0, 1.7);
    // Columns use all the room there is, lists and buttons do not.
    let (width, height) = match tool {
        Tool::Hourly => (f32::INFINITY, 322.0 * scale),
        Tool::TenDays => (f32::INFINITY, 366.0 * scale),
        Tool::Cities => (560.0, 640.0),
        Tool::WindUv => (560.0, 440.0),
        Tool::Settings => (520.0, 372.0),
    };
    let size = vec2(width.min(room.width()), height.min(room.height()));
    Rect::from_center_size(room.center(), size)
}

/// Where the sun and the moon stand. Each goes from the left to the right in a
/// wide bow above the ring, and quickly past the city name in the middle. The
/// moon comes out while the sun is still going down.
pub(super) fn sky_places(window: Rect, sun: &Daylight) -> [Option<Pos2>; 2] {
    let unit = board_unit(window);
    let bow = |way: f32, low: f32, top: f32| {
        let away = way * 2.0 - 1.0;
        let x = window.center().x + window.width() * 0.365 * away.signum() * away.abs().powf(0.62);
        let high = (way.clamp(0.0, 1.0) * std::f32::consts::PI).sin().max(0.0);
        // Below the horizon it goes straight down.
        let under = (away.abs() - 1.0).max(0.0) * 120.0 * unit;
        pos2(x, egui::lerp(low..=top, high.powf(0.8)) + under)
    };
    // Below the buttons of the header.
    let top = panel_layout(window).header.bottom() + 12.0 * unit;
    let sun_place = sun.sun.map(|way| {
        // At the ends it touches the hills.
        bow(way, land_level(window, 0.375), top)
    });
    let night = sun.moon.or(match (sun.sun, sun.phase) {
        // Before the sunset, and after the sunrise.
        (Some(way), daylight::Phase::Dusk) => Some((way - 1.0).max(-0.2)),
        (Some(way), daylight::Phase::Dawn) => Some(1.0 + way.min(0.2)),
        _ => None,
    });
    let moon_place = night.map(|way| {
        // Never as low as the pills beside the ring.
        let way = 0.09 + 0.82 * way;
        bow(way, land_level(window, 0.21), top)
    });
    [sun_place, moon_place]
}

/// The largest size up to `size` at which a text fits, but not below `least`.
fn fitted_line(
    painter: &egui::Painter,
    text: &str,
    (size, least): (f32, f32),
    color: Color32,
    room: f32,
) -> Arc<egui::Galley> {
    let whole = single_line(painter, text, size, color, f32::INFINITY);
    if whole.size().x <= room {
        return whole;
    }
    // In half points, like all texts that change with the board.
    let smaller = (size * room / whole.size().x * 2.0).floor() / 2.0;
    single_line(painter, text, smaller.max(least), color, room)
}

/// What the title and the line below it say in the open panel.
fn heading(tool: Tool, panel: &WeatherPanel<'_>, language: &str) -> (&'static str, String) {
    let city = &panel.location;
    let with_city = |text: &str| format!("{city}  •  {text}");
    match tool {
        Tool::Hourly => (
            tr(language, "Dự báo theo giờ", "Hourly forecast"),
            with_city(tr(language, "24 giờ tới", "Next 24 hours")),
        ),
        Tool::TenDays => (
            tr(language, "Dự báo theo ngày", "Daily forecast"),
            with_city(tr(language, "10 ngày tới", "Next 10 days")),
        ),
        Tool::Cities => {
            let count = panel.settings.cities.len();
            let saved = match count {
                1 => tr(language, "thành phố đã lưu", "saved city"),
                _ => tr(language, "thành phố đã lưu", "saved cities"),
            };
            (tool.label(language), format!("{count} {saved}"))
        }
        Tool::WindUv => (tool.label(language), city.clone()),
        Tool::Settings => (tool.label(language), String::new()),
    }
}

/// What a sector is for, shown beside the pointer.
fn hint(tool: Tool, language: &str) -> &'static str {
    match tool {
        Tool::Hourly => tr(
            language,
            "Theo giờ: dự báo 24 giờ tới",
            "Hourly: the next 24 hours",
        ),
        Tool::TenDays => tr(
            language,
            "Theo ngày: dự báo 10 ngày",
            "Daily: the next 10 days",
        ),
        Tool::Cities => tr(
            language,
            "Thành phố: chọn, thêm, xóa",
            "Cities: choose, add, remove",
        ),
        Tool::WindUv => tr(
            language,
            "Gió & UV: hướng gió và chỉ số UV",
            "Wind & UV: wind direction and UV index",
        ),
        Tool::Settings => tr(
            language,
            "Cài đặt: ngôn ngữ, đơn vị, giao diện",
            "Settings: language, units, appearance",
        ),
    }
}

/// Up to this temperature the circle board is a winter landscape.
const SNOW_CELSIUS: f64 = 15.0;

/// Snow lies wherever the air, not what it feels like, is cold enough, and it
/// falls unless there is rain. Real snow is always shown, and nothing is made up
/// without a temperature.
pub(super) fn snow_for(weather: &WeatherSnapshot, sky: Sky) -> Snow {
    let celsius = in_celsius(weather, weather.current_temperature);
    let cold = celsius.is_finite() && celsius <= SNOW_CELSIUS;
    match sky {
        Sky::Snow => Snow::Falling,
        _ if !cold => Snow::None,
        Sky::Storm | Sky::Rain | Sky::Drizzle => Snow::Thin,
        Sky::Fog | Sky::Wind | Sky::Cloudy | Sky::Clear => Snow::Falling,
    }
}

/// How far flakes go to the right while they fall by one: with the wind, but
/// never so much that it looks like a blizzard.
pub(super) fn flake_slant(weather: &WeatherSnapshot) -> f32 {
    let wind = weather.wind_speed.zip(weather.wind_direction);
    let Some((speed, from)) = wind.filter(|(speed, from)| speed.is_finite() && from.is_finite())
    else {
        return 0.0;
    };
    let strong = (speed / 40.0).clamp(0.0, 1.0) * 0.28;
    (-from.to_radians().sin() * strong) as f32
}

/// The time of everything that moves in the landscape. It goes on through other
/// cities, new weather and open panels.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(super) struct Clock {
    /// Of the frame before, as egui counts it.
    seen: f64,
    /// Up to `HOUR`, so that `f32` stays exact enough.
    pub(super) time: f64,
    /// See `Flakes`.
    pub(super) blown: f64,
    /// See `flake_slant`.
    wind: f32,
}

/// What the tests ask for: the flakes of the last frame, and the landscape when
/// none is fading.
#[cfg(test)]
pub(super) const SEEN: &str = "circle-seen";

impl Clock {
    /// After a longer frame everything goes on a little later instead of jumping.
    pub(super) const LONGEST_STEP: f64 = 0.06;

    /// `wind` is nothing while the weather is unknown: it stays as it was.
    fn step(ctx: &egui::Context, id: egui::Id, wind: Option<f32>, animate: bool) -> Self {
        if !animate {
            return Self {
                time: 1.0,
                ..Self::default()
            };
        }
        let now = ctx.input(|input| input.time);
        let last = ctx.data(|data| data.get_temp::<Self>(id));
        let mut clock = last.unwrap_or(Self {
            seen: now,
            time: now % HOUR as f64,
            ..Self::default()
        });
        clock.wind = wind.unwrap_or(clock.wind);
        // A change of the wind turns the flakes slowly.
        let slant = motion::glide(ctx, id.with("wind"), clock.wind, 2.0);
        let step = (now - clock.seen).clamp(0.0, Self::LONGEST_STEP);
        clock.seen = now;
        clock.time = (clock.time + step) % HOUR as f64;
        clock.blown += slant as f64 * step;
        ctx.data_mut(|data| data.insert_temp(id, clock));
        clock
    }
}

pub(crate) fn board(
    ui: &mut egui::Ui,
    panel: &WeatherPanel<'_>,
    view: &BoardView,
    editors: &mut BoardEditors,
    glass: f32,
    focused: bool,
) -> (PanelActions, BoardActions) {
    let mut actions = PanelActions::default();
    let mut asked = BoardActions::default();
    // Same as `weather_panel`: the closed board is a 1x1 window.
    let window = ui.max_rect();
    if window.width() < PANEL_MIN_SIZE[0] || window.height() < PANEL_MIN_SIZE[1] {
        return (actions, asked);
    }
    let language = &panel.settings.language;
    let layout = panel_layout(window);
    let wheel = Wheel::new(window);
    let showing = view.state.panel;
    let share = |yes: bool| if yes { 1.0 } else { 0.0 };
    let moving = share(view.animate);
    let seconds = moving * motion::CIRCLE_SECONDS;
    let open = motion::glide(
        ui.ctx(),
        ui.id().with("circle-open"),
        share(showing.is_some()),
        seconds,
    );

    // The last tool is still there while its panel leaves. Another one, from the
    // gear in the header, fades in at its place.
    let shown_id = ui.id().with("circle-shown");
    let before = ui
        .data(|data| data.get_temp::<(Tool, u32)>(shown_id))
        .filter(|_| open > 0.0);
    let shown = match (showing, before) {
        (Some(tool), Some((old, turn))) if tool != old => Some((tool, turn + 1)),
        (Some(tool), None) => Some((tool, 0)),
        (_, before) => before,
    };
    ui.data_mut(|data| match shown {
        Some(shown) => data.insert_temp(shown_id, shown),
        None => data.remove::<(Tool, u32)>(shown_id),
    });

    // One area for the pointer, which asks the ring for the sector, and a small
    // one in every sector for the keyboard.
    let mut hot = None;
    if showing.is_none() {
        let ring = ui.interact(
            wheel.bounds(),
            ui.id().with("circle-wheel"),
            egui::Sense::click(),
        );
        let under = |point: Option<Pos2>| point.and_then(|point| wheel.sector_at(point));
        if ring.clicked() {
            asked.tool = under(ring.interact_pointer_pos());
        }
        hot = under(ring.hover_pos());
        if let Some(tool) = hot {
            ring.on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text_at_pointer(hint(tool, language));
        }
        for tool in Tool::ALL {
            let stop = ui.interact(
                Rect::from_center_size(wheel.icon(tool).0, Vec2::ZERO),
                ui.id().with(("circle-tool", tool as usize)),
                egui::Sense::click(),
            );
            if stop.clicked() {
                asked.tool = Some(tool);
            }
            if stop.has_focus() {
                hot = Some(tool);
            }
        }
    }
    let lit: [f32; 5] = std::array::from_fn(|index| {
        let goal = share(hot == Some(Tool::ALL[index]));
        let id = ui.id().with(("circle-lit", index));
        motion::glide(ui.ctx(), id, goal, moving * 0.12)
    });

    let stage = Stage {
        window,
        radius: panel.radius,
        unit: board_unit(window),
    };
    // Unknown for a moment when a city is new.
    let scenery = panel.snapshot.map(|weather| {
        let scene = select_scene(&SceneInput::from_weather(weather, panel.now));
        Scenery {
            scene,
            snow: snow_for(weather, scene.sky),
            lights: sky_places(window, &scene.sun),
        }
    });
    let id = ui.id().with("circle-landscape");
    let landscape = landscape(ui.ctx(), id, &stage, scenery, view.animate);
    let snowfall = landscape.snowfall();
    let wind = panel.snapshot.map(flake_slant);
    let clock = Clock::step(ui.ctx(), ui.id().with("circle-clock"), wind, view.animate);
    if view.animate {
        // Flakes cross the whole window, so they need smaller steps.
        ui.ctx().request_repaint_after(if snowfall > 0.0 {
            FRAME_PAUSE.mul_f32(2.0 / 3.0)
        } else {
            FRAME_PAUSE
        });
    }
    let time = clock.time as f32;
    let flakes = Flakes {
        time,
        blown: clock.blown,
        // Those that do not move are only a hint.
        strong: snowfall * if view.animate { 1.0 } else { 0.7 },
    };
    #[cfg(test)]
    ui.data_mut(|data| data.insert_temp(egui::Id::new(SEEN), (flakes, landscape.settled())));
    landscape.paint(ui.painter(), &stage, time);
    flakes.paint(ui.painter(), &stage);

    // The ring is gone before its icon has arrived.
    let there = (1.0 - open * 1.35).clamp(0.0, 1.0);
    if there > 0.0 {
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(there);
        let chosen = shown.map(|(tool, _)| tool);
        art::emblems::paint_wheel(&painter, wheel.center, wheel.radius, HUB, lit);
        landscape.paint_ring_snow(&painter, (wheel.center, wheel.radius));
        // Few and faint, below the icons and names, and none in the middle.
        let disc = (
            wheel.center,
            wheel.radius * (HUB + 0.02),
            wheel.radius * 0.92,
        );
        flakes.paint_before(&painter, &stage, disc);
        paint_ring(&painter, &wheel, panel, lit, chosen);
        paint_pills(&painter, window, &wheel, panel);
    }
    if let Some((tool, turn)) = shown {
        let turned = turn as f32;
        let id = ui.id().with("circle-turn");
        let fade = 1.0 - (turned - motion::glide(ui.ctx(), id, turned, seconds));
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(fade.clamp(0.0, 1.0));
        paint_large_icon(&painter, window, &wheel, tool, language, open);
    }
    paint_accent_rim(ui.painter(), window, stage.radius, focused);

    // Controls on the picture.
    let style = Arc::clone(ui.style());
    apply_overlay_buttons(ui);
    let scrim = Some(scrim(ui_light_theme()));
    let (mut controls, city_area) = panel_header(
        ui,
        panel,
        layout.header,
        scrim,
        &Default::default(),
        &mut actions,
    );
    let notice = if view.notice { &panel.footer } else { "" };
    panel_footer(
        ui,
        panel,
        notice,
        layout.footer,
        scrim,
        &mut controls,
        &mut actions,
    );
    ui.set_style(style);

    if let Some((tool, turn)) = shown {
        let card = panel_place(window, tool);
        if showing.is_some() {
            controls.push(card);
        }
        let turned = turn as f32;
        let id = ui.id().with("circle-panel-turn");
        let fade = 1.0 - (turned - motion::glide(ui.ctx(), id, turned, seconds));
        let card = card.translate(vec2((1.0 - open) * window.width() * 0.16, 0.0));
        let content = egui::UiBuilder::new()
            .id_salt("circle-panel")
            .max_rect(card);
        ui.scope_builder(content, |ui| {
            // It comes when the ring is almost gone.
            let there = daylight::smooth(open, 0.4, 1.0);
            ui.multiply_opacity(there * fade.clamp(0.0, 1.0));
            if showing.is_some() {
                open_panel(ui, card, tool, panel, editors, glass, &mut asked);
            } else {
                freeze_ui(ui);
                let ignored = &mut BoardActions::default();
                open_panel(ui, card, tool, panel, editors, glass, ignored);
            }
        });
    }

    panel_press(ui, &controls, city_area, &mut actions);
    if showing.is_none() {
        // A press in a sector is a click, one beside the ring or in its middle
        // moves the window.
        let pressed = ui.input(|input| input.pointer.interact_pos());
        let sector = pressed.and_then(|point| wheel.sector_at(point));
        actions.drag &= sector.is_none();
    }
    (actions, asked)
}

/// What is in the ring: its icons, except the one that is on its way, and the weather
/// in the middle.
fn paint_ring(
    painter: &egui::Painter,
    wheel: &Wheel,
    panel: &WeatherPanel<'_>,
    lit: [f32; 5],
    chosen: Option<Tool>,
) {
    let language = &panel.settings.language;
    let size = (13.5 * wheel.text_scale() * 2.0).round() / 2.0;
    for (tool, lit) in Tool::ALL.into_iter().zip(lit) {
        let (center, high) = wheel.icon(tool);
        if chosen != Some(tool) {
            let high = high * (1.0 + 0.05 * lit);
            art::emblems::paint_emblem(painter, "emblem", tool, center, high);
        }
        let color = WHITE_TEXT.lerp_to_gamma(Color32::from_rgb(0xff, 0xe3, 0xa0), lit);
        let label = tool.label(language);
        let label = fitted_line(painter, label, (size, 10.5), color, wheel.radius * 0.5);
        painter.galley(wheel.label(tool) - label.size() / 2.0, label, color);
    }
    paint_hub(painter, wheel, panel);
}

const WHITE_TEXT: Color32 = Color32::from_rgb(0xfb, 0xfa, 0xf5);
const PALE_TEXT: Color32 = Color32::from_rgb(0xd3, 0xdf, 0xf0);

/// City, temperature, weather and the felt temperature in the middle.
fn paint_hub(painter: &egui::Painter, wheel: &Wheel, panel: &WeatherPanel<'_>) {
    let language = &panel.settings.language;
    let scale = wheel.text_scale();
    let half = |size: f32| (size * scale * 2.0).round() / 2.0;
    // Width of the disc at a distance from its middle, without its frame.
    let inner = wheel.radius * (HUB - 0.035);
    let room = |down: f32, high: f32| {
        let edge = down.abs() + high * 0.4;
        2.0 * (inner * inner - edge * edge).max(1.0).sqrt() - 4.0
    };
    let line = |text: &str, down: f32, (size, least): (f32, f32), color: Color32| {
        let down = down * wheel.radius;
        let room = room(down, half(size));
        let text = fitted_line(painter, text, (half(size), least), color, room);
        let center = wheel.center + vec2(0.0, down);
        (center, text, room)
    };
    let show = |(center, text, _): (Pos2, Arc<egui::Galley>, f32)| {
        painter.galley(center - text.size() / 2.0, text, WHITE_TEXT);
    };
    let Some(weather) = panel.snapshot else {
        let missing = tr(language, "Chưa có dự báo", "No forecast yet");
        show(line(missing, -0.06, (15.0, 10.5), WHITE_TEXT));
        let status = tray_status(panel.settings, panel.failed);
        show(line(status, 0.06, (12.0, 10.0), PALE_TEXT));
        return;
    };
    // The whole name is in the header.
    let city = panel.location.split(',').next().unwrap_or_default().trim();
    let name = line(city, -0.235, (13.5, 10.5), WHITE_TEXT);
    let short = city.strip_prefix("Thành phố ").filter(|_| name.1.elided);
    show(match short {
        Some(short) => line(short, -0.235, (13.5, 10.5), WHITE_TEXT),
        None => name,
    });
    let unit = panel.settings.unit_symbol();
    let temperature = format!("{}°{unit}", weather.current_temperature.round() as i64);
    show(line(&temperature, -0.06, (37.0, 22.0), WHITE_TEXT));

    let condition = condition_label(weather.weather_code, &weather.condition, language);
    let (center, text, room) = line(&condition, 0.13, (13.0, 10.0), WHITE_TEXT);
    let icon = 17.0 * scale;
    let whole = text.size().x + icon + 3.0;
    if whole <= room {
        let left = center.x - whole / 2.0;
        draw_weather_icon_at(
            painter,
            Rect::from_center_size(pos2(left + icon / 2.0, center.y), Vec2::splat(icon)),
            weather_icon_kind(weather.weather_code, &weather.condition),
            weather.is_day,
        );
        let min = pos2(left + icon + 3.0, center.y - text.size().y / 2.0);
        painter.galley(min, text, WHITE_TEXT);
    } else {
        painter.galley(center - text.size() / 2.0, text, WHITE_TEXT);
    }
    let felt = format_optional_temperature(weather.apparent_temperature, unit);
    let feels = |words: &str| {
        let text = format!("{words} {felt}");
        line(&text, 0.228, (11.5, 9.5), PALE_TEXT)
    };
    let whole = feels(tr(language, "Cảm giác như", "Feels like"));
    show(if whole.1.elided {
        feels(tr(language, "Cảm giác", "Feels"))
    } else {
        whole
    });
}

/// Four numbers of the current weather in plates beside the ring.
fn paint_pills(painter: &egui::Painter, window: Rect, wheel: &Wheel, panel: &WeatherPanel<'_>) {
    let Some(weather) = panel.snapshot else {
        return;
    };
    let language = &panel.settings.language;
    let texts = [
        format!(
            "{} {}",
            tr(language, "Độ ẩm", "Humidity"),
            format_optional_percent(weather.humidity)
        ),
        format!("UV {}", uv_label(weather.uv_index, language)),
        format!(
            "{} {}",
            tr(language, "Gió", "Wind"),
            format_optional_wind(weather.wind_speed)
        ),
        format!(
            "{} {}",
            tr(language, "Mưa", "Rain"),
            format_optional_percent(rain_chance(weather, panel.now))
        ),
    ];
    for (place, text) in pill_places(window, wheel).into_iter().zip(&texts) {
        art::emblems::paint_plate(painter, place, place.height() / 2.0);
        let size = (place.height() * 0.47 * 2.0).round() / 2.0;
        let room = place.width() - place.height() * 0.6;
        let text = fitted_line(painter, text, (size, 11.0), WHITE_TEXT, room);
        painter.galley(place.center() - text.size() / 2.0, text, WHITE_TEXT);
    }
}

/// The chosen icon between its place in the ring (`open` 0) and its large one
/// beside the panel (1), with its name below.
fn paint_large_icon(
    painter: &egui::Painter,
    window: Rect,
    wheel: &Wheel,
    tool: Tool,
    language: &str,
    open: f32,
) {
    let (from, small) = wheel.icon(tool);
    let (to, large) = large_icon(window);
    let center = from.lerp(to, open);
    let size = egui::lerp(small..=large, open);
    art::emblems::paint_aura(painter, center, size, open);
    let mut faded = painter.clone();
    faded.multiply_opacity(daylight::smooth(open, 0.35, 1.0));
    let plate = large_label(window).translate(center - to);
    art::emblems::paint_plate(&faded, plate, 14.0);
    art::emblems::paint_plate_light(&faded, plate);
    let font = (plate.height() * 0.56 * 2.0).round() / 2.0;
    let text = tool.label(language);
    let text = fitted_line(&faded, text, (font, 13.0), WHITE_TEXT, plate.width() - 20.0);
    faded.galley(plate.center() - text.size() / 2.0, text, WHITE_TEXT);
    art::emblems::paint_emblem(painter, "large-emblem", tool, center, size);
}

/// Icon, title and close button, then what the tool has to show.
fn open_panel(
    ui: &mut egui::Ui,
    card: Rect,
    tool: Tool,
    panel: &WeatherPanel<'_>,
    editors: &mut BoardEditors,
    glass: f32,
    asked: &mut BoardActions,
) {
    let light = ui_light_theme();
    let backing = if light {
        Color32::from_rgba_unmultiplied(250, 248, 241, 242)
    } else {
        Color32::from_rgba_unmultiplied(10, 26, 54, 236)
    };
    ui.painter()
        .rect_filled(card, egui::CornerRadius::same(12), backing);
    art::emblems::paint_panel_frame(ui.painter(), card);
    let head = heading_height(card);
    // The Settings panel shows the language that is being chosen.
    let language = match tool {
        Tool::Settings => editors.settings.draft.language.clone(),
        _ => panel.settings.language.clone(),
    };
    let (title, below) = heading(tool, panel, &language);
    let icon = pos2(card.left() + 34.0, card.top() + head / 2.0 + 1.0);
    let size = head * 0.74;
    art::emblems::paint_emblem(ui.painter(), "small-emblem", tool, icon, size);
    let left = card.left() + 62.0;
    let room = card.right() - 50.0 - left;
    let color = flyout_palette::PRIMARY();
    let title = single_line(ui.painter(), title, 19.0, color, room);
    let color = if light {
        Color32::from_rgb(0x4d, 0x5b, 0x78)
    } else {
        Color32::from_rgb(0xa9, 0xc3, 0xee)
    };
    let lines = if below.is_empty() { 0.0 } else { 17.0 };
    let top = card.top() + 2.0 + (head - title.size().y - lines) / 2.0;
    let under = top + title.size().y;
    ui.painter().galley(pos2(left, top), title, color);
    if !below.is_empty() {
        let below = single_line(ui.painter(), &below, 12.5, color, room);
        ui.painter().galley(pos2(left, under), below, color);
    }
    let line = Color32::from_rgb(0xc8, 0x92, 0x3f).gamma_multiply(0.75);
    ui.painter().hline(
        card.left() + 14.0..=card.right() - 14.0,
        card.top() + head + 2.0,
        egui::Stroke::new(1.0_f32, line),
    );
    let body = card
        .shrink2(vec2(4.0, 0.0))
        .with_min_y(card.top() + head + 2.0)
        .with_max_y(card.bottom() - 4.0);
    let close = pos2(card.right() - 27.0, card.top() + head / 2.0 + 1.0);
    panel_content(ui, body, tool, panel, editors, glass, close, asked);
}
